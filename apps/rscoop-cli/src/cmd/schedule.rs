//! `schedule` (only rscoop-cli): maintenance in a task of the user's in the
//! Windows Task Scheduler (no administrator needed), run with no window
//! (`conhost --headless`). Its steps: `update` (Scoop, the buckets and every
//! app), `cleanup` (old versions and outdated downloads), `backup` (the
//! `export -c` of the installation) and `checkup` (`checkup full`). Each
//! step is rscoop-cli run again, so one that fails does not stop the others.
//!
//! - `schedule add [--tasks list] [--every daily|weekly|monthly] [--day d] [--at HH:MM] [--no-restart]`
//!   (by default every day at 01:00: update, cleanup, backup; the update with
//!   `--restart`, which closes the programs of an app to update it and starts
//!   them again)
//! - `schedule show`, `schedule rm`
//! - `schedule run [--tasks list] [--restart] [--log]`: the steps now (the task uses `--log`)

use super::args::{getopt, Spec};
use super::{paint, Ctx};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The name of the task.
pub const TASK: &str = "rscoop-cli maintenance";
/// The steps, in the order they run.
pub const STEPS: [&str; 5] = ["update", "repair", "cleanup", "backup", "checkup"];
const DEFAULT_STEPS: [&str; 3] = ["update", "cleanup", "backup"];
/// Logs and backups kept.
const KEEP_LOGS: usize = 20;
const KEEP_BACKUPS: usize = 10;

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Every {
    Daily,
    /// A day of the week, one of [`DAYS`].
    Weekly(&'static str),
    /// A day of the month.
    Monthly(u8),
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Plan {
    pub steps: Vec<String>,
    pub every: Every,
    pub at: (u8, u8),
    /// `update * --restart`.
    pub restart: bool,
}

/// The steps of `--tasks` (`a,b`): in their own order. Err: one not known.
pub fn parse_steps(text: &str) -> Result<Vec<String>, String> {
    let asked: Vec<String> = text.split([',', ' ', ';']).filter(|s| !s.is_empty()).map(str::to_lowercase).collect();
    if let Some(bad) = asked.iter().find(|s| !STEPS.contains(&s.as_str())) {
        return Err(bad.clone());
    }
    Ok(STEPS.iter().filter(|s| asked.iter().any(|a| a == *s)).map(|s| s.to_string()).collect())
}

/// `HH:MM`.
pub fn parse_at(text: &str) -> Option<(u8, u8)> {
    let (h, m) = text.split_once(':')?;
    let (h, m): (u8, u8) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

/// A day of the week, in English, Portuguese or Spanish, whole or by its first letters.
fn weekday(text: &str) -> Option<&'static str> {
    let t: String = text.trim().to_lowercase().replace(['á', 'à'], "a").replace('é', "e").replace('ç', "c");
    const NAMES: [[&str; 3]; 7] = [
        ["monday", "segunda", "lunes"],
        ["tuesday", "terca", "martes"],
        ["wednesday", "quarta", "miercoles"],
        ["thursday", "quinta", "jueves"],
        ["friday", "sexta", "viernes"],
        ["saturday", "sabado", "sabado"],
        ["sunday", "domingo", "domingo"],
    ];
    if t.len() < 3 {
        return None;
    }
    NAMES.iter().position(|names| names.iter().any(|n| n.starts_with(&t))).map(|i| DAYS[i])
}

/// `--every` and `--day`.
pub fn parse_every(every: &str, day: Option<&str>) -> Result<Every, String> {
    match every.to_lowercase().as_str() {
        "daily" | "day" => Ok(Every::Daily),
        "weekly" | "week" => match day {
            None => Ok(Every::Weekly("Sunday")),
            Some(d) => weekday(d).map(Every::Weekly).ok_or_else(|| d.to_string()),
        },
        "monthly" | "month" => match day {
            None => Ok(Every::Monthly(1)),
            Some(d) => d.parse::<u8>().ok().filter(|n| (1..=31).contains(n)).map(Every::Monthly).ok_or_else(|| d.to_string()),
        },
        other => Err(other.to_string()),
    }
}

/// Text for XML.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// What the task runs: rscoop-cli, with no window.
pub fn action(plan: &Plan, exe: &Path, root: Option<&Path>) -> (String, String) {
    let mut args = format!("--headless \"{}\"", exe.display());
    if let Some(root) = root {
        args += &format!(" --root \"{}\"", root.display());
    }
    args += &format!(" schedule run --tasks {}", plan.steps.join(","));
    if plan.restart {
        args += " --restart";
    }
    args += " --log";
    ("conhost.exe".to_string(), args)
}

/// The task, as the XML `schtasks /create /xml` takes: the user's, with his
/// rights; started late when the PC was off at the time, only with a network.
pub fn task_xml(plan: &Plan, exe: &Path, root: Option<&Path>, user: &str, date: &str) -> String {
    let (h, m) = plan.at;
    let start = format!("{date}T{h:02}:{m:02}:00");
    let schedule = match &plan.every {
        Every::Daily => "<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>".to_string(),
        Every::Weekly(day) => format!("<ScheduleByWeek><DaysOfWeek><{day} /></DaysOfWeek><WeeksInterval>1</WeeksInterval></ScheduleByWeek>"),
        Every::Monthly(d) => format!(
            "<ScheduleByMonth><DaysOfMonth><Day>{d}</Day></DaysOfMonth><Months><January /><February /><March /><April /><May /><June /><July /><August /><September /><October /><November /><December /></Months></ScheduleByMonth>"
        ),
    };
    let (command, arguments) = action(plan, exe, root);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>rscoop-cli: Scoop maintenance ({steps}). See: rscoop-cli schedule show</Description>
  </RegistrationInfo>
  <Triggers>
    <CalendarTrigger>
      <StartBoundary>{start}</StartBoundary>
      <Enabled>true</Enabled>
      {schedule}
    </CalendarTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>true</RunOnlyIfNetworkAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <ExecutionTimeLimit>PT4H</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
      <Arguments>{arguments}</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        steps = escape(&plan.steps.join(", ")),
        user = escape(user),
        command = escape(&command),
        arguments = escape(&arguments),
    )
}

/// The plan of a task's XML (as `schtasks /query /xml` gives it back).
pub fn read_plan(xml: &str) -> Option<Plan> {
    let between = |open: &str, close: &str| -> Option<String> {
        let a = xml.find(open)? + open.len();
        let b = xml[a..].find(close)? + a;
        Some(xml[a..b].trim().to_string())
    };
    let arguments = between("<Arguments>", "</Arguments>")?.replace("&quot;", "\"");
    let restart = arguments.split(' ').any(|a| a == "--restart");
    let steps = arguments.split_once("--tasks ")?.1.split(' ').next()?.to_string();
    let steps = parse_steps(&steps).ok()?;
    let start = between("<StartBoundary>", "</StartBoundary>")?;
    let at = parse_at(start.split_once('T')?.1.get(..5)?)?;
    let every = if xml.contains("<ScheduleByWeek>") {
        Every::Weekly(DAYS.iter().copied().find(|d| xml.contains(&format!("<{d} />")) || xml.contains(&format!("<{d}/>")))?)
    } else if xml.contains("<ScheduleByMonth>") {
        Every::Monthly(between("<Day>", "</Day>")?.parse().ok()?)
    } else {
        Every::Daily
    };
    Some(Plan { steps, every, at, restart })
}

fn when(ctx: &Ctx, plan: &Plan) -> String {
    let (h, m) = plan.at;
    let time = format!("{h:02}:{m:02}");
    match &plan.every {
        Every::Daily => ctx.t.fill("schedule.daily", &[("time", &time)]),
        Every::Weekly(day) => {
            let i = DAYS.iter().position(|d| d == day).unwrap_or(6);
            let name = ctx.t.get(&format!("schedule.day{i}")).to_string();
            ctx.t.fill("schedule.weekly", &[("day", &name), ("time", &time)])
        }
        Every::Monthly(d) => ctx.t.fill("schedule.monthly", &[("day", &d.to_string()), ("time", &time)]),
    }
}

/// rscoop-cli itself, for the task and the steps.
fn this_exe(ctx: &Ctx) -> Option<PathBuf> {
    ctx.env.get("RSCOOP_EXE").map(PathBuf::from).or_else(|| std::env::current_exe().ok().map(|p| rt_scoop::disk::plain(&p)))
}

/// `%LOCALAPPDATA%\rscoop\<name>`.
fn data_dir(ctx: &Ctx, name: &str) -> Option<PathBuf> {
    ctx.env.get("LOCALAPPDATA").filter(|v| !v.is_empty()).map(|base| Path::new(base).join("rscoop").join(name))
}

fn stamp() -> String {
    crate::sys::local_time(std::time::SystemTime::now()).short.replace([' ', ':'], "-")
}

/// Keeps the newest `keep` files of `dir` that end with `ext`.
fn keep_newest(dir: &Path, ext: &str, keep: usize) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)))
        .collect();
    // The names begin with the date and time.
    files.sort();
    let extra = files.len().saturating_sub(keep);
    for old in files.into_iter().take(extra) {
        let _ = std::fs::remove_file(old);
    }
}

fn schtasks(args: &[&str]) -> std::io::Result<std::process::Output> {
    Command::new("schtasks.exe").args(args).output()
}

const SPEC: [Spec; 7] = [
    ('t', "tasks", true),
    ('e', "every", true),
    ('d', "day", true),
    ('a', "at", true),
    ('l', "log", false),
    ('r', "restart", false),
    ('n', "no-restart", false),
];

pub fn run(ctx: &mut Ctx, args: &[String]) -> i32 {
    let (sub, rest) = match args.split_first() {
        Some((s, r)) => (s.to_lowercase(), r),
        None => ("show".to_string(), args),
    };
    let opts = match getopt(rest, &SPEC) {
        Ok(o) => o,
        Err(option) => return ctx.fail("cli.unknown_option", &[("opt", &option)]),
    };
    let steps = match opts.value('t').map(parse_steps).unwrap_or_else(|| Ok(DEFAULT_STEPS.iter().map(|s| s.to_string()).collect())) {
        Ok(s) if !s.is_empty() => s,
        Ok(_) => return ctx.fail("schedule.no_steps", &[("steps", &STEPS.join(", "))]),
        Err(bad) => return ctx.fail("schedule.bad_step", &[("step", &bad), ("steps", &STEPS.join(", "))]),
    };
    match sub.as_str() {
        "add" => add(ctx, &opts, steps),
        "show" => show(ctx),
        "rm" | "remove" => remove(ctx),
        "run" => run_steps(ctx, &steps, opts.has('r'), opts.has('l')),
        other => ctx.fail("schedule.unknown", &[("what", other)]),
    }
}

fn add(ctx: &mut Ctx, opts: &super::args::Opts, steps: Vec<String>) -> i32 {
    // Scoop's buckets change every day.
    let every = match parse_every(opts.value('e').unwrap_or("daily"), opts.value('d')) {
        Ok(e) => e,
        Err(bad) => return ctx.fail("schedule.bad_when", &[("what", &bad)]),
    };
    let Some(at) = parse_at(opts.value('a').unwrap_or("01:00")) else {
        return ctx.fail("schedule.bad_when", &[("what", opts.value('a').unwrap_or(""))]);
    };
    let plan = Plan { steps, every, at, restart: !opts.has('n') };
    let Some(exe) = this_exe(ctx) else { return ctx.fail("schedule.failed", &[("why", "rscoop-cli.exe")]) };
    let user = match (ctx.env.get("USERDOMAIN"), ctx.env.get("USERNAME")) {
        (Some(d), Some(u)) if !d.is_empty() => format!("{d}\\{u}"),
        (_, Some(u)) => u.to_string(),
        _ => return ctx.fail("schedule.failed", &[("why", "USERNAME")]),
    };
    let date = crate::sys::local_time(std::time::SystemTime::now()).short.chars().take(10).collect::<String>();
    let root = ctx.root_given.then(|| ctx.scoop.root.clone());
    let xml = task_xml(&plan, &exe, root.as_deref(), &user, &date);
    // UTF-16 with its BOM, as schtasks reads it.
    let file = std::env::temp_dir().join(format!("rscoop-task-{}.xml", std::process::id()));
    let bytes: Vec<u8> = [0xFFu8, 0xFE].into_iter().chain(xml.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    if let Err(e) = std::fs::write(&file, bytes) {
        return ctx.fail("schedule.failed", &[("why", &e.to_string())]);
    }
    let made = schtasks(&["/create", "/tn", TASK, "/xml", &file.display().to_string(), "/f"]);
    let _ = std::fs::remove_file(&file);
    match made {
        Ok(out) if out.status.success() => {
            let line = ctx.t.fill("schedule.added", &[("steps", &plan.steps.join(", ")), ("when", &when(ctx, &plan)), ("task", TASK)]);
            ctx.say_as(line, paint::GOOD);
            if let Some(logs) = data_dir(ctx, "schedule") {
                let line = ctx.t.fill("schedule.logs", &[("path", &ctx.friendly(&logs))]);
                ctx.say(line);
            }
            0
        }
        Ok(out) => ctx.fail("schedule.failed", &[("why", String::from_utf8_lossy(&out.stderr).trim())]),
        Err(e) => ctx.fail("schedule.failed", &[("why", &e.to_string())]),
    }
}

fn show(ctx: &mut Ctx) -> i32 {
    let xml = match schtasks(&["/query", "/tn", TASK, "/xml"]) {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).to_string(),
        _ => {
            let line = ctx.t.get("schedule.none").to_string();
            ctx.say(line);
            return 0;
        }
    };
    let mut pairs = vec![(ctx.t.get("schedule.task").to_string(), TASK.to_string())];
    if let Some(plan) = read_plan(&xml) {
        pairs.push((ctx.t.get("schedule.when").to_string(), when(ctx, &plan)));
        pairs.push((ctx.t.get("schedule.steps").to_string(), plan.steps.join(", ")));
    }
    // /fo csv /v: the columns are in the same order in every language.
    if let Ok(out) = schtasks(&["/query", "/tn", TASK, "/fo", "csv", "/v", "/nh"]) {
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let cells: Vec<String> = text.lines().next().unwrap_or("").split("\",\"").map(|c| c.trim_matches('"').to_string()).collect();
        for (key, i) in [("schedule.next", 2), ("schedule.last", 5), ("schedule.result", 6)] {
            if let Some(v) = cells.get(i) {
                pairs.push((ctx.t.get(key).to_string(), v.clone()));
            }
        }
    }
    if let Some(logs) = data_dir(ctx, "schedule") {
        pairs.push((ctx.t.get("schedule.log_dir").to_string(), ctx.friendly(&logs)));
    }
    ctx.pairs(&pairs);
    0
}

fn remove(ctx: &mut Ctx) -> i32 {
    match schtasks(&["/delete", "/tn", TASK, "/f"]) {
        Ok(out) if out.status.success() => {
            let line = ctx.t.fill("schedule.removed", &[("task", TASK)]);
            ctx.say(line);
            0
        }
        _ => {
            let line = ctx.t.get("schedule.none").to_string();
            ctx.say(line);
            0
        }
    }
}

/// The steps, now: each one rscoop-cli again. With `log`, everything goes
/// to a new file in `%LOCALAPPDATA%\rscoop\schedule` (the newest kept).
/// The commands of rscoop-cli one step runs (`backup` is done here).
fn step_commands(step: &str, steps: &[String], restart: bool) -> Vec<Vec<&'static str>> {
    match step {
        "update" if restart => vec![vec!["update"], vec!["update", "*", "--restart"]],
        "update" => vec![vec!["update"], vec!["update", "*"]],
        // With no one to ask: never removes an app (-k); the buckets were
        // just updated when the update step ran.
        "repair" if steps.iter().any(|s| s == "update") => vec![vec!["repair", "-k", "-u"]],
        "repair" => vec![vec!["repair", "-k"]],
        "cleanup" => vec![vec!["cleanup", "*", "-k"]],
        "checkup" => vec![vec!["checkup", "full"]],
        _ => Vec::new(),
    }
}

fn run_steps(ctx: &mut Ctx, steps: &[String], restart: bool, log: bool) -> i32 {
    use std::io::Write;
    let Some(exe) = this_exe(ctx) else { return ctx.fail("schedule.failed", &[("why", "rscoop-cli.exe")]) };
    let mut file = None;
    if log {
        let Some(dir) = data_dir(ctx, "schedule") else { return ctx.fail("schedule.failed", &[("why", "LOCALAPPDATA")]) };
        let _ = std::fs::create_dir_all(&dir);
        match std::fs::File::create(dir.join(format!("{}.log", stamp()))) {
            Ok(f) => file = Some(f),
            Err(e) => return ctx.fail("schedule.failed", &[("why", &e.to_string())]),
        }
        keep_newest(&dir, "log", KEEP_LOGS);
    }
    let say = |ctx: &mut Ctx, file: &mut Option<std::fs::File>, line: String| match file {
        Some(f) => {
            let _ = writeln!(f, "{line}");
        }
        None => ctx.say_as(line, paint::NAME),
    };
    let mut root_args: Vec<String> = Vec::new();
    if ctx.root_given {
        root_args = vec!["--root".into(), ctx.scoop.root.display().to_string()];
    }
    let mut results: Vec<(String, i32)> = Vec::new();
    for step in steps {
        let time = crate::sys::local_time(std::time::SystemTime::now()).short;
        say(ctx, &mut file, format!("== {step} ({time})"));
        let commands = step_commands(step, steps, restart);
        let mut code = 0;
        let _ = ctx.out.flush();
        if step == "backup" {
            code = backup(ctx, &exe, &root_args, &mut file);
        }
        for words in commands {
            let mut command = Command::new(&exe);
            command.args(&root_args).args(&words).env_remove("RSCOOP_HOOK");
            if let Some(f) = &file {
                command.env("NO_COLOR", "1");
                if let (Ok(out), Ok(err)) = (f.try_clone(), f.try_clone()) {
                    command.stdout(Stdio::from(out)).stderr(Stdio::from(err)).stdin(Stdio::null());
                }
            }
            let ended = command.status().map(|s| s.code().unwrap_or(1)).unwrap_or(1);
            if ended != 0 {
                code = ended;
            }
        }
        results.push((step.clone(), code));
    }
    // `checkup full` ends with 1 when it finds problems, `repair` when it left
    // something: that is their report, not a failure.
    let found = |s: &str, c: i32| (s == "checkup" || s == "repair") && c == 1;
    let summary: Vec<String> = results
        .iter()
        .map(|(s, c)| match *c {
            0 => format!("{s} ok"),
            c if found(s, c) => ctx.t.fill("schedule.problems", &[("step", s)]),
            c => ctx.t.fill("schedule.step_failed", &[("step", s), ("code", &c.to_string())]),
        })
        .collect();
    let line = ctx.t.fill("schedule.done", &[("steps", &summary.join(", "))]);
    say(ctx, &mut file, line);
    i32::from(results.iter().any(|(s, c)| *c != 0 && !found(s, *c)))
}

/// `export -c` into `%LOCALAPPDATA%\rscoop\backups\scoopfile-<date>.json`.
fn backup(ctx: &mut Ctx, exe: &Path, root_args: &[String], log: &mut Option<std::fs::File>) -> i32 {
    use std::io::Write;
    let Some(dir) = data_dir(ctx, "backups") else { return 1 };
    let _ = std::fs::create_dir_all(&dir);
    let target = dir.join(format!("scoopfile-{}.json", stamp()));
    let out = Command::new(exe).args(root_args).args(["export", "-c"]).env_remove("RSCOOP_HOOK").env("NO_COLOR", "1").output();
    let line = match out {
        Ok(o) if o.status.success() && std::fs::write(&target, &o.stdout).is_ok() => {
            keep_newest(&dir, "json", KEEP_BACKUPS);
            ctx.t.fill("schedule.saved", &[("path", &ctx.friendly(&target))])
        }
        Ok(o) => {
            let line = String::from_utf8_lossy(&o.stderr).trim().to_string();
            match log {
                Some(f) => {
                    let _ = writeln!(f, "{line}");
                }
                None => ctx.warn("error.config", &[("why", &line)]),
            }
            return 1;
        }
        Err(e) => {
            ctx.warn("error.config", &[("why", &e.to_string())]);
            return 1;
        }
    };
    match log {
        Some(f) => {
            let _ = writeln!(f, "{line}");
        }
        None => ctx.say(line),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_and_the_xml_of_the_task() {
        assert_eq!(parse_steps("cleanup,update").unwrap(), ["update", "cleanup"]);
        // repair right after update, never removing an app.
        let steps = parse_steps("backup,repair,update").unwrap();
        assert_eq!(steps, ["update", "repair", "backup"]);
        assert_eq!(step_commands("repair", &steps, true), [["repair", "-k", "-u"]]);
        assert_eq!(step_commands("repair", &["repair".to_string()], false), [["repair", "-k"]]);
        assert_eq!(step_commands("update", &steps, true)[1], ["update", "*", "--restart"]);
        assert_eq!(step_commands("update", &steps, false)[1], ["update", "*"]);
        assert_eq!(parse_steps("backup x"), Err("x".into()));
        assert_eq!(parse_at("1:05"), Some((1, 5)));
        assert_eq!(parse_at("24:00"), None);
        assert_eq!(parse_every("weekly", Some("dom")), Ok(Every::Weekly("Sunday")));
        assert_eq!(parse_every("weekly", Some("Wed")), Ok(Every::Weekly("Wednesday")));
        assert_eq!(parse_every("weekly", Some("terça")), Ok(Every::Weekly("Tuesday")));
        assert_eq!(parse_every("monthly", Some("15")), Ok(Every::Monthly(15)));
        assert!(parse_every("monthly", Some("32")).is_err() && parse_every("hourly", None).is_err());
        let exe = Path::new(r"C:\Users\x\scoop\apps\rscoop-cli\current\rscoop-cli.exe");
        for (every, restart) in [(Every::Daily, true), (Every::Weekly("Friday"), false), (Every::Monthly(3), false)] {
            let plan = Plan { steps: vec!["update".into(), "backup".into()], every, at: (1, 0), restart };
            let xml = task_xml(&plan, exe, None, r"PC\x", "2026-12-02");
            assert!(xml.contains("<StartBoundary>2026-12-02T01:00:00</StartBoundary>") && xml.contains("<UserId>PC\\x</UserId>"));
            let restart = if restart { " --restart" } else { "" };
            assert!(xml.contains(&format!(
                "--headless &quot;C:\\Users\\x\\scoop\\apps\\rscoop-cli\\current\\rscoop-cli.exe&quot; schedule run --tasks update,backup{restart} --log"
            )));
            // What `show` reads back is what was asked.
            assert_eq!(read_plan(&xml), Some(plan));
        }
    }
}
