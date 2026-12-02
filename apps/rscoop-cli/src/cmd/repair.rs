//! `repair` (only rscoop-cli): what `status` shows as broken, fixed with
//! Scoop's own commands.
//!
//! - A failed installation: `reset` when a version is still there (what
//!   Scoop's `install` does first, `ensure_none_failed`); otherwise, or when
//!   that is not enough, `uninstall` (persisted data kept) and `install`, up
//!   to [`TRIES`] times. When it still fails and the folder is left broken,
//!   the user is asked whether to remove it (`--yes`, `--keep`).
//! - Missing dependencies: `install`.
//! - Outdated apps (not held): `update`, once; an update that leaves the app
//!   broken goes through the repair above.
//!
//! Buckets are updated first, since a wrong hash is usually fixed there.
//! Each step is the command of this program (or Scoop's, when the user hands
//! that command to Scoop), so it behaves as when the user runs it.

use super::args::getopt;
use super::{delegate, paint, update, Ctx};
use crate::checks::parallel;
use crate::sys::{is_admin, today};
use rt_scoop::apps;
use rt_scoop::buckets;
use rt_scoop::resolve;
use std::io::{BufRead, IsTerminal};

/// How many times a failed installation is installed again.
pub const TRIES: usize = 3;

/// What is wrong with one app.
#[derive(Debug, Default, Clone)]
struct Problem {
    app: String,
    global: bool,
    failed: bool,
    outdated: bool,
    hold: bool,
    latest: String,
    missing: Vec<String>,
    /// Deprecated or with its manifest gone: nothing to do here.
    left: Vec<&'static str>,
}

/// How the repair of the apps went.
#[derive(Default)]
struct Outcome {
    repaired: Vec<String>,
    removed: Vec<String>,
    /// Gone after the last try (persisted data kept).
    uninstalled: Vec<String>,
    broken: Vec<String>,
    not_updated: Vec<String>,
    left: Vec<String>,
}

pub fn run(ctx: &mut Ctx, args: &[String]) -> i32 {
    let opts = match getopt(args, &[('y', "yes", false), ('k', "keep", false), ('n', "dry-run", false), ('u', "no-update-scoop", false)]) {
        Ok(o) => o,
        Err(option) => return ctx.fail("cli.unknown_option", &[("opt", &option)]),
    };
    let (yes, keep, dry) = (opts.has('y'), opts.has('k'), opts.has('n'));
    if yes && keep {
        return ctx.fail("repair.yes_keep", &[]);
    }
    if !dry && !opts.has('u') && update::outdated(ctx) {
        update::sync(ctx, &[]);
    }
    let wanted: Vec<String> = opts.rest.iter().map(|a| resolve::parse_app(a).app.to_ascii_lowercase()).collect();
    let problems = problems(ctx, &wanted);
    for name in &wanted {
        let known = [false, true].iter().any(|&g| ctx.scoop.app(name, g).is_dir());
        if !known {
            ctx.warn("error.no_path", &[("app", name)]);
        }
    }
    // Held, deprecated or with the manifest gone: nothing to do.
    let to_do = |p: &Problem| p.failed || (p.outdated && !p.hold) || !p.missing.is_empty();
    if !problems.iter().any(to_do) {
        let text = ctx.t.get("repair.none").to_string();
        ctx.say(text);
        let left: Vec<String> = problems.into_iter().map(|p| p.app).collect();
        return report(ctx, &Outcome { left, ..Outcome::default() });
    }
    let plan: Vec<Vec<String>> = problems.iter().map(|p| vec![p.app.clone(), plan_text(ctx, p)]).collect();
    ctx.table(&["Name", "Repair"], &plan);
    if dry {
        return 0;
    }
    let admin = is_admin();
    let mut done = Outcome::default();
    for p in &problems {
        let update = p.outdated && !p.hold;
        if p.global && !admin && (p.failed || update || !p.missing.is_empty()) {
            ctx.warn("repair.admin", &[("app", &p.app)]);
            done.broken.push(p.app.clone());
            continue;
        }
        if p.failed {
            repair_failed(ctx, p, yes, keep, &mut done);
            continue;
        }
        let mut fine = true;
        if !p.missing.is_empty() {
            let mut line = p.missing.clone();
            line.extend(scope(p.global));
            say_step(ctx, "repair.deps", &[("app", &p.app), ("deps", &p.missing.join(", "))]);
            sub(ctx, "install", line);
            fine = p.missing.iter().all(|d| apps::installed(&ctx.scoop, &resolve::parse_app(d).app, None));
        }
        if update {
            say_step(ctx, "repair.update", &[("app", &p.app), ("version", &p.latest)]);
            let mut line = vec![p.app.clone()];
            line.extend(scope(p.global));
            sub(ctx, "update", line);
            if apps::failed(&ctx.scoop, &p.app, p.global) {
                repair_failed(ctx, &Problem { failed: true, ..p.clone() }, yes, keep, &mut done);
                continue;
            }
            if apps::current_version(&ctx.scoop, &p.app, p.global).as_deref() != Some(p.latest.as_str()) {
                if !fine {
                    done.broken.push(p.app.clone());
                }
                done.not_updated.push(p.app.clone());
                if !rt_scoop::system::running_from(ctx.system, &ctx.scoop.app(&p.app, p.global)).is_empty() {
                    ctx.warn("repair.running", &[("app", &p.app)]);
                }
                continue;
            }
        }
        if update || !p.missing.is_empty() {
            if fine {
                done.repaired.push(p.app.clone());
            } else {
                done.broken.push(p.app.clone());
            }
        } else {
            // Held, deprecated or with its manifest gone: as it is.
            done.left.push(p.app.clone());
        }
    }
    report(ctx, &done)
}

/// The apps `status` would show, without asking the remotes.
fn problems(ctx: &Ctx, wanted: &[String]) -> Vec<Problem> {
    let mut names = Vec::new();
    for global in [true, false] {
        names.extend(
            apps::installed_names(&ctx.scoop, global)
                .into_iter()
                .filter(|n| wanted.is_empty() || wanted.contains(&n.to_ascii_lowercase()))
                .map(|n| (n, global)),
        );
    }
    let (scoop, day) = (&ctx.scoop, today());
    let states = parallel(&names, |(name, global)| apps::status(scoop, name, *global, &day, &super::download::remote_manifest));
    names
        .into_iter()
        .zip(states)
        .filter_map(|((app, global), s)| {
            let mut left = Vec::new();
            // A failed installation has no data, so its manifest looks removed.
            if s.removed && !s.failed {
                left.push("Manifest removed");
            }
            if s.deprecated {
                left.push("Deprecated");
            }
            let p = Problem {
                app,
                global,
                failed: s.failed,
                outdated: s.outdated,
                hold: s.hold,
                latest: s.latest,
                missing: s.missing_deps,
                left,
            };
            (p.failed || p.outdated || !p.missing.is_empty() || !p.left.is_empty()).then_some(p)
        })
        .collect()
}

fn plan_text(ctx: &Ctx, p: &Problem) -> String {
    let mut parts: Vec<String> = Vec::new();
    if p.failed {
        parts.push(ctx.t.fill("repair.plan_failed", &[("n", &TRIES.to_string())]));
    }
    if !p.failed && !p.missing.is_empty() {
        parts.push(ctx.t.fill("repair.plan_deps", &[("deps", &p.missing.join(", "))]));
    }
    if !p.failed && p.outdated {
        let key = if p.hold { "repair.plan_held" } else { "repair.plan_update" };
        parts.push(ctx.t.fill(key, &[("version", &p.latest)]));
    }
    if parts.is_empty() {
        let notes: Vec<&str> =
            p.left.iter().map(|n| ctx.t.get(if *n == "Deprecated" { "info.deprecated" } else { "info.removed" })).collect();
        parts.push(ctx.t.fill("repair.plan_left", &[("why", &notes.join(", "))]));
    }
    parts.join("; ")
}

fn scope(global: bool) -> Option<String> {
    global.then(|| "--global".to_string())
}

fn say_step(ctx: &mut Ctx, key: &str, args: &[(&str, &str)]) {
    let line = ctx.t.fill(key, args);
    ctx.say_as(line, paint::NAME);
}

/// Where a failed installation came from: the bucket or address of its last
/// version with installation data, else the app as a bucket has it now.
fn source(ctx: &Ctx, app: &str, global: bool) -> Option<String> {
    for version in apps::installed_versions(&ctx.scoop, app, global).iter().rev() {
        let Some(info) = apps::install_info(&ctx.scoop, app, version, global) else { continue };
        if let Some(bucket) = info.bucket.filter(|b| buckets::manifest_path(&ctx.scoop, app, b).is_some()) {
            return Some(format!("{bucket}/{app}"));
        }
        if let Some(url) = info.url {
            return Some(url);
        }
    }
    resolve::resolve(&ctx.scoop, app).manifest.is_some().then(|| app.to_string())
}

fn repair_failed(ctx: &mut Ctx, p: &Problem, yes: bool, keep: bool, done: &mut Outcome) {
    let (app, global) = (p.app.as_str(), p.global);
    let ok = |ctx: &Ctx| !apps::failed(&ctx.scoop, app, global) && apps::installed(&ctx.scoop, app, Some(global));
    if super::machinery::still_running(ctx, app, global) {
        done.broken.push(app.to_string());
        return;
    }
    let source = source(ctx, app, global);
    // As Scoop's install: a version still there is reset first.
    if apps::installed(&ctx.scoop, app, Some(global)) {
        say_step(ctx, "repair.reset", &[("app", app)]);
        let mut line = vec![app.to_string()];
        line.extend(scope(global));
        sub(ctx, "reset", line);
        if ok(ctx) {
            done.repaired.push(app.to_string());
            return;
        }
    }
    match &source {
        None => ctx.warn("repair.no_manifest", &[("app", app)]),
        Some(source) => {
            for attempt in 1..=TRIES {
                say_step(ctx, "repair.try", &[("app", app), ("n", &attempt.to_string()), ("of", &TRIES.to_string())]);
                if ctx.scoop.app(app, global).exists() {
                    let mut line = vec![app.to_string()];
                    line.extend(scope(global));
                    sub(ctx, "uninstall", line);
                }
                let mut line = vec![source.clone()];
                line.extend(scope(global));
                sub(ctx, "install", line);
                if ok(ctx) {
                    done.repaired.push(app.to_string());
                    return;
                }
            }
        }
    }
    if !ctx.scoop.app(app, global).exists() {
        let persist = ctx.scoop.persist(app, global);
        let kept = if persist.is_dir() { ctx.t.fill("repair.persist", &[("path", &ctx.friendly(&persist))]) } else { String::new() };
        let again = source.clone().unwrap_or_else(|| app.to_string());
        ctx.warn("repair.gone", &[("app", app), ("source", &again), ("kept", &kept)]);
        done.uninstalled.push(app.to_string());
        return;
    }
    let question = ctx.t.fill("repair.ask", &[("app", app)]);
    let remove = !keep && (yes || ask(ctx, &question));
    if remove {
        let mut line = vec![app.to_string()];
        line.extend(scope(global));
        sub(ctx, "uninstall", line);
        if !ctx.scoop.app(app, global).exists() {
            done.removed.push(app.to_string());
            return;
        }
    }
    done.broken.push(app.to_string());
}

/// A yes or no from the user; no when nobody can answer.
fn ask(ctx: &mut Ctx, question: &str) -> bool {
    let stdin = std::io::stdin();
    if ctx.json || !stdin.is_terminal() {
        return false;
    }
    let _ = write!(ctx.out, "{question} ");
    let _ = ctx.out.flush();
    let mut answer = String::new();
    if stdin.lock().read_line(&mut answer).is_err() {
        return false;
    }
    let answer = answer.trim().to_lowercase();
    ctx.t.get("repair.yes_words").split(',').any(|w| w == answer)
}

/// One command of this program as part of `repair`; Scoop's when the user
/// hands it to Scoop (`rscoop_use_scoop`, `RSCOOP_NATIVE=0`).
fn sub(ctx: &mut Ctx, command: &str, args: Vec<String>) -> i32 {
    let to_scoop = ctx.env.get("RSCOOP_NATIVE") == Some("0") || super::uses_scoop(&ctx.scoop, command);
    delegate::nested(|| {
        if to_scoop {
            let line: Vec<String> = std::iter::once(command.to_string()).chain(args).collect();
            return delegate::run(ctx, &line, ctx.root_given);
        }
        match command {
            "install" => super::install::run(ctx, &args),
            "uninstall" => super::uninstall::run(ctx, &args),
            "reset" => super::reset::run(ctx, &args),
            _ => super::update_apps::run(ctx, &args),
        }
    })
}

fn report(ctx: &mut Ctx, done: &Outcome) -> i32 {
    let lists = [
        ("repair.repaired", &done.repaired, paint::GOOD),
        ("repair.removed", &done.removed, paint::WARN),
        ("repair.uninstalled", &done.uninstalled, paint::WARN),
        ("repair.not_updated", &done.not_updated, paint::WARN),
        ("repair.broken", &done.broken, paint::BAD),
        ("repair.left", &done.left, paint::DIM),
    ];
    let _ = ctx.out.flush();
    for (key, apps, code) in lists {
        if !apps.is_empty() {
            let line = ctx.t.fill(key, &[("apps", &apps.join(", "))]);
            ctx.say_as(line, code);
        }
    }
    i32::from(!(done.broken.is_empty() && done.not_updated.is_empty() && done.uninstalled.is_empty()))
}
