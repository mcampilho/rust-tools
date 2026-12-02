//! The commands of Scoop that rscoop-cli does itself: those that read, and
//! the upkeep of the installation (update of Scoop and buckets, downloads,
//! cleanup, hold, configuration), and `shim`, `install`, `update <app>`,
//! `import`, `reset` and `uninstall`. The rest, the commands named in the
//! `rscoop_use_scoop` setting, and with RSCOOP_NATIVE=0 what installs or
//! removes apps, are handed to the Scoop of the installation (`delegate`).

mod args;
mod bucket;
mod checkup;
mod delegate;
mod download;
mod extract;
mod extras;
mod git;
mod import;
mod install;
mod listing;
mod machinery;
mod maintain;
pub mod paint;
mod query;
mod repair;
mod reset;
mod schedule;
mod scoopdb;
mod shim;
mod state;
pub mod table;
#[cfg(all(test, windows))]
mod tests;
#[cfg(all(test, windows))]
mod tests_ops;
#[cfg(all(test, windows))]
mod tests_write;
mod uninstall;
mod update;
mod update_apps;
mod versions;

use crate::registry::Registry;
use crate::text::{system_language, T};
use rt_scoop::install::{core_root, Env, Scoop};
use rt_scoop::json::{self, Json};
use rt_scoop::manifest::Arch;
use rt_scoop::system::System;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;

/// The commands of this program: name, usage, key of the description.
pub const NATIVE: [(&str, &str, &str); 34] = [
    ("list", "[query]", "cmd.list"),
    ("search", "[query]", "cmd.search"),
    ("info", "<app> [-v]", "cmd.info"),
    ("cat", "<app>", "cmd.cat"),
    ("status", "[--local]", "cmd.status"),
    ("update", "[app…|*] [-gfiksqa]", "cmd.update"),
    ("which", "<command>", "cmd.which"),
    ("prefix", "<app>", "cmd.prefix"),
    ("depends", "<app> [-a arch]", "cmd.depends"),
    ("home", "<app>", "cmd.home"),
    ("bucket", "list|known|add|add-fast|rm|unused", "cmd.bucket"),
    ("cache", "show|rm [app…]", "cmd.cache"),
    ("config", "[name [value]] | rm name", "cmd.config"),
    ("download", "<app…>", "cmd.download"),
    ("cleanup", "<app…>|* [-gk]", "cmd.cleanup"),
    ("hold", "<app…> [-g]", "cmd.hold"),
    ("unhold", "<app…> [-g]", "cmd.unhold"),
    ("alias", "add|rm|list", "cmd.alias"),
    ("shim", "add|rm|list|info [-g]", "cmd.shim"),
    ("install", "<app…> [-giksu] [-a arch]", "cmd.install"),
    ("import", "<scoopfile.json>", "cmd.import"),
    ("reset", "<app…>|*", "cmd.reset"),
    ("uninstall", "<app…> [-gp]", "cmd.uninstall"),
    ("export", "[-c]", "cmd.export"),
    ("outdated", "", "cmd.outdated"),
    ("leaves", "", "cmd.leaves"),
    ("uses", "<app>", "cmd.uses"),
    ("size", "[app…]", "cmd.size"),
    ("hook", "", "cmd.hook"),
    ("repair", "[app…] [-y|-k] [-n] [-u]", "cmd.repair"),
    ("schedule", "add|show|rm|run [--tasks …]", "cmd.schedule"),
    ("checkup", "[full [options]]", "cmd.checkup"),
    ("help", "[command]", "cmd.help"),
    ("scoop", "<command…>", "cmd.scoop"),
];

pub struct Ctx<'a> {
    pub scoop: Scoop,
    pub env: Env,
    pub t: T,
    /// `--lang`, for the checker of `checkup`.
    pub lang: Option<String>,
    pub json: bool,
    /// `--root` was given: Scoop, when it takes over, works on that one.
    pub root_given: bool,
    pub system_arch: Arch,
    /// The registry, the Start menu and the processes.
    pub system: &'a dyn System,
    /// Colours in the output (`rscoop_color_output`, a terminal, no `--json`).
    pub color: bool,
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
}

impl Ctx<'_> {
    /// One line of output (a closed pipe is not an error).
    pub fn say(&mut self, line: impl AsRef<str>) {
        let _ = writeln!(self.out, "{}", line.as_ref());
    }

    pub fn print_json(&mut self, value: &Json) {
        let text = json::pretty(value);
        self.say(text);
    }

    /// A message on stderr, in red when there are colours; returns the exit
    /// code 1.
    pub fn fail(&mut self, key: &str, args: &[(&str, &str)]) -> i32 {
        self.message(key, args, paint::BAD);
        1
    }

    /// A message on stderr, in yellow when there are colours.
    pub fn warn(&mut self, key: &str, args: &[(&str, &str)]) {
        self.message(key, args, paint::WARN);
    }

    fn message(&mut self, key: &str, args: &[(&str, &str)], code: &str) {
        let text = self.t.fill(key, args);
        let text = if self.color { paint::wrap(code, &text) } else { text };
        let _ = writeln!(self.err, "{text}");
    }

    /// A line in a colour (`paint::GOOD`…) when there are colours.
    pub fn say_as(&mut self, line: impl AsRef<str>, code: &str) {
        let text = if self.color { paint::wrap(code, line.as_ref()) } else { line.as_ref().to_string() };
        self.say(text);
    }

    /// A table ([`table::lines`]), with colours by column when there are.
    pub fn table(&mut self, headers: &[&str], rows: &[Vec<String>]) {
        let style: &dyn Fn(&str, &str) -> Option<&'static str> = &paint::cell;
        for line in table::render(headers, rows, self.color.then_some(style)) {
            self.say(line);
        }
    }

    /// `Name : value` lines ([`table::pairs`]), the names in colour.
    pub fn pairs(&mut self, items: &[(String, String)]) {
        for line in table::pairs(items) {
            let line = match line.split_once(" :") {
                Some((key, rest)) if self.color && !key.starts_with(' ') => format!("{} :{rest}", paint::wrap(paint::NAME, key)),
                _ => line,
            };
            self.say(line);
        }
    }

    pub fn arch(&self) -> Arch {
        self.scoop.default_arch(self.system_arch)
    }

    /// `~\…` for a path under the user's folder (`friendly_path`).
    pub fn friendly(&self, path: &std::path::Path) -> String {
        match path.strip_prefix(&self.env.home) {
            Ok(rest) if !self.env.home.as_os_str().is_empty() => format!("~\\{}", rest.display()),
            _ => path.display().to_string(),
        }
    }
}

/// What the command line asks for, before the command itself.
#[derive(Debug, Default, PartialEq)]
pub struct Line {
    pub root: Option<String>,
    pub lang: Option<String>,
    pub json: bool,
    pub command: String,
    pub args: Vec<String>,
}

/// The command and its arguments, or None when the line is for the checker
/// (no command: the options of rscoop-cli before it had commands).
pub fn command_line(args: &[String]) -> Option<Line> {
    let mut line = Line::default();
    let mut i = 0;
    while i < args.len() {
        let (name, inline) = match args[i].split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (args[i].as_str(), None),
        };
        match name {
            "--root" | "--lang" => {
                let value = inline.or_else(|| {
                    i += 1;
                    args.get(i).cloned()
                })?;
                if name == "--root" {
                    line.root = Some(value);
                } else {
                    line.lang = Some(value);
                }
            }
            "--json" => line.json = true,
            n if n.starts_with('-') => return None,
            n => {
                line.command = n.to_ascii_lowercase();
                line.args = args[i + 1..].to_vec();
                return Some(line);
            }
        }
        i += 1;
    }
    None
}

/// Takes `--json`, `--root` and `--lang` out of the arguments of a command
/// done here, wherever they are.
fn own_options(line: &mut Line) {
    let mut rest = Vec::new();
    let mut args = std::mem::take(&mut line.args).into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => line.json = true,
            "--root" => line.root = args.next().or(line.root.take()),
            "--lang" => line.lang = args.next().or(line.lang.take()),
            _ => rest.push(arg),
        }
    }
    line.args = rest;
}

/// Does rscoop-cli do this command with these arguments itself?
pub fn is_native(command: &str, args: &[String]) -> bool {
    let first = args.first().map(String::as_str);
    match command {
        "scoop" => false,
        // The help, as `scoop.ps1` sends it: `command_help`'s (or Scoop's).
        _ if matches!(first, Some("-h" | "--help" | "/?")) => false,
        "bucket" => matches!(first, Some("list" | "known" | "add" | "add-fast" | "rm" | "unused")),
        "config" => true,
        // alter asks the user to choose.
        "shim" => first != Some("alter"),
        // Uninstalling Scoop itself is Scoop's.
        "uninstall" => !args.iter().any(|a| a.eq_ignore_ascii_case("scoop")),
        other => NATIVE.iter().any(|(name, _, _)| *name == other),
    }
}

/// The setting in Scoop's `config.json` that names the commands to hand to
/// Scoop even though rscoop-cli does them: a list, or a text with the names
/// separated by commas or spaces.
pub const USE_SCOOP: &str = "rscoop_use_scoop";

/// The setting that turns the colours of the output on (`true`).
pub const COLOR: &str = "rscoop_color_output";

/// Whether to colour the output: the user's choice (`enabled`, from
/// `rscoop_color_output`), never with `--json` nor `NO_COLOR`, and only on a
/// terminal unless `FORCE_COLOR` is set. Turns the colours of the console on.
pub fn colours(enabled: bool, json: bool, var: &dyn Fn(&str) -> Option<String>) -> bool {
    let on = enabled
        && !json
        && var("NO_COLOR").is_none()
        && (var("FORCE_COLOR").is_some() || std::io::IsTerminal::is_terminal(&std::io::stdout()));
    if on {
        crate::sys::enable_colors();
    }
    on
}

/// The commands `rscoop_use_scoop` names, in lower case.
pub fn scoop_commands(scoop: &Scoop) -> Vec<String> {
    let words = |s: &str| s.split([',', ' ', ';']).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>();
    match scoop.setting(USE_SCOOP) {
        Json::Str(s) => words(s),
        Json::Arr(items) => items.iter().flat_map(|i| words(i.str())).collect(),
        _ => Vec::new(),
    }
}

/// Does the user want `command` from Scoop itself?
pub(super) fn uses_scoop(scoop: &Scoop, command: &str) -> bool {
    scoop_commands(scoop).iter().any(|c| c == command)
}

/// What a command needs from the outside.
pub struct Outside<'a> {
    pub vars: HashMap<String, String>,
    pub exe: Option<PathBuf>,
    pub system_arch: Arch,
    pub registry: &'a dyn Registry,
    pub system: &'a dyn System,
}

/// Runs a command; returns the exit code.
pub fn run(mut line: Line, outside: Outside, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let env = Env::new(outside.vars.clone());
    // RSCOOP_NATIVE=0: what installs or removes apps goes to Scoop.
    let writes_apps = matches!(line.command.as_str(), "install" | "import" | "reset" | "uninstall")
        || (line.command == "update" && update_apps::updates_apps(&line.args));
    let held_back = writes_apps && env.get("RSCOOP_NATIVE") == Some("0");
    let mut native = is_native(&line.command, &line.args) && !held_back;
    if native {
        own_options(&mut line);
    }
    let t = crate::text::texts(&line.lang.clone().unwrap_or_else(system_language));
    let located = core_root(&env, outside.exe.as_deref());
    let scoop = Scoop::locate(&env, line.root.as_deref(), located);
    let root_given = line.root.is_some();
    let color = colours(scoop.enabled(COLOR), line.json, &|name| env.get(name).map(str::to_string));
    let mut ctx = Ctx {
        scoop,
        env,
        t,
        lang: line.lang.clone(),
        json: line.json,
        root_given,
        system_arch: outside.system_arch,
        system: outside.system,
        color,
        out,
        err,
    };
    // The commands the user wants from Scoop itself (`rscoop_use_scoop`).
    if native && uses_scoop(&ctx.scoop, &line.command) {
        native = false;
    }
    // `<command> -h`: `scoop.ps1` shows `scoop help <command>` for it.
    let asks_help = matches!(line.args.first().map(String::as_str), Some("-h" | "--help" | "/?"));
    if !native && asks_help && line.command != "scoop" {
        if let Some(code) = command_help(&mut ctx, &line.command) {
            return code;
        }
    }
    if !native {
        let mut args = line.args.clone();
        if line.command != "scoop" {
            args.insert(0, line.command.clone());
        }
        return delegate::run(&mut ctx, &args, root_given);
    }
    let args = &line.args;
    let code = run_native(&mut ctx, &line, args, &outside);
    // The PowerShell sessions kept from one app to the next end with the command.
    machinery::end_kept();
    code
}

fn run_native(ctx: &mut Ctx, line: &Line, args: &[String], outside: &Outside) -> i32 {
    match line.command.as_str() {
        "list" => listing::list(ctx, args),
        "search" => listing::search(ctx, args),
        "export" => listing::export(ctx, args),
        "info" => query::info(ctx, args),
        "cat" => query::cat(ctx, args),
        "which" => query::which(ctx, args),
        "prefix" => query::prefix(ctx, args),
        "depends" => query::depends(ctx, args),
        "home" => query::home(ctx, args),
        "status" => state::status(ctx, args),
        "update" if update_apps::updates_apps(args) => update_apps::run(ctx, args),
        "update" => update::sync(ctx, args),
        "bucket" => match args.first().map(String::as_str) {
            Some("add") => bucket::add(ctx, &args[1..]),
            Some("add-fast") => bucket::add_fast(ctx, &args[1..]),
            Some("rm") => bucket::rm(ctx, &args[1..]),
            Some("unused") => extras::unused_buckets(ctx),
            _ => state::bucket(ctx, args),
        },
        "cache" => match args.first().map(String::as_str) {
            Some("rm") => maintain::cache_rm(ctx, &args[1..]),
            _ => state::cache(ctx, args),
        },
        "config" => match args {
            [] => state::config(ctx, args),
            [name] if name != "rm" => state::config(ctx, args),
            _ => maintain::config_write(ctx, args),
        },
        "download" => download::run(ctx, args),
        "cleanup" => maintain::cleanup(ctx, args),
        "hold" => maintain::hold(ctx, args, true),
        "unhold" => maintain::hold(ctx, args, false),
        "alias" => maintain::alias(ctx, args),
        "shim" => shim::run(ctx, args),
        "install" => install::run(ctx, args),
        "import" => import::run(ctx, args),
        "outdated" => extras::outdated(ctx),
        "leaves" => extras::leaves(ctx),
        "uses" => extras::uses(ctx, args),
        "size" => extras::size(ctx, args),
        "hook" => extras::hook(ctx),
        "repair" => repair::run(ctx, args),
        "schedule" => schedule::run(ctx, args),
        "reset" => reset::run(ctx, args),
        "uninstall" => uninstall::run(ctx, args),
        "checkup" => checkup::run(ctx, args, outside),
        _ => help(ctx, args),
    }
}

/// The help of one command, or None when Scoop is to show it: for a command
/// Scoop has, its help read from the script as `scoop help` reads it
/// ([`rt_scoop::help`]); for one only rscoop-cli has, its own.
fn command_help(ctx: &mut Ctx, command: &str) -> Option<i32> {
    use rt_scoop::help::{self, Source};
    match help::source(&ctx.scoop, command) {
        Some(Source::File(file)) => {
            let script = rt_scoop::json::read_text(&file).unwrap_or_default();
            for text in help::texts(&script) {
                let text = if ctx.color { text.split('\n').map(paint::help_line).collect::<Vec<_>>().join("\n") } else { text };
                let _ = writeln!(ctx.out, "{text}");
            }
            // What rscoop-cli's checkup has more than Scoop's.
            let more = match command.to_ascii_lowercase().as_str() {
                "checkup" => Some("scheck.full"),
                "bucket" => Some("bucket.help_fast"),
                _ => None,
            };
            if let Some(key) = more {
                let line = ctx.t.get(key).to_string();
                ctx.say_as(line, paint::DIM);
            }
            Some(0)
        }
        Some(Source::Scoop) => None,
        None => {
            let (name, usage, key) = NATIVE.iter().find(|(name, _, _)| name.eq_ignore_ascii_case(command))?;
            let head = format!("{}:", ctx.t.get("cli.usage"));
            let head = if ctx.color { paint::wrap(paint::HEADER, &head) } else { head };
            let text = format!("{head} rscoop-cli {name} {usage}\n\n{}", ctx.t.get(key));
            ctx.say(text);
            Some(0)
        }
    }
}

fn help(ctx: &mut Ctx, args: &[String]) -> i32 {
    if let Some(command) = args.first() {
        // Otherwise Scoop's own answer (an old alias shim, no such command).
        return command_help(ctx, command).unwrap_or_else(|| delegate::run(ctx, &["help".to_string(), command.clone()], false));
    }
    let c = |code: &str, text: &str| if ctx.color { paint::wrap(code, text) } else { text.to_string() };
    let usage = c(paint::HEADER, &format!("{}:", ctx.t.get("cli.usage")));
    let mut text = format!("{usage} rscoop-cli <{}> [--json] [--root PATH] [--lang LANG]\n\n", ctx.t.get("cli.command"));
    for (name, usage, key) in NATIVE {
        let pad = " ".repeat(25usize.saturating_sub(name.chars().count() + usage.chars().count()));
        text += &format!("  {} {}{pad} {}\n", c(paint::NAME, name), c(paint::DIM, usage), ctx.t.get(key));
    }
    text += &format!("\n{}\n\n{}", ctx.t.get("cli.others"), ctx.t.get("cli.checker"));
    ctx.say(text);
    0
}
