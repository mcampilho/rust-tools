//! What the keyboard hook decides for each key, without the hook: whether a
//! key starts a macro, and whether the program in front gets it.
//!
//! - A key that is not a modifier starts its macro when pressed with no
//!   modifier held, and is then kept from the program (its repeats and its
//!   release too). Without a macro for it, it goes to the program.
//! - A modifier (Shift, Ctrl, Alt, Alt Gr, Windows) starts its macro when let
//!   go alone, within [`TAP`] of being pressed, with no other key nor mouse
//!   button in between: it always reaches the program, so Ctrl+C still
//!   works. Alt, Alt Gr and Windows alone would open the program's menu or the
//!   Start menu: their release is kept, and the sender lets them go after a
//!   key that does nothing ([`MASK`]).

use crate::keys::{self, Trigger, TRIGGERS};
use std::time::{Duration, Instant};

/// How long a modifier may be held and still start its macro when let go.
pub const TAP: Duration = Duration::from_millis(1000);

/// A key with no use (0xE8, unassigned): sent between Alt and its release so
/// that the program does not open its menu.
pub const MASK: u16 = 0xE8;

/// After this long without a repeat, a key kept is pressed anew (its release
/// may have been missed).
const REPEAT_GAP: Duration = Duration::from_millis(1500);

/// A key as the hook saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub vk: u16,
    pub scan: u32,
    pub down: bool,
    /// Sent by rkeys itself.
    pub ours: bool,
}

/// What to do with a key.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome<M> {
    /// Keep it from the program in front.
    pub keep: bool,
    /// The macro to start, and the modifier to let go first (after [`MASK`]).
    pub fire: Option<(M, Option<u16>)>,
}

impl<M> Outcome<M> {
    fn pass() -> Self {
        Outcome { keep: false, fire: None }
    }
    fn keep() -> Self {
        Outcome { keep: true, fire: None }
    }
}

#[derive(Debug, Default)]
pub struct Watch {
    /// The modifier pressed alone, and when.
    tap: Option<(u16, Instant)>,
    /// The keys kept from the program, and when they last went down.
    kept: Vec<(u16, Instant)>,
    /// The Ctrl of Alt Gr is down (the system sees it as the left Ctrl).
    altgr_ctrl: bool,
}

impl Watch {
    /// A mouse button or the wheel: a modifier held is not alone.
    pub fn mouse(&mut self) {
        self.tap = None;
    }

    /// Decides for a key. `is_down` tells whether a key was already down
    /// before this one; `find` gives the macro of a key for the program in
    /// front, if it has one.
    pub fn key<M>(&mut self, k: Key, now: Instant, is_down: &dyn Fn(u16) -> bool, find: impl FnOnce(Trigger) -> Option<M>) -> Outcome<M> {
        if k.ours {
            return Outcome::pass();
        }
        // The Ctrl that Windows sends before Alt Gr is not a key of its own.
        if k.vk == 0xA2 && k.scan & 0x200 != 0 {
            self.altgr_ctrl = k.down;
            return Outcome::pass();
        }
        let trigger = keys::of_vk(k.vk);
        let modifier = keys::is_modifier(k.vk);
        if k.down {
            if let Some(i) = self.kept.iter().position(|&(vk, _)| vk == k.vk) {
                if now.duration_since(self.kept[i].1) < REPEAT_GAP {
                    self.kept[i].1 = now;
                    return Outcome::keep();
                }
                self.kept.remove(i);
            }
            if modifier {
                let repeat = is_down(k.vk) || self.tap.is_some_and(|(vk, _)| vk == k.vk);
                if !repeat {
                    let fake = self.altgr_ctrl;
                    let others = held().iter().any(|&m| m != k.vk && !(fake && m == 0xA2) && is_down(m));
                    self.tap = (!others).then_some((k.vk, now));
                }
                return Outcome::pass();
            }
            self.tap = None;
            let Some(t) = trigger else { return Outcome::pass() };
            if held().iter().any(|&m| is_down(m)) {
                return Outcome::pass();
            }
            match find(t) {
                Some(m) => {
                    self.kept.push((k.vk, now));
                    Outcome { keep: true, fire: Some((m, None)) }
                }
                None => Outcome::pass(),
            }
        } else {
            if let Some(i) = self.kept.iter().position(|&(vk, _)| vk == k.vk) {
                self.kept.remove(i);
                return Outcome::keep();
            }
            let tap = self.tap.take();
            let alone = tap.is_some_and(|(vk, at)| vk == k.vk && now.duration_since(at) <= TAP);
            let (Some(t), true, true) = (trigger, modifier, alone) else { return Outcome::pass() };
            match find(t) {
                Some(m) => {
                    // Alt, Alt Gr and Windows are let go by the sender, after the mask.
                    let masked = matches!(k.vk, 0xA4 | 0xA5 | 0x5B | 0x5C);
                    Outcome { keep: masked, fire: Some((m, masked.then_some(k.vk))) }
                }
                None => Outcome::pass(),
            }
        }
    }
}

/// The modifiers' virtual keys.
fn held() -> &'static [u16] {
    &[0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C]
}

/// Whether a key is a key that starts macros (for the hook: others pass at once).
pub fn watched(vk: u16) -> bool {
    TRIGGERS.iter().any(|t| t.vks.contains(&vk))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashSet;

    /// A keyboard: the keys down as the system sees them (the keys kept are
    /// not seen), and a watch.
    struct Board {
        w: Watch,
        down: RefCell<HashSet<u16>>,
        now: Instant,
        /// The keys with a macro.
        macros: Vec<&'static str>,
    }

    impl Board {
        fn new(macros: &[&'static str]) -> Board {
            Board { w: Watch::default(), down: RefCell::default(), now: Instant::now(), macros: macros.to_vec() }
        }

        fn ev(&mut self, vk: u16, down: bool, scan: u32) -> Outcome<&'static str> {
            let macros = self.macros.clone();
            let find = |t: Trigger| macros.iter().copied().find(|id| keys::of_id(id) == Some(t));
            let set = self.down.borrow().clone();
            let o = self.w.key(Key { vk, scan, down, ours: false }, self.now, &|v| set.contains(&v), find);
            // A key kept is not seen down; a release kept is sent later by the sender.
            if down && !o.keep {
                self.down.borrow_mut().insert(vk);
            } else if !down {
                self.down.borrow_mut().remove(&vk);
            }
            o
        }
        fn press(&mut self, vk: u16) -> Outcome<&'static str> {
            self.ev(vk, true, 0)
        }
        fn release(&mut self, vk: u16) -> Outcome<&'static str> {
            self.ev(vk, false, 0)
        }
        fn wait(&mut self, ms: u64) {
            self.now += Duration::from_millis(ms);
        }
    }

    const F10: u16 = 0x79;
    const LSHIFT: u16 = 0xA0;
    const LCTRL: u16 = 0xA2;
    const LALT: u16 = 0xA4;
    const RALT: u16 = 0xA5;

    #[test]
    fn a_key_with_a_macro_is_kept_with_its_repeats() {
        let mut b = Board::new(&["f10"]);
        assert_eq!(b.press(F10), Outcome { keep: true, fire: Some(("f10", None)) });
        b.wait(400);
        assert_eq!(b.press(F10), Outcome::keep(), "a repeat");
        assert_eq!(b.release(F10), Outcome::keep());
        // Again, after a release.
        assert!(b.press(F10).fire.is_some());
        // A release missed: long after, it is pressed anew.
        b.wait(2000);
        assert!(b.press(F10).fire.is_some());
    }

    #[test]
    fn without_a_macro_or_with_a_modifier_the_key_passes() {
        let mut b = Board::new(&["f10"]);
        assert_eq!(b.press(0x7A), Outcome::pass(), "F11 has no macro");
        assert_eq!(b.press(0x41), Outcome::pass(), "A is not a key of macros");
        b.release(0x41);
        b.press(LCTRL);
        assert_eq!(b.press(F10), Outcome::pass(), "Ctrl+F10");
        assert_eq!(b.release(F10), Outcome::pass());
        b.release(LCTRL);
        assert!(b.press(F10).fire.is_some());
    }

    #[test]
    fn a_modifier_alone_starts_its_macro_when_let_go() {
        let mut b = Board::new(&["lshift", "lalt", "altgr"]);
        assert_eq!(b.press(LSHIFT), Outcome::pass());
        b.wait(30);
        assert_eq!(b.press(LSHIFT), Outcome::pass(), "a repeat");
        assert_eq!(b.release(LSHIFT), Outcome { keep: false, fire: Some(("lshift", None)) });
        // Shift+A: not alone.
        b.press(LSHIFT);
        b.press(0x41);
        b.release(0x41);
        assert_eq!(b.release(LSHIFT), Outcome::pass());
        // Shift and a click: not alone.
        b.press(LSHIFT);
        b.w.mouse();
        assert_eq!(b.release(LSHIFT), Outcome::pass());
        // Held too long.
        b.press(LSHIFT);
        b.wait(1500);
        assert_eq!(b.release(LSHIFT), Outcome::pass());
        // Alt alone: its release is kept and let go by the sender.
        b.press(LALT);
        assert_eq!(b.release(LALT), Outcome { keep: true, fire: Some(("lalt", Some(LALT))) });
        // Alt Gr: Windows sends a Ctrl first, which does not count.
        b.ev(LCTRL, true, 0x21D);
        b.press(RALT);
        b.ev(LCTRL, false, 0x21D);
        assert_eq!(b.release(RALT), Outcome { keep: true, fire: Some(("altgr", Some(RALT))) });
        // Alt Gr+2 types "@": nothing starts.
        b.ev(LCTRL, true, 0x21D);
        b.press(RALT);
        b.press(0x32);
        b.release(0x32);
        assert_eq!(b.release(RALT), Outcome::pass());
    }

    #[test]
    fn a_modifier_pressed_with_another_is_not_alone() {
        let mut b = Board::new(&["lshift"]);
        b.press(LCTRL);
        b.press(LSHIFT);
        b.release(LCTRL);
        assert_eq!(b.release(LSHIFT), Outcome::pass());
        // A modifier without a macro passes.
        b.press(LCTRL);
        assert_eq!(b.release(LCTRL), Outcome::pass());
    }

    #[test]
    fn keys_sent_by_rkeys_pass_untouched() {
        let mut w = Watch::default();
        let o = w.key(Key { vk: 0x79, scan: 0, down: true, ours: true }, Instant::now(), &|_| false, |_| Some(1));
        assert_eq!(o, Outcome::pass());
        assert!(watched(0x79) && !watched(0x41));
    }
}
