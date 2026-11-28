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

/// Runs `scoop <args>`; with `--root`, on that installation.
pub fn run(ctx: &mut Ctx, args: &[String], root_given: bool) -> i32 {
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
    line += "; exit $LASTEXITCODE";
    let mut command = Command::new(powershell(ctx));
    command.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &hooks::encoded_command(&line)]);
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
