//! Drawing a frame and the tree for screen readers.

use super::*;

impl Shell {
    pub(super) fn render(&mut self) {
        let dark = self.dark();
        let theme = ui::theme::Theme::new(dark);
        let s = self.scale();
        // The toolbar, unless it is hidden or the window is full screen (all of it for the document).
        let full_screen = self.win.as_ref().is_some_and(|w| w.window.fullscreen().is_some());
        let tools = (self.settings.toolbar && !full_screen).then(|| commands::toolbar(&|c| self.enabled(c), &|c| self.checked(c)));
        let Some(win) = &mut self.win else { return };
        let size = win.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        if win.surface.resize(w, h).is_err() {
            return;
        }
        self.gfx.resize(w.get(), h.get());
        let full = Rect::new(0.0, 0.0, w.get() as f32, h.get() as f32);
        let mut area = full;
        #[cfg(not(windows))]
        let bar = area.take_top((28.0 * s).round());
        let status = area.take_bottom((24.0 * s).round());
        let accent = rt_sys::accent().map(rt_gfx::Color::rgb).unwrap_or(rt_gfx::Color::rgb(if dark { 0x4CC2FF } else { 0x0067C0 }));
        let tool_style = rt_ui::toolbar::Style {
            dark,
            bg: theme.status,
            text: theme.text,
            dim: theme.dim,
            border: theme.border,
            hover: if dark { rt_gfx::Color::rgba(0xFFFFFF, 0x24) } else { rt_gfx::Color::rgba(0x000000, 0x16) },
            accent,
        };
        self.toolbar = match tools {
            Some(items) => {
                use rt_ui::toolbar::{height, Look, Toolbar};
                let r = area.take_top(height(Look::Small, s));
                Toolbar::place(&mut self.gfx, items, r, Look::Small, s)
            }
            None => Default::default(),
        };
        self.viewer.page_mode = self.settings.page_mode;
        self.viewer.remote_images = self.settings.remote_images;
        self.viewer.draw(&mut self.gfx, area, &theme, s, &self.media);
        self.toolbar.draw(&mut self.gfx, &tool_style, s, self.tool_hot);
        // Status bar.
        let g = &mut self.gfx;
        g.fill_rect(status, theme.status);
        g.fill_rect(Rect::new(status.x, status.y, status.w, 1.0), theme.border);
        let px = 12.0 * s;
        let pad = 10.0 * s;
        let right = self.viewer.status().join("    ");
        let rw = g.measure(&right, px, FontId::Regular);
        g.text_in(&right, Rect::new(status.right() - rw - pad, status.y, rw, status.h), px, FontId::Regular, theme.dim, Align::Left);
        let left = self
            .viewer
            .hover_link
            .clone()
            .filter(|l| !l.starts_with(crate::rich::DETAILS_HREF))
            .or_else(|| self.status_note.clone())
            .or_else(|| self.viewer.path.as_ref().map(|p| p.display().to_string()))
            .unwrap_or_default();
        let lw = (status.w - rw - 3.0 * pad).max(0.0);
        let left = rt_gfx::dialog::ellipsize(g, &left, lw, px, FontId::Regular);
        g.text_in(&left, Rect::new(status.x + pad, status.y, lw, status.h), px, FontId::Regular, theme.text, Align::Left);
        self.toolbar.draw_tip(g, full, &tool_style, s, self.tool_hot);
        #[cfg(not(windows))]
        {
            self.menu.draw_bar(g, bar, &theme.menu_style(), s);
            self.menu.draw_popups(g, full, &theme.menu_style(), s);
        }
        if let Some(f) = &mut self.files {
            f.draw(&mut self.gfx, full, &rt_ui::controls::Palette::new(dark, rt_sys::accent().map(rt_gfx::Color::rgb)), s);
        }
        #[cfg(windows)]
        if let Some((d, _)) = &mut self.printing {
            d.draw(&mut self.gfx, full, &rt_ui::controls::Palette::new(dark, rt_sys::accent().map(rt_gfx::Color::rgb)), s);
        }
        if let Some(d) = &mut self.dialog {
            d.draw(&mut self.gfx, full, &theme.dialog_style(), s);
        }
        #[cfg(windows)]
        if let Some(p) = &mut self.assoc {
            p.draw(&mut self.gfx, full, dark, rt_sys::accent().map(rt_gfx::Color::rgb), s);
        }
        let Some(win) = &mut self.win else { return };
        rt_ui::window::present(&mut win.surface, &self.gfx);
        self.gfx.trim_cache();
        self.sync_menu();
        self.sync_menu_theme(dark);
        self.update_title();
        let tree = self.tree();
        if let Some(win) = &mut self.win {
            win.adapter.update_if_active(|| tree);
        }
    }

    pub(super) fn tree(&self) -> accesskit::TreeUpdate {
        use accesskit::{Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate};
        let root = NodeId(0);
        let docid = NodeId(1);
        let statusid = NodeId(2);
        let mut d = Node::new(Role::Document);
        d.set_label(
            self.viewer
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "rview".into()),
        );
        d.set_value(self.viewer.accessible_text());
        d.add_action(accesskit::Action::Focus);
        let mut st = Node::new(Role::Label);
        st.set_value(self.viewer.status().join(", "));
        let mut r = Node::new(Role::Window);
        r.set_label("rview");
        let mut nodes = vec![(docid, d), (statusid, st)];
        let mut children = vec![docid, statusid];
        let mut focus = docid;
        let tools: Vec<_> = self.toolbar.tools().map(|(t, _)| (t.label.clone(), t.enabled, t.on)).collect();
        if !tools.is_empty() {
            let mut bar = Node::new(Role::Toolbar);
            bar.set_children((0..tools.len()).map(|i| NodeId(50 + i as u64)).collect::<Vec<_>>());
            for (i, (label, enabled, on)) in tools.into_iter().enumerate() {
                let mut b = Node::new(Role::Button);
                b.set_label(label);
                if !enabled {
                    b.set_disabled();
                }
                if let Some(on) = on {
                    b.set_toggled(if on { accesskit::Toggled::True } else { accesskit::Toggled::False });
                }
                nodes.push((NodeId(50 + i as u64), b));
            }
            nodes.push((NodeId(49), bar));
            children.push(NodeId(49));
        }
        if let Some(dl) = &self.dialog {
            let dlgid = NodeId(3);
            let textid = NodeId(4);
            let okid = NodeId(5);
            let mut dn = Node::new(Role::Dialog);
            dn.set_label(dl.title.clone());
            dn.set_children(vec![textid, okid]);
            let mut tn = Node::new(Role::Label);
            tn.set_value(dl.text.replace('\t', "  "));
            let mut ok = Node::new(Role::Button);
            ok.set_label("OK");
            ok.add_action(accesskit::Action::Click);
            nodes.extend([(dlgid, dn), (textid, tn), (okid, ok)]);
            children.push(dlgid);
            focus = okid;
        }
        r.set_children(children);
        nodes.push((root, r));
        TreeUpdate { nodes, tree: Some(TreeInfo::new(root)), tree_id: TreeId::ROOT, focus }
    }
}
