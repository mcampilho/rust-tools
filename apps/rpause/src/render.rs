//! Drawing a frame (the window, the menus, the message) and the tree for
//! screen readers.

use super::*;

impl Shell {
    pub(super) fn render(&mut self) {
        let dark = self.dark();
        let theme = Theme::new(dark, self.accent);
        let s = self.scale();
        let Some(win) = &mut self.win else { return };
        let size = win.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        if win.surface.resize(w, h).is_err() {
            return;
        }
        self.gfx.resize(w.get(), h.get());
        let full = Rect::new(0.0, 0.0, w.get() as f32, h.get() as f32);
        self.page.render(&mut self.gfx, full, &theme, s, cfg!(not(windows)));
        #[cfg(not(windows))]
        {
            let g = &mut self.gfx;
            self.menu.draw_bar(g, self.page.layout.bar, &theme.menu_style(), s);
            self.menu.draw_popups(g, full, &theme.menu_style(), s);
        }
        if let Some(f) = self.questions.files() {
            f.draw(&mut self.gfx, full, &rt_ui::controls::Palette::new(dark, self.accent), s);
        }
        if let Some(d) = &mut self.dialog {
            d.draw(&mut self.gfx, full, &theme.dialog_style(), s);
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
        let mut nodes = Vec::new();
        let mut children = Vec::new();
        let mut focus = self.page.accessibility(&mut nodes, &mut children).unwrap_or(root);
        if let Some(dl) = &self.dialog {
            let mut dn = Node::new(Role::Dialog);
            dn.set_label(dl.title.clone());
            let labels = dl.labels();
            dn.set_children(std::iter::once(NodeId(5)).chain((0..labels.len()).map(|i| NodeId(6 + i as u64))).collect::<Vec<_>>());
            let mut tn = Node::new(Role::Label);
            tn.set_value(dl.spoken_text());
            nodes.extend([(NodeId(4), dn), (NodeId(5), tn)]);
            for (i, l) in labels.iter().enumerate() {
                let mut b = Node::new(Role::Button);
                b.set_label(l.to_string());
                b.add_action(accesskit::Action::Click);
                nodes.push((NodeId(6 + i as u64), b));
            }
            children.push(NodeId(4));
            focus = NodeId(6);
        }
        let mut r = Node::new(Role::Window);
        r.set_label("rpause");
        r.set_children(children);
        nodes.push((root, r));
        TreeUpdate { nodes, tree: Some(TreeInfo::new(root)), tree_id: TreeId::ROOT, focus }
    }
}
