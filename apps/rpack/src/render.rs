//! Drawing a frame (the page, the menus, the message) and the tree for
//! screen readers.

use super::*;

impl Shell {
    pub(super) fn render(&mut self) {
        let dark = self.dark();
        let theme = Theme::new(dark, self.accent);
        let s = self.scale();
        let tools = self.toolbar_items();
        let Some(win) = &mut self.win else { return };
        let size = win.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        if win.surface.resize(w, h).is_err() {
            return;
        }
        self.gfx.resize(w.get(), h.get());
        let full = Rect::new(0.0, 0.0, w.get() as f32, h.get() as f32);
        self.layout = view::layout(&mut self.gfx, &self.app, full, s, cfg!(not(windows)), tools);
        self.app.page = self.layout.page_rows();
        view::draw(&mut self.gfx, &self.app, &self.layout, &theme, s, self.hot);
        #[cfg(not(windows))]
        {
            let g = &mut self.gfx;
            self.menu.draw_bar(g, self.layout.bar, &theme.menu_style(), s);
            self.menu.draw_popups(g, full, &theme.menu_style(), s);
        }
        if let Some(f) = self.questions.files() {
            f.draw(&mut self.gfx, full, &rt_ui::controls::Palette::new(dark, self.accent), s);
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
        let mut nodes = Vec::new();
        let mut children = Vec::new();
        let mut focus = root;
        if view::page(&self.app) == Page::Browse {
            let mut list = Node::new(Role::List);
            list.set_label(tr("Files"));
            let mut rows = Vec::new();
            let end = (self.app.scroll + self.layout.page_rows()).min(self.app.rows.len());
            for i in self.app.scroll..end {
                let nid = NodeId(100 + i as u64);
                let mut n = Node::new(Role::ListItem);
                let label = match self.app.rows[i] {
                    Row::Up => "..".to_string(),
                    Row::Dir(d) => self.app.opened.as_ref().map_or(String::new(), |o| o.tree.nodes[d].name.clone()),
                    Row::File(e) => self.app.opened.as_ref().map_or(String::new(), |o| o.listing.entries[e].path.clone()),
                    Row::Disk(d) => self.app.disk[d].name.clone(),
                };
                n.set_label(label);
                n.set_selected(self.app.selected.get(i).copied().unwrap_or(false));
                n.add_action(accesskit::Action::Click);
                if self.app.cursor == Some(i) {
                    focus = nid;
                }
                rows.push(nid);
                nodes.push((nid, n));
            }
            list.set_children(rows);
            nodes.push((NodeId(1), list));
            children.push(NodeId(1));
        }
        let tools: Vec<_> = self.layout.tools.tools().map(|(t, _)| (t.label.clone(), t.enabled)).collect();
        if !tools.is_empty() {
            let mut bar = Node::new(Role::Toolbar);
            bar.set_children((0..tools.len()).map(|i| NodeId(50 + i as u64)).collect::<Vec<_>>());
            for (i, (label, enabled)) in tools.into_iter().enumerate() {
                let mut b = Node::new(Role::Button);
                b.set_label(label);
                if !enabled {
                    b.set_disabled();
                }
                nodes.push((NodeId(50 + i as u64), b));
            }
            nodes.push((NodeId(2), bar));
            children.push(NodeId(2));
        }
        let (left, right) = view::status_text(&self.app, None);
        let mut st = Node::new(Role::Label);
        st.set_value(format!("{left} {right}"));
        nodes.push((NodeId(3), st));
        children.push(NodeId(3));
        if let Some(a) = &self.app.ask {
            let mut dn = Node::new(Role::Dialog);
            dn.set_label(tf("Password for {}", &[&a.name]));
            dn.set_children(vec![NodeId(21), NodeId(22)]);
            let mut tn = Node::new(Role::Label);
            tn.set_value(view::ask_text(a));
            let mut pn = Node::new(Role::PasswordInput);
            pn.set_label(tr("Password"));
            nodes.extend([(NodeId(20), dn), (NodeId(21), tn), (NodeId(22), pn)]);
            children.push(NodeId(20));
            focus = NodeId(22);
        }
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
        r.set_label("rpack");
        r.set_children(children);
        nodes.push((root, r));
        TreeUpdate { nodes, tree: Some(TreeInfo::new(root)), tree_id: TreeId::ROOT, focus }
    }
}
