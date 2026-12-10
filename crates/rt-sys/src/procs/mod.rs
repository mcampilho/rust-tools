//! Other programs: which are running, how one was started (its command line
//! and working folder), closing, ending, suspending and resuming them, and
//! starting one again as it was. Used by `update --restart` of rscoop-cli
//! (through `rt_scoop::system`) and by rpause.
//!
//! Windows reads the command line with `NtQueryInformationProcess` and the
//! working folder from the process's PEB, closes by `WM_CLOSE` to the
//! windows, and starts again with the old parent (or Explorer) as parent, so
//! the program gets that parent's token: never elevated when it was not.
//! Linux reads `/proc/<pid>/cmdline` and `cwd`, closes with `SIGTERM` (then
//! `SIGKILL`), and suspends with `SIGSTOP`/`SIGCONT`.

use std::path::PathBuf;
use std::time::Duration;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod win;

#[cfg(target_os = "linux")]
use linux as imp;
#[cfg(windows)]
use win as imp;

/// A running program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub id: u32,
    pub name: String,
    pub path: PathBuf,
    /// The program that started it (it may have ended since).
    pub parent: u32,
}

/// How a program was started: enough to start it again the same way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// The whole command line, the program first. On Linux the arguments
    /// are quoted as a POSIX shell would read them ([`quote_args`]).
    pub command_line: String,
    /// Its working folder, when it could be read.
    pub dir: Option<PathBuf>,
}

/// What else can be told about a process, each part when it could be read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Details {
    /// It runs for the user of this desktop (Windows: the one Explorer runs for,
    /// even when this program was elevated with another account).
    pub mine: Option<bool>,
    /// It runs with administrator rights (Windows: an elevated token).
    pub elevated: Option<bool>,
    /// It runs in this program's session (Windows; always true on Linux).
    pub this_session: bool,
    /// The memory it uses now (working set, resident set), in bytes.
    pub memory: Option<u64>,
    /// When it started, in the system's own units: with the id, it tells
    /// the same process from a later one that took its id.
    pub started: Option<u64>,
}

/// How long windows have to close (Windows), or programs to end after
/// `SIGTERM` (Linux), before they are ended.
pub const CLOSE_WAIT: Duration = Duration::from_secs(10);

/// The processes this program can see: on Windows those whose path can be
/// read; on Linux all of `/proc`.
pub fn processes() -> Vec<Process> {
    imp::processes()
}

/// The command line and working folder of a process.
pub fn launch_of(id: u32) -> Option<Launch> {
    imp::launch_of(id)
}

/// The rest of what can be told about a process.
pub fn details(id: u32) -> Details {
    imp::details(id)
}

/// The processes with a visible window (Windows: top-level, not tool
/// windows); empty elsewhere.
pub fn with_windows() -> std::collections::HashSet<u32> {
    imp::with_windows()
}

/// The process of the desktop's shell (Explorer); 0 when there is none.
pub fn shell_process() -> u32 {
    imp::shell_process()
}

/// The description in a program's version information ("Google Chrome"),
/// when it has one (Windows only).
pub fn description(path: &std::path::Path) -> Option<String> {
    imp::description(path)
}
/// The company in a program's version information ("Google LLC"), when it
/// has one (Windows only).
pub fn company(path: &std::path::Path) -> Option<String> {
    imp::company(path)
}

/// This program runs as another account than the desktop's user (Windows: a
/// standard user's program elevated with an administrator's password).
pub fn other_account() -> bool {
    imp::other_account()
}

/// Closes the processes, all of them or none, waiting [`CLOSE_WAIT`]: see
/// [`close_within`].
pub fn close(ids: &[u32]) -> Vec<u32> {
    close_within(ids, CLOSE_WAIT)
}

/// Closes the processes, all of them or none. Windows: `WM_CLOSE` to their
/// windows, up to `wait`, and then the end of those still running, unless
/// one of them still shows a window (it is asking the user something, or
/// will not close now): then none is ended, so that an app is never left
/// with its helpers gone. Nothing is done when one of them cannot be ended
/// (another user's, elevated). Linux: `SIGTERM`, up to `wait`, then
/// `SIGKILL`. Returns the ids left running.
pub fn close_within(ids: &[u32], wait: Duration) -> Vec<u32> {
    imp::close_within(ids, wait)
}

/// Ends the processes now, without asking them. Returns those left running.
pub fn end(ids: &[u32]) -> Vec<u32> {
    imp::end(ids)
}

/// Stops every thread of a process until [`resume`]; true when it did.
pub fn suspend(id: u32) -> bool {
    imp::suspend(id)
}

/// Lets a process [`suspend`]ed run again; true when it did.
pub fn resume(id: u32) -> bool {
    imp::resume(id)
}

/// Whether the process `id` is running and is the one that `started` then
/// (see [`Details::started`]).
pub fn alive(id: u32, started: Option<u64>) -> bool {
    match (imp::exists(id), started) {
        (false, _) => false,
        (true, None) => true,
        (true, Some(t)) => imp::details(id).started == Some(t),
    }
}

/// Starts `launch` again. Windows: with `parent` (or else Explorer) as its
/// parent, so that it has the parent's job, priority and token, as when it
/// was started first, and the user's environment as it is now. Linux: in a
/// process group of its own, `parent` is not used.
pub fn start(launch: &Launch, parent: u32) -> Result<(), String> {
    imp::start(launch, parent)
}

/// The arguments as one line a POSIX shell reads back as the same arguments
/// ([`split_args`]): each one plain when it can be, else in single quotes.
pub fn quote_args<S: AsRef<str>>(args: &[S]) -> String {
    args.iter()
        .map(|a| {
            let a = a.as_ref();
            let plain = !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:,+@%^".contains(c));
            if plain {
                a.to_string()
            } else {
                format!("'{}'", a.replace('\'', r"'\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The arguments of a line, as a POSIX shell splits it: spaces apart,
/// single quotes literal, double quotes with `\` before `"`, `\`, `$` and
/// `` ` ``, and `\` outside quotes. No variables, no globs.
pub fn split_args(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut any = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                any = true;
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    cur.push(c);
                }
            }
            '"' => {
                any = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' if matches!(chars.peek(), Some('"' | '\\' | '$' | '`')) => cur.extend(chars.next()),
                        c => cur.push(c),
                    }
                }
            }
            '\\' => {
                any = true;
                cur.extend(chars.next());
            }
            c if c.is_whitespace() => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                any = true;
                cur.push(c);
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_quoted_and_split_back() {
        let args = ["/usr/bin/app", "--x=1", "two words", "it's", "", "a\"b", "$HOME", "naïve"];
        let line = quote_args(&args);
        assert_eq!(line, r#"/usr/bin/app --x=1 'two words' 'it'\''s' '' 'a"b' '$HOME' 'naïve'"#);
        assert_eq!(split_args(&line), args);
        assert_eq!(split_args(r#"  a "b \"c\" d"  e\ f  "#), ["a", r#"b "c" d"#, "e f"]);
        assert!(split_args("   ").is_empty());
    }

    /// This test's own process is seen, with its details.
    #[test]
    fn this_process_is_seen() {
        let me = std::process::id();
        let all = processes();
        let p = all.iter().find(|p| p.id == me).expect("this process");
        let exe = std::env::current_exe().unwrap();
        assert_eq!(p.path.file_name(), exe.file_name());
        let d = details(me);
        assert_eq!(d.mine, Some(true));
        assert!(d.this_session);
        assert!(d.memory.is_some_and(|m| m > 0), "{d:?}");
        assert!(alive(me, d.started));
        assert!(!alive(me, d.started.map(|t| t + 1)));
        let launch = launch_of(me).unwrap();
        assert!(launch.command_line.contains(p.name.trim_end_matches(".exe")), "{launch:?}");
    }

    /// A program is suspended, resumed and ended; it is not there afterwards.
    #[test]
    fn suspend_resume_end() {
        let mut child = sleeper(30);
        let id = child.id();
        assert!(suspend(id));
        assert!(resume(id));
        assert!(end(&[id]).is_empty());
        assert!(child.wait().is_ok());
        assert!(!alive(id, None) || processes().iter().all(|p| p.id != id));
    }

    /// A program that waits, without a window: `ping` on Windows, `sleep` on Linux.
    pub(crate) fn sleeper(seconds: u32) -> std::process::Child {
        #[cfg(windows)]
        let mut c = {
            let mut c = std::process::Command::new("ping.exe");
            c.args(["-n", &seconds.to_string(), "127.0.0.1"]);
            c
        };
        #[cfg(not(windows))]
        let mut c = {
            let mut c = std::process::Command::new("sleep");
            c.arg(seconds.to_string());
            c
        };
        c.stdout(std::process::Stdio::null()).spawn().unwrap()
    }
}
