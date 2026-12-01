# Third-party sources

Two crates of [ara2-bridge](https://github.com/entrepeneur4lyf/ara2-bridge) (MIT OR Apache-2.0, see the LICENSE
files in each), taken from commit cbee810 (v0.3.0 and 14 commits after it, among them the companion's handling of a
DAW destroying the document controller before the plug-in instance). They replace the crates.io 0.3.0 releases through
`[patch.crates-io]` in the workspace's Cargo.toml; ara2-bridge-sys and ara2-bridge-core come from crates.io
(the same sources as at cbee810). The upstream tests are not copied.

- `ara2-bridge-plugin`: one change, `kotone.patch`: `CreateContext::parent_key()`, the realtime key of the audio
  source a new audio modification belongs to, and of the audio modification a new playback region plays. Without it
  the document model is never told which source a modification edits, nor which modification a region plays.
- `ara2-bridge-companion`: unchanged sources, built for CLAP only. Its build script (which compiles the VST3 and
  Audio Unit shims against a locked SDK checkout) is left out, and so are the `host`, `vst3` and `audio-unit-v2`
  features: Kotone's VST3 comes from clap-wrapper, which forwards the CLAP ARA extensions.

Checked with Celemony's ARATestHost (`-clap`, ARA SDK 2.3).
