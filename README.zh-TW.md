# Kotone（琴音）

錄好的人聲用的修音編輯器。Kotone 幫你找出每個音，怎麼修由你自己動手，不會自動修音。

[English](README.md)

![Kotone 的鋼琴捲簾：紅線是原唱的音高，藍線是往上移了半音的音，另一個長音的顫音減半](docs/images/editor.zh-TW.png)

**Kotone 還在早期預覽階段（0.1）。** 目前在 REAPER 和獨立視窗測試過，其他 DAW 還沒測。

## 功能

- **以音符為單位編輯。** 錄音會切成一個個音符排在鋼琴捲簾上，每個音的音高、顫音、漂移和音量都能單獨調整，
  音頭和音尾的音高變化（滑進來、掉下去）也能分開調；音符可以分割、合併，或在音高曲線上局部推拉。
- **邊拖邊聽。** 用音高工具點住音符，會聽到它現在的聲音；拖到每個新的半音時，會聽到移過去之後的聲音。
- **音符上的控制點。** 用音高工具時，滑鼠指到的音符上會出現小點：上排調開頭、微調音高、結尾，下排調音量、
  顫音、漂移，不用換工具。
- **只靠手動。** 不會幫你自動修正。拖曳時會貼齊半音，或貼齊你自己選的調（程式不會猜調）；按住 Alt 可以不貼齊，
  也能用鍵盤一次移 5 cent 或 1 cent。
- **沒改的地方完全不動。** 只有你改過的音會經過移調處理（自己寫的 TD-PSOLA），其他部分和原始錄音逐個取樣點相同。
- **在 DAW 裡用 ARA 2。** 在支援 ARA 的 DAW 裡當 VST3 外掛使用（已在 Windows 和 Linux 的 REAPER 7 測試），
  Kotone 會直接讀取音軌的聲音，打開視窗就能修。修音存在 DAW 的專案裡，不管視窗開著或關著，播放和輸出都聽得到。
- **擷取模式**：給沒有 ARA 的 DAW，以及 CLAP 外掛使用。先把要修的段落播進外掛，再開始修。
- **獨立視窗**：直接開 WAV 檔，修音可以存在錄音檔旁邊，也能匯出修好的 WAV。
- **音高偵測**用 RMVPE，在 CPU 上執行，不需要顯示卡。
- **介面支援繁體中文和英文**（跟著系統語言，也可以在選單切換）。

| | |
|---|---|
| ![顫音工具：一個長音的顫音調到 50 %](docs/images/vibrato.zh-TW.png) | ![右鍵選單：工具、縮放、語言、字體](docs/images/menu.zh-TW.png) |
| 顫音工具：上下拖曳調整顫音大小，雙擊壓平。 | 右鍵選單：工具、縮放、中央 C 標示、語言和字體。 |

## 系統需求

- **Windows** 10 或 11（x64）。
- **Linux** x86_64，glibc 2.39 以上（Ubuntu 24.04、Debian 13、Fedora 40 或更新的版本），X11 或 XWayland。
- 要用 ARA 的話：DAW 要支援 VST3 的 ARA 2。Linux 版 REAPER 只有 VST3 能用 ARA。

## 下載與安裝

到 [Releases](https://github.com/koshizuow/kotone-pitch-editor/releases) 下載 `kotone-版本-windows-x64.zip` 或
`kotone-版本-linux-x86_64.tar.gz`，解壓縮。

1. **音高模型。** 把 `kotone-models/` 裡面的檔案複製到 `%LOCALAPPDATA%\kotone\models`（Windows）或
   `~/.local/share/kotone/models`（Linux），讓 `rmvpe.ncnn.param` 直接放在這個資料夾裡。
2. **外掛。** 把 `Kotone.vst3` 複製到 `C:\Program Files\Common Files\VST3`（Windows）或 `~/.vst3`（Linux）。
   DAW 用 CLAP 的話：Windows 把 `CLAP\Kotone` 整個資料夾複製到 `C:\Program Files\Common Files\CLAP`，Linux 把
   `kotone.clap` 複製到 `~/.clap`。然後讓 DAW 重新掃描外掛。
3. **獨立視窗。** 在終端機執行 `kotone 錄音.wav`；Windows 也可以把 WAV 檔拖到 `kotone.exe` 上（`vcomp140.dll`
   要留在它旁邊）。

使用方式請看[使用說明](docs/guide.zh-TW.md)。

## 從原始碼建置

請看 [docs/development.md](docs/development.md)（英文）：原始碼的結構、在 Linux 和 Windows 上建置、測試
（包括自動操作 REAPER 和 Celemony ARATestHost 的測試），以及發行檔怎麼打包。

## 授權

Apache License 2.0（[LICENSE](LICENSE)）。第三方元件（ara2-bridge、VST3 SDK、CLAP、ncnn、RMVPE 權重、字體和
Rust crate）列在 [THIRD-PARTY.md](THIRD-PARTY.md)，各自的授權全文附在發行檔裡。
