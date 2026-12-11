//! Tools such as Downloads or History, each shown as a floating panel, a docked sidebar or a full page.
//! Web pages are drawn by the engine in their own window, which nothing can be painted over, so a
//! floating panel is a small borderless window of its own, owned by Ferrite's so it stays above it.
//! Like a menu, it has a fixed size and drops down from the top right of the page.

use std::collections::HashSet;

use eframe::egui::{self, Color32, Pos2, Rect, Role, Sense, Stroke, Ui, Vec2, ViewportBuilder, ViewportId, WidgetInfo, pos2, vec2};
use webview2_com::{
    BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler, Microsoft::Web::WebView2::Win32::ICoreWebView2BrowserExtension,
    ProfileGetBrowserExtensionsCompletedHandler, take_pwstr,
};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute},
        UI::{
            Controls::MARGINS,
            WindowsAndMessaging::{FindWindowW, GWL_EXSTYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, GetWindowThreadProcessId, SetWindowLongPtrW, WS_EX_NOACTIVATE},
        },
    },
    core::{HSTRING, PWSTR},
};

use crate::{
    Browser, bookmarks_page, menu, download_row, groups, history::History, icon_button, page_column, palette,
    passwords::PROTON_PASS,
    profile,
    settings::{self, ACCENTS, BASES, DENSITIES},
};

const PANEL_TITLE: &str = "Ferrite panel";
const SUGGESTIONS_TITLE: &str = "Ferrite suggestions";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Module {
    Downloads,
    Bookmarks,
    History,
    Groups,
    Settings,
    Extensions,
}

pub const MODULES: [Module; 6] = [Module::Downloads, Module::Bookmarks, Module::History, Module::Groups, Module::Settings, Module::Extensions];

impl Module {
    pub fn index(self) -> usize {
        MODULES.iter().position(|m| *m == self).unwrap_or(0)
    }

    pub fn key(self) -> &'static str {
        ["downloads", "bookmarks", "history", "groups", "settings", "extensions"][self.index()]
    }

    pub fn title(self) -> &'static str {
        ["Downloads", "Bookmarks", "History", "Tab groups", "Settings", "Extensions"][self.index()]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Floating,
    Docked,
    Page,
}

pub const LAYOUTS: [(Layout, &str, &str); 3] =
    [(Layout::Floating, "floating", "Floating panel"), (Layout::Docked, "docked", "Docked sidebar"), (Layout::Page, "page", "Full page")];

impl Layout {
    pub fn key(self) -> &'static str {
        LAYOUTS.iter().find(|l| l.0 == self).map_or("floating", |l| l.1)
    }

    pub fn from_key(key: &str) -> Option<Self> {
        LAYOUTS.iter().find(|l| l.1 == key).map(|l| l.0)
    }
}

/// An installed extension as the engine reports it.
pub struct ExtensionRow {
    extension: ICoreWebView2BrowserExtension,
    id: String,
    name: String,
    enabled: bool,
    popup: Option<String>,
    options: Option<String>,
}

impl ExtensionRow {
    pub fn id(&self) -> &str {
        &self.id
    }
}

enum HeaderAction {
    Close,
    Layout(Layout),
}

fn layout_icon(painter: &egui::Painter, c: Pos2, layout: Layout, stroke: Stroke) {
    let frame = Rect::from_center_size(c, vec2(14.0, 11.0));
    painter.rect_stroke(frame, 2, stroke, egui::StrokeKind::Middle);
    match layout {
        Layout::Floating => drop(painter.rect_filled(Rect::from_min_size(frame.center() - vec2(1.0, 2.0), vec2(6.0, 5.0)), 1, stroke.color)),
        Layout::Docked => drop(painter.rect_filled(Rect::from_min_max(pos2(frame.right() - 5.0, frame.top()), frame.max), 1, stroke.color)),
        Layout::Page => drop(painter.rect_filled(frame.shrink(2.5), 1, stroke.color)),
    }
}

/// Three small buttons that move a tool between a floating panel, a sidebar and a full page.
pub fn layout_switch(ui: &mut Ui, module: Module, current: Layout) -> Option<Layout> {
    let mut chosen = None;
    for (layout, _, name) in LAYOUTS.iter().rev() {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
        let selected = *layout == current;
        let label = format!("Show {} as a {}", module.title(), name.to_lowercase());
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, &label));
        let p = palette();
        if selected {
            ui.painter().rect_filled(rect, 6, p.accent.gamma_multiply(0.2));
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 6, p.hover);
        }
        layout_icon(ui.painter(), rect.center(), *layout, Stroke::new(1.3, if selected { p.accent } else { p.muted }));
        if response.on_hover_text(*name).clicked() && !selected {
            chosen = Some(*layout);
        }
    }
    chosen
}

fn find_panel_window() -> Option<HWND> {
    find_window(PANEL_TITLE)
}

fn find_window(title: &str) -> Option<HWND> {
    let window = unsafe { FindWindowW(None, &HSTRING::from(title)) }.ok()?;
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    (process == std::process::id()).then_some(window)
}

/// Ties the panel to Ferrite's window, rounds it, and turns the blurred backdrop on or off.
fn style_panel(panel: HWND, owner: Option<HWND>, blur: bool) {
    unsafe {
        if let Some(owner) = owner {
            SetWindowLongPtrW(panel, GWLP_HWNDPARENT, owner.0 as isize);
        }
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(panel, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), size_of_val(&round) as u32);
        let backdrop = if blur { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_NONE };
        let margin = if blur { -1 } else { 0 };
        let _ = DwmExtendFrameIntoClientArea(panel, &MARGINS { cxLeftWidth: margin, cxRightWidth: margin, cyTopHeight: margin, cyBottomHeight: margin });
        let _ = DwmSetWindowAttribute(panel, DWMWA_SYSTEMBACKDROP_TYPE, (&raw const backdrop).cast(), size_of_val(&backdrop) as u32);
    }
}

fn link(ui: &mut Ui, text: &str) -> bool {
    ui.add(egui::Button::new(egui::RichText::new(text).color(palette().accent)).frame(false)).clicked()
}

impl Browser {
    /// The layout a tool really uses: egui's extra windows have no accessibility support, so with a
    /// screen reader running, floating panels open as a sidebar instead.
    pub(crate) fn layout_of(&self, module: Module) -> Layout {
        match self.settings.layout(module) {
            Layout::Floating if self.screen_reader => Layout::Docked,
            layout => layout,
        }
    }

    pub(crate) fn toggle_module(&mut self, module: Module) {
        match self.layout_of(module) {
            Layout::Page => self.toggle_page(module),
            _ if self.open_module == Some(module) => self.open_module = None,
            _ => {
                self.close_page();
                self.open_module = Some(module);
                self.module_opened(module);
            }
        }
    }

    pub(crate) fn module_opened(&mut self, module: Module) {
        self.module_query.clear();
        match module {
            Module::History => self.history_view_stale = true,
            Module::Extensions => self.refresh_extensions(),
            _ => {}
        }
    }

    pub(crate) fn set_layout(&mut self, module: Module, layout: Layout) {
        self.settings.layouts[module.index()] = layout;
        self.settings_dirty = true;
        let shown = self.open_module == Some(module) || self.page == Some(module);
        if self.page == Some(module) {
            self.close_page();
        }
        if self.open_module == Some(module) {
            self.open_module = None;
        }
        if shown {
            self.toggle_module(module);
        }
    }

    fn module_header(&mut self, ui: &mut Ui, module: Module) -> Option<HeaderAction> {
        let p = palette();
        let mut action = None;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(module.title()).size(17.0).strong().color(p.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (close, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                if icon_button(ui, close, crate::Icon::CloseWindow, &format!("Close {}", module.title()), true).clicked() {
                    action = Some(HeaderAction::Close);
                }
                if let Some(layout) = layout_switch(ui, module, self.settings.layout(module)) {
                    action = Some(HeaderAction::Layout(layout));
                }
            });
        });
        action
    }

    /// The tool with its title bar, as shown in the floating panel or the sidebar.
    fn module_panel(&mut self, ui: &mut Ui, module: Module, frame: &eframe::Frame, floating: bool) {
        let _ = floating;
        let action = self.module_header(ui, module);
        ui.add_space(4.0);
        ui.separator();
        egui::ScrollArea::vertical().id_salt(("module", module.key())).auto_shrink(false).show(ui, |ui| self.module_body(ui, module, frame));
        match action {
            Some(HeaderAction::Close) => self.open_module = None,
            Some(HeaderAction::Layout(layout)) => self.set_layout(module, layout),
            None => {}
        }
    }

    /// Tab groups and Extensions as a full page; the other tools have their own pages.
    pub(crate) fn module_page(&mut self, ui: &mut Ui, module: Module, frame: &eframe::Frame) {
        let mut column = page_column(ui, 760.0);
        let ui = &mut column;
        let (mut done, mut layout) = (false, None);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(module.title()).size(24.0).strong().color(palette().text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                done = ui.button("Done").clicked();
                layout = layout_switch(ui, module, Layout::Page);
            });
        });
        ui.add_space(12.0);
        egui::ScrollArea::vertical().id_salt(("module-page", module.key())).auto_shrink(false).show(ui, |ui| self.module_body(ui, module, frame));
        if let Some(layout) = layout {
            self.set_layout(module, layout);
        } else if done {
            self.close_page();
        }
    }

    fn module_body(&mut self, ui: &mut Ui, module: Module, frame: &eframe::Frame) {
        match module {
            Module::Downloads => self.downloads_body(ui),
            Module::Bookmarks => self.bookmarks_body(ui, frame),
            Module::History => self.history_body(ui),
            Module::Groups => self.groups_body(ui, frame),
            Module::Settings => self.quick_settings(ui),
            Module::Extensions => self.extensions_body(ui),
        }
    }

    pub(crate) fn docked_panel(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let Some(module) = self.open_module.filter(|m| self.layout_of(*m) == Layout::Docked) else { return };
        egui::Panel::right("module_dock")
            .resizable(true)
            .default_size(340.0)
            .size_range(280.0..=560.0)
            .frame(egui::Frame::new().fill(palette().bar).inner_margin(12))
            .show(ui, |ui| self.module_panel(ui, module, frame, false));
    }

    /// Where the panel drops down: under the toolbar at the right, a fixed size like a menu, never moved by hand.
    fn panel_rect(&self, main: Rect) -> [f32; 4] {
        let top = if self.page_rect.is_positive() { self.page_rect.top() } else { 84.0 * settings::density() };
        let (w, h) = (380.0_f32.min(main.width() - 24.0), 480.0_f32.min(main.height() - top - 16.0).max(240.0));
        [main.width() - w - 12.0, top + 4.0, w, h]
    }

    pub(crate) fn floating_panel(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let module = match self.open_module {
            Some(module) if self.layout_of(module) == Layout::Floating && self.shot.is_none() => module,
            _ => {
                self.panel_styled = None;
                self.panel_frames = 0;
                return;
            }
        };
        // A new window's first frames lay out before its size is known, so draw a few more.
        if self.panel_frames < 20 {
            self.panel_frames += 1;
            ctx.request_repaint();
        }
        let Some(main) = ctx.input(|i| i.viewport().inner_rect) else { return };
        let [x, y, w, h] = self.panel_rect(main);
        let builder = ViewportBuilder::default()
            .with_title(PANEL_TITLE)
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_resizable(false)
            .with_position(main.min + vec2(x, y))
            .with_inner_size([w, h]);
        self.panel_anchor = Some(main.min);
        ctx.show_viewport_immediate(ViewportId::from_hash_of(PANEL_TITLE), builder, |ui, _| {
            let blur = self.settings.panel_blur;
            if self.panel_styled != Some(blur)
                && let Some(panel) = find_panel_window()
            {
                style_panel(panel, self.hwnd, blur);
                self.panel_styled = Some(blur);
            }
            let p = palette();
            let alpha = (f32::from(self.settings.panel_opacity) / 100.0 * 255.0) as u8;
            let fill = Color32::from_rgba_unmultiplied(p.bar.r(), p.bar.g(), p.bar.b(), alpha);
            let corner = settings::radius() + 4;
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, p.hover)).corner_radius(corner).inner_margin(egui::Margin { left: 14, right: 12, top: 6, bottom: 12 }))
                .show(ui, |ui| self.module_panel(ui, module, frame, true));
            if ui.input(|i| i.key_pressed(egui::Key::Escape) || i.viewport().close_requested()) {
                self.open_module = None;
            }
        });
    }

    /// The address bar's suggestions drop down over the page in a window of their own, like a menu,
    /// so the page never moves. The window never takes focus, so typing carries on in the address bar.
    pub(crate) fn suggestion_popup(&mut self, ctx: &egui::Context) {
        if self.suggestions.is_empty() || !self.address_rect.is_positive() || self.shot.is_some() {
            self.suggest_hover = false;
            self.suggest_styled = false;
            self.suggest_frames = 0;
            return;
        }
        let Some(main) = ctx.input(|i| i.viewport().inner_rect) else { return };
        let field = self.address_rect;
        let height = self.suggestions.len() as f32 * crate::SUGGESTION_ROW + 12.0;
        let builder = ViewportBuilder::default()
            .with_title(SUGGESTIONS_TITLE)
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_position(main.min + vec2(field.left(), field.bottom() + 4.0))
            .with_inner_size([field.width(), height]);
        ctx.show_viewport_immediate(ViewportId::from_hash_of(SUGGESTIONS_TITLE), builder, |ui, _| {
            if !self.suggest_styled
                && let Some(window) = find_window(SUGGESTIONS_TITLE)
            {
                style_panel(window, self.hwnd, false);
                unsafe { SetWindowLongPtrW(window, GWL_EXSTYLE, GetWindowLongPtrW(window, GWL_EXSTYLE) | WS_EX_NOACTIVATE.0 as isize) };
                self.suggest_styled = true;
            }
            let p = palette();
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(p.field).stroke(Stroke::new(1.0, p.hover)).corner_radius(settings::radius() + 4).inner_margin(egui::Margin::symmetric(0, 6)))
                .show(ui, |ui| self.suggestions_list(ui));
            self.suggest_hover = ui.input(|i| i.pointer.hover_pos().is_some());
            // The first frames lay out before the window has its size; after that it redraws only on input.
            if self.suggest_frames < 10 {
                self.suggest_frames += 1;
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
            }
        });
    }

    fn downloads_body(&mut self, ui: &mut Ui) {
        let mut action = None;
        if self.downloads.borrow().is_empty() {
            ui.label(egui::RichText::new("Files you download show up here.").color(palette().muted));
        }
        for item in self.downloads.borrow().iter().rev().take(30) {
            action = download_row(ui, item).map(|chosen| (item.id, chosen)).or(action);
            ui.add_space(6.0);
        }
        if let Some((id, chosen)) = action {
            self.run_download_action(id, chosen);
        }
        ui.add_space(4.0);
        if link(ui, "View all downloads") {
            self.open_page(Module::Downloads);
        }
    }

    fn bookmark_row(&self, ui: &mut Ui, entry: &crate::saved::Entry, folders: &[String], chosen: &mut Option<(String, BookmarkAction)>) {
        let p = palette();
        let (texture, tint) = match self.icon(&entry.url) {
            Some(icon) => (icon, Color32::WHITE),
            None => (&self.placeholder, p.muted),
        };
        let image = egui::Image::new(texture).tint(tint).fit_to_exact_size(Vec2::splat(16.0));
        let text = egui::RichText::new(bookmarks_page::name(entry)).size(13.5).color(p.text);
        let response = ui.add(egui::Button::image_and_text(image, text).frame(false).truncate()).on_hover_text(&entry.url);
        if response.clicked() {
            *chosen = Some((entry.url.clone(), BookmarkAction::Open));
        }
        if response.secondary_clicked() {
            let mut targets: Vec<String> = folders.iter().filter(|f| **f != entry.folder).cloned().collect();
            if !entry.folder.is_empty() {
                targets.push(String::new());
            }
            let moves = targets.iter().map(|f| menu::action(if f.is_empty() { "No folder" } else { f.as_str() })).collect::<Vec<_>>();
            let mut items = vec![menu::action("Open in new tab"), menu::action("Rename...")];
            if !moves.is_empty() {
                items.push(menu::Item::Sub("Move to folder".into(), moves));
            }
            items.push(menu::action("Delete bookmark"));
            let url = entry.url.clone();
            *chosen = match menu::show(self.hwnd, &items) {
                Some(0) => Some((url, BookmarkAction::NewTab)),
                Some(1) => Some((url, BookmarkAction::Rename(entry.title.clone()))),
                Some(n) if n - 2 < targets.len() => Some((url, BookmarkAction::Move(targets[n - 2].clone()))),
                Some(_) => Some((url, BookmarkAction::Delete)),
                None => chosen.take(),
            };
        }
    }

    fn bookmarks_body(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let p = palette();
        ui.add(egui::TextEdit::singleline(&mut self.module_query).hint_text("Search bookmarks").desired_width(f32::INFINITY));
        ui.add_space(6.0);
        let words: Vec<String> = self.module_query.to_lowercase().split_whitespace().map(str::to_string).collect();
        let mut folders: Vec<String> = Vec::new();
        for entry in &self.bookmarks {
            if !entry.folder.is_empty() && !folders.contains(&entry.folder) {
                folders.push(entry.folder.clone());
            }
        }
        let mut chosen = None;
        if self.bookmarks.is_empty() {
            ui.label(egui::RichText::new("Pages you bookmark with the star show up here.").color(p.muted));
        } else if !words.is_empty() {
            let found: Vec<&crate::saved::Entry> = self.bookmarks.iter().filter(|e| bookmarks_page::matches(e, &words)).collect();
            if found.is_empty() {
                ui.label(egui::RichText::new("Nothing matches that search.").color(p.muted));
            }
            for entry in found {
                self.bookmark_row(ui, entry, &folders, &mut chosen);
            }
        } else {
            for folder in &folders {
                let count = self.bookmarks.iter().filter(|e| e.folder == *folder).count();
                egui::CollapsingHeader::new(egui::RichText::new(format!("{folder}  ({count})")).color(p.text)).id_salt(("folder", folder)).show(ui, |ui| {
                    for entry in self.bookmarks.iter().filter(|e| e.folder == *folder) {
                        self.bookmark_row(ui, entry, &folders, &mut chosen);
                    }
                });
            }
            for entry in self.bookmarks.iter().filter(|e| e.folder.is_empty()) {
                self.bookmark_row(ui, entry, &folders, &mut chosen);
            }
        }
        ui.add_space(8.0);
        let manage = link(ui, "Manage bookmarks and folders");
        match chosen {
            Some((url, BookmarkAction::Open)) if crate::allowed(&url) => self.go_to(url),
            Some((url, BookmarkAction::NewTab)) if crate::allowed(&url) => self.open_tab(frame, &url),
            Some((url, BookmarkAction::Move(folder))) => self.move_bookmarks(&HashSet::from([url]), &folder),
            Some((url, BookmarkAction::Delete)) => self.delete_bookmarks(&HashSet::from([url])),
            Some((url, BookmarkAction::Rename(title))) => self.renaming = Some((crate::Rename::Bookmark(url), title)),
            _ => {}
        }
        if manage {
            self.open_page(Module::Bookmarks);
        }
    }

    fn history_body(&mut self, ui: &mut Ui) {
        let p = palette();
        if ui.add(egui::TextEdit::singleline(&mut self.history_query).hint_text("Search history").desired_width(f32::INFINITY)).changed() {
            self.history_view_stale = true;
        }
        if self.history_view_stale {
            self.history_view_stale = false;
            let words: Vec<String> = self.history_query.to_lowercase().split_whitespace().map(str::to_string).collect();
            self.history_matches = (0..self.history.visits.len()).rev().filter(|&i| History::matches(&self.history.visits[i], &words)).collect();
        }
        ui.add_space(6.0);
        if self.history_matches.is_empty() {
            ui.label(egui::RichText::new(if self.history.visits.is_empty() { "Pages you visit show up here." } else { "Nothing matches that search." }).color(p.muted));
        }
        let now = crate::downloads::now();
        let mut open = None;
        for &index in self.history_matches.iter().take(60) {
            let visit = &self.history.visits[index];
            let name = if visit.title.is_empty() { visit.url.as_str() } else { visit.title.as_str() };
            let row = ui.add(egui::Button::new(egui::RichText::new(name).size(13.5).color(p.text)).frame(false).truncate());
            let row = row.on_hover_text(format!("{}\n{}", visit.url, crate::history::ago(visit.last, now)));
            if row.clicked() {
                open = Some(visit.url.clone());
            }
        }
        ui.add_space(8.0);
        let all = link(ui, "All history");
        if let Some(url) = open.filter(|url| crate::allowed(url)) {
            self.go_to(url);
        }
        if all {
            self.open_page(Module::History);
        }
    }

    fn groups_body(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let p = palette();
        let (mut select, mut action, mut group_current) = (None, None, false);
        if self.groups.is_empty() {
            ui.label(egui::RichText::new("No tab groups yet. Right-click a tab and choose Add to new group, or start one with the tab you're on.").color(p.muted));
        }
        for index in 0..self.groups.len() {
            let id = self.groups[index].id;
            let fill = groups::color(&self.groups[index]);
            let count = self.tabs.iter().filter(|t| t.group == Some(id)).count();
            egui::Frame::new().fill(p.field).corner_radius(settings::radius() + 2).inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 6.0, fill);
                    let placeholder = groups::label(&self.groups[index]);
                    let name = egui::TextEdit::singleline(&mut self.groups[index].name).hint_text(placeholder).char_limit(40).desired_width(150.0);
                    if ui.add(name).changed() {
                        self.session_dirty = true;
                    }
                    ui.label(egui::RichText::new(format!("{count} tabs")).size(12.0).color(p.muted));
                });
                ui.horizontal_wrapped(|ui| {
                    let collapsed = self.groups[index].collapsed;
                    if ui.small_button(if collapsed { "Expand" } else { "Collapse" }).clicked() {
                        action = Some((id, groups::GroupAction::Toggle));
                    }
                    if ui.small_button("Ungroup").clicked() {
                        action = Some((id, groups::GroupAction::Ungroup));
                    }
                    if ui.small_button("Close group").clicked() {
                        action = Some((id, groups::GroupAction::Close));
                    }
                });
                for (tab_index, tab) in self.tabs.iter().enumerate().filter(|(_, t)| t.group == Some(id)) {
                    let title = if tab.title.is_empty() { tab.url.as_str() } else { tab.title.as_str() };
                    if ui.selectable_label(tab_index == self.active, title).clicked() {
                        select = Some(tab_index);
                    }
                }
            });
            ui.add_space(8.0);
        }
        if self.tabs.get(self.active).is_some_and(|t| t.group.is_none()) {
            group_current = ui.button("Group the tab you're on").clicked();
        }
        if let Some((id, chosen)) = action {
            let ctx = ui.ctx().clone();
            self.run_group_action(id, chosen, &ctx, frame);
        } else if let Some(index) = select {
            self.select(index, frame);
        } else if group_current {
            self.run_tab_action(self.active, groups::TabAction::NewGroup);
        }
    }

    fn quick_settings(&mut self, ui: &mut Ui) {
        let p = palette();
        let mut chosen = self.settings;
        let heading = |ui: &mut Ui, text: &str| {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(text).size(13.0).strong().color(p.text));
        };
        heading(ui, "Theme");
        ui.horizontal_wrapped(|ui| {
            for (index, (name, base)) in BASES.iter().enumerate() {
                if crate::swatch(ui, base.bg, name, chosen.base == index).clicked() {
                    chosen.base = index;
                }
            }
        });
        heading(ui, "Accent");
        ui.horizontal_wrapped(|ui| {
            for (name, color) in ACCENTS {
                if crate::swatch(ui, Color32::from_rgb(color[0], color[1], color[2]), name, chosen.accent == color).clicked() {
                    chosen.accent = color;
                }
            }
            ui.color_edit_button_srgb(&mut chosen.accent).on_hover_text("Custom accent color");
        });
        ui.horizontal(|ui| {
            let mut gradient = chosen.gradient.is_some();
            if ui.checkbox(&mut gradient, "Gradient into").changed() {
                chosen.gradient = gradient.then_some(chosen.gradient.unwrap_or([139, 92, 246]));
            }
            if let Some(color) = chosen.gradient.as_mut() {
                ui.color_edit_button_srgb(color).on_hover_text("Gradient end color");
            }
        });
        heading(ui, "Toolbar density");
        ui.horizontal(|ui| {
            for (index, (name, _)) in DENSITIES.iter().enumerate() {
                ui.selectable_value(&mut chosen.density, index as u8, *name);
            }
        });
        heading(ui, "Corners");
        ui.add(egui::Slider::new(&mut chosen.radius, 0..=16).text("roundness"));
        heading(ui, "Floating panels");
        ui.add(egui::Slider::new(&mut chosen.panel_opacity, 50..=100).suffix("%").text("solid"));
        ui.checkbox(&mut chosen.panel_blur, "Blur what's behind");
        ui.add_space(10.0);
        let all = link(ui, "All settings");
        let extensions = link(ui, "Manage extensions");
        let ctx = ui.ctx().clone();
        self.commit_settings(chosen, &ctx);
        if all {
            self.open_page(Module::Settings);
        } else if extensions {
            self.toggle_module(Module::Extensions);
        }
    }

    pub(crate) fn refresh_extensions(&self) {
        let Some(view) = self.view() else { return };
        let (rows, ctx, root) = (self.extension_rows.clone(), self.bus.ctx.clone(), self.extensions.clone());
        let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |result, list| {
            let mut found = Vec::new();
            let mut ids = Vec::new();
            if let (true, Some(list)) = (result.is_ok(), list) {
                let mut count = 0;
                unsafe {
                    let _ = list.Count(&mut count);
                    for extension in (0..count).filter_map(|i| list.GetValueAtIndex(i).ok()) {
                        let (mut id, mut name, mut enabled) = (PWSTR::null(), PWSTR::null(), windows::core::BOOL(0));
                        let _ = extension.Id(&mut id);
                        let _ = extension.Name(&mut name);
                        let _ = extension.IsEnabled(&mut enabled);
                        let (name, id) = (take_pwstr(name), take_pwstr(id));
                        ids.push(id.clone());
                        // The engine's own parts (PDF viewer, clipboard) would break if removed.
                        // shortcut: recognised by name, an engine flag for built-ins would be exact.
                        if !name.starts_with("Microsoft ") {
                            let (popup, options) = crate::extensions::pages(&root, &id);
                            found.push(ExtensionRow { id, name, enabled: enabled.as_bool(), extension, popup, options });
                        }
                    }
                }
            }
            found.sort_by_key(|row| row.name.to_lowercase());
            crate::extensions::set_installed(ids);
            *rows.borrow_mut() = found;
            ctx.request_repaint();
            Ok(())
        }));
        let _ = profile(view).and_then(|p| unsafe { p.GetBrowserExtensions(&handler) });
    }

    fn extensions_body(&mut self, ui: &mut Ui) {
        let p = palette();
        let (mut toggled, mut removed, mut open) = (None, None, None);
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!self.extension_busy, egui::Button::new("Get extensions")).on_hover_text("Opens the Chrome Web Store. On an extension's page, choose Add to Ferrite.").clicked() {
                open = Some(Err("https://chromewebstore.google.com/category/extensions".to_string()));
            }
            if ui.add_enabled(!self.extension_busy, egui::Button::new("Install .crx file")).clicked() {
                open = Some(Ok(1));
            }
            if ui.add_enabled(!self.extension_busy, egui::Button::new("Load unpacked")).on_hover_text("For extensions you're developing").clicked() {
                open = Some(Ok(2));
            }
        });
        if self.extension_busy {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(p.accent));
                ui.label(egui::RichText::new("Adding the extension...").color(p.muted));
            });
        } else if let Some(status) = &self.extension_status {
            ui.label(egui::RichText::new(status).size(12.5).color(p.muted));
        }
        ui.add_space(8.0);
        if self.extension_rows.borrow().is_empty() {
            ui.label(egui::RichText::new("No extensions are installed yet. Proton Pass is added with the key button in the toolbar.").color(p.muted));
        }
        for (index, row) in self.extension_rows.borrow().iter().enumerate() {
            let blocker = row.name.contains("uBlock Origin Lite");
            egui::Frame::new().fill(p.field).corner_radius(settings::radius() + 2).inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width((ui.available_width() - 120.0).max(100.0));
                        ui.add(egui::Label::new(egui::RichText::new(&row.name).size(14.0).color(p.text)).truncate());
                        let note = if blocker {
                            "Turns on and off with the ad blocker in Privacy settings."
                        } else if row.id == PROTON_PASS.id {
                            "Password manager"
                        } else {
                            "Extension"
                        };
                        ui.label(egui::RichText::new(note).size(11.5).color(p.muted));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !blocker && ui.small_button("Remove").clicked() {
                            removed = Some(index);
                        }
                        if let Some(url) = row.options.as_ref().filter(|_| row.enabled)
                            && ui.small_button("Options").clicked()
                        {
                            self.bus.send(crate::Msg::OpenTab(url.clone()));
                        }
                        if let Some(url) = row.popup.as_ref().filter(|_| row.enabled)
                            && ui.small_button("Open").clicked()
                        {
                            self.bus.send(crate::Msg::OpenPopup(url.clone()));
                        }
                        let mut on = row.enabled;
                        if ui.add_enabled(!blocker, egui::Checkbox::new(&mut on, "On")).changed() {
                            toggled = Some((index, on));
                        }
                    });
                });
            });
            ui.add_space(6.0);
        }
        match open {
            Some(Err(url)) => self.bus.send(crate::Msg::OpenTab(url)),
            Some(Ok(1)) => self.install_extension_file(),
            Some(Ok(_)) => self.load_unpacked_extension(),
            None => {}
        }
        let mut ublock_toggled = None;
        if let Some((index, on)) = toggled {
            if let Some(row) = self.extension_rows.borrow_mut().get_mut(index) {
                let handler = BrowserExtensionEnableCompletedHandler::create(Box::new(|_| Ok(())));
                if unsafe { row.extension.Enable(on, &handler) }.is_ok() {
                    row.enabled = on;
                    ublock_toggled = row.name.contains("uBlock Origin Lite").then_some(on);
                }
            }
        }
        if let Some(on) = ublock_toggled {
            self.set_ublock_on(on && self.settings.ad_blocker);
        }
        if let Some(index) = removed {
            let extension = self.extension_rows.borrow().get(index).map(|row| row.extension.clone());
            if let Some(extension) = extension {
                let (rows, bus) = (self.extension_rows.clone(), self.bus.clone());
                let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |_| {
                    rows.borrow_mut().clear();
                    bus.send(crate::Msg::ExtensionsChanged);
                    Ok(())
                }));
                let _ = unsafe { extension.Remove(&handler) };
            }
        }
    }
}

enum BookmarkAction {
    Open,
    NewTab,
    Move(String),
    Delete,
    Rename(String),
}
