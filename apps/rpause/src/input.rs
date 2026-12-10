//! Keyboard and mouse: the page takes the arrows, Space and the boxes; the
//! window runs the commands of the chords and the buttons.

use super::*;

impl Shell {
    pub(super) fn key(&mut self, el: &ActiveEventLoop, event: &winit::event::KeyEvent) {
        if let Some(d) = &self.dialog {
            if d.is_question() {
                if let Some(yes) = Message::answer_on(&event.logical_key) {
                    self.answer(el, yes);
                }
            } else if Message::closes_on(&event.logical_key) {
                self.dialog = None;
                self.redraw();
            }
            return;
        }
        #[cfg(not(windows))]
        if self.menu_key(el, event) {
            return;
        }
        let ctrl = self.mods.control_key();
        let shift = self.mods.shift_key();
        let alt = self.mods.alt_key();
        let logical = if ctrl || alt {
            use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
            event.key_without_modifiers()
        } else {
            event.logical_key.clone()
        };
        let cmd = self.page.key(ctrl, shift, alt, logical);
        self.after_page();
        if let Some(cmd) = cmd {
            self.command(el, cmd);
        }
    }

    pub(super) fn press(&mut self, el: &ActiveEventLoop, x: f32, y: f32) {
        if let Some(d) = &self.dialog {
            if d.is_question() {
                if let Some(yes) = d.answer_at(x, y) {
                    self.answer(el, yes);
                }
            } else if d.closes_at(x, y) {
                self.dialog = None;
                self.redraw();
            }
            return;
        }
        #[cfg(not(windows))]
        if self.menu_press(el, x, y) {
            return;
        }
        let cmd = self.page.press(x, y, self.mods.shift_key());
        self.after_page();
        if let Some(cmd) = cmd {
            self.command(el, cmd);
        }
    }
}
