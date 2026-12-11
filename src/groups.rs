//! Tab groups: named, coloured runs of neighbouring tabs that can be collapsed.

use std::collections::HashSet;

use eframe::egui::{self, Color32, FontId, Rect, Role, Sense, Ui, WidgetInfo, vec2};

use crate::{
    Browser,
    menu::{self, Item},
    palette,
    saved::Group,
};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub const COLORS: [(&str, Color32); 8] = [
    ("Grey", rgb(128, 134, 145)),
    ("Blue", rgb(59, 130, 246)),
    ("Red", rgb(229, 72, 77)),
    ("Yellow", rgb(234, 179, 8)),
    ("Green", rgb(34, 170, 110)),
    ("Pink", rgb(236, 72, 153)),
    ("Purple", rgb(139, 92, 246)),
    ("Cyan", rgb(6, 182, 212)),
];

#[derive(Clone, Copy)]
pub enum TabAction {
    NewGroup,
    Join(u64),
    Leave,
    Split(SplitAction),
}

/// What a dragged tab is held over.
#[derive(Clone, Copy)]
pub enum DropTarget {
    Tab(usize),
    Group(u64),
}

#[derive(Clone, Copy)]
pub enum SplitAction {
    /// Starts a split view of the tab being looked at and this one.
    With,
    Add,
    Remove,
    Exit,
}

#[derive(Clone, Copy)]
pub enum GroupAction {
    Toggle,
    Ungroup,
    Close,
    Rename,
    Color(usize),
}

pub fn color(group: &Group) -> Color32 {
    COLORS[group.color % COLORS.len()].1
}

pub fn label(group: &Group) -> String {
    if group.name.trim().is_empty() { format!("{} group", COLORS[group.color % COLORS.len()].0) } else { group.name.trim().to_string() }
}

fn text_on(fill: Color32) -> Color32 {
    let luma = 0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if luma > 150.0 { Color32::BLACK } else { Color32::WHITE }
}

/// Where a tab must move so each group's tabs stay side by side: right after the group it joins,
/// or past the end of the group it leaves when it sat in the middle. Counted without the moving tab.
fn target(groups: &[Option<u64>], index: usize, group: Option<u64>) -> Option<usize> {
    let last_of = |g: u64| (0..groups.len()).filter(|&i| i != index && groups[i] == Some(g)).last();
    if let Some(last) = group.and_then(last_of) {
        return Some(if last > index { last } else { last + 1 });
    }
    let old = groups[index]?;
    let left = index > 0 && groups[index - 1] == Some(old);
    let right = groups.get(index + 1) == Some(&Some(old));
    if left && right { last_of(old) } else { None }
}

/// Moves one item, keeping `active` on the item it pointed at.
fn move_item<T>(items: &mut Vec<T>, active: &mut usize, from: usize, to: usize) {
    if from == to || from >= items.len() {
        return;
    }
    let item = items.remove(from);
    let to = to.min(items.len());
    items.insert(to, item);
    *active = if *active == from {
        to
    } else {
        let shifted = if *active > from { *active - 1 } else { *active };
        if shifted >= to { shifted + 1 } else { shifted }
    };
}

impl Browser {
    pub(crate) fn group(&self, id: u64) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// Tabs in a collapsed group are hidden, except the one being looked at.
    pub(crate) fn tab_shown(&self, index: usize) -> bool {
        index == self.active || self.tabs[index].group.and_then(|id| self.group(id)).is_none_or(|g| !g.collapsed)
    }

    fn set_group(&mut self, index: usize, group: Option<u64>) {
        if index >= self.tabs.len() || self.tabs[index].group == group {
            return;
        }
        let groups: Vec<Option<u64>> = self.tabs.iter().map(|t| t.group).collect();
        let to = target(&groups, index, group);
        self.tabs[index].group = group;
        if let Some(to) = to {
            move_item(&mut self.tabs, &mut self.active, index, to);
        }
        self.prune_groups();
        self.session_dirty = true;
    }

    /// Moves a dragged tab as it passes over others: onto a tab it takes that tab's place and
    /// group, onto a group's label it joins that group.
    pub(crate) fn drag_tab_over(&mut self, from: usize, over: DropTarget) {
        match over {
            DropTarget::Tab(to) if to != from && to < self.tabs.len() => {
                let group = self.tabs[to].group;
                move_item(&mut self.tabs, &mut self.active, from, to);
                self.tabs[to].group = group;
                self.prune_groups();
                self.session_dirty = true;
            }
            DropTarget::Group(id) if self.tabs.get(from).is_some_and(|t| t.group != Some(id)) => self.set_group(from, Some(id)),
            _ => {}
        }
    }

    pub(crate) fn prune_groups(&mut self) {
        let used: HashSet<u64> = self.tabs.iter().filter_map(|t| t.group).collect();
        self.groups.retain(|g| used.contains(&g.id));
    }

    pub(crate) fn run_tab_action(&mut self, index: usize, action: TabAction) {
        match action {
            TabAction::NewGroup => {
                let id = self.next_group;
                self.next_group += 1;
                let free = (0..COLORS.len()).find(|c| !self.groups.iter().any(|g| g.color == *c));
                let color = free.unwrap_or(self.groups.len() % COLORS.len());
                self.groups.push(Group { id, name: String::new(), color, collapsed: false });
                self.set_group(index, Some(id));
            }
            TabAction::Join(id) => self.set_group(index, Some(id)),
            TabAction::Leave => self.set_group(index, None),
            TabAction::Split(action) => self.run_split_action(index, action),
        }
    }

    pub(crate) fn run_group_action(&mut self, id: u64, action: GroupAction, ctx: &egui::Context, frame: &eframe::Frame) {
        match action {
            GroupAction::Toggle => {
                if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
                    group.collapsed = !group.collapsed;
                }
            }
            GroupAction::Ungroup => {
                self.tabs.iter_mut().filter(|t| t.group == Some(id)).for_each(|t| t.group = None);
                self.prune_groups();
            }
            GroupAction::Close => {
                let members: Vec<usize> = (0..self.tabs.len()).filter(|&i| self.tabs[i].group == Some(id)).collect();
                for index in members.into_iter().rev() {
                    self.close(index, ctx, frame);
                }
            }
            GroupAction::Rename => {
                let name = self.group(id).map(|g| g.name.clone()).unwrap_or_default();
                self.renaming = Some((crate::Rename::Group(id), name));
            }
            GroupAction::Color(color) => {
                if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
                    group.color = color % COLORS.len();
                }
            }
        }
        self.session_dirty = true;
    }

    /// The right-click menu of a tab.
    pub(crate) fn tab_menu(&self, index: usize) -> Option<TabAction> {
        let (current, id) = (self.tabs[index].group, self.tabs[index].id);
        let (mut items, mut actions) = (Vec::new(), Vec::new());
        let mut add = |item: Item, action: TabAction| {
            items.push(item);
            actions.push(action);
        };
        add(menu::action("Add to new group"), TabAction::NewGroup);
        for group in self.groups.iter().filter(|g| Some(g.id) != current) {
            add(menu::action(format!("Add to {}", label(group))), TabAction::Join(group.id));
        }
        if current.is_some() {
            add(menu::action("Remove from group"), TabAction::Leave);
        }
        let split = &self.split;
        if split.contains(&id) {
            add(menu::action("Remove from split view"), TabAction::Split(SplitAction::Remove));
            add(menu::action("Exit split view"), TabAction::Split(SplitAction::Exit));
        } else if self.split_shown() && split.len() < 4 {
            add(menu::action(format!("Add to split view ({} of 4)", split.len() + 1)), TabAction::Split(SplitAction::Add));
        } else if index != self.active {
            add(menu::action("Split view with current tab"), TabAction::Split(SplitAction::With));
        }
        // Group items first, then a line before the split view items.
        let groups = 1 + self.groups.iter().filter(|g| Some(g.id) != current).count() + usize::from(current.is_some());
        if items.len() > groups {
            items.insert(groups, Item::Separator);
        }
        menu::show(self.hwnd, &items).and_then(|chosen| actions.get(chosen).copied())
    }

    /// The text on a group's label: its name, plus how many tabs it hides when collapsed.
    pub(crate) fn chip_text(&self, group: &Group) -> String {
        let count = self.tabs.iter().filter(|t| t.group == Some(group.id)).count();
        match (group.name.trim(), group.collapsed) {
            ("", false) => String::new(),
            ("", true) => count.to_string(),
            (name, false) => name.to_string(),
            (name, true) => format!("{name}  {count}"),
        }
    }

    /// A group's label: a click collapses or expands it, a right-click names, colours, ungroups or closes it.
    pub(crate) fn group_chip(&mut self, ui: &mut Ui, rect: Rect, id: u64, row: bool) -> Option<GroupAction> {
        let group = self.group(id)?.clone();
        let (text, name, fill) = (self.chip_text(&group), label(&group), color(&group));
        let count = self.tabs.iter().filter(|t| t.group == Some(id)).count();
        let response = ui.interact(rect, ui.scope_id().with(("group", id)), Sense::click());
        let state = if group.collapsed { "collapsed, click to expand" } else { "expanded, click to collapse" };
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name}, tab group of {count}, {state}")));
        let p = palette();
        if row {
            if response.hovered() {
                ui.painter().rect_filled(rect, 6, p.hover);
            }
            ui.painter().circle_filled(rect.left_center() + vec2(13.0, 0.0), 5.0, fill);
            let shown = if text.is_empty() { name.clone() } else { text };
            let clip = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            clip.text(rect.left_center() + vec2(26.0, 0.0), egui::Align2::LEFT_CENTER, shown, FontId::proportional(12.5), p.text);
            clip.text(rect.right_center() - vec2(10.0, 0.0), egui::Align2::RIGHT_CENTER, if group.collapsed { "+" } else { "-" }, FontId::proportional(14.0), p.muted);
        } else {
            let pill = rect.shrink2(vec2(1.0, 7.0));
            ui.painter().rect_filled(pill, 6, if response.hovered() { fill.gamma_multiply(0.85) } else { fill });
            ui.painter().with_clip_rect(pill.intersect(ui.clip_rect())).text(pill.center(), egui::Align2::CENTER_CENTER, text, FontId::proportional(12.0), text_on(fill));
        }
        if response.clicked() {
            return Some(GroupAction::Toggle);
        }
        if response.secondary_clicked() {
            return self.group_menu(&group);
        }
        None
    }

    fn group_menu(&self, group: &Group) -> Option<GroupAction> {
        let colors = COLORS.iter().enumerate().map(|(number, (name, _))| menu::checked(*name, group.color == number)).collect();
        let items = [
            menu::action("Rename group..."),
            Item::Sub("Color".into(), colors),
            Item::Separator,
            menu::action(if group.collapsed { "Expand group" } else { "Collapse group" }),
            menu::action("Ungroup"),
            menu::action("Close group"),
        ];
        match menu::show(self.hwnd, &items)? {
            0 => Some(GroupAction::Rename),
            n if n <= COLORS.len() => Some(GroupAction::Color(n - 1)),
            n => [GroupAction::Toggle, GroupAction::Ungroup, GroupAction::Close].get(n - COLORS.len() - 1).copied(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(groups: &[Option<u64>], index: usize, group: Option<u64>) -> Vec<Option<u64>> {
        let mut list = groups.to_vec();
        let (mut active, to) = (index, target(groups, index, group));
        list[index] = group;
        if let Some(to) = to {
            move_item(&mut list, &mut active, index, to);
        }
        assert_eq!(list[active], group, "the active tab must stay the moved tab");
        list
    }

    #[test]
    fn joining_puts_the_tab_beside_its_group() {
        let (a, b) = (Some(1), Some(2));
        assert_eq!(moved(&[a, a, None, None], 3, a), [a, a, a, None]);
        assert_eq!(moved(&[None, None, b, b], 0, b), [None, b, b, b]);
        assert_eq!(moved(&[a, a, None], 2, a), [a, a, a]);
        assert_eq!(moved(&[None, a], 0, Some(9)), [Some(9), a], "a new group stays where the tab is");
    }

    #[test]
    fn leaving_never_splits_a_group() {
        let a = Some(1);
        assert_eq!(moved(&[a, a, a, None], 1, None), [a, a, None, None]);
        assert_eq!(moved(&[a, a, a], 1, Some(5)), [a, a, Some(5)]);
        assert_eq!(moved(&[a, a, None], 0, None), [None, a, None], "an edge tab just leaves");
    }

    #[test]
    fn moving_keeps_the_active_item() {
        let mut items = vec!['a', 'b', 'c', 'd'];
        let mut active = 2;
        move_item(&mut items, &mut active, 0, 3);
        assert_eq!((items.as_slice(), items[active]), (&['b', 'c', 'd', 'a'][..], 'c'));
        let mut active = 0;
        move_item(&mut items, &mut active, 3, 0);
        assert_eq!(items[active], 'b');
    }
}
