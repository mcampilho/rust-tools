//! Keyboard and mouse: the page takes the search, the list, the ticks and
//! the sorting; the window runs the commands of the chords and the buttons,
//! and shows the menus that pop up.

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
        let cmd = self.page.key(event, self.mods.into());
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
        if let Some(c) = self.tools.at(x, y) {
            self.command(el, c);
            return;
        }
        let cmd = self.page.press(&mut self.gfx, x, y, self.mods.into());
        self.after_page();
        if let Some(cmd) = cmd {
            self.command(el, cmd);
        }
    }
}
