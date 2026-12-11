//! The Settings page: a list of sections on the left, each with its own cards.

use eframe::egui::{
    self, Align, Color32, FontId, Layout, Pos2, Rect, Response, RichText, Role, Sense, Stroke, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};

use crate::{
    Browser, Icon, Msg, PassState, apply_theme, base_folder, history, importer, install, media,
    modules::{LAYOUTS, Layout as ToolLayout, MODULES, Module, layout_switch},
    paint_icon, profile_name, profiles,
    settings::{
        ACCENTS, BASES, DENSITIES, HISTORY_CHOICES, PERMISSION_CHOICES, PERMISSIONS, Palette, SEARCH_ENGINES, Settings, WIDGETS, ZOOMS, palette, tool_name,
    },
    update,
};

#[derive(Clone, Copy, PartialEq)]
pub enum SettingsTab {
    Appearance,
    Search,
    Privacy,
    Speed,
    Media,
    Profiles,
    Import,
    General,
}

const SECTIONS: [(SettingsTab, &str, &str); 8] = [
    (SettingsTab::Appearance, "Appearance", "Make Ferrite look the way you like."),
    (SettingsTab::Search, "Search", "Choose what the address bar and start page search with."),
    (SettingsTab::Privacy, "Privacy", "Control ad blocking and how long history is kept."),
    (SettingsTab::Speed, "Performance", "Graphics, scrolling, and trading convenience for memory."),
    (SettingsTab::Media, "Sound and sites", "Your microphone and speakers, and what sites may use."),
    (SettingsTab::Profiles, "Profiles", "Separate tabs, bookmarks and logins for each person or use."),
    (SettingsTab::Import, "Import", "Bring your bookmarks, history and passwords with you."),
    (SettingsTab::General, "General", "Updates, downloads, default browser and app details."),
];

#[derive(Clone, Copy)]
enum BadgeShape {
    Circle,
    Shield,
    Hexagon,
    Leaf,
    Squircle,
    Octagon,
    Diamond,
}

// Original badges, in the same order as SEARCH_ENGINES. No company's logo is copied or fetched.
const ENGINE_BADGES: [(Color32, BadgeShape, &str, &str); 7] = [
    (Color32::from_rgb(222, 88, 51), BadgeShape::Circle, "D", "Privacy focused"),
    (Color32::from_rgb(240, 74, 35), BadgeShape::Shield, "B", "Independent index"),
    (Color32::from_rgb(74, 101, 229), BadgeShape::Hexagon, "S", "Private Google results"),
    (Color32::from_rgb(46, 160, 96), BadgeShape::Leaf, "E", "Funds tree planting"),
    (Color32::from_rgb(247, 178, 40), BadgeShape::Squircle, "K", "Paid, without ads"),
    (Color32::from_rgb(66, 133, 244), BadgeShape::Octagon, "G", "Largest index"),
    (Color32::from_rgb(0, 137, 123), BadgeShape::Diamond, "B", "From Microsoft"),
];

#[derive(Default)]
struct Actions {
    done: bool,
    clean_now: bool,
    make_default: bool,
    check_update: bool,
    restart_update: bool,
    choose_wallpaper: bool,
    remove_wallpaper: bool,
    export_theme: bool,
    import_theme: bool,
    layout: Option<ToolLayout>,
    import_file: bool,
    scan: bool,
    pick_folder: bool,
    import_choice: Option<usize>,
    restart: bool,
    weather_city: Option<String>,
    find_weather: bool,
    list_devices: bool,
    devices: Option<media::Devices>,
    profile_text: Option<String>,
    create_profile: bool,
    open_profile: Option<String>,
    delete_profile: Option<String>,
}

fn paint_badge(painter: &egui::Painter, c: Pos2, r: f32, color: Color32, shape: BadgeShape, letter: &str) {
    let ring = |sides: usize, turn: f32| -> Vec<Pos2> {
        (0..sides)
            .map(|i| {
                let a = turn + i as f32 / sides as f32 * std::f32::consts::TAU;
                c + r * vec2(a.cos(), a.sin())
            })
            .collect()
    };
    let scaled = |points: &[(f32, f32)]| -> Vec<Pos2> { points.iter().map(|&(x, y)| c + r * vec2(x, y)).collect() };
    let fill = |points: Vec<Pos2>| {
        painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    };
    match shape {
        BadgeShape::Circle => {
            painter.circle_filled(c, r, color);
        }
        BadgeShape::Squircle => {
            painter.rect_filled(Rect::from_center_size(c, Vec2::splat(r * 1.85)), r * 0.5, color);
        }
        BadgeShape::Hexagon => fill(ring(6, std::f32::consts::FRAC_PI_6)),
        BadgeShape::Octagon => fill(ring(8, std::f32::consts::FRAC_PI_8)),
        BadgeShape::Diamond => fill(ring(4, 0.0).iter().map(|p| c + (*p - c) * 1.12).collect()),
        BadgeShape::Shield => fill(scaled(&[(0.0, -1.05), (0.9, -0.72), (0.9, 0.12), (0.55, 0.68), (0.0, 1.05), (-0.55, 0.68), (-0.9, 0.12), (-0.9, -0.72)])),
        BadgeShape::Leaf => fill(scaled(&[(0.92, -0.92), (0.98, 0.0), (0.72, 0.58), (0.2, 0.92), (-0.4, 0.86), (-0.82, 0.48), (-0.95, -0.08), (-0.68, -0.6), (-0.1, -0.88)])),
    }
    let ink = if color.r() as u32 + color.g() as u32 > 400 { Color32::from_rgb(40, 30, 10) } else { Color32::WHITE };
    painter.text(c, egui::Align2::CENTER_CENTER, letter, FontId::proportional(r * 1.08), ink);
}

fn browser_badge(painter: &egui::Painter, c: Pos2, r: f32, name: &str) {
    let hue = name.bytes().fold(7u32, |hash, byte| hash.wrapping_mul(31).wrapping_add(u32::from(byte))) % 360;
    let color: Color32 = egui::epaint::Hsva::new(hue as f32 / 360.0, 0.55, 0.72, 1.0).into();
    let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    paint_badge(painter, c, r, color, BadgeShape::Squircle, &letter);
}

fn section_icon(painter: &egui::Painter, c: Pos2, tab: SettingsTab, stroke: Stroke) {
    let line = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(points.iter().map(|&(x, y)| c + vec2(x, y)).collect(), stroke));
    };
    match tab {
        SettingsTab::Appearance => {
            painter.circle_stroke(c, 7.0, stroke);
            let half = (0..=16).map(|i| {
                let a = (-90.0 + i as f32 * 11.25_f32).to_radians();
                c + 7.0 * vec2(a.cos(), a.sin())
            });
            painter.add(egui::Shape::convex_polygon(half.collect(), stroke.color, Stroke::NONE));
        }
        SettingsTab::Search => {
            painter.circle_stroke(c + vec2(-1.5, -1.5), 5.2, stroke);
            line(&[(2.4, 2.4), (7.0, 7.0)]);
        }
        SettingsTab::Privacy => line(&[(0.0, -8.0), (6.5, -5.5), (6.5, 0.5), (3.5, 5.0), (0.0, 8.0), (-3.5, 5.0), (-6.5, 0.5), (-6.5, -5.5), (0.0, -8.0)]),
        SettingsTab::Speed => line(&[(2.0, -8.0), (-5.0, 1.0), (0.0, 1.0), (-2.0, 8.0), (5.0, -1.0), (0.0, -1.0), (2.0, -8.0)]),
        SettingsTab::Media => {
            painter.rect_stroke(Rect::from_center_size(c + vec2(0.0, -2.5), vec2(6.0, 10.0)), 3.0, stroke, egui::StrokeKind::Middle);
            line(&[(-5.0, 0.0), (-5.0, 1.5), (-2.5, 4.5), (2.5, 4.5), (5.0, 1.5), (5.0, 0.0)]);
            line(&[(0.0, 4.5), (0.0, 8.0)]);
        }
        SettingsTab::Profiles => {
            painter.circle_stroke(c + vec2(0.0, -3.5), 3.5, stroke);
            line(&[(-6.5, 8.0), (-6.0, 4.5), (-3.0, 2.0), (3.0, 2.0), (6.0, 4.5), (6.5, 8.0)]);
        }
        SettingsTab::Import => paint_icon(painter, c, Icon::Download, stroke),
        SettingsTab::General => paint_icon(painter, c, Icon::Gear, stroke),
    }
}

fn hint(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(12.5).color(palette().muted)).wrap());
}

fn card(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    let p = palette();
    egui::Frame::new().fill(p.bar).stroke(Stroke::new(1.0, p.hover)).corner_radius(12).inner_margin(18).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !title.is_empty() {
            ui.label(RichText::new(title).size(15.0).strong().color(p.text));
            ui.add_space(10.0);
        }
        body(ui);
    });
    ui.add_space(14.0);
}

fn option_row(ui: &mut Ui, title: &str, detail: &str, control_width: f32, control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - control_width - 12.0).max(120.0);
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.label(RichText::new(title).size(14.0).color(palette().text));
            hint(ui, detail);
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

fn toggle(ui: &mut Ui, on: &mut bool, label: &str) {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(vec2(42.0, 24.0), Sense::click());
    if response.clicked() {
        *on = !*on;
    }
    let state = *on;
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, state, label));
    let t = ui.ctx().animate_bool_responsive(response.id, state);
    let track = p.hover.lerp_to_gamma(p.accent, t);
    ui.painter().rect_filled(rect, 12, track);
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 14, Stroke::new(1.5, p.text), egui::StrokeKind::Outside);
    }
    let x = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), t);
    let knob = if state { p.on_accent() } else { p.text };
    ui.painter().circle_filled(pos2(x, rect.center().y), 8.5, knob);
}

/// Lays cells out in as many equal columns as fit.
fn grid(ui: &mut Ui, count: usize, narrowest: f32, gap: f32, mut cell: impl FnMut(&mut Ui, usize, f32)) {
    let room = ui.available_width();
    let columns = (((room + gap) / (narrowest + gap)).floor() as usize).clamp(1, count.max(1));
    let width = (room - gap * (columns - 1) as f32) / columns as f32;
    for start in (0..count).step_by(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for index in start..(start + columns).min(count) {
                cell(ui, index, width);
            }
        });
        ui.add_space(gap);
    }
}

fn tile_frame(ui: &Ui, rect: Rect, response: &Response, selected: bool) {
    let p = palette();
    let stroke = if selected {
        Stroke::new(2.0, p.accent)
    } else if response.hovered() || response.has_focus() {
        Stroke::new(1.5, p.muted)
    } else {
        Stroke::new(1.0, p.hover)
    };
    ui.painter().rect_stroke(rect, 9, stroke, egui::StrokeKind::Inside);
}

fn theme_tile(ui: &mut Ui, width: f32, name: &str, base: &Palette, accent: Color32, selected: bool) -> Response {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 112.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, name));
    let preview = Rect::from_min_size(rect.min, vec2(width, 82.0));
    let painter = ui.painter();
    painter.rect_filled(preview, 9, base.bg);
    let bar = Rect::from_min_size(preview.min + vec2(8.0, 8.0), vec2(width - 16.0, 14.0));
    painter.rect_filled(bar, 5, base.bar);
    painter.circle_filled(bar.left_center() + vec2(8.0, 0.0), 3.0, accent);
    for (row, share) in [0.72, 0.5, 0.62].into_iter().enumerate() {
        let top = preview.top() + 32.0 + row as f32 * 14.0;
        painter.rect_filled(Rect::from_min_size(pos2(preview.left() + 12.0, top), vec2((width - 24.0) * share, 6.0)), 3, if row == 0 { base.text } else { base.muted });
    }
    tile_frame(ui, preview, &response, selected);
    painter.text(pos2(rect.center().x, rect.bottom() - 13.0), egui::Align2::CENTER_CENTER, name, FontId::proportional(13.0), if selected { p.text } else { p.muted });
    response
}

fn layout_tile(ui: &mut Ui, width: f32, name: &str, side: bool, selected: bool) -> Response {
    let p = palette();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 122.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, name));
    let preview = Rect::from_min_size(rect.min, vec2(width, 92.0));
    let painter = ui.painter();
    painter.rect_filled(preview, 9, p.bg);
    let inner = preview.shrink(8.0);
    if side {
        let rail = Rect::from_min_size(inner.min, vec2(inner.width() * 0.3, inner.height()));
        painter.rect_filled(rail, 4, p.hover);
        for row in 0..4 {
            let color = if row == 0 { p.accent } else { p.muted };
            painter.rect_filled(Rect::from_min_size(rail.min + vec2(5.0, 6.0 + row as f32 * 14.0), vec2(rail.width() - 10.0, 7.0)), 3, color);
        }
        painter.rect_filled(Rect::from_min_max(pos2(rail.right() + 6.0, inner.top()), inner.max), 4, p.field);
    } else {
        for column in 0..4 {
            let tab = (inner.width() - 12.0) / 4.0;
            let color = if column == 0 { p.accent } else { p.hover };
            painter.rect_filled(Rect::from_min_size(inner.min + vec2(column as f32 * (tab + 4.0), 0.0), vec2(tab, 12.0)), 3, color);
        }
        painter.rect_filled(Rect::from_min_max(inner.min + vec2(0.0, 18.0), inner.max), 4, p.field);
    }
    tile_frame(ui, preview, &response, selected);
    painter.text(pos2(rect.center().x, rect.bottom() - 13.0), egui::Align2::CENTER_CENTER, name, FontId::proportional(13.0), if selected { p.text } else { p.muted });
    response
}

fn engine_tile(ui: &mut Ui, width: f32, index: usize, selected: bool) -> Response {
    let p = palette();
    let engine = &SEARCH_ENGINES[index];
    let (color, shape, letter, line) = ENGINE_BADGES[index];
    let (rect, response) = ui.allocate_exact_size(vec2(width, 74.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, engine.name));
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 9, p.accent.gamma_multiply(0.12));
    } else if response.hovered() {
        painter.rect_filled(rect, 9, p.hover.gamma_multiply(0.5));
    }
    tile_frame(ui, rect, &response, selected);
    paint_badge(painter, pos2(rect.left() + 34.0, rect.center().y), 18.0, color, shape, letter);
    let text = Rect::from_min_max(pos2(rect.left() + 62.0, rect.top()), pos2(rect.right() - 8.0, rect.bottom()));
    let clipped = painter.with_clip_rect(text);
    clipped.text(text.left_center() - vec2(0.0, 10.0), egui::Align2::LEFT_CENTER, engine.name, FontId::proportional(14.5), p.text);
    clipped.text(text.left_center() + vec2(0.0, 10.0), egui::Align2::LEFT_CENTER, line, FontId::proportional(11.5), p.muted);
    if selected {
        let c = rect.right_top() + vec2(-16.0, 16.0);
        painter.circle_filled(c, 8.0, p.accent);
        let tick = Stroke::new(1.6, p.on_accent());
        painter.line_segment([c + vec2(-3.5, 0.2), c + vec2(-1.0, 2.8)], tick);
        painter.line_segment([c + vec2(-1.0, 2.8), c + vec2(3.8, -2.6)], tick);
    }
    response
}

impl Browser {
    fn appearance_section(&self, ui: &mut Ui, chosen: &mut Settings, actions: &mut Actions) {
        card(ui, "Theme", |ui| {
            let accent = palette().accent;
            grid(ui, BASES.len(), 118.0, 10.0, |ui, index, width| {
                let (name, base) = &BASES[index];
                if theme_tile(ui, width, name, base, accent, chosen.base == index).clicked() {
                    chosen.base = index;
                }
            });
        });
        card(ui, "Accent color", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, color) in ACCENTS {
                    let shade = Color32::from_rgb(color[0], color[1], color[2]);
                    if crate::swatch(ui, shade, name, chosen.accent == color).clicked() {
                        chosen.accent = color;
                    }
                }
                ui.add_space(10.0);
                ui.color_edit_button_srgb(&mut chosen.accent).on_hover_text("Custom accent color");
                hint(ui, "Custom");
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let mut gradient = chosen.gradient.is_some();
                if ui.checkbox(&mut gradient, "Blend it into a second color").changed() {
                    chosen.gradient = gradient.then_some(chosen.gradient.unwrap_or([139, 92, 246]));
                }
                if let Some(color) = chosen.gradient.as_mut() {
                    ui.color_edit_button_srgb(color).on_hover_text("Gradient end color");
                }
            });
            hint(ui, "The gradient shows on the start page, the logo and the marks under open tools.");
        });
        card(ui, "Tab layout", |ui| {
            grid(ui, 2, 170.0, 10.0, |ui, index, width| {
                let side = index == 1;
                let name = if side { "Vertical, in a side panel" } else { "Horizontal, across the top" };
                if layout_tile(ui, width, name, side, chosen.side_tabs == side).clicked() {
                    chosen.side_tabs = side;
                }
            });
        });
        card(ui, "Toolbar and shape", |ui| {
            hint(ui, "Density");
            ui.horizontal(|ui| {
                for (index, (name, _)) in DENSITIES.iter().enumerate() {
                    ui.selectable_value(&mut chosen.density, index as u8, *name);
                }
            });
            ui.add_space(8.0);
            ui.add(egui::Slider::new(&mut chosen.radius, 0..=16).text("Corner roundness"));
            ui.add_space(10.0);
            hint(ui, "Beside Back and in the address bar. Tip: right-click the toolbar to change these quickly.");
            ui.horizontal_wrapped(|ui| {
                for entry in chosen.toolbar.iter_mut().filter(|(tool, _)| tool.fixed()) {
                    ui.checkbox(&mut entry.1, tool_name(entry.0));
                }
            });
            ui.add_space(8.0);
            hint(ui, "At the right of the toolbar. Untick to hide one; Up and Down change the order.");
            let mut swap = None;
            // Only the reorderable buttons are listed; swaps skip over the fixed ones between them.
            let movable: Vec<usize> = (0..chosen.toolbar.len()).filter(|&i| !chosen.toolbar[i].0.fixed()).collect();
            for (place, &index) in movable.iter().enumerate() {
                let (tool, mut shown) = chosen.toolbar[index];
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut shown, tool_name(tool)).changed() {
                        chosen.toolbar[index].1 = shown;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let last = place + 1 == movable.len();
                        let down = ui.add_enabled(!last, egui::Button::new("Down").small());
                        down.widget_info(|| WidgetInfo::labeled(Role::Button, !last, format!("Move {} down", tool_name(tool))));
                        if down.clicked() {
                            swap = Some((index, movable[place + 1]));
                        }
                        let up = ui.add_enabled(place > 0, egui::Button::new("Up").small());
                        up.widget_info(|| WidgetInfo::labeled(Role::Button, place > 0, format!("Move {} up", tool_name(tool))));
                        if up.clicked() {
                            swap = Some((index, movable[place - 1]));
                        }
                    });
                });
            }
            if let Some((a, b)) = swap {
                chosen.toolbar.swap(a, b);
            }
        });
        card(ui, "Tools and panels", |ui| {
            hint(ui, "Choose how each tool opens. Floating panels drop down under the toolbar, like a menu, and close when you go back to the page.");
            ui.add_space(6.0);
            for module in MODULES {
                ui.horizontal(|ui| {
                    ui.add_sized([110.0, 22.0], egui::Label::new(RichText::new(module.title()).color(palette().text)));
                    for (layout, _, name) in LAYOUTS {
                        let option = ui.selectable_label(chosen.layouts[module.index()] == layout, name);
                        option.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen.layouts[module.index()] == layout, format!("{}: {name}", module.title())));
                        if option.clicked() {
                            chosen.layouts[module.index()] = layout;
                        }
                    }
                });
            }
            ui.add_space(8.0);
            ui.add(egui::Slider::new(&mut chosen.panel_opacity, 50..=100).suffix("%").text("Floating panel solidity"));
            ui.checkbox(&mut chosen.panel_blur, "Blur what's behind floating panels");
        });
        card(ui, "Page zoom", |ui| {
            hint(ui, "How large pages are drawn. Applies to every tab.");
            ui.horizontal_wrapped(|ui| {
                for zoom in ZOOMS {
                    ui.selectable_value(&mut chosen.zoom, zoom, format!("{zoom}%"));
                }
            });
        });
        card(ui, "New tab page", |ui| {
            hint(ui, "Show on the new tab page");
            ui.horizontal_wrapped(|ui| {
                for (bit, (_, name)) in WIDGETS.iter().enumerate() {
                    let mut on = chosen.widgets & (1 << bit) != 0;
                    if ui.checkbox(&mut on, *name).changed() {
                        chosen.widgets ^= 1 << bit;
                    }
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                actions.choose_wallpaper = ui.button(if self.settings.wallpaper { "Change wallpaper" } else { "Choose a wallpaper" }).clicked();
                if self.settings.wallpaper {
                    actions.remove_wallpaper = ui.button("Remove wallpaper").clicked();
                }
            });
            hint(ui, "A PNG, JPEG, WebP or GIF picture up to 15 MB. Ferrite keeps its own copy on this PC.");
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(RichText::new("Weather").size(14.0).color(palette().text));
            ui.horizontal(|ui| {
                let mut city = self.weather_city.clone();
                let edit = ui.add(egui::TextEdit::singleline(&mut city).hint_text("Your town or city").desired_width(220.0).char_limit(80));
                if edit.changed() {
                    actions.weather_city = Some(city);
                }
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                actions.find_weather = ui.add_enabled(!self.weather_busy, egui::Button::new("Show weather")).clicked() || enter;
                ui.selectable_value(&mut chosen.fahrenheit, false, "\u{b0}C");
                ui.selectable_value(&mut chosen.fahrenheit, true, "\u{b0}F");
            });
            hint(ui, "Forecasts come from Open-Meteo. Only the place's map position is sent, every half hour while the widget is on. Clear the box to remove it.");
            if let Some(status) = &self.weather_status {
                hint(ui, status);
            }
        });
        card(ui, "Theme files", |ui| {
            hint(ui, "Save your look to a file, or load one someone shared. Only the look travels: privacy and search choices stay yours.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                actions.export_theme = ui.button("Export theme").clicked();
                actions.import_theme = ui.button("Import theme").clicked();
            });
            if let Some(status) = &self.look_status {
                hint(ui, status);
            }
        });
    }

    fn search_section(&self, ui: &mut Ui, chosen: &mut Settings) {
        card(ui, "Search engine", |ui| {
            grid(ui, SEARCH_ENGINES.len(), 200.0, 10.0, |ui, index, width| {
                if engine_tile(ui, width, index, chosen.search == index).clicked() {
                    chosen.search = index;
                }
            });
            hint(ui, &format!("Searches go straight to {}. Ferrite doesn't see or store them apart from your history.", history::host(SEARCH_ENGINES[chosen.search].action)));
        });
    }

    fn privacy_section(&self, ui: &mut Ui, chosen: &mut Settings, actions: &mut Actions) {
        let p = palette();
        card(ui, "Ad blocker", |ui| {
            option_row(ui, "Block ads and trackers", "Reload a page after changing this.", 46.0, |ui| toggle(ui, &mut chosen.ad_blocker, "Block ads and trackers"));
            if chosen.ad_blocker {
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                if self.ublock_on {
                    hint(ui, "uBlock Origin Lite blocks ads and trackers inside the engine, so pages load without waiting on Ferrite. The engine's strict tracking prevention is on too.");
                } else {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(self.ads_blocked.get().to_string()).size(26.0).strong().color(p.accent));
                        ui.label(RichText::new("requests blocked since Ferrite opened").size(13.0).color(p.muted));
                    });
                    ui.add_space(4.0);
                    hint(ui, &match &self.filter_status {
                        None => "Getting the full filter lists. The starter list is protecting you until then.".to_string(),
                        Some(Ok(())) => "Strict filtering with EasyList, EasyPrivacy and uBlock lists, refreshed weekly, until uBlock Origin Lite is ready.".to_string(),
                        Some(Err(e)) => format!("Using the starter list because {e}."),
                    });
                }
                hint(ui, &match &self.ublock_status {
                    None => "Setting up uBlock Origin Lite for ads that sites serve themselves.".to_string(),
                    Some(Ok(())) => "uBlock Origin Lite is removing ads that sites serve themselves.".to_string(),
                    Some(Err(e)) => format!("uBlock Origin Lite could not start: {e}."),
                });
            }
        });
        card(ui, "Automatic history cleanup", |ui| {
            hint(ui, "Keep history for");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (days, name) in HISTORY_CHOICES {
                    ui.selectable_value(&mut chosen.history_days, days, name);
                }
            });
            ui.add_space(6.0);
            hint(ui, "Removes browsing and download history only. Logins, passwords, bookmarks and open tabs stay.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                actions.clean_now = ui.add_enabled(chosen.history_days.is_some(), egui::Button::new("Clean now")).clicked();
                match self.history_cleaned {
                    Some(true) => hint(ui, "Cleaned."),
                    Some(false) => hint(ui, "The cleanup failed. Ferrite will try again at the next start."),
                    None => {}
                }
            });
        });
    }

    /// Offers a restart when a choice only takes effect once the engine starts again.
    fn restart_card(&self, ui: &mut Ui, chosen: &Settings, actions: &mut Actions) {
        if chosen.engine_args() != self.engine_flags && self.shot.is_none() {
            card(ui, "", |ui| {
                ui.horizontal(|ui| {
                    hint(ui, "Restart Ferrite to apply your changes. Your tabs come back.");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        actions.restart = ui.add(egui::Button::new(RichText::new("Restart now").color(palette().on_accent())).fill(palette().accent)).clicked();
                    });
                });
            });
        }
    }

    fn speed_section(&self, ui: &mut Ui, chosen: &mut Settings, actions: &mut Actions) {
        self.restart_card(ui, chosen, actions);
        card(ui, "Graphics", |ui| {
            option_row(ui, "Use hardware acceleration when available", "Lets your graphics card draw pages and video. Turn off if pages flicker, go black or crash. Needs a restart.", 46.0, |ui| {
                toggle(ui, &mut chosen.hardware_accel, "Use hardware acceleration when available");
            });
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(10.0);
            option_row(ui, "Smooth scrolling", "Animates scrolling with the mouse wheel and keys. Needs a restart.", 46.0, |ui| {
                toggle(ui, &mut chosen.smooth_scroll, "Smooth scrolling");
            });
        });
        card(ui, "Memory", |ui| {
            option_row(ui, "Put background tabs to sleep after a minute", "Saves memory and battery. Tabs playing sound stay awake, and sleeping tabs keep their place.", 46.0, |ui| {
                toggle(ui, &mut chosen.sleep_tabs, "Put background tabs to sleep after a minute");
            });
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(10.0);
            option_row(ui, "Pre-load pages when you point at a link", "Opens links faster, but the site sees a visit to pages you only pointed at. Same-site links only.", 46.0, |ui| {
                toggle(ui, &mut chosen.preload, "Pre-load pages when you point at a link");
            });
        });
    }

    fn media_section(&self, ui: &mut Ui, chosen: &mut Settings, actions: &mut Actions) {
        if !self.devices_listed {
            actions.list_devices = true;
        }
        self.restart_card(ui, chosen, actions);
        let mut devices = self.media_devices.clone();
        let picker = |ui: &mut Ui, id: &str, current: &mut String, names: &[String]| {
            let shown = if current.is_empty() { "Windows default".to_string() } else { current.clone() };
            egui::ComboBox::from_id_salt(id).width(320.0).selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(current, String::new(), "Windows default");
                for name in names {
                    ui.selectable_value(current, name.clone(), name);
                }
                // A chosen device that's unplugged stays chosen, so it works again once it's back.
                if !current.is_empty() && !names.contains(current) {
                    ui.label(RichText::new(format!("{current} (not connected)")).color(palette().muted));
                }
            });
        };
        card(ui, "Microphone", |ui| {
            picker(ui, "microphone", &mut devices.microphone, &self.microphones);
            ui.add_space(10.0);
            option_row(ui, "Echo cancellation", "Stops others hearing themselves through your speakers.", 46.0, |ui| toggle(ui, &mut chosen.echo_cancel, "Echo cancellation"));
            ui.add_space(8.0);
            option_row(ui, "Noise suppression", "Filters out fans, typing and other steady background noise.", 46.0, |ui| toggle(ui, &mut chosen.noise_suppress, "Noise suppression"));
            ui.add_space(8.0);
            option_row(ui, "Automatic volume", "Evens out how loud you sound. Turn off for music or a studio microphone.", 46.0, |ui| toggle(ui, &mut chosen.auto_gain, "Automatic volume"));
        });
        card(ui, "Speakers", |ui| {
            picker(ui, "speaker", &mut devices.speaker, &self.speakers);
            ui.add_space(6.0);
            hint(ui, "Where sites play audio and video. Some sites choose their own device.");
        });
        ui.horizontal(|ui| {
            hint(ui, "Device choices apply to pages opened or reloaded after the change.");
            if ui.small_button("Refresh devices").clicked() {
                actions.list_devices = true;
            }
        });
        ui.add_space(12.0);
        if devices != self.media_devices {
            actions.devices = Some(devices);
        }
        card(ui, "Site permissions", |ui| {
            hint(ui, "What happens when a site asks to use these. Ask shows a prompt each time.");
            ui.add_space(6.0);
            for (index, (_, name)) in PERMISSIONS.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized([120.0, 22.0], egui::Label::new(RichText::new(*name).color(palette().text)));
                    for (choice, label) in PERMISSION_CHOICES.iter().enumerate() {
                        let option = ui.selectable_label(usize::from(chosen.permissions[index]) == choice, *label);
                        option.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, usize::from(chosen.permissions[index]) == choice, format!("{name}: {label}")));
                        if option.clicked() {
                            chosen.permissions[index] = choice as u8;
                        }
                    }
                });
            }
        });
        card(ui, "Autoplay", |ui| {
            option_row(ui, "Block videos that play sound by themselves", "Sound only starts after you click or press a key on the page. Needs a restart.", 46.0, |ui| {
                toggle(ui, &mut chosen.block_autoplay, "Block videos that play sound by themselves");
            });
        });
    }

    fn profiles_section(&self, ui: &mut Ui, actions: &mut Actions) {
        let current = profile_name();
        card(ui, "", |ui| {
            let name = if current.is_empty() { profiles::DEFAULT_NAME } else { current };
            hint(ui, &format!("This window uses the {name} profile. Each profile has its own tabs, bookmarks, history, logins, settings and extensions, and opens in its own window."));
        });
        card(ui, "Your profiles", |ui| {
            let names = std::iter::once(String::new()).chain(self.profile_names.iter().cloned());
            for name in names {
                ui.horizontal(|ui| {
                    let shown = if name.is_empty() { profiles::DEFAULT_NAME } else { name.as_str() };
                    let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                    browser_badge(ui.painter(), rect.center(), 12.0, shown);
                    ui.label(RichText::new(shown).size(14.0).color(palette().text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if name == current {
                            hint(ui, "This window");
                            return;
                        }
                        if !name.is_empty() {
                            let confirming = self.confirm_delete.as_deref() == Some(name.as_str());
                            let label = if confirming { "Click again to delete for good" } else { "Delete" };
                            let button = ui.small_button(label);
                            button.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{label}: {shown}")));
                            if button.clicked() {
                                actions.delete_profile = Some(name.clone());
                            }
                        }
                        let open = ui.small_button("Open");
                        open.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Open {shown}")));
                        if open.clicked() {
                            actions.open_profile = Some(name.clone());
                        }
                    });
                });
            }
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let mut text = self.new_profile.clone();
                let edit = ui.add(egui::TextEdit::singleline(&mut text).hint_text("New profile name").desired_width(220.0).char_limit(32));
                if edit.changed() {
                    actions.profile_text = Some(text);
                }
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                actions.create_profile = ui.add_enabled(!self.new_profile.trim().is_empty(), egui::Button::new("Create and open")).clicked() || enter;
            });
            hint(ui, "Deleting a profile removes its bookmarks, history, logins and extensions from this PC. It can't be undone.");
            if let Some(status) = &self.profile_status {
                hint(ui, status);
            }
        });
    }

    fn import_section(&self, ui: &mut Ui, actions: &mut Actions) {
        card(ui, "Browsers on this PC", |ui| {
            ui.horizontal(|ui| {
                if self.scanning {
                    ui.add(egui::Spinner::new().size(14.0).color(palette().accent));
                    hint(ui, "Looking for browsers...");
                } else {
                    hint(ui, "Copies bookmarks and history. Cookies are never read.");
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    actions.pick_folder = ui.button("Choose a folder").on_hover_text("For portable browsers").clicked();
                    actions.scan = ui.add_enabled(!self.scanning, egui::Button::new("Scan again")).clicked();
                });
            });
            ui.add_space(8.0);
            if self.import_sources.is_empty() && !self.scanning {
                hint(ui, "No browsers were found. If yours is portable, choose its folder.");
            }
            for (index, source) in self.import_sources.iter().enumerate() {
                ui.separator();
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(36.0, 40.0), Sense::hover());
                    browser_badge(ui.painter(), rect.center(), 15.0, &source.name);
                    ui.vertical(|ui| {
                        ui.add_space(3.0);
                        ui.label(RichText::new(&source.name).size(14.0).color(palette().text));
                        hint(ui, if source.firefox { "Firefox family" } else { "Chromium family" });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let enabled = !self.importing;
                        let button = ui.add_enabled(enabled, egui::Button::new("Import"));
                        button.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, format!("Import from {}", source.name)));
                        if button.clicked() {
                            actions.import_choice = Some(index);
                        }
                    });
                });
            }
            if let Some(status) = &self.import_status {
                ui.add_space(6.0);
                hint(ui, status);
            }
        });
        card(ui, "Passwords", |ui| {
            hint(ui, "Sends logins from a JSON file to your encrypted Proton Pass vault, where you review them. Ferrite keeps no copy.");
            ui.add_space(8.0);
            actions.import_file = ui.add_enabled(self.password_import.is_none(), egui::Button::new("Choose a passwords JSON file")).clicked();
            if matches!(self.pass, PassState::Missing) {
                hint(ui, "Install Proton Pass first, using the key button in the toolbar.");
            }
            if let Some(status) = &self.password_status {
                hint(ui, status);
            }
        });
    }

    fn updates_card(&self, ui: &mut Ui, chosen: &mut Settings, actions: &mut Actions) {
        card(ui, "Updates", |ui| {
            if !self.update_allowed {
                hint(ui, "Updates work in the installed copy of Ferrite.");
                return;
            }
            toggle(ui, &mut chosen.auto_update, "Update Ferrite automatically");
            hint(ui, "Checks once a day and installs signed updates when you close Ferrite.");
            ui.add_space(8.0);
            ui.horizontal(|ui| match &self.update_status {
                update::Status::Checking => {
                    ui.add(egui::Spinner::new().size(14.0).color(palette().accent));
                    hint(ui, "Checking for updates...");
                }
                update::Status::Ready(version) => {
                    actions.restart_update = ui.button("Restart to update").clicked();
                    hint(ui, &format!("Version {version} is ready."));
                }
                status => {
                    actions.check_update = ui.button("Check for updates").clicked();
                    match status {
                        update::Status::Current => hint(ui, "Ferrite is up to date."),
                        update::Status::Failed(e) => hint(ui, &format!("Couldn't update: {e}.")),
                        _ => {}
                    }
                }
            });
        });
    }

    /// Makes new choices take effect everywhere: the look, the ad blocker and any open tool.
    pub(crate) fn commit_settings(&mut self, chosen: Settings, ctx: &egui::Context) {
        if chosen == self.settings {
            return;
        }
        let old = self.settings;
        let look = |s: &Settings| (s.base, s.accent, s.gradient, s.radius, s.widgets, s.wallpaper, s.search);
        self.settings = chosen;
        self.settings_dirty = true;
        chosen.apply();
        apply_theme(ctx);
        if chosen.ad_blocker != old.ad_blocker {
            self.ad_blocker.set(chosen.ad_blocker);
            self.sync_ublock();
            if !chosen.ad_blocker {
                *self.filters.borrow_mut() = None;
                self.filters_started = false;
            }
            self.sync_ublock();
        }
        if look(&chosen) != look(&old) {
            self.reload_start_pages();
        }
        self.permissions.set(chosen.permissions);
        self.ask_download.set(chosen.ask_download);
        if chosen.zoom != old.zoom {
            for view in self.tabs.iter().filter_map(|t| t.view.as_ref()) {
                let _ = unsafe { wry::WebViewExtWindows::controller(view).SetZoomFactor(f64::from(chosen.zoom) / 100.0) };
            }
        }
        if chosen.fahrenheit != old.fahrenheit {
            self.weather_at = None;
        }
        // A tool moved to full page can't stay in a panel.
        if let Some(module) = self.open_module.filter(|m| self.layout_of(*m) == crate::modules::Layout::Page) {
            self.open_module = None;
            if self.page.is_none() {
                self.open_page(module);
            }
        }
    }

    pub(crate) fn check_for_updates(&mut self, forced: bool) {
        if self.update_allowed && self.update_status != update::Status::Checking {
            self.update_status = update::Status::Checking;
            let (bus, folder) = (self.bus.clone(), self.data.join("Updates"));
            std::thread::spawn(move || bus.send(Msg::Update(update::check(&folder, forced))));
        }
    }

    fn general_section(&self, ui: &mut Ui, chosen: &mut Settings, actions: &mut Actions) {
        self.updates_card(ui, chosen, actions);
        card(ui, "Downloads", |ui| {
            option_row(ui, "Ask where to save each file", "Otherwise files go straight to your Downloads folder.", 46.0, |ui| toggle(ui, &mut chosen.ask_download, "Ask where to save each file"));
        });
        card(ui, "Default browser", |ui| {
            if self.is_default {
                hint(ui, "Ferrite is your default browser.");
            } else {
                hint(ui, "Opens Windows Settings, where you pick Ferrite. Windows doesn't let apps do this themselves.");
                ui.add_space(8.0);
                actions.make_default = ui.button("Make Ferrite my default browser").clicked();
            }
            if let Some(e) = &self.default_error {
                hint(ui, &format!("That didn't work: {e}."));
            }
        });
        card(ui, "About", |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                paint_badge(ui.painter(), rect.center(), 15.0, palette().accent, BadgeShape::Diamond, "");
                ui.vertical(|ui| {
                    ui.label(RichText::new("Ferrite").size(14.0).color(palette().text));
                    hint(ui, &format!("Version {}, on the Chromium engine", env!("CARGO_PKG_VERSION")));
                });
            });
        });
    }

    fn scan_browsers(&mut self) {
        self.sources_scanned = true;
        if !self.scanning {
            self.scanning = true;
            let bus = self.bus.clone();
            std::thread::spawn(move || bus.send(Msg::SourcesFound(importer::detect())));
        }
    }

    fn add_browser_folder(&mut self) {
        let Some(folder) = importer::pick_folder(self.hwnd) else { return };
        match importer::source_in_folder(&folder) {
            Some(source) => {
                self.import_status = Some(format!("Found {}.", source.name));
                importer::merge_sources(&mut self.import_sources, vec![source]);
            }
            None => self.import_status = Some("No browser data was found in that folder.".into()),
        }
    }

    pub(crate) fn settings_page(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let p = palette();
        let area = ui.max_rect();
        let compact = area.width() < 720.0;
        let nav = Rect::from_min_size(area.min, vec2(if compact { 60.0 } else { 224.0 }, area.height()));
        ui.painter().rect_filled(nav, 0, p.bar);
        if !compact {
            ui.painter().text(nav.left_top() + vec2(22.0, 32.0), egui::Align2::LEFT_CENTER, "Settings", FontId::proportional(21.0), p.text);
        }
        let mut y = nav.top() + if compact { 12.0 } else { 62.0 };
        for (tab, name, _) in SECTIONS {
            let rect = Rect::from_min_size(pos2(nav.left() + 8.0, y), vec2(nav.width() - 16.0, 40.0));
            y += 44.0;
            let response = ui.interact(rect, ui.scope_id().with(("settings-section", name)), Sense::click());
            let active = self.settings_tab == tab;
            response.widget_info(|| WidgetInfo::selected(Role::Tab, true, active, name));
            if response.clicked() {
                self.settings_tab = tab;
            }
            if active {
                ui.painter().rect_filled(rect, 8, p.accent.gamma_multiply(0.18));
                ui.painter().rect_filled(Rect::from_min_size(rect.left_top() + vec2(0.0, 9.0), vec2(3.0, 22.0)), 2, p.accent);
            } else if response.hovered() || response.has_focus() {
                ui.painter().rect_filled(rect, 8, p.hover);
            }
            let color = if active { p.accent } else { p.muted };
            let icon_at = if compact { rect.center() } else { rect.left_center() + vec2(22.0, 0.0) };
            section_icon(ui.painter(), icon_at, tab, Stroke::new(1.6, color));
            if !compact {
                ui.painter().text(rect.left_center() + vec2(44.0, 0.0), egui::Align2::LEFT_CENTER, name, FontId::proportional(14.0), if active { p.text } else { p.muted });
            }
        }
        if self.settings_tab == SettingsTab::Import && !self.sources_scanned {
            self.scan_browsers();
        }

        let (title, subtitle) = SECTIONS.iter().find(|s| s.0 == self.settings_tab).map_or(("", ""), |s| (s.1, s.2));
        let mut chosen = self.settings;
        let mut actions = Actions::default();
        let content = Rect::from_min_max(pos2(nav.right(), area.top()), area.max);
        let mut page = ui.new_child(UiBuilder::new().max_rect(content).layout(Layout::top_down(Align::Min)));
        egui::ScrollArea::vertical().id_salt(("settings-scroll", title)).auto_shrink(false).show(&mut page, |ui| {
            let room = ui.available_width();
            let width = (room - 56.0).clamp(280.0, 720.0);
            ui.horizontal_top(|ui| {
                ui.add_space(((room - width) / 2.0).max(10.0));
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.add_space(22.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).size(24.0).strong().color(p.text));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            actions.done = ui.button("Done").clicked();
                            actions.layout = layout_switch(ui, Module::Settings, crate::modules::Layout::Page);
                        });
                    });
                    hint(ui, subtitle);
                    ui.add_space(18.0);
                    match self.settings_tab {
                        SettingsTab::Appearance => self.appearance_section(ui, &mut chosen, &mut actions),
                        SettingsTab::Search => self.search_section(ui, &mut chosen),
                        SettingsTab::Privacy => self.privacy_section(ui, &mut chosen, &mut actions),
                        SettingsTab::Speed => self.speed_section(ui, &mut chosen, &mut actions),
                        SettingsTab::Media => self.media_section(ui, &mut chosen, &mut actions),
                        SettingsTab::Profiles => self.profiles_section(ui, &mut actions),
                        SettingsTab::Import => self.import_section(ui, &mut actions),
                        SettingsTab::General => self.general_section(ui, &mut chosen, &mut actions),
                    }
                    ui.add_space(18.0);
                });
            });
        });

        if let Some(index) = actions.import_choice {
            self.start_import(index);
        }
        if actions.scan {
            self.scan_browsers();
        }
        if actions.pick_folder {
            self.add_browser_folder();
        }
        if let Some(city) = actions.weather_city {
            self.weather_city = city;
        }
        if actions.find_weather {
            self.find_weather_place();
        }
        if actions.list_devices {
            self.devices_listed = true;
            self.microphones = media::microphones();
            self.speakers = media::speakers();
        }
        if let Some(devices) = actions.devices {
            if let Err(e) = devices.save(&self.data) {
                eprintln!("could not save the sound devices: {e}");
            }
            self.media_devices = devices;
        }
        if let Some(text) = actions.profile_text {
            self.new_profile = text;
        }
        if actions.create_profile {
            let name = self.new_profile.trim().to_string();
            self.profile_status = Some(match profiles::create(&base_folder(), &name).and_then(|()| profiles::launch(&name, &[])) {
                Ok(()) => {
                    self.new_profile.clear();
                    format!("{name} is open in a new window.")
                }
                Err(e) => format!("That didn't work: {e}."),
            });
            self.profile_names = profiles::list(&base_folder());
        }
        if let Some(name) = actions.open_profile {
            self.profile_status = profiles::launch(&name, &[]).err().map(|e| format!("That didn't work: {e}."));
        }
        if let Some(name) = actions.delete_profile {
            if self.confirm_delete.as_deref() == Some(name.as_str()) {
                self.confirm_delete = None;
                self.profile_status = Some(match profiles::delete(&base_folder(), &name) {
                    Ok(()) => format!("{name} was deleted."),
                    Err(e) => format!("That didn't work: {e}."),
                });
                self.profile_names = profiles::list(&base_folder());
            } else {
                self.confirm_delete = Some(name);
            }
        }
        if actions.make_default {
            self.default_error = install::offer_as_default().err();
        }
        if actions.check_update {
            self.check_for_updates(true);
        }
        if actions.restart {
            self.relaunch = true;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if actions.restart_update {
            self.update_restart = true;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.commit_settings(chosen, ui.ctx());
        if actions.choose_wallpaper {
            self.look_status = self.choose_wallpaper().err().map(|e| format!("That didn't work: {e}."));
        }
        if actions.remove_wallpaper {
            self.remove_wallpaper();
        }
        if actions.export_theme {
            self.look_status = match self.export_theme() {
                Ok(true) => Some("Theme saved.".into()),
                Ok(false) => self.look_status.take(),
                Err(e) => Some(format!("That didn't work: {e}.")),
            };
        }
        if actions.import_theme {
            self.look_status = match self.import_theme() {
                Ok(true) => Some("Theme applied.".into()),
                Ok(false) => self.look_status.take(),
                Err(e) => Some(format!("That didn't work: {e}.")),
            };
        }
        if let Some(layout) = actions.layout {
            self.set_layout(Module::Settings, layout);
            return;
        }
        if actions.clean_now {
            self.clean_history();
        }
        if actions.done {
            self.close_page();
        }
        if actions.import_file {
            self.import_passwords(frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_engine_has_its_own_badge() {
        assert_eq!(ENGINE_BADGES.len(), SEARCH_ENGINES.len());
        for (index, a) in ENGINE_BADGES.iter().enumerate() {
            assert!(ENGINE_BADGES[index + 1..].iter().all(|b| a.0 != b.0), "{}", SEARCH_ENGINES[index].name);
            assert!(SEARCH_ENGINES[index].name.starts_with(a.2));
        }
    }
}
