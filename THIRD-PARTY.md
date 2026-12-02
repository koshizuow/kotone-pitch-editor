# Third-party components

Kotone itself is under the Apache License 2.0 (`LICENSE`). The programs and packages include the following; the
packages carry each licence text in `licenses/` (`rust-crates.txt`: every crate's, from `tools/crate_licenses.py`).

## In the programs

- **ara2-bridge** (`third_party/`, four crates, with one change described in `third_party/README.md`): MIT OR
  Apache-2.0. https://github.com/entrepeneur4lyf/ara2-bridge. It carries declarations from the **ARA SDK**
  (Celemony, Apache-2.0) and **CLAP** (MIT).
- **clap-wrapper** (the crate, with free-audio's clap-wrapper and a subset of the **VST3 SDK**): MIT OR Apache-2.0;
  clap-wrapper MIT; VST3 SDK 3.8 MIT (Steinberg Media Technologies GmbH). VST is a registered trademark of Steinberg
  Media Technologies GmbH.
- **ncnn** (Tencent), built into the programs, CPU only: BSD-3-Clause. https://github.com/Tencent/ncnn
- **vcomp140.dll** (Windows packages only): Microsoft's OpenMP runtime, from the Visual C++ Redistributable files that
  Visual Studio allows to be shipped with a program; the rest of the C and C++ runtime is linked in.
- **Typefaces** (`app/fonts/`): Source Han Sans TW (Adobe) and jf open huninn 2.1 (justfont), SIL Open Font License
  1.1; egui's built-in fonts (Ubuntu Font Licence 1.0, OFL 1.1, MIT).
- **Rust crates** (`Cargo.lock`): egui / eframe, cpal, hound and the rest, all under permissive licences
  (MIT, Apache-2.0, BSD, Zlib, ISC, Unicode-3.0, BSL-1.0, Unlicense, or a choice among them). Each crate's licence
  is in its source on crates.io.

## The pitch model (`kotone-models/`)

- `rmvpe.ncnn.param`, `rmvpe.ncnn.bin`: RMVPE (Wei et al., 2023, "RMVPE: A Robust Model for Vocal Pitch Estimation
  in Polyphonic Music"), the weights `rmvpe.pt` of the RVC project
  (https://huggingface.co/lj1995/VoiceConversionWebUI, MIT; sha256 6d62215f…ec193), converted to ncnn by
  `tools/export_rmvpe_ncnn.py` (pnnx), unchanged otherwise; published as the release `rmvpe-ncnn-v1` of
  https://github.com/koshizuow/models (provenance, check and checksums there). Licence text in the packages:
  `licenses/rmvpe-LICENSE-RVC.txt`. RMVPE's reference code: Apache-2.0 (https://github.com/Dream-High/RMVPE).

## The P0 prototype (Python, not in the packages)

Uses praat-parselmouth (GPL-3.0) and RVC's `rvc_rmvpe.py` (MIT), installed separately.
