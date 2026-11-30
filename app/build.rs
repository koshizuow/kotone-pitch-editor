//! With a shared ncnn (development) the program finds it by an rpath to NCNN_DIR/lib (a dependency's link
//! arguments do not reach this binary)
fn main() {
    println!("cargo:rerun-if-env-changed=NCNN_DIR");
    if let Ok(dir) = std::env::var("NCNN_DIR") {
        let lib = std::path::PathBuf::from(dir).join("lib");
        if !lib.join("libncnn.a").exists() {
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib.display());
        }
    }
}
