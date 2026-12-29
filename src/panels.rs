//! Side panels: shape list (left), Layers / Properties / Laser (right), palette and status bar (bottom).

use crate::lang::{tr, tf};
use crate::actions::Action;
use crate::app::{fmt_time, App, SideTab, Tool};
use crate::canvas::display_color;
use crate::geom::*;
use crate::icons::Icon;
use crate::laser::{Cmd, Laser};
use crate::model::*;
use crate::ribbon::icon_label;
use crate::theme::{self, ACCENT};
use egui::{vec2, Color32, RichText, Sense, Stroke, StrokeKind, Ui};

fn swatch(ui: &mut Ui, layer: usize, size: f32, selected: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let [cr, cg, cb] = layer_rgb(layer);
    ui.painter().rect_filled(r, 3.0, Color32::from_rgb(cr, cg, cb));
    if selected {
        ui.painter().rect_stroke(r.expand(2.0), 4.0, Stroke::new(2.0, ACCENT), StrokeKind::Outside);
    } else {
        ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, Color32::from_black_alpha(80)), StrokeKind::Inside);
    }
    resp
}

pub fn left_panel(ui: &mut Ui, app: &mut App) {
    icon_label(ui, Icon::Layers, tr("Shapes"));
    ui.label(RichText::new(tr("Top of the list burns first")).size(11.0).color(theme::colors(ui.visuals().dark_mode).weak));
    ui.separator();
    let mut select: Option<(usize, bool)> = None;
    let mut toggle_lock: Option<usize> = None;
    if app.doc.shapes.is_empty() {
        ui.label(RichText::new(tr("Nothing here yet. Draw a shape or import an image.")).italics());
    }
    let mut sel_mask = vec![false; app.doc.shapes.len()];
    for &i in &app.sel {
        if let Some(m) = sel_mask.get_mut(i) {
            *m = true;
        }
    }
    // only the rows on screen are built, so a project with thousands of shapes stays quick
    let row_h = ui.spacing().interact_size.y.max(18.0);
    let n = app.doc.shapes.len();
    let now = ui.input(|i| i.time);
    // renaming: (shape index, new name; empty = back to the usual name)
    let mut renamed: Option<(usize, String)> = None;
    let mut start_rename: Option<usize> = None;
    let only_selected = if app.sel.len() == 1 { app.sel.first().copied() } else { None };
    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, n, |ui, rows| {
        for i in rows {
            let s = &app.doc.shapes[i];
            let selected = sel_mask[i];
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 5.0, display_color(s.layer, ui.visuals().dark_mode));
                // the name turns into a text box: Enter or clicking elsewhere keeps it, Escape cancels
                if let Some((_, buf)) = app.rename.as_mut().filter(|(id, _)| *id == s.id) {
                    let te = ui.add(egui::TextEdit::singleline(buf).desired_width(150.0).hint_text(s.display_name()));
                    if !te.has_focus() && !te.lost_focus() {
                        te.request_focus();
                    }
                    if ui.input(|k| k.key_pressed(egui::Key::Escape)) {
                        app.rename = None;
                    } else if te.lost_focus() {
                        renamed = Some((i, buf.trim().to_string()));
                    }
                    return;
                }
                let resp = ui.selectable_label(selected, format!("{}  ·  {}", s.display_name(), layer_name(s.layer))).on_hover_text(tr("Right-click to rename, or click a selected name again and wait"));
                if resp.clicked() {
                    let adding = ui.input(|i| i.modifiers.shift || i.modifiers.command || i.modifiers.ctrl);
                    select = Some((i, adding));
                    // a second, slower click on the selected row renames it (like a file manager)
                    app.rename_click = if !adding && only_selected == Some(i) { Some((i, now + 0.5)) } else { None };
                }
                if resp.double_clicked() {
                    // a quick double-click isn't a rename
                    app.rename_click = None;
                }
                resp.context_menu(|ui| {
                    if ui.button(tr("Rename…")).clicked() {
                        start_rename = Some(i);
                        ui.close();
                    }
                    if ui.add_enabled(!s.name.is_empty(), egui::Button::new(tr("Use the usual name"))).on_hover_text(tr("Forget the name you gave it")).clicked() {
                        renamed = Some((i, String::new()));
                        ui.close();
                    }
                });
                if icon_button(ui, if s.locked { Icon::Lock } else { Icon::Unlock }, 14.0).on_hover_text(tr("Lock / unlock (locked shapes can't move)")).clicked() {
                    toggle_lock = Some(i);
                }
            });
        }
    });
    if let Some((i, t)) = app.rename_click {
        if app.sel != [i] || app.rename.is_some() {
            app.rename_click = None;
        } else if now >= t {
            app.rename_click = None;
            start_rename = Some(i);
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(t - now));
        }
    }
    if let Some(i) = start_rename {
        if let Some(s) = app.doc.shapes.get(i) {
            app.rename = Some((s.id, s.name.clone()));
            app.sel = vec![i];
        }
    }
    if let Some((i, name)) = renamed {
        app.rename = None;
        if app.doc.shapes.get(i).is_some_and(|s| s.name != name) {
            app.checkpoint();
            app.doc.shapes[i].name = name;
            app.touch();
        }
    }
    if let Some((i, add)) = select {
        if add {
            if let Some(p) = app.sel.iter().position(|x| *x == i) {
                app.sel.remove(p);
            } else {
                app.sel.push(i);
            }
        } else {
            app.sel = vec![i];
        }
    }
    if let Some(i) = toggle_lock {
        app.checkpoint();
        app.doc.shapes[i].locked = !app.doc.shapes[i].locked;
    }
}

pub fn right_panel(ui: &mut Ui, app: &mut App, run: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        for (t, label) in [(SideTab::Layers, tr("Layers")), (SideTab::Properties, tr("Properties")), (SideTab::Laser, tr("Laser"))] {
            let sel = app.side_tab == t;
            if ui.add(egui::Button::new(RichText::new(label).color(if sel { ui.visuals().selection.stroke.color } else { ui.visuals().text_color() })).selected(sel).min_size(vec2(84.0, 28.0))).clicked() {
                app.side_tab = t;
            }
        }
    });
    ui.separator();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match app.side_tab {
        SideTab::Layers => layers(ui, app),
        SideTab::Properties => properties(ui, app),
        SideTab::Laser => laser(ui, app, run),
    });
}

fn layers(ui: &mut Ui, app: &mut App) {
    // bring the layer list up to date only after something changed, not every frame
    if app.cuts_synced_rev != app.rev {
        app.doc.sync_cuts();
        app.cuts_synced_rev = app.rev;
    }
    if app.doc.cuts.is_empty() {
        ui.label(tr("Layers appear here when you draw. Each color in the bottom palette is a layer with its own speed and power."));
        return;
    }
    let mut changed = false;
    let mut choose: Option<usize> = None;
    // listed in burn order (top first); drag a layer by its handle to move it
    let order = app.doc.layer_order();
    let mut row_y: Vec<(f32, f32)> = Vec::new();
    let grid = egui::Grid::new("cuts").striped(true).num_columns(5).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        ui.label(RichText::new(tr("Layer")).strong());
        ui.label(RichText::new(tr("Mode")).strong());
        ui.label(RichText::new(tr("Speed/Power")).strong());
        ui.label(RichText::new(tr("Burn")).strong()).on_hover_text(tr("Include this layer in the job"));
        ui.label(RichText::new(tr("Show")).strong());
        ui.end_row();
        for (pos, &ci) in order.iter().enumerate() {
            let c = &mut app.doc.cuts[ci];
            let cur = app.current_layer == c.index;
            let cell = ui.horizontal(|ui| {
                ui.dnd_drag_source(egui::Id::unique(("layer_drag", pos)), pos, |ui| {
                    // a grip of six dots
                    let (r, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
                    let dot = theme::colors(ui.visuals().dark_mode).weak;
                    for (x, y) in [(2.0, 3.0), (6.0, 3.0), (2.0, 7.0), (6.0, 7.0), (2.0, 11.0), (6.0, 11.0)] {
                        ui.painter().circle_filled(r.min + vec2(x, y), 1.1, dot);
                    }
                })
                .response
                .on_hover_text(tr("Drag to change the burn order (top burns first)"));
                if swatch(ui, c.index, 16.0, cur).clicked() {
                    choose = Some(c.index);
                }
                if ui.selectable_label(cur, &c.name).clicked() {
                    choose = Some(c.index);
                }
            });
            row_y.push((cell.response.rect.top() - 3.0, cell.response.rect.bottom() + 3.0));
            ui.label(c.mode.label());
            ui.label(format!("{} / {}%", fmt_num(c.speed), fmt_num(c.max_power)));
            changed |= ui.checkbox(&mut c.output, "").changed();
            let mut show = !c.hide;
            if ui.checkbox(&mut show, "").changed() {
                c.hide = !show;
                changed = true;
            }
            ui.end_row();
        }
    });
    // dropping a dragged layer on a row puts it there
    let mut moved: Option<(usize, usize)> = None;
    for (to, (y0, y1)) in row_y.iter().enumerate() {
        let r = egui::Rect::from_x_y_ranges(grid.response.rect.x_range(), *y0..=*y1);
        let resp = ui.interact(r, egui::Id::unique(("layer_drop", to)), Sense::hover());
        if let Some(from) = resp.dnd_hover_payload::<usize>() {
            if *from != to {
                let y = if *from < to { r.bottom() } else { r.top() };
                ui.painter().hline(r.x_range(), y, Stroke::new(2.0, ACCENT));
            }
        }
        if let Some(from) = resp.dnd_release_payload::<usize>() {
            moved = Some((*from, to));
        }
    }
    if let Some((from, to)) = moved {
        app.checkpoint();
        app.doc.move_layer(from, to);
        app.touch();
    }
    if let Some(i) = choose {
        app.current_layer = i;
    }
    ui.add_space(8.0);
    let idx = app.current_layer;
    if app.doc.cut(idx).is_some() {
        ui.separator();
        ui.horizontal(|ui| {
            swatch(ui, idx, 18.0, false);
            ui.label(RichText::new(tf!("{0} settings", 0 = layer_name(idx))).strong());
        });
        // the material preset these settings came from, or apply one
        {
            let now = ui.input(|i| i.time);
            let linked = app.doc.cut(idx).map(|c| c.material.clone()).unwrap_or_default();
            let linked_title = app.materials.get(&linked).map(|m| m.title());
            let mut pick: Option<crate::materials::Material> = None;
            let mut unlink = false;
            let mut save = false;
            ui.horizontal(|ui| {
                ui.label(tr("Material"));
                let shown = match (&linked_title, linked.is_empty()) {
                    (Some(t), _) => t.clone(),
                    (None, false) => tr("(not in your library)").into(),
                    (None, true) => tr("None").into(),
                };
                let laser = app.settings.device.name.clone();
                egui::ComboBox::from_id_salt("layer_material").selected_text(shown).width(200.0).show_ui(ui, |ui| {
                    let mut ms: Vec<&crate::materials::Material> = app.materials.materials.iter().filter(|m| m.for_laser(&laser)).collect();
                    ms.sort_by_key(|m| m.title().to_lowercase());
                    if ms.is_empty() {
                        ui.label(RichText::new(tr("No materials for this laser yet")).italics());
                    }
                    for m in ms {
                        if ui.selectable_label(m.id == linked, m.title()).on_hover_text(m.summary()).clicked() {
                            pick = Some(m.clone());
                        }
                    }
                });
                if !linked.is_empty() && ui.small_button(tr("Unlink")).on_hover_text(tr("Keep these settings, but no longer as that material")).clicked() {
                    unlink = true;
                }
                if ui.small_button(tr("Save as material…")).on_hover_text(tr("Keep this layer's settings in your material library")).clicked() {
                    save = true;
                }
            });
            if let Some(m) = pick {
                app.checkpoint();
                m.apply(app.doc.cut_mut(idx));
                app.touch();
                app.toast(tf!("{0} applied", 0 = m.title()), now);
            }
            if unlink {
                app.checkpoint();
                app.doc.cut_mut(idx).material.clear();
                app.touch();
            }
            if save {
                let c = app.doc.cut(idx).cloned().unwrap_or_else(|| CutSetting::new(idx));
                app.ask_save_material(c, None, Some(idx));
            }
            // this color's default: what new projects (and its first use in a project) start with
            let default = app.settings.layer_defaults.iter().find(|d| d.index == idx).cloned();
            let about = match &default {
                Some(d) => tf!("This color's default: {0} · {1} mm/s · {2}% · {3} pass(es){4}", 0 = d.mode.label(), 1 = fmt_num(d.speed), 2 = fmt_num(d.max_power), 3 = d.passes, 4 = app.materials.get(&d.material).map(|m| format!(" · {}", m.title())).unwrap_or_default()),
                None => tr("This color has no saved default yet: it starts with BurnCraft's own settings.").into(),
            };
            let (mut make, mut reset) = (false, false);
            ui.horizontal(|ui| {
                ui.label(tr("Default"));
                make = ui.small_button(tr("Use for this color")).on_hover_text(tf!("Start this color with these settings in new projects, and the first time it's used in any project. Your other colors keep theirs.\n\n{about}", about = about)).clicked();
                reset = ui.small_button(tr("Reset to default")).on_hover_text(tf!("Put this layer back to this color's default settings.\n\n{about}", about = about)).clicked();
            });
            if make {
                app.save_color_default(idx, now);
            }
            if reset {
                app.reset_to_color_default(idx, now);
            }
        }
        let before = app.doc.cut(idx).cloned();
        let u = app.settings.units;
        let c = app.doc.cut_mut(idx);
        egui::Grid::new("cut_edit").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
            ui.label(tr("Name"));
            ui.text_edit_singleline(&mut c.name);
            ui.end_row();
            ui.label(tr("Mode"));
            egui::ComboBox::from_id_salt("mode").selected_text(c.mode.label()).show_ui(ui, |ui| {
                for m in CutMode::ALL {
                    ui.selectable_value(&mut c.mode, m, m.label());
                }
            });
            ui.end_row();
            ui.label(tr("Speed"));
            ui.add(u.speed(&mut c.speed, 0.1, 2000.0, 1.0));
            ui.end_row();
            ui.label(tr("Max power"));
            ui.add(egui::Slider::new(&mut c.max_power, 0.0..=100.0).suffix(" %"));
            ui.end_row();
            ui.label(tr("Min power"));
            ui.add(egui::Slider::new(&mut c.min_power, 0.0..=100.0).suffix(" %"));
            ui.end_row();
            ui.label(tr("Passes"));
            ui.add(crate::settings::num(&mut c.passes).range(1..=100));
            ui.end_row();
            if matches!(c.mode, CutMode::Fill | CutMode::FillLine | CutMode::OffsetFill | CutMode::Image) {
                ui.label(tr("Line interval"));
                ui.add(u.len(&mut c.interval, 0.01, 5.0, 0.005).max_decimals(if u == crate::settings::Units::Mm { 3 } else { 5 }));
                ui.end_row();
                ui.label("");
                ui.label(RichText::new(tf!("≈ {0} lines per inch", 0 = format_args!("{:.0}", 25.4 / c.interval.max(0.001)))).size(11.0));
                ui.end_row();
                if c.mode != CutMode::OffsetFill {
                    ui.label(tr("Bi-directional"));
                    ui.checkbox(&mut c.bidir, "");
                    ui.end_row();
                }
            }
            if matches!(c.mode, CutMode::Fill | CutMode::FillLine) {
                ui.label(tr("Scan angle"));
                ui.add(crate::settings::num(&mut c.angle).range(-180.0..=180.0).suffix("°"));
                ui.end_row();
                ui.label(tr("Cross-hatch"));
                ui.checkbox(&mut c.cross_hatch, "");
                ui.end_row();
                ui.label(tr("Fill shapes individually"));
                ui.checkbox(&mut c.fill_individually, "").on_hover_text(tr("Finish each shape before moving on, instead of sweeping across every shape on the layer. Much faster when shapes are far apart."));
                ui.end_row();
            }
            if matches!(c.mode, CutMode::Fill | CutMode::FillLine | CutMode::OffsetFill) {
                ui.label(tr("Constant Power Mode"));
                ui.checkbox(&mut c.force_constant_power, "").on_hover_text(tr("Burn this layer at constant power (M3) instead of dynamic power (M4), as LightBurn's option of the same name. Useful for cutting thick material evenly."));
                ui.end_row();
            }
            if matches!(c.mode, CutMode::Fill | CutMode::FillLine | CutMode::Image) {
                ui.label(tr("Overscan"));
                ui.add(crate::settings::num(&mut c.overscan_percent).range(0.0..=50.0).speed(0.1).suffix(" %")).on_hover_text(tr("The head runs on past each end of a scan line with the laser off, so it burns at full speed (even edges). It's a percentage of the speed: 2.5% at 100 mm/s is 2.5 mm. It stays on the bed."));
                ui.end_row();
            }
            if matches!(c.mode, CutMode::Line | CutMode::FillLine) {
                ui.label(tr("Kerf offset"));
                ui.add(u.len(&mut c.kerf, -5.0, 5.0, 0.005).max_decimals(if u == crate::settings::Units::Mm { 3 } else { 4 }))
                    .on_hover_text(tr("Moves cuts outward on outer edges and inward on holes, so parts come out at their drawn size. Use half the width of the cut line (measure a test cut). A negative value does the opposite, for inlays."));
                ui.end_row();
                ui.label(tr("Tabs"));
                ui.checkbox(&mut c.tabs.on, "").on_hover_text(tr("Leave short uncut places on each closed shape so parts stay in the sheet until you snap them out. Tabs you place by hand (Laser → Cutting → Tabs) are always used."));
                ui.end_row();
                ui.label(tr("Tab width"));
                ui.add(u.len(&mut c.tabs.width, 0.0, 20.0, 0.01)).on_hover_text(tr("How long each tab is along the outline (also for tabs placed by hand)"));
                ui.end_row();
                if c.tabs.on {
                    ui.label(tr("Tabs per shape"));
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut c.tabs.by_count, true, tr("Count"));
                        ui.selectable_value(&mut c.tabs.by_count, false, tr("Every"));
                        if c.tabs.by_count {
                            ui.add(crate::settings::num(&mut c.tabs.count).range(1..=100));
                        } else {
                            ui.add(u.len(&mut c.tabs.spacing, 1.0, 10_000.0, 0.5));
                        }
                    });
                    ui.end_row();
                    ui.label(tr("Skip holes"));
                    ui.checkbox(&mut c.tabs.skip_inner, "").on_hover_text(tr("No tabs on shapes inside other shapes, so their scrap falls out"));
                    ui.end_row();
                }
            }
            ui.label(tr("Air assist"));
            ui.checkbox(&mut c.air_assist, "");
            ui.end_row();
            ui.label(tr("Frequency"));
            ui.add(crate::settings::num(&mut c.frequency).range(1.0..=1_000_000.0).speed(100.0).suffix(" Hz")).on_hover_text(tr("Pulse frequency, for fiber and PWM sources that use it"));
            ui.end_row();
        });
        let after = app.doc.cut(idx).cloned();
        if before.as_ref().map(|b| format!("{:?}", b)) != after.as_ref().map(|a| format!("{:?}", a)) {
            changed = true;
            // settings changed by hand (not just the name) no longer match the material they came from
            let key = |c: &CutSetting| format!("{:?}", CutSetting { name: String::new(), ..c.clone() });
            if let (Some(b), Some(a)) = (&before, &after) {
                if !a.material.is_empty() && key(b) != key(a) {
                    app.doc.cut_mut(idx).material.clear();
                }
            }
        }
    }
    if changed {
        app.touch();
    }
    if !app.warnings.is_empty() {
        ui.separator();
        ui.label(RichText::new(tr("Notes from opening the project")).strong());
        for w in &app.warnings {
            ui.label(RichText::new(format!("• {w}")).size(11.5));
        }
    }
}

fn properties(ui: &mut Ui, app: &mut App) {
    app.canvas.font_hover = None;
    let u = app.settings.units;
    let f = u.factor();
    if app.sel.is_empty() {
        ui.label(RichText::new(tr("Select a shape to see its size, position and options.")).italics());
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Current tool")).strong());
        ui.label(app.tool.hint());
        return;
    }
    let bb = app.selection_box();
    // X / Y are the chosen reference point of the selection's box (bottom-left unless changed)
    let [ax, ay] = app.settings.anchor;
    let anchor_of = |b: &BBox| p2(b.min.x + b.width() * ax as f64 / 2.0, b.min.y + b.height() * ay as f64 / 2.0);
    let ap = anchor_of(&bb);
    // shown the way the laser counts (Settings → Laser → Origin)
    let axes = crate::gcode::Axes::of(&app.settings.device, false);
    let shown = axes.to_laser(ap);
    let mut cx = shown.x * f;
    let mut cy = shown.y * f;
    let mut w = bb.width() * f;
    let mut h = bb.height() * f;
    let (ocx, ocy, ow, oh) = (cx, cy, w, h);
    let mut rot = if app.sel.len() == 1 { app.doc.shapes[app.sel[0]].xform.rotation_deg() } else { 0.0 };
    let orot = rot;
    ui.label(RichText::new(if app.sel.len() == 1 { app.doc.shapes[app.sel[0]].display_name() } else { tf!("{0} shapes", 0 = app.sel.len()) }).strong());
    // part of an array: say so, and offer to change it
    if let Some(ai) = app.sel.iter().find_map(|i| app.doc.shapes.get(*i).and_then(|s| crate::relations::array_of(&app.doc, s.id))) {
        let a = &app.doc.arrays[ai];
        let what = match &a.kind {
            crate::relations::ArrayKind::Grid { cols, rows, .. } => tf!("Grid array, {cols} × {rows}", cols = cols, rows = rows),
            crate::relations::ArrayKind::Circular { count, .. } => tf!("Circular array, {count} copies", count = count),
            crate::relations::ArrayKind::Path { .. } => tr("Pattern on path").to_string(),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(what).color(ACCENT));
            if ui.button(tr("Edit array…")).on_hover_text(tr("Change the number of copies, spacing or angle (or double-click any copy)")).clicked() {
                app.edit_array();
            }
        });
    }
    let mut any_drag = false;
    let step = if u == crate::settings::Units::Inch { 0.01 } else { 1.0 };
    egui::Grid::new("xf").num_columns(2).spacing(vec2(6.0, 6.0)).show(ui, |ui| {
        let sfx = format!(" {}", u.suffix());
        ui.label("X");
        any_drag |= num_field(ui, "px", &mut cx, step, &sfx, None);
        ui.end_row();
        ui.label("Y");
        any_drag |= num_field(ui, "py", &mut cy, step, &sfx, None);
        ui.end_row();
        ui.label("W");
        any_drag |= num_field(ui, "pw", &mut w, step, &sfx, Some(0.001));
        ui.end_row();
        ui.label("H");
        any_drag |= num_field(ui, "ph", &mut h, step, &sfx, Some(0.001));
        ui.end_row();
        ui.label(tr("Rotate"));
        any_drag |= num_field(ui, "pr", &mut rot, 15.0, "°", None);
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut app.lock_aspect, tr("Lock ratio"));
        ui.end_row();
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("X / Y point")).size(11.5));
        if anchor_picker(ui, &mut app.settings.anchor, tr("X / Y set the {} of the selection")) {
            let now = ui.input(|i| i.time);
            app.save_settings(now);
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Rotate around")).size(11.5));
        anchor_picker(ui, &mut app.rotate_about, tr("Rotating turns around the selection's {} (Properties, the rotate handle, and Rotate 90°)"));
    });
    // skew: type an angle and press the button
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Skew")).size(11.5));
        let id = egui::Id::unique("skew_amounts");
        let (mut sx, mut sy): (f64, f64) = ui.data(|d| d.get_temp(id).unwrap_or((10.0, 0.0)));
        ui.add(crate::settings::num(&mut sx).range(-80.0..=80.0).suffix("°")).on_hover_text(tr("Lean sideways: the top moves right (negative: left)"));
        ui.add(crate::settings::num(&mut sy).range(-80.0..=80.0).suffix("°")).on_hover_text(tr("Tilt: the right side moves up (negative: down)"));
        ui.data_mut(|d| d.insert_temp(id, (sx, sy)));
        if ui.small_button(tr("Apply")).on_hover_text(tr("Slant the selection by these angles (Alt-drag a side handle on the canvas to skew by hand)")).clicked() {
            app.checkpoint();
            let sel = app.sel.clone();
            crate::ops::skew(&mut app.doc, &sel, sx, sy);
            app.touch();
        }
    });
    ui.label(RichText::new(tr("Use − / +, the mouse wheel, or ↑ ↓ (Shift = ×10, Ctrl = ÷10)")).size(10.5).color(theme::colors(ui.visuals().dark_mode).weak));
    let moved = cx != ocx || cy != ocy;
    let mut resized = w != ow || h != oh;
    if resized && app.lock_aspect && ow > 0.0 && oh > 0.0 {
        if w != ow {
            h = oh * w / ow;
        } else {
            w = ow * h / oh;
        }
    }
    resized = resized && bb.width() > 0.0 && bb.height() > 0.0;
    if moved || resized || rot != orot {
        if !app.canvas.prop_drag {
            app.checkpoint();
            app.canvas.prop_drag = any_drag;
        }
        let c = bb.center();
        let sel = app.sel.clone();
        if resized {
            // resize from the reference point, so it stays put
            let t = Xform::about(ap, Xform::scale((w / f) / bb.width().max(1e-9), (h / f) / bb.height().max(1e-9)));
            crate::ops::transform_selection(&mut app.doc, &sel, t);
        }
        if rot != orot {
            // around the chosen point (the middle unless changed below)
            let pivot = if app.rotate_about == [1, 1] { c } else { crate::gcode::anchor_point(&bb, app.rotate_about) };
            crate::ops::transform_selection(&mut app.doc, &sel, Xform::about(pivot, Xform::rotate((rot - orot).to_radians())));
        }
        if moved {
            let now_at = anchor_of(&app.selection_box());
            let to = axes.to_bed(p2(cx / f, cy / f));
            crate::ops::transform_selection(&mut app.doc, &sel, Xform::translate(to.x - now_at.x, to.y - now_at.y));
        }
        app.touch();
    }
    if !any_drag && !ui.input(|i| i.pointer.any_down()) {
        app.canvas.prop_drag = false;
    }
    if app.sel.len() != 1 {
        return;
    }
    ui.separator();
    let i = app.sel[0];
    let mut kind = app.doc.shapes[i].kind.clone();
    let mut changed = false;
    let mut layer = app.doc.shapes[i].layer;
    ui.horizontal(|ui| {
        ui.label(tr("Layer"));
        egui::ComboBox::from_id_salt("shape_layer").selected_text(layer_name(layer)).show_ui(ui, |ui| {
            for l in 0..COLOR_LAYERS + 2 {
                ui.horizontal(|ui| {
                    swatch(ui, l, 12.0, false);
                    if ui.selectable_label(layer == l, layer_name(l)).clicked() {
                        layer = l;
                    }
                });
            }
        });
    });
    match &mut kind {
        ShapeKind::Rect { cr, w, h } => {
            ui.horizontal(|ui| {
                ui.label(tr("Corner radius"));
                changed |= ui.add(u.len(cr, 0.0, w.min(*h) / 2.0, 0.2)).changed();
            });
        }
        ShapeKind::Polygon { n, .. } => {
            ui.horizontal(|ui| {
                ui.label(tr("Sides"));
                changed |= ui.add(crate::settings::num(n).range(3..=crate::sketch::POLYGON_MAX_SIDES)).changed();
            });
        }
        ShapeKind::Text { text, height, backup, font, style } => {
            ui.label(tr("Text"));
            let resp = ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY));
            if app.canvas.focus_text {
                resp.request_focus();
                app.canvas.focus_text = false;
            }
            let mut redraw = resp.changed();
            let mut spec = crate::fonts::FontSpec::parse(font);
            let before = spec.clone();
            ui.horizontal(|ui| {
                ui.label(tr("Font"));
                if ui.button(format!("{} …", spec.label())).on_hover_text(tr("Choose from the fonts installed on this computer")).clicked() {
                    app.canvas.font_list_open = !app.canvas.font_list_open;
                    app.canvas.font_cursor = None;
                    app.canvas.font_list_new = true;
                }
                ui.toggle_value(&mut spec.bold, RichText::new(" B ").strong()).on_hover_text(tr("Bold"));
                ui.toggle_value(&mut spec.italic, RichText::new(" I ").italics()).on_hover_text(tr("Italic"));
                let (fb, fi) = crate::fonts::simulated(&spec);
                if (spec.bold && fb) || (spec.italic && fi) {
                    ui.label(RichText::new(tr("(simulated)")).size(10.5).weak()).on_hover_text(tr("This font has no real bold or italic, so BurnCraft thickens or slants the letters"));
                }
            });
            if app.canvas.font_list_open {
                // the search box keeps the keyboard: typing finds fonts, ↑ / ↓ try them on the bed, Enter keeps
                // one, Escape goes back to the font you had
                let search = ui.add(egui::TextEdit::singleline(&mut app.canvas.font_filter).hint_text(tr("Search fonts… (↑ ↓ to try, Enter to keep)")).desired_width(f32::INFINITY));
                if std::mem::take(&mut app.canvas.font_list_new) {
                    search.request_focus();
                }
                let filter = app.canvas.font_filter.to_lowercase();
                let fams = crate::fonts::families();
                let mut entries: Vec<(&str, &str)> = vec![("", tr("Default (built-in)"))];
                entries.extend(fams.iter().filter(|f| filter.is_empty() || f.to_lowercase().contains(&filter)).map(|f| (f.as_str(), f.as_str())));
                if search.changed() {
                    app.canvas.font_cursor = None;
                }
                let mut moved = false;
                let mut keep: Option<usize> = None;
                if search.has_focus() {
                    let (up, down, enter, esc) = ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp), i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown), i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                    let here = app.canvas.font_cursor.or_else(|| entries.iter().position(|(f, _)| *f == spec.family));
                    if up || down {
                        let n = entries.len();
                        let k = match here {
                            None => 0,
                            Some(k) if down => (k + 1).min(n - 1),
                            Some(k) => k.saturating_sub(1),
                        };
                        app.canvas.font_cursor = Some(k);
                        moved = true;
                    }
                    if enter {
                        keep = app.canvas.font_cursor.or(here);
                    }
                    if esc {
                        app.canvas.font_cursor = None;
                        app.canvas.font_list_open = false;
                    }
                } else if search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    // Escape: back to the font you had
                    app.canvas.font_cursor = None;
                    app.canvas.font_list_open = false;
                } else if search.lost_focus() {
                    // Enter, or clicking away, keeps the font tried with the arrow keys
                    keep = app.canvas.font_cursor;
                }
                if let Some(k) = keep.filter(|k| *k < entries.len()) {
                    spec.family = entries[k].0.to_string();
                    app.canvas.font_cursor = None;
                    app.canvas.font_list_open = false;
                }
                if let Some(k) = app.canvas.font_cursor.filter(|k| *k < entries.len()) {
                    app.canvas.font_hover = Some(crate::fonts::FontSpec { family: entries[k].0.to_string(), ..spec.clone() }.to_qt());
                }
                let cursor = app.canvas.font_cursor;
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("fontlist").max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
                        for (k, (fam, label)) in entries.iter().copied().enumerate() {
                            let r = ui.selectable_label(cursor.map(|c| c == k).unwrap_or(spec.family == fam), label);
                            if moved && cursor == Some(k) {
                                r.scroll_to_me(None);
                            }
                            if r.hovered() {
                                let hs = crate::fonts::FontSpec { family: fam.to_string(), ..spec.clone() };
                                app.canvas.font_hover = Some(hs.to_qt());
                            }
                            if r.clicked() {
                                spec.family = fam.to_string();
                                app.canvas.font_list_open = false;
                            }
                        }
                        if fams.is_empty() {
                            ui.label(tr("No installed fonts were found."));
                        }
                    });
                });
                ui.label(RichText::new(tr("Point at a font, or use ↑ / ↓, to preview it on the bed.")).size(11.0));
            }
            if spec != before {
                *font = spec.to_qt();
                redraw = true;
            }
            egui::Grid::new("textopts").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                ui.label(tr("Height"));
                redraw |= ui.add(u.len(height, 0.5, 500.0, 0.2)).changed();
                ui.end_row();
                ui.label(tr("Letter spacing"));
                redraw |= ui.add(u.len(&mut style.letter_spacing, -50.0, 200.0, 0.1)).changed();
                ui.end_row();
                ui.label(tr("Case"));
                egui::ComboBox::from_id_salt("textcase").selected_text(style.case.label()).show_ui(ui, |ui| {
                    for c in crate::model::TextCase::ALL {
                        redraw |= ui.selectable_value(&mut style.case, c, c.label()).changed();
                    }
                });
                ui.end_row();
                ui.label(tr("Weld letters"));
                redraw |= ui.checkbox(&mut style.weld, "").on_hover_text(tr("Merge overlapping letters into one outline so the laser doesn't burn the overlaps twice")).changed();
                ui.end_row();
                ui.label(tr("Variable text"));
                ui.horizontal(|ui| {
                    redraw |= ui
                        .checkbox(&mut style.variable, "")
                        .on_hover_text(tr("Fill in %0, %1… / {Column} from a .csv or .txt row, {serial}, {date} and {time}"))
                        .changed();
                    if ui.small_button(tr("Rows…")).on_hover_text(tr("Load the rows and choose the current one")).clicked() {
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("run_action"), crate::actions::Action::VariableText));
                    }
                });
                ui.end_row();
            });
            if style.variable {
                ui.label(RichText::new(tf!("Burns as: {0}", 0 = crate::vartext::resolve(text))).size(11.0));
            }
            // along a curve or around a circle
            let mut drop_path = false;
            if let Some(tp) = &mut style.path {
                ui.separator();
                ui.label(RichText::new(if tp.curve.len() < 2 { tr("Around a circle") } else { tr("Along a curve") }).strong());
                egui::Grid::new("textpath").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                    if tp.curve.len() < 2 {
                        ui.label(tr("Radius"));
                        redraw |= ui.add(u.len(&mut tp.radius, 0.5, 5000.0, 0.1)).changed();
                        ui.end_row();
                    }
                    ui.label(tr("Shift along"));
                    redraw |= ui.add(u.len(&mut tp.offset, -10_000.0, 10_000.0, 0.1)).on_hover_text(tr("Move the text along the curve from its middle")).changed();
                    ui.end_row();
                    ui.label(if tp.curve.len() < 2 { tr("Inside") } else { tr("Below the curve") });
                    redraw |= ui.checkbox(&mut tp.inside, "").on_hover_text(tr("Circle: letters inside it, along the bottom. Curve: letters hang below it")).changed();
                    ui.end_row();
                    ui.label(tr("Flip"));
                    redraw |= ui.checkbox(&mut tp.flip, "").on_hover_text(tr("Run the other way round, on the other side")).changed();
                    ui.end_row();
                });
                if ui.button(tr("Straighten")).on_hover_text(tr("Put the text back on a straight line")).clicked() {
                    drop_path = true;
                }
            }
            if drop_path {
                style.path = None;
                redraw = true;
            }
            // bent with the Warp tool: still text, the warp is redone as it changes
            if let Some(kind) = style.warp.as_ref().map(|w| w.kind) {
                ui.horizontal(|ui| {
                    ui.label(tf!("Warp: {0}", 0 = kind.label()));
                    if ui.button(tr("Remove warp")).on_hover_text(tr("Put the text back straight")).clicked() {
                        style.warp = None;
                        redraw = true;
                    }
                });
                ui.label(RichText::new(tr("To change the warp, choose Warp (Modify tab) with this text selected.")).size(11.0).weak());
            }
            if redraw {
                *backup = None;
                changed = true;
            }
            if backup.is_some() {
                ui.label(RichText::new(tr("Showing the outline saved in the project. Change any option to redraw it with the chosen font.")).size(11.0));
            }
        }
        ShapeKind::Bitmap { adjust, data, w, h } => {
            let sx = p2(app.doc.shapes[i].xform.a, app.doc.shapes[i].xform.b).len();
            let own_dpi = data.width as f64 / (*w * sx / 25.4).max(1e-6);
            ui.label(RichText::new(tf!("Image {0} × {1} px  ·  {2} DPI", 0 = data.width, 1 = data.height, 2 = format_args!("{:.0}", own_dpi))).size(11.5));
            let _ = h;
            // it burns at the layer's line interval: say so, and warn when the picture has far fewer dots
            if let Some(c) = app.doc.cut(app.doc.shapes[i].layer).filter(|c| c.mode == CutMode::Image) {
                let burn_dpi = 25.4 / c.interval.max(0.001);
                ui.label(RichText::new(tf!("Burns at {0} DPI (the layer's line interval)", 0 = format_args!("{:.0}", burn_dpi))).size(11.5));
                if own_dpi < burn_dpi / 2.0 {
                    ui.label(RichText::new(tf!("This picture has only {0} DPI at this size, so it's enlarged to burn and may look soft or blocky. Use a bigger picture, burn it smaller, or use a wider line interval.", 0 = format_args!("{:.0}", own_dpi))).size(11.0).color(Color32::from_rgb(220, 140, 40)));
                }
            }
            egui::Grid::new("img").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                ui.label(tr("Brightness"));
                changed |= ui.add(egui::Slider::new(&mut adjust.brightness, -100.0..=100.0)).changed();
                ui.end_row();
                ui.label(tr("Contrast"));
                changed |= ui.add(egui::Slider::new(&mut adjust.contrast, -100.0..=100.0)).changed();
                ui.end_row();
                ui.label(tr("Gamma"));
                changed |= ui.add(egui::Slider::new(&mut adjust.gamma, 0.2..=3.0)).changed();
                ui.end_row();
                ui.label(tr("Invert"));
                changed |= ui.checkbox(&mut adjust.invert, "").changed();
                ui.end_row();
                ui.label(tr("Dithering"));
                egui::ComboBox::from_id_salt("dither").selected_text(adjust.dither.label()).show_ui(ui, |ui| {
                    for d in Dither::ALL {
                        changed |= ui.selectable_value(&mut adjust.dither, d, d.label()).on_hover_text(d.hint()).changed();
                    }
                });
                ui.end_row();
                if adjust.dither == Dither::Halftone {
                    ui.label(tr("Lines per inch"));
                    changed |= ui.add(crate::settings::num(&mut adjust.halftone_lpi).range(1.0..=300.0).speed(0.5)).on_hover_text(tr("How many dots per inch along each line of the screen: fewer gives bigger, bolder dots")).changed();
                    ui.end_row();
                    ui.label(tr("Screen angle"));
                    changed |= ui.add(crate::settings::num(&mut adjust.halftone_angle).range(-90.0..=90.0).suffix("°")).on_hover_text(tr("The angle of the rows of dots (45° is usual)")).changed();
                    ui.end_row();
                }
                if adjust.dither == Dither::Slice3D {
                    ui.label(tr("Depth steps"));
                    changed |= ui.add(crate::settings::num(&mut adjust.slices).range(1..=255)).on_hover_text(tr("How many passes: each one burns the places dark enough for it, so black gets every pass and burns deepest")).changed();
                    ui.end_row();
                }
            });
            ui.label(RichText::new(adjust.dither.hint()).size(11.0));
            if adjust.dither == Dither::Slice3D {
                ui.label(RichText::new(tr("Each step burns at the layer's max power. Try a small test first: depth depends on the laser and the material, and diode lasers on wood mostly darken rather than carve.")).size(11.0));
            }
            ui.horizontal(|ui| {
                if ui.button(tr("Trace Image…")).clicked() {
                    app.trace.target = Some(app.doc.shapes[i].id);
                    app.trace.preview_for = None;
                    app.trace.layer = app.current_layer_for_vectors();
                    app.win_trace = true;
                }
                if ui.button(tr("AI Outline (MCP)…")).clicked() {
                    app.trace.target = Some(app.doc.shapes[i].id);
                    app.win_mcp = true;
                }
            });
        }
        ShapeKind::Group(ch) => {
            ui.label(tf!("{0} shapes inside. Ungroup to edit them one by one.", 0 = ch.len()));
        }
        ShapeKind::Path(pd) => {
            ui.label(tf!("{0} points, {1} segments", 0 = pd.verts.len(), 1 = pd.prims.len()));
            if ui.button(tr("Edit points")).clicked() {
                app.tool = Tool::Nodes;
            }
        }
        _ => {}
    }
    if changed {
        if !app.canvas.prop_drag {
            app.checkpoint();
            app.canvas.prop_drag = true;
        }
        app.doc.shapes[i].kind = kind;
        app.touch();
    }
    if layer != app.doc.shapes[i].layer {
        app.checkpoint();
        app.doc.shapes[i].set_layer(layer);
        app.doc.sync_cuts();
    }
    // a test square's own settings (in place of some of its layer's)
    let own = app.doc.shapes[i].cut;
    if !own.is_empty() {
        ui.separator();
        ui.label(RichText::new(tr("Own settings")).strong());
        ui.label(RichText::new(tf!("{0} (the rest from layer {1})", 0 = own.summary(), 1 = layer_name(app.doc.shapes[i].layer))).size(11.5));
        ui.horizontal(|ui| {
            if ui.button(tr("Save as material…")).on_hover_text(tr("This square burned the way you wanted? Keep its settings in your material library")).clicked() {
                let l = app.doc.shapes[i].layer;
                let base = app.doc.cut(l).cloned().unwrap_or_else(|| CutSetting::new(l));
                app.ask_save_material(own.apply(&base), own.pulse_width, None);
            }
            if ui.button(tr("Use the layer's")).on_hover_text(tr("Forget this shape's own settings: it burns like the rest of its layer")).clicked() {
                app.checkpoint();
                app.doc.shapes[i].cut = CutOverride::default();
                app.touch();
            }
        });
    }
}

/// The serial ports, and a button to look for them again.
fn port_choice(ui: &mut Ui, port: &mut String, ports: &mut Vec<String>) {
    egui::ComboBox::from_id_salt("port").selected_text(if port.is_empty() { tr("choose…").to_string() } else { port.clone() }).show_ui(ui, |ui| {
        if ports.is_empty() {
            ui.label(tr("No serial ports found"));
        }
        for p in ports.iter() {
            ui.selectable_value(port, p.clone(), p);
        }
    });
    if icon_button(ui, Icon::Refresh, 16.0).on_hover_text(tr("Look for ports again")).clicked() {
        *ports = Laser::ports();
    }
}

fn laser(ui: &mut Ui, app: &mut App, run: &mut Vec<Action>) {
    app.laser.poll();
    let col = theme::colors(ui.visuals().dark_mode);
    // job summary / preview
    if app.preview_on {
        if app.job.is_none() {
            app.job = Some(crate::gcode::build_job(&app.doc, &app.settings.device, None));
        }
        if let Some(job) = &app.job {
            ui.label(RichText::new(tr("Preview")).strong());
            // same summary as LightBurn's preview window
            ui.label(tf!("Cut distance: {0} (~{1})", 0 = long_len(app.settings.units, job.cut_length), 1 = fmt_time(job.cut_seconds)));
            ui.label(tf!("Rapid moves: {0} (~{1})", 0 = long_len(app.settings.units, job.travel_length), 1 = fmt_time(job.travel_seconds)));
            ui.label(RichText::new(tf!("Total time estimated: {0}", 0 = fmt_time(job.seconds))).strong());
            if job.skipped_outside > 0 {
                ui.label(RichText::new(tf!("{0} shape(s) outside the bed are left out of the job.", 0 = job.skipped_outside)).color(Color32::from_rgb(235, 90, 80)));
            }
            ui.horizontal(|ui| {
                let label = if app.preview_playing { tr("Pause preview") } else { tr("Play preview") };
                if ui.add(egui::Button::new(RichText::new(label).strong()).min_size(vec2(64.0, 26.0))).on_hover_text(tr("Animate the laser path on screen: nothing burns")).clicked() {
                    if !app.preview_playing && app.preview_t >= 0.999 {
                        app.preview_t = 0.0;
                    }
                    app.preview_playing = !app.preview_playing;
                }
                ui.add(egui::Slider::new(&mut app.preview_t, 0.0..=1.0).show_value(false));
            });
            ui.horizontal(|ui| {
                ui.label(tr("Speed"));
                for s in [1.0f32, 10.0, 50.0, 200.0] {
                    ui.selectable_value(&mut app.preview_speed, s, format!("{}×", s));
                }
            });
            ui.label(RichText::new(tf!("{0} of {1}", 0 = fmt_time(job.seconds * app.preview_t as f64), 1 = fmt_time(job.seconds))).size(11.0));
            ui.horizontal(|ui| {
                if ui.button(tr("Close preview")).clicked() {
                    app.preview_on = false;
                }
                let a = Action::StartHere;
                if app.enabled(a) && ui.button(a.label()).on_hover_text(app.tooltip(a)).clicked() {
                    run.push(a);
                }
                if ui.button(tr("Save G-code…")).clicked() {
                    run.push(Action::ExportGcode);
                }
            });
        }
        ui.separator();
    }
    ui.label(RichText::new(tr("Laser")).strong());
    let dev = &mut app.settings.device;
    if dev.controller == crate::gcode::Controller::Ruida {
        let talking = app.net_job.is_some();
        #[cfg(not(target_arch = "wasm32"))]
        ui.add_enabled_ui(!talking, |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut dev.ruida_usb, false, tr("Network"));
                if ui.radio_value(&mut dev.ruida_usb, true, tr("USB cable")).clicked() {
                    app.ports = Laser::ports();
                }
            });
        });
        ui.add_enabled_ui(!talking, |ui| {
            ui.horizontal(|ui| {
                if dev.ruida_usb {
                    ui.label(tr("Port"));
                    port_choice(ui, &mut dev.port, &mut app.ports);
                } else {
                    ui.label(tr("Ruida IP"));
                    ui.add(egui::TextEdit::singleline(&mut dev.ip).hint_text("192.168.1.100").desired_width(130.0));
                }
            });
        });
        if let Some(r) = &app.net_job {
            use crate::ruida::State;
            if !r.sent.load(std::sync::atomic::Ordering::SeqCst) {
                let p = r.progress.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0;
                ui.add(egui::ProgressBar::new(p).text(tf!("Sending {0}%", 0 = format_args!("{:.0}", p * 100.0))));
            } else if let Some(l) = r.live.lock().ok().and_then(|l| l.clone()) {
                let state = match l.state {
                    State::Idle => tr("Idle"),
                    State::Running => tr("Running"),
                    State::Paused => tr("Paused"),
                    State::Moving => tr("Moving"),
                };
                ui.label(format!("{state}   X {:.2}  Y {:.2}", l.x, l.y));
            }
        }
        ui.horizontal(|ui| {
            for (a, label, tip) in [
                (Action::LaserHome, tr("Home"), tr("Send the head to the laser's home corner")),
                (Action::LaserFrame, tr("Frame"), tr("Go once around the job with the laser off")),
                (Action::LaserStart, tr("Start"), tr("Send the job; the laser burns it")),
            ] {
                if ui.add_enabled(app.enabled(a), egui::Button::new(label)).on_hover_text(tip).clicked() {
                    run.push(a);
                }
            }
        });
        ui.horizontal(|ui| {
            let on = app.enabled(Action::LaserPause);
            if ui.add_enabled(on, egui::Button::new(tr("Pause"))).clicked() {
                run.push(Action::LaserPause);
            }
            // its own button: the laser can also be paused and resumed at its panel, so BurnCraft can't tell which it needs
            if ui.add_enabled(on, egui::Button::new(tr("Resume"))).clicked() {
                app.ruida_ask(crate::ruida::Ask::Resume);
            }
            if ui.add_enabled(on, egui::Button::new(tr("Stop"))).clicked() {
                run.push(Action::LaserStop);
            }
        });
        ui.colored_label(Color32::from_rgb(230, 150, 60), if app.settings.device.ruida_usb {
            tr("Not yet tested on a real Ruida laser: Frame first, start at low power on scrap, and stay at the laser's own Stop button. Stop here goes over the USB cable and may not get through.")
        } else {
            tr("Not yet tested on a real Ruida laser: Frame first, start at low power on scrap, and stay at the laser's own Stop button. Stop here goes over the network and may not get through.")
        });
        ui.label(RichText::new(if app.settings.device.ruida_usb {
            tr("Start sends the job over the USB cable. The laser burns it by itself, also after BurnCraft is closed. Save G-code makes an .rd file for a USB stick.")
        } else {
            tr("Start sends the job over the network (UDP 50200). Save G-code makes an .rd file for a USB stick.")
        }).size(11.0).color(col.weak));
        return;
    }
    if dev.controller == crate::gcode::Controller::BambuR1 {
        let r = &mut dev.r1;
        let warn = Color32::from_rgb(230, 150, 60);
        ui.colored_label(warn, tr("Experimental: not yet tested on a real R1. Check the job in Bambu Suite, start at low power on scrap, and stay with the laser."));
        ui.add_space(4.0);
        let import = ui.button(if r.profile.is_some() { tr("Update Bambu's profile…") } else { tr("Import Bambu's profile…") }).on_hover_text(tr("The R1 profile for LightBurn (.lbvendor) from Bambu's wiki, \"Starting an R1 Job via LightBurn Slicing\". It holds the machine's own start and end commands.")).clicked();
        ui.hyperlink_to(tr("Get it from Bambu's wiki"), crate::r1::WIKI_URL);
        if r.profile.is_some() {
            ui.add_space(4.0);
            ui.label(RichText::new(tr("Focus height")).strong());
            ui.radio_value(&mut r.focus.measured, false, tr("From the material, lying on the slats"));
            ui.radio_value(&mut r.focus.measured, true, tr("Measured in Bambu Suite (more exact)"));
            ui.horizontal(|ui| {
                if r.focus.measured {
                    ui.label(tr("Measured distance"));
                    ui.add(crate::settings::num(&mut r.focus.distance).range(0.0..=80.0).speed(0.05).suffix(" mm"));
                } else {
                    ui.label(tr("Thickness"));
                    ui.add(crate::settings::num(&mut r.focus.thickness).range(0.0..=80.0).speed(0.05).suffix(" mm"));
                }
            });
            match r.z() {
                Ok(z) => ui.label(RichText::new(tf!("Burns at Z {z}", z = format_args!("{:.2}", z))).color(col.weak)),
                Err(e) => ui.colored_label(warn, e),
            };
            if ui.add_enabled(app.enabled(Action::ExportGcode), egui::Button::new(tr("Save G-code…"))).clicked() {
                run.push(Action::ExportGcode);
            }
        }
        ui.label(RichText::new(tr("In Bambu Suite: File → Import → Send Print File, then press the button on the R1. Flat jobs only: use Bambu Suite for rotary, camera and conveyor jobs.")).size(11.0).color(col.weak));
        ui.hyperlink_to(tr("Tried it? Tell us how it went"), crate::dialogs::TEST_REPORT_URL);
        if import {
            let now = ui.input(|i| i.time);
            app.pick_file(crate::app::Pick::Lbdev, tr("Bambu's R1 profile"), &["lbvendor", "lbzip", "lbdev"], now);
        }
        return;
    }
    if dev.controller == crate::gcode::Controller::EzCad2 {
        ui.label(tf!("{0} galvo, {1} {2} lens, over USB", 0 = dev.galvo.source.label(), 1 = crate::geom::fmt_num(app.settings.units.round(dev.galvo.lens)), 2 = app.settings.units.suffix()));
        #[cfg(not(usb_lasers))]
        ui.colored_label(egui::Color32::from_rgb(230, 150, 60), tr("USB lasers aren't supported on this system yet."));
        #[cfg(usb_lasers)]
        {
            if let Some(r) = &app.usb_job {
                let p = r.progress.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0;
                ui.add(egui::ProgressBar::new(p).text(if p < 1.0 { tf!("Sending {0}%", 0 = format_args!("{:.0}", p * 100.0)) } else { tr("Working…").to_string() }));
            }
            ui.horizontal(|ui| {
                for (a, label, tip) in [
                    (Action::LaserFrame, tr("Frame"), tr("Trace the job's outline with the red pointer")),
                    (Action::LaserStart, tr("Start"), tr("Mark the job")),
                    (Action::LaserStop, tr("Stop"), tr("Stop marking or framing")),
                ] {
                    if ui.button(label).on_hover_text(tip).clicked() {
                        run.push(a);
                    }
                }
            });
        }
        ui.label(RichText::new(tr("The work area is the lens field. Layer speed, power and frequency (Hz) are used. Set the source, lens, orientation and correction file in Settings. Not yet tested on a real machine: start at low power.")).size(11.0).color(col.weak));
        return;
    }
    if dev.controller == crate::gcode::Controller::K40Nano {
        ui.label(tf!("K40 with a {0} board, over USB", 0 = dev.board));
        #[cfg(not(usb_lasers))]
        ui.colored_label(egui::Color32::from_rgb(230, 150, 60), tr("USB lasers aren't supported on this system yet; Save G-code still makes .egv files."));
        #[cfg(usb_lasers)]
        {
            if let Some(r) = &app.usb_job {
                let p = r.progress.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0;
                ui.add(egui::ProgressBar::new(p).text(if p < 1.0 { tf!("Sending {0}%", 0 = format_args!("{:.0}", p * 100.0)) } else { tr("Burning…").to_string() }));
            }
            ui.horizontal(|ui| {
                for (a, label) in [(Action::LaserHome, tr("Home")), (Action::LaserFrame, tr("Frame")), (Action::LaserStart, tr("Start")), (Action::LaserStop, tr("Stop"))] {
                    if ui.button(label).clicked() {
                        run.push(a);
                    }
                }
                if ui.button(tr("Unlock rail")).on_hover_text(tr("Let the head be moved by hand")).clicked() {
                    app.usb_job = Some(crate::k40::usb::command("IS2P", tr("Rail unlocked: the head can be moved by hand").into()));
                }
            });
        }
        ui.label(RichText::new(tr("Home before the first job: jobs start from the back-left corner. Set the power with the knob on the laser; layer speeds are used, layer power isn't. Save G-code makes an .egv file.")).size(11.0).color(col.weak));
        return;
    }
    ui.horizontal(|ui| {
        ui.label(tr("Port"));
        #[cfg(not(target_arch = "wasm32"))]
        port_choice(ui, &mut dev.port, &mut app.ports);
        // The browser has no port names: ask it which USB serial adapter to use, then remember that one.
        #[cfg(target_arch = "wasm32")]
        {
            let chosen = crate::laser_web::port_label();
            ui.label(if chosen.is_empty() { tr("none chosen").to_string() } else { chosen });
            if ui.button(tr("Choose port…")).on_hover_text(tr("Pick the laser's USB serial adapter (Chrome or Edge)")).clicked() {
                crate::laser_web::choose_port();
            }
        }
    });
    #[cfg(target_arch = "wasm32")]
    if !crate::laser_web::supported() {
        ui.colored_label(Color32::from_rgb(230, 150, 60), tr("This browser has no Web Serial: connect from Chrome or Edge on a computer."));
    } else {
        ui.colored_label(Color32::from_rgb(230, 150, 60), tr("Experimental: controlling a laser from the browser is new and little tested. Stay with the laser and keep its emergency stop or power switch within reach."))
            .on_hover_text(tr("If this tab is closed or reloaded, the browser crashes, or the computer goes to sleep during a job, the laser stops getting commands and may stop with the beam still on. Keep the tab open and the computer awake until the job ends, and be ready to switch the laser off. For long jobs, the desktop app is the safer choice."));
    }
    ui.horizontal(|ui| {
        ui.label(tr("Baud"));
        egui::ComboBox::from_id_salt("baud").selected_text(dev.baud.to_string()).show_ui(ui, |ui| {
            for b in [9600, 57600, 115200, 230400, 250000] {
                ui.selectable_value(&mut dev.baud, b, b.to_string());
            }
        });
        let label = if app.laser.connected { tr("Disconnect") } else { tr("Connect") };
        #[cfg(target_arch = "wasm32")]
        let can_connect = app.laser.connected || !crate::laser_web::port_label().is_empty();
        #[cfg(not(target_arch = "wasm32"))]
        let can_connect = app.laser.connected || !dev.port.is_empty();
        if ui.add_enabled(can_connect, egui::Button::new(label)).clicked() {
            run.push(Action::LaserConnect);
        }
    });
    let state_color = if app.laser.connected { Color32::from_rgb(70, 200, 110) } else { col.weak };
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 5.0, state_color);
        ui.label(RichText::new(format!("{}   X {:.2}  Y {:.2}{}", tr(&app.laser.state), app.laser.reported.0, app.laser.reported.1, if app.settings.device.has_z { format!("  Z {:.2}", app.laser.z) } else { String::new() })).color(state_color));
    });
    let (sent, total) = app.laser.progress;
    let now = ui.input(|i| i.time);
    if let Some((est, elapsed, remaining, frac)) = crate::app::job_timing(app, now) {
        let done = total > 0 && sent >= total;
        ui.add(egui::ProgressBar::new(frac as f32).text(format!("{:.0}%", frac * 100.0)));
        egui::Grid::new("job_time").num_columns(2).spacing(vec2(10.0, 2.0)).show(ui, |ui| {
            ui.label(tr("Estimated"));
            ui.label(fmt_time(est));
            ui.end_row();
            ui.label(tr("Elapsed time"));
            ui.label(fmt_time(elapsed));
            ui.end_row();
            ui.label(tr("Remaining"));
            ui.label(if done { tr("finishing…").to_string() } else { tf!("about {0}", 0 = fmt_time(remaining)) });
            ui.end_row();
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    } else if let Some(at) = app.unfinished.as_ref().map(|u| u.stopped_at) {
        ui.horizontal_wrapped(|ui| {
            ui.label(tf!("The last job stopped at about {0}%.", 0 = format_args!("{:.0}", at * 100.0)));
            if ui.button(tr("Continue it…")).on_hover_text(tr("Shows in the preview where it stopped. Nothing burns yet.")).clicked() {
                app.show_unfinished();
            }
        });
    } else if let Some(t) = app.job_finished_after {
        ui.label(RichText::new(tf!("Last job finished in {0}", 0 = fmt_time(t))).color(Color32::from_rgb(70, 200, 110)));
    } else if total > 0 {
        ui.add(egui::ProgressBar::new(sent as f32 / total as f32).text(tf!("{sent} / {total} lines", sent = sent, total = total)));
    }
    ui.add_space(4.0);
    // jog pad
    ui.label(RichText::new(tr("Move")).strong());
    let step = app.jog_step;
    let mut jog: Option<(f64, f64)> = None;
    egui::Grid::new("jog").spacing(vec2(4.0, 4.0)).show(ui, |ui| {
        ui.label("");
        if jog_button(ui, Icon::ArrowUp).clicked() {
            jog = Some((0.0, step));
        }
        ui.label("");
        ui.end_row();
        if jog_button(ui, Icon::ArrowLeft).clicked() {
            jog = Some((-step, 0.0));
        }
        if jog_button(ui, Icon::Home).on_hover_text(if app.settings.device.controller.is_marlin() { tr("Home (G28)") } else { tr("Home ($H)") }).clicked() {
            run.push(Action::LaserHome);
        }
        if jog_button(ui, Icon::ArrowRight).clicked() {
            jog = Some((step, 0.0));
        }
        ui.end_row();
        ui.label("");
        if jog_button(ui, Icon::ArrowDown).clicked() {
            jog = Some((0.0, -step));
        }
        ui.label("");
        ui.end_row();
    });
    ui.horizontal(|ui| {
        ui.label(tr("Step"));
        for s in [0.1, 1.0, 10.0, 50.0] {
            ui.selectable_value(&mut app.jog_step, s, fmt_num(s));
        }
        ui.label("mm");
    });
    if let Some((dx, dy)) = jog {
        let now = ui.input(|i| i.time);
        app.jog(dx, dy, now);
    }
    if app.settings.device.has_z {
        z_buttons(ui, app);
    }
    if app.settings.device.controller == crate::gcode::Controller::Snapmaker2 && app.settings.device.snap_module.has_crosshair() {
        ui.horizontal(|ui| {
            ui.label(tr("Crosshair"));
            let can = app.laser.connected && !app.job_running();
            for (label, on) in [(tr("On"), 1), (tr("Off"), 0)] {
                if ui.add_enabled(can, egui::Button::new(label)).on_hover_text(tr("The module's red cross. It can be a little beside the place where the laser burns.")).clicked() {
                    app.laser.send(crate::laser::Cmd::Send(vec![format!("M2002 T3 P{on}")]));
                }
            }
        });
    }
    job_start(ui, app);
    // Frame (nothing burns) kept apart from the controls that fire the laser
    ui.horizontal(|ui| {
        let a = Action::LaserFrame;
        if ui.add_enabled(app.enabled(a), egui::Button::new(a.label())).on_hover_text(app.tooltip(a)).clicked() {
            run.push(a);
        }
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(10.0);
        for a in [Action::LaserStart, Action::LaserPause, Action::LaserStop] {
            let b = if a == Action::LaserStart {
                egui::Button::new(RichText::new(tr("Start")).strong().color(Color32::WHITE)).fill(Color32::from_rgb(200, 70, 30))
            } else {
                egui::Button::new(a.label())
            };
            if ui.add_enabled(app.enabled(a), b).on_hover_text(app.tooltip(a)).clicked() {
                run.push(a);
            }
        }
    });
    ui.horizontal(|ui| {
        if ui.button(tr("Set origin here")).on_hover_text(tr("G92 X0 Y0: jobs start from where the head is now. BurnCraft still keeps them on the bed if the laser was homed first.")).clicked() {
            app.set_origin_here(ui.input(|i| i.time));
        }
        if app.laser.g92 && ui.button(tr("Clear origin")).on_hover_text(tr("Back to the laser's own zero (Settings → Laser → Origin)")).clicked() {
            app.clear_origin(ui.input(|i| i.time));
        }
        if !app.settings.device.controller.is_marlin() && ui.button(tr("Unlock")).on_hover_text(tr("$X — clear an alarm")).clicked() {
            app.laser.send(Cmd::Send(vec!["$X".into()]));
        }
    });
    ui.separator();
    ui.label(RichText::new(tr("Console")).strong());
    egui::ScrollArea::vertical().id_salt("console").max_height(140.0).stick_to_bottom(true).show(ui, |ui| {
        for l in &app.laser.console {
            ui.label(RichText::new(l).monospace().size(11.0));
        }
    });
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut app.console_input).hint_text(tr("Type a command, e.g. $$")).desired_width(180.0));
        if (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || ui.button(tr("Send")).clicked() {
            let cmd = std::mem::take(&mut app.console_input);
            if !cmd.trim().is_empty() {
                app.laser.log(format!("> {cmd}"));
                app.laser.send(Cmd::Send(vec![cmd]));
            }
        }
    });
    macro_buttons(ui, app);
}

/// Up and down, for lasers whose controller moves the head's height (to set the focus).
fn z_buttons(ui: &mut Ui, app: &mut App) {
    let job_running = app.laser.progress.1 > 0 && app.laser.progress.0 < app.laser.progress.1;
    let on = app.laser.connected && !job_running;
    let step = app.z_step;
    ui.horizontal(|ui| {
        ui.label("Z");
        for (label, dz, tip) in [(tr("Up"), step, tr("Raise the head (Z+)")), (tr("Down"), -step, tr("Lower the head (Z−). BurnCraft doesn't know how much room there is: use small steps near the work."))] {
            let why = if job_running { tr("Not during a job") } else { tr("Connect the laser first") };
            if ui.add_enabled(on, egui::Button::new(label)).on_hover_text(tip).on_disabled_hover_text(why).clicked() {
                app.jog_z(dz);
            }
        }
        ui.add_space(6.0);
        for s in [0.1, 0.5, 1.0, 5.0] {
            ui.selectable_value(&mut app.z_step, s, fmt_num(s));
        }
        ui.label("mm");
    });
}

/// The machine's own G-code buttons under the console, and a small editor for them.
fn macro_buttons(ui: &mut Ui, app: &mut App) {
    let job_running = app.laser.progress.1 > 0 && app.laser.progress.0 < app.laser.progress.1;
    let connected = app.laser.connected;
    ui.separator();
    ui.label(RichText::new(tr("Macros")).strong());
    ui.horizontal_wrapped(|ui| {
        let mut to_send: Option<(String, Vec<String>)> = None;
        for m in &app.settings.device.macros {
            let lines = m.lines();
            let not_now = m.not_during_job();
            let allowed = connected && !lines.is_empty() && (!job_running || (m.during_job && not_now.is_none()));
            let name = if m.name.trim().is_empty() { "(unnamed)" } else { m.name.trim() };
            let tip = if lines.is_empty() { tr("Empty: add G-code in Edit macros").to_string() } else { lines.join("\n") };
            let r = ui
                .add_enabled(allowed, egui::Button::new(name))
                .on_hover_text(tip)
                .on_disabled_hover_text(if !connected {
                    tr("Connect the laser first").to_string()
                } else if job_running && !m.during_job {
                    tr("Blocked while a job is running (tick \"Allow during a job\" in Edit macros to change that)").into()
                } else {
                    match &not_now {
                        Some(l) if job_running => tf!("Can't run during a job: \"{l}\" could spoil the burn. Only M commands such as M8 and M9 can.", l = l),
                        _ => tr("Nothing to send: add G-code in Edit macros").into(),
                    }
                });
            if r.clicked() {
                to_send = Some((name.to_string(), lines));
            }
        }
        if let Some((name, lines)) = to_send {
            app.laser.log(format!("> [{name}]"));
            for l in &lines {
                app.laser.log(format!("> {l}"));
            }
            // during a job it goes ahead of the rest of the job, not after it
            app.laser.send(if job_running { Cmd::SendNow(lines) } else { Cmd::Send(lines) });
        }
    });
    let before = app.settings.device.macros.clone();
    egui::CollapsingHeader::new(tr("Edit macros")).id_salt("edit_macros").show(ui, |ui| {
        let macros = &mut app.settings.device.macros;
        let (mut remove, mut up): (Option<usize>, Option<usize>) = (None, None);
        let n = macros.len();
        for (i, m) in macros.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut m.name).hint_text(tr("Button name")).desired_width(110.0));
                    if ui.add_enabled(i > 0, egui::Button::new("↑").small()).on_hover_text(tr("Move earlier")).clicked() {
                        up = Some(i);
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new("↓").small()).on_hover_text(tr("Move later")).clicked() {
                        up = Some(i + 1);
                    }
                    if ui.add(egui::Button::new("✕").small()).on_hover_text(tr("Delete this macro")).clicked() {
                        remove = Some(i);
                    }
                });
                ui.add(egui::TextEdit::multiline(&mut m.gcode).hint_text(tr("G-code, one command per line, e.g. M8")).code_editor().desired_rows(2).desired_width(f32::INFINITY));
                ui.checkbox(&mut m.during_job, tr("Allow during a job")).on_hover_text(tr("Off by default: a stray move in the middle of a burn ruins the work. Turn on for harmless ones such as air assist. Only M commands that leave the head and the beam alone can run then."));
            });
            ui.add_space(4.0);
        }
        if let Some(i) = up {
            macros.swap(i - 1, i);
        }
        if let Some(i) = remove {
            macros.remove(i);
        }
        if ui.button(tr("+ Add macro")).clicked() {
            macros.push(crate::gcode::Macro { name: tr("New macro").into(), ..Default::default() });
        }
        ui.label(RichText::new(tr("Macros belong to this laser. Blank lines and lines starting with ; are skipped.")).size(11.0));
    });
    // saved once typing has finished, not on every key
    let dirty_id = ui.make_persistent_id("macros_unsaved");
    if app.settings.device.macros != before {
        ui.data_mut(|d| d.insert_temp(dirty_id, true));
    }
    if ui.data(|d| d.get_temp::<bool>(dirty_id).unwrap_or(false)) && !ui.input(|i| i.pointer.any_down()) && !ui.ctx().egui_wants_keyboard_input() {
        ui.data_mut(|d| d.insert_temp(dirty_id, false));
        app.save_settings(ui.input(|i| i.time));
    }
}

/// Start from: where Frame, Start and Save G-code put the job on the laser.
fn job_start(ui: &mut Ui, app: &mut App) {
    use crate::gcode::{Family, StartFrom};
    let gcode_laser = app.settings.device.controller.family() == Family::GCode;
    let mut js = app.settings.job_start;
    ui.horizontal(|ui| {
        ui.label(tr("Start from"));
        ui.add_enabled_ui(gcode_laser, |ui| {
            egui::ComboBox::from_id_salt("start_from").selected_text(js.from.label()).show_ui(ui, |ui| {
                for f in StartFrom::ALL {
                    ui.selectable_value(&mut js.from, f, f.label());
                }
            });
        })
        .response
        .on_hover_text(
            tr("Absolute coordinates: the job burns where it sits on the bed in BurnCraft.\nUser origin: the job's anchor point goes to a point you save.\nCurrent position: the job's anchor point goes where the head is now (a saved G-code file starts from wherever the head is when it runs)."),
        );
    });
    if !gcode_laser {
        ui.label(RichText::new(tr("This laser always burns at the design's position on the bed.")).size(11.0));
    } else if js.from != StartFrom::Absolute {
        ui.horizontal(|ui| {
            ui.label(tr("Job anchor"));
            anchor_picker(ui, &mut js.anchor, tr("The job's {} goes to the start point"));
        });
        if js.from == StartFrom::UserOrigin {
            let u = app.settings.units;
            ui.horizontal(|ui| {
                ui.label("X");
                ui.add(u.len(&mut js.user_origin.0, -10_000.0, 10_000.0, 0.1));
                ui.label("Y");
                ui.add(u.len(&mut js.user_origin.1, -10_000.0, 10_000.0, 0.1));
                let homed = app.laser.connected && app.laser.homed && app.laser.origin.is_some();
                let r = ui.add_enabled(homed, egui::Button::new(tr("Here"))).on_hover_text(tr("Save the head's position as the user origin")).on_disabled_hover_text(tr("Connect and home the laser first, so BurnCraft knows where the head is on the bed"));
                if r.clicked() {
                    let o = app.laser.origin.unwrap_or((0.0, 0.0));
                    let pos = app.laser.pos;
                    js.user_origin = if app.laser.machine_pos { pos } else { (pos.0 + o.0, pos.1 + o.1) };
                }
            });
        }
        if js.from == StartFrom::CurrentPosition && !(app.laser.homed && app.laser.origin.is_some()) {
            ui.label(RichText::new(tr("Not homed: BurnCraft can only check that the job is no bigger than the bed. Frame it first.")).size(11.0).color(Color32::from_rgb(220, 140, 40)));
        }
    }
    // saved once a drag or typing has finished, not on every frame of it
    let dirty_id = egui::Id::unique("job_start_unsaved");
    if js != app.settings.job_start {
        app.settings.job_start = js;
        app.job = None;
        ui.data_mut(|d| d.insert_temp(dirty_id, true));
    }
    if ui.data(|d| d.get_temp::<bool>(dirty_id).unwrap_or(false)) && !ui.input(|i| i.pointer.any_down()) && !ui.ctx().egui_wants_keyboard_input() {
        ui.data_mut(|d| d.insert_temp(dirty_id, false));
        app.save_settings(ui.input(|i| i.time));
    }
}

pub fn bottom_bar(ui: &mut Ui, app: &mut App) {
    let col = theme::colors(ui.visuals().dark_mode);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let size = if ui.available_width() < 900.0 { 16.0 } else { 20.0 };
        egui::ScrollArea::horizontal().id_salt("palette").max_width(ui.available_width() - 460.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                for l in 0..COLOR_LAYERS + 2 {
                    let resp = swatch(ui, l, size, app.current_layer == l);
                    if l >= COLOR_LAYERS {
                        ui.painter().text(resp.rect.center(), egui::Align2::CENTER_CENTER, layer_name(l), egui::FontId::proportional(9.0), Color32::BLACK);
                    }
                    let resp = resp.on_hover_text(tf!("{0} — click to put the selection on this layer", 0 = layer_name(l)));
                    if resp.clicked() {
                        app.assign_layer(l);
                    }
                }
            });
        });
        // right to left: the snap buttons sit at the far right so they never move; the zoom and the cursor
        // position (which comes and goes) are to their left
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut sg = app.settings.snap_grid;
            if ui.toggle_value(&mut sg, tr("Grid snap")).changed() {
                app.settings.snap_grid = sg;
            }
            let mut sp = app.settings.snap_points;
            if ui.toggle_value(&mut sp, tr("Smart guides")).on_hover_text(tr("Snap to endpoints, midpoints and centers; line up horizontally/vertically with points you rest on; parallel/perpendicular to lines you rest on")).changed() {
                app.settings.snap_points = sp;
            }
            ui.label(RichText::new(format!("{:.0}%", app.view.zoom / 3.78 * 100.0)).color(col.weak)).on_hover_text(tr("Zoom (100% ≈ real size on a 96 DPI screen)"));
            let u = app.settings.units;
            if let Some(w) = app.canvas.hover_world {
                // counted from the laser's zero (Settings → Laser → Origin)
                let w = crate::gcode::Axes::of(&app.settings.device, false).to_laser(w);
                ui.label(RichText::new(format!("X {:>8.2}  Y {:>8.2} {}", w.x * u.factor(), w.y * u.factor(), u.suffix())).monospace().color(col.weak));
            }
        });
    });
    ui.horizontal(|ui| {
        let now = ui.input(|i| i.time);
        if let Some((_, elapsed, remaining, frac)) = crate::app::job_timing(app, now) {
            ui.label(RichText::new(tf!("Burning {0}% · {1} elapsed · about {2} left", 0 = format_args!("{:.0}", frac * 100.0), 1 = fmt_time(elapsed), 2 = fmt_time(remaining))).size(11.5).color(ACCENT));
            ui.separator();
        }
        ui.label(RichText::new(app.tool.hint()).size(11.5).color(col.weak));
    });
}

/// Project tabs along the bottom edge (like Onshape). Returns a tab to close, if asked.
pub fn project_tabs(ui: &mut Ui, app: &mut App) -> Option<usize> {
    let col = theme::colors(ui.visuals().dark_mode);
    let mut switch = None;
    let mut close = None;
    let mut dup = None;
    let mut new_tab = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for i in 0..app.tabs.len() {
            let (name, dirty) = app.tab_title(i);
            let active = i == app.active_tab;
            let text = format!("{}{}", if dirty { "• " } else { "" }, name);
            let fill = if active { col.bed } else { col.panel };
            egui::Frame::NONE.fill(fill).corner_radius(egui::CornerRadius { nw: 0, ne: 0, sw: 6, se: 6 }).stroke(Stroke::new(1.0, if active { ACCENT } else { col.border })).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    // renaming happens right in the tab: Rename… (right-click) or double-click turns the name into a
                    // text box; Enter or clicking elsewhere keeps it, Escape cancels
                    if let Some((j, buf)) = app.tab_rename.as_mut().filter(|(j, _)| *j == i) {
                        let _ = j;
                        let te = ui.add(egui::TextEdit::singleline(buf).desired_width(140.0).font(egui::TextStyle::Body));
                        if !te.has_focus() && !te.lost_focus() {
                            te.request_focus();
                        }
                        let esc = ui.input(|k| k.key_pressed(egui::Key::Escape));
                        if esc {
                            app.tab_rename = None;
                        } else if te.lost_focus() {
                            let name = buf.clone();
                            app.rename_tab(i, &name);
                            app.tab_rename = None;
                        }
                        return;
                    }
                    let r = ui.add(egui::Label::new(RichText::new(text).color(if active { col.text } else { col.weak })).sense(Sense::click())).on_hover_text(tr("Double-click or right-click to rename"));
                    if r.clicked() {
                        switch = Some(i);
                    }
                    if r.double_clicked() {
                        app.tab_rename = Some((i, app.tab_title(i).0));
                    }
                    // the same menu as LightBurn's page tabs: Insert, Duplicate, Rename…, —, Remove
                    r.context_menu(|ui| {
                        if ui.button(tr("New Tab")).clicked() {
                            new_tab = true;
                            ui.close();
                        }
                        if ui.button(tr("Duplicate Tab")).clicked() {
                            dup = Some(i);
                            ui.close();
                        }
                        if ui.button(tr("Rename Tab…")).on_hover_text(tr("Leave blank for the file name / default name")).clicked() {
                            app.tab_rename = Some((i, app.tab_title(i).0));
                            ui.close();
                        }
                        ui.separator();
                        if ui.add_enabled(app.tabs.len() > 1, egui::Button::new(tr("Close Tab"))).clicked() {
                            close = Some(i);
                            ui.close();
                        }
                    });
                    if app.tabs.len() > 1 && ui.add(egui::Button::new(RichText::new("×").size(12.0)).frame(false)).on_hover_text(tr("Close tab")).clicked() {
                        close = Some(i);
                    }
                });
            });
        }
        if ui.add(egui::Button::new(RichText::new("+").size(14.0)).frame(false)).on_hover_text(tr("New project tab (copy and paste works between tabs)")).clicked() {
            app.new_tab(None);
        }
    });
    if new_tab {
        app.new_tab(None);
    }
    if let Some(i) = switch {
        app.switch_tab(i);
    }
    if let Some(i) = dup {
        app.switch_tab(i);
        let d = app.doc.clone();
        app.new_tab(Some(d));
    }
    close
}

pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(size + 6.0, size + 6.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 4.0, theme::colors(ui.visuals().dark_mode).hover);
    }
    crate::icons::paint(ui.painter(), r.shrink(3.0), icon, &crate::ribbon::pal(ui, false, true));
    resp
}

fn jog_button(ui: &mut Ui, icon: Icon) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(44.0, 34.0), Sense::click());
    let c = theme::colors(ui.visuals().dark_mode);
    ui.painter().rect_filled(r, 6.0, if resp.hovered() { c.hover } else { ui.visuals().widgets.inactive.bg_fill });
    crate::icons::paint(ui.painter(), egui::Rect::from_center_size(r.center(), vec2(20.0, 20.0)), icon, &crate::ribbon::pal(ui, false, true));
    resp
}

/// A number field with − / + buttons; the mouse wheel over it and ↑/↓ while it has focus also step it.
/// Shift = 10× steps, Ctrl = ÷10. Returns true while it's being changed continuously (drag/scroll).
fn num_field(ui: &mut Ui, id: &str, v: &mut f64, step: f64, suffix: &str, min: Option<f64>) -> bool {
    let mut busy = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let mods = ui.input(|i| i.modifiers);
        let k = if mods.shift { 10.0 } else if mods.ctrl || mods.command { 0.1 } else { 1.0 };
        let st = step * k;
        let lo = min.unwrap_or(f64::NEG_INFINITY);
        if ui.add(egui::Button::new("−").min_size(vec2(22.0, 22.0)).sense(Sense::CLICK)).clicked() {
            *v = (*v - st).max(lo);
        }
        let resp = ui.add(crate::settings::num(v).speed(st * 0.5).max_decimals(3).suffix(suffix).range(lo..=f64::INFINITY)).on_hover_text(tr("Scroll or use ↑/↓ to adjust"));
        ui.push_id(id, |_| {});
        if ui.add(egui::Button::new("+").min_size(vec2(22.0, 22.0)).sense(Sense::CLICK)).clicked() {
            *v += st;
        }
        if resp.hovered() {
            let sc = ui.input(|i| i.smooth_scroll_delta.y);
            if sc.abs() > 0.0 {
                // one step per notch of the wheel (smooth scrolling arrives spread over frames)
                let acc_id = egui::Id::unique(("num_scroll", id));
                let acc = ui.ctx().data_mut(|d| {
                    let a = d.get_temp_mut_or_default::<f32>(acc_id);
                    *a += sc;
                    let out = *a;
                    if out.abs() >= 30.0 {
                        *a = 0.0;
                    }
                    out
                });
                if acc.abs() >= 30.0 {
                    *v = (*v + st * acc.signum() as f64).max(lo);
                }
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
                busy = true;
            }
        }
        if resp.has_focus() {
            let (up, down) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown)));
            if up {
                *v += st;
            }
            if down {
                *v = (*v - st).max(lo);
            }
        }
        busy |= resp.dragged();
    });
    busy
}

/// A long distance (a job's cut length) in the chosen units, whole mm or inches to one decimal.
fn long_len(u: crate::settings::Units, mm: f64) -> String {
    match u {
        crate::settings::Units::Mm => format!("{mm:.0} mm"),
        crate::settings::Units::Inch => format!("{:.1} in", mm / 25.4),
    }
}

/// A small 3 × 3 grid of dots to choose a point of a box. `what` says what it's for, with `{}` for the
/// point's name. True when changed.
fn anchor_picker(ui: &mut Ui, anchor: &mut [u8; 2], what: &str) -> bool {
    let size = 13.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(size * 3.0, size * 3.0), Sense::click());
    let col = theme::colors(ui.visuals().dark_mode);
    ui.painter().rect_stroke(rect.shrink(size / 2.0 - 1.0), 0.0, Stroke::new(1.0, col.weak), egui::StrokeKind::Middle);
    let mut changed = false;
    for gx in 0..3u8 {
        for gy in 0..3u8 {
            // gy 0 = bottom, drawn at the bottom
            let c = rect.min + vec2((gx as f32 + 0.5) * size, (2.0 - gy as f32 + 0.5) * size);
            let on = *anchor == [gx, gy];
            ui.painter().circle_filled(c, if on { 4.5 } else { 2.5 }, if on { ACCENT } else { col.weak });
            if resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| (p - c).abs().max_elem() <= size / 2.0) && !on {
                *anchor = [gx, gy];
                changed = true;
            }
        }
    }
    let names = [[tr("bottom-left"), tr("left middle"), tr("top-left")], [tr("bottom middle"), tr("center"), tr("top middle")], [tr("bottom-right"), tr("right middle"), tr("top-right")]];
    resp.on_hover_text(tf!("{0}. Click a dot to change.", 0 = what.replace("{}", names[anchor[0] as usize][anchor[1] as usize])));
    changed
}
