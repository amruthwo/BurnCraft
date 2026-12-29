#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// builds without USB lasers (the browser, FreeBSD) leave out desktop-only features (USB lasers; in the browser
// also camera capture, AI and MCP), so code only those use would otherwise be reported as unused there
#![cfg_attr(not(usb_lasers), allow(dead_code, unused_imports, unused_mut))]

use crate::lang::{tr, tf};
mod actions;
mod app;
mod autosave;
#[cfg(not(target_arch = "wasm32"))]
mod awake;
mod barcode;
mod calibrate;
mod camera;
mod colony;
mod burn;
mod canvas;
mod dialogs;
mod dims;
mod dxf;
mod export;
mod ezd;
mod fonts;
mod galvo;
mod gcode;
mod help;
mod generators;
mod geom;
mod icons;
mod imaging;
mod join;
mod k40;
mod lang;
mod laser;
#[cfg(target_arch = "wasm32")]
mod laser_web;
mod lbrn;
mod mcp;
mod nest;
mod nodes;
mod materials;
mod matwin;
mod model;
mod ops;
mod panels;
mod pdf;
mod platform;
mod raster;
mod relations;
mod r1;
mod ruida;
mod ribbon;
mod rotary;
mod secrets;
mod settings;
mod shortcuts;
mod sketch;
mod snap;
mod wand;
mod ai;
mod text;
mod theme;
mod toolpath;
mod tour;
mod stencil;
mod svg;
mod update;
mod vecio;
mod warp;
mod vartext;
mod xml;

use app::{App, Screenshot};
use egui::{Event, Key};
use shortcuts::Chord;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const HELP: &str = "BurnCraft — laser design and control

Usage:
  burncraft [project.lbrn2 | image.png]   open a project or image
  burncraft --screenshot <file.png>       draw ~120 frames, save a picture of the window, exit
  burncraft --mcp                         run as an MCP server on stdin/stdout (for AI assistants)
  burncraft --vectorize <in.png> <out.svg> turn a color picture into an SVG (VTracer)
  burncraft --help
";

struct Root {
    app: App,
    started: bool,
    last_title: String,
    open_on_start: Option<PathBuf>,
}

/// The screenshot window switch (BURNCRAFT_WIN) is `name`.
fn t_is(_app: &App, name: &str) -> bool {
    std::env::var("BURNCRAFT_WIN").is_ok_and(|v| v == name)
}

impl Root {
    fn new(screenshot: Option<PathBuf>, open: Option<PathBuf>) -> Root {
        let mut app = App::new(settings::Settings::load());
        lang::start(&app.settings.language);
        if let Some(path) = screenshot {
            app.screenshot = Some(Screenshot { path, frame: 0, requested: false, result: Arc::new(Mutex::new(None)) });
            app.doc = app::demo_document(&app.settings.device);
            app.sel = vec![1];
            // BURNCRAFT_TAB=sketch (etc.) shows another ribbon tab in the screenshot
            let tab = std::env::var("BURNCRAFT_TAB").unwrap_or_default().to_ascii_lowercase();
            app.ribbon_tab = app::RibbonTab::ALL.into_iter().find(|t| lang::english(|| t.label()).to_ascii_lowercase() == tab).unwrap_or(app::RibbonTab::Home);
            app.settings.theme = settings::Theme::Dark;
            app.settings.ui_scale = 1.0;
            app.side_tab = app::SideTab::Layers;
            app.settings.filled_view = true;
            app.side_tab = app::SideTab::Layers;
            app.current_layer = 1;
            // BURNCRAFT_TOUR=<step> shows that tour step, BURNCRAFT_HELP=<topic> the Help window
            app.tour = std::env::var("BURNCRAFT_TOUR").ok().and_then(|v| v.parse().ok());
            // BURNCRAFT_TOOL=wand (lasso, line, rect, text, nodes…) shows that tool's options bar
            if let Ok(t) = std::env::var("BURNCRAFT_TOOL") {
                let tool = match t.as_str() {
                    "wand" => Some(app::Tool::Wand),
                    "lasso" => Some(app::Tool::Lasso),
                    "line" => Some(app::Tool::Line),
                    "rect" => Some(app::Tool::Rect),
                    "text" => Some(app::Tool::Text),
                    "nodes" => Some(app::Tool::Nodes),
                    "polygon" => Some(app::Tool::Polygon),
                    "star" => Some(app::Tool::Star),
                    "fillet" => Some(app::Tool::Fillet),
                    "arc" => Some(app::Tool::Arc),
                    "tabs" => Some(app::Tool::Tabs),
                    _ => None,
                };
                if let Some(tool) = tool {
                    app.tool = tool;
                }
            }
            // BURNCRAFT_SCALE=1.25 shows the interface at that size
            if let Some(s) = std::env::var("BURNCRAFT_SCALE").ok().and_then(|v| v.parse::<f32>().ok()) {
                app.settings.ui_scale = s;
            }
            // BURNCRAFT_UNITS=in shows the screenshot in inches
            if std::env::var("BURNCRAFT_UNITS").is_ok_and(|v| v == "in") {
                app.settings.units = settings::Units::Inch;
            }
            // BURNCRAFT_UNITS=mm: millimeters, whatever this computer's settings say
            if std::env::var("BURNCRAFT_UNITS").is_ok_and(|v| v == "mm") {
                app.settings.units = settings::Units::Mm;
            }
            // BURNCRAFT_ORIGIN=2,2 shows the laser's zero in another corner (2,2 rear right, 1,1 center)
            if let Some(o) = std::env::var("BURNCRAFT_ORIGIN").ok().and_then(|v| v.split_once(',').and_then(|(x, y)| Some([x.trim().parse().ok()?, y.trim().parse().ok()?]))) {
                app.settings.device.origin = gcode::valid_origin(o);
                app.settings.device.ruida_origin = o;
            }
            // BURNCRAFT_WIN=vartext / camera opens that window in the screenshot
            match std::env::var("BURNCRAFT_WIN").unwrap_or_default().as_str() {
                "vartext" => {
                    app.win_vartext = true;
                    app.doc.vartext.load("names.csv", "Name,Town\nAda Lovelace,London\nGrace Hopper,New York\nAlan Turing,Wilmslow\n");
                    app.sel = vec![2];
                }
                "camera" => app.win_camera = true,
                // Test & Calibrate, and a power × speed grid with one square selected
                "test" => app.win_test = true,
                // text around a circle, and the Warp tool on the demo's text
                "textcircle" | "warp" => {
                    if let Some(i) = app.doc.shapes.iter().position(|s| matches!(s.kind, model::ShapeKind::Text { .. })) {
                        app.sel = vec![i];
                        if t_is(&app, "textcircle") {
                            let _ = app.text_on_path(true);
                            app.side_tab = app::SideTab::Properties;
                        } else {
                            app.warp = warp::Warp { kind: warp::WarpKind::Arch, amount: 0.5, ..Default::default() };
                            app.tool = app::Tool::Warp;
                        }
                    }
                }
                // a text bent with the Warp tool, still editable (Properties shows the warp)
                "warpedtext" => {
                    if let Some(i) = app.doc.shapes.iter().position(|s| matches!(s.kind, model::ShapeKind::Text { .. })) {
                        let _ = warp::apply(&mut app.doc, &[i], &warp::Warp { kind: warp::WarpKind::Arch, amount: 0.5, ..Default::default() });
                        app.sel = vec![i];
                        app.side_tab = app::SideTab::Properties;
                    }
                }
                // the BurnAnt benchmark, and a Colony tile for a material
                "burnant" => {
                    app.doc = colony::burnant();
                    calibrate::center_on_bed(&mut app.doc, &app.settings.device);
                    app.sel.clear();
                }
                "tile" => {
                    let mut c = model::CutSetting::new(0);
                    (c.speed, c.max_power, c.passes) = (8.0, 85.0, 2);
                    let m = materials::Material::from_cut(&c, "Birch plywood", 3.0, "My diode");
                    app.doc = colony::material_tile(&m, colony::TileSize::Card, 7, "2026-11-23");
                    calibrate::center_on_bed(&mut app.doc, &app.settings.device);
                    app.sel.clear();
                }
                "testgrid" => {
                    app.doc = calibrate::generate(&calibrate::TestParams::default(), &app.settings.device);
                    app.sel = vec![7];
                    app.side_tab = app::SideTab::Properties;
                }
                // a halftone picture selected, with its settings in Properties
                "halftone" => {
                    if let Some(i) = app.doc.shapes.iter().position(|s| s.is_bitmap()) {
                        if let model::ShapeKind::Bitmap { adjust, .. } = &mut app.doc.shapes[i].kind {
                            adjust.dither = model::Dither::Halftone;
                            adjust.halftone_lpi = 20.0;
                        }
                        app.sel = vec![i];
                        app.side_tab = app::SideTab::Properties;
                    }
                }
                // the Laser panel with Start from set to a user origin
                "jobstart" => {
                    app.side_tab = app::SideTab::Laser;
                    app.settings.job_start = gcode::JobStart { from: gcode::StartFrom::UserOrigin, anchor: [1, 1], user_origin: (120.0, 80.0) };
                }
                // a cut layer's kerf and tabs settings, with tabs placed by hand and the job previewed
                "tabs" => {
                    let c = app.doc.cut_mut(app.current_layer);
                    c.mode = model::CutMode::Line;
                    c.kerf = 0.08;
                    c.tabs = model::Tabs { on: true, ..Default::default() };
                    app.preview_on = true;
                }
                "rotary" => {
                    app.win_rotary = true;
                    app.settings.device.rotary.enabled = true;
                }
                "settings" => app.win_settings = true,
                "export" => app.win_export = true,
                "recover" => {
                    // sample entries only (nothing is read from or written to the data folder)
                    let t = autosave::wall_secs();
                    for (name, path, ago) in [("Coaster set", Some("/home/me/coasters.lbrn2"), 240.0), ("Untitled 2", None, 600.0)] {
                        app.autosave.found.push(autosave::Found { session: "sample".into(), tab: name.into(), name: name.into(), path: path.map(String::from), time: t - ago });
                    }
                    app.win_recover = true;
                }
                "nest" => {
                    // nest the demo's shapes on the work area and show the preview
                    app.win_nest = true;
                    app.sel = (0..app.doc.shapes.len()).collect();
                    let set = crate::nest::NestSettings { time_limit: 0.5, ..Default::default() };
                    if let Ok(job) = crate::nest::prepare(&app.doc, &app.sel, app.settings.device.width, app.settings.device.height, &set) {
                        let r = crate::nest::run(&job, &std::sync::atomic::AtomicBool::new(false), &|_| {});
                        app.nest_result = Some((r, app.rev));
                    }
                }
                // a Ruida on its USB cable, with its home corner in Settings
                "ruida" => {
                    app.settings.device.controller = gcode::Controller::Ruida;
                    app.settings.device.ruida_usb = true;
                    app.settings.device.port = "/dev/ttyUSB0".into();
                    app.side_tab = app::SideTab::Laser;
                }
                "r1" => {
                    // the laser panel as it looks before Bambu's profile is imported
                    app.settings.device.controller = gcode::Controller::BambuR1;
                    app.side_tab = app::SideTab::Laser;
                }
                "untested" => {
                    app.settings.device.controller = gcode::Controller::BambuR1;
                    app.confirm_untested = Some(actions::Action::ExportGcode);
                }
                "stopped" => {
                    // a job with an offset fill, interrupted two thirds of the way
                    app.doc.shapes.truncate(3);
                    app.doc.cut_mut(1).mode = model::CutMode::OffsetFill;
                    app.doc.cut_mut(1).interval = 2.0;
                    let place = gcode::Placement::absolute(&app.settings.device);
                    let job = app.machine_job_at(&place);
                    app.unfinished = Some(app::Unfinished { gcode: job.gcode.clone(), job, first: 0, place, sent: 0, stopped_at: 0.66 });
                    app.show_unfinished();
                    app.laser.connected = true;
                    app.job_stopped = Some(laser::explain_alarm("ALARM:1"));
                }
                "galvo" => {
                    app.settings.device.controller = gcode::Controller::EzCad2;
                    app.win_settings = true;
                }
                _ => {}
            }
            // BURNCRAFT_IMPORT=<file> shows an empty project with that file imported (SVG, pictures…)
            if let Ok(p) = std::env::var("BURNCRAFT_IMPORT") {
                if let Ok(bytes) = std::fs::read(&p) {
                    app.doc.shapes.clear();
                    app.sel.clear();
                    app.import_bytes(&p, bytes, 0.0);
                }
            }
            if let Some(t) = std::env::var("BURNCRAFT_HELP").ok().and_then(|v| v.parse().ok()) {
                app.win_help = true;
                app.help_topic = t;
            }
        } else if !app.settings.tour_done {
            // the first time BurnCraft runs, show the Welcome Tour
            app.tour = Some(0);
        }
        if app.screenshot.is_none() {
            // autosave into the app's data folder; offer back projects from a session that didn't close normally
            app.autosave = autosave::Autosave::new(autosave::Store::app());
            app.autosave.scan();
            app.win_recover = !app.autosave.found.is_empty();
        }
        Root { app, started: false, last_title: String::new(), open_on_start: open }
    }

    fn handle_keys(&mut self, ctx: &egui::Context, run: &mut Vec<actions::Action>) {
        let app = &mut self.app;
        if app.tour.is_some() {
            // the tour has the keyboard (→ next, ← back, Esc skip)
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        let typing = ctx.egui_wants_keyboard_input();
        for e in events {
            // Ctrl+V with only a picture on the clipboard (browser, screenshot tool): paste it as an image
            if let Event::PasteImage(img) = &e {
                if !typing && !app.win_search && app.capture_for.is_none() {
                    let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
                    if let Some(png) = platform::png_bytes(img.size[0] as u32, img.size[1] as u32, rgba) {
                        let now = ctx.input(|i| i.time);
                        let at = app.canvas.pointer_world;
                        app.add_image_bytes(png, "pasted.png", at, now);
                    }
                }
                continue;
            }
            // egui turns Ctrl+C / Ctrl+X / Ctrl+V into clipboard events on most desktops (often without a key
            // event), so treat those as the Copy / Cut / Paste commands when no text field has the keyboard
            // pasted SVG text that BurnCraft didn't copy (the browser hands it over this way): import it
            if let Event::Paste(t) = &e {
                if !typing && !app.win_search && app.capture_for.is_none() && app::is_svg_text(t) && !svg::is_ours(t) {
                    let now = ctx.input(|i| i.time);
                    app.paste_svg(t, now);
                    continue;
                }
            }
            let clip = match &e {
                Event::Copy => Some(actions::Action::Copy),
                Event::Cut => Some(actions::Action::Cut),
                Event::Paste(_) => Some(actions::Action::Paste),
                _ => None,
            };
            if let Some(a) = clip {
                if !typing && !app.win_search && app.capture_for.is_none() && !run.contains(&a) {
                    run.push(a);
                }
                continue;
            }
            let Event::Key { key, pressed: true, repeat, modifiers, .. } = e else { continue };
            let Some(chord) = Chord::from_event(key, &modifiers) else { continue };
            if app.capture_for.is_some() {
                if !repeat {
                    dialogs::capture_key(app, chord);
                    ctx.input_mut(|i| i.consume_key(modifiers, key));
                }
                continue;
            }
            if typing || app.win_search {
                continue;
            }
            // C closes the line or pen shape being drawn (instead of its usual shortcut)
            if key == Key::C && !modifiers.command && !modifiers.ctrl && !modifiers.alt && !modifiers.shift && (repeat || canvas::close_drawing(app)) && matches!(app.tool, app::Tool::Line | app::Tool::Pen) {
                ctx.input_mut(|i| i.consume_key(modifiers, key));
                continue;
            }
            let arrow = matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown);
            let node_key = if app.tool == app::Tool::Nodes && !modifiers.command && !modifiers.ctrl && !modifiers.alt {
                match key {
                    Key::S => Some(actions::Action::NodeSmooth),
                    Key::C => Some(actions::Action::NodeCorner),
                    Key::L => Some(actions::Action::NodeLine),
                    Key::U => Some(actions::Action::NodeCurve),
                    Key::I | Key::M => Some(actions::Action::NodeInsert),
                    Key::B => Some(actions::Action::NodeBreak),
                    Key::D => Some(actions::Action::Delete),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(a) = node_key {
                if !repeat {
                    run.push(a);
                }
                ctx.input_mut(|i| i.consume_key(modifiers, key));
            } else if let Some(a) = app.chord_action(&chord) {
                if run.contains(&a) && matches!(a, actions::Action::Copy | actions::Action::Cut | actions::Action::Paste) {
                    // already queued from the clipboard event this frame
                } else if !repeat || matches!(a, actions::Action::ZoomIn | actions::Action::ZoomOut) {
                    // Escape first cancels whatever is in progress
                    if a == actions::Action::ToolSelect && app.canvas.busy() {
                        app.canvas.cancel();
                    } else {
                        run.push(a);
                    }
                }
                ctx.input_mut(|i| i.consume_key(modifiers, key));
            } else if arrow && !app.sel.is_empty() && !modifiers.command && !modifiers.alt {
                let step = if modifiers.shift { 10.0 } else { 1.0 };
                let (dx, dy) = match key {
                    Key::ArrowLeft => (-step, 0.0),
                    Key::ArrowRight => (step, 0.0),
                    Key::ArrowUp => (0.0, step),
                    _ => (0.0, -step),
                };
                if !repeat {
                    app.checkpoint();
                }
                let sel = app.sel.clone();
                ops::transform_selection(&mut app.doc, &sel, geom::Xform::translate(dx, dy));
                app.touch_xform();
            }
        }
    }

    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some(sh) = self.app.screenshot.as_mut() else { return };
        sh.frame += 1;
        ctx.request_repaint();
        if sh.frame >= 120 && !sh.requested {
            sh.requested = true;
            let slot = sh.result.clone();
            ctx.request_screenshot(move |img| {
                *slot.lock().unwrap() = Some(img);
            });
        }
        let got = sh.result.lock().unwrap().take();
        if let Some(img) = got {
            let [w, h] = img.size;
            let mut rgba = Vec::with_capacity(w * h * 4);
            for p in &img.pixels {
                rgba.extend_from_slice(&p.to_array());
            }
            if let Some(parent) = sh.path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
                Some(im) => match im.save(&sh.path) {
                    Ok(_) => eprintln!("screenshot saved to {}", sh.path.display()),
                    Err(e) => eprintln!("could not save screenshot: {e}"),
                },
                None => eprintln!("screenshot had an unexpected size"),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if sh.frame > 600 {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for Root {
    /// Ctrl+C / X / V arrive as plain keys (clipboard_shortcuts is off), so the canvas's Copy / Cut / Paste
    /// run once per key press. In a text box they're turned back into egui's clipboard events, reading the
    /// clipboard ourselves.
    #[cfg(not(target_arch = "wasm32"))]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if !ctx.egui_wants_keyboard_input() {
            return;
        }
        for e in raw.events.iter_mut() {
            if let Event::Key { key, pressed: true, modifiers, .. } = e {
                if modifiers.command_only() || (*key == Key::Insert && modifiers.shift_only()) {
                    match key {
                        Key::C => *e = Event::Copy,
                        Key::X => *e = Event::Cut,
                        Key::V | Key::Insert => {
                            if let Some(t) = platform::clipboard_text() {
                                *e = Event::Paste(t.replace("\r\n", "\n"));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// A normal close: autosave's copies aren't needed any more (unsaved work was confirmed when quitting).
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.app.screenshot.is_none() {
            self.app.autosave.end();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.started {
            self.started = true;
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
            // the interface font has no arrows (→ ↑ ↓, used in help and hints): fall back to egui's own
            // monospace font, which has them
            let mut fonts = egui::FontDefinitions::default();
            if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                list.push("Hack".into());
            }
            ctx.set_fonts(fonts);
            self.app.apply_theme(&ctx);
            if ctx.content_rect().width() < 900.0 {
                self.app.show_left = false;
            }
            if let Some(p) = self.open_on_start.take() {
                self.app.open_path(p, 0.0);
            }
            self.app.ports = laser::Laser::ports();
            #[cfg(target_arch = "wasm32")]
            laser_web::set_context(&ctx);
            // ask GitHub for a newer version (Settings → About BurnCraft can switch this off)
            #[cfg(not(target_arch = "wasm32"))]
            if self.app.settings.check_updates && self.app.screenshot.is_none() {
                update::net::check(self.app.update.clone());
            }
            app::set_layer_defaults(&self.app.settings.layer_defaults);
        }
        self.screenshot_step(&ctx);
        let mut run = Vec::new();
        self.handle_keys(&ctx, &mut run);
        let app = &mut self.app;
        let now = ctx.input(|i| i.time);
        // the current variable-text row, for the text outlines drawn this frame
        vartext::set_current(&app.doc.vartext);
        // files dropped on the window (the browser hands over their contents)
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            #[cfg(not(target_arch = "wasm32"))]
            app.open_path(f.path().to_path_buf(), now);
            #[cfg(target_arch = "wasm32")]
            {
                let name = f.path().to_string_lossy().to_string();
                wasm_bindgen_futures::spawn_local(async move {
                    if let Ok(b) = f.bytes_async().await {
                        platform::push_picked(app::Pick::Open as u8, name, b);
                    }
                });
            }
        }
        #[cfg(target_arch = "wasm32")]
        for (purpose, name, bytes) in platform::take_picked() {
            if let Some(p) = app::Pick::from_u8(purpose) {
                app.picked(p, &name, bytes, None, now);
            }
        }
        #[cfg(target_arch = "wasm32")]
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        // camera: start the saved source when the window opens, take in new pictures
        #[cfg(not(target_arch = "wasm32"))]
        {
            if app.win_camera && app.camera.is_none() && app.camera_frame.is_none() && app.camera_error.is_none() && !app.settings.camera.source.is_empty() {
                app.camera = Some(camera::Capture::start(&app.settings.camera.source, app.settings.camera.interval));
                app.camera_tex = None;
            }
            let got = app.camera.as_ref().and_then(|c| c.latest.lock().ok().and_then(|mut g| g.take()));
            match got {
                Some(Ok(f)) => {
                    app.camera_frame = Some(f);
                    app.camera_error = None;
                }
                Some(Err(e)) => app.camera_error = Some(e),
                None => {}
            }
            if app.camera.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        if let Some(f) = &app.camera_frame {
            if app.camera_tex.as_ref().map(|t| t.0) != Some(f.seq) || app.camera_tex.is_none() {
                let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
                match &mut app.camera_tex {
                    Some((seq, tex)) => {
                        tex.set(img, egui::TextureOptions::LINEAR);
                        *seq = f.seq;
                    }
                    None => app.camera_tex = Some((f.seq, ctx.load_texture("camera", img, egui::TextureOptions::LINEAR))),
                }
            }
        }

        let title = app.title();
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
        let col = theme::colors(ui.visuals().dark_mode);
        let narrow = ctx.content_rect().width() < 900.0;

        // no system frame: the window's edges resize it
        ribbon::edge_resize(&ctx, app);
        let r = egui::Panel::top("ribbon").frame(egui::Frame::NONE.fill(col.ribbon).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| {
            run.extend(ribbon::ribbon(ui, app));
        });
        let mut groups = r.response.rect;
        if let Some(t) = app.ui_rects.get("ribbon_tabs") {
            groups.min.y = t.bottom() + 2.0;
        }
        app.ui_rects.insert("ribbon_groups", groups);
        let mut close_tab = None;
        let r = egui::Panel::bottom("status").frame(egui::Frame::NONE.fill(col.panel).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| {
            panels::bottom_bar(ui, app);
            close_tab = panels::project_tabs(ui, app);
        });
        app.ui_rects.insert("status", r.response.rect);
        if let Some(i) = close_tab {
            let dirty = if i == app.active_tab { app.dirty } else { app.tabs[i].as_ref().map(|t| t.dirty).unwrap_or(false) };
            if !dirty || app::confirm_discard() {
                app.close_tab(i);
            }
        }
        if app.show_left {
            let r = egui::Panel::left("shapes").resizable(true).default_size(if narrow { 180.0 } else { 230.0 }).frame(egui::Frame::NONE.fill(col.panel).inner_margin(8)).show(ui, |ui| {
                panels::left_panel(ui, app);
            });
            app.ui_rects.insert("shapes", r.response.rect);
        } else {
            app.ui_rects.remove("shapes");
        }
        if app.show_right {
            let r = egui::Panel::right("side").resizable(true).default_size(if narrow { 280.0 } else { 330.0 }).frame(egui::Frame::NONE.fill(col.panel).inner_margin(8)).show(ui, |ui| {
                panels::right_panel(ui, app, &mut run);
            });
            app.ui_rects.insert("side", r.response.rect);
        } else {
            app.ui_rects.remove("side");
        }
        let r = egui::CentralPanel::default().frame(egui::Frame::NONE.fill(col.canvas)).show(ui, |ui| {
            run.extend(canvas::canvas_ui(app, ui));
        });
        app.ui_rects.insert("canvas", r.response.rect);
        dialogs::all(&ctx, app, &mut run);
        canvas::dim_editor(&ctx, app);
        tour::show(&ctx, app);

        if let Some(a) = ctx.data_mut(|d| {
            let a = d.get_temp::<actions::Action>(egui::Id::unique("run_action"));
            d.remove::<actions::Action>(egui::Id::unique("run_action"));
            a
        }) {
            run.push(a);
        }
        for a in run {
            app.run(a, &ctx);
        }
        // preview playback: move the laser head along the job
        if app.preview_playing && app.preview_on {
            if let Some(job) = &app.job {
                let dt = ctx.input(|i| i.stable_dt).min(0.1);
                let dur = (job.seconds as f32 / app.preview_speed).max(0.5);
                app.preview_t = (app.preview_t + dt / dur).min(1.0);
                if app.preview_t >= 1.0 {
                    app.preview_playing = false;
                }
                ctx.request_repaint();
            }
        } else if !app.preview_on {
            app.preview_playing = false;
        }
        if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("load_demo"))).unwrap_or(false) {
            app.new_doc();
            app.doc = app::demo_document(&app.settings.device);
            app.dirty = true;
            app.zoom_to_fit_all();
        }
        // a network send finished?
        let done = app.net_job.as_ref().and_then(|s| s.result.lock().ok().and_then(|mut g| g.take()));
        if let Some(r) = done {
            app.net_job = None;
            let now = ctx.input(|i| i.time);
            match r {
                Ok(m) => app.toast(m, now),
                Err(e) => {
                    // the laser may still be running: stay open so this can be read
                    app.quitting = None;
                    app.error(tf!("Ruida: {e}", e = e), now)
                }
            }
        } else if app.net_job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        // autosave: copies of unsaved projects, a few seconds after editing stops
        {
            let now = ctx.input(|i| i.time);
            app.autosave_tick(now);
            if app.dirty && app.settings.autosave {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(autosave::QUIET_SECS + 0.5));
            }
        }
        // a nest finished? (in the browser, work on it for a moment each frame)
        if let Some(j) = &app.nest_job {
            j.tick();
        }
        let nested = app.nest_job.as_ref().and_then(|j| j.result.lock().ok().and_then(|mut g| g.take()).map(|r| (r, j.rev)));
        if let Some(done) = nested {
            app.nest_job = None;
            if app.win_nest {
                app.nest_result = Some(done);
            }
        } else if app.nest_job.is_some() {
            // the browser works on it between frames, so keep frames coming
            if cfg!(target_arch = "wasm32") {
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }
        }
        // update checker: announce a newer version once, keep redrawing while it works
        #[cfg(not(target_arch = "wasm32"))]
        {
            let st = app.update.lock().map(|s| s.clone()).unwrap_or(update::State::Idle);
            match st {
                update::State::Available { release, .. } if !app.update_announced => {
                    app.update_announced = true;
                    let now = ctx.input(|i| i.time);
                    app.toast(tf!("BurnCraft {0} is available: Settings → About BurnCraft", 0 = release.tag.trim_start_matches('v')), now);
                }
                update::State::Checking | update::State::Downloading { .. } => ctx.request_repaint_after(std::time::Duration::from_millis(250)),
                _ => {}
            }
        }
        // a K40 / galvo job or command finished?
        #[cfg(usb_lasers)]
        {
            let done = app.usb_job.as_ref().and_then(|r| r.result.lock().ok().and_then(|mut g| g.take()));
            if let Some(r) = done {
                app.usb_job = None;
                app.job_started = None;
                let now = ctx.input(|i| i.time);
                match r {
                    Ok(m) => app.toast(m, now),
                    Err(e) => app.error(format!("{}: {e}", if app.settings.device.controller == gcode::Controller::K40Nano { "K40" } else { tr("Galvo") }), now),
                }
            } else if app.usb_job.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        // reported head positions are turned back into bed positions with the current Origin
        app.laser.axes = app.gcode_axes();
        let news = app.laser.poll();
        app.watch_job(ctx.input(|i| i.time));
        app.watch_ai_key(&ctx, ctx.input(|i| i.time));
        if news || app.laser.connected {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        // text copied or cut in a text box: egui's own clipboard isn't built in (see clipboard_shortcuts in
        // main), so put it on the system clipboard ourselves, or it would never leave BurnCraft
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(t) = ctx.output(|o| o.commands.iter().rev().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None })) {
            platform::clipboard_set_text(&t);
        }
        // ask before closing with unsaved work
        let ask = |text: &str| matches!(crate::platform::MessageDialog::new().set_title(tr("Quit BurnCraft?")).set_description(text).set_buttons(crate::platform::MessageButtons::YesNo).show(), crate::platform::MessageDialogResult::Yes);
        if ctx.input(|i| i.viewport().close_requested()) && app.screenshot.is_none() && !app.pending_quit {
            let running = app.job_running();
            if app.quitting.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if running && !ask(tr("A job is still running. Stop the laser and quit?")) || app.any_dirty() && !ask(tr("You have unsaved changes. Quit anyway?")) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if running {
                // stop the laser first, and stay until it has
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                app.quitting = Some(ctx.input(|i| i.time));
                app.run(actions::Action::LaserStop, &ctx);
            } else {
                app.pending_quit = true;
            }
        }
        if let Some(t) = app.quitting {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            // the last commands need a moment to leave the computer
            if ctx.input(|i| i.time) - t > 1.5 && !app.job_running() && app.net_job.is_none() {
                app.quitting = None;
                app.pending_quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{HELP}");
        return Ok(());
    }
    if args.iter().any(|a| a == "--mcp") {
        mcp::run_server();
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--bench") {
        if let Some(p) = args.get(i + 1) {
            canvas::bench(std::path::Path::new(p));
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--vectorize") {
        match (args.get(i + 1), args.get(i + 2)) {
            (Some(inp), Some(out)) => {
                let cfg = vtracer::Config { filter_speckle: 6, color_precision: 6, layer_difference: 24, ..Default::default() };
                match vtracer::convert_image_to_svg(std::path::Path::new(inp), std::path::Path::new(out), cfg) {
                    Ok(_) => eprintln!("wrote {out}"),
                    Err(e) => eprintln!("could not vectorize: {e}"),
                }
            }
            _ => eprintln!("usage: burncraft --vectorize <in.png> <out.svg>"),
        }
        return Ok(());
    }
    let mut screenshot = None;
    let mut open = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--screenshot" {
            screenshot = it.next().map(PathBuf::from);
        } else if !a.starts_with("--") {
            open = Some(PathBuf::from(a));
        }
    }
    let options = eframe::NativeOptions {
        viewport: {
            // BURNCRAFT_SIZE=1366x768 sets the window size (for checking small screens in screenshots)
            let size = std::env::var("BURNCRAFT_SIZE").ok().and_then(|v| {
                let (w, h) = v.split_once('x')?;
                Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])
            });
            let vb = egui::ViewportBuilder::default().with_inner_size(size.unwrap_or([1440.0, 900.0])).with_min_inner_size([360.0, 480.0]).with_title("BurnCraft").with_app_id("org.burncraft.BurnCraft");
            // BurnCraft's own title row (window buttons on the tab row) unless the system one is chosen. On macOS the
            // title bar turns see-through and the content runs under it, keeping the usual window buttons.
            let own_bar = !settings::Settings::load().system_title_bar;
            let vb = if !own_bar {
                vb
            } else if cfg!(target_os = "macos") {
                vb.with_titlebar_shown(false).with_title_shown(false).with_fullsize_content_view(true)
            } else {
                vb.with_decorations(false)
            };
            match ribbon::window_icon() {
                Some(icon) => vb.with_icon(std::sync::Arc::new(icon)),
                None => vb,
            }
        },
        // BurnCraft handles Ctrl+C / X / V itself (see raw_input_hook): egui's own handling sends nothing when
        // its clipboard reader sees the clipboard as empty (common on Wayland), so pasting shapes did nothing
        clipboard_shortcuts: false,
        ..Default::default()
    };
    eframe::run_native("BurnCraft", options, Box::new(move |_cc| Ok(Box::new(Root::new(screenshot, open)))))
}

/// Browser / PWA entry point: draws into the `<canvas id="burncraft">` of web/index.html.
#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast;
    let web_options = eframe::WebOptions::default();
    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window().and_then(|w| w.document()).expect("no document");
        let canvas = document.get_element_by_id("burncraft").expect("no canvas with id burncraft").dyn_into::<web_sys::HtmlCanvasElement>().expect("not a canvas");
        let _ = eframe::WebRunner::new().start(canvas, web_options, Box::new(|_cc| Ok(Box::new(Root::new(None, None))))).await;
    });
}
