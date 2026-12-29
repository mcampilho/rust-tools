//! rpack's file types for the Explorer integration of `rt-sys`
//! (`rt_sys::win::assoc`): "Open with rpack" on their context menu, and
//! rpack as their default app when asked.

pub use rt_sys::win::assoc::{list, open_default_apps, Error, Status};
use rt_sys::win::assoc::{Keys, Spec};

static SPEC: Spec = Spec {
    name: "rpack",
    description: "A small, fast, portable archiver.",
    exts: &[
        (".zip", "rpack.zip"),
        (".7z", "rpack.7z"),
        (".rar", "rpack.rar"),
        (".tar", "rpack.tar"),
        (".gz", "rpack.compressed"),
        (".tgz", "rpack.compressed"),
        (".bz2", "rpack.compressed"),
        (".tbz2", "rpack.compressed"),
        (".xz", "rpack.compressed"),
        (".txz", "rpack.compressed"),
        (".lzma", "rpack.compressed"),
        (".lz", "rpack.compressed"),
        (".tlz", "rpack.compressed"),
        (".zst", "rpack.compressed"),
        (".tzst", "rpack.compressed"),
        (".lz4", "rpack.compressed"),
        (".br", "rpack.compressed"),
        (".lz5", "rpack.compressed"),
        (".liz", "rpack.compressed"),
        (".lzo", "rpack.compressed"),
        (".z", "rpack.compressed"),
        (".taz", "rpack.compressed"),
        (".cab", "rpack.other"),
        (".arj", "rpack.other"),
        (".lzh", "rpack.other"),
        (".lha", "rpack.other"),
        (".ace", "rpack.other"),
        (".arc", "rpack.other"),
        (".zoo", "rpack.other"),
        (".cpio", "rpack.other"),
        (".rpm", "rpack.other"),
        (".deb", "rpack.other"),
        (".iso", "rpack.image"),
        (".wim", "rpack.image"),
    ],
    progids: &[
        ("rpack.zip", "ZIP Archive"),
        ("rpack.7z", "7z Archive"),
        ("rpack.rar", "RAR Archive"),
        ("rpack.tar", "TAR Archive"),
        ("rpack.compressed", "Compressed File"),
        ("rpack.other", "Archive"),
        ("rpack.image", "Disc Image"),
    ],
};

/// rpack's file types, for the Default app panel (`rt_ui::assoc`).
pub fn spec() -> &'static Spec {
    &SPEC
}

/// The supported extensions.
pub fn extensions() -> Vec<&'static str> {
    SPEC.exts.iter().map(|(e, _)| *e).collect()
}

pub fn status(exe: &str) -> Status {
    rt_sys::win::assoc::status(&SPEC, &Keys::user(SPEC.name), exe)
}

pub fn register(exe: &str, verb: &str) -> Result<(), Error> {
    rt_sys::win::assoc::register(&SPEC, &Keys::user(SPEC.name), exe, verb)
}

/// All the types but `.iso`: Windows opens those as a disc, which is worth more than looking inside.
/// Who wants it anyway picks it in the panel.
pub fn associate(exe: &str, verb: &str) -> Result<rt_sys::win::assoc::Defaults, Error> {
    let want: Vec<&str> = extensions().into_iter().filter(|e| *e != ".iso").collect();
    rt_sys::win::assoc::set_defaults(&SPEC, &Keys::user(SPEC.name), exe, verb, &want)
}

pub fn unregister() -> Result<(), Error> {
    rt_sys::win::assoc::unregister(&SPEC, &Keys::user(SPEC.name))
}
