//! Floating windows: shortcuts editor, settings, trace, MCP outline, command search, notes, array, offset.

use crate::lang::{tr, tf};
use crate::actions::Action;
use crate::app::{App, McpState};
use crate::geom::*;
use crate::model::*;
use crate::settings::{Theme, Units};
use crate::shortcuts::{Chord, Preset};
use crate::theme::{self, ACCENT};
use egui::{vec2, Color32, Context, RichText};

pub fn all(ctx: &Context, app: &mut App, run: &mut Vec<Action>) {
    shortcuts(ctx, app);
    settings(ctx, app);
    trace(ctx, app);
    mcp(ctx, app);
    search(ctx, app, run);
    notes(ctx, app);
    array(ctx, app);
    offset(ctx, app);
    circular(ctx, app);
    along_curve(ctx, app);
    barcode(ctx, app);
    crate::help::window(ctx, app);
    vartext(ctx, app);
    camera(ctx, app);
    rotary(ctx, app);
    nest(ctx, app);
    recover(ctx, app);
    export(ctx, app);
    pdf_page(ctx, app);
    untested(ctx, app, run);
    job_stopped(ctx, app);
    crate::matwin::all(ctx, app);
    toasts(ctx, app);
}

/// Before the first job on a laser type nobody has tried yet: say so, once per type.
fn untested(ctx: &Context, app: &mut App, run: &mut Vec<Action>) {
    let Some(a) = app.confirm_untested else { return };
    let c = app.settings.device.controller;
    let (mut open, mut go, mut cancel) = (true, false, false);
    egui::Window::new(tr("Not yet tested on a real laser")).open(&mut open).collapsible(false).resizable(false).max_width(fit_w(ctx)).default_width(430.0).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
        ui.label(tf!("BurnCraft's support for {0} hasn't been tried on a real machine yet. It may burn in the wrong place, at the wrong power, or not stop when asked.", 0 = c.label().replace(" (experimental)", "")));
        ui.add_space(6.0);
        if c == crate::gcode::Controller::BambuR1 {
            ui.label(tr("• Check the job in Bambu Suite before you send it."));
        } else {
            ui.label(tr("• Frame first, with the laser off."));
        }
        ui.label(tr("• Start at low power on scrap."));
        ui.label(tr("• Stay with the laser, next to its own emergency stop or power switch."));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Did it work, or not? Both help:"));
            ui.hyperlink_to(tr("tell us on GitHub"), TEST_REPORT_URL);
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            cancel = ui.button(tr("Cancel")).clicked();
            go = ui.button(tr("I understand, continue")).clicked();
        });
    });
    if go {
        app.settings.untested_ok.push(c.id().into());
        app.save_settings(ctx.input(|i| i.time));
        run.push(a);
    }
    if go || cancel || !open {
        app.confirm_untested = None;
    }
}

/// The laser stopped in the middle of a job: say so until the user has read it.
fn job_stopped(ctx: &Context, app: &mut App) {
    let Some(why) = app.job_stopped.clone() else { return };
    let (mut open, mut ok, mut go_on) = (true, false, false);
    egui::Window::new(tr("The job stopped")).open(&mut open).collapsible(false).resizable(false).max_width(fit_w(ctx)).default_width(430.0).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
        ui.label(why);
        ui.add_space(6.0);
        ui.label(tr("Check that the beam is off before you reach into the laser."));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ok = ui.button(tr("OK")).clicked();
            go_on = app.unfinished.is_some() && ui.button(tr("Continue it…")).on_hover_text(tr("Shows in the preview where it stopped. Nothing burns yet.")).clicked();
        });
    });
    if go_on {
        app.show_unfinished();
    }
    if ok || go_on || !open {
        app.job_stopped = None;
    }
}

/// The "I tried it on a real laser" form.
pub const TEST_REPORT_URL: &str = "https://github.com/amruthwo/BurnCraft/issues/new?template=hardware_test.yml";

/// Export: the format, what to include, and the page or resolution.
fn export(ctx: &Context, app: &mut App) {
    use crate::export::Format;
    if !app.win_export {
        return;
    }
    let now = ctx.input(|i| i.time);
    let mut open = true;
    let mut go = false;
    let has_sel = !app.sel.is_empty();
    egui::Window::new(tr("Export")).open(&mut open).collapsible(false).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(420.0).show(ctx, |ui| {
        let o = &mut app.export_opts;
        if !has_sel {
            o.selection = false;
        }
        ui.horizontal_wrapped(|ui| {
            for f in Format::ALL {
                ui.selectable_value(&mut o.format, f, RichText::new(f.label()).strong());
            }
        });
        ui.label(RichText::new(o.format.hint()).size(11.5).weak());
        ui.add_space(6.0);
        if o.format != Format::Gcode {
            egui::Grid::new("export").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                ui.label(tr("Export"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut o.selection, false, tr("The whole design"));
                    ui.add_enabled_ui(has_sel, |ui| ui.selectable_value(&mut o.selection, true, tr("Only the selection"))).response.on_disabled_hover_text(tr("Select some shapes first"));
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut o.everything, tr("Include layers that don't burn, and construction lines"));
                ui.end_row();
                if o.format != Format::Dxf {
                    ui.label(tr("Page"));
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut o.fit, false, tr("Work area")).on_hover_text(tr("The page is the laser's work area: shapes keep their place on it"));
                        ui.selectable_value(&mut o.fit, true, tr("Fit the design")).on_hover_text(tr("The page is just big enough for the shapes"));
                    });
                    ui.end_row();
                }
                if o.format == Format::Png {
                    ui.label(tr("Resolution"));
                    ui.add(crate::settings::num(&mut o.dpi).range(25.0..=1200.0).speed(5.0).suffix(" DPI"));
                    ui.end_row();
                    ui.label(tr("Background"));
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut o.white, true, tr("White"));
                        ui.selectable_value(&mut o.white, false, tr("See-through"));
                    });
                    ui.end_row();
                }
            });
        }
        ui.add_space(6.0);
        go = ui.add(egui::Button::new(RichText::new(tf!("Export {0}…", 0 = o.format.label())).strong()).fill(ACCENT.gamma_multiply(0.8))).clicked();
    });
    if go {
        app.export_now(ctx, now);
    }
    if !open {
        app.win_export = false;
    }
}

/// A PDF with several pages: which one to import.
fn pdf_page(ctx: &Context, app: &mut App) {
    let Some((name, _, pages, chosen)) = app.pdf_pending.as_mut() else { return };
    let now = ctx.input(|i| i.time);
    let mut open = true;
    let mut go = false;
    let file = std::path::Path::new(name.as_str()).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    egui::Window::new(tr("Import PDF")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
        ui.label(tf!("\u{201c}{file}\u{201d} has {pages} pages. Which one?", file = file, pages = pages));
        ui.horizontal(|ui| {
            ui.label(tr("Page"));
            ui.add(crate::settings::num(chosen).range(1..=*pages));
            ui.label(tf!("of {pages}", pages = pages));
        });
        go = ui.button(RichText::new(tr("Import")).strong()).clicked();
    });
    if go {
        if let Some((_, bytes, _, page)) = app.pdf_pending.take() {
            app.import_pdf_page(&bytes, page, now);
        }
    } else if !open {
        app.pdf_pending = None;
    }
}

/// Projects autosave kept from a session that didn't close normally: Recover or Discard each.
fn recover(ctx: &Context, app: &mut App) {
    if !app.win_recover {
        return;
    }
    if app.autosave.found.is_empty() {
        app.win_recover = false;
        return;
    }
    let now = ctx.input(|i| i.time);
    let mut open = true;
    let mut act: Option<(usize, bool)> = None; // (which, recover?)
    let mut all: Option<bool> = None;
    egui::Window::new(tr("Recover unsaved work")).open(&mut open).collapsible(false).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(480.0).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
        ui.label(tr("BurnCraft didn't close normally last time. These projects had unsaved changes:"));
        ui.add_space(6.0);
        egui::Grid::new("recover").num_columns(3).spacing(vec2(12.0, 8.0)).striped(true).show(ui, |ui| {
            for (k, f) in app.autosave.found.iter().enumerate() {
                ui.vertical(|ui| {
                    ui.set_min_width(280.0);
                    ui.label(RichText::new(&f.name).strong());
                    let from = f.path.as_deref().unwrap_or(tr("never saved"));
                    ui.label(RichText::new(format!("{} · {from}", crate::autosave::ago(f.time))).size(11.0).weak());
                });
                if ui.button(tr("Recover")).on_hover_text(tr("Open it in a new tab; save it to keep it")).clicked() {
                    act = Some((k, true));
                }
                if ui.button(tr("Discard")).on_hover_text(tr("Throw this copy away")).clicked() {
                    act = Some((k, false));
                }
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(tr("Recover all")).clicked() {
                all = Some(true);
            }
            if ui.button(tr("Discard all")).clicked() {
                all = Some(false);
            }
        });
        ui.label(RichText::new(tr("Recovered projects open as new, unsaved tabs: your own files haven't been changed.")).size(11.0).weak());
    });
    let mut todo: Vec<(crate::autosave::Found, bool)> = Vec::new();
    if let Some((k, rec)) = act {
        if let Some(f) = app.autosave.found.get(k) {
            todo.push((f.clone(), rec));
        }
    }
    if let Some(rec) = all {
        todo.extend(app.autosave.found.iter().cloned().map(|f| (f, rec)));
    }
    for (f, rec) in todo {
        if rec {
            app.recover_project(&f, now);
        } else {
            app.autosave.forget(&f);
        }
    }
    if !open {
        // closing the window keeps the copies for next time
        app.win_recover = false;
    }
}

fn shortcuts(ctx: &Context, app: &mut App) {
    if !app.win_shortcuts {
        return;
    }
    let mut open = true;
    egui::Window::new(tr("Keyboard shortcuts")).open(&mut open).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_size(vec2(620.0, 560.0)).resizable(true).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(tr("Starting point:"));
            for p in [Preset::Cad, Preset::LightBurn] {
                if ui.selectable_label(app.settings.keymap.preset == p, p.label()).clicked() {
                    app.settings.keymap.preset = p;
                    app.settings.keymap.overrides.clear();
                    let _ = app.settings.save();
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr("Find:"));
            ui.add(egui::TextEdit::singleline(&mut app.shortcut_filter).hint_text(tr("command or key")).desired_width(200.0));
            if ui.button(tr("Reset all")).clicked() {
                app.settings.keymap.overrides.clear();
                let _ = app.settings.save();
            }
            let now = ui.input(|i| i.time);
            if ui.button(tr("Export…")).clicked() {
                // a save dialog on desktop, a download in the browser
                let json = serde_json::to_string_pretty(&app.settings.keymap.to_json()).unwrap();
                match app.save_file(tr("Shortcuts"), &["json"], "burncraft-shortcuts.json", json.as_bytes()) {
                    Ok(_) => app.toast(tr("Shortcuts exported"), now),
                    Err(Some(e)) => app.error(tf!("Could not export shortcuts: {e}", e = e), now),
                    Err(None) => {}
                }
            }
            if ui.button(tr("Import…")).clicked() {
                app.pick_file(crate::app::Pick::Shortcuts, tr("Shortcuts"), &["json"], now);
            }
        });
        if let Some(a) = app.capture_for {
            ui.label(RichText::new(tf!("Press the new keys for “{0}”… (Esc cancels)", 0 = a.label())).color(ACCENT).strong());
        } else {
            ui.label(RichText::new(tr("Click a shortcut to change it. Single letters work while the canvas has focus, just like CAD apps.")).size(11.5));
        }
        ui.separator();
        let filter = app.shortcut_filter.to_lowercase();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let mut last_group = "";
            egui::Grid::new("keys").striped(true).num_columns(4).spacing(vec2(10.0, 4.0)).show(ui, |ui| {
                for a in Action::ALL.iter().copied() {
                    let keys = app.settings.keymap.chords(a);
                    let key_text = keys.iter().map(|c| c.display()).collect::<Vec<_>>().join(", ");
                    if !filter.is_empty() && !a.label().to_lowercase().contains(&filter) && !key_text.to_lowercase().contains(&filter) && !a.group().to_lowercase().contains(&filter) {
                        continue;
                    }
                    if a.group() != last_group {
                        last_group = a.group();
                        ui.label(RichText::new(a.group()).strong().color(ACCENT));
                        ui.end_row();
                    }
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
                        crate::icons::paint(ui.painter(), r, a.icon(), &crate::ribbon::pal(ui, false, true));
                        ui.label(a.label());
                    });
                    let capturing = app.capture_for == Some(a);
                    let txt = if capturing { tr("press keys…").to_string() } else if key_text.is_empty() { "—".to_string() } else { key_text };
                    if ui.add(egui::Button::new(RichText::new(txt).monospace()).selected(capturing).min_size(vec2(150.0, 22.0))).on_hover_text(a.tip()).clicked() {
                        app.capture_for = Some(a);
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button(tr("Clear")).clicked() {
                            app.settings.keymap.set(a, Vec::new());
                            let _ = app.settings.save();
                        }
                        if app.settings.keymap.overrides.contains_key(&a) && ui.small_button(tr("Default")).clicked() {
                            app.settings.keymap.reset(a);
                            let _ = app.settings.save();
                        }
                    });
                    let conflicts = app.settings.keymap.conflicts(a);
                    if conflicts.is_empty() {
                        ui.label("");
                    } else {
                        ui.label(RichText::new(tf!("Also used by: {0}", 0 = conflicts.iter().map(|(_, o)| o.label()).collect::<Vec<_>>().join(", "))).color(Color32::from_rgb(240, 170, 40)).size(11.0));
                    }
                    ui.end_row();
                }
            });
        });
    });
    if !open {
        app.win_shortcuts = false;
        app.capture_for = None;
    }
}

/// Called from the key handler while capturing a new shortcut.
pub fn capture_key(app: &mut App, c: Chord) {
    if let Some(a) = app.capture_for.take() {
        if c.key.name() == "Escape" && !c.has_modifier() && !c.shift {
            return;
        }
        let mut list = app.settings.keymap.chords(a);
        // replace the main shortcut, keep alternates
        if list.is_empty() {
            list.push(c);
        } else {
            list[0] = c;
        }
        list.dedup();
        app.settings.keymap.set(a, list);
        let _ = app.settings.save();
    }
}

fn settings(ctx: &Context, app: &mut App) {
    if !app.win_settings {
        return;
    }
    let mut open = true;
    let mut save = false;
    let mut retheme = false;
    let mut replay = false;
    let u = app.settings.units;
    // scrolls when it's taller than the screen (small laptop screens)
    egui::Window::new(tr("Settings")).open(&mut open).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(460.0).default_height(ctx.content_rect().height() - 120.0).vscroll(true).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Getting started")).strong());
            replay = ui.button(tr("Replay Welcome Tour")).on_hover_text(tr("Walk through the window again, step by step")).clicked();
            if ui.button(tr("Help…")).on_hover_text(tr("How to use BurnCraft (F1)")).clicked() {
                app.win_help = true;
            }
        });
        save |= ui.checkbox(&mut app.settings.show_welcome, tr("Show the welcome window at start")).on_hover_text(tr("The card in the middle of an empty project, with Open, Import and a sample project")).changed();
        ui.separator();
        save |= about_ui(ui, app);
        ui.separator();
        ui.label(RichText::new(tr("Look and feel")).strong());
        egui::Grid::new("s1").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
            ui.label(tr("Theme"));
            ui.horizontal(|ui| {
                retheme |= ui.selectable_value(&mut app.settings.theme, Theme::Dark, tr("Dark")).changed();
                retheme |= ui.selectable_value(&mut app.settings.theme, Theme::Light, tr("Light")).changed();
            });
            ui.end_row();
            // in English too, to find the way back
            let word = tr("Language");
            ui.label(if word == "Language" { word.to_string() } else { format!("{word} (Language)") });
            let mut lang = app.settings.language.clone();
            let name = |code: &str| match code {
                "" => tr("The computer's language").to_string(),
                "en" => "English".to_string(),
                _ => crate::lang::catalogs().iter().find(|c| c.code == code).map(|c| if c.reviewed { c.name.clone() } else { tf!("{name} (draft)", name = c.name) }).unwrap_or_else(|| code.to_string()),
            };
            egui::ComboBox::from_id_salt("language").selected_text(name(&lang)).width(260.0).show_ui(ui, |ui| {
                for code in ["", "en"].into_iter().chain(crate::lang::catalogs().iter().map(|c| c.code)) {
                    ui.selectable_value(&mut lang, code.to_string(), name(code));
                }
            });
            if lang != app.settings.language {
                crate::lang::set(&lang);
                app.settings.language = lang;
                save = true;
            }
            ui.end_row();
            if crate::lang::is_draft() {
                ui.label("");
                ui.vertical(|ui| {
                    ui.set_max_width(420.0);
                    ui.add(egui::Label::new(RichText::new(tr("This translation hasn't been checked by a speaker yet, so safety warnings stay in English. Corrections are welcome on GitHub.")).size(11.0).weak()).wrap());
                });
                ui.end_row();
            }
            ui.label(tr("Size"));
            ui.horizontal(|ui| {
                for (v, l) in [(0.9, tr("Compact")), (1.0, tr("Normal")), (1.3, tr("Large")), (1.6, tr("Touch"))] {
                    retheme |= ui.selectable_value(&mut app.settings.ui_scale, v, l).changed();
                }
            });
            ui.end_row();
            ui.label(tr("Ribbon labels"));
            save |= ui.checkbox(&mut app.settings.ribbon_labels, tr("Show text under icons")).changed();
            ui.end_row();
            ui.label(tr("Title bar"));
            if ui.checkbox(&mut app.settings.system_title_bar, tr("Use the system title bar")).on_hover_text(tr("Off: the window buttons sit on BurnCraft's tab row, saving space. On: the usual title bar (if the window misbehaves without it).")).changed() {
                save = true;
                if !cfg!(target_os = "macos") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(app.settings.system_title_bar));
                }
            }
            ui.end_row();
            ui.label(tr("Ribbon layout"));
            save |= ui.checkbox(&mut app.settings.ribbon_compact, tr("Compact: two rows of small buttons (CAD-style)")).changed();
            ui.end_row();
            ui.label(tr("Units"));
            ui.horizontal(|ui| {
                save |= ui.selectable_value(&mut app.settings.units, Units::Mm, "mm").changed();
                save |= ui.selectable_value(&mut app.settings.units, Units::Inch, tr("inch")).changed();
            });
            ui.end_row();
            ui.label(tr("Grid spacing"));
            save |= ui.add(u.len(&mut app.settings.grid_step, 1.0, 100.0, 0.1)).changed();
            ui.end_row();
            ui.label(tr("Autosave"));
            ui.horizontal(|ui| {
                save |= ui.checkbox(&mut app.settings.autosave, tr("Keep copies of unsaved work")).on_hover_text(tr("If BurnCraft or the computer stops unexpectedly, you're offered your unsaved projects back at the next start. Copies are kept in BurnCraft's own data folder (the browser's storage on the web), never next to your files.")).changed();
                save |= ui.add_enabled(app.settings.autosave, crate::settings::num(&mut app.settings.autosave_minutes).range(0.5..=60.0).speed(0.1).prefix(tr("at least every ")).suffix(" min")).on_hover_text(tr("A copy is also made a few seconds after you stop editing")).changed();
            });
            ui.end_row();
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Laser")).strong());
            if ui.button(tr("Import LightBurn device (.lbdev)…")).on_hover_text(tr("Read the laser's name and work area from a LightBurn device profile (or Bambu's R1 profile, .lbvendor)")).clicked() {
                let now = ui.input(|i| i.time);
                app.pick_file(crate::app::Pick::Lbdev, tr("LightBurn device"), &["lbdev", "lbvendor", "lbzip"], now);
            }
        });
        let d = &mut app.settings.device;
        egui::Grid::new("s2").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
            ui.label(tr("Name"));
            save |= ui.text_edit_singleline(&mut d.name).changed();
            ui.end_row();
            ui.label(tr("Controller"));
            let before = d.controller;
            egui::ComboBox::from_id_salt("controller").selected_text(d.controller.label()).width(260.0).show_ui(ui, |ui| {
                use crate::gcode::{Family, Support};
                for (fam, title) in [(Family::GCode, tr("G-code controllers")), (Family::Lihuiyu, tr("K40 controllers")), (Family::Dsp, tr("DSP controllers")), (Family::Galvo, tr("Galvo controllers"))] {
                    ui.label(RichText::new(title).strong().size(11.5));
                    for c in crate::gcode::Controller::ALL.into_iter().filter(|c| c.family() == fam) {
                        let note = match c.support() {
                            Support::Full => "",
                            Support::File => tr("  · files for Bambu Suite"),
                            Support::FileAndNetwork => tr("  · .rd files + network"),
                            Support::Usb if c == crate::gcode::Controller::K40Nano => tr("  · USB + .egv files"),
                            Support::Usb => tr("  · USB (untested)"),
                            Support::NotYet => tr("  · not yet"),
                        };
                        let r = ui.add_enabled(c.support() != Support::NotYet, egui::Button::selectable(d.controller == c, format!("{}{}", c.label(), note)));
                        if r.clicked() {
                            d.controller = c;
                        }
                    }
                }
            });
            if d.controller != before {
                // switch to that controller's usual power range and serial speed
                d.s_max = d.controller.default_s_max();
                d.baud = d.controller.default_baud();
                d.dynamic_power = d.dynamic_power && d.controller.has_dynamic();
                // a K40's usual work area, if the size was still the general default
                if d.controller == crate::gcode::Controller::K40Nano && d.width == crate::gcode::LBDEV_DEFAULT_WIDTH && d.height == crate::gcode::LBDEV_DEFAULT_HEIGHT {
                    d.width = crate::k40::DEFAULT_WIDTH;
                    d.height = crate::k40::DEFAULT_HEIGHT;
                }
                if d.controller == crate::gcode::Controller::BambuR1 {
                    (d.width, d.height, d.origin, d.rapid_speed) = (crate::r1::WIDTH, crate::r1::HEIGHT, [0, 0], crate::r1::TRAVEL);
                }
                // a galvo's work area is its lens field
                if d.controller == crate::gcode::Controller::EzCad2 {
                    d.width = d.galvo.lens;
                    d.height = d.galvo.lens;
                }
                save = true;
            }
            ui.end_row();
            ui.label("");
            let note = match d.controller.family() {
                _ if d.controller == crate::gcode::Controller::BambuR1 => tr("Save G-code, then send it with Bambu Suite. Experimental: not yet tested on a real machine."),
                crate::gcode::Family::GCode => tr("Send over USB/serial, or save G-code."),
                crate::gcode::Family::Lihuiyu => tr("Send over USB, or save .egv files."),
                crate::gcode::Family::Dsp => tr("Ruida: save .rd files or send over the network."),
                crate::gcode::Family::Galvo => tr("Send over USB. Not yet tested on a real machine: start at low power."),
            };
            ui.label(RichText::new(note).size(11.0).weak());
            ui.end_row();
            if d.controller == crate::gcode::Controller::BambuR1 {
                // its size, power range, origin and height come from Bambu's profile and the Laser panel
                return;
            }
            ui.label(tr("Origin")).on_hover_text(tr("Where the laser's (0, 0) is"));
            ui.vertical(|ui| {
                ui.set_max_width(300.0);
                let ruida = d.controller == crate::gcode::Controller::Ruida;
                let mut spot = d.zero_at();
                if origin_picker(ui, &mut spot, !ruida) {
                    *(if ruida { &mut d.ruida_origin } else { &mut d.origin }) = spot;
                    save = true;
                }
                let what = if ruida {
                    tr("Match your laser: the corner the head goes to when it homes. Jobs are sent and saved counting from there. With the wrong corner they burn mirrored, on the other side of the bed: check it with Frame.")
                } else if d.controller.family() == crate::gcode::Family::GCode {
                    tr("Match your laser: where it says X 0 Y 0 (usually where it homes). G-code is sent and saved counting from there. Your design stays where it is on the bed.")
                } else {
                    tr("Only changes how the rulers, the cursor and Properties count. This laser keeps its own home and coordinates, so jobs burn in the same place.")
                };
                ui.label(RichText::new(what).size(11.0).weak());
            });
            ui.end_row();
            if d.controller == crate::gcode::Controller::EzCad2 {
                let g = &mut d.galvo;
                ui.label(tr("Laser source"));
                ui.horizontal(|ui| {
                    for s in crate::galvo::Source::ALL {
                        save |= ui.selectable_value(&mut g.source, s, s.label()).changed();
                    }
                });
                ui.end_row();
                ui.label(tr("Lens field"));
                if ui.add(u.len(&mut g.lens, 10.0, 600.0, 0.5)).on_hover_text(tr("The size marked on the lens, e.g. 110 mm; it's also the work area")).changed() {
                    d.width = g.lens;
                    d.height = g.lens;
                    save = true;
                }
                ui.end_row();
                ui.label(tr("Orientation"));
                ui.horizontal(|ui| {
                    save |= ui.checkbox(&mut g.flip_x, tr("Flip X")).changed();
                    save |= ui.checkbox(&mut g.flip_y, tr("Flip Y")).changed();
                    save |= ui.checkbox(&mut g.swap_xy, tr("Swap X/Y")).changed();
                })
                .response
                .on_hover_text(tr("If Frame traces the outline turned or mirrored, change these (the defaults suit most machines)"));
                ui.end_row();
                ui.label(tr("Correction file"));
                ui.horizontal(|ui| {
                    save |= ui.add(egui::TextEdit::singleline(&mut g.cor_file).hint_text(tr("none (.cor from the EZCad folder)")).desired_width(220.0)).changed();
                    #[cfg(not(target_arch = "wasm32"))]
                    if ui.button(tr("Browse…")).clicked() {
                        if let Some(p) = crate::platform::FileDialog::new().add_filter(tr("Lens correction"), &["cor"]).pick_file() {
                            g.cor_file = p.to_string_lossy().to_string();
                            // the file says which lens it was made for
                            if let Ok((_, lens)) = std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| crate::galvo::read_cor(&b)) {
                                if lens.is_finite() && (10.0..=600.0).contains(&lens) {
                                    g.lens = (lens * 1000.0).round() / 1000.0;
                                    d.width = g.lens;
                                    d.height = g.lens;
                                }
                            }
                            save = true;
                        }
                    }
                });
                ui.end_row();
                ui.label(tr("Travel speed"));
                save |= ui.add(u.speed(&mut g.jump_speed, 10.0, 20000.0, 10.0)).changed();
                ui.end_row();
                ui.label(tr("Red pointer speed"));
                save |= ui.add(u.speed(&mut g.light_speed, 10.0, 20000.0, 10.0)).changed();
                ui.end_row();
                ui.label(tr("Red pointer offset"));
                ui.horizontal(|ui| {
                    save |= ui.add(u.len(&mut g.light_offset_x, -20.0, 20.0, 0.05).prefix("X ")).changed();
                    save |= ui.add(u.len(&mut g.light_offset_y, -20.0, 20.0, 0.05).prefix("Y ")).changed();
                })
                .response
                .on_hover_text(tr("If the framed outline sits beside a test mark, enter how far it needs to move"));
                ui.end_row();
                ui.label(tr("Delays (µs)"));
                ui.horizontal(|ui| {
                    save |= ui.add(crate::settings::num(&mut g.delay_on).range(-5000.0..=5000.0).prefix(tr("on "))).changed();
                    save |= ui.add(crate::settings::num(&mut g.delay_off).range(-5000.0..=5000.0).prefix(tr("off "))).changed();
                    save |= ui.add(crate::settings::num(&mut g.delay_polygon).range(0.0..=5000.0).prefix(tr("corner "))).changed();
                    save |= ui.add(crate::settings::num(&mut g.delay_end).range(0.0..=100000.0).prefix(tr("end "))).changed();
                });
                ui.end_row();
                ui.label(tr("Default frequency"));
                save |= ui.add(crate::settings::num(&mut g.frequency).range(1.0..=4000.0).suffix(" kHz")).on_hover_text(tr("Used for layers whose frequency is 0")).changed();
                ui.end_row();
                if g.source == crate::galvo::Source::Fiber {
                    ui.label(tr("MOPA pulse width"));
                    ui.horizontal(|ui| {
                        let mut on = g.pulse_width.is_some();
                        if ui.checkbox(&mut on, "").on_hover_text(tr("Only for MOPA fiber sources")).changed() {
                            g.pulse_width = if on { Some(4) } else { None };
                            save = true;
                        }
                        if let Some(pw) = &mut g.pulse_width {
                            save |= ui.add(crate::settings::num(pw).range(1..=500)).changed();
                        }
                    });
                    ui.end_row();
                }
            }
            if d.controller == crate::gcode::Controller::K40Nano {
                ui.label(tr("Board"));
                egui::ComboBox::from_id_salt("k40board").selected_text(d.board.as_str()).show_ui(ui, |ui| {
                    for b in crate::k40::BOARDS {
                        save |= ui.selectable_value(&mut d.board, b.to_string(), b).changed();
                    }
                })
                .response
                .on_hover_text(tr("Printed on the controller board (\"LASER-M2\" → M2). Most K40s have an M2."));
                ui.end_row();
            }
            if d.controller == crate::gcode::Controller::Ruida {
                ui.label(tr("IP address"));
                save |= ui.add(egui::TextEdit::singleline(&mut d.ip).hint_text("e.g. 192.168.1.100")).on_hover_text(tr("The address shown on the controller's panel (Ruida listens on UDP port 50200). For the USB cable, choose the port in the Laser panel.")).changed();
                ui.end_row();
            }
            if d.controller == crate::gcode::Controller::EzCad2 {
                // the work area is the lens field (set above); the G-code settings below don't apply
                return;
            }
            ui.label(tr("Work area"));
            ui.horizontal(|ui| {
                save |= ui.add(u.len(&mut d.width, 10.0, 5000.0, 1.0)).changed();
                ui.label("×");
                save |= ui.add(u.len(&mut d.height, 10.0, 5000.0, 1.0)).changed();
            });
            ui.end_row();
            if d.controller.family() != crate::gcode::Family::GCode {
                return;
            }
            if d.controller == crate::gcode::Controller::Snapmaker2 {
                ui.label(tr("Laser module"));
                egui::ComboBox::from_id_salt("snap_module").selected_text(d.snap_module.label()).width(260.0).show_ui(ui, |ui| {
                    for m in crate::gcode::SnapModule::ALL {
                        save |= ui.selectable_value(&mut d.snap_module, m, m.label()).changed();
                    }
                });
                ui.end_row();
            }
            ui.label(tr("Max S value"));
            save |= ui.add(crate::settings::num(&mut d.s_max).range(1.0..=100000.0)).on_hover_text(tr("GRBL $30 — usually 1000; Marlin 255")).changed();
            ui.end_row();
            ui.label(tr("Travel speed"));
            save |= ui.add(u.speed(&mut d.rapid_speed, 1.0, 2000.0, 1.0)).changed();
            ui.end_row();
            ui.label(tr("Sending"));
            save |= ui.add_enabled(d.controller.is_buffered(), egui::Checkbox::new(&mut d.buffered, tr("Several lines at a time"))).on_hover_text(tr("Keeps the laser supplied, so engraving with many short moves is faster and smoother. Switch it off if jobs stop with errors that make no sense: some USB adapters lose characters. Takes effect the next time you connect.")).changed();
            ui.end_row();
            ui.label(tr("Z axis"));
            save |= ui.checkbox(&mut d.has_z, tr("The controller moves the head up and down")).on_hover_text(tr("Shows Z buttons in the Laser panel, to set the focus")).changed();
            ui.end_row();
            ui.label(tr("Power mode"));
            save |= ui.add_enabled(d.controller.has_dynamic(), egui::Checkbox::new(&mut d.dynamic_power, tr("Dynamic (M4) — lower power in corners"))).changed();
            ui.end_row();
        });
        ui.separator();
        ui.label(RichText::new(tr("Cut optimization")).strong()).on_hover_text(tr("The order the laser cuts shapes on the same layer (LightBurn's defaults)"));
        let o = &mut app.settings.device.opt;
        save |= ui.checkbox(&mut o.reduce_travel, tr("Reduce travel moves (go to the nearest shape next)")).changed();
        save |= ui.checkbox(&mut o.inner_first, tr("Cut inner shapes first")).changed();
        save |= ui.checkbox(&mut o.best_direction, tr("Choose best direction (open lines from either end)")).changed();
        save |= ui.checkbox(&mut o.best_start, tr("Choose best starting point (closed shapes)")).changed();
        ui.label(RichText::new(tr("Layers are cut in the order of the Layers list; within a layer the options above apply.")).size(11.0).weak());
        ui.separator();
        ui.label(RichText::new(tr("AI outlines")).strong());
        save |= ai_settings_ui(ui, app);
        ui.separator();
        ui.label(RichText::new(tf!("Settings file: {0}", 0 = crate::settings::Settings::path().map(|p| p.display().to_string()).unwrap_or_default())).size(10.5));
    });
    if retheme {
        app.apply_theme(ctx);
        save = true;
    }
    if save {
        let _ = app.settings.save();
        app.view.fitted = app.view.fitted && true;
    }
    if !open {
        app.win_settings = false;
    }
    if replay {
        app.win_settings = false;
        app.tour = Some(0);
    }
}

/// The laser's (0, 0): a 3 × 3 grid where the four corners and the center can be picked. Returns whether
/// it changed. `center`: offer the center too.
fn origin_picker(ui: &mut egui::Ui, origin: &mut [u8; 2], center: bool) -> bool {
    let mut changed = false;
    let now = crate::gcode::valid_origin(*origin);
    egui::Grid::new("origin_picker").spacing(vec2(2.0, 2.0)).show(ui, |ui| {
        // rows from the rear (top of the screen) to the front
        for y in [2u8, 1, 0] {
            for x in [0u8, 1, 2] {
                let spot = [x, y];
                // the middle of an edge isn't offered
                if crate::gcode::valid_origin(spot) != spot || (spot == [1, 1] && !center) {
                    ui.label("");
                    continue;
                }
                let on = now == spot;
                // plain buttons: the chosen one is highlighted (the interface font has no dot signs)
                let b = ui.add(egui::Button::new("").selected(on).min_size(vec2(26.0, 20.0))).on_hover_text(crate::gcode::origin_name(spot));
                if b.clicked() && !on {
                    *origin = spot;
                    changed = true;
                }
            }
            ui.end_row();
        }
    });
    ui.label(tf!("{0} is (0, 0)", 0 = crate::gcode::origin_name(now)));
    changed
}

fn trace(ctx: &Context, app: &mut App) {
    if !app.win_trace {
        return;
    }
    let Some(idx) = app.trace.target.and_then(|id| app.index_of_id(id)) else {
        app.win_trace = false;
        return;
    };
    // recompute the preview when the settings change
    let key = (app.doc.shapes[idx].id, app.trace.params.clone());
    if app.trace.preview_for.as_ref() != Some(&key) {
        let s = app.doc.shapes[idx].clone();
        if let ShapeKind::Bitmap { w, h, data, adjust } = &s.kind {
            let gray = crate::imaging::adjusted_gray(data, adjust);
            let (iw, ih) = (data.width as usize, data.height as usize);
            let px = crate::imaging::trace(&gray, iw, ih, &app.trace.params);
            app.trace.preview = crate::imaging::pixels_to_shape_space(px.clone(), *w, *h, data.width, data.height, &s.xform);
            app.trace.preview_px = px;
            // thumbnail: what gets traced (black = ink) or the adjusted original
            let step = (iw.max(ih) / 900).max(1);
            let (tw, th) = (iw.div_ceil(step), ih.div_ceil(step));
            let mask = crate::imaging::ink_mask(&gray, &app.trace.params);
            let mut pix = Vec::with_capacity(tw * th);
            for y in 0..th {
                for x in 0..tw {
                    let i = (y * step).min(ih - 1) * iw + (x * step).min(iw - 1);
                    pix.push(if app.trace.show_original { gray[i] } else if mask[i] { 30 } else { 245 });
                }
            }
            let img = egui::ColorImage::from_gray([tw, th], &pix);
            app.trace.thumb = Some(ctx.load_texture("trace_thumb", img, egui::TextureOptions::LINEAR));
            app.trace.thumb_size = (iw, ih);
        }
        app.trace.preview_for = Some(key);
    }
    let mut open = true;
    let mut accept = false;
    egui::Window::new(tr("Trace Image")).open(&mut open).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(380.0).show(ctx, |ui| {
        // live preview inside the window
        if let Some(tex) = &app.trace.thumb {
            let (iw, ih) = app.trace.thumb_size;
            let avail = ui.available_width().min(380.0);
            let scale = (avail / iw.max(1) as f32).min(280.0 / ih.max(1) as f32);
            let size = vec2(iw as f32 * scale, ih as f32 * scale);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let painter = ui.painter_at(rect);
            painter.image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            for l in &app.trace.preview_px {
                let pts: Vec<egui::Pos2> = l.iter().map(|p| rect.min + vec2(p.x as f32 * scale, p.y as f32 * scale)).collect();
                painter.add(egui::Shape::line(pts, egui::Stroke::new(1.5, Color32::from_rgb(30, 200, 110))));
            }
            ui.horizontal(|ui| {
                if ui.selectable_label(!app.trace.show_original, tr("What gets traced")).clicked() {
                    app.trace.show_original = false;
                    app.trace.preview_for = None;
                }
                if ui.selectable_label(app.trace.show_original, tr("Original")).clicked() {
                    app.trace.show_original = true;
                    app.trace.preview_for = None;
                }
            });
        }
        let p = &mut app.trace.params;
        egui::Grid::new("tr").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
            ui.label(tr("Method"));
            egui::ComboBox::from_id_salt("engine").selected_text(p.engine.label()).show_ui(ui, |ui| {
                for e in crate::imaging::TraceEngine::ALL {
                    ui.selectable_value(&mut p.engine, e, e.label());
                }
            });
            ui.end_row();
            ui.label(tr("Threshold"));
            ui.add(egui::Slider::new(&mut p.threshold, 0..=255)).on_hover_text(tr("Pixels darker than this are traced"));
            ui.end_row();
            ui.label(tr("Cutoff"));
            ui.add(egui::Slider::new(&mut p.cutoff, 0..=255)).on_hover_text(tr("Pixels darker than this are ignored (trace a band of grays)"));
            ui.end_row();
            ui.label(tr("Ignore less than"));
            ui.add(egui::Slider::new(&mut p.ignore_less_than, 0.0..=50.0).suffix(" px")).on_hover_text(tr("Drop specks smaller than this"));
            ui.end_row();
            ui.label(tr("Smoothness"));
            ui.add(egui::Slider::new(&mut p.smoothness, 0.0..=4.0));
            ui.end_row();
            ui.label(tr("Optimize"));
            ui.add(egui::Slider::new(&mut p.optimize, 0.0..=4.0)).on_hover_text(tr("Higher = fewer points"));
            ui.end_row();
            ui.label(tr("Trace light parts"));
            ui.checkbox(&mut p.invert, "");
            ui.end_row();
            ui.label(tr("Put on layer"));
            egui::ComboBox::from_id_salt("trace_layer").selected_text(layer_name(app.trace.layer)).show_ui(ui, |ui| {
                for l in 0..COLOR_LAYERS {
                    ui.selectable_value(&mut app.trace.layer, l, layer_name(l));
                }
            });
            ui.end_row();
            ui.label(tr("Delete image after"));
            ui.checkbox(&mut app.trace.delete_image, "");
            ui.end_row();
        });
        let pts: usize = app.trace.preview.iter().map(|l| l.len()).sum();
        ui.label(RichText::new(tf!("{0} outlines, {1} points (also shown in green on the bed)", 0 = app.trace.preview.len(), 1 = pts)).size(11.5));
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(RichText::new(tr("Add outlines")).strong()).fill(ACCENT.gamma_multiply(0.8))).clicked() {
                accept = true;
            }
            if ui.button(tr("Defaults")).clicked() {
                app.trace.params = Default::default();
            }
            if ui.button(tr("Ask AI instead…")).on_hover_text(tr("Use your AI tool of choice to find outlines")).clicked() {
                app.win_mcp = true;
            }
        });
    });
    if accept {
        let lines = std::mem::take(&mut app.trace.preview);
        let del = if app.trace.delete_image { app.trace.target } else { None };
        app.add_outlines(lines, del);
        open = false;
    }
    if !open {
        app.win_trace = false;
        app.trace.preview.clear();
        app.trace.preview_px.clear();
        app.trace.preview_for = None;
    }
}

/// The AI key: entered once, then only shown as saved. Returns a new key to save (empty: forget it).
fn key_field(ui: &mut egui::Ui, ai: &crate::settings::AiConfig, draft: &mut String, saving: bool, hint: &str) -> Option<String> {
    let mut out = None;
    ui.horizontal(|ui| {
        if saving {
            ui.spinner();
            ui.label(tr("Saving…"));
        } else if ai.key_stored || !ai.api_key.is_empty() {
            ui.label(tr("Saved"));
            if ui.button(tr("Forget it")).on_hover_text(tr("Removes the key from this computer")).clicked() {
                out = Some(String::new());
            }
        } else {
            let r = ui.add(egui::TextEdit::singleline(draft).password(true).hint_text(hint));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.add_enabled(!draft.trim().is_empty(), egui::Button::new(tr("Save"))).clicked() || enter) && !draft.trim().is_empty() {
                out = Some(std::mem::take(draft).trim().to_string());
            }
        }
    });
    out
}

/// AI provider settings, shared by Settings and the AI Outline window. Returns true if anything changed.
pub fn ai_settings_ui(ui: &mut egui::Ui, app: &mut App) -> bool {
    use crate::settings::AiProvider;
    let mut changed = false;
    ui.label(RichText::new(tr("Optional. The built-in tracers are open source and work offline; an AI tool can help with photos where a brightness trace isn't enough.")).size(11.5));
    let mut new_key = None;
    let saving = app.key_saving.is_some();
    let ai = &mut app.settings.ai;
    egui::ComboBox::from_id_salt("ai_provider").selected_text(ai.provider.label()).width(320.0).show_ui(ui, |ui| {
        for p in AiProvider::ALL {
            changed |= ui.selectable_value(&mut ai.provider, p, p.label()).changed();
        }
    });
    egui::Grid::new("ai_cfg").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
        match ai.provider {
            AiProvider::Anthropic => {
                ui.label(tr("API key"));
                new_key = key_field(ui, ai, &mut app.key_draft, saving, tr("leave empty to use ANTHROPIC_API_KEY"));
                ui.end_row();
                ui.label(tr("Model"));
                changed |= ui.add(egui::TextEdit::singleline(&mut ai.anthropic_model).hint_text(tr("claude-opus-5-5"))).changed();
                ui.end_row();
            }
            AiProvider::OpenAiCompatible => {
                ui.label(tr("Server"));
                changed |= ui.add(egui::TextEdit::singleline(&mut ai.openai_base_url).hint_text(tr("https://api.openai.com/v1  or  http://localhost:11434/v1"))).changed();
                ui.end_row();
                ui.label(tr("Vision model"));
                changed |= ui.add(egui::TextEdit::singleline(&mut ai.openai_model).hint_text(tr("e.g. gpt-5, llava, qwen2.5-vl"))).changed();
                ui.end_row();
                ui.label(tr("API key"));
                new_key = key_field(ui, ai, &mut app.key_draft, saving, tr("not needed for local servers"));
                ui.end_row();
            }
            AiProvider::Mcp => {
                let m = &mut app.settings.mcp;
                ui.label(tr("Command"));
                changed |= ui.add(egui::TextEdit::singleline(&mut m.command).hint_text(tr("e.g. npx, uvx, /path/to/server"))).changed();
                ui.end_row();
                ui.label(tr("Arguments"));
                changed |= ui.text_edit_singleline(&mut m.args).changed();
                ui.end_row();
                ui.label(tr("Tool name"));
                changed |= ui.text_edit_singleline(&mut m.tool).changed();
                ui.end_row();
            }
        }
    });
    if let Some(k) = new_key {
        app.save_ai_key(k, Some(ui.ctx().clone()));
        changed = true;
    }
    if app.settings.ai.provider != AiProvider::Mcp && app.settings.ai.key_stored {
        ui.label(RichText::new(tr("The key is in this computer's password store.")).size(10.5));
    } else if app.settings.ai.provider != AiProvider::Mcp && !app.settings.ai.api_key.is_empty() {
        ui.label(RichText::new(tr("The key is saved in your BurnCraft settings file on this computer.")).size(10.5));
    }
    ui.label(RichText::new(tr("BurnCraft is also an MCP server: run “burncraft --mcp” so an assistant can trace images and add outlines to projects.")).size(10.5));
    changed
}

fn mcp(ctx: &Context, app: &mut App) {
    if !app.win_mcp {
        return;
    }
    let now = ctx.input(|i| i.time);
    // collect a finished background job
    if let McpState::Running { target, rx, .. } = &app.mcp {
        if let Ok(res) = rx.try_recv() {
            let target = *target;
            app.mcp = match res {
                Ok(px_lines) => {
                    let lines = match app.index_of_id(target).map(|i| app.doc.shapes[i].clone()) {
                        Some(s) => match &s.kind {
                            ShapeKind::Bitmap { w, h, data, .. } => crate::imaging::pixels_to_shape_space(px_lines, *w, *h, data.width, data.height, &s.xform),
                            _ => Vec::new(),
                        },
                        None => Vec::new(),
                    };
                    McpState::Done { target, lines }
                }
                Err(e) => McpState::Failed(e),
            };
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
    let mut open = true;
    let mut start = false;
    let mut accept = false;
    let mut save = false;
    egui::Window::new(tr("AI Outline")).open(&mut open).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(420.0).show(ctx, |ui| {
        ui.label(tr("Send the selected image to your AI tool and get back vector outlines."));
        ui.add_space(4.0);
        save |= ai_settings_ui(ui, app);
        ui.separator();
        ui.label(tr("What to look for"));
        save |= ui.add(egui::TextEdit::multiline(&mut app.settings.mcp.instructions).desired_rows(2).desired_width(f32::INFINITY)).changed();
        ui.horizontal(|ui| {
            ui.label(tr("Put on layer"));
            egui::ComboBox::from_id_salt("mcp_layer").selected_text(layer_name(app.trace.layer)).show_ui(ui, |ui| {
                for l in 0..COLOR_LAYERS {
                    ui.selectable_value(&mut app.trace.layer, l, layer_name(l));
                }
            });
        });
        match &app.mcp {
            McpState::Idle => {}
            McpState::Running { started, .. } => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tf!("Waiting for the AI… {0}s", 0 = format_args!("{:.0}", now - started)));
                });
            }
            McpState::Done { lines, .. } => {
                ui.label(RichText::new(tf!("Got {0} outlines (green on the bed).", 0 = lines.len())).color(Color32::from_rgb(70, 200, 110)));
            }
            McpState::Failed(e) => {
                ui.label(RichText::new(e).color(Color32::from_rgb(235, 90, 80)));
            }
        }
        ui.horizontal(|ui| {
            let running = matches!(app.mcp, McpState::Running { .. });
            let ready = app.settings.ai.provider != crate::settings::AiProvider::Mcp || !app.settings.mcp.command.trim().is_empty();
            if ui.add_enabled(!running && ready, egui::Button::new(tr("Ask"))).clicked() {
                start = true;
            }
            if matches!(app.mcp, McpState::Done { .. }) && ui.add(egui::Button::new(RichText::new(tr("Add outlines")).strong()).fill(ACCENT.gamma_multiply(0.8))).clicked() {
                accept = true;
            }
        });
    });
    if save {
        let _ = app.settings.save();
    }
    if start {
        if let Some(i) = app.trace.target.and_then(|id| app.index_of_id(id)) {
            if let ShapeKind::Bitmap { data, adjust, .. } = &app.doc.shapes[i].kind {
                let gray = crate::imaging::adjusted_gray(data, adjust);
                let img = image::GrayImage::from_raw(data.width, data.height, gray).unwrap();
                let mut png = Vec::new();
                let _ = img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
                let (w, h) = (data.width, data.height);
                let ai = app.settings.ai.clone();
                let mcp_cfg = app.settings.mcp.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(crate::ai::derive_outlines(&ai, &mcp_cfg, &png, w, h));
                    ctx2.request_repaint();
                });
                app.mcp = McpState::Running { target: app.doc.shapes[i].id, rx, started: now };
            }
        }
    }
    if accept {
        if let McpState::Done { lines, .. } = std::mem::replace(&mut app.mcp, McpState::Idle) {
            app.add_outlines(lines, None);
        }
        open = false;
    }
    if !open {
        app.win_mcp = false;
        if !matches!(app.mcp, McpState::Running { .. }) {
            app.mcp = McpState::Idle;
        }
    }
}

fn search(ctx: &Context, app: &mut App, run: &mut Vec<Action>) {
    if !app.win_search {
        return;
    }
    let q = app.search_text.to_lowercase();
    let mut hits: Vec<Action> = Action::ALL
        .iter()
        .copied()
        .filter(|a| q.is_empty() || a.label().to_lowercase().contains(&q) || a.group().to_lowercase().contains(&q) || a.tip().to_lowercase().contains(&q))
        .collect();
    hits.sort_by_key(|a| !a.label().to_lowercase().starts_with(&q));
    let screen = ctx.content_rect();
    let mut close = false;
    egui::Area::new(egui::Id::unique("cmd_search")).fixed_pos(egui::pos2(screen.center().x - 220.0, screen.top() + 110.0)).order(egui::Order::Foreground).show(ctx, |ui| {
        let col = theme::colors(ui.visuals().dark_mode);
        egui::Frame::popup(ui.style()).fill(col.panel).inner_margin(10.0).show(ui, |ui| {
            ui.set_width(440.0);
            let r = ui.add(egui::TextEdit::singleline(&mut app.search_text).hint_text(tr("Search commands…")).desired_width(f32::INFINITY).font(egui::TextStyle::Heading));
            r.request_focus();
            let (down, up, enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
            if r.changed() {
                app.search_index = 0;
            }
            if down {
                app.search_index = (app.search_index + 1).min(hits.len().saturating_sub(1));
            }
            if up {
                app.search_index = app.search_index.saturating_sub(1);
            }
            if esc {
                close = true;
            }
            ui.add_space(4.0);
            for (k, a) in hits.iter().take(9).enumerate() {
                let sel = k == app.search_index;
                let resp = ui.horizontal(|ui| {
                    let (rr, _) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
                    crate::icons::paint(ui.painter(), rr, a.icon(), &crate::ribbon::pal(ui, sel, app.enabled(*a)));
                    let r = ui.selectable_label(sel, format!("{}   ·  {}", a.label(), a.group()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(app.settings.keymap.label(*a)).monospace().color(col.weak));
                    });
                    r
                });
                if resp.inner.clicked() || (sel && enter) {
                    run.push(*a);
                    close = true;
                }
            }
            if hits.is_empty() {
                ui.label(tr("No matching command"));
            }
        });
    });
    if close {
        app.win_search = false;
    }
}

fn notes(ctx: &Context, app: &mut App) {
    if !app.win_notes {
        return;
    }
    let mut open = true;
    egui::Window::new(tr("Project notes")).open(&mut open).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_size(vec2(360.0, 240.0)).show(ctx, |ui| {
        if ui.add(egui::TextEdit::multiline(&mut app.doc.notes).desired_width(f32::INFINITY).desired_rows(10)).changed() {
            app.dirty = true;
        }
    });
    if !open {
        app.win_notes = false;
    }
}

fn array(ctx: &Context, app: &mut App) {
    if !app.win_array {
        return;
    }
    let u = app.settings.units;
    let mut open = true;
    let mut go = false;
    let editing = app.array_edit.is_some();
    egui::Window::new(if editing { tr("Edit Grid Array") } else { tr("Grid Array") }).open(&mut open).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).show(ctx, |ui| {
        // the size of what is being copied (the array's originals when editing)
        let src: Vec<usize> = match app.array_edit.and_then(|ai| app.doc.arrays.get(ai)) {
            Some(a) => a.sources.iter().filter_map(|id| app.doc.shapes.iter().position(|s| s.id == *id)).collect(),
            None => app.sel.clone(),
        };
        let bb = crate::ops::selection_bbox(&app.doc, &src);
        let (bw, bh) = if bb.is_empty() { (0.0, 0.0) } else { (bb.width(), bb.height()) };
        let c2c = &mut app.array_c2c;
        let (c, r, gx, gy) = &mut app.array;
        // Grid Array dialog (same options as LightBurn's): spacing either
        // "Distance from Center to Center" or "Padding Between Edges"
        ui.horizontal(|ui| {
            ui.selectable_value(c2c, false, tr("Padding Between Edges"));
            ui.selectable_value(c2c, true, tr("Distance from Center to Center"));
        });
        egui::Grid::new("arr").num_columns(2).show(ui, |ui| {
            ui.label(tr("X Columns"));
            ui.add(crate::settings::num(c).range(1..=100));
            ui.end_row();
            ui.label(tr("Y Rows"));
            ui.add(crate::settings::num(r).range(1..=100));
            ui.end_row();
            let off = |c2c: bool, size: f64| if c2c { size } else { 0.0 };
            ui.label(tr("X Spacing"));
            let mut sx = *gx + off(*c2c, bw);
            if ui.add(u.len(&mut sx, -100000.0, 100000.0, 0.5)).changed() {
                *gx = sx - off(*c2c, bw);
            }
            ui.end_row();
            ui.label(tr("Y Spacing"));
            let mut sy = *gy + off(*c2c, bh);
            if ui.add(u.len(&mut sy, -100000.0, 100000.0, 0.5)).changed() {
                *gy = sy - off(*c2c, bh);
            }
            ui.end_row();
        });
        // "Total Size: %1 %3 x %2 %3  (Count: %4)"
        let tw = *c as f64 * bw + (*c as f64 - 1.0).max(0.0) * *gx;
        let th = *r as f64 * bh + (*r as f64 - 1.0).max(0.0) * *gy;
        ui.label(RichText::new(tf!("Total Size: {0} {u2} x {1} {u2}  (Count: {2})", 0 = fmt_num(u.round(tw)), u2 = u.suffix(), 1 = fmt_num(u.round(th)), 2 = *c * *r)).size(11.5));
        go = ui.button(if editing { tr("Update array") } else { tr("Make copies") }).clicked();
    });
    if go && (editing || !app.sel.is_empty()) {
        let (cols, rows, gap_x, gap_y) = app.array;
        let sel = app.sel.clone();
        app.make_array(crate::relations::ArrayKind::Grid { cols, rows, gap_x, gap_y }, &sel);
        open = false;
    }
    if !open {
        app.win_array = false;
        app.array_edit = None;
    }
}

fn offset(ctx: &Context, app: &mut App) {
    if !app.win_offset {
        app.offset_preview.clear();
        return;
    }
    use crate::ops::{OffsetDir, OffsetJoin};
    let now = ctx.input(|i| i.time);
    let u = app.settings.units;
    let mut open = true;
    let mut go = false;
    let before = app.offset_opts;
    egui::Window::new(tr("Offset Shapes")).open(&mut open).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(300.0).show(ctx, |ui| {
        let o = &mut app.offset_opts;
        egui::Grid::new("off").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
            ui.label(tr("Distance"));
            ui.add(u.len(&mut o.dist, 0.0, crate::ops::OffsetOpts::MAX_DIST, crate::ops::OffsetOpts::DIST_STEP * 0.1)).on_hover_text(tr("How far the generated offset curve will be from the source shapes"));
            ui.end_row();
            ui.label(tr("Direction"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut o.dir, OffsetDir::Outward, tr("Outward"));
                ui.selectable_value(&mut o.dir, OffsetDir::Inward, tr("Inward"));
                ui.selectable_value(&mut o.dir, OffsetDir::Both, tr("Both"));
            });
            ui.end_row();
            ui.label(tr("Corners"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut o.join, OffsetJoin::Round, tr("Round"));
                ui.selectable_value(&mut o.join, OffsetJoin::Bevel, tr("Bevel"));
                ui.selectable_value(&mut o.join, OffsetJoin::Corner, tr("Corner"));
            });
            ui.end_row();
            ui.label(tr("Outer Shapes Only"));
            ui.checkbox(&mut o.outer_only, "").on_hover_text(tr("Only offset the outer shapes - useful when you just want an outline"));
            ui.end_row();
            ui.label(tr("Select Resulting Objects"));
            ui.checkbox(&mut o.select_result, "").on_hover_text(tr("After offsetting, the resulting shapes will replace the current selection"));
            ui.end_row();
            ui.label(tr("Delete Original Objects"));
            ui.checkbox(&mut o.replace, "").on_hover_text(tr("After offsetting, the original shapes will be deleted"));
            ui.end_row();
            ui.label(tr("Optimize / Simplify Results"));
            ui.checkbox(&mut o.optimize, "").on_hover_text(tr("After offsetting, the resulting curves are simplified to reduce the complexity of the output"));
            ui.end_row();
            if o.optimize {
                ui.label(tr("Tolerance"));
                ui.add(u.len(&mut o.simplify, 0.0, crate::ops::OffsetOpts::MAX_TOL, crate::ops::OffsetOpts::TOL_STEP).max_decimals(5));
                ui.end_row();
            }
        });
        if crate::ops::selection_overlaps(&app.doc, &app.sel) {
            ui.label(RichText::new(tr("Intersecting shapes detected: some selected shapes overlap. Offsets are applied to each shape on its own, which may give unexpected results — consider combining them first (Modify → Union).")).size(11.5).color(Color32::from_rgb(240, 170, 40)));
        }
        ui.label(RichText::new(tr("The result is previewed in orange on the bed.")).size(11.5));
        go = ui.add(egui::Button::new(RichText::new(tr("Offset")).strong()).fill(ACCENT.gamma_multiply(0.8))).clicked();
    });
    if before != app.offset_opts || app.offset_preview.is_empty() {
        app.offset_preview = crate::ops::offset_preview(&app.doc, &app.sel, &app.offset_opts);
    }
    if go {
        let before = app.doc.clone();
        let sel = app.sel.clone();
        match crate::ops::offset(&mut app.doc, &sel, &app.offset_opts) {
            Ok(s) => {
                app.undo.push((before, sel));
                app.redo.clear();
                app.touch();
                if app.offset_opts.select_result {
                    app.sel = s;
                }
                app.sel_valid();
                open = false;
            }
            Err(e) => app.error(e, now),
        }
    }
    if !open {
        app.win_offset = false;
        app.offset_preview.clear();
    }
}

fn circular(ctx: &Context, app: &mut App) {
    if !app.win_circular {
        return;
    }
    let u = app.settings.units;
    let mut open = true;
    let mut go = false;
    let editing = app.array_edit.is_some();
    egui::Window::new(if editing { tr("Edit Circular Array") } else { tr("Circular Array") }).open(&mut open).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(300.0).show(ctx, |ui| {
        let (count, span, rotate, center) = &mut app.circular;
        egui::Grid::new("circ").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
            ui.label(tr("Copies (total)"));
            ui.add(crate::settings::num(count).range(2..=360));
            ui.end_row();
            ui.label(tr("Angle"));
            ui.add(crate::settings::num(span).range(-360.0..=360.0).suffix("°")).on_hover_text(tr("360° spreads the copies evenly all the way round"));
            ui.end_row();
            ui.label(tr("Center X"));
            ui.add(u.len(&mut center.x, -100000.0, 100000.0, 0.5));
            ui.end_row();
            ui.label(tr("Center Y"));
            ui.add(u.len(&mut center.y, -100000.0, 100000.0, 0.5));
            ui.end_row();
            ui.label(tr("Rotate copies"));
            ui.checkbox(rotate, "").on_hover_text(tr("Turn each copy to face the center, like spokes"));
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button(tr("Center of bed")).clicked() {
                *center = p2(app.settings.device.width / 2.0, app.settings.device.height / 2.0);
            }
            if ui.button(tr("Below selection")).clicked() {
                let b = crate::ops::selection_bbox(&app.doc, &app.sel);
                *center = p2(b.center().x, b.min.y - b.height().max(10.0));
            }
            // LightBurn: "Use Last Selected Object Position As Center"
            if ui.add_enabled(app.sel.len() >= 2, egui::Button::new(tr("Last selected shape"))).on_hover_text(tr("Use the center of the last selected shape (it isn't copied)")).clicked() {
                if let Some(last) = app.sel.pop() {
                    *center = app.doc.shapes[last].bbox().center();
                }
            }
        });
        ui.label(RichText::new(tr("The center is marked with a cross on the bed.")).size(11.5));
        go = ui.add(egui::Button::new(RichText::new(if editing { tr("Update array") } else { tr("Make copies") }).strong()).fill(ACCENT.gamma_multiply(0.8))).clicked();
    });
    if go && (editing || !app.sel.is_empty()) {
        let (count, span, rotate, center) = app.circular;
        let sel = app.sel.clone();
        app.make_array(crate::relations::ArrayKind::Circular { count, span, rotate, center }, &sel);
        open = false;
    }
    if !open {
        app.win_circular = false;
        app.array_edit = None;
    }
}

fn along_curve(ctx: &Context, app: &mut App) {
    if !app.win_curve {
        return;
    }
    let u = app.settings.units;
    let mut open = true;
    let mut go = false;
    let title = if app.curve_dlg.0 { tr("Align to Path") } else { tr("Pattern on Path") };
    egui::Window::new(title).open(&mut open).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(320.0).show(ctx, |ui| {
        let (align, _, rotate, anchor) = &mut app.curve_dlg;
        let pc = &mut app.path_copy;
        ui.horizontal(|ui| {
            ui.selectable_value(align, false, tr("Copy along the curve"));
            ui.selectable_value(align, true, tr("Move onto the curve"));
        });
        egui::Grid::new("curve").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
            if !*align {
                ui.radio_value(&mut pc.by_spacing, false, tr("Number of Copies"));
                ui.add_enabled(!pc.by_spacing, crate::settings::num(&mut pc.copies).range(1..=crate::sketch::PATH_COPIES_MAX));
                ui.end_row();
                ui.radio_value(&mut pc.by_spacing, true, tr("Space Between Copies"));
                ui.add_enabled(pc.by_spacing, u.len(&mut pc.spacing, crate::sketch::PATH_SPACING_MIN, crate::sketch::PATH_SPACING_MAX, 0.5));
                ui.end_row();
                ui.label(tr("Rotate Copies"));
                ui.checkbox(&mut pc.rotate, "").on_hover_text(tr("Turn each copy by how much the path has turned since the start"));
                ui.end_row();
                ui.checkbox(&mut pc.scale, tr("Scale Copies"));
                ui.add_enabled(pc.scale, crate::settings::num(&mut pc.scale_pct).range(1.0..=2000.0).suffix(" %")).on_hover_text(tr("Size of the last copy; the ones between grow or shrink evenly"));
                ui.end_row();
            } else {
                ui.label(tr("Follow the curve"));
                ui.checkbox(rotate, "").on_hover_text(tr("Turn each piece to follow the direction of the curve"));
                ui.end_row();
                ui.label(tr("Sit on the curve by"));
                ui.horizontal(|ui| {
                    ui.selectable_value(anchor, crate::sketch::CurveAnchor::Center, tr("Center"));
                    ui.selectable_value(anchor, crate::sketch::CurveAnchor::Bottom, tr("Bottom"));
                });
                ui.end_row();
            }
        });
        let ok = app.sel.len() >= 2 || app.array_edit.is_some();
        ui.label(RichText::new(if ok { tr("The last selected shape is the curve. Copies start where the curve passes nearest the shapes and keep their offset from it.") } else { tr("Select the shapes, then Shift-click the curve last.") }).size(11.5));
        let label = if *align { tr("Align") } else if app.array_edit.is_some() { tr("Update array") } else { tr("Make copies") };
        go = ui.add_enabled(ok, egui::Button::new(RichText::new(label).strong()).fill(ACCENT.gamma_multiply(0.8))).clicked();
    });
    if go {
        let sel = app.sel.clone();
        let (align, _, rotate, anchor) = app.curve_dlg;
        if align {
            app.checkpoint();
            let curve = *sel.last().unwrap();
            crate::sketch::align_to_path(&mut app.doc, &sel, curve, rotate, anchor);
            app.touch();
        } else {
            let curve_id = match app.array_edit.and_then(|ai| app.doc.arrays.get(ai)).map(|a| a.kind.clone()) {
                Some(crate::relations::ArrayKind::Path { curve, .. }) => Some(curve),
                _ => sel.last().and_then(|i| app.doc.shapes.get(*i)).map(|s| s.id),
            };
            if let Some(curve) = curve_id {
                let sources: Vec<usize> = sel.iter().copied().filter(|i| app.doc.shapes.get(*i).map(|s| s.id != curve).unwrap_or(false)).collect();
                app.make_array(crate::relations::ArrayKind::Path { curve, opts: app.path_copy }, &sources);
            }
        }
        open = false;
    }
    if !open {
        app.win_curve = false;
        app.array_edit = None;
    }
}

fn barcode(ctx: &Context, app: &mut App) {
    if !app.win_barcode {
        return;
    }
    use crate::barcode::{encode, outlines, Kind};
    let u = app.settings.units;
    let mut open = true;
    let mut add = false;
    egui::Window::new(tr("Barcode / QR Code")).open(&mut open).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(360.0).show(ctx, |ui| {
        let st = &mut app.barcode;
        ui.horizontal_wrapped(|ui| {
            for k in Kind::ALL {
                ui.selectable_value(&mut st.kind, k, k.label());
            }
        });
        ui.label(RichText::new(st.kind.hint()).size(11.5));
        ui.add(egui::TextEdit::singleline(&mut st.text).desired_width(f32::INFINITY));
        egui::Grid::new("bc").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
            ui.label(tr("Width"));
            ui.add(u.len(&mut st.width, 5.0, 500.0, 0.5));
            ui.end_row();
            if !st.kind.is_2d() {
                ui.label(tr("Bar height"));
                ui.add(u.len(&mut st.height, 2.0, 300.0, 0.5));
                ui.end_row();
                ui.label(tr("Digits/text under bars"));
                ui.checkbox(&mut st.human_text, "");
                ui.end_row();
            }
            ui.label(tr("Quiet zone"));
            ui.checkbox(&mut st.quiet_zone, "").on_hover_text(tr("Blank margin scanners need around the code"));
            ui.end_row();
            ui.label(tr("Invert (dark materials)"));
            ui.checkbox(&mut st.invert, "").on_hover_text(tr("Burn the light parts instead, for slate, anodized metal or dark wood"));
            ui.end_row();
        });
        match encode(st.kind, &st.text) {
            Ok(m) => {
                let lines = outlines(st, &m);
                let b = lines.iter().fold(BBox::EMPTY, |b, l| b.union(&BBox::from_points(l)));
                let avail = ui.available_width().min(340.0);
                let scale = (avail as f64 / b.width().max(1.0)).min(200.0 / b.height().max(1.0));
                let size = vec2((b.width() * scale) as f32 + 16.0, (b.height() * scale) as f32 + 16.0);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let p = ui.painter_at(rect);
                p.rect_filled(rect, 4.0, if st.invert { Color32::from_rgb(40, 40, 44) } else { Color32::WHITE });
                for l in &lines {
                    let lb = BBox::from_points(l);
                    let tl = rect.min + vec2(8.0 + ((lb.min.x - b.min.x) * scale) as f32, 8.0 + ((b.max.y - lb.max.y) * scale) as f32);
                    let r = egui::Rect::from_min_size(tl, vec2((lb.width() * scale) as f32, (lb.height() * scale) as f32));
                    p.rect_filled(r, 0.0, if st.invert { Color32::from_rgb(235, 225, 200) } else { Color32::BLACK });
                }
                ui.label(RichText::new(tf!("{0} modules · {1} rectangles · {2} × {3} {4}", 0 = if st.kind.is_2d() { format!("{}×{}", m.w, m.h) } else { m.w.to_string() }, 1 = lines.len(), 2 = fmt_num(u.round(b.width())), 3 = fmt_num(u.round(b.height())), 4 = u.suffix())).size(11.0));
                add = ui.add(egui::Button::new(RichText::new(tr("Add to project")).strong()).fill(ACCENT.gamma_multiply(0.8))).clicked();
            }
            Err(e) => {
                ui.label(RichText::new(e).color(Color32::from_rgb(235, 90, 80)));
            }
        }
    });
    if add {
        let st = app.barcode.clone();
        if let Ok(m) = encode(st.kind, &st.text) {
            let lines = outlines(&st, &m);
            let layer = app.current_layer_for_vectors();
            let c = p2(app.settings.device.width / 2.0, app.settings.device.height / 2.0);
            let code = Shape::new(ShapeKind::Path(PathData::from_polylines(&lines)), Xform::translate(c.x, c.y), layer);
            app.checkpoint();
            if !st.kind.is_2d() && st.human_text {
                let b = code.bbox();
                let txt = Shape::new(
                    ShapeKind::Text { text: st.text.clone(), font: String::new(), height: (st.height * 0.18).max(2.0), style: Default::default(), backup: None },
                    Xform::translate(c.x, b.min.y - st.height * 0.25),
                    layer,
                );
                app.doc.shapes.push(Shape::new(ShapeKind::Group(vec![code, txt]), Xform::IDENTITY, layer));
            } else {
                app.doc.shapes.push(code);
            }
            let fresh = app.doc.cut(layer).is_none();
            app.doc.sync_cuts();
            if fresh {
                app.doc.cut_mut(layer).mode = CutMode::Fill;
            }
            app.sel = vec![app.doc.shapes.len() - 1];
            open = false;
        }
    }
    if !open {
        app.win_barcode = false;
    }
}

fn toasts(ctx: &Context, app: &mut App) {
    let now = ctx.input(|i| i.time);
    app.toasts.retain(|t| t.until > now);
    if app.toasts.is_empty() {
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("toasts")).anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -70.0)).order(egui::Order::Tooltip).interactable(false).show(ctx, |ui| {
        let _ = screen;
        for t in &app.toasts {
            let col = theme::colors(ui.visuals().dark_mode);
            egui::Frame::popup(ui.style()).fill(if t.error { Color32::from_rgb(120, 36, 30) } else { col.panel }).show(ui, |ui| {
                ui.label(RichText::new(&t.text).color(if t.error { Color32::WHITE } else { col.text }));
            });
        }
    });
}

#[allow(dead_code)]
fn _unused(_: P2) {}

/// Nest: options, run / stop, then preview with Apply / Cancel.
fn nest(ctx: &Context, app: &mut App) {
    use crate::nest::{Rotations, SheetChoice};
    if !app.win_nest {
        return;
    }
    let u = app.settings.units;
    let mut open = true;
    let (mut save, mut start, mut apply, mut cancel, mut stop) = (false, false, false, false, false);
    let now = ctx.input(|i| i.time);
    let running = app.nest_job.is_some();
    let progress = app.nest_job.as_ref().map(|j| (j.progress(), j.stopping()));
    let stale = app.nest_result.as_ref().map(|(_, rev)| *rev != app.rev).unwrap_or(false);
    let n_sel = app.sel.len();
    egui::Window::new(tr("Nest")).open(&mut open).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(440.0).show(ctx, |ui| {
        ui.label(RichText::new(tr("Select the shapes to nest. To nest into another shape (an offcut, or a rectangle you drew), select it last and choose \u{201c}Last selected shape\u{201d}.")).size(11.5).weak());
        let s = &mut app.settings.nest;
        egui::Grid::new("nest").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
            ui.label(tr("Sheet"));
            ui.horizontal(|ui| {
                save |= ui.selectable_value(&mut s.sheet, SheetChoice::WorkArea, tr("Work area")).changed();
                save |= ui.selectable_value(&mut s.sheet, SheetChoice::LastSelected, tr("Last selected shape")).on_hover_text(tr("It stays where it is; its holes are avoided")).changed();
            });
            ui.end_row();
            ui.label(tr("Spacing"));
            save |= ui.add(u.len(&mut s.spacing, 0.0, 100.0, 0.1)).on_hover_text(tr("The smallest gap between two parts")).changed();
            ui.end_row();
            ui.label(tr("Margin"));
            save |= ui.add(u.len(&mut s.margin, 0.0, 100.0, 0.1)).on_hover_text(tr("The smallest gap from the sheet's edge")).changed();
            ui.end_row();
            ui.label(tr("Rotations"));
            ui.horizontal(|ui| {
                save |= ui.selectable_value(&mut s.rotations, Rotations::None, tr("None##rotations")).changed();
                save |= ui.selectable_value(&mut s.rotations, Rotations::Quarter, tr("90° steps")).changed();
                save |= ui.selectable_value(&mut s.rotations, Rotations::Every, tr("Every")).changed();
                if s.rotations == Rotations::Every {
                    save |= ui.add(crate::settings::num(&mut s.step).range(1.0..=180.0).suffix("°")).changed();
                }
            });
            ui.end_row();
            ui.label(tr("Mirroring"));
            save |= ui.checkbox(&mut s.mirror, tr("Allowed")).on_hover_text(tr("Parts may be flipped over (not for engraving one side only!)")).changed();
            ui.end_row();
            ui.label(tr("Holes"));
            save |= ui.checkbox(&mut s.in_holes, tr("Small parts may go inside bigger parts' holes")).changed();
            ui.end_row();
            ui.label(tr("Copies"));
            ui.horizontal(|ui| {
                save |= ui.add_enabled(!s.fill, crate::settings::num(&mut s.copies).range(1..=500)).on_hover_text(tr("How many of each selected part")).changed();
                save |= ui.checkbox(&mut s.fill, tr("Fill the sheet with as many as fit")).changed();
            });
            ui.end_row();
            ui.label(tr("Precision"));
            ui.horizontal(|ui| {
                save |= ui.selectable_value(&mut s.fine, false, tr("Normal")).changed();
                save |= ui.selectable_value(&mut s.fine, true, tr("Fine")).on_hover_text(tr("Tighter, slower")).changed();
            });
            ui.end_row();
            ui.label(tr("Time limit"));
            save |= ui.add(crate::settings::num(&mut s.time_limit).range(0.0..=600.0).speed(0.5).suffix(" s")).on_hover_text(tr("Other orders are tried until then; the best layout is kept")).changed();
            ui.end_row();
        });
        if s.variant_count() > crate::nest::MANY_VARIANTS {
            ui.colored_label(Color32::from_rgb(230, 150, 60), tf!("Each part is tried {0} ways: nesting will be slow. Larger rotation steps (or no mirroring) are much quicker.", 0 = s.variant_count()));
        }
        ui.separator();
        if running {
            ui.horizontal(|ui| {
                let (p, stopping) = progress.unwrap_or_default();
                let (frac, text) = if stopping {
                    (1.0, tr("Stopping…").to_string())
                } else if let Some(k) = p.preparing {
                    (k as f32 / 1000.0, tr("Preparing the shapes…").to_string())
                } else if app.settings.nest.fill {
                    (1.0, tf!("Filling · {0} layout(s) tried", 0 = p.attempts))
                } else {
                    (p.placed as f32 / 1000.0, tf!("Layout {0} · {1}% of the parts placed", 0 = p.attempts + 1, 1 = p.placed / 10))
                };
                ui.add(egui::ProgressBar::new(frac).desired_width(280.0).text(text));
                stop = ui.add_enabled(!stopping, egui::Button::new(tr("Stop"))).on_hover_text(tr("Keep the best layout so far")).clicked();
            });
        } else {
            ui.horizontal(|ui| {
                start = ui.add_enabled(n_sel > 0, egui::Button::new(RichText::new(tr("Nest")).strong())).on_disabled_hover_text(tr("Select the shapes to nest first")).clicked();
                ui.label(RichText::new(tf!("{n_sel} shape(s) selected", n_sel = n_sel)).weak());
            });
        }
        if let Some((r, _)) = &app.nest_result {
            let mut text = tf!("{0} part(s) placed · {1}% of the sheet used · best of {2} layout(s)", 0 = r.placed.len(), 1 = format_args!("{:.0}", r.usage()), 2 = r.attempts);
            if r.not_placed > 0 {
                text.push_str(&tf!(" · {0} didn't fit", 0 = r.not_placed));
            }
            ui.label(RichText::new(text).strong());
            if r.partial {
                ui.colored_label(Color32::from_rgb(230, 150, 60), tr("Time ran out before a whole layout was finished: this one is part-done. Allow more time, larger rotation steps or Normal precision."));
            }
            if stale {
                ui.colored_label(Color32::from_rgb(230, 150, 60), tr("The design changed since: nest again."));
            }
            ui.label(RichText::new(tr("The new positions are shown on the canvas.")).size(11.0).weak());
            ui.horizontal(|ui| {
                apply = ui.add_enabled(!stale && !r.placed.is_empty(), egui::Button::new(tr("Apply"))).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        }
    });
    if save {
        app.save_settings(now);
    }
    if stop {
        if let Some(j) = &app.nest_job {
            j.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    if start {
        let dev = &app.settings.device;
        match crate::nest::prepare(&app.doc, &app.sel, dev.width, dev.height, &app.settings.nest) {
            Ok(job) => {
                app.nest_result = None;
                app.nest_job = Some(crate::nest::running::start(job, app.rev));
            }
            Err(e) => app.error(e, now),
        }
    }
    if apply {
        if let Some((r, _)) = app.nest_result.take() {
            app.checkpoint();
            let sel = crate::nest::apply(&mut app.doc, &r);
            app.sel = sel;
            app.touch();
            app.toast(tf!("Nested {0} part(s)", 0 = r.placed.len()), now);
        }
    }
    if cancel {
        app.nest_result = None;
    }
    if !open {
        app.win_nest = false;
        app.nest_result = None;
        if let Some(j) = &app.nest_job {
            j.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// Rotary setup: kind, axis, travel per turn and diameters.
fn rotary(ctx: &Context, app: &mut App) {
    use crate::rotary::{RotaryAxis, RotaryKind};
    if !app.win_rotary {
        return;
    }
    let u = app.settings.units;
    let mut open = true;
    let mut save = false;
    let galvo = app.settings.device.controller == crate::gcode::Controller::EzCad2;
    let gcode = app.settings.device.controller.family() == crate::gcode::Family::GCode;
    let warnings = crate::rotary::warnings(&app.doc, &app.settings.device.rotary, app.settings.units);
    egui::Window::new(tr("Rotary")).open(&mut open).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(460.0).show(ctx, |ui| {
        let r = &mut app.settings.device.rotary;
        save |= ui.checkbox(&mut r.enabled, RichText::new(tr("Use the rotary for jobs")).strong()).changed();
        if galvo {
            ui.colored_label(Color32::from_rgb(230, 150, 60), tr("Galvo rotaries aren't supported yet; this setting is ignored for galvo lasers."));
        }
        ui.label(RichText::new(tr("Draw the design flat, as if the object's surface were unrolled: its height is the distance around the object.")).size(11.5).weak());
        egui::Grid::new("rotary").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
            ui.label(tr("Type"));
            ui.horizontal(|ui| {
                save |= ui.selectable_value(&mut r.kind, RotaryKind::Roller, tr("Roller")).on_hover_text(tr("The object rests on turning rollers")).changed();
                save |= ui.selectable_value(&mut r.kind, RotaryKind::Chuck, tr("Chuck")).on_hover_text(tr("The object is held in a chuck that turns")).changed();
            });
            ui.end_row();
            ui.label(tr("Connected as"));
            ui.horizontal(|ui| {
                save |= ui.selectable_value(&mut r.axis, RotaryAxis::Y, tr("Y axis")).on_hover_text(tr("Plugged in instead of the Y motor (most diode, GRBL and K40 setups)")).changed();
                save |= ui.add_enabled(gcode, egui::Button::selectable(r.axis == RotaryAxis::A, tr("A axis"))).on_hover_text(tr("A fourth axis: the G-code says A instead of Y (G-code controllers only)")).clicked().then(|| r.axis = RotaryAxis::A).is_some();
            });
            ui.end_row();
            ui.label(tr("Travel per turn"));
            // a Y axis moves in mm (shown in the chosen units); an A axis in its own units
            let field = if r.axis == RotaryAxis::A {
                crate::settings::num(&mut r.units_per_turn).range(0.1..=100000.0).speed(0.5).suffix(tr(" units"))
            } else {
                u.len(&mut r.units_per_turn, 0.1, 100000.0, 0.5)
            };
            save |= ui
                .add(field)
                .on_hover_text(tr("How far the axis moves for one full turn of the roller or chuck. Mark it, jog until it has turned exactly once, and read the distance (an A axis set up in degrees: 360)"))
                .changed();
            ui.end_row();
            if r.kind == RotaryKind::Roller {
                ui.label(tr("Roller diameter"));
                save |= ui.add(u.len(&mut r.roller_diameter, 1.0, 500.0, 0.1)).on_hover_text(tr("The roller that drives the object")).changed();
                ui.end_row();
            }
            ui.label(tr("Object diameter"));
            save |= ui.add(u.len(&mut r.object_diameter, 1.0, 2000.0, 0.1)).changed();
            ui.end_row();
            ui.label(tr("Around the object"));
            ui.label(tf!("{0} {1} (the tallest the design can be)", 0 = fmt_num(u.round(r.circumference())), 1 = u.suffix()));
            ui.end_row();
            ui.label(tr("Direction"));
            save |= ui.checkbox(&mut r.reverse, tr("Turn the other way")).on_hover_text(tr("If burns come out upside down")).changed();
            ui.end_row();
        });
        for w in &warnings {
            ui.colored_label(Color32::from_rgb(230, 150, 60), w);
        }
        ui.label(RichText::new(tr("Frame checks the area first. The rotary turns about the middle of the design: put the laser over the middle of where you want it on the object. This is new and untested on real rotaries: try a cheap object first.")).size(11.0).weak());
    });
    if save {
        let now = ctx.input(|i| i.time);
        app.save_settings(now);
    }
    if !open {
        app.win_rotary = false;
    }
}

/// Version, how this copy was installed, and the update checker. Returns true when a setting changed.
fn about_ui(ui: &mut egui::Ui, app: &mut App) -> bool {
    use crate::update::{self, State};
    let mut save = false;
    let kind = update::detect();
    ui.label(RichText::new(tr("About BurnCraft")).strong());
    ui.label(tf!("Version {0} · {1} · {2} {3}", 0 = update::CURRENT, 1 = kind.label(), 2 = std::env::consts::OS, 3 = std::env::consts::ARCH));
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (&mut save, &app);
        ui.label(RichText::new(tr("The browser version is always the newest one: reload the page to get updates.")).size(11.0).weak());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let st = app.update.lock().map(|s| s.clone()).unwrap_or(State::Idle);
        let busy = matches!(st, State::Checking | State::Downloading { .. });
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, egui::Button::new(tr("Check for updates"))).on_hover_text(tr("Ask GitHub whether there's a newer version")).clicked() {
                update::net::check(app.update.clone());
            }
            save |= ui.checkbox(&mut app.settings.check_updates, tr("Check when BurnCraft starts")).on_hover_text(tr("Only BurnCraft's release list on GitHub is asked; nothing about you is sent")).changed();
        });
        let now = ui.input(|i| i.time);
        match st {
            State::Idle => {}
            State::Checking => {
                ui.label(tr("Checking GitHub…"));
            }
            State::UpToDate(tag) => {
                ui.label(tf!("You have the newest version ({0}).", 0 = tag.trim_start_matches('v')));
            }
            State::Available { release, asset } => {
                ui.label(RichText::new(tf!("BurnCraft {0} is available.", 0 = release.tag.trim_start_matches('v'))).color(ACCENT).strong());
                ui.horizontal_wrapped(|ui| {
                    match &asset {
                        Some(a) => {
                            if ui.button(tf!("Download {0} ({1} MB)", 0 = a.name, 1 = format_args!("{:.1}", a.size as f64 / 1_048_576.0))).on_hover_text(tr("The same kind of file and processor as this copy")).clicked() {
                                update::net::download(app.update.clone(), a.clone());
                            }
                        }
                        None => {
                            ui.label(RichText::new(tf!("This release has no {0} for {1}; download another kind from the release page.", 0 = kind.label(), 1 = std::env::consts::ARCH)).weak());
                        }
                    }
                    if ui.link(tr("What's new / all downloads")).clicked() {
                        if let Err(e) = update::net::open(&release.page) {
                            app.error(tf!("Couldn't open the browser: {e}", e = e), now);
                        }
                    }
                });
            }
            State::Downloading { asset, done } => {
                let f = if asset.size > 0 { done as f32 / asset.size as f32 } else { 0.0 };
                ui.add(egui::ProgressBar::new(f).text(tf!("Downloading {0} — {1} MB", 0 = asset.name, 1 = format_args!("{:.1}", done as f64 / 1_048_576.0))));
            }
            State::Downloaded(path) => {
                ui.label(tf!("Saved to {0}", 0 = path.display()));
                ui.horizontal(|ui| {
                    if kind.installs() && ui.button(tr("Install")).on_hover_text(tr("Opens it with your system's installer; close BurnCraft when asked")).clicked() {
                        if let Err(e) = update::net::open(&path.to_string_lossy()) {
                            app.error(tf!("Couldn't open the installer: {e}", e = e), now);
                        }
                    }
                    if ui.button(tr("Show in folder")).clicked() {
                        let dir = path.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
                        let _ = update::net::open(&dir);
                    }
                });
                if !kind.installs() {
                    ui.label(RichText::new(tr("Unpack it in place of this copy (close BurnCraft first). Your settings are kept.")).size(11.0).weak());
                }
            }
            State::Failed(e) => {
                ui.colored_label(Color32::from_rgb(230, 90, 80), tf!("Update check: {e}", e = e));
            }
        }
    }
    save
}

/// Variable text: load rows from a .csv / .txt file, pick the current row, serial numbers.
fn vartext(ctx: &Context, app: &mut App) {
    if !app.win_vartext {
        return;
    }
    let mut open = true;
    let mut changed = false;
    let mut load = false;
    let mut insert: Option<String> = None;
    let now = ctx.input(|i| i.time);
    egui::Window::new(tr("Variable Text")).open(&mut open).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(540.0).show(ctx, |ui| {
        ui.label(RichText::new(tr("Text shapes with \u{201c}Variable text\u{201d} ticked (in Properties) fill in their placeholders from the current row.")).size(12.0));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            load = ui.button(tr("Load .csv / .txt…")).clicked();
            let v = &app.doc.vartext;
            ui.label(if v.file.is_empty() { tr("No file loaded").to_string() } else { tf!("{0} · {1} row(s)", 0 = v.file, 1 = v.rows.len()) });
        });
        let mut hh = app.doc.vartext.has_headers;
        if ui.checkbox(&mut hh, tr("First row of a .csv holds the column names")).changed() {
            app.doc.vartext.set_has_headers(hh);
            changed = true;
        }
        let v = &mut app.doc.vartext;
        let n = v.rows.len();
        ui.horizontal(|ui| {
            ui.label(tr("Row"));
            if ui.add_enabled(v.row > 0, egui::Button::new(tr("Previous"))).clicked() {
                v.row -= 1;
                changed = true;
            }
            let mut r = v.row + 1;
            if ui.add_enabled(n > 0, crate::settings::num(&mut r).range(1..=n.max(1))).changed() {
                v.row = r.saturating_sub(1).min(n.saturating_sub(1));
                changed = true;
            }
            ui.label(tf!("of {n}", n = n));
            if ui.add_enabled(v.row + 1 < n, egui::Button::new(tr("Next"))).clicked() {
                v.row += 1;
                changed = true;
            }
        });
        let cols = v.columns();
        if n > 0 {
            let row_h = 20.0;
            egui::ScrollArea::both().id_salt("vt_rows").max_height(180.0).auto_shrink([false, true]).show_rows(ui, row_h, n + 1, |ui, range| {
                egui::Grid::new("vt_grid").striped(true).min_row_height(row_h).show(ui, |ui| {
                    for r in range {
                        if r == 0 {
                            ui.label(RichText::new("#").strong());
                            for c in 0..cols {
                                let h = v.headers.get(c).cloned().unwrap_or_default();
                                ui.label(RichText::new(if h.is_empty() { format!("%{c}") } else { format!("{h}  (%{c})") }).strong());
                            }
                        } else {
                            let i = r - 1;
                            if ui.selectable_label(v.row == i, format!("{}", i + 1)).clicked() {
                                v.row = i;
                                changed = true;
                            }
                            for c in 0..cols {
                                let t = v.rows[i].get(c).cloned().unwrap_or_default();
                                ui.label(if v.row == i { RichText::new(t).color(ACCENT) } else { RichText::new(t) });
                            }
                        }
                        ui.end_row();
                    }
                });
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(tr("Serial number"));
            changed |= ui.add(crate::settings::num(&mut v.serial)).changed();
            ui.label(tr("step"));
            changed |= ui.add(crate::settings::num(&mut v.serial_step)).changed();
            ui.label(tr("digits"));
            changed |= ui.add(crate::settings::num(&mut v.serial_digits).range(0..=12)).on_hover_text(tr("Pad with zeros, e.g. 4 → 0007")).changed();
        });
        changed |= ui.checkbox(&mut v.advance, tr("Move to the next row and serial number after each job is started")).changed();
        ui.separator();
        ui.label(RichText::new(tr("Placeholders")).strong());
        ui.label(RichText::new(tr("%0, %1, … a column of the current row · {Column name} · {serial} · {row} · {date} · {time} · %% for a plain %")).size(11.5).weak());
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Add to the selected text:"));
            let mut chips: Vec<String> = (0..cols).map(|c| v.headers.get(c).filter(|h| !h.trim().is_empty()).map(|h| format!("{{{h}}}")).unwrap_or(format!("%{c}"))).collect();
            chips.extend(["{serial}".to_string(), "{date}".to_string()]);
            for c in chips {
                if ui.small_button(&c).clicked() {
                    insert = Some(c);
                }
            }
        });
        // preview of the selected text shape
        let sel_text = app.sel.first().and_then(|&i| match &app.doc.shapes.get(i)?.kind {
            ShapeKind::Text { text, style, .. } => Some((text.clone(), style.variable)),
            _ => None,
        });
        match sel_text {
            Some((t, true)) => {
                ui.label(tf!("Selected text now reads: {0}", 0 = app.doc.vartext.resolve(&t)));
            }
            Some((_, false)) => {
                ui.label(RichText::new(tr("The selected text isn't variable yet; adding a placeholder ticks \u{201c}Variable text\u{201d} for it.")).weak());
            }
            None => {
                ui.label(RichText::new(tr("Select a text shape to add placeholders to it.")).weak());
            }
        }
    });
    if load {
        app.pick_file(crate::app::Pick::VarText, tr("Rows for variable text"), &["csv", "txt"], now);
    }
    if let Some(chip) = insert {
        if let Some(&i) = app.sel.first() {
            app.checkpoint();
            if let Some(ShapeKind::Text { text, style, .. }) = app.doc.shapes.get_mut(i).map(|s| &mut s.kind) {
                if !text.is_empty() && !text.ends_with(' ') {
                    text.push(' ');
                }
                text.push_str(&chip);
                style.variable = true;
            }
            changed = true;
        }
    }
    if changed {
        crate::vartext::set_current(&app.doc.vartext);
        app.touch();
    }
    if !open {
        app.win_vartext = false;
    }
}

/// Camera: choose a source, show it on the bed, and line it up with four points.
fn camera(ctx: &Context, app: &mut App) {
    if !app.win_camera {
        return;
    }
    let u = app.settings.units;
    let mut open = true;
    let mut save = false;
    let mut start: Option<String> = None;
    let mut photo = false;
    let now = ctx.input(|i| i.time);
    let (bw, bh) = (app.settings.device.width, app.settings.device.height);
    egui::Window::new(tr("Camera")).open(&mut open).vscroll(true).max_height(fit_h(ctx)).max_width(fit_w(ctx)).default_width(580.0).show(ctx, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Source"));
            #[cfg(not(target_arch = "wasm32"))]
            {
                match app.cameras.get_or_insert_with(|| crate::camera::Cameras::look(ui.ctx().clone())).found() {
                    None => {
                        ui.spinner();
                    }
                    Some(Ok(l)) => {
                        for dev in l {
                            let src = format!("usb:{dev}");
                            if ui.selectable_label(app.settings.camera.source == src, &dev).on_hover_text(tr("USB camera")).clicked() {
                                start = Some(src);
                            }
                        }
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).color(Color32::from_rgb(235, 90, 80)));
                    }
                }
                if crate::panels::icon_button(ui, crate::icons::Icon::Refresh, 16.0).on_hover_text(tr("Look for cameras again")).clicked() {
                    app.cameras = None;
                }
            }
            if ui.button(tr("Photo…")).on_hover_text(tr("Use a photo of the bed (taken from where the camera would be)")).clicked() {
                photo = true;
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        ui.horizontal(|ui| {
            ui.label(tr("Network camera"));
            ui.add(egui::TextEdit::singleline(&mut app.settings.camera.url).hint_text(tr("http://192.168.1.50/snapshot.jpg")).desired_width(280.0))
                .on_hover_text(tr("The address of a still picture (JPEG) from an IP camera or a phone camera app"));
            if ui.button(tr("Connect")).clicked() && !app.settings.camera.url.trim().is_empty() {
                start = Some(format!("url:{}", app.settings.camera.url.trim()));
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        ui.horizontal(|ui| {
            if app.camera.is_some() {
                ui.label(RichText::new(tf!("Live: {0}", 0 = app.settings.camera.source.trim_start_matches("usb:").trim_start_matches("url:"))).color(ACCENT));
                if ui.button(tr("Stop")).clicked() {
                    app.camera = None;
                }
            }
            if app.settings.camera.source.starts_with("url:") {
                ui.label(tr("every"));
                save |= ui.add(crate::settings::num(&mut app.settings.camera.interval).range(0.2..=60.0).suffix(" s")).changed();
            }
        });
        if let Some(e) = &app.camera_error {
            ui.colored_label(Color32::from_rgb(230, 90, 80), e);
        }
        ui.horizontal(|ui| {
            save |= ui.checkbox(&mut app.settings.camera.show, tr("Show on the bed")).changed();
            ui.label(tr("Opacity"));
            save |= ui.add(egui::Slider::new(&mut app.settings.camera.opacity, 0.1..=1.0)).changed();
        });
        ui.horizontal(|ui| {
            ui.label(tr("Lens bend"));
            save |= ui
                .add(egui::Slider::new(&mut app.settings.camera.bend, -0.5..=0.5).step_by(0.01))
                .on_hover_text(tr("Straighten a fish-eye (barrel) picture: lower it below 0 until the bed's straight edges look straight on the canvas; raise it above 0 for pincushion"))
                .changed();
        });
        ui.separator();
        // the picture, with the alignment points
        if let Some((_, tex)) = &app.camera_tex {
            let ts = tex.size_vec2();
            let w = ui.available_width().min(560.0);
            let size = vec2(w, w * ts.y / ts.x.max(1.0));
            let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
            let p = ui.painter_at(rect);
            p.image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            let at = |q: [f64; 2]| rect.min + vec2(q[0] as f32 * rect.width(), q[1] as f32 * rect.height());
            let pts = app.settings.camera.image_pts;
            for k in 0..4 {
                p.line_segment([at(pts[k]), at(pts[(k + 1) % 4])], egui::Stroke::new(1.5, ACCENT));
            }
            for (k, q) in pts.iter().enumerate() {
                let c = at(*q);
                let active = app.camera_pick == Some(k);
                p.circle_filled(c, if active { 9.0 } else { 7.0 }, if active { ACCENT } else { Color32::from_black_alpha(170) });
                p.text(c, egui::Align2::CENTER_CENTER, format!("{}", k + 1), egui::FontId::proportional(11.0), Color32::WHITE);
            }
            if let (Some(k), true, Some(pos)) = (app.camera_pick, resp.clicked(), resp.interact_pointer_pos()) {
                let f = (pos - rect.min) / rect.size();
                app.settings.camera.image_pts[k] = [f.x.clamp(0.0, 1.0) as f64, f.y.clamp(0.0, 1.0) as f64];
                if k == 3 {
                    app.camera_pick = None;
                    app.settings.camera.aligned = true;
                } else {
                    app.camera_pick = Some(k + 1);
                }
                save = true;
            }
        } else {
            ui.label(RichText::new(tr("No picture yet: choose a USB camera, connect a network camera, or load a photo.")).weak());
        }
        let names = [tr("front-left"), tr("front-right"), tr("back-right"), tr("back-left")];
        ui.horizontal_wrapped(|ui| {
            if ui.button(if app.camera_pick.is_some() { tr("Cancel aligning") } else { tr("Align: click 4 points") }).clicked() {
                app.camera_pick = if app.camera_pick.is_some() { None } else { Some(0) };
            }
            match app.camera_pick {
                Some(k) => {
                    ui.label(RichText::new(tf!("Click point {0} in the picture: the bed's {1} position below", 0 = k + 1, 1 = names[k])).color(ACCENT));
                }
                None => {
                    ui.label(RichText::new(if app.settings.camera.aligned { tr("Aligned") } else { tr("Not aligned yet") }).weak());
                }
            }
        });
        // where the four points are on the bed
        let mut custom = app.settings.camera.bed_pts.is_some();
        if ui.checkbox(&mut custom, tr("The points aren't the corners of the work area (e.g. marks burned at known positions)")).changed() {
            app.settings.camera.bed_pts = if custom { Some(app.settings.camera.bed(bw, bh).map(|q| [q.x, q.y])) } else { None };
            save = true;
        }
        if let Some(b) = &mut app.settings.camera.bed_pts {
            egui::Grid::new("cam_bed").num_columns(3).show(ui, |ui| {
                for k in 0..4 {
                    ui.label(format!("{} ({})", k + 1, names[k]));
                    save |= ui.add(u.len(&mut b[k][0], -100000.0, 100000.0, 0.5).prefix("X ")).changed();
                    save |= ui.add(u.len(&mut b[k][1], -100000.0, 100000.0, 0.5).prefix("Y ")).changed();
                    ui.end_row();
                }
            });
        }
    });
    if photo {
        app.pick_file(crate::app::Pick::CameraPhoto, tr("Photo of the bed"), &["jpg", "jpeg", "png", "bmp", "webp"], now);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(src) = start {
        app.camera = Some(crate::camera::Capture::start(&src, app.settings.camera.interval));
        app.camera_error = None;
        app.camera_frame = None;
        app.camera_tex = None;
        app.settings.camera.source = src;
        save = true;
    }
    #[cfg(target_arch = "wasm32")]
    let _ = start;
    if save {
        app.save_settings(now);
    }
    if !open {
        app.win_camera = false;
        app.camera_pick = None;
    }
}

/// The tallest a window may be: the screen's height less a margin, so it never runs off the bottom
/// (it scrolls inside instead).
pub fn fit_h(ctx: &Context) -> f32 {
    (ctx.content_rect().height() - 40.0).max(200.0)
}

/// The widest a window may be.
pub fn fit_w(ctx: &Context) -> f32 {
    (ctx.content_rect().width() - 20.0).max(240.0)
}
