//! The commands on a made-up installation under `target\rscoop-tests`.

use super::*;
use crate::registry::FakeRegistry;
use crate::tests::scratch;
use std::path::Path;

pub(super) fn write(root: &Path, relative: &str, text: &str) {
    let path = relative.split('/').fold(root.to_path_buf(), |p, part| p.join(part));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn app(root: &Path, name: &str, version: &str, info: &str) {
    for folder in [version, "current"] {
        write(root, &format!("apps/{name}/{folder}/scoop-manifest.json"), &format!(r#"{{"version":"{version}"}}"#));
        write(root, &format!("apps/{name}/{folder}/scoop-install.json"), info);
    }
}

/// An installation with two apps, one of them outdated and held.
fn installation(name: &str) -> std::path::PathBuf {
    let root = scratch(name);
    write(
        &root,
        "buckets/main/bucket/ripgrep.json",
        r#"{"version":"14.1.0","description":"Search tool","homepage":"https://example.org/rg/","license":"MIT","url":"u.zip","bin":["rg.exe",["sub\\x.exe","xx"]],"notes":"See $dir"}"#,
    );
    write(&root, "buckets/main/bucket/tool.json", r#"{"version":"2.0","url":"u.exe","depends":"ripgrep"}"#);
    app(&root, "ripgrep", "14.1.0", r#"{"architecture":"64bit","bucket":"main"}"#);
    app(&root, "tool", "1.0", r#"{"architecture":"32bit","bucket":"main","hold":true}"#);
    write(&root, "shims/rg.shim", &format!("path = \"{}\"\n", root.join("apps/ripgrep/current/rg.exe").display()));
    write(&root, "shims/rg.exe", "x");
    write(&root, "apps/ripgrep/current/rg.exe", "x");
    write(&root, "cache/ripgrep#14.1.0#abc.zip", "12345");
    root
}

/// (exit code, stdout, stderr)
pub(super) fn rscoop(root: &Path, args: &[&str]) -> (i32, String, String) {
    rscoop_on(root, args, &rt_scoop::system::FakeSystem::new(root.join("menu")))
}

/// The same, with the registry, Start menu and processes of `system`.
pub(super) fn rscoop_on(root: &Path, args: &[&str], system: &rt_scoop::system::FakeSystem) -> (i32, String, String) {
    rscoop_native(root, args, system, true)
}

/// `native`: false sets RSCOOP_NATIVE=0, which hands to Scoop what installs or removes apps.
pub(super) fn rscoop_native(root: &Path, args: &[&str], system: &rt_scoop::system::FakeSystem, native: bool) -> (i32, String, String) {
    rscoop_with(root, args, system, &[("RSCOOP_NATIVE", if native { "" } else { "0" })])
}

/// The same, with more variables.
pub(super) fn rscoop_with(
    root: &Path,
    args: &[&str],
    system: &rt_scoop::system::FakeSystem,
    extra: &[(&str, &str)],
) -> (i32, String, String) {
    rscoop_rooted(root, args, system, extra, true)
}

/// `by_option`: the root by `--root`, else by the `SCOOP` variable (as the
/// function of `hook` runs it).
pub(super) fn rscoop_rooted(
    root: &Path,
    args: &[&str],
    system: &rt_scoop::system::FakeSystem,
    extra: &[(&str, &str)],
    by_option: bool,
) -> (i32, String, String) {
    let mut all = vec!["--lang".to_string(), "en".into()];
    if by_option {
        all.extend(["--root".into(), root.display().to_string()]);
    }
    all.extend(args.iter().map(|a| a.to_string()));
    let line = command_line(&all).expect("a command");
    let registry = FakeRegistry::new();
    let vars = HashMap::from([
        ("USERPROFILE".to_string(), root.join("home").display().to_string()),
        // The shims of the installation, then the real programs (git, PowerShell).
        ("PATH".to_string(), format!("{};{}", root.join("shims").display(), std::env::var("PATH").unwrap_or_default())),
    ]);
    let mut vars = vars;
    if !by_option {
        vars.insert("SCOOP".into(), root.display().to_string());
    }
    vars.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    let outside = Outside { vars, exe: None, system_arch: Arch::X64, registry: &registry, system };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(line, outside, &mut out, &mut err);
    (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
}

#[test]
fn the_line_without_a_command_is_for_the_checker() {
    let words = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
    for checker in ["--json", "--root x --fix", "--version", "--lang pt", "--fix -h"] {
        assert_eq!(command_line(&words(checker)), None, "{checker}");
    }
    // Nothing, or -h first: the list of the commands, as Scoop's.
    assert_eq!(command_line(&[]).map(|l| l.command), Some("help".into()));
    let line = command_line(&words("--lang pt -h")).unwrap();
    assert_eq!((line.command.as_str(), line.lang.as_deref()), ("help", Some("pt")));
    let line = command_line(&words("--root=r --json List a --json")).unwrap();
    assert_eq!((line.command.as_str(), line.root.as_deref(), line.json), ("list", Some("r"), true));
    assert_eq!(line.args, ["a", "--json"]);
}

#[test]
fn what_installs_or_removes_apps_goes_to_scoop() {
    let native = |c: &str, a: &[&str]| is_native(c, &a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert!(native("list", &[]) && native("status", &["--local"]) && native("config", &["debug"]));
    assert!(native("bucket", &["list"]) && native("cache", &[]) && native("cache", &["git"]));
    assert!(native("update", &[]) && native("update", &["-q"]) && native("status", &[]) && native("cleanup", &["*"]));
    assert!(native("bucket", &["add", "x"]) && native("config", &["a", "b"]) && native("download", &["x"]));
    assert!(native("uninstall", &["x", "-p"]) && native("reset", &["*"]) && native("shim", &["add", "x", "y"]) && native("shim", &[]));
    assert!(
        native("install", &["x"])
            && native("update", &["x"])
            && native("update", &["*"])
            && native("update", &["-a"])
            && native("import", &["x"])
    );
    for (command, args) in [
        ("update", vec!["--help"]),
        ("uninstall", vec!["x", "Scoop"]),
        ("reset", vec!["--help"]),
        ("import", vec!["--help"]),
        ("config", vec!["--help"]),
        ("shim", vec!["alter", "x"]),
        ("scoop", vec!["list"]),
    ] {
        assert!(!native(command, &args), "{command} {args:?}");
    }
}

#[test]
fn list_status_and_search() {
    let root = installation("commands");
    let (code, out, _) = rscoop(&root, &["list"]);
    assert_eq!(code, 0);
    assert!(out.contains("ripgrep 14.1.0  main") && out.contains("Held package, 32bit"), "{out}");
    let (_, out, _) = rscoop(&root, &["list", "^too", "--json"]);
    let list = rt_scoop::json::parse(&out).unwrap();
    assert_eq!(list.items().len(), 1);
    assert_eq!(list.at(0).get("Info").str(), "Held package, 32bit");

    let (_, out, _) = rscoop(&root, &["status", "--local", "--json"]);
    let status = rt_scoop::json::parse(&out).unwrap();
    assert_eq!(status.items().len(), 1, "{out}");
    assert_eq!((status.at(0).get("Name").str(), status.at(0).get("Latest Version").str()), ("tool", "2.0"));
    assert_eq!(status.at(0).get("Info").str(), "Held package");

    // By name, then by the name of a program.
    let (code, out, _) = rscoop(&root, &["search", "RIP"]);
    assert!(code == 0 && out.contains("ripgrep 14.1.0  main"), "{out}");
    let (_, out, _) = rscoop(&root, &["search", "xx"]);
    assert!(out.contains("ripgrep") && out.contains("xx"), "{out}");
    let (code, _, err) = rscoop(&root, &["search", "nothing-like-it"]);
    assert!(code == 1 && err.contains("nothing-like-it"));
    assert_eq!(rscoop(&root, &["search", "("]).0, 1);
}

#[test]
fn search_and_list_the_same_with_the_index() {
    let root = installation("index");
    let system = rt_scoop::system::FakeSystem::new(root.join("menu"));
    let local = root.join("local").display().to_string();
    let run = |args: &[&str]| rscoop_with(&root, args, &system, &[("LOCALAPPDATA", local.as_str())]).1;
    let plain = |args: &[&str]| rscoop_with(&root, args, &system, &[("RSCOOP_INDEX", "0")]).1;
    for args in [&["search", "xx"][..], &["search", "^rg$"], &["list"], &["list", "--json"]] {
        // The first run fills the index, the second reads from it.
        assert_eq!(run(args), plain(args), "{args:?}");
        assert_eq!(run(args), plain(args), "{args:?}");
    }
    assert!(root.join("local/rscoop/index.db").is_file());
    // As in Scoop, a program found by an anchored query is shown only when
    // the text of the manifest matches too.
    assert!(!run(&["search", "^rg$"]).contains("ripgrep"));

    // Changed files are read again.
    write(&root, "buckets/main/bucket/ripgrep.json", r#"{"version":"15.0.0","bin":"other.exe"}"#);
    app(&root, "tool", "1.0", r#"{"architecture":"64bit","bucket":"main"}"#);
    let out = run(&["search", "other"]);
    assert!(out.contains("15.0.0") && out.contains("other.exe"), "{out}");
    assert!(!run(&["list"]).contains("Held"));
    assert_eq!(run(&["list", "--json"]), plain(&["list", "--json"]));
}

#[test]
fn one_app() {
    let root = installation("one-app");
    let (_, out, _) = rscoop(&root, &["info", "ripgrep"]);
    for part in ["Website", "https://example.org/rg", "Installed   : 14.1.0", "rg.exe | xx.exe", "See <root>"] {
        assert!(out.contains(part), "{part}: {out}");
    }
    let (_, out, _) = rscoop(&root, &["info", "tool", "--json"]);
    assert_eq!(rt_scoop::json::parse(&out).unwrap().get("Version").str(), "1.0 (Update to 2.0 available)");
    let (_, out, _) = rscoop(&root, &["cat", "ripgrep"]);
    assert!(out.starts_with("{\n    \"version\": \"14.1.0\","), "{out}");
    assert_eq!(rscoop(&root, &["prefix", "tool"]).1.trim_end(), root.join("apps").join("tool").join("current").display().to_string());
    assert_eq!(rscoop(&root, &["prefix", "absent"]).0, 1);
    let (_, out, _) = rscoop(&root, &["which", "rg"]);
    assert!(out.trim_end().ends_with(r"ripgrep\current\rg.exe"), "{out}");
    assert_eq!(rscoop(&root, &["which", "absent"]).0, 2);
    let (_, out, _) = rscoop(&root, &["depends", "tool", "--json"]);
    let deps = rt_scoop::json::parse(&out).unwrap();
    let names: Vec<&str> = deps.items().iter().map(|d| d.get("Name").str()).collect();
    assert_eq!(names, ["ripgrep", "tool"]);
}

#[test]
fn the_state_of_the_installation() {
    let root = installation("state");
    let (_, out, _) = rscoop(&root, &["cache", "show", "ripgrep"]);
    assert!(out.contains("ripgrep 14.1.0") && out.contains("Total: 1 files, 5 B"), "{out}");
    let (_, out, _) = rscoop(&root, &["bucket", "list", "--json"]);
    assert_eq!(rt_scoop::json::parse(&out).unwrap().at(0).get("Manifests").num(), Some(2.0));
    assert!(rscoop(&root, &["bucket", "known"]).1.starts_with("main\n"));
    let (_, out, _) = rscoop(&root, &["export"]);
    let export = rt_scoop::json::parse(&out).unwrap();
    assert_eq!(export.get("apps").items().len(), 2);
    assert_eq!(export.get("buckets").at(0).get("Name").str(), "main");
    assert!(rscoop(&root, &["config", "debug"]).1.contains("'debug' is not set"));
    let (code, out, _) = rscoop(&root, &["help"]);
    // No Scoop here: the commands of rscoop-cli, each in one line.
    assert!(code == 0 && out.lines().any(|l| l.starts_with("search ") && l.ends_with(" sco")), "{out}");
    assert!(out.lines().any(|l| l.starts_with("repair ") && l.contains("Fix what status shows ") && !l.contains("-y")), "{out}");
    // No Scoop in this made-up root, so nothing can be handed over.
    let (code, _, err) = rscoop(&root, &["install", "x"]);
    assert!(code == 1 && err.contains("There is no Scoop"), "{err}");
}

#[test]
fn checkup_is_scoops_and_full_adds_the_checks() {
    let root = installation("checkup");
    // No 7-Zip, innounp nor dark in this made-up installation.
    let (code, out, _) = rscoop(&root, &["checkup"]);
    assert_eq!(code, 0, "{out}");
    let seven = out.find("WARN  '7-Zip' is not installed!").unwrap();
    let inno = out.find("WARN  'Inno Setup Unpacker' is not installed!").unwrap();
    let dark = out.find("WARN  'dark' is not installed! It's required for unpacking installers created with the WiX Toolset.").unwrap();
    assert!(seven < inno && inno < dark, "{out}");
    assert!(out.trim_end().ends_with("potential problems."), "{out}");
    assert!(!out.contains("Scoop check\n"), "{out}");
    // `full`, and options alone as before, also run the checks.
    for args in [&["checkup", "full", "--checks", "roots", "--no-cache"][..], &["checkup", "--checks", "roots", "--no-cache"]] {
        let (_, out, err) = rscoop(&root, args);
        assert!(out.contains("Scoop check") && out.contains("Scoop roots"), "{out}{err}");
    }
}

#[test]
fn the_help_of_a_command_as_scoop_shows_it() {
    let root = installation("help");
    let script = "# Usage: scoop config [rm] name [value]\r\n# Summary: Get or set\r\n# Help: The file.\r\n#\r\n#   rm  Remove\r\n\r\nparam($name)\r\n";
    write(&root, "apps/scoop/current/libexec/scoop-config.ps1", script);
    write(&root, "shims/scoop-mine.ps1", "# Summary: Mine\nscoop list\n");
    let expected = "Usage: scoop config [rm] name [value]\n\nThe file.\n\n  rm  Remove\n\n";
    for args in [&["help", "config"][..], &["config", "-h"], &["config", "--help"], &["config", "/?"]] {
        let (code, out, _) = rscoop(&root, args);
        assert_eq!((code, out.as_str()), (0, expected), "{args:?}");
    }
    // An alias has no help; a command only rscoop-cli has, its own.
    assert_eq!(rscoop(&root, &["mine", "-h"]).1, "");
    let (code, out, _) = rscoop(&root, &["size", "-h"]);
    assert!(code == 0 && out.contains("rscoop-cli size"), "{out}");
}

#[test]
fn outdated_leaves_uses_size_unused_and_hook() {
    let root = installation("extras");
    for folder in ["1.0", "current"] {
        write(&root, &format!("apps/tool/{folder}/scoop-manifest.json"), r#"{"version":"1.0","depends":"ripgrep"}"#);
    }
    let (code, out, _) = rscoop(&root, &["outdated"]);
    assert!(code == 0 && out.contains("tool") && out.contains("2.0") && out.contains("Held package") && !out.contains("ripgrep"), "{out}");
    let (_, out, _) = rscoop(&root, &["--json", "outdated"]);
    assert_eq!(rt_scoop::json::parse(&out).unwrap().at(0).get("Latest").str(), "2.0");
    // tool needs ripgrep: only tool is a leaf, and it is what uses ripgrep.
    let (_, out, _) = rscoop(&root, &["leaves"]);
    assert!(out.contains("tool") && !out.contains("ripgrep"), "{out}");
    let (_, out, _) = rscoop(&root, &["uses", "ripgrep"]);
    assert!(out.contains("tool"), "{out}");
    let (_, out, _) = rscoop(&root, &["uses", "tool"]);
    assert!(out.contains("No installed app needs 'tool'."), "{out}");
    let (_, out, _) = rscoop(&root, &["--json", "size"]);
    let sizes = rt_scoop::json::parse(&out).unwrap();
    let ripgrep = sizes.items().iter().find(|s| s.get("Name").str() == "ripgrep").cloned().unwrap();
    assert_eq!(ripgrep.get("Cache"), &rt_scoop::json::Json::Num(5.0));
    assert!(matches!(ripgrep.get("Apps"), rt_scoop::json::Json::Num(n) if *n > 0.0));
    let (_, out, _) = rscoop(&root, &["bucket", "unused"]);
    assert!(out.contains("Every bucket has installed apps."), "{out}");
    write(&root, "buckets/spare/bucket/x.json", "{}");
    let (_, out, _) = rscoop(&root, &["bucket", "unused"]);
    assert_eq!(out.trim(), "spare");
    let (_, out, _) = rscoop(&root, &["hook"]);
    assert!(out.contains("function scoop {") && out.contains("rscoop-cli") && out.contains("@args"), "{out}");
}

#[test]
fn colours_only_when_asked_for() {
    let root = installation("colours");
    let (_, out, _) = rscoop(&root, &["list"]);
    assert!(!out.contains('\x1b'), "{out}");
    write(&root, "home/.config/scoop/config.json", r#"{"rscoop_color_output": true}"#);
    // Not a terminal (the tests catch the output): still no colours.
    let (_, out, _) = rscoop(&root, &["list"]);
    assert!(!out.contains('\x1b'), "{out}");
    let system = rt_scoop::system::FakeSystem::new(root.join("menu"));
    let forced = [("FORCE_COLOR", "1")];
    let (_, out, err) = rscoop_with(&root, &["list"], &system, &forced);
    let (_, json, _) = rscoop_with(&root, &["--json", "list"], &system, &forced);
    assert!(out.contains("\x1b[36mripgrep\x1b[0m") && out.contains("\x1b[32;1mName"), "{out}{err}");
    assert!(!json.contains('\x1b'), "{json}");
    // The help and the report of the checker too.
    let (_, out, _) = rscoop_with(&root, &["help"], &system, &forced);
    assert!(out.contains("\x1b[36mlist\x1b[0m"), "{out}");
    write(&root, "apps/scoop/current/libexec/scoop-list.ps1", "# Usage: scoop list [query]\n# Help: Options:\n#   -v  More\n");
    let (_, out, _) = rscoop_with(&root, &["list", "-h"], &system, &forced);
    assert_eq!(out, "\x1b[32;1mUsage:\x1b[0m scoop list [query]\n\n\x1b[32;1mOptions:\x1b[0m\n  \x1b[36m-v\x1b[0m  More\n\n");
    let (_, out, err) = rscoop_with(&root, &["checkup", "--checks", "current", "-q", "--no-cache"], &system, &forced);
    assert!(out.contains("\x1b[32;1m") && out.contains("\x1b[36m["), "{out}{err}");
    let (_, out, _) = rscoop_with(&root, &["checkup", "--checks", "current", "-q", "--no-cache"], &system, &[]);
    assert!(!out.contains('\x1b'), "{out}");
}
