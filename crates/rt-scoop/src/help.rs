//! The help of a command, as `scoop help <command>` shows it
//! (`libexec\scoop-help.ps1`, `lib\help.ps1`, `lib\commands.ps1`): the
//! `# Usage:` line and the `# Help:` block at the top of the command's
//! script, `libexec\scoop-<command>.ps1` or, for an alias,
//! `shims\scoop-<command>.ps1`.

use crate::install::Scoop;
use std::path::PathBuf;

/// Where the help of a command is.
#[derive(Debug, PartialEq, Eq)]
pub enum Source {
    /// The script of the command.
    File(PathBuf),
    /// An old shim whose `$path = …` line Scoop runs to find the script: left to Scoop.
    Scoop,
}

/// The script of a command of Scoop (`command_path`), when Scoop has the
/// command (`commands`: the `scoop-*.ps1` of `libexec` and of the shims).
pub fn source(scoop: &Scoop, command: &str) -> Option<Source> {
    let name = format!("scoop-{command}.ps1");
    let lookup = |dir: PathBuf| {
        let entries = std::fs::read_dir(&dir).ok()?;
        entries.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&name)))
    };
    if let Some(file) = lookup(scoop.app("scoop", false).join("current").join("libexec")) {
        return Some(Source::File(file));
    }
    let shim = lookup(scoop.shims(false))?;
    let text = crate::json::read_text(&shim).unwrap_or_default();
    if text.lines().any(|l| l.starts_with("$path")) {
        return Some(Source::Scoop);
    }
    Some(Source::File(shim))
}

/// What `print_help` writes for a script: each item is one string Scoop
/// writes (PowerShell ends each with a new line).
pub fn texts(script: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(usage) = usage(script) {
        out.push(format!("Usage: {usage}\n"));
    }
    if let Some(help) = help(script) {
        out.push(help);
    }
    out
}

/// `usage`: the first `# Usage: …` line.
fn usage(script: &str) -> Option<String> {
    lines(script).find_map(|l| l.strip_prefix("# Usage: ")).map(|u| u.trim_end_matches(['\r', '\n']).to_string())
}

/// `scoop_help`: from `# Help:` while the lines start with `#`
/// (`(?ms)^# Help:(.(?!^[^#]))*`), then `(?ms)^#\s?(Help: )?` taken from each
/// line. As in Scoop, `\s` takes the new line of a bare `#` line written with
/// `\n` alone, which joins it to the next one.
fn help(script: &str) -> Option<String> {
    let starts: Vec<usize> = line_starts(script).collect();
    let first = starts.iter().position(|&i| script[i..].starts_with("# Help:"))?;
    let end = starts[first + 1..].iter().copied().find(|&i| !script[i..].starts_with('#')).unwrap_or(script.len());
    let block = &script[starts[first]..end];
    let mut out = String::new();
    for line in lines(block) {
        let mut rest = line;
        if let Some(r) = rest.strip_prefix('#') {
            rest = r;
            if let Some(c) = rest.chars().next().filter(|c| c.is_whitespace()) {
                rest = &rest[c.len_utf8()..];
            }
            rest = rest.strip_prefix("Help: ").unwrap_or(rest);
        }
        out += rest;
    }
    Some(out.replace("\r\n", "\n"))
}

/// The lines with their ends.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive('\n')
}

fn line_starts(text: &str) -> impl Iterator<Item = usize> + '_ {
    std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1).filter(move |&i| i < text.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_as_scoop_reads_it() {
        let script = "# Usage: scoop x <app> [options]\r\n# Summary: X apps\r\n# Help: e.g. one:\r\n#      scoop x git\r\n#\r\n# Options:\r\n#   -g  Global\r\n\r\nparam($a)\r\n# Help: not this\r\n";
        assert_eq!(texts(script), ["Usage: scoop x <app> [options]\n", "e.g. one:\n     scoop x git\n\nOptions:\n  -g  Global\n"]);
        // With `\n` alone a bare `#` line goes, as in Scoop.
        let lf = script.replace("\r\n", "\n");
        assert_eq!(texts(&lf)[1], "e.g. one:\n     scoop x git\nOptions:\n  -g  Global\n");
        // An alias has only its summary.
        assert!(texts("# Summary: mine\nscoop list\n").is_empty());
        // The block may end the file.
        assert_eq!(texts("# Help: a\n# b"), ["a\nb"]);
    }

    #[test]
    fn the_script_of_a_command() {
        let t = crate::testing::Tree::new("help");
        t.file("root/apps/scoop/current/libexec/scoop-install.ps1", "# Usage: scoop install\n");
        t.file("root/shims/scoop-mine.ps1", "# Summary: mine\nscoop list\n");
        t.file("root/shims/scoop-old.ps1", "$path = 'x'\n");
        let scoop = t.scoop();
        assert_eq!(source(&scoop, "INSTALL"), Some(Source::File(t.dir("root/apps/scoop/current/libexec").join("scoop-install.ps1"))));
        assert_eq!(source(&scoop, "mine"), Some(Source::File(t.dir("root/shims").join("scoop-mine.ps1"))));
        assert_eq!(source(&scoop, "old"), Some(Source::Scoop));
        assert_eq!(source(&scoop, "nothing"), None);
    }
}
