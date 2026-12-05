//! `update <app…>|*` (`libexec\scoop-update.ps1`: the list, then `update`
//! for each app): the new version into the cache with its hash checked,
//! the old one unlinked as `uninstall` would (its folder stays, for
//! `cleanup`), then the new one installed with the missing dependencies.
//! The scripts of the old manifest run with `$cmd = 'update'`, in the same
//! PowerShell as those of the new one. Apps installed from a file, a web
//! address or as `app@version`, the SQLite cache, a proxy and a failed
//! installation send the whole command to Scoop.

use super::args::{getopt, Spec};
use super::download::{aria2_program, to_cache};
use super::install::{has_installer, has_script, install_app, show_suggestions, Options};
use super::machinery::{mirror, remove_shims, say_changes, still_running, Scripts};
use super::maintain::confirm;
use super::paint;
use super::{delegate, restart, update, Ctx};
use crate::sys::{is_admin, today};
use rt_scoop::apps;
use rt_scoop::buckets;
use rt_scoop::env;
use rt_scoop::hooks::{boolean, quote, INSTALL_LIBS};
use rt_scoop::json::Json;
use rt_scoop::links;
use rt_scoop::manifest::{Arch, Manifest};
use rt_scoop::resolve::{self, parse_app};

const SPEC: [Spec; 8] = [
    ('g', "global", false),
    ('f', "force", false),
    ('i', "independent", false),
    ('k', "no-cache", false),
    ('s', "skip-hash-check", false),
    ('q', "quiet", false),
    ('a', "all", false),
    // Only rscoop-cli's: close what runs from the app and start it again.
    ('r', "restart", false),
];

/// The arguments without `--restart` (`-r`), which Scoop does not know.
pub(super) fn for_scoop(args: &[String]) -> Vec<String> {
    args.iter()
        .filter(|a| *a != "--restart")
        .filter_map(|a| match a.strip_prefix('-') {
            Some(letters) if !letters.starts_with('-') && letters.contains('r') => {
                let rest: String = letters.chars().filter(|&c| c != 'r').collect();
                (!rest.is_empty()).then(|| format!("-{rest}"))
            }
            _ => Some(a.clone()),
        })
        .collect()
}

/// Runs `f` with the programs of `apps` closed, and starts them again after.
fn closed_around(ctx: &mut Ctx, apps: &[(String, bool)], f: impl FnOnce(&mut Ctx) -> i32) -> i32 {
    let mut all = Vec::new();
    for (app, g) in apps {
        // One that would not close: Scoop passes over it, as without --restart.
        if let Ok(c) = restart::close_app(ctx, app, *g) {
            all.push(c);
        }
    }
    let code = f(ctx);
    for c in &all {
        restart::start_again(ctx, c);
    }
    code
}

/// Does this `update` line update apps (not only Scoop and the buckets)?
pub fn updates_apps(args: &[String]) -> bool {
    !args.iter().all(|a| ["-q", "--quiet", "scoop"].contains(&a.as_str()))
}

/// What only Scoop does for an installed app.
fn only_scoop(ctx: &Ctx, app: &str, global: bool) -> bool {
    let info = apps::current_version(&ctx.scoop, app, global).and_then(|v| apps::install_info(&ctx.scoop, app, &v, global));
    apps::failed(&ctx.scoop, app, global) || info.is_some_and(|i| i.url.is_some())
}

pub fn run(ctx: &mut Ctx, args: &[String]) -> i32 {
    let opts = match getopt(args, &SPEC) {
        Ok(o) => o,
        Err(option) => return ctx.fail("cli.unknown_option", &[("opt", &option)]),
    };
    let (global, force, quiet, all, again) = (opts.has('g'), opts.has('f'), opts.has('q'), opts.has('a'), opts.has('r'));
    if let Err(code) = update::defaults(ctx) {
        return code;
    }
    let to_scoop = |ctx: &mut Ctx| {
        let mut line = vec!["update".to_string()];
        line.extend(for_scoop(args));
        delegate::run(ctx, &line, ctx.root_given)
    };
    let proxy = !matches!(ctx.scoop.setting("proxy").str(), "" | "default");
    if proxy {
        return to_scoop(ctx);
    }
    if global && !is_admin() {
        return ctx.fail("error.admin", &[]);
    }
    let named: Vec<String> = opts.rest.iter().filter(|a| !a.eq_ignore_ascii_case("scoop")).cloned().collect();
    let every = all || named.iter().any(|a| a == "*");
    let mut targets: Vec<(String, bool)> = if every {
        let mut t: Vec<(String, bool)> = apps::installed_names(&ctx.scoop, false).into_iter().map(|n| (n, false)).collect();
        if global {
            t.extend(apps::installed_names(&ctx.scoop, true).into_iter().map(|n| (n, true)));
        }
        t
    } else if named.is_empty() {
        Vec::new()
    } else {
        confirm(ctx, &named, global).0
    };
    if every {
        // Scoop's `update *` passes over a failed installation (for it, not
        // installed), and so does this one; an app from an address goes to
        // Scoop on its own, after the others.
        targets.retain(|(app, g)| !apps::failed(&ctx.scoop, app, *g));
    } else if targets.iter().any(|(app, g)| only_scoop(ctx, app, *g)) {
        return whole_to_scoop(ctx, &targets, force, again, to_scoop);
    }
    // From the hook, an app to update with scripts needs PowerShell, which
    // Scoop has in that session already: the whole command is Scoop's there.
    // With several apps it stays here, which goes on after one that fails.
    let to_update: Vec<&(String, bool)> =
        if delegate::in_session(ctx) { targets.iter().filter(|(app, g)| needs_update(ctx, app, *g, force)).collect() } else { Vec::new() };
    let alone = to_update.len() <= 1 || super::machinery::stop_on_error(ctx);
    if alone && to_update.iter().any(|(app, g)| needs_session_to_update(ctx, app, *g, force)) {
        return whole_to_scoop(ctx, &targets, force, again, to_scoop);
    }
    if opts.rest.iter().any(|a| a.eq_ignore_ascii_case("scoop")) || update::outdated(ctx) {
        update::sync(ctx, &[]);
    }

    let day = today();
    let mut outdated = Vec::new();
    for (app, g) in &targets {
        let status = apps::status(&ctx.scoop, app, *g, &day, &super::download::remote_manifest);
        if status.installed && (force || status.outdated) {
            if status.hold {
                ctx.warn("update.held_app", &[("app", app), ("version", &status.version)]);
            } else {
                outdated.push((app.clone(), *g));
                let scope = if *g { " (global)" } else { "" };
                let line = format!("{app}: {} -> {}{scope}", status.version, status.latest);
                ctx.say(line);
            }
        } else if !every {
            if status.installed {
                let line = ctx.t.fill("update.latest", &[("app", app), ("version", &status.version)]);
                ctx.say_as(line, paint::GOOD);
            } else {
                let line = ctx.t.get("update.reinstall").to_string();
                ctx.say(line);
            }
        }
    }
    if !targets.is_empty() {
        if !outdated.is_empty() && aria2_program(ctx).is_some() && ctx.scoop.setting("aria2-warning-enabled") != &Json::Bool(false) {
            ctx.warn("install.aria2", &[]);
        }
        let line = match outdated.len() {
            0 => ctx.t.get("update.all_latest").to_string(),
            1 => ctx.t.get("update.one").to_string(),
            n => ctx.t.fill("update.many", &[("n", &n.to_string())]),
        };
        ctx.say_as(line, paint::GOOD);
    }
    // From an address (only with `*`): Scoop's, each one after the others.
    let (by_scoop, outdated): (Vec<_>, Vec<_>) = outdated.into_iter().partition(|(app, g)| only_scoop(ctx, app, *g));
    // The new versions into the cache, several at a time.
    let mut planned = Vec::new();
    for (app, g) in &outdated {
        let Some(old) = apps::current_version(&ctx.scoop, app, *g) else { continue };
        let info = apps::install_info(&ctx.scoop, app, &old, *g).unwrap_or_default();
        let arch = Arch::parse(&info.architecture).unwrap_or_else(|| ctx.arch());
        let bucket = info.bucket.unwrap_or_else(|| "main".into());
        planned.extend(super::install::planned(ctx, &[format!("{bucket}/{app}")], arch));
    }
    if planned.iter().any(|(_, _, m, a)| super::install::needs_session(ctx, m, *a)) {
        // PowerShell loads Scoop's libraries while the files come.
        super::machinery::warm(ctx, &INSTALL_LIBS);
    }
    super::download::prefetch(ctx, &planned);

    let mut suggested = Vec::new();
    // Scoop stops at the first app that fails; here the others go on.
    let mut failed: Vec<String> = Vec::new();
    for (app, g) in outdated {
        let o = Options { global: g, use_cache: !opts.has('k'), check_hash: !opts.has('s'), arch: ctx.arch(), command: "update" };
        match update_app(ctx, &app, &o, Flags { force, quiet, independent: opts.has('i'), again }) {
            Ok(s) => suggested.extend(s),
            Err(code) if super::machinery::stop_on_error(ctx) => return code,
            Err(_) => failed.push(app),
        }
    }
    for (app, g) in by_scoop {
        let mut line = vec!["update".to_string(), app.clone()];
        for (letter, long) in
            [('g', "--global"), ('f', "--force"), ('i', "--independent"), ('k', "--no-cache"), ('s', "--skip-hash-check"), ('q', "--quiet")]
        {
            if opts.has(letter) || (letter == 'g' && g) {
                line.push(long.to_string());
            }
        }
        // A part of this command: not the hook's whole one again.
        let code = if again {
            closed_around(ctx, &[(app.clone(), g)], |ctx| delegate::nested(|| delegate::run(ctx, &line, ctx.root_given)))
        } else {
            delegate::nested(|| delegate::run(ctx, &line, ctx.root_given))
        };
        if code != 0 {
            if super::machinery::stop_on_error(ctx) {
                return code;
            }
            failed.push(app);
        }
    }
    show_suggestions(ctx, &suggested);
    if !failed.is_empty() {
        return super::machinery::failed_at_end(ctx, "failed.update", &failed);
    }
    0
}

/// The whole command to Scoop; with `--restart`, the programs of the apps to
/// update closed around it.
fn whole_to_scoop(ctx: &mut Ctx, targets: &[(String, bool)], force: bool, again: bool, to_scoop: impl FnOnce(&mut Ctx) -> i32) -> i32 {
    if !again {
        return to_scoop(ctx);
    }
    let updated: Vec<(String, bool)> = targets.iter().filter(|(app, g)| needs_update(ctx, app, *g, force)).cloned().collect();
    closed_around(ctx, &updated, to_scoop)
}

/// The options of `update` for one app.
#[derive(Clone, Copy)]
struct Flags {
    force: bool,
    quiet: bool,
    independent: bool,
    /// `--restart`.
    again: bool,
}

/// The variables of `update` when the scripts of the old manifest run.
fn setup(app: &str, old: &str, new: &str, arch: Arch, bucket: &str, o: &Options, force: bool) -> String {
    [
        "$cmd = 'update'".to_string(),
        format!("$app = {}", quote(app)),
        format!("$global = {}", boolean(o.global)),
        format!("$force = {}", boolean(force)),
        format!("$use_cache = {}", boolean(o.use_cache)),
        "$check_hash = $false".into(),
        format!("$old_version = {}", quote(old)),
        "$old_manifest = installed_manifest $app $old_version $global".into(),
        "$install = install_info $app $old_version $global".into(),
        format!("$architecture = {}", quote(arch.name())),
        format!("$bucket = {}", quote(bucket)),
        "$url = $null".into(),
        "$manifest = manifest $app $bucket $null".into(),
        format!("$version = {}", quote(new)),
        "$dir = versiondir $app $old_version $global".into(),
        "$persist_dir = persistdir $app $global".into(),
    ]
    .join("\n")
}

/// `update` of one app. Ok: what was suggested. Err: the exit code when Scoop
/// would stop the whole command.
fn update_app(ctx: &mut Ctx, app: &str, o: &Options, flags: Flags) -> Result<Vec<(String, Json)>, i32> {
    let Flags { force, quiet, independent, again } = flags;
    let global = o.global;
    let Some(old) = apps::current_version(&ctx.scoop, app, global) else { return Ok(Vec::new()) };
    let old_manifest = apps::installed_manifest(&ctx.scoop, app, &old, global).unwrap_or(Manifest(Json::Obj(Vec::new())));
    let info = apps::install_info(&ctx.scoop, app, &old, global).unwrap_or_default();
    let arch = Arch::parse(&info.architecture).unwrap_or(o.arch);
    let bucket = info.bucket.clone().unwrap_or_else(|| "main".into());
    let manifest = buckets::manifest_path(&ctx.scoop, app, &bucket).and_then(|p| Manifest::read(&p));
    let Some(manifest) = manifest.filter(|m| !m.version().is_empty()) else {
        ctx.warn("update.no_manifest", &[("app", app)]);
        return Ok(Vec::new());
    };
    let mut new = manifest.version().to_string();
    let mut check_hash = o.check_hash;
    if new == "nightly" {
        if !quiet {
            ctx.warn("install.nightly", &[]);
        }
        new = format!("nightly-{}", today());
        check_hash = false;
    }
    if !force && old.eq_ignore_ascii_case(&new) {
        if !quiet {
            ctx.warn("update.already_latest", &[("app", app), ("version", &new)]);
        }
        return Ok(Vec::new());
    }
    let line = ctx.t.fill("update.updating", &[("app", app), ("old", &old), ("new", &new)]);
    ctx.say_as(line, paint::NAME);
    // With --restart the programs are closed once the new version is here.
    if !again && still_running(ctx, app, global) {
        let line = ctx.t.get("update.running").to_string();
        ctx.say(line);
        return Ok(Vec::new());
    }
    let line = ctx.t.get("update.downloading").to_string();
    ctx.say(line);
    if super::install::needs_session(ctx, &manifest, arch) || old_needs_session(&old_manifest, arch) {
        // PowerShell loads Scoop's libraries while the files come.
        super::machinery::warm(ctx, &INSTALL_LIBS);
    }
    if to_cache(ctx, app, &new, &manifest, arch, true, check_hash, aria2_program(ctx).as_deref()).is_none() {
        return Err(1);
    }
    let closed = if again {
        match restart::close_app(ctx, app, global) {
            Ok(c) => Some(c),
            Err(()) => {
                let line = ctx.t.get("update.running").to_string();
                ctx.say(line);
                return Ok(Vec::new());
            }
        }
    } else {
        None
    };

    let dir = ctx.scoop.app(app, global).join(&old);
    let mut host = Scripts::new(&INSTALL_LIBS, setup(app, &old, &new, arch, &bucket, o, force));
    // What to undo if the new version fails: the old one was unlinked, and
    // maybe moved aside.
    let mut unlinked = false;
    let mut aside_at: Option<std::path::PathBuf> = None;
    let done = (|| -> Result<Vec<(String, Json)>, i32> {
        // Scoop's functions do nothing without these: PowerShell only for them.
        if has_script(&old_manifest, arch, "pre_uninstall") {
            host.run(ctx, "Invoke-HookScript -HookType 'pre_uninstall' -Manifest $old_manifest -ProcessorArchitecture $architecture")?;
        }
        let line = ctx.t.fill("update.uninstalling", &[("app", app), ("version", &old)]);
        ctx.say(line);
        if has_installer(&old_manifest, arch, "uninstaller") {
            host.run(
                ctx,
                "Invoke-Installer -Path $dir -Manifest $old_manifest -ProcessorArchitecture $architecture -Global:$global -Uninstall",
            )?;
        }
        remove_shims(ctx, app, &old_manifest, global, arch);
        let current = dir.parent().unwrap_or(&dir).join("current");
        if !ctx.scoop.enabled("no_junction") && std::fs::symlink_metadata(&current).is_ok() {
            let line = ctx.t.fill("link.unlinking", &[("path", &ctx.friendly(&current))]);
            ctx.say(line);
        }
        let refdir = links::unlink_current(&ctx.scoop, &dir).map_err(|why| ctx.fail("error.config", &[("why", &why)]))?;
        unlinked = true;
        if let Some(name) = links::module_name(&old_manifest) {
            let line = ctx.t.fill("module.uninstalling", &[("name", &name)]);
            ctx.say(line);
            if let Some(link) = links::uninstall_psmodule(&ctx.scoop, &old_manifest, global) {
                let line = ctx.t.fill("module.removing", &[("path", &ctx.friendly(&link))]);
                ctx.say(line);
            }
        }
        let mut changes = Vec::new();
        let removed = (|| -> Result<(), String> {
            changes.extend(env::env_rm_path(ctx.system, &ctx.scoop, &old_manifest, &refdir, global, arch)?);
            changes.extend(env::env_rm(ctx.system, &old_manifest, global, arch)?);
            Ok(())
        })();
        say_changes(ctx, &changes, global);
        removed.map_err(|why| ctx.fail("error.config", &[("why", &why)]))?;
        mirror(ctx, &mut host, &changes, false)?;
        // The same version again: the old folder is kept aside.
        if force && old.eq_ignore_ascii_case(&new) {
            let parent = dir.parent().unwrap_or(&dir).to_path_buf();
            let mut aside = parent.join(format!("_{new}.old"));
            let mut i = 1;
            while aside.exists() {
                aside = parent.join(format!("_{new}.old({i})"));
                i += 1;
            }
            std::fs::rename(&dir, &aside).map_err(|e| ctx.fail("error.remove", &[("why", &e.to_string())]))?;
            aside_at = Some(aside);
        }
        if has_script(&old_manifest, arch, "post_uninstall") {
            host.run(ctx, "Invoke-HookScript -HookType 'post_uninstall' -Manifest $old_manifest -ProcessorArchitecture $architecture")?;
        }

        // The new version, and the dependencies it now needs.
        let entry = format!("{bucket}/{app}");
        let installing = Options { global, use_cache: o.use_cache, check_hash: false, arch, command: o.command };
        let mut suggested = Vec::new();
        if !independent {
            let deps = resolve::dependencies(&ctx.scoop, &entry, arch).unwrap_or_default();
            for dep in deps.into_iter().filter(|d| !d.eq_ignore_ascii_case(&entry)) {
                if !apps::installed(&ctx.scoop, &parse_app(&dep).app, None) {
                    suggested.extend(install_app(ctx, &dep, &installing, None)?);
                }
            }
        }
        suggested.extend(install_app(ctx, &entry, &installing, Some(&mut host))?);
        Ok(suggested)
    })();
    host.finish(ctx);
    if done.is_err() && unlinked {
        // The new version was rolled back: the old one is the one in use again.
        ctx.warn("update.restoring", &[("app", app), ("version", &old)]);
        if let Some(aside) = aside_at {
            let _ = rt_scoop::disk::remove_tree(&dir);
            let _ = std::fs::rename(&aside, &dir);
        }
        let target = super::reset::Target { app: app.to_string(), global, version: old.clone(), manifest: old_manifest };
        let _ = super::reset::reset_one(ctx, &target);
    }
    // The new version, or the old one again if it failed.
    if let Some(c) = closed {
        restart::start_again(ctx, &c);
    }
    done
}

/// Whether updating `app` would run scripts: it is to be updated (outdated,
/// or `--force`) and its old or new version has them.
fn needs_session_to_update(ctx: &Ctx, app: &str, global: bool, force: bool) -> bool {
    if !needs_update(ctx, app, global, force) {
        return false;
    }
    let Some(old) = apps::current_version(&ctx.scoop, app, global) else { return false };
    let info = apps::install_info(&ctx.scoop, app, &old, global).unwrap_or_default();
    let arch = Arch::parse(&info.architecture).unwrap_or_else(|| ctx.arch());
    let bucket = info.bucket.unwrap_or_else(|| "main".into());
    let old_manifest = apps::installed_manifest(&ctx.scoop, app, &old, global);
    let new_manifest = buckets::manifest_path(&ctx.scoop, app, &bucket).and_then(|p| Manifest::read(&p));
    old_manifest.is_some_and(|m| old_needs_session(&m, arch)) || new_manifest.is_some_and(|m| super::install::needs_session(ctx, &m, arch))
}

/// Whether `app` is to be updated: installed, not held, and outdated (or `--force`).
fn needs_update(ctx: &Ctx, app: &str, global: bool, force: bool) -> bool {
    let s = apps::status(&ctx.scoop, app, global, &today(), &super::download::remote_manifest);
    s.installed && !s.hold && (force || s.outdated)
}

/// The scripts of the old version that `update` runs.
fn old_needs_session(old: &Manifest, arch: Arch) -> bool {
    has_installer(old, arch, "uninstaller") || ["pre_uninstall", "post_uninstall"].iter().any(|k| has_script(old, arch, k))
}
