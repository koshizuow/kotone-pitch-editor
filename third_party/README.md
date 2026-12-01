# Third-party sources

Four crates of [ara2-bridge](https://github.com/entrepeneur4lyf/ara2-bridge) (MIT OR Apache-2.0, see the LICENSE
files in each), taken whole from commit cbee810 (v0.3.0 and 14 commits after it, among them the companion's
handling of a DAW destroying the document controller before the plug-in instance). They are kept here, not fetched
from crates.io: the project is young, with one maintainer, and the crates.io 0.3.0 release differs from this commit.
They depend on each other by path; the plug-in crate uses them by path too.

Only `src/` of each is copied, with a Cargo.toml written for it (the upstream workspace's inherited fields filled
in); the upstream tests, examples, generators (`xtask`) and native conformance harnesses are not. Upstream's history
and those parts are mirrored privately, with the patch below as the branch `kotone`.

- `ara2-bridge-sys`, `ara2-bridge-core`: unchanged.
- `ara2-bridge-plugin`: one change, `ara2-bridge-plugin/kotone.patch`: `CreateContext::parent_key()`, the realtime
  key of the audio source a new audio modification belongs to, and of the audio modification a new playback region
  plays. Without it the document model is never told which source a modification edits, nor which modification a
  region plays.
- `ara2-bridge-companion`: unchanged sources, built for CLAP only. Its build script (which compiles the VST3 and
  Audio Unit shims against a locked SDK checkout) is left out, and so are the `host`, `vst3` and `audio-unit-v2`
  features: Kotone's VST3 comes from clap-wrapper, which forwards the CLAP ARA extensions.

Taking a newer upstream: copy each crate's `src/` from the new commit, apply `kotone.patch`, check that the
manifests' dependencies still match upstream's, and run `tests/hosts/aratesthost.sh` and the REAPER ARA tests.

Checked with Celemony's ARATestHost (`-clap`, ARA SDK 2.3) and REAPER (VST3 + ARA).
