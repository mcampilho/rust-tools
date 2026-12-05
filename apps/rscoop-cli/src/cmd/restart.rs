//! `update --restart` (only rscoop-cli): the programs of an app that are
//! running are closed before it is updated and started again afterwards, with
//! the command line and working folder they had, from the new version.
//!
//! - Closed: every process running from the app's folder, all or none. Their
//!   windows are asked to close first; when one still shows a window
//!   afterwards (it is asking the user something, such as whether to save, or
//!   will not close now), none is ended and the app is not updated; else those
//!   still running are ended.
//! - Started again: the processes the app's own processes did not start (not
//!   the helpers an app starts itself), and only programs with a window: a
//!   console program belongs to the terminal or the program that started it.
//!   Each one as a child of the program that started it, if it is there still.
//! - A path into the old version's folder becomes the same path in `current`.

use super::Ctx;
use rt_scoop::system::{Launch, Process};
use std::path::Path;

/// A program to start again after the update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Again {
    pub launch: Launch,
    pub parent: u32,
    /// The process it was.
    pub id: u32,
}

/// What was closed for an update: what to start again, and the programs
/// closed that are not started again.
#[derive(Default, Debug)]
pub struct Closed {
    pub again: Vec<Again>,
    pub not_again: Vec<Process>,
}

/// `text` with the folder of one version of the app (`apps\x\1.2`, any case)
/// written as `apps\x\current`.
pub fn to_current(text: &str, app_dir: &Path) -> String {
    let base = app_dir.display().to_string().trim_end_matches('\\').to_string();
    let lower = text.to_ascii_lowercase();
    let prefix = format!("{}\\", base.to_ascii_lowercase());
    let mut out = String::new();
    let mut rest = 0;
    let mut from = 0;
    while let Some(at) = lower[from..].find(&prefix).map(|i| i + from) {
        let version_start = at + prefix.len();
        let version_end = lower[version_start..].find(['\\', '"', ' ']).map_or(lower.len(), |i| i + version_start);
        let version = &lower[version_start..version_end];
        if !version.is_empty() && version != "current" {
            out.push_str(&text[rest..version_start]);
            out.push_str("current");
            rest = version_end;
        }
        from = version_end.max(at + 1);
    }
    out.push_str(&text[rest..]);
    out
}

/// Which of the app's processes to start again: those not started by another
/// of them, with a window (`gui`), once for each command line.
pub fn plan(running: &[Process], launches: &dyn Fn(u32) -> Option<Launch>, gui: &dyn Fn(&Path) -> bool, app_dir: &Path) -> Closed {
    let mut closed = Closed::default();
    for p in running {
        let top = !running.iter().any(|other| other.id == p.parent);
        let launch = launches(p.id).filter(|_| top && gui(&p.path));
        match launch {
            Some(l) => {
                let launch = Launch {
                    command_line: to_current(&l.command_line, app_dir),
                    dir: l.dir.map(|d| to_current(&d.display().to_string(), app_dir).into()),
                };
                if !closed.again.iter().any(|a| a.launch.command_line == launch.command_line) {
                    closed.again.push(Again { launch, parent: p.parent, id: p.id });
                }
            }
            None if top => closed.not_again.push(p.clone()),
            None => {}
        }
    }
    closed
}

/// Closes the app's running programs. Ok: what to start again (nothing was
/// running: empty). Err: some would not close; the app is not to be updated.
pub fn close_app(ctx: &mut Ctx, app: &str, global: bool) -> Result<Closed, ()> {
    let dir = ctx.scoop.app(app, global);
    let running = rt_scoop::system::running_from(ctx.system, &dir);
    if running.is_empty() {
        return Ok(Closed::default());
    }
    let system = ctx.system;
    let closed = plan(&running, &|id| system.launch_of(id), &|p| rt_scoop::shims::pe_subsystem(p) == 2, &dir);
    let names: Vec<String> = running.iter().map(|p| format!("{} ({})", p.name, p.id)).collect();
    let line = ctx.t.fill("restart.closing", &[("app", app), ("names", &names.join(", "))]);
    ctx.say(line);
    let _ = ctx.out.flush();
    let ids: Vec<u32> = running.iter().map(|p| p.id).collect();
    let left = ctx.system.close(&ids);
    if !left.is_empty() {
        ctx.warn("restart.left", &[("app", app)]);
        // Those that show a window first: they are the reason.
        let windowed = |p: &&Process| rt_scoop::shims::pe_subsystem(&p.path) == 2 && !running.iter().any(|o| o.id == p.parent);
        let (first, rest): (Vec<&Process>, Vec<&Process>) = running.iter().filter(|p| left.contains(&p.id)).partition(windowed);
        for p in first.into_iter().chain(rest) {
            let line = format!("  {} ({}) {}", p.name, p.id, p.path.display());
            ctx.say(line);
        }
        // A window that did close (one of several) is opened again; what is
        // still running is not started a second time.
        let still: Vec<u32> = ctx.system.processes().iter().map(|p| p.id).collect();
        let ended = Closed {
            again: closed.again.into_iter().filter(|a| !still.contains(&a.id)).collect(),
            not_again: closed.not_again.into_iter().filter(|p| !still.contains(&p.id)).collect(),
        };
        start_again(ctx, &ended);
        return Err(());
    }
    Ok(closed)
}

/// Starts again what [`close_app`] closed, and says what it does not start.
pub fn start_again(ctx: &mut Ctx, closed: &Closed) {
    for again in &closed.again {
        match ctx.system.start(&again.launch, again.parent) {
            Ok(()) => {
                let line = ctx.t.fill("restart.started", &[("command", &again.launch.command_line)]);
                ctx.say(line);
            }
            Err(why) => ctx.warn("restart.failed", &[("command", &again.launch.command_line), ("why", &why)]),
        }
    }
    for p in &closed.not_again {
        let line = ctx.t.fill("restart.not_again", &[("name", &p.name), ("id", &p.id.to_string())]);
        ctx.say(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn version_folders_become_current() {
        let dir = Path::new(r"C:\s\apps\chat");
        assert_eq!(
            to_current(r#""C:\S\Apps\Chat\26.1\Chat.exe" --x C:\s\apps\chat\26.1"#, dir),
            r#""C:\S\Apps\Chat\current\Chat.exe" --x C:\s\apps\chat\current"#
        );
        assert_eq!(to_current(r"C:\s\apps\chat\current\a.exe", dir), r"C:\s\apps\chat\current\a.exe");
        assert_eq!(to_current(r"C:\s\apps\chatter\1.0\a.exe", dir), r"C:\s\apps\chatter\1.0\a.exe");
    }

    #[test]
    fn only_the_programs_started_from_outside_with_a_window_start_again() {
        let dir = Path::new(r"C:\s\apps\chat");
        let p = |id: u32, name: &str, parent: u32| Process { id, name: name.into(), path: dir.join("1.0").join(name), parent };
        // 10: the app (started by Explorer, 1); 11 and 12: its helpers; 20 a
        // console program started by a terminal (2); 30 the app again, the same line.
        let running = [p(10, "chat.exe", 1), p(11, "chat.exe", 10), p(12, "helper.exe", 11), p(20, "cli.exe", 2), p(30, "chat.exe", 1)];
        let launches = |id: u32| {
            Some(Launch {
                command_line: format!(r#""C:\s\apps\chat\1.0\{}""#, if id == 20 { "cli.exe" } else { "chat.exe" }),
                dir: Some(PathBuf::from(r"C:\s\apps\chat\1.0")),
            })
        };
        let gui = |path: &Path| !path.ends_with("cli.exe");
        let closed = plan(&running, &launches, &gui, dir);
        assert_eq!(
            closed.again,
            [Again {
                launch: Launch {
                    command_line: r#""C:\s\apps\chat\current\chat.exe""#.into(),
                    dir: Some(PathBuf::from(r"C:\s\apps\chat\current"))
                },
                parent: 1,
                id: 10
            }]
        );
        assert_eq!(closed.not_again.iter().map(|p| p.id).collect::<Vec<_>>(), [20]);
    }
}
