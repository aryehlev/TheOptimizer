//! Compiles the kernels of Bun's DEFLATE compressor (highway_deflate.cpp, as
//! it is in Bun) and the three files of Highway that they need, with the
//! flags of Bun's release build.
use std::env;
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
    let highway = root.join("highway");
    let kernels = root.join("cxx");
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++23")
        .opt_level(3)
        .pic(true)
        .warnings(false)
        .define("HWY_STATIC_DEFINE", None)
        .define("HWY_DISABLED_TARGETS", "HWY_ALL_SVE-HWY_SVE2_128")
        .define("NDEBUG", None)
        .flag("-fno-exceptions")
        .flag("-fno-rtti")
        .flag("-fmath-errno")
        .include(&highway)
        .include(highway.join("hwy"))
        .include(&kernels)
        .file(kernels.join("highway_deflate.cpp"));
    for file in ["abort.cc", "per_target.cc", "targets.cc"] {
        build.file(highway.join("hwy").join(file));
    }
    match arch.as_str() {
        "aarch64" => {
            build.flag("-march=armv8-a+crc");
        }
        "x86_64" => {
            build.flag("-march=nehalem");
            build.flag_if_supported("-mbranches-within-32B-boundaries");
            build.flag_if_supported("-fstack-clash-protection");
        }
        _ => {}
    }
    build.compile("bun_deflate_kernels");
    println!("cargo:rerun-if-changed={}", kernels.join("highway_deflate.cpp").display());
    println!("cargo:rerun-if-env-changed=CXX");
}
