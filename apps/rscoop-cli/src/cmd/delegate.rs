//! Commands not done here run in the Scoop of the installation, with the
//! console as it is.

use super::Ctx;
use rt_scoop::hooks;
use std::path::PathBuf;
use std::process::Command;

/// PowerShell 7 when it is there, as Scoop's own shims prefer.
pub(super) fn powershell(ctx: &Ctx) -> PathBuf {
    ctx.env.path().map(|d| d.join("pwsh.exe")).find(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("powershell.exe"))
}

/// The exit code that tells the function of `rscoop-cli hook` to run the
/// command in Scoop itself, in the user's session (no new PowerShell).
pub const IN_SESSION: i32 = 98;

/// Run by the function of `rscoop-cli hook` (`RSCOOP_HOOK=1`), which can
/// run Scoop in the session it is in; not with `--root`, which it cannot pass.
pub fn in_session(ctx: &Ctx) -> bool {
    ctx.env.get("RSCOOP_HOOK") == Some("1") && !ctx.root_given && !NESTED.with(|n| n.get())
}

thread_local! {
    static NESTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `job` as a part of a larger command (the `install` of each app of
/// `import`): what it hands to Scoop runs in a new PowerShell, since the
/// function of the hook would run the whole command again.
pub fn nested<T>(job: impl FnOnce() -> T) -> T {
    NESTED.with(|n| n.set(true));
    let out = job();
    NESTED.with(|n| n.set(false));
    out
}

/// Runs `scoop <args>`; with `--root`, on that installation. From the hook,
/// only says so ([`IN_SESSION`]) and the function runs it.
pub fn run(ctx: &mut Ctx, args: &[String], root_given: bool) -> i32 {
    if in_session(ctx) && !root_given {
        let _ = ctx.out.flush();
        return IN_SESSION;
    }
    let script = ctx.scoop.app("scoop", false).join("current").join("bin").join("scoop.ps1");
    if !script.is_file() {
        let root = ctx.scoop.root.display().to_string();
        return ctx.fail("error.no_scoop", &[("root", &root)]);
    }
    let _ = ctx.out.flush();
    // `scoop.ps1` runs the command's script without passing on its `exit`:
    // in a PowerShell session the user sees it in $LASTEXITCODE, but through
    // `-File` the process would always end with 0. So the same as in a
    // session, and that code given back.
    let mut line = format!("& {}", hooks::quote(&script.display().to_string()));
    for arg in args {
        line.push(' ');
        line += &hooks::quote(arg);
    }
    // Into a file (the log of `schedule`), Windows PowerShell writes what is
    // not output (Write-Host, progress) on stderr as CLIXML, -OutputFormat
    // Text or not: there every stream goes to the output, as text.
    use std::io::IsTerminal;
    let program = powershell(ctx);
    let windows_powershell = !program.ends_with("pwsh.exe");
    if windows_powershell && !(std::io::stdout().is_terminal() && std::io::stderr().is_terminal()) {
        line = format!("$ProgressPreference = 'SilentlyContinue'; {line} *>&1 | Out-Host");
    }
    line += "; exit $LASTEXITCODE";
    let mut command = Command::new(program);
    // Text even when the output is not a console (Windows PowerShell would write CLIXML).
    command.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-OutputFormat", "Text", "-EncodedCommand", &hooks::encoded_command(&line)]);
    if root_given {
        command.env("SCOOP", &ctx.scoop.root);
    }
    match command.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            let e = e.to_string();
            ctx.fail("error.start", &[("what", "PowerShell"), ("why", &e)])
        }
    }
}
