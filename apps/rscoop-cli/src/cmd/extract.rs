//! `Invoke-Extraction` (`lib\decompress.ps1`) here, for what Scoop gives to
//! 7-Zip (`Expand-7zipArchive`): the same `7z.exe`, with the same arguments,
//! the same `7zip.log`, the inner `.tar` of a `.tar.gz`, `extract_dir` moved
//! by the same `robocopy`, and the archive removed. No PowerShell is started
//! for it. A `.zip` without 7-Zip (`Expand-ZipArchive`), an `.msi`, an Inno
//! Setup `.exe` or a missing 7-Zip stay with Scoop's code ([`plan`] gives
//! None). When 7-Zip or `robocopy` fails, Scoop's own `error`, `abort` and
//! `new_issue_msg` say it, in the session of the scripts.

use super::machinery::Scripts;
use super::{paint, Ctx};
use rt_scoop::hooks::quote;
use rt_scoop::json::Json;
use rt_scoop::manifest::{truthy, Arch, Manifest};
use rt_scoop::resolve::helper;
use std::path::{Path, PathBuf};
use std::process::Command;

/// One file to extract.
#[derive(Debug, PartialEq, Eq)]
pub struct Job {
    /// The archive, in the version folder.
    pub file: PathBuf,
    /// Where it goes (`extract_to`).
    pub dest: PathBuf,
    pub extract_dir: Option<String>,
    /// The name shown (`url_remote_filename`).
    pub shown: String,
}

/// The `i`-th string of a value that is a text or a list (`@(…)[i]`).
fn nth(value: &Json, i: usize) -> Option<String> {
    let s = match value {
        Json::Str(s) if i == 0 => s.clone(),
        Json::Arr(items) => items.get(i)?.str().to_string(),
        _ => return None,
    };
    (!s.is_empty()).then_some(s)
}

/// `Test-7zipRequirement`: `\.(001|7z|bz(ip)?2?|gz|img|iso|lzma|lzh|nupkg|rar|tar|t[abgpx]z2?|t?zst|xz)(\.[^\d.]+)?$`,
/// ignoring case.
pub fn needs_7zip(name: &str) -> bool {
    let lower = name.to_lowercase();
    let Some((head, last)) = lower.rsplit_once('.') else { return false };
    if is_archive_ext(last) {
        return true;
    }
    // An extension after it, without digits or dots (`.7z.dl`).
    !last.is_empty() && !last.contains(|c: char| c.is_ascii_digit()) && head.rsplit_once('.').is_some_and(|(_, e)| is_archive_ext(e))
}

fn is_archive_ext(ext: &str) -> bool {
    let t = ext.len() >= 3 && ext.starts_with('t') && "abgpx".contains(&ext[1..2]) && matches!(&ext[2..], "z" | "z2");
    t || matches!(
        ext,
        "001"
            | "7z"
            | "bz"
            | "bz2"
            | "bzip"
            | "bzip2"
            | "gz"
            | "img"
            | "iso"
            | "lzma"
            | "lzh"
            | "nupkg"
            | "rar"
            | "tar"
            | "zst"
            | "tzst"
            | "xz"
    )
}
/// `url_remote_filename`: the name of the file at the address, not the one
/// a `#/name` gives it.
pub fn remote_name(url: &str) -> String {
    let after_scheme = url.split_once("://").map_or(url, |(_, r)| r);
    let (no_fragment, fragment) = match after_scheme.split_once('#') {
        Some((a, f)) => (a, f),
        None => (after_scheme, ""),
    };
    let path_query = no_fragment.find('/').map_or("/", |i| &no_fragment[i..]);
    let leaf = |s: &str| s.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("").to_string();
    let mut base = leaf(path_query);
    // '.*[?=]+([\w._-]+)': the word after the last `?` or `=` that has one.
    let word = |c: &char| c.is_alphanumeric() || "._-".contains(*c);
    let found = base.match_indices(['?', '=']).rev().find_map(|(i, _)| {
        let run: String = base[i + 1..].chars().take_while(word).collect();
        (!run.is_empty()).then_some(run)
    });
    if let Some(run) = found {
        base = run;
    }
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c == 'v' || c == '.' || c.is_ascii_digit());
    if !base.contains('.') || digits(&base) {
        base = leaf(path_query.split('?').next().unwrap_or(""));
    }
    if !base.contains('.') && !fragment.is_empty() {
        base = fragment.trim_matches(['/', '#']).to_string();
    }
    base
}

/// The `7z` the command line would find (`Get-Command 7z -CommandType Application`).
fn on_path(ctx: &Ctx, name: &str) -> Option<PathBuf> {
    let exts: Vec<String> =
        ctx.env.get("PATHEXT").unwrap_or(".COM;.EXE;.BAT;.CMD").split(';').filter(|e| !e.is_empty()).map(String::from).collect();
    ctx.env.path().find_map(|dir| exts.iter().map(|e| dir.join(format!("{name}{}", e.to_lowercase()))).find(|p| p.is_file()))
}

/// The 7-Zip `Expand-7zipArchive` runs: the one on `PATH` with
/// `use_external_7zip`, else Scoop's `7zip` app.
pub(super) fn seven_zip(ctx: &Ctx) -> Option<PathBuf> {
    if ctx.scoop.enabled("use_external_7zip") {
        on_path(ctx, "7z")
    } else {
        helper(&ctx.scoop, "7zip", "7z.exe")
    }
}

/// What `Invoke-Extraction` would do with these files, when all of it is 7-Zip's:
/// (7z.exe, the jobs). None: it is Scoop's code that does it.
pub fn plan(ctx: &Ctx, manifest: &Manifest, arch: Arch, dir: &Path) -> Option<(Option<PathBuf>, Vec<Job>)> {
    let urls = manifest.urls(arch);
    let extract_dir = manifest.arch("extract_dir", arch);
    let extract_to = manifest.arch("extract_to", arch);
    let mut jobs = Vec::new();
    for url in &urls {
        let name = rt_scoop::download::file_name(url);
        let lower = name.to_lowercase();
        let by_7zip = if lower.ends_with(".zip") {
            let external = ctx.scoop.enabled("use_external_7zip") && on_path(ctx, "7z").is_some();
            if helper(&ctx.scoop, "7zip", "7z.exe").is_none() && !external {
                return None; // Expand-ZipArchive
            }
            true
        } else if lower.ends_with(".msi") {
            return None;
        } else if lower.ends_with(".exe") {
            if truthy(manifest.get("innosetup")) {
                return None;
            }
            false
        } else {
            needs_7zip(name)
        };
        if by_7zip {
            let n = jobs.len();
            let to = nth(extract_to, n).unwrap_or_default();
            jobs.push(Job {
                file: dir.join(name),
                dest: if to.is_empty() { dir.to_path_buf() } else { dir.join(to) },
                extract_dir: nth(extract_dir, n),
                shown: remote_name(url),
            });
        }
    }
    if jobs.is_empty() {
        return Some((None, jobs));
    }
    Some((Some(seven_zip(ctx)?), jobs))
}

/// `Invoke-ExternalCommand`'s split of an argument: no `"`, and a new
/// argument at a space after a switch (`-x`, `/x`) or before one.
fn split_argument(arg: &str) -> Vec<String> {
    let text: Vec<char> = arg.chars().filter(|c| *c != '"').collect();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = Vec::new();
    let mut start = 0;
    for i in 0..text.len() {
        if text[i] != ' ' {
            continue;
        }
        let before_switch = matches!(text.get(i + 1), Some('/' | '-'));
        let after_switch = {
            let mut j = i;
            while j > 0 && word(text[j - 1]) {
                j -= 1;
            }
            j < i && j > 0 && matches!(text[j - 1], '/' | '-') && (j < 2 || !(text[j - 2] == ':' || word(text[j - 2])))
        };
        if before_switch || after_switch {
            out.push(text[start..i].iter().collect());
            start = i + 1;
        }
    }
    out.push(text[start..].iter().collect());
    out
}

/// Runs `program` with its output added to `log`: its exit code.
fn run_logged(program: &Path, args: &[String], log: &Path) -> Result<i32, String> {
    let args: Vec<String> = args.iter().flat_map(|a| split_argument(a)).collect();
    let out = Command::new(program).args(&args).output().map_err(|e| e.to_string())?;
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(log).map_err(|e| e.to_string())?;
    for part in [&out.stdout, &out.stderr] {
        let _ = file.write_all(String::from_utf8_lossy(part).as_bytes());
        let _ = file.write_all(b"\r\n");
    }
    Ok(out.status.code().unwrap_or(1))
}

/// `strip_ext`: `-replace '\.[^\.]*$', ''`.
fn strip_ext(text: &str) -> &str {
    text.rfind('.').map_or(text, |i| &text[..i])
}

fn is_tar(path: &str) -> bool {
    let lower = path.to_lowercase();
    let t = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    strip_ext(&lower).ends_with(".tar")
        || (t.len() >= 3 && t.starts_with('t') && "abgpx".contains(&t[1..2]) && (&t[2..] == "z" || &t[2..] == "z2"))
}

/// Scoop's own words for a failure, in its session: they end the command.
fn scoop_says(ctx: &mut Ctx, host: &mut Scripts, line: &str) -> i32 {
    match host.run(ctx, line) {
        Err(code) => code,
        Ok(()) => 1,
    }
}

/// `movedir`: `robocopy "from" "to" /e /move`, then the wait for it.
fn movedir(from: &Path, to: &Path) -> Result<(), i32> {
    let trim = |p: &Path| p.display().to_string().trim_end_matches('\\').to_string();
    let (from, to) = (trim(from), trim(to));
    let mut command = Command::new("robocopy.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.raw_arg(format!("\"{from}\" \"{to}\" /e /move"));
    }
    #[cfg(not(windows))]
    command.args([&from, &to, "/e", "/move"]);
    let status = command.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).output().map_err(|_| 16)?.status;
    let code = status.code().unwrap_or(16);
    if code >= 8 {
        return Err(code);
    }
    for _ in 0..10 {
        if Path::new(&from).exists() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    Ok(())
}

fn remove_file(path: &Path) {
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(path, perms);
        }
    }
    let _ = std::fs::remove_file(path);
}

/// `Expand-7zipArchive -Removal`.
fn expand(ctx: &mut Ctx, host: &mut Scripts, seven: &Path, file: &Path, dest: &Path, extract_dir: Option<&str>) -> Result<(), i32> {
    let parent = file.parent().unwrap_or(Path::new("."));
    let log = parent.join("7zip.log");
    let path = file.display().to_string();
    let dest_text = dest.display().to_string().trim_end_matches('\\').to_string();
    let tar = is_tar(&path);
    let mut args = vec!["x".to_string(), path.clone(), format!("-o{dest_text}"), "-xr!*.nsis".into(), "-y".into()];
    if let Some(dir) = extract_dir.filter(|_| !tar) {
        args.push(format!("-ir!{dir}\\*"));
    }
    let failed = |ctx: &mut Ctx, host: &mut Scripts, why: &str| {
        let line = format!(
            "{why}abort \"Failed to extract files from $({}).`nLog file:`n  $(friendly_path {})`n$(new_issue_msg $app $bucket 'decompress error')\"",
            quote(&path),
            quote(&log.display().to_string())
        );
        scoop_says(ctx, host, &line)
    };
    // `Invoke-ExternalCommand` says the exit code (or why it did not start) first.
    match run_logged(seven, &args, &log) {
        Ok(0) => {}
        Ok(code) => return Err(failed(ctx, host, &format!("error 'Exit code was {code}!'; "))),
        Err(why) => return Err(failed(ctx, host, &format!("error {}; ", quote(&why)))),
    }
    if tar {
        match run_logged(seven, &["l".to_string(), path.clone()], &log) {
            Ok(0) => {
                let text = std::fs::read_to_string(&log).unwrap_or_default();
                // Select-String '[^ ]*tar$': the last word of each line that ends with "tar".
                let names: Vec<&str> = text
                    .lines()
                    .map(|l| l.trim_end_matches('\r'))
                    .filter(|l| l.to_lowercase().ends_with("tar"))
                    .filter_map(|l| l.rsplit(' ').next())
                    .collect();
                let inner = dest.join(names.join(" "));
                expand(ctx, host, seven, &inner, dest, extract_dir)?;
            }
            listed => {
                let said = match listed {
                    Ok(code) => format!("error 'Exit code was {code}!'; "),
                    Err(why) => format!("error {}; ", quote(&why)),
                };
                let line = format!("{said}abort \"Failed to list files in $({}).`nNot a 7-Zip supported archive file.\"", quote(&path));
                return Err(scoop_says(ctx, host, &line));
            }
        }
    }
    if let Some(dir) = extract_dir.filter(|_| !tar) {
        if let Err(code) = movedir(&dest.join(dir), dest) {
            let name = dir.rsplit(['\\', '/']).next().unwrap_or(dir);
            let line = format!("throw {}", quote(&format!("Could not find '{name}'! (error {code})")));
            return Err(scoop_says(ctx, host, &line));
        }
        let top = dest.join(dir.split(['\\', '/']).next().unwrap_or(dir));
        if std::fs::read_dir(&top).map_or(true, |mut d| d.next().is_none()) {
            let _ = rt_scoop::disk::remove_tree(&top);
        }
    }
    if log.exists() {
        remove_file(&log);
    }
    // -Removal
    let lower = path.to_lowercase();
    if lower.rsplit_once('.').is_some_and(|(_, e)| e == "001") {
        let stem = strip_ext(&path).to_string();
        let prefix = Path::new(&stem).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        for entry in std::fs::read_dir(parent).into_iter().flatten().flatten() {
            let n = entry.file_name().to_string_lossy().to_lowercase();
            if n.len() == prefix.len() + 4 && n.starts_with(&prefix) && n.as_bytes()[prefix.len()] == b'.' {
                remove_file(&entry.path());
            }
        }
    } else if let Some(base) = split_rar_base(&path) {
        let prefix = Path::new(&base).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        for entry in std::fs::read_dir(parent).into_iter().flatten().flatten() {
            let n = entry.file_name().to_string_lossy().to_lowercase();
            if n.starts_with(&format!("{prefix}.part")) && n.ends_with(".rar") {
                remove_file(&entry.path());
            }
        }
    } else {
        remove_file(file);
    }
    Ok(())
}

/// `($Path -replace '.*\.part(\d+)\.rar$', '$1')[-1] -eq '1'`: the name
/// before `.partN.rar` when it is the first part of a split RAR.
fn split_rar_base(path: &str) -> Option<String> {
    let lower = path.to_lowercase();
    let stem = lower.strip_suffix(".rar")?;
    let i = stem.rfind(".part")?;
    let digits = &stem[i + 5..];
    (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) && digits.ends_with('1')).then(|| path[..i].to_string())
}

/// `Invoke-Extraction`, by the plan.
pub fn run(ctx: &mut Ctx, host: &mut Scripts, seven: Option<&Path>, jobs: &[Job]) -> Result<(), i32> {
    let Some(seven) = seven else { return Ok(()) };
    for job in jobs {
        let name = if ctx.color { paint::wrap(paint::NAME, &job.shown) } else { job.shown.clone() };
        let line = ctx.t.fill("extract.start", &[("name", &name)]);
        let _ = write!(ctx.out, "{line} ");
        let _ = ctx.out.flush();
        expand(ctx, host, seven, &job.file, &job.dest, job.extract_dir.as_deref())?;
        let done = ctx.t.get("extract.done").to_string();
        ctx.say_as(done, paint::GOOD);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_arguments_as_scoop_reads_them() {
        for yes in ["a.7z", "a.tar.gz", "a.TGZ", "a.tar", "a.001", "a.zst", "a.tzst", "a.xz", "a.iso", "a.nupkg", "a.7z.dl", "a.tbz2"] {
            assert!(needs_7zip(yes), "{yes}");
        }
        for no in ["a.zip", "a.exe", "a.msi", "a.txt", "a", "a.7z.1"] {
            assert!(!needs_7zip(no), "{no}");
        }
        assert_eq!(remote_name("https://x.org/a/b/tool-1.0.zip"), "tool-1.0.zip");
        assert_eq!(remote_name("https://x.org/dl/archive/stable#/dl.7z"), "dl.7z");
        assert_eq!(remote_name("https://x.org/get?file=tool.zip"), "tool.zip");
        assert_eq!(remote_name("https://x.org/a/tool.exe#/setup.exe"), "tool.exe");
        assert_eq!(split_argument("-oC:\\Program Files\\x"), ["-oC:\\Program Files\\x"]);
        assert_eq!(split_argument("-ir!bin\\*"), ["-ir!bin\\*"]);
        assert_eq!(split_argument("/S /D=C:\\x"), ["/S", "/D=C:\\x"]);
        assert!(is_tar("C:\\a\\x.tar.gz") && is_tar("x.TGZ") && is_tar("x.tbz2") && !is_tar("x.7z"));
        assert_eq!(split_rar_base("C:\\a\\x.part1.rar").as_deref(), Some("C:\\a\\x"));
        assert_eq!(split_rar_base("C:\\a\\x.part2.rar"), None);
    }
}
