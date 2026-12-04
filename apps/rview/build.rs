//! Embeds the application icon, version information and manifest into the
//! Windows executable (see `rt-build`). The icon is rendered from
//! `src/ui/appicon.rs`, so there is no binary asset in the repository.
//!
//! It also embeds the preview handler (`rview_preview.dll`, from `apps/rview/preview`) when `RT_EMBED` names it:
//! `dev.ps1 dist` and `release.yml` build that DLL first, with the same profile (`embed` in Cargo.toml). Without
//! it the embedded DLL is empty, and `--register` uses a `rview_preview.dll` beside the program, if any.

#[allow(dead_code)]
#[path = "src/ui/appicon.rs"]
mod appicon;

fn main() {
    rt_build::windows_resources(&rt_build::Resources {
        name: "rview",
        description: "rview Document Viewer",
        icon: appicon::render,
        icon_source: "src/ui/appicon.rs",
        manifest: true,
    });

    println!("cargo:rerun-if-env-changed=RT_EMBED");
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("rview_preview.dll");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    match std::env::var("RT_EMBED") {
        Ok(dll) if windows && !dll.is_empty() => {
            println!("cargo:rerun-if-changed={dll}");
            std::fs::copy(&dll, &out).unwrap_or_else(|e| panic!("RT_EMBED: cannot read {dll}: {e}"));
        }
        _ => std::fs::write(&out, b"").unwrap(),
    }
}
