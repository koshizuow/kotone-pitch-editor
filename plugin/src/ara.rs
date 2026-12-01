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
    ApiGeneration, AraError, AudioModificationProperties, FilterSelection, RestoreFilter, StoreFilter, AudioSourceProperties, DocumentProperties,
    MusicalContextProperties, PlaybackRegionProperties, RegionSequenceProperties,
};
use ara2_bridge_plugin::{
    AudioModifications, AudioSources, CreateContext, DocumentLifecycle, Factory, FactoryBuilder, HostContentScope,
    MusicalContexts, PartialPersistence, Persistence, PlaybackRegions, PluginBuilder, RegionSequences,
};
use ara2_bridge_sys::*;
use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, Weak};

/// the CLAP plug-in's id; the ARA factory is published for it
pub const PLUGIN_ID: &str = "kotone.pitch-editor";

// ---- the model: every document's objects, by reference

struct Source {
    rate: f64,
    channels: usize,
    len: usize,
    /// the samples, mixed to mono, once the DAW allowed reading them
    samples: Option<Arc<Vec<f32>>>,
}

struct Modification {
    source: u64,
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

/// One document controller's delegate. The objects live in MODEL; each state here is the object's key.
pub struct Doc {
    generation: ApiGeneration,
    /// the keys this document made (removed from MODEL with it)
    mine: Vec<u64>,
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
        let mut m = model();
        for k in self.mine.drain(..) {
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
        let s = Source { rate: p.sample_rate(), channels: p.channel_count().max(1) as usize, len: p.sample_count().max(0) as usize, samples: None };
        model().sources.insert(k, s);
        self.mine.push(k);
        Ok(k)
    }

    fn update_audio_source(&mut self, k: &mut u64, p: AudioSourceProperties, _h: &HostContentScope<'_, '_>) -> Result<(), AraError> {
        let mut m = model();
        if let Some(s) = m.sources.get_mut(k) {
            let (rate, channels, len) = (p.sample_rate(), p.channel_count().max(1) as usize, p.sample_count().max(0) as usize);
            if (rate, channels, len) != (s.rate, s.channels, s.len) {
                // other audio: read again when the DAW next allows it
                *s = Source { rate, channels, len, samples: None };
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
        changed();
        Ok(())
    }

    fn destroy_audio_source(&mut self, k: u64, _h: &HostContentScope<'_, '_>) {
        model().sources.remove(&k);
    }
}

impl AudioModifications for Doc {
    type AudioModification = u64;

    fn create_audio_modification(&mut self, context: &CreateContext, _p: AudioModificationProperties) -> Result<u64, AraError> {
        let k = key(context)?;
        let source = context.parent_key().ok_or(AraError::InvalidState("modification without a source"))?;
        model().mods.insert(k, Modification { source });
        self.mine.push(k);
        Ok(k)
    }

    fn clone_audio_modification(&mut self, context: &CreateContext, _from: &u64, p: AudioModificationProperties) -> Result<u64, AraError> {
        self.create_audio_modification(context, p)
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
        self.mine.push(k);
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

/// The archive: only a header for now (ARA wants something written); the edits will be kept here per modification
struct Nothing;

const ARCHIVE: &[u8] = b"kotone-ara 1\n";

impl Persistence for Nothing {
    fn restore_document(&mut self, _bytes: &[u8]) -> Result<(), AraError> {
        Ok(())
    }
    fn store_document(&mut self) -> Result<Vec<u8>, AraError> {
        Ok(ARCHIVE.to_vec())
    }
}

/// some of the document (copy and paste between documents, a track exported): the same
impl PartialPersistence for Nothing {
    fn restore_objects(&mut self, _f: &FilterSelection<RestoreFilter>, _bytes: &[u8]) -> Result<(), AraError> {
        Ok(())
    }
    fn store_objects(&mut self, _f: &FilterSelection<StoreFilter>) -> Result<Vec<u8>, AraError> {
        Ok(ARCHIVE.to_vec())
    }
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
                .display("Kotone", "Kotone", "https://kotone.invalid", env!("CARGO_PKG_VERSION"))
                .generations(ApiGeneration::V2Final, ApiGeneration::V23Final)
                .document_controller(|| PluginBuilder::new(Doc { generation: ApiGeneration::V2Final, mine: Vec::new() }).partial_persistence(Nothing).build())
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
    assigned: Mutex<Vec<u64>>,
    rate: AtomicU64,
    /// the newest plan for the audio thread, and every plan handed over until the audio thread let go of it
    slot: Mutex<Option<Arc<Plan>>>,
    kept: Mutex<Vec<Arc<Plan>>>,
    /// the interfaces handed to the DAW (their refs point at this renderer)
    instance: Mutex<Option<Box<ARAPlugInExtensionInstance>>>,
}

// SAFETY: the raw instance is only pointers to static interfaces and to this renderer
unsafe impl Send for Renderer {}
unsafe impl Sync for Renderer {}

impl Renderer {
    pub fn new() -> Arc<Renderer> {
        let r = Arc::new(Renderer {
            playing_regions: AtomicBool::new(false),
            assigned: Mutex::new(Vec::new()),
            rate: AtomicU64::new(0f64.to_bits()),
            slot: Mutex::new(None),
            kept: Mutex::new(Vec::new()),
            instance: Mutex::new(None),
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
                let Some(samples) = src.samples.clone() else { continue };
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
        p
    }
}

/// binds an instance's renderer to the DAW's ARA side: the adapter that answers the plug-in extension
pub unsafe fn attach(p: *const clap_sys::plugin::clap_plugin, renderer: &Arc<Renderer>) -> Option<ClapAraPluginAdapter> {
    let pubd = published()?;
    let assoc = CompanionFactory::from_raw(PLUGIN_ID, &*pubd.factory.as_raw()).ok()?;
    let processor = CompanionProcessorBinding::new([assoc], CompanionRoles::all()).ok()?;
    let r = renderer.clone();
    let adapter = ClapAraPluginAdapter::attach(p.cast::<ClapPlugin>(), processor, PLUGIN_ID, move |_controller, known, assigned| {
        // a DAW that knows no roles (ARA 1 style) gets everything
        let roles = if known.is_empty() { CompanionRoles::all() } else { assigned };
        crate::gui::log(&format!("ara: bound, roles {roles:?}"));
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

unsafe extern "C" fn editor_region(_r: ARAEditorRendererRef, _region: ARAPlaybackRegionRef) {}
unsafe extern "C" fn editor_sequence(_r: ARAEditorRendererRef, _s: ARARegionSequenceRef) {}
unsafe extern "C" fn view_selection(_v: ARAEditorViewRef, _s: *const ARAViewSelection) {}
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
    addPlaybackRegion: Some(editor_region),
    removePlaybackRegion: Some(editor_region),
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
