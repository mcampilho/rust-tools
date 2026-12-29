//! A Windows restore point before rcare changes the registry or a service.
//!
//! It is a second net under the copies rcare keeps itself: it never stops the
//! change, and what came of it is said as it was. Windows decides a lot here:
//! there is none without administrator rights, none while System Protection
//! is off, and it makes no second one within 24 hours of the last (it answers
//! that all went well, so the newest one is looked at before and after).
//!
//! Asked through the `SystemRestore` class of WMI, whose answer is a number
//! (`SRSetRestorePoint` itself wants COM security set for the whole program).

use crate::i18n::{tf, tr};

/// What came of asking for a restore point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Made,
    /// Windows made none: there is one of less than a day ago (its date).
    Recent(String),
    /// System Protection is off for the drive of Windows.
    Off,
    Failed(String),
}

impl Outcome {
    /// What the page says about it.
    pub fn text(&self) -> String {
        match self {
            Outcome::Made => tr("A Windows restore point was made first."),
            Outcome::Recent(when) => tf("Windows made no new restore point: the one of {} is less than a day old.", &[when]),
            Outcome::Off => tr("No restore point was made: System Protection is off in Windows."),
            Outcome::Failed(why) => tf("No restore point could be made: {}", &[why]),
        }
    }

    /// There is a restore point of the last day: no use asking again for a while.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn covered(&self) -> bool {
        matches!(self, Outcome::Made | Outcome::Recent(_))
    }
}

/// The type is 12 (`MODIFY_SETTINGS`), the event 100 (`BEGIN_SYSTEM_CHANGE`).
#[cfg_attr(any(not(windows), test), allow(dead_code))]
const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$at = @{ Namespace = 'root/default'; ClassName = 'SystemRestore' }
function Newest { Get-CimInstance @at | Sort-Object SequenceNumber | Select-Object -Last 1 }
try {
  $before = Newest
  $r = Invoke-CimMethod @at -MethodName CreateRestorePoint -Arguments @{ Description = 'rcare'; RestorePointType = [uint32]12; EventType = [uint32]100 }
  if ($r.ReturnValue -ne 0) { "code $($r.ReturnValue)"; exit 0 }
  $after = Newest
  if ($after -and (-not $before -or $after.SequenceNumber -gt $before.SequenceNumber)) { 'made'; exit 0 }
  if ($after) {
    $t = [Management.ManagementDateTimeConverter]::ToDateTime($after.CreationTime)
    "recent $($t.ToString('yyyy-MM-dd HH:mm', [Globalization.CultureInfo]::InvariantCulture))"
  } else { 'none' }
} catch { "code $($_.Exception.HResult)" }
"#;

/// Reads what the script printed (None: it did not run).
#[cfg_attr(not(windows), allow(dead_code))]
fn parse(out: Option<&str>) -> Outcome {
    let line = crate::ps::last_line(out.unwrap_or(""));
    match line.split_once(' ').unwrap_or((&line, "")) {
        ("made", _) => Outcome::Made,
        ("recent", when) => Outcome::Recent(when.to_string()),
        // ERROR_SERVICE_DISABLED, as itself or as an HRESULT: System Protection is off.
        ("code", "1058" | "-2147023838") => Outcome::Off,
        ("code", n) => {
            Outcome::Failed(n.parse::<i64>().map_or_else(|_| n.to_string(), |n| std::io::Error::from_raw_os_error(n as i32).to_string()))
        }
        _ => Outcome::Failed(tr("Windows did not answer")),
    }
}

/// Asks Windows for a restore point and waits (seconds, up to a minute): only
/// from a thread. None: nothing to say, because rcare has no rights to make
/// one or because one of today was already seen while rcare is open.
pub fn before_change() -> Option<Outcome> {
    // Never from the tests, which may run as administrator.
    #[cfg(all(windows, not(test)))]
    {
        use std::sync::Mutex;
        use std::time::{Duration, Instant};
        static COVERED: Mutex<Option<Instant>> = Mutex::new(None);
        if !rt_sys::win::elevated() {
            return None;
        }
        let mut covered = COVERED.lock().unwrap_or_else(|e| e.into_inner());
        if covered.is_some_and(|t| t.elapsed() < Duration::from_secs(12 * 3600)) {
            return None;
        }
        let out = parse(crate::ps::run(SCRIPT).as_deref());
        if out.covered() {
            *covered = Some(Instant::now());
        }
        Some(out)
    }
    #[cfg(any(not(windows), test))]
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_windows_answers() {
        assert_eq!(parse(Some("made\r\n")), Outcome::Made);
        assert_eq!(parse(Some("recent 2026-12-29 10:05\r\n")), Outcome::Recent("2026-12-29 10:05".into()));
        assert_eq!(parse(Some("code 1058")), Outcome::Off);
        assert_eq!(parse(Some("code -2147023838")), Outcome::Off);
        assert!(matches!(parse(Some("code 5")), Outcome::Failed(w) if !w.is_empty()));
        assert!(matches!(parse(Some("none")), Outcome::Failed(_)));
        assert!(matches!(parse(None), Outcome::Failed(_)));
        assert!(Outcome::Made.covered() && Outcome::Recent(String::new()).covered());
        assert!(!Outcome::Off.covered() && !Outcome::Failed(String::new()).covered(), "asked again the next time");
        assert_eq!(before_change(), None, "the tests never make one");
    }

    /// The script as Windows runs it, without rights: it must say so with a code, not fail in silence.
    #[test]
    #[cfg(windows)]
    fn the_script_answers_without_rights() {
        if rt_sys::win::elevated() {
            return; // It would make one.
        }
        let out = crate::ps::run(SCRIPT).expect("the script ran");
        assert!(out.starts_with("code "), "{out}");
        assert!(matches!(parse(Some(&out)), Outcome::Failed(_)), "{out}");
    }
}
