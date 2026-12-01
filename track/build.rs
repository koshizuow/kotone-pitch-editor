//! ncnn from NCNN_DIR (an install prefix: include/ncnn, lib/) and the small C++ shim that runs the network. A shared
//! ncnn (libncnn.so) is linked with an rpath (development); a static one (libncnn.a) goes into the program. With
//! MSVC, NCNN_DIR is expected to hold a static ncnn.lib (tools/build_ncnn_static.sh / .cmd), linked as it is.
fn main() {
    println!("cargo:rerun-if-changed=src/shim.cpp");
    println!("cargo:rerun-if-env-changed=NCNN_DIR");
    let dir = std::path::PathBuf::from(std::env::var("NCNN_DIR").expect("set NCNN_DIR to ncnn's install prefix"));
    let lib = dir.join("lib");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let mut cc = cc::Build::new();
    cc.cpp(true).file("src/shim.cpp").include(dir.join("include/ncnn"));
    if msvc {
        cc.flag("/std:c++17").flag("/EHsc").flag("/openmp");
    } else {
        cc.flag_if_supported("-std=c++17");
    }
    cc.compile("pe_ncnn_shim");
    println!("cargo:rustc-link-search=native={}", lib.display());
    if msvc {
        println!("cargo:rustc-link-lib=static=ncnn");
    } else if lib.join("libncnn.a").exists() {
        println!("cargo:rustc-link-lib=static=ncnn");
        for g in ["glslang", "glslang-default-resource-limits", "MachineIndependent", "OSDependent", "GenericCodeGen", "SPIRV"] {
            if lib.join(format!("lib{g}.a")).exists() {
                println!("cargo:rustc-link-lib=static={g}");
            }
        }
        println!("cargo:rustc-link-lib=stdc++");
    } else {
        println!("cargo:rustc-link-lib=dylib=ncnn");
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib.display());
        println!("cargo:rustc-link-lib=stdc++");
    }
}
