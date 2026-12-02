//! The colours of the output, when the setting `rscoop_color_output` is on
//! and the output is a terminal (never with `--json`, nor with `NO_COLOR`).
//! ANSI codes, as PowerShell 7 writes its tables: the headers in bold green.

/// Table headers.
pub const HEADER: &str = "32;1";
/// The dashes under the headers.
pub const RULE: &str = "32";
/// The name of an app, a shim, a bucket; the start of a step.
pub const NAME: &str = "36";
/// Done, up to date, the newest version.
pub const GOOD: &str = "32";
/// A warning, the installed (older) version, something held.
pub const WARN: &str = "33";
/// An error, a failure, something missing.
pub const BAD: &str = "31";
/// Something worth noting (global, deprecated, removed).
pub const NOTE: &str = "35";
/// What matters less (where an app came from, when).
pub const DIM: &str = "90";
/// Totals.
pub const BOLD: &str = "1";

/// `text` in the colour `code`.
pub fn wrap(code: &str, text: &str) -> String {
    format!("\x1b[{code}m{text}\x1b[0m")
}

/// A line of the help of a Scoop command (`scoop help <command>`) with the
/// colours of rscoop-cli's own help: `Usage:` and the headings as table
/// headers, what one types (options, examples, the names of settings) as names.
pub fn help_line(line: &str) -> String {
    if let Some(rest) = line.strip_prefix("Usage:") {
        return format!("{}{rest}", wrap(HEADER, "Usage:"));
    }
    let typed = line.trim_start();
    let indent = &line[..line.len() - typed.len()];
    if indent.is_empty() {
        if matches!(line, "Options:" | "Settings") {
            return wrap(HEADER, line);
        }
        if !line.is_empty() && line.chars().all(|c| c == '-') {
            return wrap(RULE, line);
        }
        // A setting in `scoop help config`: `name: values`.
        if let Some((name, values)) = line.split_once(": ") {
            if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return format!("{}: {}", wrap(NAME, name), wrap(DIM, values));
            }
        }
        return line.to_string();
    }
    if typed.starts_with('-') {
        let end = typed.find("  ").unwrap_or(typed.len());
        return format!("{indent}{}{}", wrap(NAME, &typed[..end]), &typed[end..]);
    }
    if typed.starts_with("scoop ") {
        return format!("{indent}{}", wrap(NAME, typed));
    }
    line.to_string()
}

/// The colour of a cell of a table, by the header of its column.
pub fn cell(header: &str, text: &str) -> Option<&'static str> {
    match header {
        "Name" | "Command" => Some(NAME),
        "Run by" => Some(if text == "Scoop" { WARN } else { DIM }),
        "Version" | "Latest" | "Latest Version" => Some(GOOD),
        "Installed" | "Installed Version" => Some(WARN),
        "Missing Dependencies" => Some(BAD),
        "Source" | "Updated" => Some(DIM),
        "Total" => Some(BOLD),
        "IsHidden" if text == "True" => Some(WARN),
        "Info" => Some(if text.contains("failed") || text.contains("removed") {
            BAD
        } else if text.contains("Held") {
            WARN
        } else {
            NOTE
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_by_their_column() {
        assert_eq!(wrap(GOOD, "ok"), "\x1b[32mok\x1b[0m");
        assert_eq!(cell("Info", "Held package"), Some(WARN));
        assert_eq!(cell("Info", "Install failed"), Some(BAD));
        assert_eq!(cell("IsHidden", "False"), None);
        assert_eq!(cell("Binaries", "rg.exe"), None);
    }

    #[test]
    fn the_help_of_a_scoop_command() {
        let w = wrap;
        assert_eq!(help_line("Usage: scoop x <app>"), format!("{} scoop x <app>", w(HEADER, "Usage:")));
        assert_eq!(help_line("Options:"), w(HEADER, "Options:"));
        assert_eq!(help_line("--------"), w(RULE, "--------"));
        assert_eq!(help_line("  -g, --global  Global"), format!("  {}  Global", w(NAME, "-g, --global")));
        assert_eq!(help_line("  -a, --arch <32bit|64bit>"), format!("  {}", w(NAME, "-a, --arch <32bit|64bit>")));
        assert_eq!(help_line("     scoop x git"), format!("     {}", w(NAME, "scoop x git")));
        assert_eq!(help_line("use_lessmsi: $true|$false"), format!("{}: {}", w(NAME, "use_lessmsi"), w(DIM, "$true|$false")));
        for plain in ["To add a bucket:", "Available subcommands: add, rm.", "e.g.: one", "", "      Prefer lessmsi."] {
            assert_eq!(help_line(plain), plain);
        }
    }
}
