//! Every word the editor shows, in Traditional Chinese (Taiwan) and English, in one place for whoever translates
//! next. Labels are kept to a word or two, as in the tools of this kind (Melodyne, Logic's Flex Pitch, OpenTune):
//! how a tool works goes in its tooltip, not on the screen (user 2026-12-01: too many words). The Taiwan terms follow
//! Apple's GarageBand zh-TW where it has them (還原／重做, 分割, 貼齊, 音調); `{}` is filled in order by `fill`.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lang {
    Zh,
    En,
}

impl Lang {
    /// the system's language: Chinese for a zh locale, else English
    pub fn system() -> Lang {
        match sys_locale::get_locale() {
            Some(l) if l.to_ascii_lowercase().starts_with("zh") => Lang::Zh,
            _ => Lang::En,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Zh => "zh",
            Lang::En => "en",
        }
    }

    pub fn from_code(c: &str) -> Option<Lang> {
        match c {
            "zh" => Some(Lang::Zh),
            "en" => Some(Lang::En),
            _ => None,
        }
    }

    pub fn text(self) -> &'static Text {
        match self {
            Lang::Zh => &ZH,
            Lang::En => &EN,
        }
    }
}

pub struct Text {
    /// the tools, with their key (1-6), and what each does (the tooltip)
    pub tools: [&'static str; 6],
    pub tool_tips: [&'static str; 6],
    pub analyzing: &'static str,
    pub processing: &'static str,
    pub notes: &'static str,
    pub saved: &'static str,
    pub save_failed: &'static str,
    pub exported: &'static str,
    pub export_failed: &'static str,
    pub open_failed: &'static str,
    pub output: &'static str,
    pub cant_play: &'static str,
    pub zoom_selection: &'static str,
    pub zoom_all: &'static str,
    pub middle_c3: &'static str,
    /// the menu's row that switches to the other language (written in that language)
    pub other_language: &'static str,
    /// the typefaces' names (the menu)
    pub font_sans: &'static str,
    pub font_rounded: &'static str,
    pub play_tip: &'static str,
    pub original: &'static str,
    pub edited: &'static str,
    pub listen_tip: &'static str,
    pub snap: &'static str,
    pub snap_tip: &'static str,
    pub key: &'static str,
    pub chromatic: &'static str,
    pub major: &'static str,
    pub minor: &'static str,
    pub undo: &'static str,
    pub redo: &'static str,
    pub undo_tip: &'static str,
    pub redo_tip: &'static str,
    pub save: &'static str,
    pub export: &'static str,
    pub export_tip: &'static str,
    pub cell_pitch: &'static str,
    pub cell_shift: &'static str,
    pub cell_vibrato: &'static str,
    pub cell_drift: &'static str,
    pub cell_volume: &'static str,
    /// the pitch tool's spots: the fine pitch, the start's and end's movement; the cell with both ends
    pub cell_fine: &'static str,
    pub cell_start: &'static str,
    pub cell_end: &'static str,
    pub cell_ends: &'static str,
    pub take_note: &'static str,
    pub bend: &'static str,
    pub selected: &'static str,
    /// the plug-in's strip
    pub transfer: &'static str,
    pub transferring: &'static str,
    pub transfer_tip: &'static str,
    pub daw: &'static str,
    /// ARA: the menu of the audio to edit, and the wait for the DAW's audio
    pub clip_tip: &'static str,
    pub waiting: &'static str,
}

pub static ZH: Text = Text {
    tools: ["1 音高", "2 顫音", "3 漂移", "4 音量", "5 分割", "6 推拉"],
    tool_tips: [
        "上下拖曳音符（Alt：不貼齊）；點住時會聽到這個音。音符上的小點：上排開頭、微調、結尾，下排音量、顫音、漂移",
        "上下拖曳調整顫音；雙擊壓平",
        "上下拖曳調整漂移；雙擊拉平",
        "上下拖曳調整音量；雙擊歸零",
        "點一下，在該處分割",
        "在曲線上拖曳；[ ] 調寬度，Delete 刪除",
    ],
    analyzing: "分析中…",
    processing: "處理中…",
    notes: "{} 個音",
    saved: "已存檔",
    save_failed: "存檔失敗：{}",
    exported: "已匯出 {}",
    export_failed: "匯出失敗：{}",
    open_failed: "無法開啟：{}",
    output: "輸出：{}",
    cant_play: "無法播放：{}",
    zoom_selection: "縮放到選取",
    zoom_all: "縮放到全部",
    middle_c3: "中央 C 標成 C3",
    other_language: "English",
    font_sans: "字體：思源黑體",
    font_rounded: "字體：粉圓",
    play_tip: "播放／停止（空白鍵）",
    original: "原音",
    edited: "修正後",
    listen_tip: "切換聽原音或修正後（B）",
    snap: "貼齊",
    snap_tip: "拖曳時貼齊半音或調內的音",
    key: "調",
    chromatic: "半音",
    major: "大調",
    minor: "小調",
    undo: "還原",
    redo: "重做",
    undo_tip: "還原（Ctrl+Z）",
    redo_tip: "重做（Ctrl+Shift+Z）",
    save: "存檔",
    export: "匯出",
    export_tip: "匯出修正後的聲音（WAV）",
    cell_pitch: "音高",
    cell_shift: "移動",
    cell_vibrato: "顫音",
    cell_drift: "漂移",
    cell_volume: "音量",
    cell_fine: "微調",
    cell_start: "開頭",
    cell_end: "結尾",
    cell_ends: "開頭／結尾",
    take_note: "原唱 {} · {}",
    bend: "推拉 {} · 寬 {}",
    selected: "已選 {} 個音",
    transfer: "擷取",
    transferring: "擷取中",
    transfer_tip: "打開後在 DAW 播放這一軌，播完再按一次",
    daw: "DAW",
    clip_tip: "要編輯的音訊（預設跟著 DAW 的選取）",
    waiting: "等待 DAW 的音訊…",
};

pub static EN: Text = Text {
    tools: ["1 Pitch", "2 Vibrato", "3 Drift", "4 Volume", "5 Split", "6 Bend"],
    tool_tips: [
        "Drag a note up or down (Alt: no snap); it sounds while held. The dots on a note: start, fine pitch, end above; volume, vibrato, drift below",
        "Drag to change the vibrato; double-click flattens it",
        "Drag to change the drift; double-click flattens it",
        "Drag to change the volume; double-click resets it",
        "Click to split the note there",
        "Drag on the curve; [ ] width, Delete removes",
    ],
    analyzing: "Analyzing…",
    processing: "Processing…",
    notes: "{} notes",
    saved: "Saved",
    save_failed: "Couldn't save: {}",
    exported: "Exported {}",
    export_failed: "Couldn't export: {}",
    open_failed: "Couldn't open: {}",
    output: "Output: {}",
    cant_play: "Can't play: {}",
    zoom_selection: "Zoom to Selection",
    zoom_all: "Zoom to All",
    middle_c3: "Middle C as C3",
    other_language: "中文",
    font_sans: "Font: Source Han Sans",
    font_rounded: "Font: jf open huninn",
    play_tip: "Play / Stop (Space)",
    original: "Original",
    edited: "Edited",
    listen_tip: "Hear the original or the edited take (B)",
    snap: "Snap",
    snap_tip: "Snap to semitones or to the key while dragging",
    key: "Key",
    chromatic: "Chromatic",
    major: "major",
    minor: "minor",
    undo: "Undo",
    redo: "Redo",
    undo_tip: "Undo (Ctrl+Z)",
    redo_tip: "Redo (Ctrl+Shift+Z)",
    save: "Save",
    export: "Export",
    export_tip: "Export the edited take (WAV)",
    cell_pitch: "Pitch",
    cell_shift: "Shift",
    cell_vibrato: "Vibrato",
    cell_drift: "Drift",
    cell_volume: "Volume",
    cell_fine: "Fine",
    cell_start: "Start",
    cell_end: "End",
    cell_ends: "Start / End",
    take_note: "Take {} · {}",
    bend: "Bend {} · width {}",
    selected: "{} notes selected",
    transfer: "Transfer",
    transferring: "Transferring",
    transfer_tip: "Turn on, play the track in the DAW, then turn off",
    daw: "DAW",
    clip_tip: "The audio to edit (follows the DAW's selection unless chosen here)",
    waiting: "Waiting for the DAW's audio…",
};

/// `s` with each `{}` replaced by the next of `args`
pub fn fill(s: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    let mut rest = s;
    let mut i = 0;
    while let Some(p) = rest.find("{}") {
        out.push_str(&rest[..p]);
        if let Some(a) = args.get(i) {
            out.push_str(&a.to_string());
        }
        i += 1;
        rest = &rest[p + 2..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// both languages fill the same places: every string has as many `{}` in one as in the other
    #[test]
    fn both_languages_have_the_same_blanks() {
        let n = |s: &str| s.matches("{}").count();
        let pairs = |t: &'static Text| {
            vec![t.notes, t.save_failed, t.exported, t.export_failed, t.open_failed, t.output, t.cant_play, t.take_note, t.bend, t.selected]
        };
        for (a, b) in pairs(&ZH).into_iter().zip(pairs(&EN)) {
            assert_eq!(n(a), n(b), "{a} / {b}");
        }
        assert_eq!(fill("{} · {}", &[&1, &"x"]), "1 · x");
    }
}
