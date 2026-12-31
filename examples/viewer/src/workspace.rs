//! Native workbench geometry, theme, pure workspace actions and the bounded
//! single-worker open coordinator. This module deliberately owns no renderer,
//! compiler, font discovery or file export implementation.

use crate::{
    edition::{Columns, WebScale},
    project::{LocalEditionOptions, LocalInputFormat},
};
use eframe::egui::Color32;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
};

pub const TOPBAR_HEIGHT: f32 = 48.;
pub const STATUS_HEIGHT: f32 = 32.;
pub const LEFT_WIDTH: f32 = 240.;
pub const RIGHT_WIDTH: f32 = 280.;
pub const PANEL_MARGIN: f32 = 16.;
pub const MIN_CANVAS_WIDTH: f32 = 560.;
pub const MIN_HIT: f32 = 32.;
pub const GRID: f32 = 4.;
pub const SPACING: f32 = 8.;
pub const FONT_CONTENT: f32 = 14.;
pub const FONT_CAPTION: f32 = 12.;
pub const FONT_HEADING: f32 = 16.;

pub const LIGHT_BACKGROUND: Color32 = Color32::from_rgb(0xFA, 0xF9, 0xF6);
pub const LIGHT_TEXT: Color32 = Color32::from_rgb(0x25, 0x26, 0x25);
pub const LIGHT_ACCENT: Color32 = Color32::from_rgb(0xB6, 0x3A, 0x22);
pub const DARK_BACKGROUND: Color32 = Color32::from_rgb(0x20, 0x22, 0x20);
pub const DARK_TEXT: Color32 = Color32::from_rgb(0xF2, 0xF0, 0xEA);
pub const DARK_ACCENT: Color32 = Color32::from_rgb(0xFF, 0x95, 0x7B);

pub const WIDE_MIN: f32 = 1200.;
pub const MEDIUM_MIN: f32 = 900.;
pub const COMPACT_MAX: f32 = 1320.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidthZone {
    Wide,
    Medium,
    Narrow,
}

impl WidthZone {
    pub fn from_width(width: f32) -> Self {
        if width >= WIDE_MIN {
            Self::Wide
        } else if width >= MEDIUM_MIN {
            Self::Medium
        } else {
            Self::Narrow
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Wide => "wide",
            Self::Medium => "medium",
            Self::Narrow => "narrow",
        }
    }

    pub fn defaults(self) -> (bool, bool) {
        match self {
            Self::Wide => (true, true),
            Self::Medium => (true, false),
            Self::Narrow => (false, false),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftTab {
    Contents,
    Search,
    Bookmarks,
}

impl LeftTab {
    pub const ALL: [Self; 3] = [Self::Contents, Self::Search, Self::Bookmarks];

    pub fn label(self) -> &'static str {
        match self {
            Self::Contents => "Contents",
            Self::Search => "Search",
            Self::Bookmarks => "Bookmarks",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub background: Color32,
    pub text: Color32,
    pub accent: Color32,
    pub panel: Color32,
    pub panel_raised: Color32,
    pub border: Color32,
    pub secondary: Color32,
    pub warning: Color32,
    pub danger: Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            background: DARK_BACKGROUND,
            text: DARK_TEXT,
            accent: DARK_ACCENT,
            panel: Color32::from_rgb(0x27, 0x2A, 0x27),
            panel_raised: Color32::from_rgb(0x2E, 0x31, 0x2D),
            border: Color32::from_rgb(0x49, 0x4D, 0x48),
            secondary: Color32::from_rgb(0xB8, 0xBC, 0xB4),
            warning: Color32::from_rgb(0xE8, 0xB9, 0x7C),
            danger: Color32::from_rgb(0xFF, 0x95, 0x7B),
        }
    } else {
        Palette {
            background: LIGHT_BACKGROUND,
            text: LIGHT_TEXT,
            accent: LIGHT_ACCENT,
            panel: Color32::from_rgb(0xF3, 0xF1, 0xEC),
            panel_raised: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            border: Color32::from_rgb(0xD8, 0xD4, 0xCC),
            secondary: Color32::from_rgb(0x6B, 0x6D, 0x68),
            warning: Color32::from_rgb(0x8A, 0x5A, 0x18),
            danger: Color32::from_rgb(0xA8, 0x2F, 0x1B),
        }
    }
}

pub fn resolve_palette(mode: ThemeMode, system_dark: bool) -> Palette {
    let dark = match mode {
        ThemeMode::System => system_dark,
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
    };
    palette(dark)
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub topbar: eframe::egui::Rect,
    pub body: eframe::egui::Rect,
    pub status: eframe::egui::Rect,
    pub left: Option<eframe::egui::Rect>,
    pub right: Option<eframe::egui::Rect>,
    pub canvas: Option<eframe::egui::Rect>,
    pub canvas_net: Option<eframe::egui::Rect>,
    pub detached: Option<Side>,
    pub compact: bool,
    pub zone: WidthZone,
}

impl Layout {
    pub fn panel_rect(&self, side: Side) -> Option<eframe::egui::Rect> {
        match side {
            Side::Left => self.left.or(self
                .detached
                .is_some_and(|s| s == Side::Left)
                .then_some(self.body)),
            Side::Right => self.right.or(self
                .detached
                .is_some_and(|s| s == Side::Right)
                .then_some(self.body)),
        }
    }

    pub fn active_panel_rect(&self) -> Option<eframe::egui::Rect> {
        self.detached
            .map(|side| self.panel_rect(side).expect("detached side has a rect"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentState {
    FirstOpen,
    Empty,
    Loading { target: String },
    Ready,
    Failed { error: String, previous: String },
    Stale { detail: String },
}

impl DocumentState {
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Loading { .. })
    }

    pub fn is_issue(&self) -> bool {
        matches!(self, Self::Failed { .. } | Self::Stale { .. } | Self::Empty)
    }

    pub fn summary(&self, current: &str, pages: usize) -> String {
        match self {
            Self::FirstOpen => {
                format!(
                    "First open: preparing {current}; Open and Targets become ready after the first page."
                )
            }
            Self::Empty => "No document loaded. Use Open or choose an available target.".into(),
            Self::Loading { target } => {
                format!("Loading {target}; the previous document stays available until replaced.")
            }
            Self::Ready => format!("Ready: {current} | {pages} page(s)"),
            Self::Failed { error, previous } => {
                format!(
                    "Open failed: {error} | keeping {previous}. Use Open to retry or choose a target."
                )
            }
            Self::Stale { detail } => {
                format!(
                    "Stale result discarded: {detail} | current document unchanged. Dismiss when ready."
                )
            }
        }
    }

    pub fn recovery(&self) -> &'static str {
        match self {
            Self::FirstOpen | Self::Loading { .. } => "Open can replace the pending request.",
            Self::Empty => "Use Open or Targets.",
            Self::Ready => "",
            Self::Failed { .. } => "Old page kept; retry in Open.",
            Self::Stale { .. } => "No old result replaced the book.",
        }
    }
}

#[derive(Clone, Debug)]
pub struct WorkspaceState {
    initialized: bool,
    pub zone: WidthZone,
    pub left_open: bool,
    pub right_open: bool,
    left_user: bool,
    right_user: bool,
    last_side: Option<Side>,
    pub theme: ThemeMode,
    pub left_tab: LeftTab,
    pub open_panel: bool,
    pub export_panel: bool,
    pub title_expanded: bool,
    pub more_open: bool,
}

impl Default for WorkspaceState {
    fn default() -> Self {
        Self {
            initialized: false,
            zone: WidthZone::Medium,
            left_open: true,
            right_open: false,
            left_user: false,
            right_user: false,
            last_side: None,
            theme: ThemeMode::System,
            left_tab: LeftTab::Contents,
            open_panel: false,
            export_panel: false,
            title_expanded: false,
            more_open: false,
        }
    }
}

impl WorkspaceState {
    fn sync(&mut self, width: f32) {
        let zone = WidthZone::from_width(width);
        if !self.initialized {
            let (left, right) = zone.defaults();
            self.left_open = left;
            self.right_open = right;
            self.zone = zone;
            self.initialized = true;
        } else if zone != self.zone {
            let (left, right) = zone.defaults();
            if !self.left_user {
                self.left_open = left;
            }
            if !self.right_user {
                self.right_open = right;
            }
            self.zone = zone;
        }
        if zone != WidthZone::Wide && self.left_open && self.right_open {
            let keep = self.last_side.unwrap_or(Side::Left);
            self.left_open = keep == Side::Left;
            self.right_open = keep == Side::Right;
        }
    }

    pub fn toggle_left(&mut self, width: f32) {
        self.sync(width);
        if self.left_open {
            self.left_open = false;
            self.left_user = true;
            if self.last_side == Some(Side::Left) {
                self.last_side = None;
            }
        } else {
            if self.zone != WidthZone::Wide {
                self.right_open = false;
            }
            self.left_open = true;
            self.left_user = true;
            self.last_side = Some(Side::Left);
        }
    }

    pub fn toggle_right(&mut self, width: f32) {
        self.sync(width);
        if self.right_open {
            self.right_open = false;
            self.right_user = true;
            if self.last_side == Some(Side::Right) {
                self.last_side = None;
            }
        } else {
            if self.zone != WidthZone::Wide {
                self.left_open = false;
            }
            self.right_open = true;
            self.right_user = true;
            self.last_side = Some(Side::Right);
        }
    }

    pub fn return_to_canvas(&mut self, width: f32) {
        if WidthZone::from_width(width) == WidthZone::Narrow {
            if self.left_open {
                self.left_open = false;
                self.left_user = true;
            }
            if self.right_open {
                self.right_open = false;
                self.right_user = true;
            }
        }
    }

    pub fn layout(&mut self, width: f32, height: f32) -> Layout {
        use eframe::egui::{Rect, pos2, vec2};
        let width = if width.is_finite() { width.max(1.) } else { 1. };
        let height = if height.is_finite() {
            height.max(1.)
        } else {
            1.
        };
        self.sync(width);
        let topbar = Rect::from_min_size(pos2(0., 0.), vec2(width, TOPBAR_HEIGHT.min(height)));
        let status_h = STATUS_HEIGHT.min((height - topbar.height()).max(0.));
        let status = Rect::from_min_max(pos2(0., height - status_h), pos2(width, height));
        let body = Rect::from_min_max(pos2(0., topbar.bottom()), pos2(width, status.top()));
        let compact = width < COMPACT_MAX;
        let mut left = None;
        let mut right = None;
        let mut canvas = None;
        let mut canvas_net = None;
        let mut detached = None;
        if WidthZone::from_width(width) == WidthZone::Narrow && (self.left_open || self.right_open)
        {
            detached = Some(if self.left_open {
                Side::Left
            } else {
                Side::Right
            });
        } else {
            if self.left_open {
                left = Some(Rect::from_min_max(
                    body.min,
                    pos2(LEFT_WIDTH.min(width), body.max.y),
                ));
            }
            if self.right_open {
                right = Some(Rect::from_min_max(
                    pos2((width - RIGHT_WIDTH).max(0.), body.min.y),
                    body.max,
                ));
            }
            let x0 = if left.is_some() {
                LEFT_WIDTH.min(width)
            } else {
                0.
            };
            let x1 = if right.is_some() {
                (width - RIGHT_WIDTH).max(x0)
            } else {
                width
            };
            let center = Rect::from_min_max(pos2(x0, body.min.y), pos2(x1, body.max.y));
            let margin = (PANEL_MARGIN / GRID).round() * GRID;
            let net = center.shrink2(vec2(
                margin.min(center.width() / 2.),
                margin.min(center.height() / 2.),
            ));
            if net.width() >= MIN_CANVAS_WIDTH && net.height() > 0. {
                canvas = Some(center);
                canvas_net = Some(net);
            } else if self.left_open || self.right_open {
                detached = Some(if self.left_open && self.right_open {
                    self.last_side.unwrap_or(Side::Left)
                } else if self.left_open {
                    Side::Left
                } else {
                    Side::Right
                });
                left = None;
                right = None;
            } else {
                canvas = Some(center);
                canvas_net = Some(net);
            }
        }
        Layout {
            width,
            height,
            topbar,
            body,
            status,
            left,
            right,
            canvas,
            canvas_net,
            detached,
            compact,
            zone: self.zone,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenTarget {
    Typst,
    Markdown,
    ChapterHtml,
    ChapterJson,
}

impl OpenTarget {
    pub fn label(self) -> &'static str {
        match self {
            Self::Typst => "Typst",
            Self::Markdown => "Markdown",
            Self::ChapterHtml => "Chapter HTML",
            Self::ChapterJson => "Chapter JSON",
        }
    }

    pub const ALL: [Self; 4] = [
        Self::Typst,
        Self::Markdown,
        Self::ChapterHtml,
        Self::ChapterJson,
    ];

    pub fn from_format(format: LocalInputFormat) -> Self {
        match format {
            LocalInputFormat::Markdown => Self::Markdown,
            LocalInputFormat::ChapterHtml => Self::ChapterHtml,
            LocalInputFormat::ChapterJson => Self::ChapterJson,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenForm {
    pub input: String,
    pub target: OpenTarget,
    pub font_dir: String,
    pub body_font: String,
    pub assets_dir: String,
    pub allow_content_newlines: bool,
}

impl Default for OpenForm {
    fn default() -> Self {
        Self {
            input: String::new(),
            target: OpenTarget::Typst,
            font_dir: String::new(),
            body_font: String::new(),
            assets_dir: String::new(),
            allow_content_newlines: false,
        }
    }
}

impl OpenForm {
    pub fn from_typst(path: &Path, font_dir: Option<&Path>) -> Self {
        Self {
            input: path.display().to_string(),
            target: OpenTarget::Typst,
            font_dir: font_dir
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            ..Self::default()
        }
    }

    pub fn from_options(options: &LocalEditionOptions) -> Self {
        Self {
            input: options.input.display().to_string(),
            target: OpenTarget::from_format(options.format),
            font_dir: options.font_dir.display().to_string(),
            body_font: options.body_font.clone(),
            assets_dir: options
                .assets_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            allow_content_newlines: options.allow_content_newlines,
        }
    }

    pub fn validate(&self) -> Result<OpenSpec, String> {
        let input = self.input.trim();
        if input.is_empty() {
            return Err("Enter a trusted input path.".into());
        }
        let path = PathBuf::from(input);
        match self.target {
            OpenTarget::Typst => {
                if !self.body_font.trim().is_empty()
                    || !self.assets_dir.trim().is_empty()
                    || self.allow_content_newlines
                {
                    return Err(
                        "Typst input only accepts an input path and an optional font directory."
                            .into(),
                    );
                }
                if path.extension().is_none_or(|ext| ext != "typ") {
                    return Err(
                        "Typst target requires a .typ input; choose the matching local format."
                            .into(),
                    );
                }
                let font_dir = self.font_dir.trim();
                Ok(OpenSpec::Typst {
                    path,
                    font_dir: (!font_dir.is_empty()).then(|| PathBuf::from(font_dir)),
                })
            }
            OpenTarget::Markdown | OpenTarget::ChapterHtml | OpenTarget::ChapterJson => {
                let font_dir = self.font_dir.trim();
                let body_font = self.body_font.trim();
                if font_dir.is_empty() || body_font.is_empty() {
                    return Err(
                        "Local inputs require both a font directory and a body font family.".into(),
                    );
                }
                let format = match self.target {
                    OpenTarget::Markdown => LocalInputFormat::Markdown,
                    OpenTarget::ChapterHtml => LocalInputFormat::ChapterHtml,
                    OpenTarget::ChapterJson => LocalInputFormat::ChapterJson,
                    OpenTarget::Typst => unreachable!(),
                };
                let assets_dir = self.assets_dir.trim();
                let options = LocalEditionOptions {
                    input: path,
                    format,
                    font_dir: PathBuf::from(font_dir),
                    body_font: body_font.to_string(),
                    assets_dir: (!assets_dir.is_empty()).then(|| PathBuf::from(assets_dir)),
                    allow_content_newlines: self.allow_content_newlines,
                };
                options.validate()?;
                Ok(OpenSpec::Local(options))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenSpec {
    Typst {
        path: PathBuf,
        font_dir: Option<PathBuf>,
    },
    Local(LocalEditionOptions),
}

impl OpenSpec {
    pub fn label(&self) -> String {
        match self {
            Self::Typst { path, .. } => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
            Self::Local(options) => options
                .input
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| options.input.display().to_string()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineRow {
    pub title: String,
    pub level: usize,
    pub page: Option<usize>,
}

pub fn ellipsize(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub fn parse_page_input(input: &str, pages: usize) -> Result<i64, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Enter a page number.".into());
    }
    let page: usize = trimmed
        .parse()
        .map_err(|_| format!("Enter a page number between 1 and {}.", pages.max(1)))?;
    if page == 0 || page > pages {
        return Err(format!("Page must be between 1 and {}.", pages.max(1)));
    }
    Ok(page as i64 - 1)
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceAction {
    OpenPanel,
    CloseOpenPanel,
    SubmitOpen,
    CancelOpen,
    DismissStatus,
    ToggleMore,
    SelectTarget(&'static str),
    PreviousPage,
    NextPage,
    CommitPage,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    FitWidth,
    FitPage,
    ToggleLeft,
    ToggleRight,
    ReturnToCanvas,
    SetTheme(ThemeMode),
    ToggleTitle,
    ToggleExport,
    CloseExport,
    ConfirmExport,
    ExportCopyPath,
    ExportOpenBrowser,
    LeftTab(LeftTab),
    OutlineJump(usize),
    SaveLocation,
    LoadLocation,
    ToggleDiagnostics,
    BridgeColumns(Columns),
    BridgeWeb(WebScale),
    LocalColumns(Columns),
    LocalWeb(WebScale),
    RelocateQuote,
    FocusSearch,
    CloseOverlays,
}

pub fn update_ime_state(active: &mut bool, events: &[eframe::egui::Event]) {
    #[allow(deprecated)]
    for event in events {
        if let eframe::egui::Event::Ime(ime) = event {
            match ime {
                eframe::egui::ImeEvent::Preedit { text, .. } => *active = !text.is_empty(),
                eframe::egui::ImeEvent::Commit(_) => *active = false,
                eframe::egui::ImeEvent::Enabled
                | eframe::egui::ImeEvent::Disabled
                | eframe::egui::ImeEvent::DeleteSurrounding { .. } => {}
            }
        }
    }
}

// One background worker owns at most one active open attempt and one
// replaceable queued request. Rapid submissions replace the queued closure;
// stale completions are dropped before a result becomes visible.
type JobFn<T> = Box<dyn FnOnce() -> Result<T, String> + Send + 'static>;

struct Job<T> {
    generation: u64,
    func: JobFn<T>,
}

struct WorkerState<T> {
    generation: u64,
    queued: Option<Job<T>>,
    active: Option<u64>,
    result: Option<Result<T, String>>,
    closed: bool,
    executed: u64,
    stale: u64,
}

struct Shared<T: Send + 'static> {
    state: Mutex<WorkerState<T>>,
    changed: Condvar,
}

pub struct OpenWorker<T: Send + 'static> {
    shared: Arc<Shared<T>>,
    thread: Option<JoinHandle<()>>,
    generation: u64,
}

impl<T: Send + 'static> Default for OpenWorker<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Send + 'static> OpenWorker<T> {
    pub fn new() -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(WorkerState {
                generation: 0,
                queued: None,
                active: None,
                result: None,
                closed: false,
                executed: 0,
                stale: 0,
            }),
            changed: Condvar::new(),
        });
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            loop {
                let job = {
                    let mut state = worker_shared.state.lock().unwrap();
                    loop {
                        if state.closed {
                            return;
                        }
                        if let Some(job) = state.queued.take() {
                            state.active = Some(job.generation);
                            break job;
                        }
                        state = worker_shared.changed.wait(state).unwrap();
                    }
                };
                let output = (job.func)();
                let mut state = worker_shared.state.lock().unwrap();
                state.active = None;
                state.executed = state.executed.saturating_add(1);
                if !state.closed && state.generation == job.generation {
                    state.result = Some(output);
                } else {
                    state.stale = state.stale.saturating_add(1);
                }
                drop(state);
                worker_shared.changed.notify_all();
            }
        });
        Self {
            shared,
            thread: Some(worker),
            generation: 0,
        }
    }

    pub fn submit<F>(&mut self, func: F) -> Result<u64, String>
    where
        F: FnOnce() -> Result<T, String> + Send + 'static,
    {
        let mut state = self.shared.state.lock().unwrap();
        if state.closed {
            return Err("open worker closed".into());
        }
        let generation = self
            .generation
            .checked_add(1)
            .ok_or("open request counter exhausted")?;
        self.generation = generation;
        state.generation = generation;
        state.result = None;
        state.queued = Some(Job {
            generation,
            func: Box::new(func),
        });
        drop(state);
        self.shared.changed.notify_all();
        Ok(generation)
    }

    pub fn poll(&mut self) -> Option<Result<T, String>> {
        let mut state = self.shared.state.lock().unwrap();
        if state.generation != self.generation {
            state.result = None;
            return None;
        }
        state.result.take()
    }

    pub fn is_pending(&self) -> bool {
        let state = self.shared.state.lock().unwrap();
        state.queued.is_some()
            || state.active.is_some()
            || (state.generation == self.generation && state.result.is_some())
    }

    pub fn cancel(&mut self) -> bool {
        let mut state = self.shared.state.lock().unwrap();
        let pending = state.queued.is_some() || state.active.is_some() || state.result.is_some();
        let Some(next) = self.generation.checked_add(1) else {
            return false;
        };
        self.generation = next;
        state.generation = next;
        state.queued = None;
        state.result = None;
        drop(state);
        self.shared.changed.notify_all();
        pending
    }

    pub fn stale_discarded(&self) -> u64 {
        self.shared.state.lock().unwrap().stale
    }

    #[cfg(test)]
    pub fn executed(&self) -> u64 {
        self.shared.state.lock().unwrap().executed
    }

    pub fn shutdown(&mut self) {
        {
            let mut state = self.shared.state.lock().unwrap();
            state.closed = true;
            state.queued = None;
            state.result = None;
            state.generation = self.generation.saturating_add(1);
        }
        self.shared.changed.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl<T: Send + 'static> Drop for OpenWorker<T> {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        time::{Duration, Instant},
    };

    #[test]
    fn layout_breakpoints_preserve_real_paper_width_and_height() {
        let mut state = WorkspaceState::default();
        let wide = state.layout(1440., 900.);
        assert!(wide.left.is_some() && wide.right.is_some());
        assert_eq!(wide.zone, WidthZone::Wide);
        let net = wide.canvas_net.unwrap();
        assert!(net.width() >= 880.);
        assert_eq!(net.width(), 1440. - 240. - 280. - 32.);
        assert!(net.height() >= 0.8 * wide.body.height());
        assert!(!wide.compact);

        let mut medium = WorkspaceState::default();
        let medium_layout = medium.layout(920., 820.);
        assert!(medium_layout.left.is_some());
        assert!(medium_layout.right.is_none());
        let net = medium_layout.canvas_net.unwrap();
        assert!(net.width() >= 640.);
        assert_eq!(net.width(), 920. - 240. - 32.);
        assert!(net.height() >= 0.8 * medium_layout.body.height());
        assert!(medium_layout.compact);

        let mut narrow = WorkspaceState::default();
        let narrow_layout = narrow.layout(690., 360.);
        assert!(narrow_layout.left.is_none() && narrow_layout.right.is_none());
        assert!(narrow_layout.canvas.is_some());
        assert_eq!(narrow_layout.zone, WidthZone::Narrow);
    }

    #[test]
    fn sixteen_workbench_geometry_cases_cover_themes_paper_columns_and_high_dpi() {
        use crate::viewport::Camera;
        let mut cases = 0;
        for (width, height, min_net) in [(1440., 900., 880.), (920., 820., 640.)] {
            for dark in [false, true] {
                for columns in Columns::ALL {
                    for dpr in [1., 2.] {
                        let mut state = WorkspaceState::default();
                        let layout = state.layout(width, height);
                        assert_eq!(layout.topbar.height(), TOPBAR_HEIGHT);
                        assert_eq!(layout.status.height(), STATUS_HEIGHT);
                        let net = layout.canvas_net.expect("paper canvas remains visible");
                        assert!(net.width() >= min_net);
                        assert_eq!(
                            net.width(),
                            if width >= WIDE_MIN {
                                width - LEFT_WIDTH - RIGHT_WIDTH - 2. * PANEL_MARGIN
                            } else {
                                width - LEFT_WIDTH - 2. * PANEL_MARGIN
                            }
                        );
                        assert!(net.height() >= 0.8 * height);
                        assert!(!columns.label().is_empty());
                        let palette = resolve_palette(
                            if dark {
                                ThemeMode::Dark
                            } else {
                                ThemeMode::Light
                            },
                            false,
                        );
                        assert_eq!(
                            palette.background,
                            if dark {
                                DARK_BACKGROUND
                            } else {
                                LIGHT_BACKGROUND
                            }
                        );
                        assert_eq!(
                            palette.accent,
                            if dark { DARK_ACCENT } else { LIGHT_ACCENT }
                        );
                        let camera = Camera {
                            zoom: 1.25,
                            offset: [0., 0.],
                        };
                        let (view, origin) = camera
                            .window([net.width() as f64, net.height() as f64], dpr)
                            .unwrap();
                        assert_eq!(origin, [0., 0.]);
                        let top_left = view.to_ui([0., 0.], origin);
                        let bottom_right = view.to_ui([420., 595.], origin);
                        assert!((bottom_right[0] - top_left[0] - 420. * 1.25).abs() <= 1. / dpr);
                        assert!((bottom_right[1] - top_left[1] - 595. * 1.25).abs() <= 1. / dpr);
                        let request = view.request((420., 595.), 32 * 1024 * 1024).unwrap();
                        let region = request.region.unwrap();
                        assert!(
                            f64::from(region.width) <= (f64::from(net.width()) * dpr).ceil() + 1.
                        );
                        assert!(
                            f64::from(region.height) <= (f64::from(net.height()) * dpr).ceil() + 1.
                        );
                        cases += 1;
                    }
                }
            }
        }
        assert_eq!(cases, 16);
        let mut small = WorkspaceState::default();
        let closed = small.layout(690., 360.);
        assert!(closed.left.is_none() && closed.right.is_none());
        assert!(closed.canvas_net.is_some());
        assert_eq!(small.zone, WidthZone::Narrow);
    }

    #[test]
    fn resizing_auto_reveals_defaults_and_one_open_panel_remains_independent() {
        let mut state = WorkspaceState::default();
        let medium = state.layout(920., 820.);
        assert!(state.left_open && !state.right_open);
        assert!(medium.canvas_net.is_some());
        let wide = state.layout(1440., 900.);
        assert!(state.left_open && state.right_open);
        assert!(wide.canvas_net.is_some());
        let narrow = state.layout(690., 360.);
        assert!(!state.left_open && !state.right_open);
        assert!(narrow.canvas_net.is_some());

        state.toggle_left(690.);
        let detached = state.layout(690., 360.);
        assert_eq!(detached.detached, Some(Side::Left));
        assert!(detached.canvas.is_none());
        assert_eq!(detached.active_panel_rect(), Some(detached.body));
        state.return_to_canvas(690.);
        assert!(!state.left_open && !state.right_open);
        assert!(state.layout(690., 360.).canvas_net.is_some());

        state.toggle_left(920.);
        state.toggle_right(920.);
        assert!(!state.left_open && state.right_open);
        state.toggle_left(920.);
        assert!(state.left_open && !state.right_open);
    }

    #[test]
    fn crowded_canvas_uses_independent_panel_and_returns() {
        let mut state = WorkspaceState::default();
        state.toggle_left(920.);
        state.toggle_left(920.);
        let layout = state.layout(700., 500.);
        // Below 900 with a retained explicit panel, the panel becomes a
        // returnable view rather than squeezing the active canvas.
        assert_eq!(layout.detached, Some(Side::Left));
        assert!(layout.canvas_net.is_none());
        state.return_to_canvas(700.);
        assert_eq!(state.layout(700., 500.).detached, None);
    }

    #[test]
    fn themes_use_the_exact_palette_contract() {
        assert_eq!(palette(false).background, Color32::from_rgb(250, 249, 246));
        assert_eq!(palette(false).text, Color32::from_rgb(37, 38, 37));
        assert_eq!(palette(false).accent, Color32::from_rgb(182, 58, 34));
        assert_eq!(palette(true).background, Color32::from_rgb(32, 34, 32));
        assert_eq!(palette(true).text, Color32::from_rgb(242, 240, 234));
        assert_eq!(palette(true).accent, Color32::from_rgb(255, 149, 123));
        assert_eq!(resolve_palette(ThemeMode::System, true), palette(true));
        assert_eq!(resolve_palette(ThemeMode::Light, true), palette(false));
        assert_eq!(ThemeMode::System.next(), ThemeMode::Light);
        assert_eq!(ThemeMode::Dark.next(), ThemeMode::System);
    }

    #[test]
    fn ellipsize_and_page_input_validate_visible_values() {
        assert_eq!(ellipsize("abcdef", 10), "abcdef");
        assert_eq!(ellipsize("abcdef", 4), "abc…");
        assert_eq!(ellipsize("abcdef", 0), "");
        assert_eq!(parse_page_input(" 3 ", 5).unwrap(), 2);
        assert!(parse_page_input("0", 5).is_err());
        assert!(parse_page_input("6", 5).is_err());
        assert!(parse_page_input("x", 5).is_err());
        assert!(parse_page_input("", 5).is_err());
    }

    #[test]
    fn open_form_uses_local_validation_and_preserves_supported_inputs() {
        let typst = OpenForm {
            input: "examples/chapter/chapter.typ".into(),
            target: OpenTarget::Typst,
            font_dir: "examples/chapter".into(),
            ..Default::default()
        };
        assert!(matches!(
            typst.validate().unwrap(),
            OpenSpec::Typst {
                font_dir: Some(_),
                ..
            }
        ));
        let bad_typst = OpenForm {
            input: "examples/chapter/chapter.typ".into(),
            target: OpenTarget::Typst,
            body_font: "InkFacet Chapter".into(),
            ..Default::default()
        };
        assert!(bad_typst.validate().is_err());

        let markdown = OpenForm {
            input: "examples/edition/chord-note.md".into(),
            target: OpenTarget::Markdown,
            font_dir: "examples/chapter".into(),
            body_font: "InkFacet Chapter".into(),
            ..Default::default()
        };
        assert!(matches!(markdown.validate().unwrap(), OpenSpec::Local(_)));
        let mut invalid = markdown.clone();
        invalid.assets_dir = "examples".into();
        assert!(invalid.validate().is_err());
        let mut newline = markdown.clone();
        newline.allow_content_newlines = true;
        assert!(newline.validate().is_err());

        let empty = OpenForm::default();
        assert!(empty.validate().unwrap_err().contains("input path"));
    }

    #[test]
    fn document_states_always_name_a_recovery_path() {
        for state in [
            DocumentState::FirstOpen,
            DocumentState::Empty,
            DocumentState::Loading {
                target: "S.json".into(),
            },
            DocumentState::Ready,
            DocumentState::Failed {
                error: "bad glyph".into(),
                previous: "S.json".into(),
            },
            DocumentState::Stale {
                detail: "older request".into(),
            },
        ] {
            let summary = state.summary("S.json", 3);
            assert!(!summary.is_empty());
            assert!(!summary.contains('\n'));
            if !matches!(state, DocumentState::Ready) {
                assert!(!state.recovery().is_empty());
            }
            if let DocumentState::Failed { previous, .. } = &state {
                assert!(summary.contains(previous) && summary.contains("Open"));
            }
            if matches!(state, DocumentState::Stale { .. }) {
                assert!(summary.contains("unchanged"));
            }
        }
    }

    #[test]
    fn ime_preedit_and_commit_update_shortcut_guard() {
        let mut active = false;
        update_ime_state(
            &mut active,
            &[eframe::egui::Event::Ime(eframe::egui::ImeEvent::Preedit {
                text: "野".into(),
                active_range_chars: None,
            })],
        );
        assert!(active);
        update_ime_state(
            &mut active,
            &[eframe::egui::Event::Ime(eframe::egui::ImeEvent::Commit(
                "野".into(),
            ))],
        );
        assert!(!active);
    }

    #[test]
    fn open_worker_is_bounded_replaces_queued_and_rejects_stale_results() {
        let mut worker = OpenWorker::<u64>::new();
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let entered = Arc::new(AtomicUsize::new(0));
        let active_first = active.clone();
        let peak_first = peak.clone();
        let entered_first = entered.clone();
        worker
            .submit(move || {
                let now = active_first.fetch_add(1, Ordering::SeqCst) + 1;
                peak_first.fetch_max(now, Ordering::SeqCst);
                entered_first.fetch_add(1, Ordering::SeqCst);
                let _ = started_tx.send(());
                let _ = release_rx.recv_timeout(Duration::from_secs(10));
                active_first.fetch_sub(1, Ordering::SeqCst);
                Ok(1)
            })
            .unwrap();
        started_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let active_second = active.clone();
        let peak_second = peak.clone();
        let entered_second = entered.clone();
        worker
            .submit(move || {
                let now = active_second.fetch_add(1, Ordering::SeqCst) + 1;
                peak_second.fetch_max(now, Ordering::SeqCst);
                entered_second.fetch_add(1, Ordering::SeqCst);
                active_second.fetch_sub(1, Ordering::SeqCst);
                Ok(2)
            })
            .unwrap();
        let entered_third = entered.clone();
        worker
            .submit(move || {
                entered_third.fetch_add(1, Ordering::SeqCst);
                Ok(3)
            })
            .unwrap();
        release_tx.send(()).unwrap();
        let start = Instant::now();
        let result = loop {
            if let Some(result) = worker.poll() {
                break result.unwrap();
            }
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(result, 3);
        assert_eq!(
            entered.load(Ordering::SeqCst),
            2,
            "queued request 2 was replaced"
        );
        assert_eq!(peak.load(Ordering::SeqCst), 1);
        assert_eq!(worker.executed(), 2);
        assert!(worker.stale_discarded() >= 1);
        assert!(!worker.is_pending());
    }

    #[test]
    fn open_worker_cancel_and_idle_never_deliver_or_rerun() {
        let mut worker = OpenWorker::<u64>::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_job = calls.clone();
        worker
            .submit(move || {
                calls_job.fetch_add(1, Ordering::SeqCst);
                Ok(7)
            })
            .unwrap();
        let start = Instant::now();
        let result = loop {
            if let Some(result) = worker.poll() {
                break result.unwrap();
            }
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(result, 7);
        for _ in 0..5 {
            assert!(worker.poll().is_none());
            assert!(!worker.is_pending());
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        worker
            .submit(move || {
                let _ = started_tx.send(());
                let _ = release_rx.recv_timeout(Duration::from_secs(10));
                Ok(99)
            })
            .unwrap();
        started_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(worker.cancel());
        release_tx.send(()).unwrap();
        let start = Instant::now();
        while worker.stale_discarded() == 0 {
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(20));
        assert!(worker.poll().is_none());
        assert!(!worker.cancel());
    }
}
