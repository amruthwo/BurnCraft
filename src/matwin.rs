//! Windows for Test & Calibrate, the material library, and saving a material.

use crate::lang::{tr, tf};
use crate::app::App;
use crate::calibrate::{Range, TestKind};
use crate::materials::Material;
use crate::model::*;
use egui::{vec2, Color32, Context, RichText};

/// "Save as material": the settings to keep, and the name, thickness and notes being typed.
#[derive(Clone, Debug)]
pub struct SaveMaterial {
    pub cut: CutSetting,
    pub pulse_width: Option<u16>,
    pub name: String,
    pub thickness: f64,
    pub notes: String,
    /// The layer to link to the new preset afterwards.
    pub link_layer: Option<usize>,
}

pub fn all(ctx: &Context, app: &mut App) {
    test_window(ctx, app);
    shape_tools_window(ctx, app);
    generators_window(ctx, app);
    materials_window(ctx, app);
    save_window(ctx, app);
}

fn range_row(ui: &mut egui::Ui, label: &str, r: &mut Range, lo: f64, hi: f64, unit: &str) {
    ui.label(label);
    ui.horizontal(|ui| {
        ui.add(crate::settings::num(&mut r.min).range(lo..=hi).suffix(unit));
        ui.label(tr("to"));
        ui.add(crate::settings::num(&mut r.max).range(lo..=hi).suffix(unit));
        ui.label(tr("in"));
        ui.add(crate::settings::num(&mut r.steps).range(1..=20));
        ui.label(tr("steps"));
    });
    ui.end_row();
}

fn test_window(ctx: &Context, app: &mut App) {
    if !app.win_test {
        return;
    }
    let now = ctx.input(|i| i.time);
    let mut open = true;
    let mut create = false;
    let mut apply_kerf: Option<(usize, f64)> = None;
    let galvo = app.settings.device.controller == crate::gcode::Controller::EzCad2;
    egui::Window::new(tr("Test & Calibrate")).open(&mut open).vscroll(true).max_height(crate::dialogs::fit_h(ctx)).max_width(crate::dialogs::fit_w(ctx)).default_width(480.0).show(ctx, |ui| {
        let p = &mut app.test_params;
        egui::ComboBox::from_id_salt("test_kind").selected_text(p.kind.label()).width(260.0).show_ui(ui, |ui| {
            for k in TestKind::ALL {
                ui.selectable_value(&mut p.kind, k, k.label());
            }
        });
        ui.label(RichText::new(p.kind.hint()).size(11.5));
        if p.kind == TestKind::Color && !galvo {
            ui.colored_label(Color32::from_rgb(230, 150, 60), tr("This test is for galvo lasers with a MOPA fiber source. Your laser in Settings isn't a galvo."));
        }
        ui.add_space(4.0);
        egui::Grid::new("test_params").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
            match p.kind {
                TestKind::PowerSpeed => {
                    ui.label(tr("Burn as"));
                    ui.horizontal(|ui| {
                        for m in [CutMode::Fill, CutMode::Line, CutMode::Image] {
                            ui.selectable_value(&mut p.mode, m, m.label());
                        }
                    });
                    ui.end_row();
                    range_row(ui, tr("Power"), &mut p.power, 0.0, 100.0, " %");
                    range_row(ui, tr("Speed"), &mut p.speed, 0.1, 100_000.0, " mm/s");
                }
                TestKind::CutThrough => {
                    range_row(ui, tr("Speed"), &mut p.speed, 0.1, 100_000.0, " mm/s");
                    range_row(ui, tr("Passes"), &mut p.passes, 1.0, 50.0, "");
                    ui.label(tr("Power"));
                    ui.add(crate::settings::num(&mut p.fixed_power).range(0.0..=100.0).suffix(" %"));
                    ui.end_row();
                }
                TestKind::Interval => {
                    range_row(ui, tr("Line interval"), &mut p.interval, 0.005, 2.0, " mm");
                }
                TestKind::Color => {
                    range_row(ui, tr("Frequency"), &mut p.frequency, 1.0, 4000.0, " kHz");
                    range_row(ui, tr("Pulse width"), &mut p.pulse, 1.0, 1000.0, " ns");
                }
                TestKind::KerfFit => {
                    ui.label(tr("Material thickness"));
                    ui.add(app.settings.units.len(&mut p.thickness, 0.2, 50.0, 0.05));
                    ui.end_row();
                }
                _ => {}
            }
            if p.kind == TestKind::BurnAnt {
                ui.label("");
                ui.label(RichText::new(tr("The card's layers start with ordinary settings, named \"(check)\": set them for your material in the Layers panel.")).size(11.0));
                ui.end_row();
            }
            if !matches!(p.kind, TestKind::PowerSpeed | TestKind::CutThrough | TestKind::BurnAnt) {
                ui.label(tr("Speed"));
                ui.add(crate::settings::num(&mut p.fixed_speed).range(0.1..=100_000.0).suffix(" mm/s"));
                ui.end_row();
                if p.kind != TestKind::Dither {
                    ui.label(tr("Power"));
                } else {
                    ui.label(tr("Max power"));
                }
                ui.add(crate::settings::num(&mut p.fixed_power).range(0.0..=100.0).suffix(" %"));
                ui.end_row();
            }
            if matches!(p.kind, TestKind::PowerSpeed | TestKind::CutThrough | TestKind::Interval | TestKind::Color) {
                ui.label(tr("Square size"));
                ui.add(app.settings.units.len(&mut p.cell, 2.0, 100.0, 0.5));
                ui.end_row();
                ui.label(tr("Gap"));
                ui.add(app.settings.units.len(&mut p.gap, 0.5, 50.0, 0.5));
                ui.end_row();
            }
        });
        if p.kind == TestKind::KerfFit {
            ui.separator();
            ui.label(RichText::new(tr("After cutting the kerf gauge")).strong());
            ui.horizontal(|ui| {
                ui.label(tr("Measured gap"));
                ui.add(app.settings.units.len(&mut app.kerf_gap, 0.0, 20.0, 0.01));
            });
            let k = crate::calibrate::kerf_from_gap(app.kerf_gap);
            ui.label(tf!("Kerf offset to use: {0} mm (cut width {1} mm)", 0 = fmt3(k), 1 = fmt3(k * 2.0)));
            ui.horizontal(|ui| {
                let layer = app.current_layer;
                if ui.add_enabled(app.kerf_gap > 0.0, egui::Button::new(tf!("Use it on layer {0}", 0 = layer_name(layer)))).clicked() {
                    apply_kerf = Some((layer, k));
                }
            });
        }
        ui.add_space(6.0);
        let kind = p.kind;
        if kind != TestKind::BurnAnt {
            ui.horizontal(|ui| {
                ui.checkbox(&mut app.test_on_tile, tr("On a Colony tile")).on_hover_text(tr("Put the test on a collectible tile with the ant mark, its serial number, the date and a QR code holding the test's settings, on the smallest standard card it fits"));
                if app.test_on_tile {
                    ui.label(tr("dated"));
                    ui.add(egui::TextEdit::singleline(&mut app.tile_date).desired_width(90.0));
                }
            });
        }
        ui.label(RichText::new(tr("The test opens in a new tab. Labels burn lightly on their own layer; check the settings there. Cells each have their own settings: select one to see them.")).size(11.0).weak());
        if ui.button(RichText::new(tr("Create the test")).strong()).clicked() {
            create = true;
        }
    });
    if create {
        let p = app.test_params.clone();
        // what gets burned stays in English
        let mut doc = crate::lang::english(|| crate::calibrate::generate(&p, &app.settings.device));
        let mut note = tr("Test created in a new tab. Check the settings, Frame it, then burn.").to_string();
        if app.test_on_tile && p.kind != TestKind::BurnAnt {
            let serial = app.next_serial(now);
            let date = app.tile_date.clone();
            let (tile, standard) = crate::lang::english(|| crate::colony::on_tile(doc, p.kind.label(), &crate::calibrate::params_code(&p, serial, &date), serial, &date));
            doc = tile;
            note = tf!("Ant #{serial}: the test is on a Colony tile in a new tab. Check the settings, Frame it, then burn.", serial = serial);
            if !standard {
                note.push_str(tr(" (It's too big for the standard tiles: use fewer steps or smaller squares for one.)"));
            }
            crate::calibrate::center_on_bed(&mut doc, &app.settings.device);
        }
        let b = doc.shapes.iter().fold(crate::geom::BBox::EMPTY, |b, s| b.union(&s.bbox()));
        if !crate::gcode::bed_box(&app.settings.device).contains_box(&b) {
            note.push_str(tr(" It's bigger than the work area: parts off the bed won't burn. Use fewer steps or smaller squares."));
        }
        app.new_tab(Some(doc));
        app.toast(note, now);
    }
    if let Some((layer, k)) = apply_kerf {
        if app.doc.cut(layer).is_some() {
            app.checkpoint();
            app.doc.cut_mut(layer).kerf = k;
            app.touch();
            app.toast(tf!("Kerf offset {0} mm set on layer {1}.", 0 = fmt3(k), 1 = layer_name(layer)), now);
        }
    }
    if !open {
        app.win_test = false;
    }
}

fn fmt3(v: f64) -> String {
    crate::geom::fmt_num((v * 1000.0).round() / 1000.0)
}

fn materials_window(ctx: &Context, app: &mut App) {
    if !app.win_materials {
        return;
    }
    let now = ctx.input(|i| i.time);
    let mut open = true;
    let mut delete: Option<String> = None;
    let mut tile: Option<Material> = None;
    let mut apply: Option<Material> = None;
    let mut export = false;
    let mut import = false;
    let mut changed = false;
    let laser = app.settings.device.name.clone();
    egui::Window::new(tr("Materials")).open(&mut open).vscroll(true).max_height(crate::dialogs::fit_h(ctx)).max_width(crate::dialogs::fit_w(ctx)).default_width(520.0).show(ctx, |ui| {
        ui.label(RichText::new(tr("Saved settings for your materials. Apply one to the current layer, or save a layer's settings (Layers panel) or a test square's (Properties) as a new one.")).size(11.5));
        ui.checkbox(&mut app.materials_this_laser, tf!("Only for this laser ({laser})", laser = laser));
        ui.horizontal(|ui| {
            ui.label(tr("Colony tiles:"));
            egui::ComboBox::from_id_salt("tile_size").selected_text(app.tile_size.label()).show_ui(ui, |ui| {
                for t in crate::colony::TileSize::ALL {
                    ui.selectable_value(&mut app.tile_size, t, t.label());
                }
            });
            ui.label(tr("dated"));
            ui.add(egui::TextEdit::singleline(&mut app.tile_date).desired_width(90.0));
        });
        ui.separator();
        let mut list: Vec<usize> = (0..app.materials.materials.len()).filter(|i| !app.materials_this_laser || app.materials.materials[*i].for_laser(&laser)).collect();
        if list.is_empty() {
            ui.label(RichText::new(if app.materials.materials.is_empty() { tr("No materials yet.") } else { tr("None for this laser: untick the box above to see them all.") }).italics());
        }
        list.sort_by_key(|i| app.materials.materials[*i].title().to_lowercase());
        for i in list {
            let m = &mut app.materials.materials[i];
            ui.push_id(m.id.clone(), |ui| {
                egui::CollapsingHeader::new(RichText::new(m.title()).strong()).show(ui, |ui| {
                    ui.label(RichText::new(m.summary()).size(11.5));
                    ui.label(RichText::new(tf!("Laser: {0}", 0 = if m.laser.is_empty() { tr("any") } else { &m.laser })).size(11.0).weak());
                    egui::Grid::new("m").num_columns(2).show(ui, |ui| {
                        ui.label(tr("Name"));
                        changed |= ui.text_edit_singleline(&mut m.name).changed();
                        ui.end_row();
                        ui.label(tr("Thickness"));
                        changed |= ui.add(crate::settings::num(&mut m.thickness).range(0.0..=1000.0).suffix(" mm")).changed();
                        ui.end_row();
                        ui.label(tr("Notes"));
                        changed |= ui.text_edit_multiline(&mut m.notes).changed();
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        if ui.button(tf!("Apply to layer {0}", 0 = layer_name(app.current_layer))).clicked() {
                            apply = Some(m.clone());
                        }
                        if ui.button(tr("Colony tile")).on_hover_text(tr("Make a collectible tile with these settings: the ant mark, a serial number, the material, the laser, the date, a QR code holding the settings and a sample burned with them")).clicked() {
                            tile = Some(m.clone());
                        }
                        if ui.button(tr("Delete")).clicked() {
                            delete = Some(m.id.clone());
                        }
                    });
                });
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(tr("Export…")).on_hover_text(tr("Save the library as a file to share or keep")).clicked() {
                export = true;
            }
            if ui.button(tr("Import…")).on_hover_text(tr("Add the materials from a shared file")).clicked() {
                import = true;
            }
        });
    });
    if let Some(m) = tile {
        let serial = app.next_serial(now);
        let mut doc = crate::colony::material_tile(&m, app.tile_size, serial, &app.tile_date.clone());
        crate::calibrate::center_on_bed(&mut doc, &app.settings.device);
        app.new_tab(Some(doc));
        app.toast(tf!("Ant #{serial}: a Colony tile for {0} in a new tab. Check the cut and engrave layers' settings, then burn.", serial = serial, 0 = m.title()), now);
    }
    if let Some(id) = delete {
        app.materials.materials.retain(|m| m.id != id);
        changed = true;
    }
    if let Some(m) = apply {
        let layer = app.current_layer;
        app.checkpoint();
        m.apply(app.doc.cut_mut(layer));
        app.touch();
        app.toast(tf!("{0} applied to layer {1}.", 0 = m.title(), 1 = layer_name(layer)), now);
    }
    if changed {
        app.materials_dirty = true;
    }
    if app.materials_dirty && !ctx.input(|i| i.pointer.any_down()) && !ctx.egui_wants_keyboard_input() {
        app.save_materials(now);
    }
    if export {
        let bytes = app.materials.to_json().into_bytes();
        match app.save_file(tr("BurnCraft materials"), &["json"], "burncraft-materials.json", &bytes) {
            Ok(_) => app.toast(tr("Materials exported"), now),
            Err(Some(e)) => app.error(tf!("Could not export the materials: {e}", e = e), now),
            Err(None) => {}
        }
    }
    if import {
        app.pick_file(crate::app::Pick::Materials, tr("BurnCraft materials"), &["json"], now);
    }
    if !open {
        app.win_materials = false;
        if app.materials_dirty {
            app.save_materials(now);
        }
    }
}

fn save_window(ctx: &Context, app: &mut App) {
    let Some(mut sm) = app.save_material.take() else { return };
    let now = ctx.input(|i| i.time);
    let mut open = true;
    let mut save = false;
    egui::Window::new(tr("Save as material")).open(&mut open).collapsible(false).default_width(380.0).show(ctx, |ui| {
        let m = Material { pulse_width: sm.pulse_width, ..Material::from_cut(&sm.cut, "", 0.0, "") };
        ui.label(RichText::new(m.summary()).strong());
        egui::Grid::new("save_mat").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
            ui.label(tr("Material"));
            ui.add(egui::TextEdit::singleline(&mut sm.name).hint_text(tr("e.g. Birch plywood")));
            ui.end_row();
            ui.label(tr("Thickness"));
            ui.add(app.settings.units.len(&mut sm.thickness, 0.0, 1000.0, 0.1));
            ui.end_row();
            ui.label(tr("Notes"));
            ui.add(egui::TextEdit::multiline(&mut sm.notes).desired_rows(2).hint_text(tr("what it's good for, the test it came from…")));
            ui.end_row();
        });
        ui.label(RichText::new(tf!("For this laser: {0}", 0 = app.settings.device.name)).size(11.0).weak());
        if ui.add_enabled(!sm.name.trim().is_empty(), egui::Button::new(RichText::new(tr("Save")).strong())).clicked() {
            save = true;
        }
    });
    if save {
        let mut m = Material::from_cut(&sm.cut, &sm.name, sm.thickness, &app.settings.device.name);
        m.pulse_width = sm.pulse_width;
        m.notes = sm.notes.trim().to_string();
        // link the layer only if it still has the settings that were saved
        let same = |c: &CutSetting| format!("{:?}", CutSetting { material: String::new(), ..c.clone() }) == format!("{:?}", CutSetting { material: String::new(), ..sm.cut.clone() });
        if let Some(l) = sm.link_layer.filter(|l| app.doc.cut(*l).is_some_and(same)) {
            app.checkpoint();
            app.doc.cut_mut(l).material = m.id.clone();
            app.touch();
        }
        let title = m.title();
        app.materials.materials.push(m);
        app.save_materials(now);
        app.toast(tf!("Saved {title} in Materials", title = title), now);
    } else if open {
        app.save_material = Some(sm);
    }
}

/// Bolden / Thin and Stencil Bridges.
fn shape_tools_window(ctx: &Context, app: &mut App) {
    use crate::stencil::Change;
    if !app.win_shape_tools {
        return;
    }
    let now = ctx.input(|i| i.time);
    let mut open = true;
    let mut go: Option<Change> = None;
    let u = app.settings.units;
    egui::Window::new(tr("Bolden and stencil")).open(&mut open).collapsible(false).default_width(380.0).show(ctx, |ui| {
        ui.label(RichText::new(tr("Bolden / Thin")).strong());
        ui.horizontal(|ui| {
            ui.label(tr("By"));
            ui.add(u.len(&mut app.bolden_amount, -20.0, 20.0, 0.01)).on_hover_text(tr("How much each edge moves out (negative: in)"));
            if ui.add_enabled(!app.sel.is_empty(), egui::Button::new(tr("Apply"))).clicked() {
                go = Some(Change::Bolden(app.bolden_amount));
            }
        });
        ui.label(RichText::new(tr("Every edge moves out by this much (in, when negative), so strokes grow by twice it.")).size(11.0).weak());
        ui.separator();
        ui.label(RichText::new(tr("Stencil bridges")).strong());
        ui.horizontal(|ui| {
            ui.label(tr("Bridge width"));
            ui.add(u.len(&mut app.bridge_width, 0.05, 50.0, 0.01));
            if ui.add_enabled(!app.sel.is_empty(), egui::Button::new(tr("Apply"))).clicked() {
                go = Some(Change::Bridges(app.bridge_width));
            }
        });
        ui.label(RichText::new(tr("For shapes you'll cut out of a sheet as a stencil: a strip is left through every hole (the middle of an O, A, B…) so the piece inside stays joined to the rest.")).size(11.0).weak());
        if app.sel.is_empty() {
            ui.colored_label(Color32::from_rgb(230, 150, 60), tr("Select the shapes or text first."));
        }
    });
    if let Some(change) = go {
        app.checkpoint();
        let sel = app.sel.clone();
        let (n, texts, skipped) = crate::stencil::apply(&mut app.doc, &sel, change);
        app.touch();
        let mut msg = tf!("Changed {n} shape(s).", n = n);
        if texts > 0 {
            msg.push_str(&tf!(" {texts} text(s) became outlines (Undo brings the words back).", texts = texts));
        }
        if skipped > 0 {
            msg.push_str(&tf!(" {skipped} left as they were (open lines, pictures, locked, or thinned away to nothing).", skipped = skipped));
        }
        app.toast(msg, now);
    }
    if !open {
        app.win_shape_tools = false;
    }
}

/// A length field in the chosen units (step 0.5).
fn len(u: crate::settings::Units, v: &mut f64, lo: f64, hi: f64) -> egui::DragValue<'_> {
    u.len(v, lo, hi, 0.5)
}

/// Generators: a box, a living hinge, a gear or a puzzle, added to the project on the current layer.
fn generators_window(ctx: &Context, app: &mut App) {
    use crate::generators::{self as g, GenKind};
    if !app.win_generators {
        return;
    }
    let now = ctx.input(|i| i.time);
    let mut open = true;
    let mut create = false;
    let mut fit_sel = false;
    let u = app.settings.units;
    egui::Window::new(tr("Generators")).open(&mut open).vscroll(true).max_height(crate::dialogs::fit_h(ctx)).default_width(420.0).show(ctx, |ui| {
        ui.horizontal_wrapped(|ui| {
            for k in GenKind::ALL {
                ui.selectable_value(&mut app.gen_kind, k, k.label());
            }
        });
        ui.separator();
        egui::Grid::new("gen").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| match app.gen_kind {
            GenKind::Box => {
                let b = &mut app.gen_box;
                ui.label(tr("Width × depth × height"));
                ui.horizontal(|ui| {
                    ui.add(len(u, &mut b.w, 5.0, 2000.0));
                    ui.add(len(u, &mut b.d, 5.0, 2000.0));
                    ui.add(len(u, &mut b.h, 5.0, 2000.0));
                });
                ui.end_row();
                ui.label(tr("Sizes are"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut b.inside, true, tr("Inside"));
                    ui.selectable_value(&mut b.inside, false, tr("Outside"));
                });
                ui.end_row();
                ui.label(tr("Material thickness"));
                ui.add(u.len(&mut b.thickness, 0.2, 50.0, 0.05));
                ui.end_row();
                ui.label(tr("Finger width"));
                ui.add(len(u, &mut b.finger, 1.0, 500.0)).on_hover_text(tr("About how wide each finger is (adjusted so every edge has an odd number)"));
                ui.end_row();
                ui.label(tr("Lid"));
                ui.checkbox(&mut b.closed_top, tr("Closed top"));
                ui.end_row();
                ui.label(tr("Kerf offset"));
                ui.add(u.len(&mut app.gen_kerf, -2.0, 2.0, 0.005)).on_hover_text(tr("Put on the layer so the joints fit snugly: half the cut's width (Test & Calibrate → Kerf and fit measures it), or from a material"));
                ui.end_row();
                ui.label(tr("Tabs"));
                ui.checkbox(&mut app.gen_tabs, tr("Hold the parts in the sheet"));
                ui.end_row();
            }
            GenKind::Hinge => {
                let h = &mut app.gen_hinge;
                ui.label(tr("Area (width × height)"));
                ui.horizontal(|ui| {
                    ui.add(len(u, &mut h.w, 1.0, 2000.0));
                    ui.add(len(u, &mut h.h, 1.0, 2000.0));
                    if ui.small_button(tr("From selection")).clicked() {
                        fit_sel = true;
                    }
                });
                ui.end_row();
                ui.label(tr("Slit length"));
                ui.add(len(u, &mut h.slit, 1.0, 1000.0));
                ui.end_row();
                ui.label(tr("Bridge"));
                ui.add(u.len(&mut h.bridge, 0.2, 100.0, 0.1)).on_hover_text(tr("Material left between slits in a column"));
                ui.end_row();
                ui.label(tr("Column spacing"));
                ui.add(u.len(&mut h.spacing, 0.2, 50.0, 0.05)).on_hover_text(tr("Closer columns bend more easily (and are more fragile)"));
                ui.end_row();
            }
            GenKind::Gear => {
                let gp = &mut app.gen_gear;
                ui.label(tr("Teeth"));
                ui.add(crate::settings::num(&mut gp.teeth).range(6..=400));
                ui.end_row();
                ui.label(tr("Module"));
                ui.add(crate::settings::num(&mut gp.module).range(0.1..=50.0).speed(0.05).suffix(" mm")).on_hover_text(tr("Tooth size: gears that mesh need the same module (circular pitch = π × module)"));
                ui.end_row();
                ui.label(tr("Pressure angle"));
                ui.add(crate::settings::num(&mut gp.pressure_angle).range(10.0..=35.0).suffix("°")).on_hover_text(tr("20° is standard"));
                ui.end_row();
                ui.label(tr("Bore"));
                let max_bore = g::root_diameter(gp) * 0.9;
                ui.add(u.len(&mut gp.bore, 0.0, max_bore, 0.1)).on_hover_text(tr("The center hole (0 = none); at most 90% of the gear's root circle"));
                ui.end_row();
                ui.label("");
                ui.label(RichText::new(tf!("Pitch circle {0} mm, outside {1} mm", 0 = crate::geom::fmt_num(gp.module * gp.teeth as f64), 1 = crate::geom::fmt_num(gp.module * (gp.teeth as f64 + 2.0)))).size(11.0));
                ui.end_row();
            }
            GenKind::Puzzle => {
                let pz = &mut app.gen_puzzle;
                ui.label(tr("Size (width × height)"));
                ui.horizontal(|ui| {
                    ui.add(len(u, &mut pz.w, 10.0, 2000.0));
                    ui.add(len(u, &mut pz.h, 10.0, 2000.0));
                    if ui.small_button(tr("From selection")).on_hover_text(tr("The size and place of the selected picture or shape")).clicked() {
                        fit_sel = true;
                    }
                });
                ui.end_row();
                ui.label(tr("Columns × rows"));
                ui.horizontal(|ui| {
                    ui.add(crate::settings::num(&mut pz.cols).range(1..=100));
                    ui.add(crate::settings::num(&mut pz.rows).range(1..=100));
                });
                ui.end_row();
                ui.label(tr("Pattern"));
                ui.horizontal(|ui| {
                    ui.add(crate::settings::num(&mut pz.seed).range(1..=9999));
                    if ui.small_button(tr("Shuffle")).clicked() {
                        pz.seed = pz.seed % 9999 + 1;
                    }
                });
                ui.end_row();
            }
        });
        let target = free_layer(app);
        ui.label(RichText::new(match target {
            Some(l) => tf!("Made on layer {0} (unused so far), set up for cutting.", 0 = layer_name(l)),
            None => tf!("Every layer is in use: made on layer {0} with its own settings (check they cut).", 0 = layer_name(app.current_layer_for_vectors())),
        }).size(11.0).weak());
        if ui.button(RichText::new(tr("Create")).strong()).clicked() {
            create = true;
        }
    });
    let sel_box = crate::ops::selection_bbox(&app.doc, &app.sel);
    if fit_sel && !sel_box.is_empty() {
        match app.gen_kind {
            GenKind::Hinge => (app.gen_hinge.w, app.gen_hinge.h) = (sel_box.width(), sel_box.height()),
            GenKind::Puzzle => (app.gen_puzzle.w, app.gen_puzzle.h) = (sel_box.width(), sel_box.height()),
            _ => {}
        }
    }
    if create {
        let free = free_layer(app);
        let layer = free.unwrap_or_else(|| app.current_layer_for_vectors());
        let mut shapes: Vec<Shape> = match app.gen_kind {
            GenKind::Box => g::finger_box(&app.gen_box).into_iter().map(|(n, r)| g::shape(&r, layer, &n)).collect(),
            GenKind::Hinge => vec![g::shape(&g::living_hinge(&app.gen_hinge), layer, tr("Living hinge"))],
            GenKind::Gear => vec![g::shape(&g::gear(&app.gen_gear), layer, &tf!("Gear {0} teeth", 0 = app.gen_gear.teeth))],
            GenKind::Puzzle => vec![g::shape(&g::puzzle(&app.gen_puzzle), layer, &tf!("Puzzle {0} × {1}", 0 = app.gen_puzzle.cols, 1 = app.gen_puzzle.rows))],
        };
        // the hinge and the puzzle fill an area from 0,0: placed over the selection when it's that size; the
        // rest centered on the bed
        let area = match app.gen_kind {
            GenKind::Hinge => Some((app.gen_hinge.w, app.gen_hinge.h)),
            GenKind::Puzzle => Some((app.gen_puzzle.w, app.gen_puzzle.h)),
            _ => None,
        };
        let middle = match area {
            Some((w, h)) => crate::geom::p2(w / 2.0, h / 2.0),
            None => shapes.iter().fold(crate::geom::BBox::EMPTY, |b, s| b.union(&s.bbox())).center(),
        };
        let over = area.is_some_and(|(w, h)| !sel_box.is_empty() && (sel_box.width() - w).abs() < 0.5 && (sel_box.height() - h).abs() < 0.5);
        let target = if over { sel_box.center() } else { crate::geom::p2(app.settings.device.width / 2.0, app.settings.device.height / 2.0) };
        let d = target - middle;
        for s in &mut shapes {
            s.xform = s.xform.then(crate::geom::Xform::translate(d.x, d.y));
        }
        app.checkpoint();
        let first = app.doc.shapes.len();
        app.doc.shapes.extend(shapes);
        app.doc.sync_cuts();
        // a layer of its own is set up for cutting; a layer already in use keeps its settings
        if free.is_some() {
            let c = app.doc.cut_mut(layer);
            c.mode = CutMode::Line;
            if app.gen_kind == GenKind::Box {
                c.kerf = app.gen_kerf;
                c.tabs.on = app.gen_tabs;
            }
        }
        app.sel = (first..app.doc.shapes.len()).collect();
        app.current_layer = layer;
        app.touch();
        let note = if free.is_some() { tr("Check the layer's cut settings before burning.") } else { tr("Every layer was in use, so it shares that layer's settings: check they cut, and set the kerf and tabs there.") };
        app.toast(tf!("{0} made on layer {1}. {note}", 0 = app.gen_kind.label(), 1 = layer_name(layer), note = note), now);
    }
    if !open {
        app.win_generators = false;
    }
}

/// The first color layer nothing is on yet (generated parts get their own layer, so other work keeps its
/// settings).
fn free_layer(app: &App) -> Option<usize> {
    let mut used = std::collections::BTreeSet::new();
    fn walk(s: &Shape, used: &mut std::collections::BTreeSet<usize>) {
        match &s.kind {
            ShapeKind::Group(ch) => ch.iter().for_each(|c| walk(c, used)),
            _ => {
                used.insert(s.layer);
            }
        }
    }
    app.doc.shapes.iter().for_each(|s| walk(s, &mut used));
    (0..COLOR_LAYERS).find(|l| !used.contains(l))
}
