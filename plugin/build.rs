//! With a shared ncnn (development) the plug-in and its tests find it by an rpath to NCNN_DIR/lib (a dependency's link
//! arguments do not reach this binary)
fn main() {
    println!("cargo:rerun-if-env-changed=NCNN_DIR");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if let (Ok(dir), false) = (std::env::var("NCNN_DIR"), msvc) {
        let lib = std::path::PathBuf::from(dir).join("lib");
        if !lib.join("libncnn.a").exists() {
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib.display());
        }
    }
}
