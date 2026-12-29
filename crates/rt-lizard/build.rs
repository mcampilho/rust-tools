//! Compiles the block compressors of LZ5 and Lizard (`c/`, see its `README.md`).

fn main() {
    println!("cargo:rerun-if-changed=c");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let base = || {
        let mut b = cc::Build::new();
        // The code is not ours, and neither are its warnings. Always optimized, or the tests would crawl.
        b.warnings(false).opt_level(2).define("NDEBUG", None);
        b
    };
    let mut lz5 = base();
    lz5.include("c/lz5").files(["c/lz5/lz5.c", "c/lz5/lz5hc.c"]);
    lz5.compile("rt_lz5");

    let mut lizard = base();
    lizard.include("c/lizard").file("c/lizard/lizard_compress.c");
    let entropy = ["entropy_common", "fse_compress", "fse_decompress", "hist", "huf_compress", "debug"];
    lizard.files(entropy.map(|f| format!("c/lizard/entropy/{f}.c")));
    // zstd has functions with the same names.
    if msvc {
        lizard.flag("/FIrename.h");
    } else {
        lizard.flag("-include").flag("rename.h");
    }
    lizard.compile("rt_lizard");
}
