//! Application state and command dispatch.

use crate::lang::{tr, tf};
use crate::actions::Action;
use crate::gcode::{self, Job};
use crate::geom::*;
use crate::imaging::TraceParams;
use crate::laser::{Cmd, Laser};
use crate::model::*;
use crate::ops;
use crate::settings::{Settings, Theme};
use crate::shortcuts::Chord;
use crate::xml::Node;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArcMode {
    ThreePoint,
    Center,
    Tangent,
}

impl ArcMode {
    pub const ALL: [ArcMode; 3] = [ArcMode::ThreePoint, ArcMode::Center, ArcMode::Tangent];
    pub fn label(self) -> &'static str {
        match self {
            ArcMode::ThreePoint => tr("3-point"),
            ArcMode::Center => tr("Center"),
            ArcMode::Tangent => tr("Tangent"),
        }
    }
}

/// Options shown in the bar under the ribbon for the current tool.
#[derive(Clone, Debug)]
pub struct ToolOpts {
    pub rect_radius: f64,
    pub poly_sides: u32,
    pub poly_radius: f64,
    pub star_points: u32,
    pub star_ratio: f64,
    pub star_radius: f64,
    /// LightBurn "Bulge": 0 = straight star, up to 1 = round petals.
    pub star_bulge: f64,
    pub arc_mode: ArcMode,
    pub arc_ccw: bool,
    pub fillet: crate::sketch::Fillet,
    pub wand_tol: u8,
    pub wand_contiguous: bool,
    /// Edge clean-up for wand / lasso selections (Smooth, Grow, Remove specks, Curves).
    pub wand_refine: crate::wand::Refine,
    pub sel_mode: crate::wand::SelMode,
    pub lasso_magnetic: bool,
}

impl Default for ToolOpts {
    fn default() -> Self {
        ToolOpts {
            rect_radius: 0.0,
            poly_sides: 6,
            poly_radius: 0.0,
            star_points: 5,
            star_ratio: 0.4,
            star_bulge: 0.0,
            star_radius: 0.0,
            arc_mode: ArcMode::ThreePoint,
            arc_ccw: true,
            fillet: Default::default(),
            wand_tol: 32,
            wand_contiguous: true,
            wand_refine: Default::default(),
            sel_mode: Default::default(),
            lasso_magnetic: true,
        }
    }
}

/// A project that isn't the active tab.
pub struct DocTab {
    pub doc: Document,
    pub kept: Vec<Node>,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub sel: Vec<usize>,
    pub undo: Vec<(Document, Vec<usize>)>,
    pub redo: Vec<(Document, Vec<usize>)>,
    pub view: View,
    pub warnings: Vec<String>,
}

/// Paste offset when the mouse isn't over the canvas: 5 mm.
pub const PASTE_OFFSET: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Pan,
    Line,
    Rect,
    Ellipse,
    Polygon,
    Text,
    Nodes,
    Measure,
    Pen,
    Arc,
    Star,
    Trim,
    Fillet,
    Wand,
    Lasso,
    Dimension,
    Relate,
    MirrorLine,
    Tabs,
    Warp,
}

impl Tool {
    pub fn action(self) -> Action {
        match self {
            Tool::Select => Action::ToolSelect,
            Tool::Pan => Action::ToolPan,
            Tool::Line => Action::ToolLine,
            Tool::Rect => Action::ToolRect,
            Tool::Ellipse => Action::ToolEllipse,
            Tool::Polygon => Action::ToolPolygon,
            Tool::Text => Action::ToolText,
            Tool::Nodes => Action::ToolNodes,
            Tool::Measure => Action::ToolMeasure,
            Tool::Pen => Action::ToolPen,
            Tool::Arc => Action::ToolArc,
            Tool::Star => Action::ToolStar,
            Tool::Trim => Action::ToolTrim,
            Tool::Fillet => Action::ToolFillet,
            Tool::Wand => Action::ToolWand,
            Tool::Lasso => Action::ToolLasso,
            Tool::Dimension => Action::ToolDimension,
            Tool::Relate => Action::ToolRelate,
            Tool::MirrorLine => Action::ToolMirrorLine,
            Tool::Tabs => Action::ToolTabs,
            Tool::Warp => Action::ToolWarp,
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Tool::Select => tr("Click to select · drag left-to-right: shapes fully inside · right-to-left: anything touched · Shift/Ctrl adds"),
            Tool::Pan => tr("Drag to move the view · scroll to zoom"),
            Tool::Line => tr("Click to add points · rest on the last point to switch the next segment to an arc · Shift locks horizontal / 45° / vertical · double-click or Enter finishes · click the first point or press C to close"),
            Tool::Relate => tr("Click nodes, lines or circles (one or two), then pick a relation above · click a relation tag to remove it"),
            Tool::MirrorLine => tr("Click a straight edge or construction line to mirror the selection about it"),
            Tool::Warp => tr("Choose a warp above, drag the handles to shape it, then Apply · Esc or another tool cancels"),
            Tool::Tabs => tr("Click on an outline to add a tab · click a tab to remove it · set the tab width in the layer's settings"),
            Tool::Rect => tr("Drag to draw · Shift = square · Ctrl = from center"),
            Tool::Ellipse => tr("Drag to draw · Shift = circle · Ctrl = from center"),
            Tool::Polygon => tr("Drag to draw · Ctrl = from center · set sides in Properties"),
            Tool::Text => tr("Click where the text should go, then type in Properties"),
            Tool::Nodes => tr("Drag points to reshape · double-click a point to remove it"),
            Tool::Measure => tr("Drag to measure distance and angle"),
            Tool::Pen => tr("Click for a sharp point · click-and-drag for a smooth curve · Shift snaps angles · Enter or double-click finishes · click the first point or press C to close"),
            Tool::Arc => tr("3-point: click start, end, then a point on the arc · Center: click center, start, end · Tangent: continue from a line end"),
            Tool::Star => tr("Drag to draw · Ctrl = from center · set points and depth in the options bar"),
            Tool::Trim => tr("Click the piece of a line to cut away, up to where it crosses other lines"),
            Tool::Fillet => tr("Click a corner of a shape to round or bevel it"),
            Tool::Wand => tr("Click an image to select similar colors · Shift adds · Alt subtracts"),
            Tool::Lasso => tr("Drag around part of an image · Shift adds · Alt subtracts"),
            Tool::Dimension => tr("Shows lengths, radii and sizes · click a value to type a new one · click a shape to dimension just that"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RibbonTab {
    Home,
    Sketch,
    Modify,
    Arrange,
    Image,
    Laser,
    View,
}

impl RibbonTab {
    pub const ALL: [RibbonTab; 7] = [RibbonTab::Home, RibbonTab::Sketch, RibbonTab::Modify, RibbonTab::Arrange, RibbonTab::Image, RibbonTab::Laser, RibbonTab::View];
    pub fn label(self) -> &'static str {
        match self {
            RibbonTab::Home => tr("Home##tab"),
            RibbonTab::Sketch => tr("Sketch"),
            RibbonTab::Modify => tr("Modify"),
            RibbonTab::Arrange => tr("Arrange"),
            RibbonTab::Image => tr("Image"),
            RibbonTab::Laser => tr("Laser"),
            RibbonTab::View => tr("View"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideTab {
    Layers,
    Properties,
    Laser,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub center: P2,
    /// Screen points per millimeter.
    pub zoom: f64,
    pub fitted: bool,
}

pub struct TraceState {
    pub target: Option<u64>,
    pub params: TraceParams,
    pub preview: Vec<Vec<P2>>,
    pub preview_for: Option<(u64, TraceParams)>,
    pub delete_image: bool,
    pub layer: usize,
    /// Thumbnail of what will be traced (ink pixels) and the outlines in its pixel space.
    pub thumb: Option<egui::TextureHandle>,
    pub preview_px: Vec<Vec<P2>>,
    pub thumb_size: (usize, usize),
    pub show_original: bool,
}

pub enum McpState {
    Idle,
    Running {
        #[allow(dead_code)]
        target: u64,
        rx: Receiver<Result<Vec<Vec<P2>>, String>>,
        started: f64,
    },
    Done {
        #[allow(dead_code)]
        target: u64,
        lines: Vec<Vec<P2>>,
    },
    Failed(String),
}

pub struct Toast {
    pub text: String,
    pub until: f64,
    pub error: bool,
}

pub struct Screenshot {
    pub path: PathBuf,
    pub frame: u32,
    pub requested: bool,
    pub result: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
}

pub struct App {
    pub doc: Document,
    pub kept: Vec<Node>,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub sel: Vec<usize>,
    pub undo: Vec<(Document, Vec<usize>)>,
    pub redo: Vec<(Document, Vec<usize>)>,
    pub rev: u64,
    pub settings: Settings,
    pub view: View,
    pub tool: Tool,
    pub current_layer: usize,
    pub ribbon_tab: RibbonTab,
    pub side_tab: SideTab,
    pub clipboard: Vec<Shape>,
    pub toasts: Vec<Toast>,
    pub laser: Laser,
    pub job: Option<Job>,
    pub preview_on: bool,
    pub preview_t: f32,
    pub textures: HashMap<u64, (u64, egui::TextureHandle)>,
    pub outline_cache: (u64, Vec<Vec<Vec<P2>>>),
    /// Per shape: the id and transform its cached outline was made with, and its bounds (world).
    pub outline_meta: Vec<(u64, Xform)>,
    pub bbox_cache: Vec<BBox>,
    /// Bumped by every change except moving / scaling / rotating whole shapes (those reuse cached outlines).
    pub content_rev: u64,
    pub cached_content_rev: u64,
    /// The revision the layer list was last brought up to date at.
    pub cuts_synced_rev: u64,
    pub fill_cache: (u64, f64, Vec<(usize, Vec<(P2, P2)>)>),
    pub trace: TraceState,
    pub mcp: McpState,
    pub screenshot: Option<Screenshot>,
    pub show_left: bool,
    pub show_right: bool,
    pub capture_for: Option<Action>,
    pub shortcut_filter: String,
    // dialog flags
    pub win_shortcuts: bool,
    pub win_settings: bool,
    pub win_trace: bool,
    pub win_mcp: bool,
    pub win_notes: bool,
    pub win_array: bool,
    pub win_offset: bool,
    pub win_search: bool,
    #[allow(dead_code)]
    pub win_about: bool,
    pub search_text: String,
    pub search_index: usize,
    pub array: (usize, usize, f64, f64),
    #[allow(dead_code)]
    pub offset_dist: f64,
    #[allow(dead_code)]
    pub offset_replace: bool,
    pub canvas: crate::canvas::CanvasState,
    pub lock_aspect: bool,
    pub jog_step: f64,
    pub z_step: f64,
    pub console_input: String,
    pub pending_quit: bool,
    pub ports: Vec<String>,
    pub warnings: Vec<String>,
    pub opts: ToolOpts,
    pub image_sel: Option<crate::wand::Selection>,
    pub preview_playing: bool,
    pub preview_speed: f32,
    /// When the running job was sent (app clock seconds) and its estimated length.
    pub job_started: Option<f64>,
    pub job_estimate: f64,
    pub job_finished_after: Option<f64>,
    /// Why the laser stopped in the middle of a job, until the user has read it.
    pub job_stopped: Option<String>,
    /// The job being burned: its G-code, where it was put on the laser, and how many lines have been sent.
    pub burning: Option<Unfinished>,
    /// A job that was interrupted, to go on with (`Action::StartHere`).
    pub unfinished: Option<Unfinished>,
    /// Quitting while a job was running: when Stop was sent. BurnCraft closes once the laser has stopped.
    pub quitting: Option<f64>,
    /// Held during a job, so that the computer doesn't go to sleep.
    #[cfg(not(target_arch = "wasm32"))]
    awake: Option<crate::awake::Awake>,
    pub invert_bed: bool,
    /// All project tabs; the active one's slot is `None` (its data lives in the fields above).
    pub tabs: Vec<Option<DocTab>>,
    pub active_tab: usize,
    pub win_circular: bool,
    /// Pattern on Path / Align to Path: (align instead of copying, copies, rotate to follow, anchor).
    pub win_curve: bool,
    /// Grid array spacing measured center to center (else padding between edges), as in LightBurn's dialog.
    pub array_c2c: bool,
    /// A job being sent to a network laser (Ruida): its result when done.
    pub net_job: Option<std::sync::Arc<crate::ruida::Running>>,
    /// The array being edited (index into doc.arrays), while its dialog is open.
    pub array_edit: Option<usize>,
    /// The welcome card was dismissed with "Start with an empty design" (until the next new project).
    pub welcome_off: bool,
    /// Welcome Tour step being shown.
    pub tour: Option<usize>,
    /// Where each part of the window was drawn last frame (for the tour's highlight).
    pub ui_rects: HashMap<&'static str, egui::Rect>,
    pub win_help: bool,
    pub help_topic: usize,
    pub help_search: String,
    /// Tab being renamed: (index, text being typed).
    pub tab_rename: Option<(usize, String)>,
    pub curve_dlg: (bool, usize, bool, crate::sketch::CurveAnchor),
    pub path_copy: crate::sketch::PathCopyOpts,
    /// Layer to go back to when construction drawing is switched off.
    pub construction_prev: Option<usize>,
    pub circular: (usize, f64, bool, P2),
    pub win_barcode: bool,
    pub barcode: crate::barcode::BarcodeState,
    pub hover_action: Option<Action>,
    pub offset_preview: Vec<Vec<P2>>,
    pub offset_opts: crate::ops::OffsetOpts,
    pub win_vartext: bool,
    pub win_camera: bool,
    /// A job or command being sent to a K40 over USB.
    #[cfg(usb_lasers)]
    pub usb_job: Option<crate::k40::usb::Running>,
    /// The USB cameras to choose from, once the camera window has asked for them.
    pub cameras: Option<crate::camera::Cameras>,
    /// The AI key being typed, and one on its way to the password store.
    pub key_draft: String,
    pub key_saving: Option<crate::secrets::Saving>,
    /// The camera reading pictures in the background.
    #[cfg(not(target_arch = "wasm32"))]
    pub camera: Option<crate::camera::Capture>,
    /// The latest camera picture (or the loaded photo) and its texture.
    pub camera_frame: Option<crate::camera::Frame>,
    pub camera_tex: Option<(u64, egui::TextureHandle)>,
    pub camera_error: Option<String>,
    /// Which alignment point the next click in the camera window sets (0..4).
    pub camera_pick: Option<usize>,
    /// The update checker's progress (desktop).
    #[cfg(not(target_arch = "wasm32"))]
    pub update: crate::update::net::Shared,
    /// A newer version was found by the check at start-up and already announced.
    pub update_announced: bool,
    pub win_rotary: bool,
    /// Test & Calibrate, and the kerf gap measured in its kerf gauge (mm).
    pub win_test: bool,
    pub test_params: crate::calibrate::TestParams,
    pub kerf_gap: f64,
    /// Put tests on a Colony tile, and the tile size for materials' tiles.
    pub test_on_tile: bool,
    /// The warp being set up with the Warp tool.
    pub warp: crate::warp::Warp,
    /// Which point of the selection rotating turns around ([0 left, 1 center, 2 right; 0 bottom … 2 top]).
    pub rotate_about: [u8; 2],
    /// The Bolden / Stencil window and its amounts (mm).
    pub win_shape_tools: bool,
    /// The Generators window and its settings.
    pub win_generators: bool,
    pub gen_kind: crate::generators::GenKind,
    pub gen_box: crate::generators::BoxParams,
    pub gen_hinge: crate::generators::HingeParams,
    pub gen_gear: crate::generators::GearParams,
    pub gen_puzzle: crate::generators::PuzzleParams,
    /// Box: the kerf offset and tabs to put on the layer the parts go on.
    pub gen_kerf: f64,
    pub gen_tabs: bool,
    pub bolden_amount: f64,
    pub bridge_width: f64,
    /// The date put on Colony tiles (today's, and it can be changed).
    pub tile_date: String,
    pub tile_size: crate::colony::TileSize,
    /// The material library, its window (and whether it lists only this laser's), and a material being saved.
    pub materials: crate::materials::Library,
    pub win_materials: bool,
    pub materials_this_laser: bool,
    /// The library was changed and not saved yet (saved once a drag or typing ends).
    pub materials_dirty: bool,
    pub save_material: Option<crate::matwin::SaveMaterial>,
    pub win_nest: bool,
    /// Waiting for "this laser type is untested" to be accepted, then this runs.
    pub confirm_untested: Option<Action>,
    /// A nest being worked out.
    pub nest_job: Option<crate::nest::running::Running>,
    /// The nest result being previewed, and the document revision it was made for.
    pub nest_result: Option<(crate::nest::NestResult, u64)>,
    /// Renaming a shape in the Shapes list: its id and the text being typed.
    pub rename: Option<(u64, String)>,
    /// A second click on a selected row starts renaming after a pause, like a file manager: row and when.
    pub rename_click: Option<(usize, f64)>,
    /// Autosave and crash recovery (see autosave.rs).
    pub autosave: crate::autosave::Autosave,
    /// A lasting id for each project tab (same order as `tabs`), naming its autosave copy.
    pub tab_ids: Vec<u64>,
    next_tab_id: u64,
    /// The document revision autosave last looked at.
    autosave_rev: u64,
    /// The Recover window (projects from a session that didn't close normally).
    pub win_recover: bool,
    /// The Export window and its choices.
    pub win_export: bool,
    pub export_opts: crate::export::Options,
    /// A PDF with several pages, waiting for the page to import: (file name, bytes, pages, chosen page).
    pub pdf_pending: Option<(String, Vec<u8>, usize, usize)>,
    /// Fingerprint of the picture Copy as Picture put on the clipboard (pasting it back gives the shapes).
    clip_picture: Option<u64>,
    autosave_warned: bool,
}

/// What a chosen file is for (the browser hands files over later, so the purpose travels with it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Open = 1,
    Import = 2,
    VarText = 3,
    CameraPhoto = 4,
    Lbdev = 5,
    Shortcuts = 6,
    Materials = 7,
}

impl Pick {
    /// (used when the browser hands a picked file over)
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn from_u8(v: u8) -> Option<Pick> {
        [Pick::Open, Pick::Import, Pick::VarText, Pick::CameraPhoto, Pick::Lbdev, Pick::Shortcuts, Pick::Materials].into_iter().find(|p| *p as u8 == v)
    }
}

impl App {
    pub fn new(settings: Settings) -> App {
        let d = settings.device.clone();
        App {
            doc: Document::default(),
            kept: Vec::new(),
            path: None,
            dirty: false,
            sel: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            rev: 1,
            settings,
            view: View { center: p2(d.width / 2.0, d.height / 2.0), zoom: 1.5, fitted: false },
            tool: Tool::Select,
            current_layer: 0,
            ribbon_tab: RibbonTab::Home,
            side_tab: SideTab::Layers,
            clipboard: Vec::new(),
            toasts: Vec::new(),
            laser: Laser::new(),
            job: None,
            preview_on: false,
            preview_t: 1.0,
            textures: HashMap::new(),
            outline_cache: (0, Vec::new()),
            outline_meta: Vec::new(),
            bbox_cache: Vec::new(),
            content_rev: 0,
            cached_content_rev: u64::MAX,
            cuts_synced_rev: u64::MAX,
            fill_cache: (0, 0.0, Vec::new()),
            trace: TraceState { target: None, params: TraceParams::default(), preview: Vec::new(), preview_for: None, delete_image: false, layer: 0, thumb: None, preview_px: Vec::new(), thumb_size: (0, 0), show_original: false },
            mcp: McpState::Idle,
            screenshot: None,
            show_left: true,
            show_right: true,
            capture_for: None,
            shortcut_filter: String::new(),
            win_shortcuts: false,
            win_settings: false,
            win_trace: false,
            win_mcp: false,
            win_notes: false,
            win_array: false,
            win_offset: false,
            win_search: false,
            win_about: false,
            search_text: String::new(),
            search_index: 0,
            array: (3, 2, 5.0, 5.0),
            offset_dist: 2.0,
            offset_replace: false,
            canvas: Default::default(),
            lock_aspect: true,
            jog_step: 10.0,
            z_step: 1.0,
            console_input: String::new(),
            pending_quit: false,
            ports: Vec::new(),
            warnings: Vec::new(),
            opts: ToolOpts::default(),
            image_sel: None,
            preview_playing: false,
            preview_speed: 50.0,
            job_started: None,
            job_estimate: 0.0,
            job_finished_after: None,
            job_stopped: None,
            quitting: None,
            burning: None,
            unfinished: None,
            #[cfg(not(target_arch = "wasm32"))]
            awake: None,
            invert_bed: false,
            tabs: vec![None],
            active_tab: 0,
            win_circular: false,
            win_curve: false,
            array_c2c: false,
            net_job: None,
            array_edit: None,
            welcome_off: false,
            tour: None,
            ui_rects: HashMap::new(),
            win_help: false,
            help_topic: 0,
            help_search: String::new(),
            tab_rename: None,
            curve_dlg: (false, 5, true, crate::sketch::CurveAnchor::Center),
            path_copy: crate::sketch::PathCopyOpts::default(),
            construction_prev: None,
            circular: (6, 360.0, true, P2::default()),
            win_barcode: false,
            barcode: Default::default(),
            hover_action: None,
            offset_preview: Vec::new(),
            offset_opts: Default::default(),
            win_vartext: false,
            win_camera: false,
            cameras: None,
            key_draft: String::new(),
            key_saving: None,
            #[cfg(usb_lasers)]
            usb_job: None,
            #[cfg(not(target_arch = "wasm32"))]
            camera: None,
            camera_frame: None,
            camera_tex: None,
            camera_error: None,
            camera_pick: None,
            #[cfg(not(target_arch = "wasm32"))]
            update: std::sync::Arc::new(std::sync::Mutex::new(crate::update::State::Idle)),
            update_announced: false,
            win_rotary: false,
            win_test: false,
            test_params: Default::default(),
            kerf_gap: 0.0,
            test_on_tile: false,
            warp: Default::default(),
            rotate_about: [1, 1],
            win_shape_tools: false,
            win_generators: false,
            gen_kind: Default::default(),
            gen_box: Default::default(),
            gen_hinge: Default::default(),
            gen_gear: Default::default(),
            gen_puzzle: Default::default(),
            gen_kerf: 0.0,
            gen_tabs: false,
            bolden_amount: 0.2,
            bridge_width: 1.0,
            tile_date: crate::colony::today(),
            tile_size: Default::default(),
            materials: crate::materials::Library::load(),
            win_materials: false,
            materials_this_laser: true,
            materials_dirty: false,
            save_material: None,
            win_nest: false,
            confirm_untested: None,
            rename: None,
            rename_click: None,
            autosave: crate::autosave::Autosave::new(crate::autosave::Store::none()),
            tab_ids: vec![1],
            next_tab_id: 2,
            autosave_rev: 0,
            win_recover: false,
            win_export: false,
            export_opts: Default::default(),
            pdf_pending: None,
            clip_picture: None,
            autosave_warned: false,
            nest_job: None,
            nest_result: None,
        }
    }

    pub fn toast(&mut self, text: impl Into<String>, now: f64) {
        self.toasts.push(Toast { text: text.into(), until: now + 4.0, error: false });
    }
    pub fn error(&mut self, text: impl Into<String>, now: f64) {
        self.toasts.push(Toast { text: text.into(), until: now + 7.0, error: true });
    }

    /// Call before changing the document.
    pub fn checkpoint(&mut self) {
        self.undo.push((self.doc.clone(), self.sel.clone()));
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.touch();
    }
    /// Mark the document as changed (for caches and the title).
    /// Autosave, once a frame: copy projects with unsaved changes after a pause in editing (or every few
    /// minutes while editing goes on), drop the copies of projects that are saved, and keep the heartbeat.
    pub fn autosave_tick(&mut self, now: f64) {
        if !self.settings.autosave || self.screenshot.is_some() || self.tab_ids.len() != self.tabs.len() {
            return;
        }
        let active = self.tab_ids[self.active_tab];
        if self.rev != self.autosave_rev {
            self.autosave_rev = self.rev;
            if self.dirty {
                self.autosave.changed(active, now);
            }
        }
        let interval = self.settings.autosave_minutes.clamp(0.5, 60.0) * 60.0;
        for i in 0..self.tabs.len() {
            let id = self.tab_ids[i];
            let dirty = if i == self.active_tab { self.dirty } else { self.tabs[i].as_ref().is_some_and(|t| t.dirty) };
            if !dirty {
                if self.autosave.stored(id) {
                    self.autosave.clear(id);
                }
                continue;
            }
            if !self.autosave.due(id, dirty, now, interval) {
                continue;
            }
            let name = self.tab_title(i).0;
            let (text, path) = if i == self.active_tab {
                (crate::lbrn::save_string(&self.doc, &self.kept), self.path.clone())
            } else {
                let Some(t) = self.tabs[i].as_ref() else { continue };
                (crate::lbrn::save_string(&t.doc, &t.kept), t.path.clone())
            };
            let path = path.map(|p| p.to_string_lossy().to_string());
            self.autosave.write(id, &text, &name, path.as_deref(), now);
        }
        self.autosave.heartbeat(now);
        if let Some(e) = self.autosave.failed.take() {
            if !self.autosave_warned {
                self.autosave_warned = true;
                self.error(tf!("Autosave couldn't keep a copy of your project ({e}). Save your work as usual.", e = e), now);
            }
        }
    }

    /// Does any open project tab have unsaved changes?
    pub fn any_dirty(&self) -> bool {
        self.dirty || self.tabs.iter().flatten().any(|t| t.dirty)
    }

    /// Bring back a project found by autosave (as a new tab, unsaved, so you choose where to save it).
    pub fn recover_project(&mut self, f: &crate::autosave::Found, now: f64) {
        let Some(text) = self.autosave.recover(f) else {
            self.error(tf!("\u{201c}{0}\u{201d} couldn't be recovered: its copy is damaged.", 0 = f.name), now);
            return;
        };
        match crate::lbrn::load_str(&text) {
            Ok(l) => {
                if !self.doc.shapes.is_empty() || self.dirty || self.path.is_some() {
                    self.new_tab(None);
                }
                self.new_doc();
                self.doc = l.doc;
                self.kept = l.kept;
                self.doc.sync_cuts();
                self.doc.title = Some(format!("{} (recovered)", f.name));
                // never pointed at the original file: Save asks where, so nothing is overwritten by surprise
                self.path = None;
                self.dirty = true;
                self.rev += 1;
                self.zoom_to_fit_all();
                self.autosave.forget(f);
                let from = f.path.as_deref().map(|p| tf!(" (it was {p})", p = p)).unwrap_or_default();
                self.toast(tf!("Recovered \u{201c}{0}\u{201d}{from}. Save it to keep it.", 0 = f.name, from = from), now);
            }
            Err(e) => self.error(tf!("\u{201c}{0}\u{201d} couldn't be recovered: {e}", 0 = f.name, e = e), now),
        }
    }

    pub fn touch(&mut self) {
        self.rev += 1;
        self.content_rev += 1;
        self.dirty = true;
        self.job = None;
    }

    /// A change that only moved, scaled or rotated whole shapes: cached outlines are transformed, not rebuilt.
    pub fn touch_xform(&mut self) {
        self.rev += 1;
        self.dirty = true;
        self.job = None;
    }

    /// Bounds of shape `i` (world), from the cache when it is current.
    pub fn shape_box(&self, i: usize) -> BBox {
        if self.outline_cache.0 == self.rev && i < self.bbox_cache.len() && self.bbox_cache.len() == self.doc.shapes.len() {
            self.bbox_cache[i]
        } else {
            self.doc.shapes.get(i).map(|s| s.bbox()).unwrap_or(BBox::EMPTY)
        }
    }

    /// Bounds of the selection, from the cache when it is current.
    pub fn selection_box(&self) -> BBox {
        self.sel.iter().fold(BBox::EMPTY, |b, i| b.union(&self.shape_box(*i)))
    }

    pub fn title(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| tr("Untitled").into());
        format!("{}{} — BurnCraft", if self.dirty { "• " } else { "" }, name)
    }

    pub fn sel_valid(&mut self) {
        let n = self.doc.shapes.len();
        self.sel.retain(|i| *i < n);
        self.sel.dedup();
    }

    pub fn selected_bitmap(&self) -> Option<usize> {
        self.sel.iter().copied().find(|i| self.doc.shapes.get(*i).map(|s| s.is_bitmap()).unwrap_or(false))
    }

    pub fn index_of_id(&self, id: u64) -> Option<usize> {
        self.doc.shapes.iter().position(|s| s.id == id)
    }

    pub fn enabled(&self, a: Action) -> bool {
        let has_sel = !self.sel.is_empty();
        match a {
            Action::Copy | Action::CopyPicture | Action::Cut | Action::Duplicate | Action::Delete | Action::FlipH | Action::FlipV | Action::RotateCW | Action::RotateCCW | Action::PageCenter | Action::PushFront | Action::PushBack | Action::ZoomSelection | Action::GridArray | Action::ConvertToPath | Action::Offset | Action::BreakApart => has_sel,
            Action::Group | Action::Weld | Action::BoolUnion | Action::BoolSubtract | Action::BoolIntersect | Action::AlignLeft | Action::AlignRight | Action::AlignTop | Action::AlignBottom | Action::AlignHCenter | Action::AlignVCenter => self.sel.len() >= 2,
            Action::DistributeH | Action::DistributeV => self.sel.len() >= 3,
            Action::Ungroup => self.sel.iter().any(|i| matches!(self.doc.shapes.get(*i).map(|s| &s.kind), Some(ShapeKind::Group(_)))),
            // a picture copied in another app can always be pasted
            Action::Paste => true,
            Action::PasteInPlace => !self.clipboard.is_empty(),
            Action::Undo => !self.undo.is_empty(),
            Action::Redo => !self.redo.is_empty(),
            Action::TraceImage | Action::TraceMcp | Action::ImageInvert | Action::ImageReset => self.selected_bitmap().is_some(),
            Action::TextOnCircle => self.sel.iter().any(|i| self.doc.shapes.get(*i).is_some_and(|s| matches!(s.kind, ShapeKind::Text { .. }))),
            Action::TextOnPath => self.sel.len() == 2 && self.sel.iter().any(|i| self.doc.shapes.get(*i).is_some_and(|s| matches!(s.kind, ShapeKind::Text { .. }))),
            Action::ImageMask | Action::ImageMaskOut => self.sel.iter().filter(|i| self.doc.shapes.get(**i).is_some_and(|s| s.is_bitmap())).count() == 1 && self.sel.len() >= 2,
            // the K40 is opened over USB for each job, so there's nothing to connect first (no pause on its board)
            Action::LaserHome | Action::LaserStop if self.settings.device.controller == gcode::Controller::K40Nano => cfg!(usb_lasers),
            Action::LaserPause if self.settings.device.controller == gcode::Controller::K40Nano => false,
            // galvo: no homing, pause or job file; Stop always reaches the board
            Action::LaserHome | Action::LaserPause | Action::ExportGcode if self.settings.device.controller == gcode::Controller::EzCad2 => false,
            Action::LaserStop if self.settings.device.controller == gcode::Controller::EzCad2 => cfg!(usb_lasers),
            // the R1 only takes files, sent by Bambu Suite
            Action::LaserStart | Action::LaserFrame | Action::LaserHome | Action::LaserPause if self.settings.device.controller == gcode::Controller::BambuR1 => false,
            Action::LaserConnect if self.settings.device.controller == gcode::Controller::BambuR1 => self.laser.connected,
            Action::StartHere => self.preview_on && self.laser.connected && !self.job_running() && self.preview_t < 0.999 && self.settings.device.controller.support() == gcode::Support::Full,
            // a Ruida is reached anew for each command, so there's nothing to connect first
            Action::LaserHome | Action::LaserPause | Action::LaserStop if self.settings.device.controller == gcode::Controller::Ruida => !cfg!(target_arch = "wasm32") && !self.settings.device.ruida_place().is_empty(),
            Action::LaserHome | Action::LaserPause | Action::LaserStop => self.laser.connected,
            Action::LaserStart | Action::LaserFrame => !self.doc.shapes.is_empty(),
            Action::Preview | Action::ExportGcode | Action::PreviewPlay => !self.doc.shapes.is_empty(),
            Action::NodeSmooth | Action::NodeCorner | Action::NodeLine | Action::NodeCurve | Action::NodeInsert | Action::NodeBreak => self.tool == Tool::Nodes && !self.canvas.nodes.is_empty(),
            Action::SelectionToPath | Action::ClearSelection => self.image_sel.is_some(),
            Action::CircularArray => has_sel,
            Action::PathPattern | Action::AlignToPath => self.sel.len() >= 2,
            Action::JoinPaths => has_sel,
            Action::EditArray => self.sel.iter().any(|i| self.doc.shapes.get(*i).map(|s| crate::relations::array_of(&self.doc, s.id).is_some()).unwrap_or(false)),
            Action::CloseTab => self.tabs.len() > 1,
            _ => true,
        }
    }

    pub fn is_active(&self, a: Action) -> bool {
        match a {
            Action::ToggleFilled => self.settings.filled_view,
            Action::ToggleGrid => self.settings.show_grid,
            Action::Preview => self.preview_on,
            Action::LaserConnect => self.laser.connected,
            Action::PreviewPlay => self.preview_playing,
            Action::InvertBed => self.invert_bed,
            _ => self.tool.action() == a,
        }
    }

    pub fn tooltip(&self, a: Action) -> String {
        let k = self.settings.keymap.label(a);
        if k.is_empty() {
            format!("{}\n{}", a.label(), a.tip())
        } else {
            format!("{}  ({})\n{}", a.label(), k, a.tip())
        }
    }

    pub fn chord_action(&self, c: &Chord) -> Option<Action> {
        self.settings.keymap.lookup(c)
    }

    pub fn set_tool(&mut self, t: Tool) {
        self.tool = t;
        self.canvas.cancel();
        self.canvas.rel_picks.clear();
    }

    pub fn save_materials(&mut self, now: f64) {
        self.materials_dirty = false;
        if let Err(e) = self.materials.save() {
            self.error(tf!("Could not save the materials: {e}", e = e), now);
        }
    }

    /// The next Colony serial number ("Ant #n"), counted per user and remembered.
    pub fn next_serial(&mut self, now: f64) -> u32 {
        self.settings.colony_count = self.settings.colony_count.saturating_add(1);
        self.save_settings(now);
        self.settings.colony_count
    }

    /// Open "Save as material" for these settings (a layer's, or a test square's).
    pub fn ask_save_material(&mut self, cut: CutSetting, pulse_width: Option<u16>, link_layer: Option<usize>) {
        self.save_material = Some(crate::matwin::SaveMaterial { cut, pulse_width, name: String::new(), thickness: 0.0, notes: String::new(), link_layer });
    }

    /// This color's settings become its default: new projects, and its first use in any project, start with them.
    pub fn save_color_default(&mut self, idx: usize, now: f64) {
        let Some(c) = self.doc.cut(idx).cloned() else { return };
        remember_default(&mut self.settings.layer_defaults, &c);
        set_layer_defaults(&self.settings.layer_defaults);
        self.save_settings(now);
        self.toast(tf!("{0} settings are now the default for this color", 0 = c.name), now);
    }

    /// Put this layer back to its color's default (or BurnCraft's own when it has none), keeping its place in the
    /// burn order.
    pub fn reset_to_color_default(&mut self, idx: usize, now: f64) {
        let Some(priority) = self.doc.cut(idx).map(|c| c.priority) else { return };
        self.checkpoint();
        self.doc.cuts.retain(|c| c.index != idx);
        let c = self.doc.cut_mut(idx);
        c.priority = priority;
        let name = c.name.clone();
        self.touch();
        self.toast(tf!("{name} is back to its default settings", name = name), now);
    }

    pub fn save_settings(&mut self, now: f64) {
        if let Err(e) = self.settings.save() {
            self.error(tf!("Could not save settings: {e}", e = e), now);
        }
    }

    pub fn apply_theme(&self, ctx: &egui::Context) {
        crate::theme::apply(ctx, self.settings.theme == Theme::Dark, self.settings.ui_scale);
    }

    // ------------------------------------------------------------ file handling

    pub fn new_doc(&mut self) {
        self.doc = Document::default();
        self.welcome_off = false;
        self.kept.clear();
        self.path = None;
        self.dirty = false;
        self.sel.clear();
        self.undo.clear();
        self.redo.clear();
        self.textures.clear();
        self.preview_on = false;
        self.rev += 1;
        self.content_rev += 1;
        self.job = None;
        self.view.fitted = false;
        self.image_sel = None;
        self.warnings.clear();
        self.canvas.nodes.clear();
    }

    // ------------------------------------------------------------ project tabs

    fn stash(&mut self) -> DocTab {
        DocTab {
            doc: std::mem::take(&mut self.doc),
            kept: std::mem::take(&mut self.kept),
            path: self.path.take(),
            dirty: self.dirty,
            sel: std::mem::take(&mut self.sel),
            undo: std::mem::take(&mut self.undo),
            redo: std::mem::take(&mut self.redo),
            view: self.view,
            warnings: std::mem::take(&mut self.warnings),
        }
    }

    fn restore(&mut self, t: DocTab) {
        self.doc = t.doc;
        self.kept = t.kept;
        self.path = t.path;
        self.dirty = t.dirty;
        self.sel = t.sel;
        self.undo = t.undo;
        self.redo = t.redo;
        self.view = t.view;
        self.warnings = t.warnings;
        self.textures.clear();
        self.image_sel = None;
        self.preview_on = false;
        self.job = None;
        self.canvas.cancel();
        self.canvas.nodes.clear();
        self.rev += 1;
        self.content_rev += 1;
    }

    pub fn switch_tab(&mut self, i: usize) {
        if i == self.active_tab || i >= self.tabs.len() {
            return;
        }
        let cur = self.stash();
        self.tabs[self.active_tab] = Some(cur);
        if let Some(t) = self.tabs[i].take() {
            self.restore(t);
        }
        self.active_tab = i;
    }

    /// Open a new tab (empty, or with `doc`) and switch to it.
    pub fn new_tab(&mut self, doc: Option<Document>) {
        let cur = self.stash();
        self.tabs[self.active_tab] = Some(cur);
        self.tabs.push(None);
        self.tab_ids.push(self.next_tab_id);
        self.next_tab_id += 1;
        self.active_tab = self.tabs.len() - 1;
        self.new_doc();
        if let Some(d) = doc {
            self.doc = d;
            self.dirty = true;
            self.zoom_to_fit_all();
        }
    }

    pub fn close_tab(&mut self, i: usize) {
        if self.tabs.len() <= 1 || i >= self.tabs.len() {
            return;
        }
        // like LightBurn's Remove Page, ask first — here only when there's unsaved work
        let dirty = if i == self.active_tab { self.dirty } else { self.tabs[i].as_ref().map(|t| t.dirty).unwrap_or(false) };
        if dirty && self.screenshot.is_none() && !cfg!(test) {
            let name = self.tab_title(i).0;
            let ok = matches!(
                crate::platform::MessageDialog::new()
                    .set_title(tr("Close Tab"))
                    .set_description(&tf!("\"{name}\" has unsaved changes. Close it anyway?", name = name))
                    .set_buttons(crate::platform::MessageButtons::YesNo)
                    .show(),
                crate::platform::MessageDialogResult::Yes
            );
            if !ok {
                return;
            }
        }
        if i == self.active_tab {
            let next = if i + 1 < self.tabs.len() { i + 1 } else { i - 1 };
            self.switch_tab(next);
        }
        self.tabs.remove(i);
        // a closed project's autosave copy goes with it
        if i < self.tab_ids.len() {
            let id = self.tab_ids.remove(i);
            self.autosave.clear(id);
        }
        if self.active_tab > i {
            self.active_tab -= 1;
        }
    }

    pub fn tab_title(&self, i: usize) -> (String, bool) {
        let (path, dirty) = if i == self.active_tab {
            (self.path.as_ref(), self.dirty)
        } else {
            match &self.tabs[i] {
                Some(t) => (t.path.as_ref(), t.dirty),
                None => (None, false),
            }
        };
        let title = if i == self.active_tab { self.doc.title.clone() } else { self.tabs[i].as_ref().and_then(|t| t.doc.title.clone()) };
        let name = title.or_else(|| path.and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().to_string())).unwrap_or_else(|| tf!("Untitled {0}", 0 = i + 1));
        (name, dirty)
    }

    /// Rename project tab `i` (an empty name goes back to the file name).
    /// Like LightBurn's Rename Page: the name is trimmed, blank means the default
    /// name, and an unchanged name changes nothing.
    pub fn rename_tab(&mut self, i: usize, name: &str) {
        let name = name.trim();
        let title = (!name.is_empty()).then(|| name.to_string());
        let current = if i == self.active_tab { self.doc.title.clone() } else { self.tabs.get(i).and_then(|t| t.as_ref()).and_then(|t| t.doc.title.clone()) };
        if title == current || title.as_deref() == Some(self.tab_title(i).0.as_str()) && current.is_none() {
            return;
        }
        if i == self.active_tab {
            self.doc.title = title;
            self.dirty = true;
        } else if let Some(Some(t)) = self.tabs.get_mut(i) {
            t.doc.title = title;
            t.dirty = true;
        }
    }

    /// "Project_Name_-_Device_Name_-_Print_Time.gcode" for the Save G-code dialog.
    pub fn gcode_file_name(&self, seconds: f64) -> String {
        let clean = |s: &str| -> String {
            let t: String = s.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect();
            let mut out = String::new();
            for c in t.chars() {
                if !(c == '_' && out.ends_with('_')) {
                    out.push(c);
                }
            }
            out.trim_matches('_').to_string()
        };
        let (project, _) = self.tab_title(self.active_tab);
        let total = seconds.max(0.0).round() as i64;
        let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
        let time = if h > 0 { format!("{h}h{m:02}m{s:02}s") } else { format!("{m}m{s:02}s") };
        format!("{}_-_{}_-_{}.gcode", clean(&project), clean(&self.settings.device.name), time)
    }

    /// Set up the laser from a LightBurn device profile (.lbdev); the first laser in the file is used.
    /// Bambu's R1 profile (.lbvendor) is a zip with one inside.
    pub fn import_lbdev(&mut self, bytes: &[u8], now: f64) {
        match crate::r1::device_text(bytes).and_then(|t| crate::gcode::devices_from_lbdev(&t)) {
            Ok((devs, notes)) => {
                let d = devs[0].clone();
                let keep_port = std::mem::take(&mut self.settings.device.port);
                let keep_macros = std::mem::take(&mut self.settings.device.macros);
                self.settings.device = crate::gcode::Device { port: keep_port, macros: keep_macros, has_z: self.settings.device.has_z, ruida_origin: self.settings.device.ruida_origin, ruida_usb: self.settings.device.ruida_usb && d.ip.is_empty(), origin: if d.controller == gcode::Controller::BambuR1 { [0, 0] } else { self.settings.device.origin }, ..d };
                self.save_settings(now);
                self.touch();
                let more = if devs.len() > 1 { tf!(" ({0} more in the file)", 0 = devs.len() - 1) } else { String::new() };
                self.toast(tf!("Laser set up: {0} · {1} × {2} {3}{more}", 0 = self.settings.device.name, 1 = fmt_num(self.settings.units.round(self.settings.device.width)), 2 = fmt_num(self.settings.units.round(self.settings.device.height)), 3 = self.settings.units.suffix(), more = more), now);
                for n in notes {
                    self.warnings.push(n);
                }
            }
            Err(e) => self.error(tf!("Could not read this device profile: {e}", e = e), now),
        }
    }

    /// Open a file from disk (command line, recent files, dropped files).
    pub fn open_path(&mut self, p: PathBuf, now: f64) {
        match std::fs::read(&p) {
            Ok(bytes) => self.open_bytes(&p.to_string_lossy(), bytes, Some(p.clone()), now),
            Err(e) => self.error(tf!("Could not open the file: {e}", e = e), now),
        }
    }

    /// Show a file picker (desktop) or the browser's picker; the file then goes to `picked`.
    pub fn pick_file(&mut self, purpose: Pick, label: &str, exts: &[&str], now: f64) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(p) = crate::platform::FileDialog::new().add_filter(label, exts).add_filter(tr("All files"), &["*"]).pick_file() {
                match std::fs::read(&p) {
                    Ok(bytes) => self.picked(purpose, &p.to_string_lossy(), bytes, Some(p.clone()), now),
                    Err(e) => self.error(tf!("Could not read the file: {e}", e = e), now),
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (label, now);
            crate::platform::request_file(purpose as u8, exts);
        }
    }

    /// A file arrived (picked, dropped or loaded in the browser).
    pub fn picked(&mut self, purpose: Pick, name: &str, bytes: Vec<u8>, path: Option<PathBuf>, now: f64) {
        match purpose {
            Pick::Open => self.open_bytes(name, bytes, path, now),
            Pick::Import => self.import_bytes(name, bytes, now),
            Pick::Lbdev => self.import_lbdev(&bytes, now),
            Pick::Materials => match crate::materials::Library::from_json(&String::from_utf8_lossy(&bytes)) {
                Ok(l) => {
                    let (added, replaced) = self.materials.merge(l);
                    self.save_materials(now);
                    self.toast(tf!("Materials imported: {added} new, {replaced} updated", added = added, replaced = replaced), now);
                }
                Err(e) => self.error(e, now),
            },
            Pick::Shortcuts => match serde_json::from_slice::<serde_json::Value>(&bytes) {
                Ok(v) => {
                    self.settings.keymap = crate::shortcuts::Keymap::from_json(&v);
                    self.save_settings(now);
                    self.toast(tr("Shortcuts imported"), now);
                }
                Err(e) => self.error(tf!("That isn't a shortcuts file: {e}", e = e), now),
            },
            Pick::VarText => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let short = std::path::Path::new(name).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| name.to_string());
                self.doc.vartext.load(&short, &text);
                self.dirty = true;
                self.touch();
                let v = &self.doc.vartext;
                self.toast(tf!("{0} row(s) loaded from {short}{1}", 0 = v.rows.len(), short = short, 1 = if v.headers.is_empty() { String::new() } else { tf!(" · columns: {0}", 0 = v.headers.join(", ")) }), now);
            }
            Pick::CameraPhoto => match crate::camera::decode(&bytes, 1) {
                Ok(f) => {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        self.camera = None;
                    }
                    self.camera_frame = Some(f);
                    self.camera_tex = None;
                    self.camera_error = None;
                    self.settings.camera.source.clear();
                }
                Err(e) => self.error(tf!("Could not use that photo: {e}", e = e), now),
            },
        }
    }

    /// Save bytes: a save dialog on desktop (returns the path), a download in the browser (returns None).
    /// Err(None) = canceled.
    pub fn save_file(&mut self, label: &str, exts: &[&str], name: &str, bytes: &[u8]) -> Result<Option<PathBuf>, Option<String>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(p) = crate::platform::FileDialog::new().add_filter(label, exts).set_file_name(name).save_file() else { return Err(None) };
            std::fs::write(&p, bytes).map(|_| Some(p)).map_err(|e| Some(e.to_string()))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (label, exts);
            let mime = if name.ends_with(".lbrn2") { "application/xml" } else if name.ends_with(".burn") { crate::burn::MIME } else { "application/octet-stream" };
            crate::platform::download(name, bytes, mime).map(|_| None).map_err(Some)
        }
    }

    /// After a job starts: the next variable-text row and serial number, when that's switched on and the
    /// project has variable text.
    /// Is a rotary being used for jobs? (Galvo rotaries work differently and aren't covered yet.)
    pub fn rotary_on(&self) -> bool {
        self.settings.device.rotary.enabled && self.settings.device.controller != gcode::Controller::EzCad2
    }

    /// The design as the laser will run it: with a rotary, distances around the object become rotary travel
    /// (and the G-code uses A instead of Y for an A-axis rotary). The preview keeps showing the flat design.
    pub fn machine_job(&self) -> gcode::Job {
        self.machine_job_at(&gcode::Placement::absolute(&self.settings.device))
    }

    /// The same, placed on the laser as `place` says (Start from).
    pub fn machine_job_at(&self, place: &gcode::Placement) -> gcode::Job {
        let dev = &self.settings.device;
        if !self.rotary_on() {
            return gcode::build_job_placed(&self.doc, dev, None, place);
        }
        let d = crate::rotary::machine_doc(&self.doc, &dev.rotary, dev.height);
        let mut job = gcode::build_job_placed(&d, dev, None, place);
        if dev.rotary.axis == crate::rotary::RotaryAxis::A && dev.controller.family() == gcode::Family::GCode {
            job.gcode = crate::rotary::y_to_a(&job.gcode);
        }
        job
    }

    /// Put the selected text along the other selected shape's first line (copied into the text, so the text
    /// stays editable and the curve can be deleted), or around a circle.
    pub fn text_on_path(&mut self, circle: bool) -> Result<(), String> {
        let ti = self.sel.iter().copied().find(|i| self.doc.shapes.get(*i).is_some_and(|s| matches!(s.kind, ShapeKind::Text { .. }))).ok_or(tr("Select a text first."))?;
        let tx = self.doc.shapes[ti].xform;
        // the text's own width (before its scaling), since the circle is in the text's own coordinates
        let width = self.doc.shapes[ti].bbox().width() / p2(tx.a, tx.b).len().max(1e-9);
        let mut tp = TextPath::default();
        if circle {
            // big enough that the text goes about a third of the way round
            tp.radius = (width / (std::f64::consts::TAU / 3.0)).max(5.0);
        } else {
            let pi = self.sel.iter().copied().find(|i| *i != ti).ok_or(tr("Select the text and a line or curve to put it on."))?;
            let line = self.doc.shapes[pi].world_outline(0.02).into_iter().max_by(|a, b| {
                let len = |l: &Vec<P2>| l.windows(2).map(|w| w[0].dist(w[1])).sum::<f64>();
                len(a).total_cmp(&len(b))
            });
            let inv = tx.inverse().ok_or(tr("This text is squashed flat."))?;
            let line = line.filter(|l| l.len() >= 2).ok_or(tr("That shape has no line to follow."))?;
            tp.curve = line.into_iter().map(|p| inv.apply(p)).collect();
        }
        self.checkpoint();
        if let ShapeKind::Text { style, backup, .. } = &mut self.doc.shapes[ti].kind {
            style.path = Some(tp);
            *backup = None;
        }
        self.sel = vec![ti];
        self.touch();
        Ok(())
    }

    /// Mask the selected picture with the other selected closed shapes: keep the inside (or the outside).
    /// The pixels left out become see-through (they never burn); the shapes stay. Returns how many changed.
    pub fn mask_picture(&mut self, keep_inside: bool) -> Result<usize, String> {
        let pics: Vec<usize> = self.sel.iter().copied().filter(|i| self.doc.shapes.get(*i).is_some_and(|s| s.is_bitmap())).collect();
        let [pi] = pics[..] else { return Err(tr("Select one picture and the closed shape to mask it with.").into()) };
        let masks: Vec<Vec<P2>> = self.sel.iter().filter(|i| **i != pi).flat_map(|i| self.doc.shapes[*i].world_outline(0.02)).filter(|l| is_closed(l)).collect();
        if masks.is_empty() {
            return Err(tr("Select a closed shape too (a rectangle, ellipse, closed path or text) to mask the picture with.").into());
        }
        let s = &self.doc.shapes[pi];
        let ShapeKind::Bitmap { w, h, data, .. } = &s.kind else { unreachable!() };
        let inv = s.xform.inverse().ok_or(tr("This picture can't be masked (it's squashed flat)."))?;
        let (pw, ph) = (data.width as f64, data.height as f64);
        // bed → the picture's own pixels (y down)
        let rings: Vec<Vec<P2>> = masks.iter().map(|r| r.iter().map(|p| inv.apply(*p)).map(|l| p2((l.x + w / 2.0) / w * pw, (h / 2.0 - l.y) / h * ph)).collect()).collect();
        let mut rgba = (*data.rgba).clone();
        let n = crate::imaging::mask_pixels(&mut rgba, data.width as usize, data.height as usize, &rings, keep_inside);
        if n == 0 {
            return Err(if keep_inside { tr("Nothing changed: the picture is all inside the shape, or the parts outside it are already masked.") } else { tr("Nothing changed: the shape doesn't cover the picture, or that part is already masked.") }.into());
        }
        let png = crate::platform::png_bytes(data.width, data.height, rgba.clone()).ok_or(tr("The masked picture couldn't be stored."))?;
        let new = BitmapData { width: data.width, height: data.height, rgba: std::sync::Arc::new(rgba), encoded: std::sync::Arc::new(png), source_file: data.source_file.clone() };
        self.checkpoint();
        if let ShapeKind::Bitmap { data, .. } = &mut self.doc.shapes[pi].kind {
            *data = new;
        }
        self.sel = vec![pi];
        self.touch();
        Ok(n)
    }

    /// Where the next job goes on the laser (the Laser panel's Start from). `for_file`: a saved G-code file,
    /// which runs later from wherever the head is then. Only G-code lasers can start anywhere but the
    /// design's own position.
    pub fn job_placement(&self, for_file: bool) -> Result<gcode::Placement, String> {
        let dev = &self.settings.device;
        let js = self.settings.job_start;
        let mut p = gcode::Placement::absolute(dev);
        if dev.controller.family() != gcode::Family::GCode || dev.controller == gcode::Controller::BambuR1 {
            return Ok(p);
        }
        p.anchor = js.anchor;
        // the laser's 0,0 on the bed: moved by "Set origin here" (G92); unknown if that was done unhomed
        let origin = if for_file { Some((0.0, 0.0)) } else { self.laser.origin };
        let o = origin.unwrap_or((0.0, 0.0));
        let bed_here = |o: (f64, f64)| {
            let b = gcode::bed_box(dev);
            BBox { min: p2(b.min.x - o.0, b.min.y - o.1), max: p2(b.max.x - o.0, b.max.y - o.1) }
        };
        // after "Set origin here" on an unhomed laser BurnCraft doesn't know how the laser's coordinates sit on the
        // bed, so it can't put a job on a point of the bed (or the head's position) safely
        let unknown_origin = tr("The origin was moved (Set origin here) before the laser was homed, so BurnCraft can't tell where this start point is. Press Clear origin (or home and set it again), or use Absolute coordinates.");
        match js.from {
            gcode::StartFrom::Absolute => {
                // the shapes left out are the ones off the real bed, after a moved origin too
                if let Some(o) = origin {
                    p.bed = Some(bed_here(o));
                }
            }
            gcode::StartFrom::UserOrigin => {
                if origin.is_none() {
                    return Err(unknown_origin.into());
                }
                let t = p2(js.user_origin.0 - o.0, js.user_origin.1 - o.1);
                p.target = Some(t);
                p.end = t;
                p.bed = origin.map(bed_here);
            }
            gcode::StartFrom::CurrentPosition if for_file => {
                // the file moves relative to where the head is when it starts (G91), so it changes none of
                // the laser's coordinate settings
                p.target = Some(P2::default());
                p.bed = None;
                p.relative = true;
            }
            gcode::StartFrom::CurrentPosition => {
                if !self.laser.connected {
                    return Err(tr("Start from: Current position needs to know where the head is. Connect to the laser first.").into());
                }
                if origin.is_none() {
                    return Err(unknown_origin.into());
                }
                // the position is only right once the head has stopped
                if !self.laser.state.starts_with("Idle") {
                    return Err(tf!("Start from: Current position needs the head to be still, and the laser says \u{201c}{0}\u{201d}. Wait until it's Idle, then try again.", 0 = self.laser.state));
                }
                let pos = self.laser.pos;
                let t = if self.laser.machine_pos { p2(pos.0 - o.0, pos.1 - o.1) } else { p2(pos.0, pos.1) };
                p.target = Some(t);
                p.start = t;
                p.end = t;
                p.return_to = Some(t);
                p.bed = (self.laser.homed && origin.is_some()).then(|| bed_here(o));
            }
        }
        Ok(p)
    }

    /// Send a placed job's (or its frame's) G-code. When the bed position isn't known (Current position on a
    /// laser that wasn't homed) the edges can't be checked: BurnCraft checks the job is no bigger than the
    /// work area, and says so.
    fn send_placed(&mut self, lines: Vec<String>, job: &gcode::Job, place: &gcode::Placement, now: f64) -> bool {
        if place.bed.is_some() {
            return self.send_gcode(lines, now);
        }
        let mut b = BBox::EMPTY;
        for m in &job.moves {
            b.add(m.from);
            b.add(m.to);
        }
        let d = &self.settings.device;
        let check_y = !(self.rotary_on() && d.rotary.axis == crate::rotary::RotaryAxis::Y);
        if !b.is_empty() && (b.width() > d.width + 0.001 || (check_y && b.height() > d.height + 0.001)) {
            self.error(tr("This job is bigger than the work area, so it wasn't sent."), now);
            return false;
        }
        self.toast(tr("The laser wasn't homed, so BurnCraft can't check that this stays on the bed (only that it's no bigger than the bed). Frame it first."), now);
        let lines = gcode::to_laser_lines(&lines, &self.live_axes());
        self.laser.send(Cmd::Send(lines));
        true
    }

    /// Start, Frame, Home, Pause and Stop on a Ruida controller, over the network or its USB cable.
    fn ruida_action(&mut self, a: Action, now: f64) {
        use crate::ruida::{self, Ask};
        let ready = !self.settings.device.ruida_place().is_empty();
        let usb = self.settings.device.ruida_usb;
        match a {
            Action::LaserStop | Action::LaserPause => {
                if !ready {
                    self.error(if usb { tr("Choose the Ruida's USB port first (Laser panel).") } else { tr("Enter the Ruida controller's IP address first (Laser panel).") }, now);
                    return;
                }
                self.ruida_ask(if a == Action::LaserStop { Ask::Stop } else { Ask::Pause });
                return;
            }
            _ => {}
        }
        if self.net_job.as_ref().is_some_and(|r| !r.over()) {
            self.error(tr("Still talking to the Ruida controller. Wait for it to finish, or press Stop."), now);
            return;
        }
        if a == Action::LaserHome {
            if ready {
                self.net_job = Some(ruida::home(&self.settings.device));
            } else {
                self.error(if usb { tr("Choose the Ruida's USB port first (Laser panel).") } else { tr("Enter the Ruida controller's IP address first (Laser panel).") }, now);
            }
            return;
        }
        let job = self.machine_job();
        if ruida::is_empty(&job) {
            self.job = Some(job);
            self.error(tr("Nothing to burn: no layer with Burn switched on has shapes inside the bed."), now);
            return;
        }
        if !ready {
            self.job = Some(job);
            self.preview_on = true;
            self.error(if usb { tr("Choose the Ruida's USB port in the Laser panel, or use Save G-code to make an .rd file.") } else { tr("Enter the Ruida controller's IP address in Settings → Laser, or use Save G-code to make an .rd file.") }, now);
            return;
        }
        if job.skipped_outside > 0 {
            self.error(tf!("{0} shape(s) outside the bed are left out of this job.", 0 = job.skipped_outside), now);
        }
        if a == Action::LaserFrame {
            self.net_job = Some(ruida::frame(&job, &self.settings.device));
            self.job = Some(job);
            return;
        }
        self.net_job = Some(ruida::send(&job, &self.settings.device));
        self.toast(tf!("Sending the job to {0} …", 0 = self.settings.device.ruida_place()), now);
        self.job = Some(job);
        self.advance_variable_text(now);
    }

    /// Pause, resume or stop a Ruida: through the transfer under way (it has the port), or on its own.
    pub fn ruida_ask(&mut self, a: crate::ruida::Ask) {
        use crate::ruida::{self, Ask};
        if self.net_job.as_ref().is_some_and(|r| r.ask(a)) {
            return;
        }
        let d = &self.settings.device;
        self.net_job = Some(match a {
            Ask::Pause => ruida::pause(d),
            Ask::Resume => ruida::resume(d),
            Ask::Stop => ruida::stop(d),
        });
    }

    /// Send G-code lines to the connected laser, unless a move would leave the work area (then say so and
    /// send nothing). Every G-code move BurnCraft sends (Frame, Start, jog) goes through here.
    pub fn send_gcode(&mut self, lines: Vec<String>, now: f64) -> bool {
        let d = &self.settings.device;
        let check_y = !(self.rotary_on() && d.rotary.axis == crate::rotary::RotaryAxis::Y);
        // after "Set origin here" the job's 0,0 isn't the bed's: check against the real bed
        let origin = self.laser.origin;
        if origin.is_none() {
            self.error(tr("The origin was moved (Set origin here) before the laser was homed, so BurnCraft can't check that this stays on the bed. Make sure the job fits from where the head is, or press Clear origin."), now);
        }
        let o = origin.unwrap_or((0.0, 0.0));
        let pos = (self.laser.homed && origin.is_some()).then(|| if self.laser.machine_pos { self.laser.pos } else { (self.laser.pos.0 + o.0, self.laser.pos.1 + o.1) });
        let d = &self.settings.device;
        match gcode::check_moves_from(&lines, d.width, d.height, check_y, pos, o) {
            Ok(()) => {
                // checked in bed positions; now in the laser's own numbers (Settings → Laser → Origin)
                let lines = gcode::to_laser_lines(&lines, &self.live_axes());
                self.laser.send(Cmd::Send(lines));
                true
            }
            Err(e) => {
                self.error(e, now);
                false
            }
        }
    }

    /// How a G-code laser counts (Settings → Laser → Origin): G-code is turned into its numbers on the way
    /// out, with the Axes for a file or an idle laser. Other lasers keep their own way (Axes default).
    pub fn gcode_axes(&self) -> gcode::Axes {
        let d = &self.settings.device;
        if d.controller.family() != gcode::Family::GCode || d.controller == gcode::Controller::BambuR1 {
            return gcode::Axes::default();
        }
        gcode::Axes::of(d, self.rotary_on() && d.rotary.axis == crate::rotary::RotaryAxis::Y)
    }

    /// The axes for what's sent to the connected laser now: after "Set origin here" it counts from there.
    fn live_axes(&self) -> gcode::Axes {
        let a = self.gcode_axes();
        if self.laser.g92 {
            a.from_here()
        } else {
            a
        }
    }

    /// "Set origin here" (G92 X0 Y0): jobs then start from where the head is. BurnCraft remembers where that is on
    /// the bed (when the laser has been homed), so the work-area check still uses the real bed.
    pub fn set_origin_here(&mut self, now: f64) {
        self.laser.send(Cmd::Send(vec!["G92 X0 Y0".into()]));
        self.laser.g92 = true;
        if self.laser.homed {
            let o = self.laser.origin.unwrap_or((0.0, 0.0));
            let here = if self.laser.machine_pos { self.laser.pos } else { (self.laser.pos.0 + o.0, self.laser.pos.1 + o.1) };
            self.laser.origin = Some(here);
            self.toast(tr("Origin set here: jobs start from this point, and BurnCraft still keeps them on the bed."), now);
        } else {
            self.laser.origin = None;
            self.error(tr("Origin set, but the laser hasn't been homed, so BurnCraft can't tell where this is on the bed and can't fully check that jobs stay on it. Home first if your laser has home switches."), now);
        }
    }

    /// Back to counting from the laser's own zero.
    pub fn clear_origin(&mut self, now: f64) {
        if self.settings.device.controller.is_marlin() {
            // Marlin has no G92.1 as a rule: tell it where the head really is instead
            let Some(o) = self.laser.origin.filter(|_| self.laser.homed) else {
                self.error(tr("BurnCraft doesn't know where the head is on the bed. Press Home: that clears the origin too."), now);
                return;
            };
            let bed = if self.laser.machine_pos { self.laser.pos } else { (self.laser.pos.0 + o.0, self.laser.pos.1 + o.1) };
            let p = self.gcode_axes().to_laser(p2(bed.0, bed.1));
            self.laser.send(Cmd::Send(vec![format!("G92 X{:.3} Y{:.3}", p.x, p.y)]));
        } else {
            self.laser.send(Cmd::Send(vec!["G92.1".into()]));
        }
        self.laser.origin = Some((0.0, 0.0));
        self.laser.g92 = false;
    }

    /// Move the head by a distance, in bed directions, if it stays on the bed.
    pub fn jog(&mut self, dx: f64, dy: f64, now: f64) {
        let lines = if self.settings.device.controller.is_marlin() {
            vec!["G21".into(), "G91".into(), format!("G0 X{dx:.3} Y{dy:.3} F3000"), "G90".into()]
        } else {
            vec![format!("$J=G91 G21 X{dx:.3} Y{dy:.3} F3000")]
        };
        self.send_gcode(lines, now);
    }

    pub fn connect_laser(&mut self) {
        let d = &self.settings.device;
        self.laser.send(Cmd::Connect { port: d.port.clone(), baud: d.baud, marlin: d.controller.is_marlin(), buffered: d.buffered && d.controller.is_buffered() });
    }

    /// Is a job (or a frame) under way that needs BurnCraft to keep sending? A job a Ruida or K40 already has
    /// completely doesn't: the laser finishes it by itself.
    pub fn job_running(&self) -> bool {
        #[cfg(usb_lasers)]
        if self.usb_job.as_ref().is_some_and(|r| r.result.lock().is_ok_and(|g| g.is_none())) {
            return true;
        }
        let (sent, total) = self.laser.progress;
        self.net_job.as_ref().is_some_and(|r| !r.over() && !r.sent.load(std::sync::atomic::Ordering::SeqCst)) || (self.laser.connected && (self.job_started.is_some() || sent < total))
    }

    /// Put the AI key in the system's password store (empty: forget it). In the browser it stays with the
    /// other settings.
    pub fn save_ai_key(&mut self, key: String, ctx: Option<egui::Context>) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.key_saving = Some(crate::secrets::Saving::start(key, ctx));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            self.settings.ai.api_key = key;
        }
    }

    /// Every frame: is the AI key where it should be?
    pub fn watch_ai_key(&mut self, ctx: &egui::Context, now: f64) {
        let ai = &mut self.settings.ai;
        let Some(s) = &self.key_saving else {
            // a key from before 0.2.0, or one written into the settings file by hand
            if cfg!(not(target_arch = "wasm32")) && !ai.api_key.is_empty() && !ai.key_in_file {
                let k = ai.api_key.clone();
                self.save_ai_key(k, Some(ctx.clone()));
            }
            return;
        };
        let Some(r) = s.result() else { return };
        let key = self.key_saving.take().map(|s| s.key).unwrap_or_default();
        match r {
            Ok(()) => (ai.key_stored, ai.key_in_file, ai.api_key) = (!key.is_empty(), false, String::new()),
            Err(e) if key.is_empty() => {
                // it couldn't be taken out, but it won't be used any more
                (ai.key_stored, ai.key_in_file, ai.api_key) = (false, false, String::new());
                self.error(tf!("BurnCraft no longer uses the key, but couldn't remove it from the password store ({e}).", e = e), now);
            }
            Err(e) => {
                let told = ai.key_in_file;
                (ai.key_stored, ai.key_in_file, ai.api_key) = (false, true, key);
                if !told {
                    self.error(tf!("This computer's password store can't be used ({e}). The API key is in BurnCraft's settings file instead, where other programs can read it.", e = e), now);
                }
            }
        }
        let _ = self.settings.save();
    }

    /// Show where the interrupted job stopped, in the preview.
    pub fn show_unfinished(&mut self) {
        let Some(u) = &self.unfinished else { return };
        self.preview_t = u.stopped_at as f32;
        self.job = Some(u.job.clone());
        self.preview_on = true;
        self.preview_playing = false;
        self.side_tab = SideTab::Laser;
        self.show_right = true;
    }

    /// Burn the job from where the preview's slider is.
    fn start_here(&mut self, now: f64) {
        // an interrupted job goes on exactly as it was, wherever the design has gone since
        let shown = self.job.take();
        let (job, place) = match (&self.unfinished, &shown) {
            (Some(u), Some(j)) if u.job.gcode == j.gcode => (u.job.clone(), u.place.clone()),
            _ => {
                let place = match self.job_placement(false) {
                    Ok(p) => p,
                    Err(e) => {
                        self.job = shown;
                        return self.error(e, now);
                    }
                };
                let job = self.machine_job_at(&place);
                // where the head starts can change the order: then the slider points at something else
                let same = shown.is_some_and(|s| s.moves.len() == job.moves.len() && s.moves.iter().zip(&job.moves).all(|(a, b)| a.layer == b.layer && a.power == b.power && ((a.to - a.from) - (b.to - b.from)).len() < 0.01 || a.power == 0.0 && b.power == 0.0));
                if !same {
                    self.job = Some(job);
                    return self.error(tr("The preview now shows the job as it will burn from here. Check the slider, then press Start from Here again."), now);
                }
                (job, place)
            }
        };
        let n = (job.moves.len() as f32 * self.preview_t) as usize;
        let Some((gcode, first)) = gcode::rest_of(&job.gcode, n) else {
            self.job = Some(job);
            return self.error(tr("This job can't be started part-way."), now);
        };
        self.warn_if_not_homed(now);
        let lines: Vec<String> = gcode.lines().map(String::from).collect();
        let left: f64 = job.moves[first..].iter().map(|m| m.from.dist(m.to) / m.speed.max(0.1)).sum();
        let total = lines.iter().filter(|l| !l.trim().is_empty() && !l.starts_with(';')).count();
        if self.send_placed(lines, &job, &place, now) {
            self.toast(tf!("Job started — about {0}", 0 = fmt_time(left)), now);
            self.started(Unfinished { job: job.clone(), gcode, first, place, sent: 0, stopped_at: 0.0 }, left, total, now);
            self.preview_on = false;
        }
        self.job = Some(job);
    }

    /// A job was sent to the G-code laser.
    fn started(&mut self, what: Unfinished, seconds: f64, lines: usize, now: f64) {
        self.job_started = Some(now);
        self.job_estimate = seconds;
        self.job_finished_after = None;
        self.unfinished = None;
        self.laser.progress = (0, lines);
        // after a stop the laser forgets a moved origin, so such a job can't go on in the same place
        self.burning = (!self.laser.g92).then_some(what);
    }

    /// The job ended before it was done.
    fn interrupted(&mut self) {
        self.unfinished = self.burning.take().filter(|u| u.sent > 0).map(|u| Unfinished { stopped_at: u.part(), ..u });
    }

    /// Every frame: has the job ended, well or badly? Keeps the computer awake until then.
    pub fn watch_job(&mut self, now: f64) {
        let (sent, total) = self.laser.progress;
        if let Some(b) = self.burning.as_mut().filter(|_| total > 0) {
            b.sent = b.sent.max(sent);
        }
        if let Some((why, during)) = self.laser.stopped.take() {
            let started = !self.settings.device.controller.is_usb_laser() && self.job_started.take().is_some();
            if during || started {
                self.interrupted();
                self.job_stopped = Some(why);
            } else {
                self.error(why, now);
            }
        }
        if std::mem::take(&mut self.laser.origin_lost) {
            self.error(tr("The laser forgot the origin you set, as it does after a stop or restart. Set it again before the next job."), now);
        }
        if let Some(t) = self.job_started.filter(|_| !self.settings.device.controller.is_usb_laser()) {
            if !self.laser.connected {
                self.job_started = None;
                self.interrupted();
            } else if total > 0 && sent >= total && self.laser.state.starts_with("Idle") && now - t > 1.0 {
                self.job_finished_after = Some(now - t);
                self.job_started = None;
                self.burning = None;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        match (self.job_running(), self.awake.is_some()) {
            (true, false) if self.screenshot.is_none() && !cfg!(test) => self.awake = Some(crate::awake::Awake::new()),
            (false, true) => self.awake = None,
            _ => {}
        }
    }

    /// Raise (+) or lower (-) the head. BurnCraft doesn't know how far it may go.
    pub fn jog_z(&mut self, dz: f64) {
        self.laser.send(Cmd::Send(z_lines(dz, self.settings.device.controller.is_marlin())));
    }

    /// Before Frame or Start: if the laser hasn't been homed since connecting, positions may be wrong. Once
    /// per connection (many diode lasers have no home switches, so it's a warning, not a stop).
    fn warn_if_not_homed(&mut self, now: f64) {
        if self.laser.state.starts_with("Alarm") {
            self.error(tr("The laser reports an alarm (often: not homed yet). Press Home, or unlock it ($X) in the console, before framing or burning."), now);
        } else if !self.laser.homed && !self.laser.home_warned {
            self.laser.home_warned = true;
            self.toast(tr("The laser hasn't been homed since connecting, so its position may be wrong. Press Home first if it has home switches."), now);
        }
    }

    pub fn advance_variable_text(&mut self, now: f64) {
        let has = self.doc.shapes.iter().any(|s| matches!(&s.kind, ShapeKind::Text { style, .. } if style.variable));
        if !has || !self.doc.vartext.advance {
            return;
        }
        self.doc.vartext.advance_row();
        crate::vartext::set_current(&self.doc.vartext);
        // the job already built keeps the old text; the canvas shows the next one
        let job = self.job.take();
        self.touch();
        self.job = job;
        let v = &self.doc.vartext;
        let row = if v.rows.is_empty() { String::new() } else { tf!("row {0} of {1}, ", 0 = v.row + 1, 1 = v.rows.len()) };
        self.toast(tf!("Variable text: next is {row}serial {0}", row = row, 0 = v.serial_text()), now);
    }

    /// Open a project (or hand pictures, device profiles and EZCad files to import).
    pub fn open_bytes(&mut self, name: &str, bytes: Vec<u8>, path: Option<PathBuf>, now: f64) {
        let ext = std::path::Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if matches!(ext.as_str(), "lbdev" | "lbvendor" | "lbzip") {
            self.import_lbdev(&bytes, now);
            return;
        }
        if ext == "csv" || ext == "txt" {
            self.picked(Pick::VarText, name, bytes, path, now);
            return;
        }
        if ext != "lbrn2" && ext != "lbrn" && ext != "burn" && ext != "xml" {
            self.import_bytes(name, bytes, now);
            return;
        }
        // BurnCraft's own .burn (a zip), or a LightBurn project (XML)
        let loaded = if crate::burn::looks_like(&bytes) { crate::burn::load(&bytes).map(|l| crate::lbrn::Loaded { doc: l.doc, warnings: l.warnings, kept: l.kept }) } else { crate::lbrn::load_str(&String::from_utf8_lossy(&bytes)) };
        match loaded {
            Ok(l) => {
                if !self.doc.shapes.is_empty() || self.dirty || self.path.is_some() {
                    self.new_tab(None);
                }
                self.new_doc();
                self.doc = l.doc;
                self.kept = l.kept;
                self.doc.sync_cuts();
                if let Some(p) = &path {
                    self.settings.add_recent(&p.to_string_lossy());
                    self.save_settings(now);
                }
                if path.is_none() {
                    self.doc.title = std::path::Path::new(name).file_stem().map(|s| s.to_string_lossy().to_string());
                }
                let n = self.doc.shapes.len();
                self.path = path;
                self.dirty = false;
                self.warnings = l.warnings;
                self.zoom_to_fit_all();
                let w = self.warnings.len();
                self.toast(tf!("Opened project with {n} shape(s){1}", n = n, 1 = if w > 0 { tf!(" ({w} note(s) in the Layers panel)", w = w) } else { String::new() }), now);
            }
            Err(e) => self.error(tf!("Could not open this project: {e}", e = e), now),
        }
    }

    /// Add a file's contents to this project: another project, an EZCad2 file, or a picture.
    pub fn import_bytes(&mut self, name: &str, bytes: Vec<u8>, now: f64) {
        let ext = std::path::Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if ext == "svg" {
            self.add_svg(&bytes, None, tr("Imported"), now);
            return;
        }
        if ext == "dxf" {
            match crate::dxf::import(&bytes) {
                Ok(imp) => self.add_imported(imp, None, "Imported DXF", now),
                Err(e) => self.error(e, now),
            }
            return;
        }
        if ext == "pdf" {
            match crate::pdf::page_count(&bytes) {
                Ok(n) if n > 1 => {
                    // several pages: ask which one
                    self.pdf_pending = Some((name.to_string(), bytes, n, 1));
                }
                Ok(_) => self.import_pdf_page(&bytes, 1, now),
                Err(e) => self.error(e, now),
            }
            return;
        }
        if ext == "dwg" {
            self.error(tr("DWG drawings can't be opened. In your CAD program, save the drawing as DXF (File → Save As → DXF), then import that."), now);
            return;
        }
        if ext == "ezd" {
            match crate::ezd::import(&bytes, self.settings.device.width, self.settings.device.height) {
                Ok(imp) => {
                    self.checkpoint();
                    let start = self.doc.shapes.len();
                    for (layer, pen) in &imp.pens {
                        let c = self.doc.cut_mut(*layer);
                        if !pen.name.is_empty() {
                            c.name = pen.name.clone();
                        }
                        if pen.speed > 0.0 {
                            c.speed = pen.speed;
                        }
                        if pen.power > 0.0 {
                            c.max_power = pen.power.min(100.0);
                        }
                        c.passes = pen.passes.max(1);
                        if pen.frequency > 0.0 {
                            c.frequency = pen.frequency * 1000.0;
                        }
                    }
                    for (layer, spacing, angle) in &imp.fills {
                        let c = self.doc.cut_mut(*layer);
                        c.mode = CutMode::Fill;
                        if *spacing > 0.0 {
                            c.interval = *spacing;
                        }
                        c.angle = *angle;
                    }
                    let n = imp.shapes.len();
                    self.doc.shapes.extend(imp.shapes);
                    self.doc.sync_cuts();
                    self.sel = (start..self.doc.shapes.len()).collect();
                    self.warnings.extend(imp.notes);
                    self.touch();
                    self.toast(tf!("Imported {n} shape(s) from EZCad2, with its pens as layers", n = n), now);
                }
                Err(e) => self.error(tf!("Could not import this EZCad2 file: {e}", e = e), now),
            }
            return;
        }
        if ext == "lbrn2" || ext == "lbrn" || ext == "burn" {
            // merge another project (LightBurn's, or BurnCraft's own .burn)
            let loaded = if crate::burn::looks_like(&bytes) { crate::burn::load(&bytes).map(|l| crate::lbrn::Loaded { doc: l.doc, warnings: l.warnings, kept: l.kept }) } else { crate::lbrn::load_str(&String::from_utf8_lossy(&bytes)) };
            match loaded {
                Ok(l) => {
                    self.checkpoint();
                    let start = self.doc.shapes.len();
                    for c in l.doc.cuts {
                        if self.doc.cut(c.index).is_none() {
                            self.doc.cuts.push(c);
                        }
                    }
                    self.doc.shapes.extend(l.doc.shapes);
                    self.doc.sync_cuts();
                    self.sel = (start..self.doc.shapes.len()).collect();
                }
                Err(e) => self.error(tf!("Could not import: {e}", e = e), now),
            }
            return;
        }
        self.add_image_bytes(bytes, name, None, now);
    }

    /// Add a picture (file contents or pasted PNG) as an image shape, at `at` or in the middle of the bed.
    pub fn add_image_bytes(&mut self, bytes: Vec<u8>, name: &str, at: Option<P2>, now: f64) {
        {
            match crate::lbrn::decode_bitmap(bytes, name) {
                Some(bd) => {
                    self.checkpoint();
                    // 254 DPI by default (0.1 mm per pixel), shrunk to fit the bed
                    let mut w = bd.width as f64 * 0.1;
                    let mut h = bd.height as f64 * 0.1;
                    let maxw = self.settings.device.width * 0.8;
                    let maxh = self.settings.device.height * 0.8;
                    let k = (maxw / w).min(maxh / h).min(1.0);
                    w *= k;
                    h *= k;
                    let c = at.unwrap_or(p2(self.settings.device.width / 2.0, self.settings.device.height / 2.0));
                    let layer = self.image_layer();
                    let s = Shape::new(ShapeKind::Bitmap { w, h, data: bd, adjust: ImageAdjust::default() }, Xform::translate(c.x, c.y), layer);
                    self.doc.shapes.push(s);
                    self.doc.cut_mut(layer).mode = CutMode::Image;
                    self.doc.sync_cuts();
                    self.sel = vec![self.doc.shapes.len() - 1];
                    self.side_tab = SideTab::Properties;
                    self.toast(tr("Image added. Use Image → Trace Image to turn it into outlines."), now);
                }
                None => self.error(tr("That file isn't an image BurnCraft can read (PNG, JPG, BMP, GIF, WebP, TIFF)."), now),
            }
        }
    }

    fn image_layer(&self) -> usize {
        // first layer that's free or already an image layer, starting from C01 (blue) like LightBurn
        for i in 1..COLOR_LAYERS {
            match self.doc.cut(i) {
                None => return i,
                Some(c) if c.mode == CutMode::Image => return i,
                _ => {}
            }
        }
        self.current_layer
    }

    /// Does this project save as a LightBurn file (it was opened from one) rather than BurnCraft's own .burn?
    pub fn saves_as_lbrn(&self) -> bool {
        match self.path.as_ref().and_then(|p| p.extension()).map(|e| e.to_string_lossy().to_ascii_lowercase()) {
            Some(e) if e == "burn" => false,
            Some(e) if e == "lbrn2" || e == "lbrn" => true,
            _ => self.doc.from_lbrn,
        }
    }

    /// The project's file contents in a format: BurnCraft's own .burn, or a LightBurn .lbrn2.
    pub fn project_bytes(&mut self, burn: bool) -> Result<Vec<u8>, String> {
        self.doc.sync_cuts();
        if burn {
            crate::burn::save(&self.doc, &self.kept)
        } else {
            Ok(crate::lbrn::save_string(&self.doc, &self.kept).into_bytes())
        }
    }

    /// After saving as .lbrn2: say what couldn't go in it, or (once) that .burn keeps everything.
    fn after_lbrn_save(&mut self, now: f64) {
        let n = crate::burn::newer_fields(&self.doc);
        if n > 0 {
            self.error(tf!("{n} detail(s) from a newer BurnCraft can't go in a .lbrn2 file and weren't saved there. Save As BurnCraft project (.burn) to keep them.", n = n), now);
        } else if !self.settings.burn_hint_shown {
            self.settings.burn_hint_shown = true;
            self.save_settings(now);
            self.toast(tr("Saved as a LightBurn project. Tip: Save As BurnCraft project (.burn) keeps everything, with pictures as real files."), now);
        }
    }

    /// Save to `p`; the extension says the format (.burn, or .lbrn2; none: BurnCraft's .burn).
    pub fn save_to(&mut self, p: PathBuf, now: f64) {
        let mut p = p;
        if p.extension().is_none() {
            p.set_extension(if self.saves_as_lbrn() { "lbrn2" } else { "burn" });
        }
        let burn = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("burn"));
        if !burn && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lbrn")) {
            // BurnCraft writes the newer LightBurn format
            p.set_extension("lbrn2");
        }
        let bytes = match self.project_bytes(burn) {
            Ok(b) => b,
            Err(e) => {
                self.error(tf!("Could not save: {e}", e = e), now);
                return;
            }
        };
        match std::fs::write(&p, bytes) {
            Ok(_) => {
                self.settings.add_recent(&p.to_string_lossy());
                self.save_settings(now);
                self.path = Some(p);
                self.dirty = false;
                self.doc.from_lbrn = !burn;
                self.toast(tr("Saved"), now);
                if !burn {
                    self.after_lbrn_save(now);
                }
            }
            Err(e) => self.error(tf!("Could not save: {e}", e = e), now),
        }
    }

    /// Save As: BurnCraft's own .burn, or a LightBurn .lbrn2 (offered first for projects that came from one).
    pub fn save_as(&mut self, now: f64) {
        let lbrn_first = self.saves_as_lbrn();
        let stem = self.doc.title.clone().or_else(|| self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string())).unwrap_or_else(|| "project".into());
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (burn_f, lbrn_f) = ((tr("BurnCraft project (keeps everything)"), ["burn"]), (tr("LightBurn project"), ["lbrn2"]));
            let (first, second) = if lbrn_first { (lbrn_f, burn_f) } else { (burn_f, lbrn_f) };
            let name = format!("{stem}.{}", first.1[0]);
            let Some(p) = crate::platform::FileDialog::new().add_filter(first.0, &first.1).add_filter(second.0, &second.1).set_file_name(&name).save_file() else { return };
            self.save_to(p, now);
        }
        #[cfg(target_arch = "wasm32")]
        {
            // the browser downloads it, in the project's own format
            let burn = !lbrn_first;
            let name = format!("{stem}.{}", if burn { "burn" } else { "lbrn2" });
            match self.project_bytes(burn) {
                Ok(bytes) => {
                    let mime = if burn { crate::burn::MIME } else { "application/xml" };
                    match crate::platform::download(&name, &bytes, mime) {
                        Ok(_) => {
                            self.dirty = false;
                            self.toast(tf!("Downloaded {name}", name = name), now);
                            if !burn {
                                self.after_lbrn_save(now);
                            }
                        }
                        Err(e) => self.error(tf!("Could not save: {e}", e = e), now),
                    }
                }
                Err(e) => self.error(tf!("Could not save: {e}", e = e), now),
            }
        }
    }

    pub fn zoom_to_fit_all(&mut self) {
        let mut b = self.doc.bbox();
        let bed = BBox { min: p2(0.0, 0.0), max: p2(self.settings.device.width, self.settings.device.height) };
        b = b.union(&bed);
        self.canvas.pending_fit = Some(b);
    }

    // ------------------------------------------------------------ commands

    /// Would this drive (or write a job for) a laser type nobody has tried yet, before the user has been told?
    fn asks_first(&self, a: Action) -> bool {
        let d = &self.settings.device;
        let reaches_a_laser = match a {
            Action::ExportGcode => true,
            Action::LaserStart | Action::LaserFrame | Action::StartHere => if d.controller == gcode::Controller::Ruida { !d.ruida_place().is_empty() } else { self.laser.connected },
            _ => false,
        };
        reaches_a_laser && d.controller.untested() && !self.settings.untested_ok.iter().any(|c| c == d.controller.id())
    }

    pub fn run(&mut self, a: Action, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if !self.enabled(a) {
            return;
        }
        if self.asks_first(a) {
            self.confirm_untested = Some(a);
            return;
        }
        let sel = self.sel.clone();
        match a {
            Action::New => {
                if self.dirty && !confirm_discard() {
                    return;
                }
                self.new_doc();
            }
            Action::Open => self.pick_file(Pick::Open, tr("Projects (.burn, .lbrn2), drawings, device profiles, EZCad2"), &["burn", "lbrn2", "lbrn", "svg", "dxf", "pdf", "lbdev", "lbvendor", "lbzip", "ezd"], now),
            Action::Import => self.pick_file(Pick::Import, tr("SVG, DXF, PDF, images, projects, EZCad2"), &["svg", "dxf", "pdf", "png", "jpg", "jpeg", "bmp", "gif", "webp", "tif", "tiff", "burn", "lbrn2", "lbrn", "ezd"], now),
            // a .burn or .lbrn2 file it came from is saved again in its format; otherwise Save As asks
            Action::Save => match self.path.clone() {
                Some(p) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("burn") || e.eq_ignore_ascii_case("lbrn2")) => self.save_to(p, now),
                _ => self.run(Action::SaveAs, ctx),
            },
            Action::SaveAs => self.save_as(now),
            Action::ExportGcode if self.settings.device.controller == gcode::Controller::BambuR1 => {
                let job = self.machine_job();
                match crate::r1::file(&job, &self.settings.device) {
                    Ok(g) => {
                        let name = self.gcode_file_name(job.seconds);
                        match self.save_file(tr("G-code for Bambu Suite"), &["gcode"], &name, g.as_bytes()) {
                            Ok(_) => {
                                let f = self.settings.device.r1.focus;
                                let what = if f.measured { tf!("a measured distance of {0} mm", 0 = fmt_num(f.distance)) } else { tf!("{0} mm material on the slats", 0 = fmt_num(f.thickness)) };
                                self.toast(tf!("Saved for {what}. In Bambu Suite: File → Import → Send Print File.", what = what), now);
                            }
                            Err(Some(e)) => self.error(tf!("Could not save G-code: {e}", e = e), now),
                            Err(None) => {}
                        }
                        if job.skipped_outside > 0 {
                            self.error(tf!("{0} shape(s) outside the bed were left out of the G-code.", 0 = job.skipped_outside), now);
                        }
                    }
                    Err(e) => self.error(e, now),
                }
                self.job = Some(job);
            }
            Action::ExportGcode => {
                // a G-code file is placed as Start from says (Current position: from wherever the head is
                // when the file runs)
                let job = match self.job_placement(true) {
                    Ok(p) => self.machine_job_at(&p),
                    Err(_) => self.machine_job(),
                };
                if self.settings.device.controller == gcode::Controller::Ruida && crate::ruida::is_empty(&job) {
                    self.job = Some(job);
                    self.error(tr("Nothing to burn: no layer with Burn switched on has shapes inside the bed."), now);
                    return;
                }
                let name = self.gcode_file_name(job.seconds);
                let ruida = self.settings.device.controller == gcode::Controller::Ruida;
                let k40 = self.settings.device.controller == gcode::Controller::K40Nano;
                // Ruida: the scrambled .rd job file, for a USB stick or RDWorks; K40: an .egv file
                let (label, exts, name, bytes): (&str, &[&str], String, Vec<u8>) = if k40 {
                    (tr("K40 job (EGV)"), &["egv"], name.replace(".gcode", ".egv"), crate::k40::egv_file(&crate::k40::job_egv(&job, &self.settings.device)))
                } else if ruida {
                    (tr("Ruida job"), &["rd"], name.replace(".gcode", ".rd"), crate::ruida::rd_file(&job, &self.settings.device))
                } else {
                    ("G-code", &["gcode", "gc", "nc"], name, gcode::to_laser_gcode(&job.gcode, &self.gcode_axes()).into_bytes())
                };
                match self.save_file(label, exts, &name, &bytes) {
                    Ok(_) => self.toast(tf!("G-code saved — about {0}", 0 = fmt_time(job.seconds)), now),
                    Err(Some(e)) => self.error(tf!("Could not save G-code: {e}", e = e), now),
                    Err(None) => {}
                }
                if self.job.as_ref().map(|j| j.skipped_outside).unwrap_or(0) == 0 && job.skipped_outside > 0 {
                    self.error(tf!("{0} shape(s) outside the bed were left out of the G-code.", 0 = job.skipped_outside), now);
                }
                self.job = Some(job);
            }
            Action::Exit => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Action::Undo => {
                if let Some((d, s)) = self.undo.pop() {
                    self.redo.push((std::mem::replace(&mut self.doc, d), std::mem::replace(&mut self.sel, s)));
                    self.touch();
                }
            }
            Action::Redo => {
                if let Some((d, s)) = self.redo.pop() {
                    self.undo.push((std::mem::replace(&mut self.doc, d), std::mem::replace(&mut self.sel, s)));
                    self.touch();
                }
            }
            Action::Copy => {
                self.clipboard = sel.iter().map(|i| self.doc.shapes[*i].clone()).collect();
                // as SVG, so other programs can paste it too (BurnCraft knows its own and pastes the exact shapes)
                crate::platform::clipboard_set_text(&self.clipboard_svg());
                self.toast(tf!("Copied {0}", 0 = sel.len()), now);
            }
            Action::Cut => {
                self.clipboard = sel.iter().map(|i| self.doc.shapes[*i].clone()).collect();
                crate::platform::clipboard_set_text(&self.clipboard_svg());
                self.checkpoint();
                ops::delete(&mut self.doc, &sel);
                self.sel.clear();
            }
            // our own shapes were copied last (the system clipboard still holds our marker) → paste those
            Action::Paste if !crate::platform::clipboard_text().is_some_and(|t| crate::svg::is_ours(&t)) => {
                // something newer than our own shapes is on the clipboard: paste, in this order, files copied in
                // the file manager, SVG, a picture (our own Copy as Picture gives back the shapes), then plain
                // text as a Text shape
                let files = crate::platform::clipboard_files();
                let text = crate::platform::clipboard_text();
                let uris = text.as_deref().map(file_uris).unwrap_or_default();
                if !files.is_empty() || !uris.is_empty() {
                    self.import_paths(if files.is_empty() { uris } else { files }, now);
                } else if let Some(t) = text.as_deref().filter(|t| is_svg_text(t)) {
                    self.paste_svg(t, now);
                } else if let Some((w, h, raw)) = crate::platform::clipboard_image_raw() {
                    if self.clip_picture == Some(crate::raster::fingerprint(w, h, &raw)) && !self.clipboard.is_empty() {
                        self.paste_shapes(a);
                    } else if let Some(png) = crate::platform::png_bytes(w as u32, h as u32, raw) {
                        let at = self.canvas.pointer_world;
                        self.add_image_bytes(png, "pasted.png", at, now);
                    }
                } else if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
                    self.paste_text(&t);
                } else if !self.clipboard.is_empty() {
                    self.paste_shapes(a);
                } else {
                    self.toast(tr("Nothing to paste: copy shapes, a picture, SVG or text in another app."), now);
                }
            }
            Action::CopyPicture => self.copy_picture(now),
            Action::Export => self.win_export = true,
            Action::Paste | Action::PasteInPlace | Action::Duplicate => self.paste_shapes(a),
            Action::Delete => {
                if self.tool == Tool::Nodes && !self.canvas.nodes.is_empty() {
                    self.delete_node();
                    return;
                }
                self.checkpoint();
                ops::delete(&mut self.doc, &sel);
                self.sel.clear();
                self.doc.sync_cuts();
            }
            Action::SelectAll => {
                self.sel = (0..self.doc.shapes.len()).collect();
            }
            Action::ToolSelect => {
                if self.tool == Tool::Select && !self.canvas.busy() {
                    self.sel.clear();
                }
                self.set_tool(Tool::Select);
                self.win_search = false;
            }
            Action::ToolPan => self.set_tool(Tool::Pan),
            Action::ToolLine => self.set_tool(Tool::Line),
            Action::ToolRect => self.set_tool(Tool::Rect),
            Action::ToolEllipse => self.set_tool(Tool::Ellipse),
            Action::ToolPolygon => self.set_tool(Tool::Polygon),
            Action::ToolText => self.set_tool(Tool::Text),
            Action::ToolNodes => self.set_tool(Tool::Nodes),
            Action::ToolMeasure => self.set_tool(Tool::Measure),
            Action::Group => {
                self.checkpoint();
                if let Some(g) = ops::group(&mut self.doc, &sel) {
                    self.sel = vec![g];
                }
            }
            Action::Ungroup => {
                self.checkpoint();
                self.sel = ops::ungroup(&mut self.doc, &sel);
            }
            Action::FlipH | Action::FlipV => {
                self.checkpoint();
                ops::flip(&mut self.doc, &sel, a == Action::FlipH);
            }
            Action::RotateCW | Action::RotateCCW => {
                self.checkpoint();
                ops::rotate_about(&mut self.doc, &sel, if a == Action::RotateCW { -90.0 } else { 90.0 }, self.rotate_about);
            }
            Action::ConvertToPath => {
                self.checkpoint();
                ops::convert_to_path(&mut self.doc, &sel);
            }
            Action::BreakApart => {
                self.checkpoint();
                self.sel = ops::break_apart(&mut self.doc, &sel);
            }
            Action::Offset => self.win_offset = true,
            Action::GridArray => {
                self.array_edit = None;
                self.win_array = true;
            }
            Action::EditArray => self.edit_array(),
            Action::Weld | Action::BoolUnion | Action::BoolSubtract | Action::BoolIntersect => {
                let op = match a {
                    Action::BoolSubtract => ops::BoolOp::Subtract,
                    Action::BoolIntersect => ops::BoolOp::Intersect,
                    _ => ops::BoolOp::Union,
                };
                let before = self.doc.clone();
                match ops::boolean(&mut self.doc, &sel, op) {
                    Ok(i) => {
                        self.undo.push((before, sel));
                        self.redo.clear();
                        self.touch();
                        self.sel = vec![i];
                    }
                    Err(e) => self.error(e, now),
                }
            }
            Action::AlignLeft | Action::AlignRight | Action::AlignTop | Action::AlignBottom | Action::AlignHCenter | Action::AlignVCenter => {
                self.checkpoint();
                let al = match a {
                    Action::AlignLeft => ops::Align::Left,
                    Action::AlignRight => ops::Align::Right,
                    Action::AlignTop => ops::Align::Top,
                    Action::AlignBottom => ops::Align::Bottom,
                    Action::AlignHCenter => ops::Align::HCenter,
                    _ => ops::Align::VCenter,
                };
                ops::align(&mut self.doc, &sel, al);
            }
            Action::DistributeH | Action::DistributeV => {
                self.checkpoint();
                ops::distribute(&mut self.doc, &sel, a == Action::DistributeH);
            }
            Action::PageCenter => {
                self.checkpoint();
                let c = p2(self.settings.device.width / 2.0, self.settings.device.height / 2.0);
                ops::move_to(&mut self.doc, &sel, c);
            }
            Action::PushFront => {
                self.checkpoint();
                self.sel = ops::push_front(&mut self.doc, &sel);
            }
            Action::PushBack => {
                self.checkpoint();
                self.sel = ops::push_back(&mut self.doc, &sel);
            }
            Action::ZoomIn => self.canvas.zoom_step = Some(1.25),
            Action::ZoomOut => self.canvas.zoom_step = Some(0.8),
            Action::ZoomPage => {
                let d = &self.settings.device;
                self.canvas.pending_fit = Some(BBox { min: p2(0.0, 0.0), max: p2(d.width, d.height) });
            }
            Action::ZoomSelection => {
                let b = ops::selection_bbox(&self.doc, &sel);
                if !b.is_empty() {
                    self.canvas.pending_fit = Some(b.expand(b.width().max(b.height()) * 0.1 + 2.0));
                }
            }
            Action::ToggleFilled => {
                self.settings.filled_view = !self.settings.filled_view;
                self.save_settings(now);
            }
            Action::ToggleGrid => {
                self.settings.show_grid = !self.settings.show_grid;
                self.save_settings(now);
            }
            Action::Preview => {
                self.preview_on = !self.preview_on;
                if self.preview_on {
                    self.job = Some(gcode::build_job(&self.doc, &self.settings.device, None));
                    self.preview_t = 1.0;
                    self.side_tab = SideTab::Laser;
                }
            }
            Action::TraceImage => {
                if let Some(i) = self.selected_bitmap() {
                    self.trace.target = Some(self.doc.shapes[i].id);
                    self.trace.preview_for = None;
                    self.trace.layer = self.current_layer_for_vectors();
                    self.win_trace = true;
                }
            }
            Action::TraceMcp => {
                if let Some(i) = self.selected_bitmap() {
                    self.trace.target = Some(self.doc.shapes[i].id);
                    self.trace.layer = self.current_layer_for_vectors();
                    self.win_mcp = true;
                }
            }
            Action::TextOnPath | Action::TextOnCircle => match self.text_on_path(a == Action::TextOnCircle) {
                Ok(()) => self.toast(tr("The text follows the curve. Change the text, its shift, side and direction in Properties."), now),
                Err(e) => self.error(e, now),
            },
            Action::ImageMask | Action::ImageMaskOut => match self.mask_picture(a == Action::ImageMask) {
                Ok(n) => self.toast(tf!("Masked: {n} pixel(s) of the picture won't burn now.", n = n), now),
                Err(e) => self.error(e, now),
            },
            Action::ImageInvert | Action::ImageReset => {
                if let Some(i) = self.selected_bitmap() {
                    self.checkpoint();
                    if let ShapeKind::Bitmap { adjust, .. } = &mut self.doc.shapes[i].kind {
                        if a == Action::ImageInvert {
                            adjust.invert = !adjust.invert;
                        } else {
                            *adjust = ImageAdjust::default();
                        }
                    }
                }
            }
            Action::LaserConnect => {
                self.side_tab = SideTab::Laser;
                self.show_right = true;
                if self.laser.connected {
                    self.laser.send(Cmd::Disconnect);
                } else if self.settings.device.port.is_empty() && !cfg!(target_arch = "wasm32") {
                    // in the browser there are no port names to choose from: the driver has the port already
                    self.ports = Laser::ports();
                    self.toast(tr("Choose the laser's port in the Laser panel, then press Connect."), now);
                } else {
                    self.connect_laser();
                }
            }
            Action::LaserStart | Action::LaserFrame | Action::LaserHome | Action::LaserPause | Action::LaserStop if self.settings.device.controller == gcode::Controller::Ruida => self.ruida_action(a, now),
            // (K40 and galvo lasers have their own Home and Frame further down)
            Action::LaserHome if !self.settings.device.controller.is_usb_laser() => {
                let d = &self.settings.device;
                if d.controller.is_marlin() {
                    // without a motorized Z there's nothing to home it against
                    let home = if d.has_z || d.controller == gcode::Controller::Snapmaker2 { "G28" } else { "G28 X Y" };
                    self.laser.send(Cmd::Send(vec![home.into()]));
                    // homing also ends "Set origin here"
                    self.laser.g92 = false;
                    self.laser.origin = Some((0.0, 0.0));
                } else {
                    self.laser.send(Cmd::Send(vec!["$H".into()]));
                }
                self.laser.homed = true;
            }
            Action::LaserFrame if !self.settings.device.controller.is_usb_laser() => {
                if !self.laser.connected {
                    self.toast(tr("Connect to a laser first (Laser panel)."), now);
                    return;
                }
                // frame exactly what Start would burn (shapes off the bed, hidden layers and construction lines
                // are left out; with a rotary, where the rotary will actually move; placed as Start from says)
                let place = match self.job_placement(false) {
                    Ok(p) => p,
                    Err(e) => {
                        self.error(e, now);
                        return;
                    }
                };
                let job = self.machine_job_at(&place);
                let Some(mut lines) = gcode::frame_gcode(&job, self.settings.device.rapid_speed) else {
                    self.job = Some(job);
                    self.error(tr("Nothing to frame: no layer with Burn switched on has shapes inside the bed."), now);
                    return;
                };
                if self.rotary_on() && self.settings.device.rotary.axis == crate::rotary::RotaryAxis::A {
                    lines = lines.iter().map(|l| crate::rotary::y_to_a(l).trim_end().to_string()).collect();
                }
                self.warn_if_not_homed(now);
                self.send_placed(lines, &job, &place, now);
                self.job = Some(job);
            }
            #[cfg(not(usb_lasers))]
            Action::LaserStart | Action::LaserFrame | Action::LaserHome | Action::LaserStop if matches!(self.settings.device.controller, gcode::Controller::EzCad2 | gcode::Controller::K40Nano) => {
                let why = if cfg!(target_arch = "wasm32") { tr("in the browser") } else { tr("on this system yet") };
                self.error(tf!("USB lasers (K40, galvo) aren't supported {why}. Save G-code still makes a job file for the K40 (.egv).", why = why), now);
            }
            #[cfg(usb_lasers)]
            Action::LaserStart | Action::LaserFrame | Action::LaserStop if self.settings.device.controller == gcode::Controller::EzCad2 => {
                use crate::galvo;
                let busy = self.usb_job.as_ref().map(|r| r.result.lock().map(|g| g.is_none()).unwrap_or(false)).unwrap_or(false);
                if a == Action::LaserStop {
                    match &self.usb_job {
                        Some(r) if busy => r.stop.store(true, std::sync::atomic::Ordering::Relaxed),
                        _ => self.usb_job = Some(galvo::usb::stop()),
                    }
                    return;
                }
                if busy {
                    // a running red-pointer frame stops when the next action starts
                    if let Some(r) = &self.usb_job {
                        r.stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    self.toast(tr("Stopping what the galvo is doing first; press again in a moment."), now);
                    return;
                }
                let job = gcode::build_job(&self.doc, &self.settings.device, None);
                if job.moves.iter().all(|m| m.power <= 0.0) {
                    self.job = Some(job);
                    self.error(tr("Nothing to mark: no layer with Burn switched on has shapes inside the lens field."), now);
                    return;
                }
                let s = self.settings.device.galvo.clone();
                if a == Action::LaserFrame {
                    let mut b = BBox::EMPTY;
                    for m in job.moves.iter().filter(|m| m.power > 0.0) {
                        b.add(m.from);
                        b.add(m.to);
                    }
                    // about 20 seconds of tracing, or until Stop
                    let perim = 2.0 * (b.width() + b.height());
                    let loops = ((20.0 * s.light_speed / perim.max(1.0)) as usize).clamp(3, 2000);
                    self.usb_job = Some(galvo::usb::run(galvo::frame_list(b, &s, loops), s, true, tr("Framing done").into()));
                    self.toast(tr("Tracing the job outline with the red pointer (Stop ends it)"), now);
                    self.job = Some(job);
                    return;
                }
                if let Some(e) = galvo::pulse_width_problem(&job, &self.settings.device.galvo) {
                    self.job = Some(job);
                    self.error(e, now);
                    return;
                }
                let (entries, outside) = galvo::job_list(&job, &self.doc, &self.settings.device);
                if outside > 0 || job.skipped_outside > 0 {
                    self.error(tf!("{0} piece(s) outside the lens field are left out.", 0 = outside + job.skipped_outside), now);
                }
                self.usb_job = Some(galvo::usb::run(entries, s, false, tr("Galvo job finished").into()));
                self.toast(tf!("Marking — about {0}", 0 = fmt_time(job.seconds)), now);
                self.job_started = Some(now);
                self.job_estimate = job.seconds;
                self.job_finished_after = None;
                self.job = Some(job);
                self.advance_variable_text(now);
            }
            #[cfg(usb_lasers)]
            Action::LaserStart | Action::LaserFrame | Action::LaserHome | Action::LaserStop if self.settings.device.controller == gcode::Controller::K40Nano => {
                use crate::k40;
                if a == Action::LaserStop {
                    match &self.usb_job {
                        Some(r) if r.result.lock().map(|g| g.is_none()).unwrap_or(false) => r.stop.store(true, std::sync::atomic::Ordering::Relaxed),
                        _ => self.usb_job = Some(k40::usb::command("I", "K40 stopped".into())),
                    }
                    return;
                }
                if self.usb_job.as_ref().map(|r| r.result.lock().map(|g| g.is_none()).unwrap_or(false)).unwrap_or(false) {
                    self.error(tr("The K40 is still busy with the last job. Press Stop to cancel it."), now);
                    return;
                }
                if a == Action::LaserHome {
                    self.usb_job = Some(k40::usb::command("IPP", "K40 homed".into()));
                    return;
                }
                let job = self.machine_job();
                if job.moves.iter().all(|m| m.power <= 0.0) {
                    self.job = Some(job);
                    self.error(tr("Nothing to burn: no layer with Burn switched on has shapes inside the bed."), now);
                    return;
                }
                if a == Action::LaserFrame {
                    let mut b = BBox::EMPTY;
                    for m in job.moves.iter().filter(|m| m.power > 0.0) {
                        b.add(m.from);
                        b.add(m.to);
                    }
                    let data = k40::frame_egv(b, &self.settings.device);
                    self.usb_job = Some(k40::usb::run(data, tr("Framing done").into(), true));
                    self.job = Some(job);
                    return;
                }
                if job.skipped_outside > 0 {
                    self.error(tf!("{0} shape(s) outside the bed are left out of this job.", 0 = job.skipped_outside), now);
                }
                let data = k40::job_egv(&job, &self.settings.device);
                self.usb_job = Some(k40::usb::run(data, tr("K40 job finished").into(), true));
                self.toast(tf!("Sending the job to the K40 — about {0}. Set the power with the knob on the laser.", 0 = fmt_time(job.seconds)), now);
                self.job_started = Some(now);
                self.job_estimate = job.seconds;
                self.job_finished_after = None;
                self.job = Some(job);
                self.advance_variable_text(now);
            }
            // galvo Home (switched off: a galvo has nothing to home)
            Action::LaserHome | Action::LaserFrame => {}
            Action::LaserStart => {
                let place = if self.laser.connected { self.job_placement(false) } else { Ok(gcode::Placement::absolute(&self.settings.device)) };
                let place = match place {
                    Ok(p) => p,
                    Err(e) => {
                        self.error(e, now);
                        return;
                    }
                };
                let job = self.machine_job_at(&place);
                if self.rotary_on() {
                    let now2 = now;
                    for w in crate::rotary::warnings(&self.doc, &self.settings.device.rotary, self.settings.units) {
                        self.error(w, now2);
                    }
                }
                if !self.laser.connected {
                    self.job = Some(job);
                    self.preview_on = true;
                    self.side_tab = SideTab::Laser;
                    self.toast(tr("No laser connected — showing the preview instead. Connect in the Laser panel, or Save G-code."), now);
                    return;
                }
                if job.skipped_outside > 0 {
                    self.error(tf!("{0} shape(s) outside the bed are left out of this job.", 0 = job.skipped_outside), now);
                }
                self.warn_if_not_homed(now);
                if !self.send_placed(job.gcode.lines().map(|l| l.to_string()).collect(), &job, &place, now) {
                    self.job = Some(job);
                    return;
                }
                self.toast(tf!("Job started — about {0}", 0 = fmt_time(job.seconds)), now);
                let lines = job.gcode.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with(';')).count();
                self.started(Unfinished { gcode: job.gcode.clone(), job: job.clone(), first: 0, place, sent: 0, stopped_at: 0.0 }, job.seconds, lines, now);
                self.job = Some(job);
                self.advance_variable_text(now);
            }
            Action::LaserPause => {
                let paused = self.laser.state.starts_with("Hold");
                self.laser.send(Cmd::Realtime(if paused { b'~' } else { b'!' }));
            }
            Action::StartHere => self.start_here(now),
            Action::LaserStop => {
                if self.job_started.take().is_some() {
                    self.interrupted();
                }
                self.laser.progress = (0, 0);
                if self.settings.device.controller.is_marlin() {
                    self.laser.send(Cmd::Realtime(0x18));
                    // stopping short can lose steps
                    self.laser.homed = false;
                    self.laser.home_warned = false;
                    return;
                }
                self.laser.send(Cmd::Realtime(b'!'));
                self.laser.send(Cmd::Realtime(0x18));
                self.laser.send(Cmd::ClearQueue);
            }
            Action::ToolPen => self.set_tool(Tool::Pen),
            Action::ToolArc => self.set_tool(Tool::Arc),
            Action::ToolStar => self.set_tool(Tool::Star),
            Action::ToolTrim => self.set_tool(Tool::Trim),
            Action::ToolTabs => self.set_tool(Tool::Tabs),
            Action::ToolWarp => {
                if self.sel.is_empty() {
                    self.error(tr("Select the shapes to warp first."), now);
                } else {
                    // a warped text starts from its own warp, to change it
                    self.warp = crate::warp::current(&self.doc, &self.sel).unwrap_or(crate::warp::Warp { kind: self.warp.kind, ..Default::default() });
                    self.set_tool(Tool::Warp);
                }
            }
            Action::ToolFillet => self.set_tool(Tool::Fillet),
            Action::ToolWand => self.set_tool(Tool::Wand),
            Action::ToolLasso => self.set_tool(Tool::Lasso),
            Action::ToolDimension => self.set_tool(Tool::Dimension),
            Action::ToolRelate => self.set_tool(Tool::Relate),
            Action::JoinPaths => {
                self.checkpoint();
                let joined = crate::join::join(&mut self.doc, &sel, crate::join::AUTO_JOIN_TOL);
                if joined.is_empty() {
                    self.toast(tr("Nothing to join: no open ends within 0.05 mm of each other."), now);
                } else {
                    self.sel = joined;
                    self.touch();
                    self.toast(tr("Joined into continuous paths."), now);
                }
            }
            Action::ToolMirrorLine => {
                // LightBurn's way: the last selected shape is a single straight segment → mirror the rest about it
                let line = (sel.len() >= 2).then(|| self.doc.shapes.get(*sel.last().unwrap()).and_then(crate::sketch::mirror_line_of)).flatten();
                match line {
                    Some((p, q)) => {
                        self.checkpoint();
                        let rest: Vec<usize> = sel[..sel.len() - 1].to_vec();
                        let made = crate::sketch::mirror_copy(&mut self.doc, &rest, p, q);
                        if !made.is_empty() {
                            self.sel = made;
                        }
                        self.touch();
                    }
                    None => self.set_tool(Tool::MirrorLine),
                }
            }
            Action::ToggleConstruction => self.toggle_construction(),
            Action::PathPattern | Action::AlignToPath => {
                self.array_edit = None;
                self.curve_dlg.0 = a == Action::AlignToPath;
                self.win_curve = true;
            }
            Action::Barcode => self.win_barcode = true,
            Action::NodeSmooth | Action::NodeCorner | Action::NodeLine | Action::NodeCurve | Action::NodeInsert | Action::NodeBreak => self.node_op(a),
            Action::CircularArray => {
                self.array_edit = None;
                let b = ops::selection_bbox(&self.doc, &sel);
                self.circular.3 = p2(b.center().x, b.min.y - b.height().max(10.0));
                self.win_circular = true;
            }
            Action::SelectionToPath => {
                if let Some(s) = self.image_sel.clone() {
                    if let Some(i) = self.index_of_id(s.shape_id) {
                        let shape = self.doc.shapes[i].clone();
                        if let ShapeKind::Bitmap { w, h, data, .. } = &shape.kind {
                            // exactly the selection you see: the marching ants use the same refined outline
                            let px = crate::wand::outlines(&s.mask, s.w, s.h, &self.opts.wand_refine);
                            let lines = crate::imaging::pixels_to_shape_space(px, *w, *h, data.width, data.height, &shape.xform);
                            self.trace.layer = self.current_layer_for_vectors();
                            self.add_outlines(lines, None);
                            self.image_sel = None;
                            self.set_tool(Tool::Select);
                        }
                    }
                }
            }
            Action::ClearSelection => self.image_sel = None,
            Action::PreviewPlay => {
                if !self.preview_on || self.job.is_none() {
                    self.job = Some(gcode::build_job(&self.doc, &self.settings.device, None));
                    self.preview_on = true;
                    self.side_tab = SideTab::Laser;
                }
                if self.preview_t >= 0.999 {
                    self.preview_t = 0.0;
                }
                self.preview_playing = !self.preview_playing;
            }
            Action::InvertBed => self.invert_bed = !self.invert_bed,
            Action::SaveLayerDefaults => {
                self.doc.sync_cuts();
                let cuts = self.doc.cuts.clone();
                for c in &cuts {
                    remember_default(&mut self.settings.layer_defaults, c);
                }
                set_layer_defaults(&self.settings.layer_defaults);
                self.save_settings(now);
                self.toast(tf!("Saved {0} color(s) as defaults for new projects. Other colors keep their defaults.", 0 = cuts.len()), now);
            }
            Action::NewTab => self.new_tab(None),
            Action::DuplicateTab => {
                let d = self.doc.clone();
                self.new_tab(Some(d));
            }
            Action::CloseTab => {
                if self.dirty && !confirm_discard() {
                    return;
                }
                self.close_tab(self.active_tab);
            }
            Action::CommandSearch => {
                self.win_search = true;
                self.search_text.clear();
                self.search_index = 0;
            }
            Action::Shortcuts => self.win_shortcuts = true,
            Action::Settings => self.win_settings = true,
            Action::Notes => self.win_notes = !self.win_notes,
            Action::Help => self.win_help = !self.win_help,
            Action::VariableText => self.win_vartext = !self.win_vartext,
            Action::Camera => self.win_camera = !self.win_camera,
            Action::Rotary => self.win_rotary = !self.win_rotary,
            Action::TestCalibrate => self.win_test = !self.win_test,
            Action::Bolden | Action::StencilBridges => self.win_shape_tools = true,
            Action::Generators => {
                self.win_generators = !self.win_generators;
                if self.win_generators {
                    self.gen_kerf = self.doc.cut(self.current_layer_for_vectors()).map(|c| c.kerf).unwrap_or(0.0);
                }
            }
            Action::Materials => self.win_materials = !self.win_materials,
            Action::Nest => self.win_nest = true,
            Action::WelcomeTour => {
                self.win_settings = false;
                self.win_help = false;
                self.tour = Some(0);
            }
        }
        self.sel_valid();
    }

    pub fn node_op(&mut self, a: Action) {
        let Some(&si) = self.sel.first() else { return };
        let Some(ShapeKind::Path(mut pd)) = self.doc.shapes.get(si).map(|s| s.kind.clone()) else { return };
        let nodes = self.canvas.nodes.clone();
        self.checkpoint();
        match a {
            Action::NodeSmooth => crate::nodes::smooth(&mut pd, &nodes),
            Action::NodeCorner => crate::nodes::corner(&mut pd, &nodes),
            Action::NodeLine => crate::nodes::to_lines(&mut pd, &nodes),
            Action::NodeCurve => crate::nodes::to_curves(&mut pd, &nodes),
            Action::NodeInsert => {
                let added = crate::nodes::insert_midpoints(&mut pd, &nodes);
                self.canvas.nodes.extend(added);
            }
            Action::NodeBreak => crate::nodes::break_at(&mut pd, &nodes),
            _ => {}
        }
        self.doc.shapes[si].kind = ShapeKind::Path(pd);
    }

    /// Construction lines: move the selection onto (or back off) the construction layer; with nothing
    /// selected, switch new drawing to (or from) the construction layer.
    pub fn toggle_construction(&mut self) {
        let c = crate::model::CONSTRUCTION_LAYER;
        if self.sel.is_empty() {
            match self.construction_prev.take() {
                Some(prev) => self.current_layer = prev,
                None => {
                    self.construction_prev = Some(if self.current_layer == c { 0 } else { self.current_layer });
                    self.current_layer = c;
                }
            }
            return;
        }
        self.checkpoint();
        let all_construction = self.sel.iter().all(|i| self.doc.shapes.get(*i).map(|s| s.layer == c).unwrap_or(false));
        let back = self.construction_prev.filter(|l| *l != c).unwrap_or(if self.current_layer == c { 0 } else { self.current_layer });
        for &i in &self.sel.clone() {
            if let Some(s) = self.doc.shapes.get_mut(i) {
                if all_construction {
                    let prev = s.extra_attrs.iter().find(|(k, _)| k == "BcPrevLayer").and_then(|(_, v)| v.parse().ok()).unwrap_or(back);
                    s.extra_attrs.retain(|(k, _)| k != "BcPrevLayer");
                    s.set_layer(prev);
                } else if s.layer != c {
                    s.extra_attrs.retain(|(k, _)| k != "BcPrevLayer");
                    s.extra_attrs.push(("BcPrevLayer".into(), s.layer.to_string()));
                    s.set_layer(c);
                }
            }
        }
        self.doc.sync_cuts();
        self.touch();
    }

    pub fn current_layer_for_vectors(&self) -> usize {
        if self.doc.cut(self.current_layer).map(|c| c.mode == CutMode::Image).unwrap_or(false) {
            0
        } else {
            self.current_layer
        }
    }

    /// Assign the selection to a layer (palette click), like LightBurn.
    pub fn assign_layer(&mut self, layer: usize) {
        self.current_layer = layer;
        if !self.sel.is_empty() {
            self.checkpoint();
            for &i in &self.sel.clone() {
                self.doc.shapes[i].set_layer(layer);
            }
            self.doc.sync_cuts();
        }
    }

    /// Open the dialog of the array a selected shape belongs to, filled in with how it was made.
    pub fn edit_array(&mut self) {
        let Some(ai) = self.sel.iter().find_map(|i| self.doc.shapes.get(*i).and_then(|s| crate::relations::array_of(&self.doc, s.id))) else { return };
        self.array_edit = Some(ai);
        match self.doc.arrays[ai].kind.clone() {
            crate::relations::ArrayKind::Grid { cols, rows, gap_x, gap_y } => {
                self.array = (cols, rows, gap_x, gap_y);
                self.win_array = true;
            }
            crate::relations::ArrayKind::Circular { count, span, rotate, center } => {
                self.circular = (count, span, rotate, center);
                self.win_circular = true;
            }
            crate::relations::ArrayKind::Path { opts, .. } => {
                self.path_copy = opts;
                self.curve_dlg.0 = false;
                self.win_curve = true;
            }
        }
    }

    /// Make (or remake, when editing) an array from `sources`; remembers it so it can be edited later.
    pub fn make_array(&mut self, kind: crate::relations::ArrayKind, sources: &[usize]) {
        use crate::relations::{ArrayKind, ArrayLink};
        self.checkpoint();
        let edit = self.array_edit.filter(|ai| *ai < self.doc.arrays.len());
        let (src_ids, mut idx): (Vec<u64>, Vec<usize>) = match edit {
            Some(ai) => {
                // remove the old copies, then start again from the same originals
                let old = self.doc.arrays[ai].clone();
                let mut gone: Vec<usize> = old.copies.iter().filter_map(|id| self.doc.shapes.iter().position(|s| s.id == *id)).collect();
                gone.sort_unstable_by(|a, b| b.cmp(a));
                for g in gone {
                    self.doc.shapes.remove(g);
                }
                let idx = old.sources.iter().filter_map(|id| self.doc.shapes.iter().position(|s| s.id == *id)).collect();
                (old.sources, idx)
            }
            None => (sources.iter().filter_map(|i| self.doc.shapes.get(*i).map(|s| s.id)).collect(), sources.to_vec()),
        };
        idx.retain(|i| *i < self.doc.shapes.len());
        let made: Vec<usize> = match &kind {
            ArrayKind::Grid { cols, rows, gap_x, gap_y } => ops::grid_array(&mut self.doc, &idx, *cols, *rows, *gap_x, *gap_y),
            ArrayKind::Circular { count, span, rotate, center } => crate::sketch::circular_array(&mut self.doc, &idx, *center, *count, *span, *rotate),
            ArrayKind::Path { curve, opts } => match self.doc.shapes.iter().position(|s| s.id == *curve) {
                Some(ci) => {
                    let mut with_curve = idx.clone();
                    with_curve.push(ci);
                    crate::sketch::path_pattern(&mut self.doc, &with_curve, ci, opts)
                }
                None => Vec::new(),
            },
        };
        let copies: Vec<u64> = made.iter().filter(|i| !idx.contains(i)).filter_map(|i| self.doc.shapes.get(*i).map(|s| s.id)).collect();
        let link = ArrayLink { kind, sources: src_ids, copies };
        match edit {
            Some(ai) => self.doc.arrays[ai] = link,
            None => self.doc.arrays.push(link),
        }
        let mut sel = idx;
        sel.extend(made.into_iter().filter(|i| !sel.contains(i)).collect::<Vec<_>>());
        self.sel = sel;
        self.array_edit = None;
        self.touch();
    }

    /// Pasted SVG (from a drawing program, a browser, or BurnCraft itself), centered on the mouse.
    pub fn paste_svg(&mut self, text: &str, now: f64) {
        let at = self.canvas.pointer_world.unwrap_or(p2(self.settings.device.width / 2.0, self.settings.device.height / 2.0));
        self.add_svg(text.as_bytes(), Some(at), tr("Pasted"), now);
    }

    /// Add an SVG's shapes: outlines on the layer nearest their color (curves kept), embedded pictures as
    /// images. Centered on `at`, or else where they sit on the SVG's page (the page's top-left at the bed's
    /// top-left), moved to the middle of the bed if that would leave them off it.
    pub fn add_svg(&mut self, data: &[u8], at: Option<P2>, what: &str, now: f64) {
        match crate::svg::import(data, self.settings.device.height) {
            Ok(imp) => self.add_imported(imp, at, &format!("{what} SVG"), now),
            Err(e) => self.error(e, now),
        }
    }

    /// Import page `page` of a PDF.
    pub fn import_pdf_page(&mut self, data: &[u8], page: usize, now: f64) {
        match crate::pdf::import(data, page, self.settings.device.height) {
            Ok(imp) => self.add_imported(imp, None, tr("Imported PDF"), now),
            Err(e) => self.error(e, now),
        }
    }

    /// Add what an importer read (SVG, DXF, PDF): outlines on the layer nearest their color (or the layer
    /// they name), pictures as images. Centered on `at`, or else where the drawing put them, moved to the
    /// middle of the bed if that would leave them off it.
    pub fn add_imported(&mut self, imp: crate::svg::Imported, at: Option<P2>, what: &str, now: f64) {
        let bed_h = self.settings.device.height;
        let mut shapes: Vec<Shape> = Vec::new();
        for (pd, rgb) in imp.paths {
            shapes.push(Shape::new(ShapeKind::Path(pd), Xform::IDENTITY, crate::svg::nearest_layer(rgb)));
        }
        for (pd, layer) in imp.on_layers {
            shapes.push(Shape::new(ShapeKind::Path(pd), Xform::IDENTITY, layer));
        }
        let image_layer = self.image_layer();
        let n_images = imp.images.len();
        for (bd, w, h, x) in imp.images {
            shapes.push(Shape::new(ShapeKind::Bitmap { w, h, data: bd, adjust: ImageAdjust::default() }, x, image_layer));
        }
        let b = shapes.iter().fold(BBox::EMPTY, |b, s| b.union(&s.bbox()));
        let bed = BBox { min: p2(0.0, 0.0), max: p2(self.settings.device.width, bed_h) };
        let target = at.or_else(|| (!bed.contains_box(&b)).then(|| bed.center()));
        if let Some(t) = target {
            let d = t - b.center();
            for s in &mut shapes {
                s.xform = Xform::translate(d.x, d.y).then_after(s.xform);
            }
        }
        self.checkpoint();
        let start = self.doc.shapes.len();
        let n = shapes.len();
        self.doc.shapes.extend(shapes);
        if n_images > 0 {
            self.doc.cut_mut(image_layer).mode = CutMode::Image;
        }
        self.doc.sync_cuts();
        self.sel = (start..self.doc.shapes.len()).collect();
        self.touch();
        let mut msg = tf!("{what}: {n} shape(s), on the layers nearest their colors", what = what, n = n);
        if imp.skipped_text > 0 {
            msg.push_str(&tf!(". {0} text item(s) left out: convert text to outlines in the program that made it first", 0 = imp.skipped_text));
        }
        for note in &imp.notes {
            let mut c = note.chars();
            let first: String = c.next().map(|f| f.to_uppercase().collect()).unwrap_or_default();
            msg.push_str(&format!(". {first}{}", c.as_str()));
        }
        self.toast(msg, now);
    }

    /// Files copied in the file manager and pasted: each is imported as if dropped on the window.
    pub fn import_paths(&mut self, paths: Vec<PathBuf>, now: f64) {
        for p in paths.into_iter().take(20) {
            match std::fs::read(&p) {
                Ok(bytes) => self.import_bytes(&p.to_string_lossy(), bytes, now),
                Err(e) => self.error(tf!("Couldn't read {0}: {e}", 0 = p.display(), e = e), now),
            }
        }
    }

    /// Copy as Picture: the selection as a picture on the clipboard (for documents and chats). BurnCraft
    /// remembers it, so pasting it back here gives the shapes, not a picture.
    pub fn copy_picture(&mut self, now: f64) {
        let shapes: Vec<Shape> = self.sel.iter().filter_map(|i| self.doc.shapes.get(*i)).cloned().collect();
        let b = shapes.iter().fold(BBox::EMPTY, |b, s| b.union(&s.bbox()));
        if b.is_empty() {
            return;
        }
        let frame = BBox { min: b.min - p2(1.0, 1.0), max: b.max + p2(1.0, 1.0) };
        // up to 300 DPI, at most 2000 pixels across
        let dpi = (2000.0 * 25.4 / frame.width().max(frame.height())).min(300.0);
        let fill = |l: usize| self.doc.cut(l).is_some_and(|c| matches!(c.mode, CutMode::Fill | CutMode::FillLine | CutMode::OffsetFill));
        match crate::raster::render(&shapes, frame, dpi, true, &fill) {
            Ok((w, h, rgba)) => {
                let fp = crate::raster::fingerprint(w as usize, h as usize, &rgba);
                if crate::platform::clipboard_set_image(w as usize, h as usize, rgba) {
                    self.clipboard = shapes;
                    self.clip_picture = Some(fp);
                    self.toast(tf!("Copied as a {w} × {h} picture", w = w, h = h), now);
                } else {
                    self.error(tr("The picture couldn't be put on the clipboard."), now);
                }
            }
            Err(e) => self.error(e, now),
        }
    }

    /// Save the export chosen in the Export window.
    pub fn export_now(&mut self, ctx: &egui::Context, now: f64) {
        let o = self.export_opts;
        if o.format == crate::export::Format::Gcode {
            self.run(Action::ExportGcode, ctx);
            return;
        }
        self.doc.sync_cuts();
        let shapes = crate::export::gather(&self.doc, &self.sel, &o);
        if shapes.is_empty() {
            self.error(if o.selection { tr("Nothing selected to export.") } else { tr("Nothing to export (only layers that don't burn? Tick \u{201c}Include layers that don't burn\u{201d}).") }, now);
            return;
        }
        let bed = BBox { min: p2(0.0, 0.0), max: p2(self.settings.device.width, self.settings.device.height) };
        let (bytes, note) = match crate::export::bytes(&self.doc, &shapes, bed, &o) {
            Ok(r) => r,
            Err(e) => {
                self.error(e, now);
                return;
            }
        };
        let stem = self.doc.title.clone().or_else(|| self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string())).unwrap_or_else(|| "design".into());
        let name = format!("{stem}.{}", o.format.ext());
        match self.save_file(&tf!("{0} file", 0 = o.format.label()), &[o.format.ext()], &name, &bytes) {
            Ok(_) => {
                self.win_export = false;
                let mut msg = tf!("Exported {0} shape(s) as {1}", 0 = shapes.len(), 1 = o.format.label());
                if let Some(n) = note {
                    msg.push_str(&format!(" ({n})"));
                }
                self.toast(msg, now);
            }
            Err(Some(e)) => self.error(tf!("Could not export: {e}", e = e), now),
            Err(None) => {}
        }
    }

    /// BurnCraft's clipboard as an SVG document (framed tightly around the shapes).
    fn clipboard_svg(&self) -> String {
        let frame = self.clipboard.iter().fold(BBox::EMPTY, |b, s| b.union(&s.bbox()));
        crate::svg::export(&self.clipboard, frame)
    }

    /// Pasted plain text becomes a Text shape at the mouse (LightBurn's "Paste Text").
    pub fn paste_text(&mut self, text: &str) {
        let text: String = text.trim().chars().take(2000).collect();
        let at = self.canvas.pointer_world.unwrap_or(p2(self.settings.device.width / 2.0, self.settings.device.height / 2.0));
        let layer = self.current_layer_for_vectors();
        self.add_shape(Shape::new(ShapeKind::Text { text, font: crate::fonts::DEFAULT_FONT.into(), height: 10.0, style: Default::default(), backup: None }, Xform::translate(at.x, at.y), layer));
        self.side_tab = SideTab::Properties;
    }

    /// Paste (or duplicate) shapes from BurnCraft's own clipboard.
    pub fn paste_shapes(&mut self, a: Action) {
        let sel = self.sel.clone();
        let src: Vec<Shape> = if a == Action::Duplicate { sel.iter().map(|i| self.doc.shapes[*i].clone()).collect() } else { self.clipboard.clone() };
        self.checkpoint();
        let start = self.doc.shapes.len();
        // Like LightBurn, Paste centers the copy on the mouse when it is over
        // the canvas, otherwise offsets it by 5 mm; Paste in Place keeps the position
        let shift = if a == Action::Paste {
            let b = src.iter().fold(crate::geom::BBox::EMPTY, |b, s| b.union(&s.bbox()));
            match self.canvas.pointer_world {
                Some(m) if !b.is_empty() => Some(m - b.center()),
                _ => Some(p2(PASTE_OFFSET, -PASTE_OFFSET)),
            }
        } else {
            None
        };
        for mut s in src {
            s.renew_ids();
            if let Some(d) = shift {
                s.xform = Xform::translate(d.x, d.y).then_after(s.xform);
            }
            self.doc.shapes.push(s);
        }
        self.doc.sync_cuts();
        self.sel = (start..self.doc.shapes.len()).collect();
        if self.canvas.pointer_world.is_none() && a == Action::Paste {
            self.clipboard.iter_mut().for_each(|s| s.xform = Xform::translate(PASTE_OFFSET, -PASTE_OFFSET).then_after(s.xform));
        }
    }

    pub fn add_shape(&mut self, s: Shape) {
        self.checkpoint();
        self.doc.shapes.push(s);
        self.doc.sync_cuts();
        self.sel = vec![self.doc.shapes.len() - 1];
        // drawn onto the end of another open line or curve: they become one path (closed if it closes)
        let last = self.doc.shapes.len() - 1;
        let joined = crate::join::join_new(&mut self.doc, last);
        if !joined.is_empty() {
            self.sel = joined;
        }
    }

    /// Add traced/derived outlines as one path on the trace layer.
    pub fn add_outlines(&mut self, lines: Vec<Vec<P2>>, delete_image_id: Option<u64>) {
        if lines.is_empty() {
            return;
        }
        self.checkpoint();
        let layer = self.trace.layer;
        self.doc.shapes.push(Shape::new(ShapeKind::Path(PathData::from_polylines(&lines)), Xform::IDENTITY, layer));
        let new_idx = self.doc.shapes.len() - 1;
        let new_id = self.doc.shapes[new_idx].id;
        if let Some(id) = delete_image_id {
            if let Some(i) = self.index_of_id(id) {
                self.doc.shapes.remove(i);
            }
        }
        self.doc.sync_cuts();
        self.sel = self.index_of_id(new_id).into_iter().collect();
    }
}

/// Copied files as some file managers put them on the clipboard as text: every line a `file://` address.
/// Anything else (ordinary text that mentions a file) gives nothing.
pub fn file_uris(text: &str) -> Vec<PathBuf> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    if lines.is_empty() || !lines.iter().all(|l| l.starts_with("file://")) {
        return Vec::new();
    }
    lines
        .iter()
        .filter_map(|l| {
            // file:///home/me/a%20b.svg → /home/me/a b.svg (and file://host/… is skipped)
            let rest = l.strip_prefix("file://")?;
            let path = rest.strip_prefix("localhost").unwrap_or(rest);
            if !path.starts_with('/') {
                return None;
            }
            let bytes = path.as_bytes();
            let mut out = Vec::with_capacity(bytes.len());
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'%' && i + 2 < bytes.len() {
                    // (read the two digits as bytes: slicing the text could land inside a character and crash)
                    if let Some(b) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                }
                out.push(bytes[i]);
                i += 1;
            }
            let s = String::from_utf8(out).ok()?;
            // Windows: file:///C:/dir/file
            let s = if s.len() > 3 && s.as_bytes()[2] == b':' { s[1..].to_string() } else { s };
            Some(PathBuf::from(s))
        })
        .collect()
}

/// Text that is an SVG document: longer than 10 characters, starts with '<', contains "<svg " and the SVG namespace.
pub fn is_svg_text(t: &str) -> bool {
    let t = t.trim();
    t.chars().count() > 10 && t.starts_with('<') && t.to_ascii_lowercase().contains("<svg ") && t.to_ascii_lowercase().contains("xmlns=\"http://www.w3.org/2000/svg\"")
}

/// Time format m:ss / h:mm:ss (hours only when there are any).
pub fn fmt_time(secs: f64) -> String {
    let total = secs.max(0.0) as i64;
    let mins = total / 60;
    let s = total - mins * 60;
    let h = mins / 60;
    let m = mins % 60;
    if h <= 0 {
        format!("{}:{:02}", m, s)
    } else {
        format!("{}:{:02}:{:02}", h, m, s)
    }
}

/// Put `c` in the saved color defaults, replacing that color's old one and keeping every other color's.
pub fn remember_default(defaults: &mut Vec<CutSetting>, c: &CutSetting) {
    defaults.retain(|d| d.index != c.index);
    defaults.push(c.clone());
    defaults.sort_by_key(|d| d.index);
}

/// Make `defaults` the starting settings for layers in new projects.
pub fn set_layer_defaults(defaults: &[CutSetting]) {
    *crate::model::LAYER_DEFAULTS.write().unwrap() = defaults.to_vec();
}

pub fn confirm_discard() -> bool {
    matches!(
        crate::platform::MessageDialog::new()
            .set_title(tr("Unsaved changes"))
            .set_description(tr("This project has changes that aren't saved. Discard them?"))
            .set_buttons(crate::platform::MessageButtons::YesNo)
            .show(),
        crate::platform::MessageDialogResult::Yes
    )
}

/// A small example project, used for the first look and for screenshots.
pub fn demo_document(dev: &gcode::Device) -> Document {
    let mut d = Document::default();
    let cx = dev.width / 2.0;
    let cy = dev.height / 2.0;
    // a coaster: rounded square cut line, engraved ring and text
    d.shapes.push(Shape::new(ShapeKind::Rect { w: 120.0, h: 120.0, cr: 14.0 }, Xform::translate(cx - 70.0, cy + 10.0), 2));
    d.shapes.push(Shape::new(ShapeKind::Ellipse { rx: 46.0, ry: 46.0 }, Xform::translate(cx - 70.0, cy + 10.0), 1));
    d.shapes.push(Shape::new(ShapeKind::Text { text: "BurnCraft".into(), font: String::new(), height: 12.0, style: Default::default(), backup: None }, Xform::translate(cx - 70.0, cy + 4.0), 0));
    let star: Vec<P2> = (0..=10)
        .map(|i| {
            let a = std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::PI / 5.0;
            let r = if i % 2 == 0 { 16.0 } else { 7.0 };
            p2(cx - 70.0 + r * a.cos(), cy + 40.0 + r * a.sin())
        })
        .collect();
    d.shapes.push(Shape::new(ShapeKind::Path(PathData::from_polylines(&[star])), Xform::IDENTITY, 0));
    d.shapes.push(Shape::new(ShapeKind::Polygon { n: 6, rx: 30.0, ry: 30.0 }, Xform::translate(cx + 80.0, cy + 50.0), 3));
    // a generated gradient "photo" for the Image layer
    let (w, h) = (160u32, 110u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f64 / w as f64;
            let fy = y as f64 / h as f64;
            let d0 = ((fx - 0.35).powi(2) + (fy - 0.45).powi(2)).sqrt();
            let hill = if fy > 0.55 + 0.15 * (fx * 9.0).sin() * 0.5 { 60.0 } else { 0.0 };
            let v = (255.0 * (0.25 + d0 * 1.1)).min(250.0) - hill;
            let v = v.clamp(0.0, 255.0) as u8;
            rgba.extend_from_slice(&[v, v, v, 255]);
        }
    }
    let mut png = Vec::new();
    let img = image::RgbaImage::from_raw(w, h, rgba.clone()).unwrap();
    let _ = img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
    let bd = BitmapData { encoded: Arc::new(png), width: w, height: h, rgba: Arc::new(rgba), source_file: String::new() };
    d.shapes.push(Shape::new(ShapeKind::Bitmap { w: 96.0, h: 66.0, data: bd, adjust: ImageAdjust { dither: Dither::Jarvis, ..Default::default() } }, Xform::translate(cx + 80.0, cy - 60.0), 4));
    d.sync_cuts();
    d.cut_mut(1).mode = CutMode::Fill;
    d.cut_mut(1).max_power = 35.0;
    d.cut_mut(1).speed = 250.0;
    d.cut_mut(2).max_power = 70.0;
    d.cut_mut(2).speed = 12.0;
    d.cut_mut(4).mode = CutMode::Image;
    d.cut_mut(4).speed = 200.0;
    d
}

/// A job on its way to a G-code laser, or what's known of one that was interrupted.
#[derive(Clone)]
pub struct Unfinished {
    /// The whole job.
    pub job: gcode::Job,
    /// What was sent: all of it, or the rest from move `first` on.
    pub gcode: String,
    pub first: usize,
    pub place: gcode::Placement,
    /// Lines the laser was sent.
    pub sent: usize,
    /// Once it was interrupted: how far it got (`part`).
    pub stopped_at: f64,
}

impl Unfinished {
    /// How far the job got (0 to 1). The laser had up to about 40 lines that it hadn't burned yet, so it's
    /// taken to be a little less: burning a few moves twice is better than a gap.
    fn part(&self) -> f64 {
        const NOT_BURNED: usize = 40;
        let at = self.first + gcode::move_at_line(&self.gcode, self.sent).saturating_sub(NOT_BURNED);
        at as f64 / self.job.moves.len().max(1) as f64
    }
}

/// Timing of the job that is burning: (estimated total, elapsed, remaining, fraction done).
/// G-code for a Z jog. Slow: there may be little room under the head.
fn z_lines(dz: f64, marlin: bool) -> Vec<String> {
    if marlin {
        vec!["G21".into(), "G91".into(), format!("G0 Z{dz:.3} F300"), "G90".into()]
    } else {
        vec![format!("$J=G91 G21 Z{dz:.3} F300")]
    }
}

pub fn job_timing(app: &App, now: f64) -> Option<(f64, f64, f64, f64)> {
    let start = app.job_started?;
    let (sent, total) = app.laser.progress;
    let elapsed = (now - start).max(0.0);
    let frac = if total > 0 { (sent as f64 / total as f64).clamp(0.0, 1.0) } else { 0.0 };
    // early on trust the estimate; once the job is under way, trust its real pace
    let by_pace = if frac > 0.0 { elapsed / frac - elapsed } else { f64::INFINITY };
    let by_estimate = (app.job_estimate - elapsed).max(0.0);
    let w = ((frac - 0.02) / 0.2).clamp(0.0, 1.0);
    let remaining = if by_pace.is_finite() { by_estimate * (1.0 - w) + by_pace * w } else { by_estimate };
    Some((app.job_estimate, elapsed, remaining.max(0.0), frac))
}

#[cfg(test)]
mod job_end_tests {
    use crate::laser::Event;

    fn burning() -> super::App {
        let mut app = super::App::new(crate::settings::Settings::default());
        app.laser.apply(Event::Connected("test".into()));
        app.job_started = Some(0.0);
        app.laser.apply(Event::Progress { sent: 10, total: 10 });
        app
    }

    #[test]
    fn a_job_ends_when_the_laser_is_idle_whatever_tab_is_open() {
        let mut app = burning();
        app.laser.state = "Run".into();
        app.watch_job(5.0);
        assert!(app.job_running() && app.job_started.is_some());
        app.laser.state = "Idle".into();
        app.watch_job(9.0);
        assert!(!app.job_running() && app.job_finished_after == Some(9.0));
    }

    #[test]
    fn an_interrupted_job_goes_on_where_it_stopped() {
        let mut app = burning();
        app.doc = super::demo_document(&app.settings.device);
        app.doc.shapes.retain(|s| !s.is_bitmap());
        let place = crate::gcode::Placement::absolute(&app.settings.device);
        let job = app.machine_job_at(&place);
        let n = job.gcode.lines().filter(|l| !l.starts_with(';')).count();
        app.started(super::Unfinished { gcode: job.gcode.clone(), job, first: 0, place, sent: 0, stopped_at: 0.0 }, 60.0, n, 0.0);
        app.laser.apply(Event::Progress { sent: n / 2, total: n });
        app.watch_job(5.0);
        app.laser.apply(Event::Progress { sent: 0, total: 0 });
        app.laser.apply(Event::Stopped { why: "error:20".into(), during: true });
        app.watch_job(6.0);
        let at = app.unfinished.as_ref().unwrap().stopped_at;
        assert!(at > 0.35 && at < 0.5, "{at}");
        app.show_unfinished();
        app.doc.shapes.clear();
        assert!(app.enabled(crate::actions::Action::StartHere));
        app.start_here(7.0);
        let b = app.burning.as_ref().unwrap();
        assert!(b.first > 0 && b.first as f64 <= at * b.job.moves.len() as f64 && !app.preview_on && app.unfinished.is_none());
        // stopped again: counted from the start of the whole job
        app.laser.apply(Event::Progress { sent: 200, total: n / 2 });
        app.watch_job(8.0);
        app.laser.apply(Event::Stopped { why: "ALARM:1".into(), during: true });
        app.watch_job(9.0);
        assert!(app.unfinished.as_ref().unwrap().stopped_at > at * 0.9);
    }

    #[test]
    fn an_alarm_during_the_last_moves_is_a_stopped_job() {
        let mut app = burning();
        // everything was sent, so for the link it's no longer in a job
        app.laser.apply(Event::Stopped { why: "ALARM:1".into(), during: false });
        app.watch_job(5.0);
        assert!(!app.job_running() && app.job_stopped.as_deref() == Some("ALARM:1") && app.job_finished_after.is_none());
        // the same alarm with nothing going on is only a message
        app.job_stopped = None;
        app.laser.apply(Event::Stopped { why: "ALARM:9".into(), during: false });
        app.watch_job(6.0);
        assert!(app.job_stopped.is_none() && !app.toasts.is_empty());
    }
}

#[cfg(test)]
mod paste_tests {
    #[test]
    fn svg_text_is_recognised_like_lightburn() {
        assert!(super::is_svg_text(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path d="M0 0 L10 0"/></svg>"#));
        assert!(!super::is_svg_text("<svg>"));
        assert!(!super::is_svg_text("just some words to paste"));
    }

    #[test]
    fn copied_files_as_text_are_recognised() {
        use std::path::PathBuf;
        assert_eq!(super::file_uris("file:///home/me/My%20Sign.svg\r\nfile:///home/me/b.dxf\n"), vec![PathBuf::from("/home/me/My Sign.svg"), PathBuf::from("/home/me/b.dxf")]);
        assert_eq!(super::file_uris("file:///C:/Users/me/a.pdf"), vec![PathBuf::from("C:/Users/me/a.pdf")]);
        // ordinary text that mentions a file isn't a file list
        assert!(super::file_uris("see file:///home/me/a.svg").is_empty());
        assert!(super::file_uris("file:///home/me/a.svg\nand some words").is_empty());
        assert!(super::file_uris("").is_empty());
        // another computer's files aren't fetched
        assert!(super::file_uris("file://server/share/a.svg").is_empty());
        // a % followed by a letter that takes several bytes doesn't crash
        assert_eq!(super::file_uris("file:///home/me/%aé.svg"), vec![PathBuf::from("/home/me/%aé.svg")]);
    }
}

#[cfg(test)]
mod origin_tests {
    use crate::gcode::Device;

    /// With the laser's zero in the center or a far corner, the on-the-bed check still uses the real bed:
    /// a jog that would leave it is refused, one that stays on it is sent.
    #[test]
    fn jogs_are_checked_on_the_real_bed_whatever_the_origin() {
        for origin in [[1, 1], [2, 2], [2, 0], [0, 0]] {
            let mut s = crate::settings::Settings::default();
            s.device = Device { width: 300.0, height: 200.0, origin, ..Device::default() };
            let mut app = super::App::new(s);
            app.laser.axes = app.gcode_axes();
            app.laser.connected = true;
            app.laser.homed = true;
            // the head reports where it is in the laser's own numbers: 250, 100 on the bed
            let reported = app.laser.axes.to_laser(crate::geom::p2(250.0, 100.0));
            app.laser.apply(crate::laser::Event::Status { state: "Idle".into(), x: reported.x, y: reported.y, z: 0.0, machine: true });
            assert_eq!(app.laser.pos, (250.0, 100.0), "{origin:?}");
            assert!(!app.send_gcode(vec!["$J=G91 G21 X100.000 Y0.000 F3000".into()], 0.0), "{origin:?}: 350 is off a 300 mm bed");
            assert!(app.send_gcode(vec!["$J=G91 G21 X-100.000 Y0.000 F3000".into()], 0.0), "{origin:?}");
            assert!(!app.send_gcode(vec!["$J=G91 G21 X0.000 Y-120.000 F3000".into()], 0.0), "{origin:?}: past the front");
        }
    }
}

#[cfg(test)]
mod color_default_tests {
    use crate::model::CutSetting;

    #[test]
    fn saving_one_color_keeps_the_others_and_reset_brings_it_back() {
        let mut defaults = Vec::new();
        let mut yellow = CutSetting::new(4);
        yellow.speed = 33.0;
        super::remember_default(&mut defaults, &yellow);
        let mut black = CutSetting::new(0);
        black.speed = 10.0;
        super::remember_default(&mut defaults, &black);
        black.speed = 12.0;
        super::remember_default(&mut defaults, &black);
        assert_eq!(defaults.iter().map(|d| (d.index, d.speed)).collect::<Vec<_>>(), vec![(0, 12.0), (4, 33.0)]);

        // a layer changed in a project goes back to its color's default (BurnCraft's own here: the saved
        // defaults are shared by every test, so they aren't changed), keeping its place in the burn order
        let mut app = super::App::new(crate::settings::Settings::default());
        let c = app.doc.cut_mut(4);
        let fresh = c.speed;
        c.speed = fresh + 50.0;
        c.priority = 7;
        app.reset_to_color_default(4, 0.0);
        let c = app.doc.cut(4).unwrap();
        assert_eq!((c.speed, c.priority), (fresh, 7));
    }
}

#[cfg(test)]
mod ruida_tests {
    use crate::actions::Action;
    use crate::gcode::{Controller, Device};

    fn app(ip: &str) -> super::App {
        let mut s = crate::settings::Settings::default();
        s.device = Device { controller: Controller::Ruida, ip: ip.into(), ..Device::default() };
        super::App::new(s)
    }

    /// Stop, Pause and Home need only the controller's address, not a serial connection.
    #[test]
    fn a_ruida_is_controlled_by_its_address() {
        for a in [Action::LaserStop, Action::LaserPause, Action::LaserHome] {
            assert!(!app(" ").enabled(a));
            assert!(app("192.0.2.1").enabled(a));
            // over USB the port counts, not an address left from before
            let mut usb = app("192.0.2.1");
            usb.settings.device.ruida_usb = true;
            assert!(!usb.enabled(a));
            usb.settings.device.port = "COM3".into();
            assert!(usb.enabled(a));
        }
    }

    /// Nothing is sent when nothing would burn, or when there's no address to send it to.
    #[test]
    fn an_empty_job_or_no_address_sends_nothing() {
        let ctx = egui::Context::default();
        for a in [Action::LaserStart, Action::LaserFrame] {
            let mut empty = app("192.0.2.1");
            empty.run(a, &ctx);
            assert!(empty.net_job.is_none());
            let mut nowhere = app("");
            nowhere.doc = super::demo_document(&nowhere.settings.device);
            nowhere.run(a, &ctx);
            assert!(nowhere.net_job.is_none() && nowhere.job.is_some());
        }
    }
}

#[cfg(test)]
mod untested_tests {
    use crate::actions::Action;
    use crate::gcode::Controller;

    #[test]
    fn untested_lasers_ask_once_before_the_first_job() {
        let ctx = egui::Context::default();
        let mut app = super::App::new(crate::settings::Settings::default());
        app.settings.device.controller = Controller::Ruida;
        app.settings.device.ip = "192.0.2.1".into();
        app.doc = super::demo_document(&app.settings.device);
        for a in [Action::LaserStart, Action::LaserFrame, Action::ExportGcode] {
            app.confirm_untested = None;
            app.run(a, &ctx);
            assert!(app.confirm_untested == Some(a) && app.net_job.is_none() && app.job.is_none());
        }
        // stopping never waits for an answer, and a tested laser isn't asked about
        assert!(!app.asks_first(Action::LaserStop) && !app.asks_first(Action::LaserPause));
        app.settings.untested_ok = vec!["ruida".into()];
        assert!(!app.asks_first(Action::LaserStart));
        app.settings.device.controller = Controller::Marlin;
        app.laser.connected = true;
        assert!(app.asks_first(Action::LaserStart), "each type asks for itself");
        app.settings.device.controller = Controller::Grbl;
        assert!(!app.asks_first(Action::LaserStart) && !app.asks_first(Action::ExportGcode));
    }

    #[test]
    fn the_r1_only_saves_files() {
        let mut app = super::App::new(crate::settings::Settings::default());
        app.settings.device.origin = [2, 2];
        app.import_lbdev(crate::r1::tests::lbdev().to_string().as_bytes(), 0.0);
        assert_eq!((app.settings.device.controller, app.settings.device.origin), (Controller::BambuR1, [0, 0]));
        app.doc = super::demo_document(&app.settings.device);
        assert!(app.enabled(Action::ExportGcode));
        for a in [Action::LaserStart, Action::LaserFrame, Action::LaserHome, Action::LaserPause, Action::LaserStop, Action::LaserConnect] {
            assert!(!app.enabled(a));
        }
        // a laser that's still connected can always be stopped
        app.laser.connected = true;
        assert!(app.enabled(Action::LaserStop) && app.enabled(Action::LaserConnect));
    }
}

#[cfg(test)]
mod marlin_app_tests {
    #[test]
    fn a_marlin_jog_is_checked_and_turned_like_any_other() {
        use crate::gcode::{check_moves_from, to_laser_lines, Axes, Controller, Device};
        let l: Vec<String> = ["G21", "G91", "G0 X10.000 Y0.000 F3000", "G90"].map(String::from).to_vec();
        assert!(check_moves_from(&l, 300.0, 200.0, true, Some((285.0, 10.0)), (0.0, 0.0)).is_ok());
        assert!(check_moves_from(&l, 300.0, 200.0, true, Some((295.0, 10.0)), (0.0, 0.0)).is_err());
        let d = Device { controller: Controller::Marlin, width: 300.0, height: 200.0, origin: [2, 2], ..Device::default() };
        assert_eq!(to_laser_lines(&l, &Axes::of(&d, false))[2], "G0 X-10 Y0 F3000");
        assert_eq!(super::z_lines(-0.1, false), ["$J=G91 G21 Z-0.100 F300"]);
        assert_eq!(to_laser_lines(&super::z_lines(-0.1, false), &Axes::of(&d, false)), ["$J=G91 G21 Z-0.100 F300"]);
        assert_eq!(super::z_lines(1.0, true), ["G21", "G91", "G0 Z1.000 F300", "G90"]);
    }

    #[test]
    fn clearing_the_origin_on_marlin_restores_the_position() {
        use crate::laser::Event;
        let mut s = crate::settings::Settings::default();
        s.device.controller = crate::gcode::Controller::Marlin;
        let mut app = super::App::new(s);
        app.laser.homed = true;
        app.laser.apply(Event::Status { state: "Idle".into(), x: 40.0, y: 30.0, z: 0.0, machine: false });
        app.set_origin_here(0.0);
        assert_eq!(app.laser.origin, Some((40.0, 30.0)));
        app.clear_origin(0.0);
        assert!(!app.laser.g92 && app.laser.origin == Some((0.0, 0.0)));
        // unknown position: it stays as it is, and says so
        app.laser.homed = false;
        app.set_origin_here(0.0);
        app.clear_origin(0.0);
        assert!(app.laser.g92);
    }
}
