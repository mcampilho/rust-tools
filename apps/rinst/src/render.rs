//! Drawing a frame (the page, the menus, the message) and the tree for
//! screen readers.

use super::*;
use rt_ui::toolbar::Look;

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
        let mut area = full;
        #[cfg(not(windows))]
        let menu_bar = area.take_top((28.0 * s).round());
        self.page.app.no_buttons = self.settings.toolbar;
        self.tools = if self.settings.toolbar {
            let r = area.take_top(rt_ui::toolbar::height(Look::Large, s));
            let items = commands::toolbar(self.page.app.tab, &|c| self.page.enabled(c));
            Toolbar::place(&mut self.gfx, items, r, Look::Large, s)
        } else {
            Toolbar::default()
        };
        self.page.render(&mut self.gfx, area, &theme, s, false);
        if self.settings.toolbar {
            self.tools.draw(&mut self.gfx, &theme.toolbar_style(), s, self.tool_hot);
        }
        #[cfg(not(windows))]
        {
            let g = &mut self.gfx;
            self.menu.draw_bar(g, menu_bar, &theme.menu_style(), s);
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
        let tools: Vec<_> = self.tools.tools().map(|(t, _)| (t.label.clone(), t.enabled)).collect();
        if !tools.is_empty() {
            let mut bar = Node::new(Role::Toolbar);
            bar.set_children((0..tools.len()).map(|i| NodeId(TOOL_NODES + i as u64)).collect::<Vec<_>>());
            for (i, (label, enabled)) in tools.into_iter().enumerate() {
                let mut b = Node::new(Role::Button);
                b.set_label(label);
                if enabled {
                    b.add_action(accesskit::Action::Click);
                } else {
                    b.set_disabled();
                }
                nodes.push((NodeId(TOOL_NODES + i as u64), b));
            }
            nodes.push((NodeId(40), bar));
            children.push(NodeId(40));
        }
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
        r.set_label("rinst");
        r.set_children(children);
        nodes.push((root, r));
        TreeUpdate { nodes, tree: Some(TreeInfo::new(root)), tree_id: TreeId::ROOT, focus }
    }
}
