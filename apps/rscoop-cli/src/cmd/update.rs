//! `update` of Scoop and of the buckets (`libexec\scoop-update.ps1`:
//! `Sync-Scoop`, `Sync-Bucket`) and the part of `status` that asks the
//! remotes. Updating apps is still Scoop's.
//!
//! Cases that would remove or replace something are handed to Scoop as they
//! are: a Scoop or a main bucket that is not a git repository, another
//! repository or branch configured. The SQLite cache (`use_sqlite_cache`) is
//! kept here as `Sync-Bucket` keeps it (`scoopdb`).

use super::git::Git;
use super::{delegate, scoopdb, Ctx};
use crate::checks::parallel;
use crate::sys::{local_time, utc_offset};
use rt_scoop::buckets;
use rt_scoop::config::{parse_time, set_member};
use rt_scoop::disk::remove_tree;
use rt_scoop::json::{string, Json};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const REPOSITORY: &str = "https://github.com/ScoopInstaller/Scoop";
const BRANCH: &str = "master";

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Saves a setting and keeps it in what was read.
pub fn set_setting(ctx: &mut Ctx, name: &str, value: Option<Json>) -> Result<(), i32> {
    if let Err(why) = set_member(&ctx.scoop.config_path, name, value) {
        return Err(ctx.fail("error.config", &[("why", &why)]));
    }
    ctx.scoop.config = rt_scoop::json::read(&ctx.scoop.config_path).unwrap_or(Json::Obj(Vec::new()));
    Ok(())
}

/// `is_scoop_outdated`: three hours since the last update.
pub fn outdated(ctx: &mut Ctx) -> bool {
    match parse_time(ctx.scoop.setting("last_update").str(), utc_offset()) {
        Some(last) => now() - last >= 3 * 3600,
        None => {
            let _ = set_setting(ctx, "last_update", Some(string(local_time(SystemTime::now()).iso)));
            true
        }
    }
}

fn core_dir(ctx: &Ctx) -> PathBuf {
    ctx.scoop.app("scoop", false).join("current")
}

fn is_repository(dir: &Path) -> bool {
    dir.join(".git").exists()
}

/// The commits that came, without the routine ones (`Invoke-GitLog`).
fn log(git: &Git, dir: &Path, name: &str, from: &str) -> String {
    let name = match name {
        "" => String::new(),
        n => {
            let short: String = if n.chars().count() > 12 { n.chars().take(10).chain("..".chars()).collect() } else { n.to_string() };
            format!("%Cgreen{short:<12}%Creset ")
        }
    };
    let format = format!("--format=tformat: * %C(yellow)%h%Creset %<|(72,trunc)%s {name}%C(cyan)%cr%Creset");
    // As Scoop, git's colours on a terminal; the old console shows them only
    // with its virtual terminal mode on.
    let color = if std::io::stdout().is_terminal() {
        crate::sys::enable_colors();
        "--color"
    } else {
        "--no-color"
    };
    let range = format!("{from}..HEAD");
    git.text(dir, &["--no-pager", "log", color, "--no-decorate", "--grep=^(chore)", "--invert-grep", "--abbrev=12", &format, &range])
        .unwrap_or_default()
}

/// Why the whole update is better done by Scoop, if it is.
fn hand_over(ctx: &Ctx, git: &Git) -> bool {
    let core = core_dir(ctx);
    let main = buckets::repository(&ctx.scoop, "main");
    let configured = |name: &str, default: &str| match ctx.scoop.setting(name).str() {
        "" => default.to_string(),
        v => v.to_string(),
    };
    let until = ctx.scoop.setting("hold_update_until").str();
    // Held, Scoop leaves itself alone (`Sync-Scoop` returns at once): how
    // its own folder is does not matter then.
    let held = parse_time(until, utc_offset()).is_some_and(|t| t > now());
    let core_by_scoop = || {
        !is_repository(&core)
            || !ctx.scoop.shims(false).join("scoop.ps1").is_file()
            || git
                .text(&core, &["config", "remote.origin.url"])
                .is_some_and(|url| !url.to_ascii_lowercase().contains(&configured("scoop_repo", REPOSITORY).to_ascii_lowercase()))
            || git.text(&core, &["branch", "--show-current"]).is_some_and(|b| b != configured("scoop_branch", BRANCH))
    };
    (main.is_dir() && !is_repository(&main))
        || (!until.is_empty() && parse_time(until, utc_offset()).is_none())
        || (!held && core_by_scoop())
}

/// What `scoop-update.ps1` does as it starts, whatever it updates: the
/// repository and branch of Scoop written to the settings if they are not.
pub fn defaults(ctx: &mut Ctx) -> Result<(), i32> {
    for (name, default) in [("scoop_repo", REPOSITORY), ("scoop_branch", BRANCH)] {
        if ctx.scoop.setting(name).str().is_empty() {
            set_setting(ctx, name, Some(string(default)))?;
        }
    }
    Ok(())
}

/// `Test-ScoopCoreOnHold`: is the update of Scoop itself held?
fn core_held(ctx: &mut Ctx) -> Result<bool, i32> {
    defaults(ctx)?;
    let mut held = false;
    if let Some(until) = parse_time(ctx.scoop.setting("hold_update_until").str(), utc_offset()) {
        if until > now() {
            let date = ctx.scoop.setting("hold_update_until").str().to_string();
            ctx.warn("update.held", &[("date", &date)]);
            held = true;
        } else {
            ctx.warn("update.hold_over", &[]);
            set_setting(ctx, "hold_update_until", None)?;
        }
    }
    Ok(held)
}

/// Pulls Scoop itself; false when everything has to stop.
fn sync_core(ctx: &mut Ctx, git: &Git, show_log: bool) -> bool {
    let core = core_dir(ctx);
    let title = ctx.t.get("update.scoop").to_string();
    ctx.say(title);
    if let Some(old) = core.parent().map(|p| p.join("old")).filter(|p| p.exists()) {
        let _ = remove_tree(&old);
    }
    if git.text(&core, &["diff", "HEAD", "--name-only"]).is_some_and(|d| !d.is_empty()) {
        if !ctx.scoop.enabled("autostash_on_conflict") {
            ctx.warn("update.uncommitted", &[]);
            return true;
        }
        ctx.warn("update.stashing", &[]);
        let message = format!("WIP at {}", local_time(SystemTime::now()).iso);
        git.run(Some(&core), &["stash", "push", "-m", &message, "-u", "-q"]);
    }
    let previous = git.text(&core, &["rev-parse", "HEAD"]);
    let pulled = git.run(Some(&core), &["pull", "--tags", "--force", "-q"]);
    if !pulled.ok {
        let why = pulled.err;
        ctx.warn("update.failed", &[("name", "Scoop"), ("why", &why)]);
        return false;
    }
    if let Some(previous) = previous.filter(|_| show_log) {
        let text = log(git, &core, "", &previous);
        if !text.is_empty() {
            ctx.say(text);
        }
    }
    // `shim "$currentdir\bin\scoop.ps1" $false`: the shims of Scoop itself,
    // and the shims folder on PATH.
    match rt_scoop::shims::create(&ctx.scoop, ctx.system, &core.join("bin").join("scoop.ps1"), false, None, &[]) {
        Ok(made) => super::machinery::say_made(ctx, &made, false),
        Err(why) => ctx.warn("error.config", &[("why", &why)]),
    }
    true
}

/// The manifests a pull changed, for the SQLite cache: the files added or
/// modified, and the apps removed (app, bucket).
#[derive(Default)]
struct Changed {
    files: Vec<PathBuf>,
    removed: Vec<(Option<String>, String)>,
}

/// `git diff --name-status <previous>` read as `Sync-Bucket` reads it: only
/// the `.json` files under the folder of the manifests; `A` and `M` (and a
/// bare `R`, which git does not write: a rename is `R100`) are set again, `D`
/// is removed.
fn changed(diff: &str, repository: &Path, inner: &Path, bucket: &str) -> Changed {
    let mut out = Changed::default();
    let inner = inner.to_string_lossy().to_lowercase();
    for line in diff.lines() {
        let line = line.trim_start();
        let Some((status, file)) = line.split_once(char::is_whitespace) else { continue };
        let file = file.trim_start();
        let path = format!("{}\\{file}", repository.display());
        let lower = path.to_lowercase();
        if !lower.starts_with(&inner) || !lower.ends_with(".json") {
            continue;
        }
        match status {
            "A" | "M" | "R" => out.files.push(PathBuf::from(path)),
            "D" => {
                let leaf = file.rsplit(['/', '\\']).next().unwrap_or(file);
                let name = leaf.rsplit_once('.').map_or(leaf, |(stem, _)| stem);
                out.removed.push((Some(name.to_string()), bucket.to_string()));
            }
            _ => {}
        }
    }
    out
}

/// What pulling one bucket gave: its log and, with the SQLite cache, the
/// manifests it changed; or why it failed.
fn pull(git: &Git, ctx_dir: &Path, inner: &Path, name: &str, show_log: bool, cache: bool) -> Result<(String, Changed), String> {
    let previous = git.text(ctx_dir, &["rev-parse", "HEAD"]);
    let pulled = git.run(Some(ctx_dir), &["pull", "-q"]);
    if !pulled.ok {
        return Err(pulled.err);
    }
    let text = previous.as_deref().filter(|_| show_log).map(|p| log(git, ctx_dir, name, p)).unwrap_or_default();
    let changes = match previous.filter(|_| cache) {
        Some(p) => changed(&git.text(ctx_dir, &["diff", "--name-status", &p]).unwrap_or_default(), ctx_dir, inner, name),
        None => Changed::default(),
    };
    Ok((text, changes))
}

/// Updates Scoop and every bucket, the buckets at the same time. `args` (`-q`,
/// `scoop`) go with the command when Scoop is given it.
pub fn sync(ctx: &mut Ctx, args: &[String]) -> i32 {
    let Some(git) = Git::find(ctx) else { return ctx.fail("error.no_git", &[]) };
    if hand_over(ctx, &git) {
        ctx.warn("update.by_scoop", &[]);
        let line: Vec<String> = std::iter::once("update".to_string()).chain(args.iter().cloned()).collect();
        return delegate::run(ctx, &line, ctx.root_given);
    }
    let held = match core_held(ctx) {
        Ok(held) => held,
        Err(code) => return code,
    };
    let show_log = ctx.scoop.setting("show_update_log") != &Json::Bool(false);
    if !held && !sync_core(ctx, &git, show_log) {
        return 1;
    }

    let title = ctx.t.get("update.buckets").to_string();
    ctx.say(title);
    let mut repositories = Vec::new();
    for name in buckets::local(&ctx.scoop) {
        let dir = buckets::repository(&ctx.scoop, &name);
        if is_repository(&dir) {
            let inner = buckets::manifest_dir(&ctx.scoop, &name);
            repositories.push((name, dir, inner));
        } else {
            let line = ctx.t.fill("update.not_git", &[("name", &name)]);
            ctx.say(line);
        }
    }
    let cache = scoopdb::on(ctx);
    let results = parallel(&repositories, |(name, dir, inner)| pull(&git, dir, inner, name, show_log, cache));
    let mut failed = false;
    let mut all = Changed::default();
    for ((name, _, _), result) in repositories.iter().zip(results) {
        match result {
            Ok((text, changes)) => {
                if !text.is_empty() {
                    ctx.say(text);
                }
                all.files.extend(changes.files);
                all.removed.extend(changes.removed);
            }
            Err(why) => {
                failed = true;
                ctx.warn("update.failed", &[("name", name), ("why", &why)]);
            }
        }
    }
    if cache && (!all.files.is_empty() || !all.removed.is_empty()) {
        scoopdb::update(ctx, &all.files, &all.removed);
    }
    if let Err(code) = set_setting(ctx, "last_update", Some(string(local_time(SystemTime::now()).iso))) {
        return code;
    }
    if failed {
        return 1;
    }
    let done = ctx.t.get("update.done").to_string();
    ctx.say_as(done, super::paint::GOOD);
    0
}

/// Whether the remotes have commits this installation has not.
#[derive(Default)]
pub struct Remotes {
    pub scoop: bool,
    pub buckets: bool,
    pub unreachable: bool,
    /// Why, one line per repository that did not answer.
    pub errors: Vec<String>,
    /// Nothing was asked.
    pub skipped: bool,
}

/// `Test-UpdateStatus` of one repository: (behind, why the fetch failed).
fn behind(git: &Git, dir: &Path) -> (bool, Option<String>) {
    if !is_repository(dir) {
        return (true, None);
    }
    let fetched = git.run(Some(dir), &["fetch", "-q", "origin"]);
    let branch = git.text(dir, &["branch", "--show-current"]).unwrap_or_default();
    let range = format!("HEAD..origin/{branch}");
    let commits = git.text(dir, &["log", &range, "--oneline"]).is_some_and(|c| !c.is_empty());
    let why = (fetched.code == 128).then(|| {
        let line = fetched.err.lines().find(|l| l.starts_with("fatal:")).or_else(|| fetched.err.lines().next()).unwrap_or("");
        format!("{}: {line}", dir.display())
    });
    (commits, why)
}

/// Asks every repository at the same time.
pub fn remotes(ctx: &Ctx) -> Remotes {
    let Some(git) = Git::find(ctx) else { return Remotes { skipped: true, ..Remotes::default() } };
    let mut dirs = vec![core_dir(ctx)];
    dirs.extend(buckets::local(&ctx.scoop).iter().map(|b| buckets::repository(&ctx.scoop, b)));
    let found = parallel(&dirs, |dir| behind(&git, dir));
    Remotes {
        scoop: found.first().is_some_and(|f| f.0),
        buckets: found.iter().skip(1).any(|f| f.0),
        unreachable: found.iter().any(|f| f.1.is_some()),
        errors: found.into_iter().filter_map(|f| f.1).collect(),
        skipped: false,
    }
}
