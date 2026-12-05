//! `shim`, `reset` and `uninstall` on made-up installations, with the
//! registry, Start menu and processes of a [`FakeSystem`]. The scripts of
//! manifests run in a real PowerShell, over a made-up Scoop library that
//! notes what it is asked.

use super::tests::{rscoop_native, rscoop_on, write};
use crate::tests::scratch;
use rt_scoop::system::{FakeSystem, Process};
use std::path::{Path, PathBuf};

/// The header of a program, enough for the subsystem (2: with a window).
fn exe(subsystem: u16) -> Vec<u8> {
    let mut e = vec![0u8; 0x200];
    e[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    e[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
    e[0xDC..0xDE].copy_from_slice(&subsystem.to_le_bytes());
    e
}

/// The made-up library: the functions the host calls, writing to notes.txt.
const LIB: &str = r#"
Add-Content -Path "$env:SCOOP\sessions.txt" -Value $PID
function appdir($app, $global) { "$env:SCOOP\apps\$app" }
function versiondir($app, $version, $global) { "$(appdir $app $global)\$version" }
function persistdir($app, $global) { "$env:SCOOP\persist\$app" }
function installed_manifest($app, $version, $global) { Get-Content "$(versiondir $app $version $global)\scoop-manifest.json" -Raw | ConvertFrom-Json }
function install_info($app, $version, $global) { Get-Content "$(versiondir $app $version $global)\scoop-install.json" -Raw | ConvertFrom-Json }
function Note($text) { Add-Content -Path "$env:SCOOP\notes.txt" -Value $text }
function Invoke-HookScript($HookType, $Manifest, $ProcessorArchitecture) {
    $script = $Manifest.$HookType
    if ($script) { Invoke-Command ([scriptblock]::Create($script -join "`r`n")) }
}
function Invoke-Installer($Path, $Name, $Manifest, $ProcessorArchitecture, $AppName, [switch]$Global, [switch]$Uninstall) {
    Note "installer $Path $ProcessorArchitecture $Uninstall"
}
function Get-Manifest($query) {
    $bucket, $name = $query -split '/'
    $m = Get-Content "$env:SCOOP\buckets\$bucket\bucket\$name.json" -Raw | ConvertFrom-Json
    return $name, $m, $bucket, $null
}
function Split-PathLikeEnvVar {
    param([string[]]$Pattern, [string]$Path)
    if ($null -eq $Path -and $Path -eq '') { return $null, $null }
    $splitPattern = $Pattern.Split(';', [System.StringSplitOptions]::RemoveEmptyEntries)
    $splitPath = $Path.Split(';', [System.StringSplitOptions]::RemoveEmptyEntries)
    $inPath = @()
    foreach ($p in $splitPattern) {
        $inPath += $splitPath.Where({ $_ -like $p })
        $splitPath = $splitPath.Where({ $_ -notlike $p })
    }
    return ($inPath -join ';'), ($splitPath -join ';')
}
function manifest($app, $bucket, $url) { (Get-Manifest "$bucket/$app")[1] }
function Invoke-Extraction($Path, $Name, $Manifest, $ProcessorArchitecture) { Note "extract $($Name -join ',') $ProcessorArchitecture" }
"#;

/// An app `tool` with two versions installed (`current` on 2.0), another
/// app `other` whose shim `tool` was replaced, and Scoop's `shim.exe`.
fn installation(name: &str) -> PathBuf {
    let root = scratch(name);
    let core = at(&root, "apps/scoop/current");
    write(&core, "bin/scoop.ps1", "Add-Content -Path (Join-Path $env:SCOOP 'handed.txt') -Value ($args -join ' ')\n");
    write(&core, "lib/core.ps1", LIB);
    std::fs::create_dir_all(core.join("supporting/shims/kiennq")).unwrap();
    std::fs::write(core.join("supporting/shims/kiennq/shim.exe"), exe(3)).unwrap();
    let manifest = |version: &str| {
        format!(
            r#"{{"version":"{version}","bin":["tool.exe",["tool.exe","tl","--from $dir"]],"shortcuts":[["tool.exe","Tools\\Tool"]],
            "env_add_path":"bin","env_set":{{"TOOL_HOME":"$dir","TOOL_DATA":"$persist_dir\\d"}},"persist":["data","conf.ini"],
            "pre_uninstall":"Note \"pre $cmd $app $version $global\"","post_uninstall":"Note \"post $dir\"","uninstaller":{{"script":"x"}}}}"#
        )
    };
    for version in ["1.0", "2.0"] {
        let dir = at(&root, "apps/tool").join(version);
        write(&dir, "scoop-manifest.json", &manifest(version));
        write(&dir, "scoop-install.json", r#"{"architecture":"64bit","bucket":"main"}"#);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("tool.exe"), exe(2)).unwrap();
        write(&dir, "conf.ini", &format!("conf {version}"));
    }
    crate::sys::make_junction(&at(&root, "apps/tool/current").display().to_string(), &at(&root, "apps/tool/2.0").display().to_string())
        .unwrap();
    let other = at(&root, "apps/other/1.0");
    write(&other, "scoop-manifest.json", r#"{"version":"1.0","bin":"tool.exe"}"#);
    write(&other, "scoop-install.json", r#"{"architecture":"64bit","bucket":"main"}"#);
    std::fs::write(other.join("tool.exe"), exe(3)).unwrap();
    write(&root, "shims/tool.shim", &format!("path = \"{}\"\r\n", other.join("tool.exe").display()));
    std::fs::write(at(&root, "shims/tool.exe"), exe(3)).unwrap();
    root
}

/// `root` and a relative path written with `/`.
fn at(root: &Path, relative: &str) -> PathBuf {
    relative.split('/').fold(root.to_path_buf(), |p, part| p.join(part))
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

#[test]
fn reset_links_shims_shortcuts_variables_and_persisted_data() {
    let root = installation("reset");
    let system = FakeSystem::new(root.join("menu"));
    let (code, out, err) = rscoop_on(&root, &["reset", "tool@1.0"], &system);
    assert_eq!(code, 0, "{out}{err}");
    let current = at(&root, "apps/tool/current");
    assert_eq!(read(&current.join("conf.ini")), "conf 1.0", "{out}");
    let shims = root.join("shims");
    assert_eq!(read(&shims.join("tool.shim")), format!("path = \"{}\"\r\n", current.join("tool.exe").display()));
    assert_eq!(
        read(&shims.join("tl.shim")),
        format!("path = \"{}\"\r\nargs = --from {}", current.join("tool.exe").display(), current.display())
    );
    assert_eq!(rt_scoop::shims::pe_subsystem(&shims.join("tool.exe")), 2);
    assert!(out.contains("Making ") && out.contains("Creating shim for 'tl'."), "{out}");
    assert!(at(&root, "menu/user/Programs/Scoop Apps/Tools/Tool.lnk").is_file());
    let path = system.var("PATH", false).unwrap();
    assert!(path.starts_with(&format!("{};{}", current.join("bin").display(), shims.display())), "{path}");
    assert_eq!(system.var("TOOL_HOME", false), Some(current.display().to_string()));
    assert_eq!(system.var("TOOL_DATA", false), Some(format!("{}\\d", at(&root, "persist/tool").display())));
    // The data went to persist, and is linked back.
    let persist = at(&root, "persist/tool");
    assert_eq!(read(&persist.join("conf.ini")), "conf 1.0");
    assert!(persist.join("data").is_dir() && at(&root, "apps/tool/1.0/data").is_dir());
    assert_eq!(rt_scoop::disk::link_count(&at(&root, "apps/tool/1.0/conf.ini")), 2);

    // Back to 2.0: its own file is kept aside, the persisted one is used.
    let (code, out, err) = rscoop_on(&root, &["reset", "tool@2.0"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(read(&current.join("conf.ini")), "conf 1.0");
    assert_eq!(read(&at(&root, "apps/tool/2.0/conf.ini.original")), "conf 2.0");
    // PATH once, at the front.
    let path = system.var("PATH", false).unwrap();
    assert_eq!(path.matches(&current.join("bin").display().to_string()).count(), 1, "{path}");
    assert_eq!(rscoop_on(&root, &["reset", "none"], &system).0, 0);
}

#[test]
fn uninstall_runs_the_scripts_and_puts_back_the_other_apps_shim() {
    let root = installation("uninstall");
    let system = FakeSystem::new(root.join("menu"));
    let (code, out, err) = rscoop_on(&root, &["reset", "tool"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("installed from other"), "{err}");
    assert!(at(&root, "shims/tool.shim.other").is_file());

    let (code, out, err) = rscoop_on(&root, &["uninstall", "tool", "--purge"], &system);
    assert_eq!(code, 0, "{out}{err}");
    let notes = read(&root.join("notes.txt"));
    let v2 = at(&root, "apps/tool/2.0");
    assert_eq!(notes, format!("pre uninstall tool 2.0 False\r\ninstaller {} 64bit True\r\npost {}\r\n", v2.display(), v2.display()));
    assert!(!at(&root, "apps/tool").exists() && !at(&root, "persist/tool").exists(), "{out}");
    // The shim of the other app is back; this one's are gone.
    let shims = root.join("shims");
    assert!(read(&shims.join("tool.shim")).contains(r"apps\other\1.0\tool.exe"));
    assert!(!shims.join("tl.shim").exists() && !shims.join("tl.exe").exists());
    assert!(!at(&root, "menu/user/Programs/Scoop Apps/Tools/Tool.lnk").exists());
    assert_eq!(system.var("TOOL_HOME", false), None);
    assert!(!system.var("PATH", false).unwrap_or_default().contains(r"apps\tool"));
    assert!(out.contains("'tool' was uninstalled.") && out.contains("Removing older version (1.0)."), "{out}");
}

#[test]
fn from_the_hook_scoop_runs_in_the_session_what_needs_powershell() {
    use super::tests::{rscoop_rooted, rscoop_with};
    let hooked =
        |root: &std::path::Path, args: &[&str], system: &FakeSystem| rscoop_rooted(root, args, system, &[("RSCOOP_HOOK", "1")], false);
    let root = installation("hook");
    let system = FakeSystem::new(root.join("menu"));
    let hook = [("RSCOOP_HOOK", "1")];
    // Handed over: nothing started, the function is told to run Scoop (98).
    let (code, out, err) = hooked(&root, &["shim", "alter", "tool"], &system);
    assert_eq!((code, out.as_str()), (super::delegate::IN_SESSION, ""), "{err}");
    assert!(!at(&root, "handed.txt").exists());
    // An app with scripts to remove: the whole uninstall is Scoop's there, untouched here.
    let (code, _, err) = hooked(&root, &["uninstall", "tool"], &system);
    assert_eq!(code, super::delegate::IN_SESSION, "{err}");
    assert!(at(&root, "apps/tool/2.0").is_dir() && !at(&root, "notes.txt").exists());
    // An import with an app that has scripts: all of it is Scoop's there.
    write(&root, "buckets/main/bucket/scripted.json", r#"{"version":"1.0","url":"https://example.org/s.exe","post_install":"Note s"}"#);
    let scoopfile = at(&root, "scoopfile.json");
    write(
        &root,
        "scoopfile.json",
        r#"{"config":{"debug":true},"buckets":[{"Name":"main","Source":"x"}],"apps":[{"Name":"scripted","Source":"main","Info":""}]}"#,
    );
    let (code, _, err) = hooked(&root, &["import", &scoopfile.display().to_string()], &system);
    assert_eq!(code, super::delegate::IN_SESSION, "{err}");
    assert!(!at(&root, "apps/scripted").exists());
    // What needs no PowerShell is still done here.
    let (code, out, err) = hooked(&root, &["reset", "tool"], &system);
    assert_eq!(code, 0, "{out}{err}");
    // With --root the function cannot pass it: handed over as before.
    let (code, _, _) = rscoop_with(&root, &["shim", "alter", "tool"], &system, &hook);
    assert_ne!(code, super::delegate::IN_SESSION);
    assert!(read(&at(&root, "handed.txt")).contains("shim alter tool"));
    // The hook defines `scoop` and `sco`, and runs Scoop on 98.
    let (_, out, _) = rscoop_with(&root, &["hook"], &system, &[]);
    assert!(out.contains("function sco {") && out.contains("$LASTEXITCODE -eq 98") && out.contains("scoop.ps1"), "{out}");
    // `sco` is rscoop-cli's line as it is (`sco --version`), not `scoop`'s.
    let sco = &out[out.find("function sco {").unwrap()..];
    assert!(sco.contains("try { & ") && sco.contains(" @args }") && !sco.contains(" scoop @args"), "{sco}");
}

#[test]
fn uninstall_leaves_a_running_app_and_hands_scoop_itself_over() {
    let root = installation("uninstall-running");
    let system = FakeSystem::new(root.join("menu"));
    *system.running.borrow_mut() = vec![Process { id: 42, name: "tool.exe".into(), path: at(&root, "apps/tool/2.0/tool.exe"), parent: 1 }];
    let (code, out, err) = rscoop_on(&root, &["uninstall", "tool"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("still running") && out.contains("tool.exe (42)"), "{err}{out}");
    assert!(at(&root, "apps/tool/2.0").is_dir());
    assert_eq!(read(&root.join("notes.txt")).lines().count(), 1, "only pre_uninstall ran");

    assert_eq!(rscoop_on(&root, &["uninstall", "scoop"], &system).0, 0);
    assert_eq!(read(&root.join("handed.txt")).trim(), "uninstall scoop");
    // Without RSCOOP_NATIVE=1 it is Scoop's still.
    assert_eq!(rscoop_native(&root, &["uninstall", "tool"], &system, false).0, 0);
    assert_eq!(read(&root.join("handed.txt")).lines().last(), Some("uninstall tool"));
    let (code, _, err) = rscoop_on(&root, &["uninstall", "nothing"], &system);
    assert!(code == 0 && err.contains("'nothing' is not installed."), "{err}");
}

#[test]
fn a_variable_only_powershell_can_expand_sends_reset_to_scoop() {
    let root = installation("reset-expression");
    let system = FakeSystem::new(root.join("menu"));
    let manifest = at(&root, "apps/tool/2.0/scoop-manifest.json");
    std::fs::write(&manifest, read(&manifest).replace(r#""TOOL_HOME":"$dir""#, r#""TOOL_HOME":"$(Get-Date)""#)).unwrap();
    let (code, _, err) = rscoop_on(&root, &["reset", "tool"], &system);
    assert!(code == 0 && err.contains("handing the command to Scoop"), "{err}");
    assert_eq!(read(&root.join("handed.txt")).trim(), "reset tool");
    assert!(!at(&root, "shims/tl.shim").exists());
}

/// The real machine, where it changes nothing outside `target`: a shortcut
/// written by COM and read back, and this test among the processes.
#[test]
fn real_shortcuts_and_processes() {
    use rt_scoop::system::{System, WinSystem};
    let root = scratch("real");
    let target = at(&root, "apps/x/1.0/x.exe");
    write(&root, "apps/x/1.0/x.exe", "");
    write(&root, "apps/x/1.0/x.ico", "");
    let link = root.join("X.lnk");
    WinSystem.shortcut(&link, &target, target.parent().unwrap(), "--a \"b c\"", Some(&at(&root, "apps/x/1.0/x.ico"))).unwrap();
    let read = crate::lnk::read(&link.display().to_string()).unwrap();
    assert_eq!(read.target.as_deref(), Some(target.display().to_string().as_str()));
    assert_eq!(read.arguments.as_deref(), Some("--a \"b c\""));
    assert_eq!(read.working_dir.as_deref(), Some(target.parent().unwrap().display().to_string().as_str()));
    let me = std::env::current_exe().unwrap();
    assert!(WinSystem.processes().iter().any(|p| p.id == std::process::id() && p.path == me));
    assert!(WinSystem.start_menu(false).is_some_and(|m| m.ends_with("Start Menu")));
}

#[test]
fn shims_are_added_listed_shown_and_removed() {
    let root = installation("shim-command");
    let system = FakeSystem::new(root.join("menu"));
    let target = at(&root, "apps/other/1.0/tool.exe");
    let (code, out, err) = rscoop_on(&root, &["shim", "add", "mine", &target.display().to_string(), "--", "-x", "--global"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(read(&at(&root, "shims/mine.shim")), format!("path = \"{}\"\r\nargs = -x --global", target.display()));
    let (code, out, _) = rscoop_on(&root, &["shim", "list", "^mi"], &system);
    assert!(code == 0 && out.contains("mine") && out.contains("other") && !out.contains("tool."), "{out}");
    let (_, out, _) = rscoop_on(&root, &["--json", "shim", "info", "mine"], &system);
    let info = rt_scoop::json::parse(&out).unwrap();
    assert_eq!(info.get("Source").str(), "other");
    assert_eq!(info.get("Path").str(), at(&root, "shims/mine.exe").display().to_string());
    let (code, out, _) = rscoop_on(&root, &["shim", "rm", "mine"], &system);
    assert!(code == 0 && out.contains("Removing shim 'mine.shim'.") && out.contains("Removing shim 'mine.exe'."), "{out}");
    assert_eq!(rscoop_on(&root, &["shim", "rm", "mine"], &system).0, 3);
    assert_eq!(rscoop_on(&root, &["shim", "info", "none"], &system).0, 3);
    assert_eq!(rscoop_on(&root, &["shim", "add", "x", r"C:\no\such.exe"], &system).0, 3);
    // `alter` asks the user: Scoop's.
    rscoop_on(&root, &["shim", "alter", "tool"], &system);
    assert_eq!(read(&root.join("handed.txt")).trim(), "shim alter tool");
}

#[test]
fn install_downloads_extracts_links_and_records_and_uninstall_takes_it_back() {
    let root = installation("install");
    let system = FakeSystem::new(root.join("menu"));
    static HELLO: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let body: &'static [u8] = HELLO.get_or_init(|| exe(3));
    let (address, _) = super::tests_write::server(vec![("hello.exe", body), ("dep.exe", body)]);
    let hash = rt_core::sha256::hex(body);
    write(
        &root,
        "buckets/main/bucket/hello.json",
        &format!(
            r#"{{"version":"1.0","url":"{address}/hello.exe","hash":"{hash}","bin":"hello.exe","depends":"main/dep",
            "shortcuts":[["hello.exe","Hello"]],"env_set":{{"HELLO":"$dir"}},"persist":"data","notes":"See $dir",
            "pre_install":"Note \"pre $cmd $version\"","post_install":["Note \"post $dir\"","Note \"env $env:HELLO\"","Note \"path $(($env:PATH -split ';')[0])\""],"suggest":{{"x":"main/jq"}}}}"#
        ),
    );
    write(&root, "buckets/main/bucket/dep.json", &format!(r#"{{"version":"2.0","url":"{address}/dep.exe","hash":"{hash}"}}"#));
    let (code, out, err) = rscoop_on(&root, &["install", "hello", "-u"], &system);
    assert_eq!(code, 0, "{out}{err}");
    let notes = read(&at(&root, "notes.txt"));
    let current = at(&root, "apps/hello/current");
    let pre = notes.find("pre install 1.0").expect(&notes);
    let post = notes.find(&format!("post {}", current.display())).expect(&notes);
    // A plain .exe: Scoop's Invoke-Extraction would do nothing, so it is not asked.
    assert!(pre < post && !notes.contains("extract "), "{notes}");
    // The session of the scripts sees what Scoop's would: the variable, and the shims on PATH.
    assert!(notes.contains(&format!("env {}", current.display())), "{notes}");
    assert!(notes.contains(&format!("path {}", at(&root, "shims").display())), "{notes}");
    assert!(at(&root, "apps/hello/1.0/hello.exe").is_file() && at(&root, "apps/dep/2.0/dep.exe").is_file());
    assert_eq!(read(&at(&root, "apps/hello/1.0/scoop-manifest.json")), read(&at(&root, "buckets/main/bucket/hello.json")));
    assert_eq!(
        read(&at(&root, "apps/hello/1.0/scoop-install.json")),
        "{\r\n    \"bucket\": \"main\",\r\n    \"architecture\": \"64bit\"\r\n}\r\n"
    );
    assert_eq!(std::fs::metadata(current.join("hello.exe")).unwrap().len(), body.len() as u64);
    assert!(read(&at(&root, "shims/hello.shim")).contains(&current.join("hello.exe").display().to_string()));
    assert_eq!(system.var("HELLO", false), Some(current.display().to_string()));
    assert!(at(&root, "persist/hello/data").is_dir() && at(&root, "menu/user/Programs/Scoop Apps/Hello.lnk").is_file());
    assert!(out.contains("'hello' (1.0) was installed successfully!") && out.contains(&format!("See {}", current.display())), "{out}");
    assert!(err.contains("'hello' suggests installing 'main/jq'."), "{err}");
    assert!(out.contains("Downloading 2 files at the same time.") && out.contains("already in the cache"), "{out}");
    assert!(std::fs::read_dir(at(&root, "cache")).unwrap().count() == 2);

    let (code, _, err) = rscoop_on(&root, &["install", "hello", "-u"], &system);
    assert!(code == 0 && err.contains("is already installed"), "{err}");
    let (code, out, err) = rscoop_on(&root, &["uninstall", "hello"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert!(!at(&root, "apps/hello").exists() && system.var("HELLO", false).is_none());
    // Scoop's own: a version asked for.
    rscoop_on(&root, &["install", "dep@1.0"], &system);
    assert_eq!(read(&at(&root, "handed.txt")).trim(), "install dep@1.0");
}

/// A real 7-Zip (7z.exe and 7z.dll), when this PC has one.
fn real_7zip() -> Option<PathBuf> {
    let mut places = vec![PathBuf::from(r"C:\Program Files\7-Zip")];
    if let Some(home) = std::env::var_os("USERPROFILE") {
        places.push(PathBuf::from(home).join(r"scoop\apps\7zip\current"));
    }
    places.into_iter().find(|p| p.join("7z.exe").is_file() && p.join("7z.dll").is_file())
}

#[test]
fn archives_are_extracted_here_as_scoops_7zip_would() {
    let Some(seven) = real_7zip() else {
        eprintln!("no 7-Zip on this PC: skipped");
        return;
    };
    let root = installation("extract");
    let system = FakeSystem::new(root.join("menu"));
    let config = at(&root, "home/.config/scoop/config.json");
    rt_scoop::config::set_member(&config, "last_update", Some(rt_scoop::json::string("2999-01-01"))).unwrap();
    // Scoop's 7zip app.
    for file in ["7z.exe", "7z.dll"] {
        std::fs::create_dir_all(at(&root, "apps/7zip/current")).unwrap();
        std::fs::copy(seven.join(file), at(&root, "apps/7zip/current").join(file)).unwrap();
    }
    // tool-1.0\bin\tool.exe and tool-1.0\readme.txt, as a .zip and as a .tar.gz.
    let work = at(&root, "work");
    write(&work, "tool-1.0/readme.txt", "hi");
    std::fs::create_dir_all(work.join("tool-1.0/bin")).unwrap();
    std::fs::write(work.join("tool-1.0/bin/tool.exe"), exe(3)).unwrap();
    let seven_zip = seven.join("7z.exe");
    let pack =
        |args: &[&str]| assert!(std::process::Command::new(&seven_zip).args(args).current_dir(&work).output().unwrap().status.success());
    pack(&["a", "tool.zip", "tool-1.0"]);
    pack(&["a", "-ttar", "tool.tar", "tool-1.0"]);
    pack(&["a", "-tgzip", "tool.tar.gz", "tool.tar"]);
    static ZIP: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    static TGZ: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let zip: &'static [u8] = ZIP.get_or_init(|| std::fs::read(work.join("tool.zip")).unwrap());
    let tgz: &'static [u8] = TGZ.get_or_init(|| std::fs::read(work.join("tool.tar.gz")).unwrap());
    let (address, _) = super::tests_write::server(vec![("tool.zip", zip), ("tool.tar.gz", tgz)]);
    let (h1, h2) = (rt_core::sha256::hex(zip), rt_core::sha256::hex(tgz));
    write(
        &root,
        "buckets/main/bucket/zipped.json",
        &format!(r#"{{"version":"1.0","url":"{address}/tool.zip","hash":"{h1}","extract_dir":"tool-1.0","bin":"bin\\tool.exe"}}"#),
    );
    write(
        &root,
        "buckets/main/bucket/tarred.json",
        &format!(r#"{{"version":"1.0","url":"{address}/tool.tar.gz","hash":"{h2}","extract_to":"sub"}}"#),
    );
    let (code, out, err) = rscoop_on(&root, &["install", "zipped", "tarred"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Extracting tool.zip... Done.") && out.contains("Extracting tool.tar.gz... Done."), "{out}");
    let zipped = at(&root, "apps/zipped/1.0");
    assert!(zipped.join("bin/tool.exe").is_file() && read(&zipped.join("readme.txt")) == "hi");
    // extract_dir moved up and gone; the archive and the log gone.
    for gone in ["tool-1.0", "tool.zip", "7zip.log"] {
        assert!(!zipped.join(gone).exists(), "{gone}");
    }
    let tarred = at(&root, "apps/tarred/1.0");
    assert!(tarred.join("sub/tool-1.0/bin/tool.exe").is_file(), "{out}{err}");
    for gone in ["tool.tar.gz", "sub/tool.tar", "7zip.log", "sub/7zip.log"] {
        assert!(!tarred.join(gone).exists(), "{gone}");
    }
    // No script, no PowerShell.
    assert!(!at(&root, "sessions.txt").exists(), "{}", read(&at(&root, "sessions.txt")));
}

#[test]
fn update_unlinks_the_old_version_and_installs_the_new_one() {
    let root = installation("update-app");
    let system = FakeSystem::new(root.join("menu"));
    // Scoop and the buckets were just updated: nothing to pull.
    rt_scoop::config::set_member(&at(&root, "home/.config/scoop/config.json"), "last_update", Some(rt_scoop::json::string("2999-01-01")))
        .unwrap();
    static BODY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let body: &'static [u8] = BODY.get_or_init(|| exe(3));
    let (address, _) = super::tests_write::server(vec![("one.exe", body), ("two.exe", body)]);
    let hash = rt_core::sha256::hex(body);
    let manifest = |version: &str, file: &str| {
        format!(
            r#"{{"version":"{version}","url":"{address}/{file}#/up.exe","hash":"{hash}","bin":"up.exe","env_set":{{"UP":"$version"}},
            "pre_uninstall":"Note \"preun $cmd $version $old_version\"","post_install":"Note \"post $cmd $version\""}}"#
        )
    };
    write(&root, "buckets/main/bucket/up.json", &manifest("1.0", "one.exe"));
    let (code, out, err) = rscoop_on(&root, &["install", "up"], &system);
    assert_eq!(code, 0, "{out}{err}");
    let (code, out, _) = rscoop_on(&root, &["update", "up"], &system);
    assert!(code == 0 && out.contains("up: 1.0 (latest version)"), "{out}");

    write(&root, "buckets/main/bucket/up.json", &manifest("2.0", "two.exe"));
    let (code, out, err) = rscoop_on(&root, &["update", "up"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("up: 1.0 -> 2.0") && out.contains("Updating 'up' (1.0 -> 2.0)"), "{out}");
    let notes = read(&at(&root, "notes.txt"));
    assert!(notes.contains("post install 1.0\r\npreun update 2.0 1.0\r\n") && notes.ends_with("post update 2.0\r\n"), "{notes}");
    let current = at(&root, "apps/up/current");
    assert_eq!(read(&current.join("scoop-manifest.json")), manifest("2.0", "two.exe"));
    assert!(at(&root, "apps/up/1.0/up.exe").is_file() && current.join("up.exe").is_file());
    assert_eq!(system.var("UP", false).as_deref(), Some("2.0"));
    // The same version again, forced: the old folder is kept aside.
    let (code, out, err) = rscoop_on(&root, &["update", "up", "--force"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert!(at(&root, "apps/up/_2.0.old").is_dir() && at(&root, "apps/up/2.0/up.exe").is_file(), "{out}");
}

#[test]
fn update_restart_closes_the_running_app_and_starts_it_again_from_current() {
    use rt_scoop::system::Launch;
    let root = installation("update-restart");
    let mut system = FakeSystem::new(root.join("menu"));
    rt_scoop::config::set_member(&at(&root, "home/.config/scoop/config.json"), "last_update", Some(rt_scoop::json::string("2999-01-01")))
        .unwrap();
    static BODY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    // A program with a window.
    let body: &'static [u8] = BODY.get_or_init(|| exe(2));
    let (address, _) = super::tests_write::server(vec![("one.exe", body), ("two.exe", body), ("three.exe", body)]);
    let hash = rt_core::sha256::hex(body);
    let manifest =
        |version: &str, file: &str| format!(r#"{{"version":"{version}","url":"{address}/{file}#/up.exe","hash":"{hash}","bin":"up.exe"}}"#);
    write(&root, "buckets/main/bucket/up.json", &manifest("1.0", "one.exe"));
    assert_eq!(rscoop_on(&root, &["install", "up"], &system).0, 0);
    write(&root, "buckets/main/bucket/up.json", &manifest("2.0", "two.exe"));
    // The app, started by 7 with --tray, and a helper it started itself.
    let old = at(&root, "apps/up/1.0");
    let running = vec![
        Process { id: 50, name: "up.exe".into(), path: old.join("up.exe"), parent: 7 },
        Process { id: 51, name: "up.exe".into(), path: old.join("up.exe"), parent: 50 },
    ];
    *system.running.borrow_mut() = running.clone();
    let line = format!("\"{}\" --tray", old.join("up.exe").display());
    system.launches.insert(50, Launch { command_line: line.clone(), dir: Some(old.clone()) });
    system.launches.insert(51, Launch { command_line: line.clone(), dir: Some(old.clone()) });
    // Without --restart: left alone, as Scoop does.
    let (code, out, err) = rscoop_on(&root, &["update", "up"], &system);
    assert!(code == 0 && err.contains("still running") && !at(&root, "apps/up/2.0").exists(), "{out}{err}");

    let (code, out, err) = rscoop_on(&root, &["update", "up", "--restart"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert!(at(&root, "apps/up/2.0/up.exe").is_file() && system.running.borrow().is_empty(), "{out}{err}");
    let current = at(&root, "apps/up/current");
    let again = Launch { command_line: format!("\"{}\" --tray", current.join("up.exe").display()), dir: Some(current) };
    assert_eq!(*system.started.borrow(), [(again, 7)]);
    assert!(
        out.contains("Closing the programs of 'up' to update it: up.exe (50), up.exe (51)") && out.contains("Started again: "),
        "{out}"
    );

    // One that asks something stays, and so do all the others: the app is
    // not updated, nothing is ended nor started a second time.
    write(&root, "buckets/main/bucket/up.json", &manifest("3.0", "three.exe"));
    *system.running.borrow_mut() = running;
    system.stubborn = vec![51];
    system.started.borrow_mut().clear();
    let (code, out, err) = rscoop_on(&root, &["update", "*", "-r"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("'up' is not updated") && !at(&root, "apps/up/3.0").exists(), "{out}{err}");
    assert!(system.started.borrow().is_empty() && system.running.borrow().len() == 2, "{out}");
    assert!(!out.contains("Started again") && !out.contains("not started again"), "{out}");
}

#[test]
fn the_arguments_scoop_gets_have_no_restart() {
    let args = |a: &[&str]| super::update_apps::for_scoop(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(args(&["x", "--restart", "-r", "-fr", "-k"]), ["x", "-f", "-k"]);
}

#[test]
fn the_apps_of_one_command_share_one_powershell() {
    let root = installation("sessions");
    let system = FakeSystem::new(root.join("menu"));
    let config = at(&root, "home/.config/scoop/config.json");
    rt_scoop::config::set_member(&config, "last_update", Some(rt_scoop::json::string("2999-01-01"))).unwrap();
    static BODY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let body: &'static [u8] = BODY.get_or_init(|| exe(3));
    let (address, _) = super::tests_write::server(vec![("one.exe", body), ("two.exe", body)]);
    let hash = rt_core::sha256::hex(body);
    for name in ["one", "two"] {
        let manifest = format!(r#"{{"version":"1.0","url":"{address}/{name}.exe","hash":"{hash}","post_install":"Note \"{name} $app\""}}"#);
        write(&root, &format!("buckets/main/bucket/{name}.json"), &manifest);
    }
    let (code, out, err) = rscoop_on(&root, &["install", "one", "two"], &system);
    assert_eq!(code, 0, "{out}{err}");
    // Each app saw its own variables, in the one session.
    let notes = read(&at(&root, "notes.txt"));
    assert!(notes.contains("one one\r\n") && notes.contains("two two\r\n"), "{notes}");
    assert_eq!(read(&at(&root, "sessions.txt")).lines().count(), 1);
    let (code, out, err) = rscoop_on(&root, &["uninstall", "one", "two"], &system);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn an_app_that_fails_does_not_stop_the_others() {
    let root = installation("onfail");
    let system = FakeSystem::new(root.join("menu"));
    let config = at(&root, "home/.config/scoop/config.json");
    rt_scoop::config::set_member(&config, "last_update", Some(rt_scoop::json::string("2999-01-01"))).unwrap();
    static BODY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let body: &'static [u8] = BODY.get_or_init(|| exe(3));
    let (address, _) = super::tests_write::server(vec![("f.exe", body), ("s.exe", body), ("t.exe", body), ("s2.exe", body)]);
    let good = rt_core::sha256::hex(body);
    let bad = "0".repeat(64);
    let manifest = |file: &str, version: &str, hash: &str, extra: &str| {
        format!(r#"{{"version":"{version}","url":"{address}/{file}","hash":"{hash}"{extra}}}"#)
    };
    // first: a wrong hash; second: fine; third: needs first.
    write(&root, "buckets/main/bucket/first.json", &manifest("f.exe", "1.0", &bad, ""));
    write(&root, "buckets/main/bucket/second.json", &manifest("s.exe", "1.0", &good, ""));
    write(&root, "buckets/main/bucket/third.json", &manifest("t.exe", "1.0", &good, r#","depends":"first""#));
    let (code, out, err) = rscoop_on(&root, &["install", "first", "second", "third"], &system);
    assert_eq!(code, 1, "{out}{err}");
    assert!(at(&root, "apps/second/1.0/s.exe").is_file() && !at(&root, "apps/first").exists() && !at(&root, "apps/third").exists());
    assert!(err.contains("Skipping 'third': it needs 'first', which failed."), "{err}");
    assert!(err.contains("Not installed, because of the errors above: first, third"), "{err}");

    // update: the first fails, the second still comes.
    write(&root, "buckets/main/bucket/first.json", &manifest("f.exe", "1.0", &good, ""));
    assert_eq!(rscoop_on(&root, &["install", "first"], &system).0, 0);
    write(&root, "buckets/main/bucket/first.json", &manifest("f.exe", "2.0", &bad, ""));
    write(&root, "buckets/main/bucket/second.json", &manifest("s2.exe", "2.0", &good, ""));
    let (code, out, err) = rscoop_on(&root, &["update", "first", "second"], &system);
    assert_eq!(code, 1, "{out}{err}");
    assert!(at(&root, "apps/second/2.0/s2.exe").is_file() && at(&root, "apps/first/1.0").is_dir() && !at(&root, "apps/first/2.0").exists());
    assert!(err.contains("Not updated, because of the errors above: first"), "{err}");

    // rscoop_stop_on_error: as Scoop, the first that fails ends the command.
    rt_scoop::config::set_member(&config, "rscoop_stop_on_error", Some(rt_scoop::json::Json::Bool(true))).unwrap();
    write(&root, "buckets/main/bucket/third.json", &manifest("t.exe", "1.0", &good, ""));
    let (code, _, err) = rscoop_on(&root, &["install", "fourth", "third"], &system);
    assert_eq!(code, 1, "{err}");
    write(&root, "buckets/main/bucket/fourth.json", &manifest("f.exe", "1.0", &bad, ""));
    let (code, _, err) = rscoop_on(&root, &["install", "fourth", "third"], &system);
    assert!(code != 0 && !at(&root, "apps/third").exists() && !err.contains("Not installed"), "{err}");
}

#[test]
fn update_all_passes_over_a_failed_install_and_hands_over_only_apps_from_an_address() {
    let root = installation("updateall");
    let system = FakeSystem::new(root.join("menu"));
    let config = at(&root, "home/.config/scoop/config.json");
    rt_scoop::config::set_member(&config, "last_update", Some(rt_scoop::json::string("2999-01-01"))).unwrap();
    static BODY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let body: &'static [u8] = BODY.get_or_init(|| exe(3));
    static REMOTE: &[u8] = br#"{"version":"9.0","url":"https://example.org/x.exe"}"#;
    let (address, _) = super::tests_write::server(vec![("s.exe", body), ("s2.exe", body), ("far.json", REMOTE)]);
    let hash = rt_core::sha256::hex(body);
    let manifest = |file: &str, version: &str| format!(r#"{{"version":"{version}","url":"{address}/{file}","hash":"{hash}"}}"#);
    write(&root, "buckets/main/bucket/second.json", &manifest("s.exe", "1.0"));
    assert_eq!(rscoop_on(&root, &["install", "second"], &system).0, 0);
    write(&root, "buckets/main/bucket/second.json", &manifest("s2.exe", "2.0"));
    // A failed installation (no `current`), and an app from an address with a newer version there.
    write(&root, "apps/broken/1.0/x.txt", "x");
    write(&root, "apps/far/1.0/scoop-manifest.json", r#"{"version":"1.0"}"#);
    write(&root, "apps/far/1.0/scoop-install.json", &format!(r#"{{"architecture":"64bit","url":"{address}/far.json"}}"#));
    crate::sys::make_junction(&at(&root, "apps/far/current").display().to_string(), &at(&root, "apps/far/1.0").display().to_string())
        .unwrap();
    let (code, out, err) = rscoop_on(&root, &["update", "*"], &system);
    assert_eq!(code, 0, "{out}{err}");
    // Done here, and only the app from an address handed to Scoop.
    assert!(at(&root, "apps/second/2.0/s2.exe").is_file(), "{out}{err}");
    assert_eq!(read(&at(&root, "handed.txt")).trim(), "update far", "{out}{err}");
}

#[test]
fn repair_installs_failed_apps_again_updates_and_removes_only_when_told() {
    let root = installation("repair");
    let system = FakeSystem::new(root.join("menu"));
    let config = at(&root, "home/.config/scoop/config.json");
    rt_scoop::config::set_member(&config, "last_update", Some(rt_scoop::json::string("2999-01-01"))).unwrap();
    static BODY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let body: &'static [u8] = BODY.get_or_init(|| exe(3));
    let (address, _) = super::tests_write::server(vec![("a.exe", body), ("b.exe", body)]);
    let good = rt_core::sha256::hex(body);
    let bad = "0".repeat(64);
    let manifest = |file: &str, version: &str, hash: &str| format!(r#"{{"version":"{version}","url":"{address}/{file}","hash":"{hash}"}}"#);
    // fixed: failed, with a good manifest; wrong: failed, with a wrong hash;
    // lost: failed, with no manifest anywhere; old: outdated.
    write(&root, "buckets/main/bucket/fixed.json", &manifest("a.exe", "1.0", &good));
    write(&root, "apps/fixed/1.0/x.txt", "x");
    write(&root, "buckets/main/bucket/wrong.json", &manifest("a.exe", "1.0", &bad));
    write(&root, "apps/wrong/1.0/x.txt", "x");
    write(&root, "apps/lost/1.0/x.txt", "x");
    write(&root, "buckets/main/bucket/old.json", &manifest("a.exe", "1.0", &good));
    assert_eq!(rscoop_on(&root, &["install", "old"], &system).0, 0);
    write(&root, "buckets/main/bucket/old.json", &manifest("b.exe", "2.0", &good));

    // -n: the plan, and nothing done.
    let (code, out, err) = rscoop_on(&root, &["repair", "-n"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("reset or install again (up to 3 times)") && out.contains("update to 2.0"), "{out}");
    assert!(!at(&root, "apps/fixed/current").exists() && !at(&root, "apps/old/2.0").exists());

    let (code, out, err) = rscoop_on(&root, &["repair", "--keep"], &system);
    assert_eq!(code, 1, "{out}{err}");
    assert!(at(&root, "apps/fixed/current/a.exe").is_file() && at(&root, "apps/old/2.0/b.exe").is_file(), "{out}{err}");
    assert!(out.contains("Installing 'wrong' again (try 3 of 3)") && !at(&root, "apps/wrong").exists(), "{out}{err}");
    assert!(err.contains("'wrong' could not be installed again") && err.contains("No bucket has a manifest for 'lost'"), "{err}");
    assert!(at(&root, "apps/lost/1.0").is_dir(), "kept: {out}{err}");
    assert!(out.contains("Repaired: fixed, old") && out.contains("Still broken: lost"), "{out}");

    // --yes: what is still broken is removed.
    let (code, out, err) = rscoop_on(&root, &["repair", "--yes"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert!(!at(&root, "apps/lost").exists() && out.contains("Removed: lost"), "{out}{err}");
    let (code, out, _) = rscoop_on(&root, &["repair"], &system);
    assert!(code == 0 && out.contains("Nothing to repair."), "{out}");
}

#[test]
fn the_help_lists_scoops_commands_who_runs_them_and_the_settings() {
    let root = installation("helplist");
    let system = FakeSystem::new(root.join("menu"));
    for (name, summary) in [("create", "Create a custom app manifest"), ("install", "Install apps"), ("list", "List installed apps")] {
        write(
            &root,
            &format!("apps/scoop/current/libexec/scoop-{name}.ps1"),
            &format!("# Usage: scoop {name}\r\n# Summary: {summary}\r\n"),
        );
    }
    write(&root, "shims/scoop-mine.ps1", "# Summary: My alias\nscoop list\n");
    let config = at(&root, "home/.config/scoop/config.json");
    rt_scoop::config::set_member(&config, "rscoop_use_scoop", Some(rt_scoop::json::string("install"))).unwrap();
    rt_scoop::config::set_member(&config, "use_sqlite_cache", Some(rt_scoop::json::Json::Bool(true))).unwrap();
    let (code, out, err) = rscoop_on(&root, &["help"], &system);
    assert_eq!(code, 0, "{err}");
    let row = |name: &str| out.lines().find(|l| l.starts_with(&format!("{name} "))).unwrap_or_default().to_string();
    assert!(row("create").ends_with("Scoop") && row("install").ends_with("Scoop") && row("list").ends_with("sco"), "{out}");
    assert!(row("mine").contains("My alias") && row("mine").ends_with("Scoop"), "{out}");
    assert!(out.contains("repair ") && out.contains("bucket add-fast"), "{out}");
    let setting = |name: &str| out.lines().find(|l| l.starts_with(name)).unwrap_or_default().to_string();
    assert!(setting("SQLite cache").ends_with(": on") && setting("Handed to Scoop").ends_with(": install"), "{out}");
    assert!(setting("aria2").ends_with(": not installed"), "{out}");
}

#[test]
fn import_sets_adds_installs_and_holds() {
    let root = installation("import");
    let system = FakeSystem::new(root.join("menu"));
    let config = at(&root, "home/.config/scoop/config.json");
    rt_scoop::config::set_member(&config, "last_update", Some(rt_scoop::json::string("2999-01-01"))).unwrap();
    static BODY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let body: &'static [u8] = BODY.get_or_init(|| exe(3));
    let (address, _) = super::tests_write::server(vec![("kept.exe", body)]);
    let hash = rt_core::sha256::hex(body);
    write(
        &root,
        "buckets/main/bucket/kept.json",
        &format!(r#"{{"version":"1.0","url":"{address}/kept.exe","hash":"{hash}","bin":"kept.exe"}}"#),
    );
    let scoopfile = at(&root, "scoopfile.json");
    write(
        &root,
        "scoopfile.json",
        r#"{"config":{"aria2-enabled":"false","Show_Update_Log":false},"buckets":[{"Name":"main","Source":"https://example.org/main"}],
        "apps":[{"Name":"kept","Version":"1.0","Source":"main","Info":"Held package"},{"Name":"old","Version":"0.9","Source":"<auto-generated>","Info":""}]}"#,
    );
    let (code, out, err) = rscoop_on(&root, &["import", &scoopfile.display().to_string()], &system);
    assert_eq!(code, 0, "{out}{err}");
    let settings = rt_scoop::json::read(&config).unwrap();
    assert_eq!(settings.get("aria2-enabled"), &rt_scoop::json::Json::Bool(false));
    assert_eq!(settings.get("show_update_log"), &rt_scoop::json::Json::Bool(false));
    assert!(out.contains("'aria2-enabled' has been set to 'False'"), "{out}");
    let info = read(&at(&root, "apps/kept/1.0/scoop-install.json"));
    assert!(info.contains("\"hold\": true"), "{info}{out}{err}");
    // An app@version with no manifest anywhere: an error, as in Scoop.
    assert!(err.contains("Could not find a manifest for 'old'"), "{err}");
    let (code, _, err) = rscoop_on(&root, &["import", &at(&root, "none.json").display().to_string()], &system);
    assert!(code == 1 && err.contains("not a valid JSON"), "{err}");
}

#[test]
fn a_failed_install_is_undone_and_a_failed_update_puts_the_old_version_back() {
    let root = installation("roll-back");
    let system = FakeSystem::new(root.join("menu"));
    rt_scoop::config::set_member(&at(&root, "home/.config/scoop/config.json"), "last_update", Some(rt_scoop::json::string("2999-01-01")))
        .unwrap();
    static BODY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let body: &'static [u8] = BODY.get_or_init(|| exe(3));
    let (address, _) = super::tests_write::server(vec![("one.exe", body), ("two.exe", body)]);
    let hash = rt_core::sha256::hex(body);
    // `tool` is the name of the other app's shim: it must come back.
    let manifest = |version: &str, file: &str, post: &str| {
        format!(
            r#"{{"version":"{version}","url":"{address}/{file}#/tool.exe","hash":"{hash}","bin":"tool.exe","env_set":{{"BAD":"$version"}},
            "env_add_path":".","persist":"data","post_install":"{post}"}}"#
        )
    };
    write(&root, "buckets/main/bucket/bad.json", &manifest("1.0", "one.exe", "throw 'broken'"));
    let path_before = system.var("PATH", false);
    let (code, out, err) = rscoop_on(&root, &["install", "bad"], &system);
    assert_ne!(code, 0, "{out}{err}");
    assert!(err.contains("The installation of 'bad' failed"), "{err}");
    assert!(!at(&root, "apps/bad").exists(), "{out}");
    assert!(read(&at(&root, "shims/tool.shim")).contains(r"apps\other\1.0\tool.exe"));
    assert!(!at(&root, "shims/tool.shim.other").exists());
    assert_eq!(system.var("BAD", false), None);
    assert_eq!(system.var("PATH", false).filter(|p| p.contains(r"apps\bad")), None, "{path_before:?}");
    assert!(at(&root, "persist/bad/data").is_dir(), "the persisted data stays");

    // 1.0 that works, then a 2.0 that fails: 1.0 is in use again.
    write(&root, "buckets/main/bucket/bad.json", &manifest("1.0", "one.exe", "Note 'ok'"));
    let (code, out, err) = rscoop_on(&root, &["install", "bad"], &system);
    assert_eq!(code, 0, "{out}{err}");
    write(&root, "buckets/main/bucket/bad.json", &manifest("2.0", "two.exe", "throw 'broken'"));
    let (code, out, err) = rscoop_on(&root, &["update", "bad"], &system);
    assert_ne!(code, 0, "{out}{err}");
    assert!(err.contains("'bad' (1.0) is the version in use again."), "{err}");
    let current = at(&root, "apps/bad/current");
    assert_eq!(rt_scoop::env::absolute(&std::fs::read_link(&current).unwrap()), at(&root, "apps/bad/1.0"));
    assert!(!at(&root, "apps/bad/2.0").exists());
    assert!(read(&at(&root, "shims/tool.shim")).contains(&current.join("tool.exe").display().to_string()));
    assert_eq!(system.var("BAD", false).as_deref(), Some("1.0"));
    assert!(system.var("PATH", false).unwrap().contains(&current.display().to_string()));
}

#[test]
fn apps_from_a_web_address_are_asked_there() {
    let root = installation("from-url");
    let system = FakeSystem::new(root.join("menu"));
    let (address, _) = super::tests_write::server(vec![("far.json", br#"{"version":"2.0"}"#)]);
    for (app, url) in [("far", format!("{address}/far.json")), ("lost", format!("{address}/lost.json"))] {
        for folder in ["1.0", "current"] {
            write(&root, &format!("apps/{app}/{folder}/scoop-manifest.json"), r#"{"version":"1.0"}"#);
            write(&root, &format!("apps/{app}/{folder}/scoop-install.json"), &format!(r#"{{"architecture":"64bit","url":"{url}"}}"#));
        }
    }
    let (_, out, _) = rscoop_on(&root, &["--json", "status", "--local"], &system);
    let rows = rt_scoop::json::parse(&out).unwrap();
    let row = |name: &str| rows.items().iter().find(|r| r.get("Name").str() == name).cloned().unwrap_or(rt_scoop::json::Json::Null);
    assert_eq!(row("far").get("Latest Version").str(), "2.0", "{out}");
    assert!(row("lost").get("Info").str().contains("Manifest removed"), "{out}");
    let (_, out, _) = rscoop_on(&root, &["outdated"], &system);
    assert!(out.contains("far") && out.contains("2.0"), "{out}");
}

#[test]
fn a_version_comes_from_the_history_of_the_bucket() {
    let root = installation("at-version");
    let system = FakeSystem::new(root.join("menu"));
    rt_scoop::config::set_member(&at(&root, "home/.config/scoop/config.json"), "last_update", Some(rt_scoop::json::string("2999-01-01")))
        .unwrap();
    static BODY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let body: &'static [u8] = BODY.get_or_init(|| exe(3));
    let (address, _) = super::tests_write::server(vec![("one.exe", body), ("two.exe", body)]);
    let hash = rt_core::sha256::hex(body);
    let bucket = at(&root, "buckets/main");
    super::tests_write::git(&bucket, &["init", "-q"]);
    let manifest = |v: &str, f: &str| {
        format!("{{\n    \"version\": \"{v}\",\n    \"url\": \"{address}/{f}#/old.exe\",\n    \"hash\": \"{hash}\"\n}}\n")
    };
    super::tests_write::commit(&bucket, "bucket/old.json", &manifest("1.0", "one.exe"), "old: 1.0");
    super::tests_write::commit(&bucket, "bucket/old.json", &manifest("2.0", "two.exe"), "old: 2.0");

    let (code, out, err) = rscoop_on(&root, &["install", "old@1.0"], &system);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Resolving historical manifest for 'old' (1.0)") && out.contains("from generated manifest"), "{out}");
    let generated = at(&root, "workspace/old.json");
    // The text git gives, its lines joined by \n, and a line end.
    assert_eq!(read(&generated), format!("{}\r\n", manifest("1.0", "one.exe").trim_end()));
    assert_eq!(read(&at(&root, "apps/old/1.0/scoop-manifest.json")), format!("{}\r\n", read(&generated)));
    let info = format!("{{\r\n    \"url\": {:?},\r\n    \"architecture\": \"64bit\"\r\n}}\r\n", generated.display().to_string());
    assert_eq!(read(&at(&root, "apps/old/1.0/scoop-install.json")), info);
    // Installed at that version, it is up to date for status (its manifest is the file).
    let (_, out, err) = rscoop_on(&root, &["install", "old@1.0"], &system);
    assert!(err.contains("is already installed"), "{out}{err}");
    // A version nowhere in the history: Scoop would make it by autoupdate.
    rscoop_on(&root, &["uninstall", "old"], &system);
    rscoop_on(&root, &["install", "old@0.5"], &system);
    assert_eq!(read(&at(&root, "handed.txt")).trim(), "install old@0.5");
}

#[test]
fn the_user_chooses_the_commands_scoop_does() {
    let root = installation("use-scoop");
    let system = FakeSystem::new(root.join("menu"));
    let config = at(&root, "home/.config/scoop/config.json");
    // A text with commas, as `scoop config rscoop_use_scoop install,list` writes it.
    rt_scoop::config::set_member(&config, "rscoop_use_scoop", Some(rt_scoop::json::string("Install, list"))).unwrap();
    rscoop_on(&root, &["install", "x"], &system);
    rscoop_on(&root, &["list"], &system);
    let (code, out, _) = rscoop_on(&root, &["prefix", "tool"], &system);
    assert!(code == 0 && out.contains(r"apps\tool\current"), "{out}");
    assert_eq!(read(&at(&root, "handed.txt")).lines().collect::<Vec<_>>(), ["install x", "list"]);
    // A list works too, and RSCOOP_NATIVE=0 still hands over what installs.
    rt_scoop::config::set_member(&config, "rscoop_use_scoop", Some(rt_scoop::json::Json::Arr(vec![rt_scoop::json::string("reset")])))
        .unwrap();
    rscoop_on(&root, &["reset", "tool"], &system);
    rscoop_native(&root, &["uninstall", "tool"], &system, false);
    rscoop_on(&root, &["list"], &system);
    assert_eq!(read(&at(&root, "handed.txt")).lines().skip(2).collect::<Vec<_>>(), ["reset tool", "uninstall tool"]);
}
