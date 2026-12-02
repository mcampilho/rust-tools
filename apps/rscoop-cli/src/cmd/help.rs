//! `help` with no command (also `sco` alone and `sco -h`): the list of
//! `scoop help` (`print_summaries`: the commands of `libexec` and the aliases
//! in the shims, each with its `# Summary:`), with who runs each one with
//! this installation's settings; then the commands only rscoop-cli has, the
//! settings that change how apps are downloaded and extracted, and the
//! options of rscoop-cli.

use super::{paint, Ctx, NATIVE};
use std::path::PathBuf;

/// The commands only rscoop-cli has: name, key of the summary.
const OURS: [(&str, &str); 10] = [
    ("bucket add-fast", "help.add_fast"),
    ("checkup full", "help.full"),
    ("hook", "help.hook"),
    ("leaves", "help.leaves"),
    ("outdated", "help.outdated"),
    ("repair", "help.repair"),
    ("schedule", "help.schedule"),
    ("scoop", "help.scoop"),
    ("size", "help.size"),
    ("uses", "help.uses"),
];

/// `# Summary: …` of a script (`summary`).
fn summary(text: &str) -> String {
    text.lines().find_map(|l| l.strip_prefix("# Summary: ")).unwrap_or("").trim_end().to_string()
}

/// The description of a command of rscoop-cli up to its first stop or colon.
fn first_sentence(text: &str) -> String {
    let end = [". ", ": ", "; ", " ("].iter().filter_map(|stop| text.find(stop)).min().unwrap_or(text.len());
    text[..end].trim_end_matches('.').to_string()
}

/// `command_files`: (name, script, from the shims), as Scoop lists them.
fn scoop_commands(ctx: &Ctx) -> Vec<(String, PathBuf, bool)> {
    let libexec = ctx.scoop.app("scoop", false).join("current").join("libexec");
    let mut out = Vec::new();
    for (dir, alias) in [(libexec, false), (ctx.scoop.shims(false), true)] {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        for file in files {
            let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            if let Some(command) = lower.strip_prefix("scoop-").and_then(|r| r.strip_suffix(".ps1")) {
                let command = name[6..6 + command.len()].to_string();
                out.push((command, file, alias));
            }
        }
    }
    out
}

/// Who runs `command` here: rscoop-cli, Scoop, or rscoop-cli but for a part.
fn runner(ctx: &Ctx, command: &str, alias: bool) -> String {
    let command = command.to_ascii_lowercase();
    let ours = !alias && NATIVE.iter().any(|(name, _, _)| *name == command) && command != "scoop";
    if !ours || super::uses_scoop(&ctx.scoop, &command) {
        return "Scoop".into();
    }
    let held = ctx.env.get("RSCOOP_NATIVE") == Some("0");
    let key = match command.as_str() {
        "install" | "import" | "reset" | "uninstall" if held => return "Scoop".into(),
        "update" if held => "help.by_update",
        "shim" => "help.by_alter",
        "uninstall" => "help.by_uninstall",
        _ => return "sco".into(),
    };
    ctx.t.get(key).to_string()
}

/// The settings that change how apps are fetched and unpacked, and those of
/// rscoop-cli.
fn settings(ctx: &Ctx) -> Vec<(String, String)> {
    let t = &ctx.t;
    let on = |b: bool| t.get(if b { "help.on" } else { "help.off" }).to_string();
    let scoop = &ctx.scoop;
    let aria2_installed = rt_scoop::resolve::helper(scoop, "aria2", "aria2c.exe").is_some();
    let aria2 = match (aria2_installed, super::download::aria2_program(ctx).is_some()) {
        (false, _) => t.get("help.not_installed").to_string(),
        (true, used) => on(used),
    };
    let seven = match super::extract::seven_zip(ctx) {
        Some(path) => {
            let key = if scoop.enabled("use_external_7zip") { "help.7zip_external" } else { "help.7zip_app" };
            t.fill(key, &[("path", &ctx.friendly(&path))])
        }
        None => t.get("help.7zip_none").to_string(),
    };
    let handed = super::scoop_commands(scoop);
    let handed = if handed.is_empty() { t.get("help.none").to_string() } else { handed.join(", ") };
    let mut items = vec![
        ("aria2 (aria2-enabled)".to_string(), aria2),
        ("7-Zip (use_external_7zip)".to_string(), seven),
        ("SQLite cache (use_sqlite_cache)".to_string(), on(scoop.enabled("use_sqlite_cache"))),
        ("lessmsi (use_lessmsi)".to_string(), on(scoop.enabled("use_lessmsi"))),
        (format!("{} ({})", t.get("help.handed"), super::USE_SCOOP), handed),
        (format!("{} (rscoop_stop_on_error)", t.get("help.stop")), on(scoop.enabled("rscoop_stop_on_error"))),
        (format!("{} ({})", t.get("help.colours"), super::COLOR), on(scoop.enabled(super::COLOR))),
    ];
    if ctx.env.get("RSCOOP_NATIVE") == Some("0") {
        items.push(("RSCOOP_NATIVE".into(), t.get("help.native_off").to_string()));
    }
    items
}

pub fn list(ctx: &mut Ctx) -> i32 {
    // One line in strings.txt: its new lines are written `\n`.
    let intro = ctx.t.get("help.intro").replace("\\n", "\n");
    ctx.say(intro);
    ctx.say("");
    let found = scoop_commands(ctx);
    let rows: Vec<Vec<String>> = if found.is_empty() {
        // No Scoop here: rscoop-cli's own list.
        NATIVE.iter().map(|(name, _, key)| vec![name.to_string(), first_sentence(ctx.t.get(key)), "sco".into()]).collect()
    } else {
        found
            .iter()
            .map(|(name, file, alias)| {
                let text = rt_scoop::json::read_text(file).unwrap_or_default();
                vec![name.clone(), summary(&text), runner(ctx, name, *alias)]
            })
            .collect()
    };
    ctx.table(&["Command", "Summary", "Run by"], &rows);

    ctx.say("");
    let head = ctx.t.get("help.ours").to_string();
    ctx.say_as(head, paint::HEADER);
    let rows: Vec<Vec<String>> = OURS.iter().map(|(name, key)| vec![name.to_string(), ctx.t.get(key).to_string()]).collect();
    ctx.table(&["Command", "Summary"], &rows);

    ctx.say("");
    let head = ctx.t.get("help.settings").to_string();
    ctx.say_as(head, paint::HEADER);
    let items = settings(ctx);
    ctx.pairs(&items);

    ctx.say("");
    for key in ["help.options", "help.checker"] {
        let line = ctx.t.get(key).to_string();
        ctx.say(line);
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_line_of_a_script() {
        assert_eq!(summary("# Usage: scoop x\r\n# Summary: X apps\r\nparam()"), "X apps");
        assert_eq!(summary("scoop list\n"), "");
    }
}
