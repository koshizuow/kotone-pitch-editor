//! ARA 2: the DAW tells the plug-in which audio is on the track (audio sources: the files), what is made of each
//! (audio modifications: Kotone's edits of a source) and where each piece plays on the timeline (playback regions).
//! The plug-in reads the samples itself and plays the regions in place of the track, so nothing has to be captured
//! first. The document model is ara2-bridge's runtime (patched in third_party/ to say whose child each object is); the
//! playback renderer is our own: ara2-bridge's keeps the assigned regions behind a lock the audio thread cannot wait on.
//!
//! All documents share one table, keyed by the references the DAW holds (ara2-bridge hands it the addresses of its
//! own records, and gives the same value to the model as the object's realtime key): a renderer finds a region's
//! samples by the region's reference alone. Every change on the model side rebuilds each renderer's plan (on the
//! DAW's main thread); the audio thread takes the newest plan without waiting, as engine.rs does with the render.
use ara2_bridge_companion::clap::sys::ClapPlugin;
use ara2_bridge_companion::clap::{clap_ara_get_extension, ClapAraEntry, ClapAraPluginAdapter};
use ara2_bridge_companion::{CompanionFactory, CompanionProcessorBinding, CompanionRoles};
use ara2_bridge_core::{
    ApiGeneration, AraError, ContentUpdateScopes, AudioModificationProperties, FilterSelection, RestoreFilter, StoreFilter, AudioSourceProperties, DocumentProperties,
    MusicalContextProperties, PlaybackRegionProperties, RegionSequenceProperties,
};
use ara2_bridge_plugin::{
    AudioModifications, AudioSources, CreateContext, DocumentLifecycle, Factory, FactoryBuilder, HostContentScope,
    MusicalContexts, PartialPersistence, Persistence, PlaybackRegions, PluginBuilder, RegionSequences, UpdateEmitter, UpdateOrigin,
};
use ara2_bridge_sys::*;
use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, Weak};

/// the CLAP plug-in's id; the ARA factory is published for it
pub const PLUGIN_ID: &str = "kotone.pitch-editor";

// ---- the model: every document's objects, by reference

struct Source {
    name: String,
    rate: f64,
    channels: usize,
    len: usize,
    /// the samples, mixed to mono, once the DAW allowed reading them
    samples: Option<Arc<Vec<f32>>>,
}

/// Kotone's edits of a source (the whole source is the take; its regions play stretches of it)
struct Modification {
    source: u64,
    /// the DAW's lasting name for it: what the archive is keyed by
    persistent: String,
    /// the editor's project (JSON) and the f0 it was made on; empty: not edited
    project: String,
    f0: Vec<f64>,
    /// the edited source (its rate, its length), played in its place; None: the source as it is
    render: Option<Arc<Vec<f32>>>,
    /// bumped when the edits come from elsewhere than the editor (an archive restored): an open editor reloads
    gen: u64,
    /// the document it belongs to (several projects can be open in one DAW)
    doc: usize,
    /// how the DAW is told its content changed: the document's update queue and the modification's handle there
    notify: Option<(UpdateEmitter, ara2_bridge_core::RawHandle)>,
    /// the editor's undo and redo lists while its window is closed, and the generation they belong to
    history: Option<(u64, kotone::History)>,
}

#[derive(Clone, Copy)]
struct Region {
    modification: u64,
    start_mod: f64,
    dur_mod: f64,
    start_play: f64,
    dur_play: f64,
}

#[derive(Default)]
struct Model {
    sources: HashMap<u64, Source>,
    mods: HashMap<u64, Modification>,
    regions: HashMap<u64, Region>,
}

static MODEL: LazyLock<Mutex<Model>> = LazyLock::new(|| Mutex::new(Model::default()));

/// every live renderer, to be told of changes
static RENDERERS: Mutex<Vec<Weak<Renderer>>> = Mutex::new(Vec::new());

fn model() -> std::sync::MutexGuard<'static, Model> {
    MODEL.lock().unwrap_or_else(|e| e.into_inner())
}

/// the model changed: every renderer's plan made again (called with the model unlocked)
fn changed() {
    let live: Vec<Arc<Renderer>> = {
        let mut r = RENDERERS.lock().unwrap();
        r.retain(|w| w.strong_count() > 0);
        r.iter().filter_map(Weak::upgrade).collect()
    };
    for r in live {
        r.rebuild();
    }
}

fn key(context: &CreateContext) -> Result<u64, AraError> {
    context.realtime_key().ok_or(AraError::InvalidState("object without a key"))
}

fn region_of(p: &PlaybackRegionProperties, generation: ApiGeneration, modification: u64) -> Result<Region, AraError> {
    let ffi = p.as_ffi(generation)?;
    // SAFETY: the record is pinned and live while `ffi` is
    let raw = unsafe { &*ffi.as_ref().as_ptr() };
    Ok(Region {
        modification,
        start_mod: raw.startInModificationTime,
        dur_mod: raw.durationInModificationTime,
        start_play: raw.startInPlaybackTime,
        dur_play: raw.durationInPlaybackTime,
    })
}

/// all of a source's samples read from the DAW, mixed to mono
fn read_source(host: &HostContentScope<'_, '_>, channels: usize, len: usize) -> Result<Vec<f32>, AraError> {
    let source = host.current_audio_source().ok_or(AraError::InvalidState("no current audio source"))?;
    let mut reader = host.audio_reader::<f32>(source, channels)?;
    const BLOCK: usize = 1 << 16;
    let mut bufs = vec![vec![0f32; BLOCK]; channels];
    let mut out = Vec::with_capacity(len);
    let k = 1.0 / channels.max(1) as f32;
    let mut at = 0usize;
    while at < len {
        let n = BLOCK.min(len - at);
        let mut views: Vec<&mut [f32]> = bufs.iter_mut().map(|b| &mut b[..n]).collect();
        reader.read(at as i64, &mut views)?;
        for j in 0..n {
            out.push(bufs.iter().map(|b| b[j]).sum::<f32>() * k);
        }
        at += n;
    }
    Ok(out)
}

/// What a document's model delegate and its archive share: the keys of its objects, and edits read from an archive
/// for modifications not made yet (a whole-document restore comes before the DAW makes the objects)
#[derive(Default)]
struct DocShared {
    mine: Vec<u64>,
    pending: HashMap<String, (String, Vec<f64>)>,
}

/// One document controller's delegate. The objects live in MODEL; each state here is the object's key.
pub struct Doc {
    generation: ApiGeneration,
    shared: Arc<Mutex<DocShared>>,
    updates: Option<UpdateEmitter>,
}

impl Doc {
    /// this document's identity (its shared state's address, alive as long as the document)
    fn id(&self) -> usize {
        Arc::as_ptr(&self.shared) as usize
    }

    fn keep(&self, k: u64) {
        self.shared.lock().unwrap().mine.push(k);
    }
}

impl DocumentLifecycle for Doc {
    type Document = ();

    fn create_document(&mut self, context: &CreateContext, _p: DocumentProperties) -> Result<(), AraError> {
        self.generation = context.generation();
        Ok(())
    }

    fn end_editing(&mut self, _d: &mut (), _host: &HostContentScope<'_, '_>) -> Result<(), AraError> {
        changed();
        Ok(())
    }

    fn destroy_document(&mut self, _d: ()) {
        let mine = std::mem::take(&mut self.shared.lock().unwrap().mine);
        let mut m = model();
        for k in mine {
            m.sources.remove(&k);
            m.mods.remove(&k);
            m.regions.remove(&k);
        }
        drop(m);
        changed();
    }
}

impl MusicalContexts for Doc {
    type MusicalContext = ();
    fn create_musical_context(&mut self, _c: &CreateContext, _p: MusicalContextProperties, _h: &HostContentScope<'_, '_>) -> Result<(), AraError> {
        Ok(())
    }
}

impl RegionSequences for Doc {
    type RegionSequence = ();
    fn create_region_sequence(&mut self, _c: &CreateContext, _p: RegionSequenceProperties) -> Result<(), AraError> {
        Ok(())
    }
}

impl AudioSources for Doc {
    type AudioSource = u64;

    fn create_audio_source(&mut self, context: &CreateContext, p: AudioSourceProperties, _h: &HostContentScope<'_, '_>) -> Result<u64, AraError> {
        let k = key(context)?;
        let name = p.name().unwrap_or("").to_string();
        crate::gui::log(&format!("ara: source {k:#x} {:?} named {name:?}", p.persistent_id()));
        let s = Source { name, rate: p.sample_rate(), channels: p.channel_count().max(1) as usize, len: p.sample_count().max(0) as usize, samples: None };
        model().sources.insert(k, s);
        self.keep(k);
        Ok(k)
    }

    fn update_audio_source(&mut self, k: &mut u64, p: AudioSourceProperties, _h: &HostContentScope<'_, '_>) -> Result<(), AraError> {
        let mut m = model();
        if let Some(s) = m.sources.get_mut(k) {
            let (rate, channels, len) = (p.sample_rate(), p.channel_count().max(1) as usize, p.sample_count().max(0) as usize);
            s.name = p.name().unwrap_or("").to_string();
            if (rate, channels, len) != (s.rate, s.channels, s.len) {
                // other audio: read again when the DAW next allows it
                let name = std::mem::take(&mut s.name);
                *s = Source { name, rate, channels, len, samples: None };
            }
        }
        Ok(())
    }

    fn enable_audio_source_samples_access(&mut self, k: &mut u64, enable: bool, host: &HostContentScope<'_, '_>) -> Result<(), AraError> {
        if !enable {
            return Ok(());
        }
        let (channels, len, have) = {
            let m = model();
            let Some(s) = m.sources.get(k) else { return Ok(()) };
            (s.channels, s.len, s.samples.is_some())
        };
        if have {
            return Ok(());
        }
        let t = std::time::Instant::now();
        let samples = read_source(host, channels, len)?;
        crate::gui::log(&format!("ara: read source {k:#x}: {len} samples x {channels} in {:?}", t.elapsed()));
        if let Some(s) = model().sources.get_mut(k) {
            s.samples = Some(Arc::new(samples));
        }
        render_pending();
        changed();
        Ok(())
    }

    fn destroy_audio_source(&mut self, k: u64, _h: &HostContentScope<'_, '_>) {
        model().sources.remove(&k);
    }
}

impl AudioModifications for Doc {
    type AudioModification = u64;

    fn create_audio_modification(&mut self, context: &CreateContext, p: AudioModificationProperties) -> Result<u64, AraError> {
        let k = key(context)?;
        let source = context.parent_key().ok_or(AraError::InvalidState("modification without a source"))?;
        let persistent = p.persistent_id().to_string();
        // edits read from an archive before this modification existed
        let (project, f0) = take_pending(&mut self.shared.lock().unwrap().pending, &persistent).unwrap_or_default();
        crate::gui::log(&format!("ara: modification {k:#x} {persistent:?} of {source:#x} in document {:x}, edits from an archive: {}", self.id(), !project.is_empty()));
        model().mods.insert(k, Modification { source, persistent, project, f0, render: None, gen: 0, doc: self.id(), notify: self.updates.clone().zip(context.object_handle()), history: None });
        self.keep(k);
        render_pending();
        Ok(k)
    }

    fn clone_audio_modification(&mut self, context: &CreateContext, from: &u64, p: AudioModificationProperties) -> Result<u64, AraError> {
        let k = self.create_audio_modification(context, p)?;
        // the copy starts with the same edits
        let mut m = model();
        if let Some((project, f0, render)) = m.mods.get(from).map(|f| (f.project.clone(), f.f0.clone(), f.render.clone())) {
            if let Some(c) = m.mods.get_mut(&k) {
                (c.project, c.f0, c.render) = (project, f0, render);
            }
        }
        Ok(k)
    }

    fn update_audio_modification(&mut self, k: &mut u64, p: AudioModificationProperties) -> Result<(), AraError> {
        // (REAPER makes a modification under the file's name, restores the archive, then gives it the ID the archive
        // was stored under: edits waiting for that ID are applied now)
        let id = p.persistent_id().to_string();
        let waiting = take_pending(&mut self.shared.lock().unwrap().pending, &id);
        crate::gui::log(&format!("ara: modification {:#x} now {id:?}, edits waiting: {}", *k, waiting.is_some()));
        if let Some(md) = model().mods.get_mut(k) {
            md.persistent = id;
            if let Some((project, f0)) = waiting {
                (md.project, md.f0, md.render) = (project, f0, None);
                md.gen += 1;
            } else {
                return Ok(());
            }
        }
        render_pending();
        changed();
        Ok(())
    }

    fn destroy_audio_modification(&mut self, k: u64) {
        model().mods.remove(&k);
    }
}

impl PlaybackRegions for Doc {
    type PlaybackRegion = u64;

    fn create_playback_region(&mut self, context: &CreateContext, p: PlaybackRegionProperties) -> Result<u64, AraError> {
        let k = key(context)?;
        let modification = context.parent_key().ok_or(AraError::InvalidState("region without a modification"))?;
        let r = region_of(&p, context.generation(), modification)?;
        model().regions.insert(k, r);
        self.keep(k);
        Ok(k)
    }

    fn update_playback_region(&mut self, k: &mut u64, p: PlaybackRegionProperties) -> Result<(), AraError> {
        let mut m = model();
        if let Some(r) = m.regions.get_mut(k) {
            *r = region_of(&p, self.generation, r.modification)?;
        }
        Ok(())
    }

    fn destroy_playback_region(&mut self, k: u64) {
        model().regions.remove(&k);
    }
}

/// The archive: each modification of the document by its persistent ID, with its project and f0 (empty: not edited).
/// Little-endian: "KAR2", u32 count, then for each: u32 n + n bytes of ID, u64 n + n bytes of JSON, u64 n + n f64.
struct Archive {
    shared: Arc<Mutex<DocShared>>,
}

const MAGIC: &[u8; 4] = b"KAR2";

fn write_archive(entries: &[(String, String, Vec<f64>)]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(MAGIC);
    b.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for (id, project, f0) in entries {
        b.extend_from_slice(&(id.len() as u32).to_le_bytes());
        b.extend_from_slice(id.as_bytes());
        b.extend_from_slice(&(project.len() as u64).to_le_bytes());
        b.extend_from_slice(project.as_bytes());
        b.extend_from_slice(&(f0.len() as u64).to_le_bytes());
        f0.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
    }
    b
}

/// The last part of an ID that is a file's path. REAPER's IDs are the file as the project refers to it: the whole path,
/// or only the name when the file is beside the project, so they change when a project is moved (found 2026-12-01);
/// an archive's ID that matches nothing exactly is matched by the file's name when only one has it.
fn file_part(id: &str) -> &str {
    id.rsplit(['/', '\\']).next().unwrap_or(id)
}

/// the one of `ours` (key, ID) that `id` names: the same ID, else the only one with the same file name
fn matching(ours: &[(u64, &str)], id: &str) -> Option<u64> {
    if let Some(k) = ours.iter().find(|o| o.1 == id) {
        return Some(k.0);
    }
    let same: Vec<u64> = ours.iter().filter(|o| file_part(o.1) == file_part(id)).map(|o| o.0).collect();
    (same.len() == 1).then(|| same[0])
}

/// edits waiting for `id` (by the same rule), taken
fn take_pending(pending: &mut HashMap<String, (String, Vec<f64>)>, id: &str) -> Option<(String, Vec<f64>)> {
    if let Some(e) = pending.remove(id) {
        return Some(e);
    }
    let same: Vec<String> = pending.keys().filter(|k| file_part(k) == file_part(id)).cloned().collect();
    if same.len() == 1 { pending.remove(&same[0]) } else { None }
}

fn read_archive(b: &[u8]) -> Option<Vec<(String, String, Vec<f64>)>> {
    let mut at = 0usize;
    let mut take = |n: usize| -> Option<&[u8]> {
        let s = b.get(at..at.checked_add(n)?)?;
        at += n;
        Some(s)
    };
    if take(4)? != MAGIC {
        return None;
    }
    let count = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        let id = String::from_utf8(take(n)?.to_vec()).ok()?;
        let n = u64::from_le_bytes(take(8)?.try_into().ok()?) as usize;
        let project = String::from_utf8(take(n)?.to_vec()).ok()?;
        let n = u64::from_le_bytes(take(8)?.try_into().ok()?) as usize;
        let f0 = take(n.checked_mul(8)?)?.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
        out.push((id, project, f0));
    }
    Some(out)
}

impl Archive {
    /// this document's modifications
    fn store(&self) -> Vec<u8> {
        crate::gui::log("ara: store");
        let mine = self.shared.lock().unwrap().mine.clone();
        let m = model();
        let entries: Vec<_> = mine.iter().filter_map(|k| m.mods.get(k)).map(|md| (md.persistent.clone(), md.project.clone(), md.f0.clone())).collect();
        crate::gui::log(&format!("ara: store of {} modification(s)", entries.len()));
        write_archive(&entries)
    }

    /// edits from an archive, each to the modification with the (mapped) ID, or kept for when it is made
    fn restore(&self, bytes: &[u8], map: Option<&[ara2_bridge_core::RestoreMapping]>) -> Result<(), AraError> {
        // (an empty archive or an older header: nothing edited)
        let Some(entries) = read_archive(bytes) else {
            crate::gui::log(&format!("ara: restore of {} bytes, not an archive of edits", bytes.len()));
            return Ok(());
        };
        crate::gui::log(&format!("ara: restore of {} modification(s), mapped {}", entries.len(), map.is_some()));
        let mut sh = self.shared.lock().unwrap();
        let mut m = model();
        for (id, project, f0) in entries {
            crate::gui::log(&format!("ara: archived {id:?}"));
            let id = match map {
                Some(map) => match map.iter().find(|x| x.archive_id() == id) {
                    Some(x) => x.current_id().to_string(),
                    None => continue,
                },
                None => id,
            };
            let ours: Vec<(u64, &str)> = sh.mine.iter().filter_map(|k| m.mods.get(k).map(|md| (*k, md.persistent.as_str()))).collect();
            let found = matching(&ours, &id);
            match found.and_then(|k| m.mods.get_mut(&k)) {
                Some(md) => {
                    (md.project, md.f0, md.render) = (project, f0, None);
                    md.gen += 1;
                }
                None => {
                    sh.pending.insert(id, (project, f0));
                }
            }
        }
        drop((sh, m));
        render_pending();
        changed();
        Ok(())
    }
}

impl Persistence for Archive {
    fn restore_document(&mut self, bytes: &[u8]) -> Result<(), AraError> {
        self.restore(bytes, None)
    }
    fn store_document(&mut self) -> Result<Vec<u8>, AraError> {
        Ok(self.store())
    }
}

/// some of the document (copy and paste, a track exported): stored whole, restored by the DAW's ID mapping
impl PartialPersistence for Archive {
    fn restore_objects(&mut self, f: &FilterSelection<RestoreFilter>, bytes: &[u8]) -> Result<(), AraError> {
        self.restore(bytes, f.as_selected().map(|x| x.audio_modifications()))
    }
    fn store_objects(&mut self, _f: &FilterSelection<StoreFilter>) -> Result<Vec<u8>, AraError> {
        Ok(self.store())
    }
}

/// every modification with edits but no render, whose source has been read, rendered now (on the main thread, before
/// the DAW plays: as after loading a project in capture mode)
fn render_pending() {
    let work: Vec<(u64, Arc<Vec<f32>>, u32, Vec<f64>, String)> = {
        let m = model();
        m.mods
            .iter()
            .filter(|(_, md)| !md.project.is_empty() && md.render.is_none())
            .filter_map(|(k, md)| {
                let s = m.sources.get(&md.source)?;
                Some((*k, s.samples.clone()?, s.rate.round() as u32, md.f0.clone(), md.project.clone()))
            })
            .collect()
    };
    for (k, x, rate, f0, project) in work {
        let t = std::time::Instant::now();
        let out = if f0.is_empty() { None } else { kotone::render_project(&x, rate, &f0, &project) };
        crate::gui::log(&format!("ara: rendered {k:#x} in {:?}: {}", t.elapsed(), out.is_some()));
        if let Some(md) = model().mods.get_mut(&k) {
            if md.project == project {
                md.render = Some(Arc::new(out.unwrap_or_else(|| x.to_vec())));
            }
        }
    }
}

// ---- what the editor uses

/// The modifications the editor can open: (key, a name for the menu); those of one document, or all
pub fn editable(doc: Option<usize>) -> Vec<(u64, String)> {
    let m = model();
    let mut v: Vec<(u64, String)> = m
        .mods
        .iter()
        .filter(|(_, md)| doc.is_none_or(|d| md.doc == d))
        .map(|(k, md)| {
            let n = m.sources.get(&md.source).map(|s| s.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{k:x}"));
            (*k, n)
        })
        .collect();
    v.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    v
}

/// What the editor opens on: the source's samples and rate, the edits so far, and their generation
pub struct Take {
    pub samples: Arc<Vec<f32>>,
    pub rate: u32,
    pub f0: Vec<f64>,
    pub project: String,
    pub gen: u64,
    pub name: String,
}

/// the take of a modification, once its source has been read
pub fn take(k: u64) -> Option<Take> {
    let m = model();
    let md = m.mods.get(&k)?;
    let s = m.sources.get(&md.source)?;
    Some(Take { samples: s.samples.clone()?, rate: s.rate.round() as u32, f0: md.f0.clone(), project: md.project.clone(), gen: md.gen, name: s.name.clone() })
}

/// the generation of a modification's edits (None: gone)
pub fn generation(k: u64) -> Option<u64> {
    model().mods.get(&k).map(|md| md.gen)
}

/// the editor's edits, kept for the archive
pub fn edited(k: u64, project: &str, f0: &[f64]) {
    if let Some(md) = model().mods.get_mut(&k) {
        md.project = project.to_string();
        if md.f0.len() != f0.len() {
            md.f0 = f0.to_vec();
        }
        tell_host(md);
    }
}

/// the DAW told (at its next notifyModelUpdates) that a modification's content changed: its sound, and the edits
/// it keeps in its archive (what a DAW's undo goes back through)
fn tell_host(md: &Modification) {
    if let Some((e, h)) = &md.notify {
        let r = e.mark_modification(*h, None, ContentUpdateScopes::TIMING_REMAINS_UNCHANGED, UpdateOrigin::Application);
        crate::gui::log(&format!("ara: content change queued: {r:?}"));
    }
}

/// the editor's undo and redo lists kept while its window is closed (for edits of this generation)
pub fn keep_history(k: u64, gen: u64, h: kotone::History) {
    if let Some(md) = model().mods.get_mut(&k) {
        md.history = Some((gen, h));
    }
}

/// the lists kept for a modification, if its edits are still of the generation they were kept for
pub fn history(k: u64, gen: u64) -> Option<kotone::History> {
    model().mods.get(&k).and_then(|md| md.history.as_ref().filter(|h| h.0 == gen && md.gen == gen).map(|h| h.1.clone()))
}

/// tests (PE_ARA_TEST_EDIT): edits set from outside the editor, rendered here, as if the user had made them
pub fn test_edit(k: u64, project: &str, f0: &[f64]) {
    if let Some(md) = model().mods.get_mut(&k) {
        (md.project, md.f0, md.render) = (project.to_string(), f0.to_vec(), None);
        md.gen += 1;
        tell_host(md);
    }
    render_pending();
    changed();
}

/// the editor's render, played from now on wherever the modification's regions play
pub fn set_render(k: u64, render: Arc<Vec<f32>>) {
    if let Some(md) = model().mods.get_mut(&k) {
        md.render = Some(render);
    }
    changed();
}

/// where in a modification's source the song is at `song` seconds (through the first region of it playing there)
pub fn source_time(k: u64, song: f64) -> Option<f64> {
    let m = model();
    m.regions
        .values()
        .filter(|r| r.modification == k && song >= r.start_play && song < r.start_play + r.dur_play)
        .map(|r| r.start_mod + (song - r.start_play) * if r.dur_play > 0.0 { r.dur_mod / r.dur_play } else { 1.0 })
        .next()
}

/// the modification of a region
fn modification_of(region: u64) -> Option<u64> {
    model().regions.get(&region).map(|r| r.modification)
}

// ---- the factory, published from the CLAP entry

struct Published {
    factory: &'static Factory,
    entry: ClapAraEntry<'static>,
}
// SAFETY: both are immutable after publication; ARA calls into them from the DAW's threads as its API allows
unsafe impl Send for Published {}
unsafe impl Sync for Published {}

static PUBLISHED: OnceLock<Option<Published>> = OnceLock::new();

fn published() -> Option<&'static Published> {
    PUBLISHED
        .get_or_init(|| {
            let built = FactoryBuilder::new("kotone.pitch-editor.ara", "kotone.pitch-editor.archive")
                // (ARA wants a web page; the real one is decided at release)
                .display("Kotone", "Kotone", "https://github.com/koshizuow/kotone-pitch-editor", env!("CARGO_PKG_VERSION"))
                .generations(ApiGeneration::V2Final, ApiGeneration::V23Final)
                .document_controller(|| {
                    let shared = Arc::new(Mutex::new(DocShared::default()));
                    let mut b = PluginBuilder::new(Doc { generation: ApiGeneration::V2Final, shared: shared.clone(), updates: None });
                    b.model_mut().updates = Some(b.update_emitter());
                    b.partial_persistence(Archive { shared }).build()
                })
                .build();
            let factory: &'static Factory = match built {
                Ok(f) => Box::leak(Box::new(f)),
                Err(e) => {
                    crate::gui::log(&format!("ara factory: {e:?}"));
                    return None;
                }
            };
            // SAFETY: the factory is leaked: it lives as long as the process
            let assoc = unsafe { CompanionFactory::from_raw(PLUGIN_ID, &*factory.as_raw()) }.ok()?;
            let entry = ClapAraEntry::new([assoc]).ok()?;
            Some(Published { factory, entry })
        })
        .as_ref()
}

/// the entry's get_factory for the ARA ids (null for others)
pub fn entry_factory(id: &str) -> *const c_void {
    match published() {
        Some(p) if p.entry.supports_factory_id(id) => p.entry.as_raw().cast(),
        _ => std::ptr::null(),
    }
}

/// the plug-in's get_extension for the ARA ids
pub unsafe fn plugin_extension(p: *const clap_sys::plugin::clap_plugin, id: *const c_char) -> *const c_void {
    clap_ara_get_extension(p.cast::<ClapPlugin>(), id)
}

// ---- the renderer: one per plug-in instance

/// One stretch of a region on the timeline, in the DAW's samples: sample `s` in lo..hi plays `samples` at
/// `src0 + (s - lo) * step` (linear between samples; exact when the rates match)
struct Part {
    lo: i64,
    hi: i64,
    src0: f64,
    step: f64,
    samples: Arc<Vec<f32>>,
}

pub struct Plan {
    parts: Vec<Part>,
}

impl Plan {
    /// the block starting at song sample `at`, every channel the same; silence where no region plays
    pub fn render(&self, outs: &mut [&mut [f32]], at: i64) {
        let n = outs.first().map_or(0, |o| o.len());
        for o in outs.iter_mut() {
            o.fill(0.0);
        }
        let Some((first, rest)) = outs.split_first_mut() else { return };
        for p in &self.parts {
            let (a, b) = (at.max(p.lo), (at + n as i64).min(p.hi));
            for s in a..b {
                let x = p.src0 + (s - p.lo) as f64 * p.step;
                let i = x.floor();
                let f = (x - i) as f32;
                let i = i as i64;
                let get = |i: i64| if i >= 0 { p.samples.get(i as usize).copied().unwrap_or(0.0) } else { 0.0 };
                let v = if f == 0.0 { get(i) } else { get(i) * (1.0 - f) + get(i + 1) * f };
                first[(s - at) as usize] += v;
            }
        }
        for o in rest.iter_mut() {
            o.copy_from_slice(first);
        }
    }
}

/// What a plug-in instance renders as an ARA playback renderer
pub struct Renderer {
    /// bound to a document as playback renderer: the track is replaced by the regions
    pub playing_regions: AtomicBool,
    /// bound to a document at all (any role): the editor works on its modifications, not on a capture
    pub bound: AtomicBool,
    /// the regions the DAW last selected (editor view), and those it gave the editor renderer
    selected: Mutex<Vec<u64>>,
    editor_regions: Mutex<Vec<u64>>,
    assigned: Mutex<Vec<u64>>,
    rate: AtomicU64,
    /// the newest plan for the audio thread, and every plan handed over until the audio thread let go of it
    slot: Mutex<Option<Arc<Plan>>>,
    kept: Mutex<Vec<Arc<Plan>>>,
    /// the interfaces handed to the DAW (their refs point at this renderer)
    instance: Mutex<Option<Box<ARAPlugInExtensionInstance>>>,
    /// the document its regions belong to, once it was given any (0: none yet)
    doc: AtomicUsize,
}

// SAFETY: the raw instance is only pointers to static interfaces and to this renderer
unsafe impl Send for Renderer {}
unsafe impl Sync for Renderer {}

impl Renderer {
    pub fn new() -> Arc<Renderer> {
        let r = Arc::new(Renderer {
            playing_regions: AtomicBool::new(false),
            bound: AtomicBool::new(false),
            selected: Mutex::new(Vec::new()),
            editor_regions: Mutex::new(Vec::new()),
            assigned: Mutex::new(Vec::new()),
            rate: AtomicU64::new(0f64.to_bits()),
            slot: Mutex::new(None),
            kept: Mutex::new(Vec::new()),
            instance: Mutex::new(None),
            doc: AtomicUsize::new(0),
        });
        RENDERERS.lock().unwrap().push(Arc::downgrade(&r));
        r
    }

    pub fn set_rate(&self, rate: f64) {
        self.rate.store(rate.to_bits(), Ordering::Relaxed);
        self.rebuild();
    }

    /// the plan made from the assigned regions and the model, handed to the audio thread
    pub fn rebuild(&self) {
        let rate = f64::from_bits(self.rate.load(Ordering::Relaxed));
        let assigned = self.assigned.lock().unwrap().clone();
        let mut parts = Vec::new();
        if rate > 0.0 {
            let m = model();
            for k in assigned {
                let Some(r) = m.regions.get(&k) else { continue };
                let Some(md) = m.mods.get(&r.modification) else { continue };
                let Some(src) = m.sources.get(&md.source) else { continue };
                let Some(samples) = md.render.clone().or_else(|| src.samples.clone()) else { continue };
                let lo = (r.start_play * rate).round() as i64;
                let hi = ((r.start_play + r.dur_play) * rate).round() as i64;
                let speed = if r.dur_play > 0.0 { r.dur_mod / r.dur_play } else { 1.0 };
                parts.push(Part { lo, hi, src0: (r.start_mod + (lo as f64 / rate - r.start_play) * speed) * src.rate, step: speed * src.rate / rate, samples });
            }
        }
        crate::gui::log(&format!("ara: plan of {} part(s) at {rate}", parts.len()));
        let plan = Arc::new(Plan { parts });
        let mut kept = self.kept.lock().unwrap();
        kept.push(plan.clone());
        *self.slot.lock().unwrap() = Some(plan.clone());
        kept.retain(|k| Arc::strong_count(k) > 1 || Arc::ptr_eq(k, &plan));
    }

    /// on the audio thread: the newest plan if one is waiting (never blocks)
    pub fn take_plan(&self) -> Option<Arc<Plan>> {
        self.slot.try_lock().ok().and_then(|mut s| s.take())
    }

    fn assign(&self, region: u64, on: bool) {
        {
            let mut a = self.assigned.lock().unwrap();
            a.retain(|k| *k != region);
            if on {
                a.push(region);
            }
        }
        self.rebuild();
    }

    /// the extension instance for a binding with these roles
    fn bind(self: &Arc<Self>, assigned: CompanionRoles) -> *const ARAPlugInExtensionInstance {
        let me = Arc::as_ptr(self) as *mut c_void;
        let has = |r: CompanionRoles| assigned.contains(r);
        let inst = Box::new(ARAPlugInExtensionInstance {
            structSize: std::mem::size_of::<ARAPlugInExtensionInstance>(),
            plugInExtensionRef: std::ptr::null_mut(),
            plugInExtensionInterface: std::ptr::null(),
            playbackRendererRef: if has(CompanionRoles::PLAYBACK_RENDERER) { me.cast() } else { std::ptr::null_mut() },
            playbackRendererInterface: if has(CompanionRoles::PLAYBACK_RENDERER) { &PLAYBACK.0 } else { std::ptr::null() },
            editorRendererRef: if has(CompanionRoles::EDITOR_RENDERER) { me.cast() } else { std::ptr::null_mut() },
            editorRendererInterface: if has(CompanionRoles::EDITOR_RENDERER) { &EDITOR_RENDERER.0 } else { std::ptr::null() },
            editorViewRef: if has(CompanionRoles::EDITOR_VIEW) { me.cast() } else { std::ptr::null_mut() },
            editorViewInterface: if has(CompanionRoles::EDITOR_VIEW) { &EDITOR_VIEW.0 } else { std::ptr::null() },
        });
        let p: *const ARAPlugInExtensionInstance = &*inst;
        *self.instance.lock().unwrap() = Some(inst);
        self.playing_regions.store(has(CompanionRoles::PLAYBACK_RENDERER), Ordering::Relaxed);
        self.bound.store(true, Ordering::Relaxed);
        p
    }

    /// the modification the editor should show when the user chose none: the selected region's, else one of the
    /// regions this instance renders, else the first there is
    pub fn suggested(&self) -> Option<u64> {
        let from = |v: &Mutex<Vec<u64>>| v.lock().unwrap().iter().find_map(|r| modification_of(*r));
        from(&self.selected).or_else(|| from(&self.editor_regions)).or_else(|| from(&self.assigned)).or_else(|| editable(self.document()).first().map(|e| e.0))
    }

    /// the document this instance works in, known from any region the DAW gave it (None: none given yet)
    pub fn document(&self) -> Option<usize> {
        let regions: Vec<u64> = [&self.selected, &self.editor_regions, &self.assigned].iter().flat_map(|v| v.lock().unwrap().clone()).collect();
        let found = {
            let m = model();
            regions.iter().find_map(|r| m.regions.get(r).and_then(|r| m.mods.get(&r.modification)).map(|md| md.doc))
        };
        if let Some(d) = found {
            self.doc.store(d, Ordering::Relaxed);
        }
        Some(self.doc.load(Ordering::Relaxed)).filter(|d| *d != 0)
    }
}

/// binds an instance's renderer to the DAW's ARA side: the adapter that answers the plug-in extension
pub unsafe fn attach(p: *const clap_sys::plugin::clap_plugin, renderer: &Arc<Renderer>) -> Option<ClapAraPluginAdapter> {
    let pubd = published()?;
    let assoc = CompanionFactory::from_raw(PLUGIN_ID, &*pubd.factory.as_raw()).ok()?;
    let processor = CompanionProcessorBinding::new([assoc], CompanionRoles::all()).ok()?;
    let r = renderer.clone();
    crate::gui::log(&format!("ara: plug-in {p:p} is instance {:p}", Arc::as_ptr(&r)));
    let adapter = ClapAraPluginAdapter::attach(p.cast::<ClapPlugin>(), processor, PLUGIN_ID, move |controller, known, assigned| {
        // a DAW that knows no roles (ARA 1 style) gets everything
        let roles = if known.is_empty() { CompanionRoles::all() } else { assigned };
        crate::gui::log(&format!("ara: instance {:p} bound to {controller:p}, roles {roles:?}", Arc::as_ptr(&r)));
        Ok(r.bind(roles))
    });
    match adapter {
        Ok(a) => Some(a),
        Err(e) => {
            crate::gui::log(&format!("ara attach: {e:?}"));
            None
        }
    }
}

// the renderer's interfaces (the ref is the Renderer)

unsafe fn renderer<'a>(r: *mut c_void) -> Option<&'a Renderer> {
    (r as *const Renderer).as_ref()
}

unsafe extern "C" fn add_region(r: ARAPlaybackRendererRef, region: ARAPlaybackRegionRef) {
    if let Some(r) = renderer(r.cast()) {
        r.assign(region as usize as u64, true);
    }
}

unsafe extern "C" fn remove_region(r: ARAPlaybackRendererRef, region: ARAPlaybackRegionRef) {
    if let Some(r) = renderer(r.cast()) {
        r.assign(region as usize as u64, false);
    }
}

unsafe extern "C" fn editor_add(r: ARAEditorRendererRef, region: ARAPlaybackRegionRef) {
    if let Some(r) = renderer(r.cast()) {
        r.editor_regions.lock().unwrap().push(region as usize as u64);
    }
}
unsafe extern "C" fn editor_remove(r: ARAEditorRendererRef, region: ARAPlaybackRegionRef) {
    if let Some(r) = renderer(r.cast()) {
        r.editor_regions.lock().unwrap().retain(|k| *k != region as usize as u64);
    }
}
unsafe extern "C" fn editor_sequence(_r: ARAEditorRendererRef, _s: ARARegionSequenceRef) {}
unsafe extern "C" fn view_selection(v: ARAEditorViewRef, s: *const ARAViewSelection) {
    let (Some(r), Some(s)) = (renderer(v.cast()), s.as_ref()) else { return };
    let regions = if s.playbackRegionRefs.is_null() { &[][..] } else { std::slice::from_raw_parts(s.playbackRegionRefs, s.playbackRegionRefsCount) };
    let v: Vec<u64> = regions.iter().map(|x| *x as usize as u64).collect();
    crate::gui::log(&format!("ara: selection of {} region(s)", v.len()));
    if !v.is_empty() {
        *r.selected.lock().unwrap() = v;
    }
}
unsafe extern "C" fn view_hide(_v: ARAEditorViewRef, _n: ARASize, _s: *const ARARegionSequenceRef) {}

struct Iface<T>(T);
// SAFETY: plain function tables
unsafe impl<T> Sync for Iface<T> {}

static PLAYBACK: Iface<ARAPlaybackRendererInterface> = Iface(ARAPlaybackRendererInterface {
    structSize: std::mem::size_of::<ARAPlaybackRendererInterface>(),
    addPlaybackRegion: Some(add_region),
    removePlaybackRegion: Some(remove_region),
});

static EDITOR_RENDERER: Iface<ARAEditorRendererInterface> = Iface(ARAEditorRendererInterface {
    structSize: std::mem::size_of::<ARAEditorRendererInterface>(),
    addPlaybackRegion: Some(editor_add),
    removePlaybackRegion: Some(editor_remove),
    addRegionSequence: Some(editor_sequence),
    removeRegionSequence: Some(editor_sequence),
});

static EDITOR_VIEW: Iface<ARAEditorViewInterface> = Iface(ARAEditorViewInterface {
    structSize: std::mem::size_of::<ARAEditorViewInterface>(),
    notifySelection: Some(view_selection),
    notifyHideRegionSequences: Some(view_hide),
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_archive_written_and_read_again() {
        let e = vec![("id-1".to_string(), "{\"notes\":[]}".to_string(), vec![0.0, 220.5]), ("二".to_string(), String::new(), vec![])];
        let b = write_archive(&e);
        assert_eq!(read_archive(&b), Some(e));
        for n in 0..b.len() {
            assert_eq!(read_archive(&b[..n]), None, "cut at {n}");
        }
        assert_eq!(read_archive(b"kotone-ara 1\n"), None);
    }

    #[test]
    fn archived_ids_matched_by_the_file_when_the_project_moved() {
        let ours = [(1, "/a/b/take.wav"), (2, "/a/b/other.wav"), (3, "x/dup.wav"), (4, "y/dup.wav")];
        assert_eq!(matching(&ours, "/a/b/take.wav"), Some(1));
        assert_eq!(matching(&ours, "take.wav"), Some(1));
        assert_eq!(matching(&ours, "C:\\songs\\other.wav"), Some(2));
        assert_eq!(matching(&ours, "dup.wav"), None, "two with that name: neither");
        assert_eq!(matching(&ours, "none.wav"), None);
        let mut p: HashMap<String, (String, Vec<f64>)> = HashMap::new();
        p.insert("/old/place/take.wav".into(), ("{}".into(), vec![1.0]));
        assert_eq!(take_pending(&mut p, "take.wav").map(|e| e.1), Some(vec![1.0]));
        assert!(p.is_empty());
    }

    #[test]
    fn the_menu_lists_only_the_document_of_the_instance() {
        // keys far from real heap addresses; two documents, each with its own source and modification
        let (doc_a, doc_b) = (0xd0c_a, 0xd0c_b);
        {
            let mut m = model();
            for (s, md, doc, name) in [(0xa1, 0xa2, doc_a, "a.wav"), (0xb1, 0xb2, doc_b, "b.wav")] {
                m.sources.insert(s, Source { name: name.into(), rate: 48000.0, channels: 1, len: 0, samples: None });
                m.mods.insert(md, Modification { source: s, persistent: name.into(), project: String::new(), f0: vec![], render: None, gen: 0, doc, notify: None, history: None });
            }
            m.regions.insert(0xa3, Region { modification: 0xa2, start_mod: 0.0, dur_mod: 1.0, start_play: 0.0, dur_play: 1.0 });
        }
        let r = Renderer::new();
        assert_eq!(r.document(), None, "no region yet");
        r.editor_regions.lock().unwrap().push(0xa3);
        assert_eq!(r.document(), Some(doc_a));
        let names = |l: Vec<(u64, String)>| l.into_iter().filter(|e| [0xa2, 0xb2].contains(&e.0)).map(|e| e.1).collect::<Vec<_>>();
        assert_eq!(names(editable(r.document())), ["a.wav"]);
        assert_eq!(names(editable(None)), ["a.wav", "b.wav"]);
        // the region gone (the DAW took it back): still that document
        r.editor_regions.lock().unwrap().clear();
        assert_eq!(r.document(), Some(doc_a));
        let mut m = model();
        for k in [0xa1, 0xa2, 0xa3, 0xb1, 0xb2] {
            m.sources.remove(&k);
            m.mods.remove(&k);
            m.regions.remove(&k);
        }
    }

    #[test]
    fn a_plan_plays_its_regions_in_place() {
        let samples = Arc::new((0..100).map(|i| i as f32).collect::<Vec<_>>());
        // region at song samples 10..20 playing source samples 50..60; another at half rate from 0
        let plan = Plan {
            parts: vec![
                Part { lo: 10, hi: 20, src0: 50.0, step: 1.0, samples: samples.clone() },
                Part { lo: 30, hi: 34, src0: 0.0, step: 0.5, samples },
            ],
        };
        let (mut l, mut r) = (vec![9.0; 40], vec![9.0; 40]);
        plan.render(&mut [&mut l, &mut r], 0);
        assert!(l[..10].iter().all(|v| *v == 0.0));
        assert_eq!(l[10..20], (50..60).map(|i| i as f32).collect::<Vec<_>>()[..]);
        assert_eq!(l[30..34], [0.0, 0.5, 1.0, 1.5]);
        assert_eq!(l, r);
        // a block starting inside the region
        let mut o = vec![0.0; 5];
        plan.render(&mut [&mut o], 18);
        assert_eq!(o, [58.0, 59.0, 0.0, 0.0, 0.0]);
    }
}
