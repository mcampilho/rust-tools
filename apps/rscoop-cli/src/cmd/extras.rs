//! Commands Scoop does not have: `outdated`, `leaves`, `uses`, `size`,
//! `bucket unused` and `hook`. They only read, except `hook`, which only
//! prints.

use super::paint;
use super::table::filesize;
use super::Ctx;
use crate::checks::parallel;
use crate::sys::today;
use rt_scoop::apps;
use rt_scoop::buckets;
use rt_scoop::disk::is_link;
use rt_scoop::json::{object, string, Json};
use rt_scoop::manifest::Arch;
use rt_scoop::resolve;
use std::path::Path;

/// Every installed app: (name, global).
fn installed(ctx: &Ctx) -> Vec<(String, bool)> {
    let mut all: Vec<(String, bool)> = apps::installed_names(&ctx.scoop, false).into_iter().map(|n| (n, false)).collect();
    all.extend(apps::installed_names(&ctx.scoop, true).into_iter().map(|n| (n, true)));
    all
}

fn number(n: u64) -> Json {
    Json::Num(n as f64)
}

/// `outdated`: the apps with a newer version in their bucket.
pub fn outdated(ctx: &mut Ctx) -> i32 {
    let day = today();
    let mut rows = Vec::new();
    let mut found = Vec::new();
    // Several apps at a time, as `status` reads them.
    let list = installed(ctx);
    let scoop = &ctx.scoop;
    let states = parallel(&list, |(app, global)| apps::status(scoop, app, *global, &day, &super::download::remote_manifest));
    for ((app, global), s) in list.into_iter().zip(states) {
        if !s.installed || !s.outdated {
            continue;
        }
        let mut info = Vec::new();
        if s.hold {
            info.push("Held package");
        }
        if global {
            info.push("Global install");
        }
        found.push(object([
            ("Name", string(app.clone())),
            ("Installed", string(s.version.clone())),
            ("Latest", string(s.latest.clone())),
            ("Held", Json::Bool(s.hold)),
            ("Global", Json::Bool(global)),
        ]));
        rows.push(vec![app, s.version, s.latest, info.join(", ")]);
    }
    if ctx.json {
        ctx.print_json(&Json::Arr(found));
    } else if rows.is_empty() {
        let line = ctx.t.get("outdated.none").to_string();
        ctx.say_as(line, paint::GOOD);
    } else {
        ctx.table(&["Name", "Installed", "Latest", "Info"], &rows);
    }
    0
}

/// What each installed app needs: (app, global, needs with alternatives).
fn needs_of(ctx: &Ctx) -> Vec<(String, bool, Vec<Vec<String>>)> {
    let list = installed(ctx);
    let (scoop, default_arch) = (&ctx.scoop, ctx.arch());
    // Several apps at a time: each is a few files to read.
    let needs = parallel(&list, |(app, global)| {
        let version = apps::current_version(scoop, app, *global).unwrap_or_default();
        let arch = apps::install_info(scoop, app, &version, *global).and_then(|i| Arch::parse(&i.architecture)).unwrap_or(default_arch);
        apps::installed_manifest(scoop, app, &version, *global).map(|m| resolve::needs(scoop, &m, arch)).unwrap_or_default()
    });
    list.into_iter().zip(needs).map(|((app, global), needs)| (app, global, needs)).collect()
}

fn uses_app(needs: &[Vec<String>], app: &str) -> bool {
    needs.iter().any(|alternatives| alternatives.iter().any(|a| a.eq_ignore_ascii_case(app)))
}

/// A table of installed apps (name, version, bucket), or their JSON.
fn show_apps(ctx: &mut Ctx, list: &[(String, bool)], none: &str, values: &[(&str, &str)]) {
    let mut rows = Vec::new();
    let mut json = Vec::new();
    let scoop = &ctx.scoop;
    let found = parallel(list, |(app, global)| {
        let version = apps::current_version(scoop, app, *global).unwrap_or_default();
        let source = apps::install_info(scoop, app, &version, *global).and_then(|i| i.bucket).unwrap_or_default();
        (version, source)
    });
    for ((app, global), (version, source)) in list.iter().zip(found) {
        json.push(object([
            ("Name", string(app.clone())),
            ("Version", string(version.clone())),
            ("Source", string(source.clone())),
            ("Global", Json::Bool(*global)),
        ]));
        rows.push(vec![app.clone(), version, source, if *global { "Global install".into() } else { String::new() }]);
    }
    if ctx.json {
        ctx.print_json(&Json::Arr(json));
    } else if rows.is_empty() {
        let line = ctx.t.fill(none, values);
        ctx.say(line);
    } else {
        ctx.table(&["Name", "Version", "Source", "Info"], &rows);
    }
}

/// `leaves`: the installed apps no other installed app needs.
pub fn leaves(ctx: &mut Ctx) -> i32 {
    let all = needs_of(ctx);
    let list: Vec<(String, bool)> = all
        .iter()
        .filter(|(app, _, _)| !all.iter().any(|(other, _, needs)| !other.eq_ignore_ascii_case(app) && uses_app(needs, app)))
        .map(|(app, global, _)| (app.clone(), *global))
        .collect();
    show_apps(ctx, &list, "leaves.none", &[]);
    0
}

/// `uses <app>`: the installed apps that need it.
pub fn uses(ctx: &mut Ctx, args: &[String]) -> i32 {
    let Some(wanted) = args.first() else { return ctx.fail("error.missing", &[("what", "<app>")]) };
    let app = resolve::parse_app(wanted).app;
    let list: Vec<(String, bool)> =
        needs_of(ctx).into_iter().filter(|(_, _, needs)| uses_app(needs, &app)).map(|(name, global, _)| (name, global)).collect();
    show_apps(ctx, &list, "uses.none", &[("app", &app)]);
    0
}

/// The bytes under `path`, without going through links.
fn bytes(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return 0 };
    if is_link(&meta) {
        return 0;
    }
    if !meta.is_dir() {
        return meta.len();
    }
    folder_bytes(path)
}

/// The bytes in a folder. The size and kind of each entry come with the
/// listing (on Windows, from `FindNextFile`): no file is opened.
fn folder_bytes(dir: &Path) -> u64 {
    let mut total = 0;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if is_link(&meta) {
            continue;
        }
        total += if meta.is_dir() { folder_bytes(&entry.path()) } else { meta.len() };
    }
    total
}

/// `size [app…]`: what each app takes: its folder (every version), its
/// persisted data and its downloads in the cache; the largest first.
pub fn size(ctx: &mut Ctx, args: &[String]) -> i32 {
    let mut list = installed(ctx);
    if !args.is_empty() {
        list.retain(|(app, _)| args.iter().any(|a| a.eq_ignore_ascii_case(app)));
    }
    let cache: Vec<(String, u64)> = std::fs::read_dir(&ctx.scoop.cache)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.file_name().to_string_lossy().to_lowercase(), e.metadata().ok()?.len())))
        .collect();
    let scoop = ctx.scoop.clone();
    let measured = parallel(&list, |(app, global)| {
        let dir = scoop.app(app, *global);
        let versions = version_count(&dir);
        (bytes(&dir), bytes(&scoop.persist(app, *global)), versions)
    });
    let mut rows: Vec<(String, bool, u64, u64, u64, usize)> = list
        .iter()
        .zip(measured)
        .map(|((app, global), (folder, persist, versions))| {
            let prefix = format!("{}#", app.to_lowercase());
            let cached = cache.iter().filter(|(n, _)| n.starts_with(&prefix)).map(|(_, s)| s).sum();
            (app.clone(), *global, folder, persist, cached, versions)
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.2 + r.3 + r.4));
    if ctx.json {
        let json = rows
            .iter()
            .map(|(app, global, folder, persist, cached, versions)| {
                object([
                    ("Name", string(app.clone())),
                    ("Global", Json::Bool(*global)),
                    ("Apps", number(*folder)),
                    ("Persist", number(*persist)),
                    ("Cache", number(*cached)),
                    ("Versions", number(*versions as u64)),
                ])
            })
            .collect();
        ctx.print_json(&Json::Arr(json));
        return 0;
    }
    let total: u64 = rows.iter().map(|r| r.2 + r.3 + r.4).sum();
    let shown: Vec<Vec<String>> = rows
        .iter()
        .map(|(app, _, folder, persist, cached, versions)| {
            vec![
                app.clone(),
                filesize(*folder),
                filesize(*persist),
                filesize(*cached),
                versions.to_string(),
                filesize(folder + persist + cached),
            ]
        })
        .collect();
    ctx.table(&["Name", "Apps", "Persist", "Cache", "Versions", "Total"], &shown);
    let line = ctx.t.fill("size.apps_total", &[("size", &filesize(total)), ("n", &rows.len().to_string())]);
    ctx.say(line);
    0
}

/// The version folders of an app (not `current`).
fn version_count(app_dir: &Path) -> usize {
    std::fs::read_dir(app_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !e.file_name().eq_ignore_ascii_case("current"))
        .count()
}

/// `bucket unused`: the local buckets no installed app came from.
pub fn unused_buckets(ctx: &mut Ctx) -> i32 {
    let list = installed(ctx);
    let scoop = &ctx.scoop;
    let used: Vec<String> = parallel(&list, |(app, global)| {
        let version = apps::current_version(scoop, app, *global)?;
        apps::install_info(scoop, app, &version, *global)?.bucket
    })
    .into_iter()
    .flatten()
    .collect();
    let unused: Vec<String> = buckets::local(&ctx.scoop).into_iter().filter(|b| !used.iter().any(|u| u.eq_ignore_ascii_case(b))).collect();
    if ctx.json {
        ctx.print_json(&Json::Arr(unused.into_iter().map(string).collect()));
    } else if unused.is_empty() {
        let line = ctx.t.get("bucket.none_unused").to_string();
        ctx.say(line);
    } else {
        for b in unused {
            ctx.say(b);
        }
    }
    0
}

/// `hook`: `scoop` and `sco` functions for the PowerShell profile that send
/// every command to rscoop-cli (which hands to Scoop what it does not do
/// itself). `scoop` is Scoop's line: its options (`scoop --version`) are
/// Scoop's; `sco` is rscoop-cli's, as its shim (`sco --version`, `sco --fix`).
pub fn hook(ctx: &mut Ctx) -> i32 {
    let quoted = |p: &Path| format!("'{}'", rt_scoop::disk::plain(p).display().to_string().replace('\'', "''"));
    let exe = std::env::current_exe().map(|p| quoted(&p)).unwrap_or_else(|_| "'rscoop-cli.exe'".into());
    let scoop = quoted(&ctx.scoop.app("scoop", false).join("current").join("bin").join("scoop.ps1"));
    // RSCOOP_HOOK=1: what rscoop-cli would hand to Scoop it leaves to this
    // function (exit code 98), which runs Scoop here, in this session.
    let in_session = format!(
        "    if ($LASTEXITCODE -eq {code}) {{\n        \
             if (\"$($args[0])\" -eq 'scoop') {{ $rest = @($args | Select-Object -Skip 1); & {scoop} @rest }} else {{ & {scoop} @args }}\n    \
         }}\n",
        code = super::delegate::IN_SESSION
    );
    let text = format!(
        "# {}\n\
         function scoop {{\n    \
             $env:RSCOOP_HOOK = '1'\n    \
             try {{\n        \
                 if ($args.Count -eq 0 -or \"$($args[0])\" -in '-h', '--help', '/?') {{ & {exe} help }}\n        \
                 elseif (\"$($args[0])\".StartsWith('-')) {{ & {exe} scoop @args }}\n        \
                 else {{ & {exe} @args }}\n    \
             }} finally {{ Remove-Item Env:\\RSCOOP_HOOK -ErrorAction Ignore }}\n\
         {in_session}\
         }}\n\
         function sco {{\n    \
             $env:RSCOOP_HOOK = '1'\n    \
             try {{ & {exe} @args }} finally {{ Remove-Item Env:\\RSCOOP_HOOK -ErrorAction Ignore }}\n\
         {in_session}\
         }}",
        ctx.t.get("hook.comment"),
    );
    ctx.say(text);
    0
}
