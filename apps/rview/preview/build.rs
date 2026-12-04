fn main() {
    // link.exe asks for COM's DllGetClassObject and DllCanUnloadNow to be PRIVATE exports (left out of the
    // import library); rustc writes its own list of exports, so the advice cannot be followed and is silenced.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-cdylib-link-arg=/IGNORE:4104");
    }
}
