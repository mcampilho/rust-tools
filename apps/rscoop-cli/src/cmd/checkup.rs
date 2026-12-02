//! `checkup`: the tests of Scoop's `lib\diagnostic.ps1` and
//! `libexec\scoop-checkup.ps1`, then the checks of rscoop-cli.

use super::{paint, Ctx, Outside};
use crate::registry::Registry;
use crate::sys::{filesystem_name, is_admin, registry_dword};
use rt_scoop::buckets;
use rt_scoop::install::Source;
use rt_scoop::json::{pretty, string, Json};
use rt_scoop::resolve::helper;
use std::path::Path;

const DEFENDER: &str = r"SOFTWARE\Microsoft\Windows Defender";

/// What Scoop's checkup would say: (problem, what to do).
fn scoop_problems(ctx: &Ctx, registry: &dyn Registry) -> Vec<(String, String)> {
    let t = &ctx.t;
    let scoop = &ctx.scoop;
    let mut out = Vec::new();
    let mut add = |problem: String, advice: &str| out.push((problem, advice.to_string()));

    if is_admin() && ctx.env.get("USERNAME") != Some("WDAGUtilityAccount") {
        let realtime_off = registry_dword(&format!(r"{DEFENDER}\Real-Time Protection"), "DisableRealtimeMonitoring") == Some(1);
        if !realtime_off {
            let excluded = registry.values("HKLM", &format!(r"{DEFENDER}\Exclusions\Paths"));
            for path in [&scoop.root, &scoop.global] {
                let path = path.display().to_string();
                // The exclusions are the names of the values.
                let found = excluded.iter().any(|(name, _, _)| name.eq_ignore_ascii_case(&path))
                    || registry_dword(&format!(r"{DEFENDER}\Exclusions\Paths"), &path).is_some();
                if !found {
                    add(t.fill("checkup.defender", &[("path", &path)]), &format!("sudo Add-MpPreference -ExclusionPath '{path}'"));
                }
            }
        }
    }
    if !buckets::local(scoop).iter().any(|b| b.eq_ignore_ascii_case("main")) {
        add(t.get("checkup.main").into(), "scoop bucket add main");
    }
    if registry_dword(r"SYSTEM\CurrentControlSet\Control\FileSystem", "LongPathsEnabled").unwrap_or(0) == 0 {
        add(
            t.get("checkup.long_paths").into(),
            r"sudo Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem' -Name 'LongPathsEnabled' -Value 1",
        );
    }
    if registry_dword(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock", "AllowDevelopmentWithoutDevLicense") != Some(1) {
        add(t.get("checkup.developer").into(), "https://blogs.windows.com/windowsdeveloper/2016/12/02/symlinks-windows-10/");
    }
    let missing = |names: &[(&str, &str)]| names.iter().all(|(app, file)| helper(scoop, app, file).is_none());
    if missing(&[("7zip", "7z.exe")]) && !scoop.enabled("use_external_7zip") {
        add(t.fill("checkup.helper", &[("name", "7-Zip")]), "scoop install 7zip");
    }
    if missing(&[("innounp-unicode", "innounp.exe"), ("innounp", "innounp.exe")]) {
        add(t.fill("checkup.helper", &[("name", "Inno Setup Unpacker")]), "scoop install innounp");
    }
    if missing(&[("dark", "dark.exe"), ("wixtoolset", "wix.exe")]) {
        add(t.fill("checkup.helper", &[("name", "dark")]), "scoop install dark");
    }
    for (path, setting) in [(&scoop.global, "global_path"), (&scoop.root, "root_path")] {
        if let Some(fs) = filesystem_name(Path::new(path)).filter(|fs| !fs.eq_ignore_ascii_case("NTFS")) {
            let path = path.display().to_string();
            add(t.fill("checkup.ntfs", &[("path", &path), ("fs", &fs)]), &format!("scoop config {setting} <NTFS>"));
        }
    }
    out
}

/// The lines of `scoop checkup` (`libexec\scoop-checkup.ps1`, in its order),
/// each with its colour, and the count of its problems and of Defender's.
fn scoop_lines(ctx: &Ctx, registry: &dyn Registry) -> (Vec<(String, &'static str)>, usize, usize) {
    let t = &ctx.t;
    let scoop = &ctx.scoop;
    let mut lines: Vec<(String, &'static str)> = Vec::new();
    let mut add = |text: String, code: &'static str| lines.push((text, code));
    let (mut issues, mut defender) = (0, 0);
    let sudo = |command: String| format!("    {command}");

    if is_admin() && ctx.env.get("USERNAME") != Some("WDAGUtilityAccount") {
        let realtime_off = registry_dword(&format!(r"{DEFENDER}\Real-Time Protection"), "DisableRealtimeMonitoring") == Some(1);
        if !realtime_off {
            let excluded = registry.values("HKLM", &format!(r"{DEFENDER}\Exclusions\Paths"));
            // check_windows_defender $false, then $true.
            for path in [&scoop.root, &scoop.global] {
                let path = path.display().to_string();
                let found = excluded.iter().any(|(name, _, _)| name.eq_ignore_ascii_case(&path))
                    || registry_dword(&format!(r"{DEFENDER}\Exclusions\Paths"), &path).is_some();
                if !found {
                    add(t.get("scheck.defender").to_string(), paint::DIM);
                    add(t.get("scheck.consider").to_string(), "");
                    add(sudo(format!("sudo Add-MpPreference -ExclusionPath '{path}'")), "");
                    add(t.get("scheck.sudo").to_string(), "");
                    defender += 1;
                }
            }
        }
    }
    if !buckets::local(scoop).iter().any(|b| b.eq_ignore_ascii_case("main")) {
        add(t.get("scheck.main").to_string(), paint::WARN);
        add(t.get("scheck.main_run").to_string(), "");
        issues += 1;
    }
    if registry_dword(r"SYSTEM\CurrentControlSet\Control\FileSystem", "LongPathsEnabled").unwrap_or(0) == 0 {
        add(t.get("scheck.long_paths").to_string(), paint::WARN);
        add(t.get("scheck.enable").to_string(), "");
        add(
            sudo(r"sudo Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem' -Name 'LongPathsEnabled' -Value 1".into()),
            "",
        );
        add(t.get("scheck.sudo").to_string(), "");
        issues += 1;
    }
    if registry_dword(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock", "AllowDevelopmentWithoutDevLicense") != Some(1) {
        add(t.get("scheck.developer").to_string(), paint::WARN);
        add(t.get("scheck.read_more").to_string(), "");
        add("  https://blogs.windows.com/windowsdeveloper/2016/12/02/symlinks-windows-10/".into(), "");
        issues += 1;
    }
    let missing = |names: &[(&str, &str)]| names.iter().all(|(app, file)| helper(scoop, app, file).is_none());
    if missing(&[("7zip", "7z.exe")]) && !scoop.enabled("use_external_7zip") {
        add(t.get("scheck.7zip").to_string(), paint::WARN);
        issues += 1;
    }
    if missing(&[("innounp-unicode", "innounp.exe"), ("innounp", "innounp.exe")]) {
        add(t.get("scheck.innounp").to_string(), paint::WARN);
        issues += 1;
    }
    if missing(&[("dark", "dark.exe"), ("wixtoolset", "wix.exe")]) {
        add(t.get("scheck.dark").to_string(), paint::WARN);
        issues += 1;
    }
    for (path, key) in [(&scoop.global, "scheck.ntfs_global"), (&scoop.root, "scheck.ntfs_root")] {
        if filesystem_name(Path::new(path)).is_some_and(|fs| !fs.eq_ignore_ascii_case("NTFS")) {
            add(t.get(key).to_string(), paint::BAD);
            issues += 1;
        }
    }
    let n = |k: usize| k.to_string();
    if issues > 0 {
        let line = if issues == 1 { t.get("scheck.found_one").to_string() } else { t.fill("scheck.found", &[("n", &n(issues))]) };
        add(line, paint::WARN);
    } else if defender > 0 {
        let line =
            if defender == 1 { t.get("scheck.performance_one").to_string() } else { t.fill("scheck.performance", &[("n", &n(defender))]) };
        add(line, paint::DIM);
        add(t.get("scheck.security").to_string(), paint::WARN);
    } else {
        add(t.get("scheck.none").to_string(), paint::GOOD);
    }
    (lines, issues, defender)
}

/// `checkup` as Scoop's; `checkup full [options]` (or only options, as
/// before 0.3.6) with the checks of rscoop-cli.
pub fn run(ctx: &mut Ctx, args: &[String], outside: &Outside) -> i32 {
    match args.first().map(String::as_str) {
        Some("full") => full(ctx, &args[1..], outside),
        Some(a) if a.starts_with('-') => full(ctx, args, outside),
        _ => {
            // As Scoop's, it ends with 0 whatever it found.
            let (lines, _, _) = scoop_lines(ctx, outside.registry);
            if ctx.json {
                let list: Vec<Json> = lines.iter().filter(|(_, c)| !c.is_empty()).map(|(l, _)| string(l.clone())).collect();
                let text = pretty(&Json::Arr(list));
                ctx.say(text);
                return 0;
            }
            for (line, code) in lines {
                if code.is_empty() {
                    ctx.say(line);
                } else {
                    ctx.say_as(line, code);
                }
            }
            0
        }
    }
}

fn full(ctx: &mut Ctx, args: &[String], outside: &Outside) -> i32 {
    // The help of the checks alone.
    let asks_help = args.iter().any(|a| matches!(a.as_str(), "-h" | "--help" | "/?"));
    let problems = if asks_help { Vec::new() } else { scoop_problems(ctx, outside.registry) };

    // The checks of rscoop-cli, on the same installation.
    let mut line = Vec::new();
    // Without `--root` the checker finds the same one, and says how.
    if ctx.scoop.root_source == Source::Option {
        line.extend(["--root".to_string(), ctx.scoop.root.display().to_string()]);
    }
    if let Some(lang) = &ctx.lang {
        line.extend(["--lang".to_string(), lang.clone()]);
    }
    if ctx.json {
        line.push("--json".into());
    }
    line.extend(args.iter().cloned());

    if !ctx.json && !asks_help {
        let title = ctx.t.get("checkup.title").to_string();
        ctx.say_as(title, paint::HEADER);
        for (problem, advice) in &problems {
            ctx.say_as(format!("  ! {problem}"), paint::WARN);
            ctx.say_as(format!("      {advice}"), paint::DIM);
        }
        if problems.is_empty() {
            let ok = ctx.t.get("checkup.none").to_string();
            ctx.say_as(format!("  {ok}"), paint::GOOD);
        }
        ctx.say("");
    }

    let mut report = Vec::new();
    let code =
        crate::cli::run(&line, outside.registry, outside.vars.clone(), &ctx.env.home.display().to_string(), &mut report, ctx.err, None);
    if ctx.json && code != 2 {
        let list: Vec<Json> = problems.iter().map(|(p, a)| Json::Arr(vec![string(p.clone()), string(a.clone())])).collect();
        let text = format!("{{\n\"scoop\": {},\n\"rscoop\": {}\n}}", pretty(&Json::Arr(list)), String::from_utf8_lossy(&report).trim_end());
        ctx.say(text);
    } else {
        let _ = ctx.out.write_all(&report);
    }
    if code == 0 && !problems.is_empty() {
        1
    } else {
        code
    }
}
