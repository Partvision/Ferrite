//! The Bookmarks page: search, tick several, delete them at once, and undo.

use std::collections::HashSet;

use eframe::egui::{self, Color32, Rect, Role, Sense, Ui, Vec2, WidgetInfo, pos2, vec2};

use crate::{Browser, Icon, allowed, history, icon_button, page_column, palette, saved::{self, Entry}};

pub fn name(entry: &Entry) -> &str {
    if entry.title.trim().is_empty() { history::host(&entry.url) } else { entry.title.trim() }
}

pub fn matches(entry: &Entry, words: &[String]) -> bool {
    let haystack = format!("{} {} {}", entry.title, entry.url, entry.folder).to_lowercase();
    words.iter().all(|word| haystack.contains(word))
}

fn move_into(list: &mut [Entry], urls: &HashSet<String>, folder: &str) {
    for entry in list.iter_mut().filter(|e| urls.contains(&e.url)) {
        entry.folder = folder.trim().to_string();
    }
}

/// Removes the bookmarks with these addresses and returns each with its old position, oldest first.
fn remove(list: &mut Vec<Entry>, urls: &HashSet<String>) -> Vec<(usize, Entry)> {
    let mut removed = Vec::new();
    let mut index = 0;
    list.retain(|entry| {
        let keep = !urls.contains(&entry.url);
        if !keep {
            removed.push((index, entry.clone()));
        }
        index += 1;
        keep
    });
    removed
}

fn restore(list: &mut Vec<Entry>, removed: Vec<(usize, Entry)>) {
    for (index, entry) in removed {
        if !list.iter().any(|known| known.url == entry.url) {
            list.insert(index.min(list.len()), entry);
        }
    }
}

/// Bookmarks are saved one per line, so a name must stay on one.
fn clean_title(title: &str) -> String {
    title.replace(['\r', '\n', '\t'], " ").trim().to_string()
}

impl Browser {
    /// Changes the bookmarks file, read fresh so another window's bookmarks are never saved over.
    pub(crate) fn move_bookmarks(&mut self, urls: &HashSet<String>, folder: &str) {
        self.edit_bookmarks(|list| move_into(list, urls, folder));
    }

    fn edit_bookmarks(&mut self, edit: impl FnOnce(&mut Vec<Entry>)) {
        if self.shot.is_some() {
            return;
        }
        let path = self.data.join("Bookmarks.txt");
        let Ok(mut list) = saved::read(&path) else { return };
        edit(&mut list);
        if saved::write(&path, &list).is_ok() {
            self.bookmarks = list;
        }
    }

    /// Gives a bookmark a new name; an empty name shows the site's address again.
    pub(crate) fn rename_bookmark(&mut self, url: &str, title: &str) {
        let title = clean_title(title);
        self.edit_bookmarks(|list| list.iter_mut().filter(|e| e.url == url).for_each(|e| e.title.clone_from(&title)));
    }

    pub(crate) fn delete_bookmarks(&mut self, urls: &HashSet<String>) {
        let mut removed = Vec::new();
        self.edit_bookmarks(|list| removed = remove(list, urls));
        if !removed.is_empty() {
            self.bookmark_undo = removed;
        }
        self.bookmark_selected.retain(|url| !urls.contains(url));
    }

    fn undo_delete(&mut self) {
        let removed = std::mem::take(&mut self.bookmark_undo);
        self.edit_bookmarks(|list| restore(list, removed));
    }

    pub(crate) fn bookmarks_page(&mut self, ui: &mut Ui) {
        let p = palette();
        let mut column = page_column(ui, 760.0);
        let ui = &mut column;
        let known: HashSet<&str> = self.bookmarks.iter().map(|b| b.url.as_str()).collect();
        self.bookmark_selected.retain(|url| known.contains(url.as_str()));
        let chosen = self.bookmark_selected.len();
        let (mut done, mut delete_chosen, mut undo, mut layout, mut move_to) = (false, false, false, None, None);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Bookmarks").size(24.0).strong().color(p.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                done = ui.button("Done").clicked();
                layout = crate::modules::layout_switch(ui, crate::modules::Module::Bookmarks, crate::modules::Layout::Page);
                let label = if chosen == 0 { "Delete selected".to_string() } else { format!("Delete {chosen} selected") };
                delete_chosen = ui.add_enabled(chosen > 0, egui::Button::new(label)).clicked();
            });
        });
        let mut folders: Vec<String> = Vec::new();
        for entry in &self.bookmarks {
            if !entry.folder.is_empty() && !folders.contains(&entry.folder) {
                folders.push(entry.folder.clone());
            }
        }
        if chosen > 0 {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(format!("Move {chosen} to")).color(p.muted));
                for folder in &folders {
                    if ui.small_button(folder).clicked() {
                        move_to = Some(folder.clone());
                    }
                }
                if ui.small_button("No folder").clicked() {
                    move_to = Some(String::new());
                }
                ui.add(egui::TextEdit::singleline(&mut self.new_folder).hint_text("New folder").desired_width(130.0));
                if ui.add_enabled(!self.new_folder.trim().is_empty(), egui::Button::new("Move").small()).clicked() {
                    move_to = Some(self.new_folder.trim().to_string());
                }
            });
        }
        ui.add_space(10.0);
        ui.add(egui::TextEdit::singleline(&mut self.bookmark_query).hint_text("Search bookmarks").desired_width(f32::INFINITY));
        let words: Vec<String> = self.bookmark_query.to_lowercase().split_whitespace().map(str::to_string).collect();
        let shown: Vec<usize> = (0..self.bookmarks.len()).filter(|&i| matches(&self.bookmarks[i], &words)).collect();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let mut all = !shown.is_empty() && shown.iter().all(|&i| self.bookmark_selected.contains(&self.bookmarks[i].url));
            if ui.add_enabled(!shown.is_empty(), egui::Checkbox::new(&mut all, "Select all")).changed() {
                for &index in &shown {
                    let url = self.bookmarks[index].url.clone();
                    if all {
                        self.bookmark_selected.insert(url);
                    } else {
                        self.bookmark_selected.remove(&url);
                    }
                }
            }
            if !self.bookmark_undo.is_empty() {
                ui.add_space(12.0);
                let count = self.bookmark_undo.len();
                ui.label(egui::RichText::new(format!("Deleted {count} bookmark{}.", if count == 1 { "" } else { "s" })).color(p.muted));
                undo = ui.button("Undo").clicked();
            }
        });
        ui.add_space(6.0);
        if shown.is_empty() {
            let text = if self.bookmarks.is_empty() { "Pages you bookmark with the star show up here." } else { "Nothing matches that search." };
            ui.label(egui::RichText::new(text).color(p.muted));
        }
        let (mut open, mut delete_one, mut toggled, mut rename) = (None, None, None, None);
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 44.0, shown.len(), |ui, rows| {
            let width = ui.available_width();
            for slot in rows {
                let entry = &self.bookmarks[shown[slot]];
                let title = name(entry);
                let (rect, response) = ui.allocate_exact_size(vec2(width, 44.0), Sense::click());
                response.widget_info(|| WidgetInfo::labeled(Role::Link, true, format!("Open {title}, {}", entry.url)));
                let mut checked = self.bookmark_selected.contains(&entry.url);
                if checked {
                    ui.painter().rect_filled(rect, 6, p.accent.gamma_multiply(0.14));
                } else if response.hovered() {
                    ui.painter().rect_filled(rect, 6, p.hover);
                }
                if response.clicked() {
                    open = Some(entry.url.clone());
                }
                let check = ui.put(Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(22.0)), egui::Checkbox::without_text(&mut checked));
                check.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, checked, format!("Select {title}")));
                if check.changed() {
                    toggled = Some((entry.url.clone(), checked));
                }
                let (texture, tint) = match self.icon(&entry.url) {
                    Some(icon) => (icon, Color32::WHITE),
                    None => (&self.placeholder, p.muted),
                };
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter().image(texture.id(), Rect::from_center_size(pos2(rect.left() + 48.0, rect.center().y), Vec2::splat(16.0)), uv, tint);
                let text_rect = Rect::from_min_max(pos2(rect.left() + 64.0, rect.top()), pos2(rect.right() - 110.0, rect.bottom()));
                let painter = ui.painter().with_clip_rect(text_rect.intersect(ui.clip_rect()));
                painter.text(text_rect.left_top() + vec2(0.0, 5.0), egui::Align2::LEFT_TOP, title, egui::FontId::proportional(14.0), p.text);
                let place = if entry.folder.is_empty() { entry.url.clone() } else { format!("{}  ·  {}", entry.folder, entry.url) };
                painter.text(text_rect.left_bottom() - vec2(0.0, 5.0), egui::Align2::LEFT_BOTTOM, place, egui::FontId::proportional(11.5), p.muted);
                let delete = Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), Vec2::splat(24.0));
                if icon_button(ui, delete, Icon::CloseWindow, &format!("Delete bookmark {title} {slot}"), true).clicked() {
                    delete_one = Some(entry.url.clone());
                }
                let rename_at = Rect::from_center_size(pos2(rect.right() - 68.0, rect.center().y), vec2(64.0, 24.0));
                let button = ui.put(rename_at, egui::Button::new("Rename").small());
                button.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Rename bookmark {title}")));
                if button.clicked() {
                    rename = Some((entry.url.clone(), entry.title.clone()));
                }
            }
        });
        if let Some((url, on)) = toggled {
            if on {
                self.bookmark_selected.insert(url);
            } else {
                self.bookmark_selected.remove(&url);
            }
        }
        if let Some((url, title)) = rename {
            self.renaming = Some((crate::Rename::Bookmark(url), title));
        }
        if let Some(folder) = move_to {
            let urls = self.bookmark_selected.clone();
            self.move_bookmarks(&urls, &folder);
            self.new_folder.clear();
        } else if let Some(url) = delete_one {
            self.delete_bookmarks(&HashSet::from([url]));
        } else if delete_chosen {
            let urls = self.bookmark_selected.clone();
            self.delete_bookmarks(&urls);
        } else if undo {
            self.undo_delete();
        } else if let Some(url) = open.filter(|url| allowed(url)) {
            self.go_to(url);
        }
        if let Some(layout) = layout {
            self.set_layout(crate::modules::Module::Bookmarks, layout);
        } else if done {
            self.close_page();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(url: &str) -> Entry {
        Entry::new(url, "")
    }

    #[test]
    fn bulk_delete_can_be_undone_in_place() {
        let original = vec![entry("https://a.example/"), entry("https://b.example/"), entry("https://c.example/"), entry("https://d.example/")];
        let mut list = original.clone();
        let removed = remove(&mut list, &HashSet::from(["https://b.example/".to_string(), "https://d.example/".to_string()]));
        assert_eq!(list, [entry("https://a.example/"), entry("https://c.example/")]);
        assert_eq!(removed.len(), 2);
        restore(&mut list, removed);
        assert_eq!(list, original);
    }

    #[test]
    fn several_bookmarks_move_into_a_folder_together() {
        let mut list = vec![entry("https://a.example/"), entry("https://b.example/"), entry("https://c.example/")];
        move_into(&mut list, &HashSet::from(["https://a.example/".to_string(), "https://c.example/".to_string()]), "  Recipes ");
        assert_eq!(list.iter().map(|e| e.folder.as_str()).collect::<Vec<_>>(), ["Recipes", "", "Recipes"]);
        assert!(matches(&list[0], &["recipes".into()]), "search finds the folder name");
        move_into(&mut list, &HashSet::from(["https://a.example/".to_string()]), "");
        assert_eq!(list[0].folder, "");
    }

    #[test]
    fn renamed_bookmarks_keep_one_line() {
        assert_eq!(clean_title(" New\nname\t "), "New name");
        assert_eq!(name(&Entry::new("https://a.example/", clean_title("  "))), "a.example");
    }

    #[test]
    fn untitled_bookmarks_show_their_site_and_search_finds_both() {
        assert_eq!(name(&entry("https://www.example.com/page")), "example.com");
        let titled = Entry::new("https://a.example/", "  Recipes ");
        assert_eq!(name(&titled), "Recipes");
        assert!(matches(&titled, &["recipes".into(), "a.example".into()]));
        assert!(!matches(&titled, &["news".into()]));
    }
}
