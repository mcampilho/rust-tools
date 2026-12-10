//! The keys that start a macro: special keys only (F1–F12, the middle block,
//! the locks, the modifiers…). Fn is not among them: on most keyboards the
//! keyboard handles it itself and Windows never sees it.

/// A key that starts a macro: an index into [`TRIGGERS`].
pub type Trigger = u8;

/// A key that starts a macro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// Its name in `macros.txt`.
    pub id: &'static str,
    /// Its name as shown (a translation key, but for F1–F12).
    pub label: &'static str,
    /// The virtual keys that are this key (both Windows keys are one).
    pub vks: &'static [u16],
}

impl Key {
    /// Shift, Ctrl, Alt, Alt Gr, Windows: they start a macro when pressed
    /// and let go alone, and are never kept from the program.
    pub fn modifier(&self) -> bool {
        self.vks.iter().any(|&v| is_modifier(v))
    }
}

/// Shift, Ctrl, Alt (left and right) and the Windows keys.
pub fn is_modifier(vk: u16) -> bool {
    matches!(vk, 0xA0..=0xA5 | 0x5B | 0x5C)
}

const fn k(id: &'static str, label: &'static str, vks: &'static [u16]) -> Key {
    Key { id, label, vks }
}

/// Every key that may start a macro, in the order they are shown.
pub const TRIGGERS: [Key; 34] = [
    k("f1", "F1", &[0x70]),
    k("f2", "F2", &[0x71]),
    k("f3", "F3", &[0x72]),
    k("f4", "F4", &[0x73]),
    k("f5", "F5", &[0x74]),
    k("f6", "F6", &[0x75]),
    k("f7", "F7", &[0x76]),
    k("f8", "F8", &[0x77]),
    k("f9", "F9", &[0x78]),
    k("f10", "F10", &[0x79]),
    k("f11", "F11", &[0x7A]),
    k("f12", "F12", &[0x7B]),
    k("esc", "Esc", &[0x1B]),
    k("prtscn", "PrtScn", &[0x2C]),
    k("scrlk", "ScrLk", &[0x91]),
    k("pause", "Pause", &[0x13]),
    k("insert", "Insert", &[0x2D]),
    k("home", "Home", &[0x24]),
    k("pgup", "PgUp", &[0x21]),
    k("delete", "Delete", &[0x2E]),
    k("end", "End", &[0x23]),
    k("pgdn", "PgDn", &[0x22]),
    k("backspace", "Backspace", &[0x08]),
    k("tab", "Tab", &[0x09]),
    k("capslock", "Caps Lock", &[0x14]),
    k("enter", "Enter", &[0x0D]),
    k("numlock", "Num Lock", &[0x90]),
    k("lshift", "Left Shift", &[0xA0]),
    k("rshift", "Right Shift", &[0xA1]),
    k("lctrl", "Left Ctrl", &[0xA2]),
    k("rctrl", "Right Ctrl", &[0xA3]),
    k("win", "Windows", &[0x5B, 0x5C]),
    k("lalt", "Left Alt", &[0xA4]),
    k("altgr", "Alt Gr", &[0xA5]),
];

/// The key of a virtual key.
pub fn of_vk(vk: u16) -> Option<Trigger> {
    TRIGGERS.iter().position(|t| t.vks.contains(&vk)).map(|i| i as Trigger)
}

/// The key of a name in `macros.txt`.
pub fn of_id(id: &str) -> Option<Trigger> {
    TRIGGERS.iter().position(|t| t.id.eq_ignore_ascii_case(id)).map(|i| i as Trigger)
}

/// A key as shown, in the language of the interface.
pub fn label(t: Trigger) -> String {
    match TRIGGERS.get(t as usize) {
        // F1–F12 are the same in every language.
        Some(k) if k.id.starts_with('f') && k.id[1..].chars().all(|c| c.is_ascii_digit()) => k.label.to_string(),
        Some(k) => crate::i18n::tr(k.label),
        None => String::new(),
    }
}

/// The keys in rows, as the editor shows them: function keys, the middle
/// block and Esc, the others, the modifiers.
pub fn rows() -> [std::ops::Range<usize>; 4] {
    [0..12, 12..22, 22..27, 27..34]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_found_by_vk_and_name() {
        assert_eq!(of_vk(0x79), of_id("F10"));
        assert_eq!(of_vk(0x5C), of_id("win"));
        assert_eq!(of_vk(0x41), None);
        assert!(TRIGGERS[of_id("altgr").unwrap() as usize].modifier());
        assert!(!TRIGGERS[of_id("capslock").unwrap() as usize].modifier());
        let ids: std::collections::HashSet<_> = TRIGGERS.iter().map(|t| t.id).collect();
        assert_eq!(ids.len(), TRIGGERS.len());
        assert_eq!(rows().iter().map(|r| r.len()).sum::<usize>(), TRIGGERS.len());
    }
}
