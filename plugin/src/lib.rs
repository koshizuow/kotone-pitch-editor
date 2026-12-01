//! The pitch editor as a CLAP plug-in (capture mode), and the same as VST3 through clap-wrapper (free-audio's, built by
//! the clap-wrapper crate from its own copy of the sources): one plug-in, two formats. `engine`: the audio thread's part.
pub mod ara;
pub mod engine;
pub mod state;
pub mod clap;
pub mod gui;

// the VST3 entry (GetPluginFactory and the module functions), wrapping `clap_entry`
clap_wrapper::export_vst3!();
