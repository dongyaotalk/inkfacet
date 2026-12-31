//! One native viewport. The UI owns no compiler, scene, session or retained raster.
use crate::{
    Measurement, VIEW_PIXELS, chapter,
    edition::{Columns, DEFAULT_QUOTE, EditionShowcase, ExportedHtml, WebScale},
    host::{Host, Key as HostKey, Project},
    location::{self, LocationError, LocationIdentity, ReadingLocation, ResolvedLocation},
    project::{LocalEdition, LocalEditionOptions, MemoryReport, PreparedLocalLayout},
    texture::{MAX_PIXELS, Texture},
    viewport::{Camera, Viewport},
    workspace::{
        DocumentState, FONT_CAPTION, FONT_CONTENT, FONT_HEADING, Layout as WorkbenchLayout,
        LeftTab, MIN_HIT, OpenForm, OpenSpec, OpenTarget, OpenWorker, OutlineRow, PANEL_MARGIN,
        Palette, SPACING, Side, ThemeMode, WidthZone, WorkspaceAction, WorkspaceState, ellipsize,
        palette, parse_page_input, resolve_palette, update_ime_state,
    },
};
use eframe::egui::{
    self, Align, Align2, Button, Color32, Context, CornerRadius, FontId, Id, Key, KeyboardShortcut,
    Layout, Modifiers, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui,
    UiBuilder, pos2, vec2,
};
use inkfacet_import_typst::{Options as TypstOptions, PageText, compile};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

fn two_line_label(text: &str, per_line: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= per_line {
        return text.to_string();
    }
    let first: String = chars[..per_line].iter().collect();
    let second: String = chars[per_line..].iter().collect();
    format!("{first}\n{second}")
}

const LESSON: &str = "从一段旧拱桥量出半径";
const CHORD: &str = "圆与弦";
const EDITION: &str = "Bridge editions";
const MARGIN: f64 = 16.;
const FIT_DEFAULT: f64 = 1.25;

type AnchorJump = (usize, (f32, f32));

pub enum OpenInput {
    Typst { project: Project, local: bool },
    Local(LocalEditionOptions),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FitMode {
    Free,
    Width,
    Page,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExportCapability {
    Bridge,
    LocalEdition,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ExportPanelStatus {
    ok: bool,
    message: String,
}

struct PreparedOpen {
    project: Project,
    local: Option<Project>,
    local_edition: Option<LocalEdition>,
    title: &'static str,
    document_title: String,
    message: String,
    warning: Option<String>,
}

fn prepare_open(spec: OpenSpec) -> Result<PreparedOpen, String> {
    match spec {
        OpenSpec::Typst { path, font_dir } => {
            let options = TypstOptions {
                font_dir: font_dir.clone(),
                ..Default::default()
            };
            let document = compile(&path, &options).map_err(|error| error.to_string())?;
            let project = Project::prepared_file(path.clone(), font_dir, Arc::new(document));
            let document_title = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Local Typst".into());
            let message = format!(
                "Opened Typst preview {document_title}; paper-only document and font rules unchanged"
            );
            Ok(PreparedOpen {
                project: project.clone(),
                local: Some(project),
                local_edition: None,
                title: "Local",
                document_title,
                message,
                warning: None,
            })
        }
        OpenSpec::Local(options) => {
            options.validate()?;
            let edition = LocalEdition::new(options)?;
            let pages = edition.pages();
            let format = edition.format().as_str();
            let columns = edition.columns().label();
            let web = edition.web_scale().label();
            let title = edition.title().to_string();
            let warning = edition.warning().map(str::to_string);
            let project = edition.project();
            let message = format!("Local {format} edition: {pages} pages, {columns}, Web {web}");
            Ok(PreparedOpen {
                project,
                local: None,
                local_edition: Some(edition),
                title: "Local",
                document_title: title,
                message,
                warning,
            })
        }
    }
}

fn queue_copy_path(ctx: &Context, export: &ExportedHtml) -> Result<(), String> {
    if !export.still_owned() {
        return Err("export file is missing, moved or replaced; export again".into());
    }
    ctx.copy_text(export.copy_text());
    Ok(())
}

fn local_page_texts(prepared: &PreparedLocalLayout) -> Result<Vec<PageText>, LocationError> {
    (1..=prepared.pages)
        .map(|physical| {
            prepared
                .document
                .page_text(physical)
                .map_err(|_| LocationError::Unavailable)
        })
        .collect()
}

// The pinned provider completes discovery synchronously at glyph lookup, blocking on
// its own initial background enumeration if necessary. No Viewer font queue or
// guessed readiness counter: inspect visible UI galleys *after* layout.
// These bounds apply only to our diagnostic work/storage, not the provider cache.
const UI_CHECKS_PER_FRAME: usize = 4096;
const UI_MISSING_PER_CATEGORY: usize = 64;

#[derive(Default)]
struct UiFontDiagnostics {
    // Remember observed failures for this window, even after scrolling away.
    // Neither the input strings nor OS font names/paths are retained.
    missing: BTreeMap<&'static str, BTreeSet<(egui::FontFamily, char)>>,
    capped: BTreeSet<&'static str>,
    remaining: usize,
    changed: bool,
}

fn paint_mark(ui: &Ui) -> usize {
    ui.ctx().graphics(|layers| {
        layers
            .get(ui.layer_id())
            .map_or(0, |list| list.next_idx().0)
    })
}

// This is a scalar-coverage diagnostic, not a cluster/shaping validator.
// Skip whitespace, controls and known non-standalone sequence components.
fn diagnostic_component(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF
        | 0xFE20..=0xFE2F | 0x200C..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F
        | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F)
}

fn visible_ui_chars(
    shape: &egui::Shape,
    clip: Rect,
    remaining: &mut usize,
    output: &mut Vec<(FontId, char)>,
) {
    if *remaining == 0 {
        return;
    }
    match shape {
        egui::Shape::Text(text)
            if clip.intersects(text.galley.rect.translate(text.pos.to_vec2())) =>
        {
            // The LayoutJob contains the actual per-section FontId. A clipped
            // label may contain a longer string than its visible portion; this
            // checks the shown control, not offscreen outline entries or paper.
            for section in &text.galley.job.sections {
                let mut previous_join = false;
                let range = section.byte_range.start.0..section.byte_range.end.0;
                let Some(value) = text.galley.job.text.get(range) else {
                    continue;
                };
                let mut chars = value.chars().peekable();
                while *remaining > 0 {
                    let Some(c) = chars.next() else {
                        break;
                    };
                    *remaining -= 1;
                    let next_component =
                        chars.peek().is_some_and(|&next| diagnostic_component(next));
                    if !c.is_control()
                        && !c.is_whitespace()
                        && !diagnostic_component(c)
                        && !previous_join
                        && !next_component
                    {
                        output.push((section.format.font_id.clone(), c));
                    }
                    previous_join = matches!(c, '\u{200c}' | '\u{200d}');
                }
            }
        }
        egui::Shape::Vec(shapes) => {
            for shape in shapes {
                visible_ui_chars(shape, clip, remaining, output);
                if *remaining == 0 {
                    break;
                }
            }
        }
        _ => {}
    }
}

impl UiFontDiagnostics {
    fn begin(&mut self) {
        self.remaining = UI_CHECKS_PER_FRAME;
        self.changed = false;
    }

    fn observe(&mut self, ui: &Ui, start: usize, category: &'static str) {
        if self.remaining == 0 {
            return;
        }
        let mut candidates = Vec::new();
        ui.ctx().graphics(|layers| {
            if let Some(list) = layers.get(ui.layer_id()) {
                for clipped in list.all_entries().skip(start) {
                    let clip = clipped.clip_rect.intersect(ui.clip_rect());
                    if clip.is_positive() {
                        visible_ui_chars(
                            &clipped.shape,
                            clip,
                            &mut self.remaining,
                            &mut candidates,
                        );
                    }
                    if self.remaining == 0 {
                        break;
                    }
                }
            }
        });
        // Coverage is family/character based in epaint and cached by upstream.
        // Use the real FontId, rather than assume a single custom face/size.
        let mut seen = BTreeSet::new();
        let misses = ui.fonts_mut(|fonts| {
            candidates
                .into_iter()
                .filter_map(|(id, c)| {
                    (seen.insert((id.family.clone(), c)) && !fonts.has_glyph(&id, c))
                        .then_some((id.family, c))
                })
                .collect::<Vec<_>>()
        });
        for (family, c) in misses {
            let entries = self.missing.entry(category).or_default();
            if entries.contains(&(family.clone(), c)) {
                continue;
            }
            if entries.len() == UI_MISSING_PER_CATEGORY {
                self.changed |= self.capped.insert(category);
                continue;
            }
            // Emit only the unsupported scalar/category, not its source text or
            // the font path. The ASCII notice remains legible without CJK.
            eprintln!("UI missing U+{:04X} ({category})", c as u32);
            entries.insert((family, c));
            self.changed = true;
        }
    }

    fn summary(&self) -> Option<String> {
        self.missing.iter().find_map(|(category, entries)| entries.iter().next().map(|(_, c)| {
            format!("UI missing U+{:04X} ({category}). Install an authorized system font and reopen Viewer. Document text is unchanged.", *c as u32)
        }))
    }

    fn details(&self) -> String {
        self.missing
            .iter()
            .flat_map(|(category, entries)| {
                entries.iter().map(move |(family, c)| {
                    let family = match family {
                        egui::FontFamily::Proportional => "proportional",
                        egui::FontFamily::Monospace => "monospace",
                        egui::FontFamily::Name(_) => "named family",
                    };
                    format!("UI missing U+{:04X} ({category}, {family})", *c as u32)
                })
            })
            .chain(
                self.capped
                    .iter()
                    .map(|category| format!("More missing glyphs ({category}); report capped.")),
            )
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn configure(ctx: &Context) {
    // eframe installs its native system font provider before this callback.
    // Keep its default definitions; document fixture fonts belong to Typst only.
    ctx.set_theme(egui::ThemePreference::System);
    ctx.options_mut(|o| {
        o.zoom_with_keyboard = false;
        // At most one page image submission per native repaint.
        o.max_passes = 1.try_into().unwrap();
    });
    ctx.global_style_mut(|s| {
        s.spacing.button_padding = vec2(8., 4.);
        s.spacing.item_spacing = vec2(SPACING, SPACING);
        s.spacing.interact_size = vec2(MIN_HIT, MIN_HIT);
        s.text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(FONT_CONTENT));
        s.text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(FONT_CONTENT));
        s.text_styles
            .insert(egui::TextStyle::Small, FontId::proportional(FONT_CAPTION));
        s.text_styles
            .insert(egui::TextStyle::Heading, FontId::proportional(FONT_HEADING));
    });
    apply_palette_visuals(ctx, &palette(false), false);
}

fn apply_palette_visuals(ctx: &Context, p: &Palette, dark: bool) {
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.override_text_color = Some(p.text);
    v.panel_fill = p.background;
    v.window_fill = p.panel_raised;
    v.window_stroke = Stroke::new(1., p.border);
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1., p.background);
    v.widgets.noninteractive.bg_fill = p.background;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1., p.text);
    v.widgets.inactive.bg_fill = p.panel_raised;
    v.widgets.inactive.weak_bg_fill = p.panel_raised;
    v.widgets.inactive.bg_stroke = Stroke::new(1., p.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1., p.text);
    v.widgets.hovered.bg_fill = p.panel_raised;
    v.widgets.hovered.weak_bg_fill = p.panel_raised;
    v.widgets.hovered.bg_stroke = Stroke::new(1., p.accent);
    v.widgets.hovered.fg_stroke = Stroke::new(1., p.text);
    v.widgets.active.bg_fill = p.panel;
    v.widgets.active.weak_bg_fill = p.panel;
    v.widgets.active.bg_stroke = Stroke::new(1., p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1., p.text);
    v.extreme_bg_color = p.panel;
    v.faint_bg_color = p.panel;
    ctx.set_visuals(v);
}

fn draw_focus_ring(ui: &Ui, response: &egui::Response, palette: &Palette) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(2.),
            CornerRadius::same(2),
            Stroke::new(2., palette.accent),
            StrokeKind::Outside,
        );
    }
}

fn styled_button<'a>(
    label: &'a str,
    palette: &Palette,
    filled: bool,
    width: Option<f32>,
    wrap: bool,
) -> Button<'a> {
    let text_color = if filled {
        palette.background
    } else {
        palette.text
    };
    let stroke = Stroke::new(
        1.,
        if filled {
            palette.accent
        } else {
            palette.border
        },
    );
    let mut button = Button::new(RichText::new(label).size(FONT_CONTENT).color(text_color))
        .fill(if filled {
            palette.accent
        } else {
            palette.panel_raised
        })
        .stroke(stroke)
        .min_size(vec2(width.unwrap_or(MIN_HIT).max(MIN_HIT), MIN_HIT));
    if wrap {
        button = button.wrap();
    }
    button
}

fn workbench_button(ui: &mut Ui, label: &str, palette: &Palette, filled: bool) -> egui::Response {
    let response = ui.add(styled_button(label, palette, filled, None, false));
    draw_focus_ring(ui, &response, palette);
    response
}

fn workbench_button_sized(
    ui: &mut Ui,
    label: &str,
    width: f32,
    palette: &Palette,
    filled: bool,
) -> egui::Response {
    let response = ui.add(styled_button(label, palette, filled, Some(width), false));
    draw_focus_ring(ui, &response, palette);
    response
}

fn workbench_button_enabled(
    ui: &mut Ui,
    label: &str,
    palette: &Palette,
    filled: bool,
    enabled: bool,
) -> egui::Response {
    let response = ui.add_enabled(enabled, styled_button(label, palette, filled, None, false));
    draw_focus_ring(ui, &response, palette);
    response
}

fn child_area<R>(ui: &mut Ui, rect: Rect, layout: Layout, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        add(ui)
    })
    .inner
}

fn workbench_button_enabled_sized(
    ui: &mut Ui,
    label: &str,
    width: f32,
    palette: &Palette,
    filled: bool,
    enabled: bool,
) -> egui::Response {
    let response = ui.add_enabled(
        enabled,
        styled_button(label, palette, filled, Some(width), false),
    );
    draw_focus_ring(ui, &response, palette);
    response
}

fn caption_label(text: &str, palette: &Palette, wrap: bool) -> egui::Label {
    let label = egui::Label::new(
        RichText::new(text)
            .size(FONT_CAPTION)
            .color(palette.secondary),
    );
    if wrap { label.wrap() } else { label }
}

pub fn open(input: OpenInput, timing: bool) -> Result<(), String> {
    let launch = Instant::now();
    let (project, local, local_edition, window_title) = match input {
        OpenInput::Typst { project, local } => (project, local, None, "InkFacet".to_string()),
        OpenInput::Local(options) => {
            let edition = LocalEdition::new(options)?;
            let title = edition.title().to_string();
            let project = edition.project();
            (project, false, Some(edition), title)
        }
    };
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        system_font_fallback: true,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([920., 820.])
            .with_min_inner_size([690., 360.]),
        centered: true,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        &window_title,
        options,
        Box::new(move |cc| {
            if cc.gl.is_none() {
                return Err("Glow context unavailable".into());
            }
            configure(&cc.egui_ctx);
            Ok(Box::new(Reader::from_parts(
                &cc.egui_ctx,
                project,
                local,
                timing,
                launch,
                local_edition,
            )))
        }),
    )
    .map_err(|e| e.to_string())
}

struct Reader {
    host: Host,
    project: Project,
    local: Option<Project>,
    title: &'static str,
    index: i64,
    pages: usize,
    size: Option<(f32, f32)>,
    camera: Camera,
    canvas_extent: Option<[f64; 2]>,
    fit: FitMode,
    center: bool,
    requested: Option<Viewport>,
    pending: Option<HostKey>,
    texture: Texture,
    text: crate::interaction::Interaction,
    error: Option<String>,
    diagnostics: bool,
    detail: String,
    edition: Option<EditionShowcase>,
    local_edition: Option<LocalEdition>,
    local_export_path: String,
    local_error: Option<String>,
    tile_retained: u64,
    document_title: String,
    ui_fonts: UiFontDiagnostics,
    export_path: String,
    bridge_location_path: String,
    local_location_path: String,
    reading_location: Option<ReadingLocation>,
    resolved_location: Option<ResolvedLocation>,
    location_error: Option<String>,
    location_message: String,
    ui_message: String,
    launch: Instant,
    measure: Option<Measurement>,
    workspace: WorkspaceState,
    applied_theme: Option<ThemeMode>,
    applied_dark: Option<bool>,
    document_state: DocumentState,
    open_form: OpenForm,
    open_worker: OpenWorker<PreparedOpen>,
    open_pending_label: Option<String>,
    open_error: Option<String>,
    open_focus_pending: bool,
    export_panel_status: Option<ExportPanelStatus>,
    page_input: String,
    page_input_dirty: bool,
    outline_active: Option<usize>,
    outline_focus: Option<usize>,
    scroll_outline_to: Option<usize>,
    ime_composing: bool,
    focus_return: Option<Id>,
}

impl Reader {
    #[cfg(test)]
    fn new(ctx: &Context, project: Project, local: bool, timing: bool, launch: Instant) -> Self {
        Self::from_parts(ctx, project, local, timing, launch, None)
    }

    fn from_parts(
        ctx: &Context,
        project: Project,
        local: bool,
        timing: bool,
        launch: Instant,
        local_edition: Option<LocalEdition>,
    ) -> Self {
        let repaint = ctx.clone();
        let title = if local_edition.is_some() || local {
            "Local"
        } else {
            LESSON
        };
        let document_title = local_edition
            .as_ref()
            .map_or_else(|| title.to_string(), |edition| edition.title().to_string());
        let ui_message = local_edition
            .as_ref()
            .map(|edition| {
                format!(
                    "Local {} edition: {} pages, {}, Web {}",
                    edition.format().as_str(),
                    edition.pages(),
                    edition.columns().label(),
                    edition.web_scale().label()
                )
            })
            .unwrap_or_default();
        let open_form = local_edition.as_ref().map_or_else(
            || OpenForm::from_typst(project.path(), project.font_dir().as_deref()),
            |edition| OpenForm::from_options(&edition.options()),
        );
        Self {
            host: Host::with_wake(move || repaint.request_repaint()),
            local: (local && local_edition.is_none()).then(|| project.clone()),
            project,
            title,
            index: if timing { 3 } else { 0 },
            pages: 0,
            size: None,
            camera: Camera {
                zoom: FIT_DEFAULT,
                offset: [0.; 2],
            },
            canvas_extent: None,
            fit: FitMode::Free,
            center: true,
            requested: None,
            pending: None,
            texture: Texture::default(),
            text: Default::default(),
            error: None,
            diagnostics: false,
            detail: String::new(),
            edition: None,
            local_edition,
            local_export_path: "target/local-edition.html".to_string(),
            local_error: None,
            tile_retained: 0,
            document_title,
            ui_fonts: UiFontDiagnostics::default(),
            export_path: "target/bridge-edition.html".to_string(),
            bridge_location_path: "target/bridge-location.json".to_string(),
            local_location_path: "target/local-location.json".to_string(),
            reading_location: None,
            resolved_location: None,
            location_error: None,
            location_message: String::new(),
            ui_message,
            launch,
            measure: timing.then(Measurement::default),
            workspace: WorkspaceState::default(),
            applied_theme: None,
            applied_dark: None,
            document_state: DocumentState::FirstOpen,
            open_form,
            open_worker: OpenWorker::new(),
            open_pending_label: None,
            open_error: None,
            open_focus_pending: false,
            export_panel_status: None,
            page_input: if timing { "4".into() } else { "1".into() },
            page_input_dirty: false,
            outline_active: None,
            outline_focus: None,
            scroll_outline_to: None,
            ime_composing: false,
            focus_return: None,
        }
    }

    fn page(&mut self, index: i64) {
        self.host.invalidate();
        self.text.leave();
        self.pending = None;
        self.requested = None;
        self.texture.handle = None;
        self.tile_retained = 0;
        self.detail.clear();
        self.error = None;
        self.index = index;
        self.size = None;
        self.center = true;
        self.camera.offset = [0.; 2];
        self.canvas_extent = None;
        self.page_input = (index + 1).to_string();
        self.page_input_dirty = false;
        self.outline_active = None;
        self.outline_focus = None;
        self.scroll_outline_to = None;
    }

    fn clear_reading_location(&mut self) {
        self.reading_location = None;
        self.resolved_location = None;
        self.location_error = None;
        self.location_message.clear();
    }

    fn current_title(&self) -> String {
        if self.document_title.is_empty() {
            self.title.to_string()
        } else {
            self.document_title.clone()
        }
    }

    fn sync_page_input(&mut self) {
        if !self.page_input_dirty {
            self.page_input = (self.index + 1).to_string();
        }
    }

    fn cancel_pending_open(&mut self, detail: Option<&str>) {
        let had_pending = self.open_worker.cancel();
        self.open_pending_label = None;
        if had_pending && let Some(detail) = detail {
            self.document_state = DocumentState::Stale {
                detail: detail.to_string(),
            };
        }
    }

    fn poll_open(&mut self, ctx: &Context) {
        if let Some(result) = self.open_worker.poll() {
            self.open_pending_label = None;
            match result {
                Ok(prepared) => self.install_prepared(prepared),
                Err(error) => {
                    let previous = self.current_title();
                    self.document_state = DocumentState::Failed {
                        error: error.clone(),
                        previous: previous.clone(),
                    };
                    self.ui_message = format!("Open failed: {error}; kept {previous}");
                }
            }
        }
        if self.open_worker.is_pending() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }

    fn install_prepared(&mut self, prepared: PreparedOpen) {
        self.cancel_pending_open(None);
        self.clear_reading_location();
        if let Some(edition) = self.edition.as_mut() {
            edition.deactivate();
            edition.clear_export();
        }
        self.project = prepared.project;
        self.local = prepared.local;
        self.local_edition = prepared.local_edition;
        self.title = prepared.title;
        self.document_title = prepared.document_title;
        self.index = 0;
        self.pages = 0;
        self.size = None;
        self.camera.zoom = FIT_DEFAULT;
        self.camera.offset = [0.; 2];
        self.fit = FitMode::Free;
        self.center = true;
        self.requested = None;
        self.pending = None;
        self.texture.handle = None;
        self.tile_retained = 0;
        self.detail.clear();
        self.error = None;
        self.local_error = None;
        self.location_error = None;
        self.location_message.clear();
        self.outline_active = None;
        self.outline_focus = None;
        self.scroll_outline_to = None;
        self.export_panel_status = Some(ExportPanelStatus {
            ok: false,
            message: "Export cleared: document changed; choose a new path and export again.".into(),
        });
        self.open_error = None;
        self.text = Default::default();
        self.ui_message = prepared
            .warning
            .map_or(prepared.message.clone(), |warning| {
                format!("{}; warning: {warning}", prepared.message)
            });
        self.document_state = DocumentState::Loading {
            target: self.current_title(),
        };
        self.page(0);
        self.document_state = DocumentState::Loading {
            target: self.current_title(),
        };
    }

    fn submit_open(&mut self) {
        let spec = match self.open_form.validate() {
            Ok(spec) => spec,
            Err(error) => {
                self.open_error = Some(error);
                return;
            }
        };
        let label = spec.label();
        self.open_error = None;
        self.cancel_pending_open(None);
        match self.open_worker.submit(move || prepare_open(spec)) {
            Ok(_) => {
                self.open_pending_label = Some(label.clone());
                self.ui_message = format!("Opening {label}; previous document remains available");
                self.document_state = DocumentState::Loading { target: label };
            }
            Err(error) => {
                self.open_error = Some(error);
            }
        }
    }

    fn select(&mut self, name: &'static str) {
        self.cancel_pending_open(None);
        self.clear_reading_location();
        self.export_panel_status = None;
        self.open_error = None;
        if self.title == EDITION
            && name != EDITION
            && let Some(edition) = self.edition.as_mut()
        {
            edition.deactivate();
            edition.clear_export();
        }
        if self.title == "Local" && name != "Local" {
            if let Some(edition) = self.local_edition.as_mut() {
                edition.clear_export();
            }
            self.local_error = None;
        }
        if name == "Local" && self.local_edition.is_some() {
            self.select_local_edition();
            return;
        }
        if name == EDITION {
            self.select_edition();
            return;
        }
        self.project = match name {
            LESSON => Project::new(chapter().join("chapter.typ"), Some(chapter())),
            CHORD => Project::new(chapter().join("../chord.typ"), None),
            _ => {
                let p = self.local.as_mut().unwrap();
                p.revision = p.revision.saturating_add(1);
                p.clone()
            }
        };
        self.text = Default::default();
        self.title = name;
        self.pages = 0;
        self.camera.zoom = FIT_DEFAULT;
        self.fit = FitMode::Free;
        self.outline_active = None;
        self.outline_focus = None;
        self.scroll_outline_to = None;
        self.ui_message.clear();
        self.document_title = name.to_string();
        self.page(0);
        self.document_state = DocumentState::Loading {
            target: self.current_title(),
        };
    }

    fn select_local_edition(&mut self) {
        let Some(local) = self.local_edition.as_ref() else {
            return;
        };
        let project = local.project();
        let title = local.title().to_string();
        let message = format!(
            "Local {} edition: {} pages, {}, Web {}",
            local.format().as_str(),
            local.pages(),
            local.columns().label(),
            local.web_scale().label()
        );
        let warning = local.warning().map(str::to_string);
        self.project = project;
        self.text.reset_for_new_edition();
        self.title = "Local";
        self.document_title = title;
        self.pages = 0;
        self.camera.zoom = FIT_DEFAULT;
        self.fit = FitMode::Free;
        self.outline_active = None;
        self.outline_focus = None;
        self.scroll_outline_to = None;
        self.local_error = None;
        self.ui_message = warning.map_or(message.clone(), |warning| {
            format!("{message}; warning: {warning}")
        });
        self.page(0);
        self.document_state = DocumentState::Loading {
            target: self.current_title(),
        };
    }

    fn select_edition(&mut self) {
        if self.edition.is_none() {
            match EditionShowcase::new() {
                Ok(edition) => self.edition = Some(edition),
                Err(error) => {
                    self.ui_message = format!("Bridge edition failed: {error}");
                    self.document_state = DocumentState::Failed {
                        error: error.clone(),
                        previous: self.current_title(),
                    };
                    return;
                }
            }
        }
        let anchor = match self.edition.as_mut().unwrap().ensure_initial_layout() {
            Ok(anchor) => anchor,
            Err(error) => {
                self.ui_message = format!("Bridge edition failed: {error}");
                self.document_state = DocumentState::Failed {
                    error: error.clone(),
                    previous: self.current_title(),
                };
                return;
            }
        };
        let project = match self
            .edition
            .as_ref()
            .and_then(|edition| edition.prepared())
            .map(|prepared| prepared.project())
        {
            Some(project) => project,
            None => return,
        };
        let document_title = self
            .edition
            .as_ref()
            .and_then(|edition| edition.outline().first().map(|entry| entry.1.clone()))
            .unwrap_or_else(|| "Bridge lesson".to_string());
        self.project = project;
        self.text = Default::default();
        self.title = EDITION;
        self.document_title = document_title;
        self.pages = 0;
        self.camera.zoom = FIT_DEFAULT;
        self.fit = FitMode::Free;
        self.outline_active = None;
        self.outline_focus = None;
        self.scroll_outline_to = None;
        self.ui_message = "Bridge edition: 1 column, Web 100%".to_string();
        self.page(0);
        if let Some(anchor) = anchor {
            self.jump_to_anchor(anchor.page, anchor.point);
        }
        self.document_state = DocumentState::Loading {
            target: self.current_title(),
        };
    }

    fn capture_current_selection(
        &self,
    ) -> Result<(ReadingLocation, ResolvedLocation), LocationError> {
        let selection = self.text.selection().ok_or(LocationError::NoSelection)?;
        match self.title {
            EDITION => {
                let edition = self.edition.as_ref().ok_or(LocationError::StaleSelection)?;
                let prepared = edition.prepared().ok_or(LocationError::StaleSelection)?;
                let identity =
                    LocationIdentity::from_pair(prepared.revision.0, prepared.revision.1);
                let captured = location::capture_selection(
                    &prepared.layout,
                    prepared.page_texts(),
                    prepared.revision,
                    &identity,
                    selection,
                )?;
                Ok((captured.location, captured.resolved))
            }
            "Local" => {
                let edition = self
                    .local_edition
                    .as_ref()
                    .ok_or(LocationError::StaleSelection)?;
                let prepared = edition.prepared();
                let pages = local_page_texts(prepared.as_ref())?;
                let identity = location::local_identity(&prepared.layout);
                let captured = location::capture_selection(
                    &prepared.layout,
                    &pages,
                    prepared.revision,
                    &identity,
                    selection,
                )?;
                Ok((captured.location, captured.resolved))
            }
            _ => Err(LocationError::UnsupportedMode),
        }
    }

    fn resolve_saved_location(
        &self,
        saved: &ReadingLocation,
    ) -> Result<ResolvedLocation, LocationError> {
        match self.title {
            EDITION => {
                let edition = self.edition.as_ref().ok_or(LocationError::StaleSelection)?;
                let prepared = edition.prepared().ok_or(LocationError::StaleSelection)?;
                let identity =
                    LocationIdentity::from_pair(prepared.revision.0, prepared.revision.1);
                location::resolve(
                    &prepared.layout,
                    prepared.page_texts(),
                    prepared.revision,
                    &identity,
                    saved,
                )
            }
            "Local" => {
                let edition = self
                    .local_edition
                    .as_ref()
                    .ok_or(LocationError::StaleSelection)?;
                let prepared = edition.prepared();
                let pages = local_page_texts(prepared.as_ref())?;
                let identity = location::local_identity(&prepared.layout);
                location::resolve(
                    &prepared.layout,
                    &pages,
                    prepared.revision,
                    &identity,
                    saved,
                )
            }
            _ => Err(LocationError::UnsupportedMode),
        }
    }

    fn save_reading_location(&mut self, path: &Path) {
        self.resolved_location = None;
        self.location_error = None;
        match self.capture_current_selection() {
            Ok((location, resolved)) => match location::save_location(path, &location) {
                Ok(bytes) => {
                    let summary = resolved.summary();
                    self.reading_location = Some(location);
                    self.resolved_location = Some(resolved);
                    self.location_message = format!(
                        "Saved verified location {summary} ({bytes} B); file contains excerpt and context that may be sensitive"
                    );
                }
                Err(error) => {
                    self.reading_location = None;
                    self.location_message = format!("Location not saved: {error}");
                    self.location_error = Some(self.location_message.clone());
                }
            },
            Err(error) => {
                self.reading_location = None;
                self.location_message = format!("Selection not saved: {error}");
                self.location_error = Some(self.location_message.clone());
            }
        }
    }

    fn load_reading_location(&mut self, path: &Path) {
        self.reading_location = None;
        self.resolved_location = None;
        self.location_error = None;
        let saved = match location::load_location(path) {
            Ok(saved) => saved,
            Err(error) => {
                self.location_message = format!("Location not restored: {error}; no jump");
                self.location_error = Some(self.location_message.clone());
                return;
            }
        };
        match self.resolve_saved_location(&saved) {
            Ok(resolved) => {
                let summary = resolved.summary();
                let (page, point) = (resolved.page, resolved.point);
                self.reading_location = Some(saved);
                self.resolved_location = Some(resolved);
                self.location_message = format!("Restored verified location {summary}");
                self.jump_to_anchor(page, point);
            }
            Err(error) => {
                self.location_message = format!("Location not restored: {error}; no jump");
                self.location_error = Some(self.location_message.clone());
            }
        }
    }

    fn relocate_reading_location(&mut self) -> Option<Result<AnchorJump, LocationError>> {
        let saved = self.reading_location.clone()?;
        match self.resolve_saved_location(&saved) {
            Ok(resolved) => {
                let page = resolved.page;
                let point = resolved.point;
                let summary = resolved.summary();
                self.resolved_location = Some(resolved);
                self.location_error = None;
                self.location_message = format!("Re-resolved location {summary}");
                Some(Ok((page, point)))
            }
            Err(error) => {
                self.resolved_location = None;
                self.location_message = format!("Location not restored: {error}; no jump");
                self.location_error = Some(self.location_message.clone());
                Some(Err(error))
            }
        }
    }

    fn jump_to_anchor(&mut self, page: usize, point: (f32, f32)) {
        if page == 0 {
            return;
        }
        self.page(page as i64 - 1);
        self.text.reveal = Some(point);
    }

    fn switch_edition_columns(&mut self, target: Columns) {
        if self.title != EDITION {
            return;
        }
        if self
            .edition
            .as_ref()
            .is_some_and(|edition| edition.columns() == target && edition.prepared().is_some())
        {
            return;
        }
        let had_export = self
            .edition
            .as_ref()
            .is_some_and(|edition| edition.export().is_some());
        let outcome = match self.edition.as_mut() {
            Some(edition) => edition.switch_columns(target),
            None => return,
        };
        match outcome {
            Ok(anchor) => {
                let (project, message) = {
                    let edition = self.edition.as_ref().unwrap();
                    let project = edition.prepared().map(|prepared| prepared.project());
                    let mut message = format!("Bridge edition: {}", edition.columns().label());
                    if let Some(prepared) = edition.prepared() {
                        message.push_str(&format!(", {} pages", prepared.pages));
                    }
                    if let Some(error) = edition.locate_error() {
                        message.push_str(&format!("; bookmark: {error}; no jump"));
                    }
                    (project, message)
                };
                let Some(project) = project else { return };
                if had_export {
                    self.export_panel_status = Some(ExportPanelStatus {
                        ok: false,
                        message: "Target changed after a layout switch; export again.".into(),
                    });
                } else {
                    self.export_panel_status = None;
                }
                // The old raster, text index, page number, coordinates and
                // highlight are all dropped before any new page is requested.
                self.host.invalidate();
                self.text = Default::default();
                self.pending = None;
                self.requested = None;
                self.texture.handle = None;
                self.detail.clear();
                self.error = None;
                self.pages = 0;
                self.size = None;
                self.index = 0;
                self.center = true;
                self.camera.offset = [0.; 2];
                self.canvas_extent = None;
                self.outline_active = None;
                self.outline_focus = None;
                self.scroll_outline_to = None;
                self.project = project;
                self.ui_message = message.clone();
                self.resolved_location = None;
                self.document_state = DocumentState::Loading {
                    target: self.current_title(),
                };
                if self.reading_location.is_some() {
                    match self.relocate_reading_location() {
                        Some(Ok((page, point))) => {
                            let location_message = self.location_message.clone();
                            self.ui_message = format!("{message}; {location_message}");
                            self.jump_to_anchor(page, point);
                        }
                        Some(Err(error)) => {
                            self.ui_message = format!("{message}; location: {error}; no jump");
                            self.resolved_location = None;
                            self.page(0);
                        }
                        None => {}
                    }
                    return;
                }
                if let Some(anchor) = anchor {
                    self.jump_to_anchor(anchor.page, anchor.point);
                } else {
                    self.page(0);
                }
            }
            Err(error) => {
                self.ui_message = format!("Layout switch failed: {error}; previous layout kept");
            }
        }
    }

    fn set_edition_web_scale(&mut self, scale: WebScale) {
        let has_export = self
            .edition
            .as_ref()
            .is_some_and(|edition| edition.export().is_some());
        let Some(edition) = self.edition.as_mut() else {
            return;
        };
        let changed = edition.set_web_scale(scale);
        self.ui_message = if changed {
            format!(
                "Web {} ({} bytes); print layout and page unchanged",
                scale.label(),
                edition.web_bytes(scale)
            )
        } else {
            format!("Web {} already selected", scale.label())
        };
        if changed && has_export {
            self.export_panel_status = Some(ExportPanelStatus {
                ok: false,
                message: "Target changed after Web scale selection; export again.".into(),
            });
        } else if changed {
            self.export_panel_status = None;
        }
    }

    fn relocate_edition_quote(&mut self) {
        let outcome = match self.edition.as_mut() {
            Some(edition) => edition.resolve_current(),
            None => return,
        };
        match outcome {
            Ok(anchor) => {
                self.ui_message = format!(
                    "Verified {:?} at {}..{} on page {} ({} fragments)",
                    anchor.quote,
                    anchor.range.start,
                    anchor.range.end,
                    anchor.page,
                    anchor.geometry.fragments.len()
                );
                self.jump_to_anchor(anchor.page, anchor.point);
            }
            Err(error) => {
                self.ui_message = format!("Bookmark not mapped: {error}; no automatic jump");
            }
        }
    }

    fn export_bridge_html(&mut self, path: &Path) {
        let Some(edition) = self.edition.as_mut() else {
            return;
        };
        match edition.export_html(path) {
            Ok(export) => {
                self.export_path = export.copy_text();
                let message = format!(
                    "Exported {} bytes (Web {}) to {}",
                    export.bytes(),
                    export.web_scale().label(),
                    export.path().display()
                );
                self.ui_message = message.clone();
                self.export_panel_status = Some(ExportPanelStatus { ok: true, message });
            }
            Err(error) => {
                let message = format!("Export failed: {error}");
                self.ui_message = message.clone();
                self.export_panel_status = Some(ExportPanelStatus {
                    ok: false,
                    message: format!(
                        "{message}; previous successful export, if any, remains listed"
                    ),
                });
            }
        }
    }

    fn copy_edition_path(&mut self, ctx: &Context) {
        let Some(export) = self.edition.as_ref().and_then(|edition| edition.export()) else {
            self.ui_message = "No successful export to copy".to_string();
            return;
        };
        match queue_copy_path(ctx, export) {
            Ok(()) => {
                self.ui_message = format!("Copy path requested: {}", export.copy_text());
            }
            Err(error) => {
                self.ui_message = format!("Copy path refused: {error}");
            }
        }
    }

    fn open_edition_browser(&mut self) {
        let Some(export) = self.edition.as_ref().and_then(|edition| edition.export()) else {
            self.ui_message = "No successful export to open".to_string();
            return;
        };
        match export.open_in_browser() {
            Ok(()) => {
                self.ui_message = format!(
                    "Requested default browser handoff for {}",
                    export.path().display()
                );
            }
            Err(error) => {
                self.ui_message = format!("Browser handoff failed: {error}");
            }
        }
    }

    fn local_memory_report(&self) -> Option<MemoryReport> {
        self.local_edition
            .as_ref()
            .map(|edition| edition.memory_report(self.tile_retained))
    }

    fn switch_local_columns(&mut self, target: Columns) {
        let had_export = self
            .local_edition
            .as_ref()
            .is_some_and(|edition| edition.export().is_some());
        let outcome = match self.local_edition.as_mut() {
            Some(edition) => edition.switch_columns(target),
            None => return,
        };
        match outcome {
            Ok(false) => {
                self.ui_message = format!("Local layout already {} columns", target.label());
            }
            Ok(true) => {
                let (project, message) = {
                    let edition = self.local_edition.as_ref().unwrap();
                    (
                        edition.project(),
                        format!(
                            "Local layout: {}, {} pages, print compiles {}, generation {}; previous texture and selection dropped",
                            edition.columns().label(),
                            edition.pages(),
                            edition.print_compiles(),
                            edition.layout_generation()
                        ),
                    )
                };
                if had_export {
                    self.export_panel_status = Some(ExportPanelStatus {
                        ok: false,
                        message: "Target changed after a layout switch; export again.".into(),
                    });
                } else {
                    self.export_panel_status = None;
                }
                self.host.invalidate();
                self.text = Default::default();
                self.pending = None;
                self.requested = None;
                self.texture.handle = None;
                self.tile_retained = 0;
                self.detail.clear();
                self.error = None;
                self.pages = 0;
                self.size = None;
                self.index = 0;
                self.center = true;
                self.camera.offset = [0.; 2];
                self.canvas_extent = None;
                self.outline_active = None;
                self.outline_focus = None;
                self.scroll_outline_to = None;
                self.project = project;
                self.local_error = None;
                self.ui_message = message.clone();
                self.resolved_location = None;
                self.document_state = DocumentState::Loading {
                    target: self.current_title(),
                };
                if self.reading_location.is_some() {
                    match self.relocate_reading_location() {
                        Some(Ok((page, point))) => {
                            let location_message = self.location_message.clone();
                            self.ui_message = format!("{message}; {location_message}");
                            self.jump_to_anchor(page, point);
                        }
                        Some(Err(error)) => {
                            self.ui_message = format!("{message}; location: {error}; no jump");
                            self.resolved_location = None;
                            self.page(0);
                        }
                        None => {}
                    }
                }
            }
            Err(error) => {
                let message = format!("Layout switch failed: {error}; previous layout kept");
                self.local_error = Some(message.clone());
                self.ui_message = message;
            }
        }
    }

    fn set_local_web_scale(&mut self, scale: WebScale) {
        let had_export = self
            .local_edition
            .as_ref()
            .is_some_and(|edition| edition.export().is_some());
        let outcome = match self.local_edition.as_mut() {
            Some(edition) => edition.set_web_scale(scale),
            None => return,
        };
        match outcome {
            Ok(true) => {
                let (bytes, compiles) = self.local_edition.as_ref().map_or((0, 0), |edition| {
                    (edition.current_web_bytes(), edition.print_compiles())
                });
                self.local_error = None;
                self.ui_message = format!(
                    "Web {} ({} bytes); print layout, texture and selection unchanged; print compiles {}; export cleared",
                    scale.label(),
                    bytes,
                    compiles
                );
                if had_export {
                    self.export_panel_status = Some(ExportPanelStatus {
                        ok: false,
                        message: "Target changed after Web scale selection; export again.".into(),
                    });
                } else {
                    self.export_panel_status = None;
                }
            }
            Ok(false) => {
                self.ui_message = format!("Web {} already selected", scale.label());
            }
            Err(error) => {
                let message = format!("Web switch failed: {error}; previous Web kept");
                self.local_error = Some(message.clone());
                self.ui_message = message;
            }
        }
    }

    fn local_jump(&mut self, index: usize) {
        let Some((title, label, location)) = self.local_edition.as_ref().and_then(|edition| {
            let entry = edition.outline().get(index)?;
            Some((
                entry.title.clone(),
                entry.id.clone(),
                edition.prepared().label_location(&entry.id),
            ))
        }) else {
            self.local_error = Some("Contents entry has no printed label".into());
            return;
        };
        let Some((page, point)) = location else {
            let message = format!("Contents entry {label:?} is not placed in the print layout");
            self.local_error = Some(message.clone());
            self.ui_message = message;
            return;
        };
        self.local_error = None;
        self.jump_to_anchor(page, point);
        self.outline_active = Some(index);
        self.outline_focus = Some(index);
        self.scroll_outline_to = Some(index);
        self.ui_message = format!(
            "Jumped to {title:?} on page {page} at ({:.1}, {:.1}) pt",
            point.0, point.1
        );
    }

    fn bridge_jump(&mut self, index: usize) {
        let Some((title, label, location)) = self.edition.as_ref().and_then(|edition| {
            let outline = edition.outline();
            let entry = outline.get(index)?;
            let id = entry.0.clone();
            let location = edition.label_location(&id);
            Some((entry.1.clone(), id, location))
        }) else {
            self.ui_message = "Contents entry has no placed label".into();
            return;
        };
        let Some((page, point)) = location else {
            let message = format!("Contents entry {label:?} is not placed in the print layout");
            self.ui_message = message;
            return;
        };
        self.jump_to_anchor(page, point);
        self.outline_active = Some(index);
        self.outline_focus = Some(index);
        self.scroll_outline_to = Some(index);
        self.ui_message = format!(
            "Jumped to {title:?} on page {page} at ({:.1}, {:.1}) pt",
            point.0, point.1
        );
    }

    fn export_local_html(&mut self, path: &Path) {
        let outcome = match self.local_edition.as_mut() {
            Some(edition) => edition.export_html(path),
            None => return,
        };
        match outcome {
            Ok(export) => {
                self.local_export_path = export.path().to_string_lossy().into_owned();
                self.local_error = None;
                let message = format!(
                    "Exported {} bytes (Web {}) to {}",
                    export.bytes(),
                    export.web_scale().label(),
                    export.path().display()
                );
                self.ui_message = message.clone();
                self.export_panel_status = Some(ExportPanelStatus { ok: true, message });
            }
            Err(error) => {
                let message = format!("Export failed: {error}");
                self.local_error = Some(message.clone());
                self.ui_message = message.clone();
                self.export_panel_status = Some(ExportPanelStatus {
                    ok: false,
                    message: format!(
                        "{message}; previous successful export, if any, remains listed"
                    ),
                });
            }
        }
    }

    fn copy_local_path(&mut self, ctx: &Context) {
        let Some(export) = self
            .local_edition
            .as_ref()
            .and_then(|edition| edition.export())
        else {
            self.ui_message = "No successful export to copy".into();
            return;
        };
        match queue_copy_path(ctx, export) {
            Ok(()) => {
                self.ui_message = format!("Copy path requested: {}", export.copy_text());
            }
            Err(error) => {
                self.ui_message = format!("Copy path refused: {error}");
            }
        }
    }

    fn open_local_browser(&mut self) {
        let Some(export) = self
            .local_edition
            .as_ref()
            .and_then(|edition| edition.export())
        else {
            self.ui_message = "No successful export to open".into();
            return;
        };
        match export.open_in_browser() {
            Ok(()) => {
                self.ui_message = format!(
                    "Requested default browser handoff for {}",
                    export.path().display()
                );
            }
            Err(error) => {
                self.ui_message = format!("Browser handoff failed: {error}");
            }
        }
    }

    fn outline_rows(&self) -> Vec<OutlineRow> {
        if self.title == EDITION {
            return self
                .edition
                .as_ref()
                .map(|edition| {
                    edition
                        .outline()
                        .into_iter()
                        .map(|(id, title, level)| OutlineRow {
                            page: edition.label_location(&id).map(|(page, _)| page),
                            title,
                            level,
                        })
                        .collect()
                })
                .unwrap_or_default();
        }
        if self.title == "Local"
            && let Some(edition) = self.local_edition.as_ref()
        {
            let prepared = edition.prepared();
            return edition
                .outline()
                .iter()
                .map(|entry| OutlineRow {
                    title: entry.title.clone(),
                    level: entry.level,
                    page: prepared.label_location(&entry.id).map(|(page, _)| page),
                })
                .collect();
        }
        Vec::new()
    }

    fn export_capability(&self) -> ExportCapability {
        if self.title == EDITION && self.edition.is_some() {
            ExportCapability::Bridge
        } else if self.title == "Local" && self.local_edition.is_some() {
            ExportCapability::LocalEdition
        } else {
            ExportCapability::Unsupported
        }
    }

    fn restore_focus(&mut self, ctx: &Context) {
        if let Some(id) = self.focus_return.take() {
            ctx.memory_mut(|memory| memory.request_focus(id));
        } else if let Some(id) = ctx.memory(|memory| memory.focused()) {
            ctx.memory_mut(|memory| memory.surrender_focus(id));
        }
    }

    fn workbench(&mut self, ui: &mut Ui) {
        if self.measure.as_ref().is_some_and(Measurement::finished) {
            return;
        }
        self.ui_fonts.begin();
        let ctx = ui.ctx().clone();
        let events = ctx.input(|input| input.events.clone());
        update_ime_state(&mut self.ime_composing, &events);
        self.text.set_ime_composing(self.ime_composing);
        self.poll_open(&ctx);
        self.sync_page_input();

        let mode = self.workspace.theme;
        if self.applied_theme != Some(mode) {
            ctx.set_theme(match mode {
                ThemeMode::System => egui::ThemePreference::System,
                ThemeMode::Light => egui::ThemePreference::Light,
                ThemeMode::Dark => egui::ThemePreference::Dark,
            });
            self.applied_theme = Some(mode);
        }
        let system_dark = ctx.system_theme().unwrap_or(egui::Theme::Light) == egui::Theme::Dark;
        let dark = match mode {
            ThemeMode::System => system_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        };
        if self.applied_dark != Some(dark) {
            apply_palette_visuals(&ctx, &palette(dark), dark);
            self.applied_dark = Some(dark);
        }
        let colors = resolve_palette(mode, system_dark);

        let full = ui.max_rect();
        let layout = self.workspace.layout(full.width(), full.height());
        let mut actions = Vec::new();
        let editing = ctx.egui_wants_keyboard_input();
        let modal = self.workspace.open_panel || self.workspace.export_panel;
        let detached = layout.detached.is_some();
        let shortcuts_allowed = !editing && !self.ime_composing && !modal;

        if shortcuts_allowed {
            if ctx.input_mut(|input| {
                input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::O))
            }) {
                actions.push(WorkspaceAction::OpenPanel);
            }
            if ctx.input_mut(|input| {
                input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::F))
            }) {
                actions.push(WorkspaceAction::FocusSearch);
            }
            if ctx.input_mut(|input| {
                input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Num0))
            }) {
                actions.push(WorkspaceAction::FitWidth);
            }
        }
        let overlay_open = self.workspace.title_expanded
            || self.workspace.more_open
            || self.workspace.export_panel
            || self.workspace.open_panel
            || detached;
        if overlay_open
            && !self.ime_composing
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            if self.workspace.title_expanded {
                actions.push(WorkspaceAction::ToggleTitle);
            } else if self.workspace.more_open {
                actions.push(WorkspaceAction::CloseOverlays);
            } else if self.workspace.export_panel {
                actions.push(WorkspaceAction::CloseExport);
            } else if self.workspace.open_panel {
                actions.push(WorkspaceAction::CloseOpenPanel);
            } else if detached {
                actions.push(WorkspaceAction::ReturnToCanvas);
            } else {
                actions.push(WorkspaceAction::CloseOverlays);
            }
        }
        let page_keys_allowed = !editing
            && !self.ime_composing
            && !modal
            && !detached
            && !self.workspace.title_expanded
            && !self.workspace.more_open;
        if page_keys_allowed {
            let previous = ctx.input_mut(|input| {
                input.consume_key(Modifiers::NONE, Key::ArrowLeft)
                    || input.consume_key(Modifiers::NONE, Key::PageUp)
            });
            if previous {
                actions.push(WorkspaceAction::PreviousPage);
            }
            let next = ctx.input_mut(|input| {
                input.consume_key(Modifiers::NONE, Key::ArrowRight)
                    || input.consume_key(Modifiers::NONE, Key::PageDown)
            });
            if next {
                actions.push(WorkspaceAction::NextPage);
            }
        }

        ui.add_enabled_ui(!modal, |ui| {
            if let Some(rect) = layout.active_panel_rect() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(0), colors.panel);
            }
            self.topbar(ui, &layout, colors, &mut actions);
            if let Some(rect) = layout.panel_rect(Side::Left) {
                self.left_panel(
                    ui,
                    rect,
                    colors,
                    layout.detached == Some(Side::Left),
                    &mut actions,
                );
            }
            if let Some(rect) = layout.panel_rect(Side::Right) {
                self.right_panel(
                    ui,
                    rect,
                    colors,
                    layout.detached == Some(Side::Right),
                    layout.zone,
                    &mut actions,
                );
            }
            if let Some(rect) = layout.canvas {
                self.canvas(ui, rect, colors, !modal, &mut actions);
            } else if let Some(rect) = layout.canvas_net {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(0), colors.background);
            }
            self.status_bar(ui, &layout, colors, &mut actions);
        });
        if layout.compact && self.workspace.more_open && !modal {
            self.more_window(&ctx, &layout, colors, &mut actions);
        }
        if self.workspace.open_panel {
            self.open_window(&ctx, &layout, colors, &mut actions);
        }
        if self.workspace.export_panel {
            self.export_window(&ctx, &layout, colors, &mut actions);
        }
        if self.workspace.title_expanded {
            self.title_window(&ctx, colors, &mut actions);
        }
        for action in actions {
            self.apply_action(&ctx, &layout, action);
        }
        if self.ui_fonts.changed {
            ctx.request_repaint();
        }
    }

    fn topbar(
        &mut self,
        ui: &mut Ui,
        layout: &WorkbenchLayout,
        colors: Palette,
        actions: &mut Vec<WorkspaceAction>,
    ) {
        let start = paint_mark(ui);
        ui.painter()
            .rect_filled(layout.topbar, CornerRadius::same(0), colors.panel);
        ui.painter().line_segment(
            [
                pos2(layout.topbar.left(), layout.topbar.bottom() - 0.5),
                pos2(layout.topbar.right(), layout.topbar.bottom() - 0.5),
            ],
            Stroke::new(1., colors.border),
        );
        let inner = layout.topbar.shrink2(vec2(8., 8.));
        let compact = layout.compact;
        let width = layout.width;
        let title_width = if compact {
            (width - 600.).clamp(64., 260.)
        } else {
            (width - 1130.).clamp(96., 310.)
        };
        let doc_title = self.current_title();
        let title_text = ellipsize(
            &doc_title,
            ((title_width / (FONT_CONTENT * 0.95)) as usize).max(4),
        );
        let page_text = if self.pages == 0 {
            "—".to_string()
        } else {
            self.pages.to_string()
        };
        let zoom_text = format!("{:.0}%", self.camera.zoom * 100.);
        let left_visible = layout.left.is_some() || layout.detached == Some(Side::Left);
        let right_visible = layout.right.is_some() || layout.detached == Some(Side::Right);
        let targets: Vec<(&'static str, &'static str, bool)> = [
            ("Lesson", LESSON, self.title == LESSON),
            ("Chord", CHORD, self.title == CHORD),
            ("Bridge", EDITION, self.title == EDITION),
            (
                "Local",
                "Local",
                self.title == "Local" && (self.local.is_some() || self.local_edition.is_some()),
            ),
        ]
        .into_iter()
        .filter(|(_, name, _)| {
            *name != "Local" || self.local.is_some() || self.local_edition.is_some()
        })
        .collect();

        child_area(ui, inner, Layout::left_to_right(Align::Center), |ui| {
            let open_response = workbench_button(ui, "Open", &colors, true);
            if open_response.clicked() {
                self.focus_return = Some(open_response.id);
                actions.push(WorkspaceAction::OpenPanel);
            }
            let title_response = ui.add(styled_button(
                &title_text,
                &colors,
                false,
                Some(title_width),
                false,
            ));
            draw_focus_ring(ui, &title_response, &colors);
            let title_response = title_response.on_hover_text(&doc_title);
            if title_response.clicked() {
                self.focus_return = Some(title_response.id);
                actions.push(WorkspaceAction::ToggleTitle);
            }
            if !compact {
                for (short, name, active) in &targets {
                    if workbench_button(ui, short, &colors, *active).clicked() {
                        actions.push(WorkspaceAction::SelectTarget(name));
                    }
                }
            }
            if workbench_button_enabled(ui, "<", &colors, false, self.index > 0).clicked() {
                actions.push(WorkspaceAction::PreviousPage);
            }
            let page_response = ui.add_sized(
                [44., MIN_HIT],
                TextEdit::singleline(&mut self.page_input).char_limit(8),
            );
            if page_response.has_focus() {
                draw_focus_ring(ui, &page_response, &colors);
            }
            if page_response.changed() {
                self.page_input_dirty = true;
            }
            if page_response.lost_focus()
                && (self.page_input_dirty || ui.input(|input| input.key_pressed(Key::Enter)))
            {
                actions.push(WorkspaceAction::CommitPage);
            }
            ui.label(
                RichText::new(format!("/ {page_text}"))
                    .size(FONT_CAPTION)
                    .color(colors.secondary),
            );
            if workbench_button_enabled(
                ui,
                ">",
                &colors,
                false,
                self.pages > 0 && self.index + 1 < self.pages as i64,
            )
            .clicked()
            {
                actions.push(WorkspaceAction::NextPage);
            }
            if workbench_button_sized(ui, "-", 32., &colors, false).clicked() {
                actions.push(WorkspaceAction::ZoomOut);
            }
            if workbench_button_sized(ui, &zoom_text, 56., &colors, false).clicked() {
                actions.push(WorkspaceAction::ZoomReset);
            }
            if workbench_button_sized(ui, "+", 32., &colors, false).clicked() {
                actions.push(WorkspaceAction::ZoomIn);
            }
            if !compact {
                if workbench_button(ui, "Width", &colors, self.fit == FitMode::Width).clicked() {
                    actions.push(WorkspaceAction::FitWidth);
                }
                if workbench_button(ui, "Page", &colors, self.fit == FitMode::Page).clicked() {
                    actions.push(WorkspaceAction::FitPage);
                }
                if workbench_button(ui, "Contents", &colors, left_visible).clicked() {
                    actions.push(WorkspaceAction::ToggleLeft);
                }
                if workbench_button(ui, "Inspector", &colors, right_visible).clicked() {
                    actions.push(WorkspaceAction::ToggleRight);
                }
                let theme = workbench_button(ui, "Theme", &colors, false);
                if theme.clicked() {
                    actions.push(WorkspaceAction::SetTheme(self.workspace.theme.next()));
                }
                theme.on_hover_text(format!("Theme: {}", self.workspace.theme.label()));
            }
            let export_response = workbench_button(ui, "Export", &colors, false);
            if export_response.clicked() {
                self.focus_return = Some(export_response.id);
                actions.push(WorkspaceAction::ToggleExport);
            }
            if compact && workbench_button(ui, "More", &colors, self.workspace.more_open).clicked()
            {
                actions.push(WorkspaceAction::ToggleMore);
            }
        });
        self.ui_fonts
            .observe(ui, start, "title or workspace topbar");
    }

    fn more_window(
        &mut self,
        ctx: &Context,
        layout: &WorkbenchLayout,
        colors: Palette,
        actions: &mut Vec<WorkspaceAction>,
    ) {
        let x = (layout.topbar.right() - 284.).max(8.);
        egui::Window::new("More")
            .id(Id::unique("inkfacet-more-window"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_width(268.)
            .fixed_pos(pos2(x, layout.topbar.bottom() + 4.))
            .show(ctx, |ui| {
                let start = paint_mark(ui);
                ui.set_min_width(260.);
                ui.label(RichText::new("More").size(FONT_HEADING).color(colors.text));
                ui.add(caption_label("Secondary controls", &colors, false));
                ui.separator();
                ui.add(caption_label("Targets", &colors, false));
                for (short, name, active) in [
                    ("Lesson", LESSON, self.title == LESSON),
                    ("Chord", CHORD, self.title == CHORD),
                    ("Bridge", EDITION, self.title == EDITION),
                    (
                        "Local",
                        "Local",
                        self.title == "Local"
                            && (self.local.is_some() || self.local_edition.is_some()),
                    ),
                ] {
                    if name == "Local" && self.local.is_none() && self.local_edition.is_none() {
                        continue;
                    }
                    if workbench_button_sized(ui, short, ui.available_width(), &colors, active)
                        .clicked()
                    {
                        actions.push(WorkspaceAction::SelectTarget(name));
                    }
                }
                ui.separator();
                ui.add(caption_label("View", &colors, false));
                let left_visible = layout.left.is_some() || layout.detached == Some(Side::Left);
                let right_visible = layout.right.is_some() || layout.detached == Some(Side::Right);
                for (label, action) in [
                    (
                        if left_visible {
                            "Contents: open"
                        } else {
                            "Contents: closed"
                        },
                        WorkspaceAction::ToggleLeft,
                    ),
                    (
                        if right_visible {
                            "Inspector: open"
                        } else {
                            "Inspector: closed"
                        },
                        WorkspaceAction::ToggleRight,
                    ),
                    ("Fit width", WorkspaceAction::FitWidth),
                    ("Fit page", WorkspaceAction::FitPage),
                    ("Zoom 100%", WorkspaceAction::ZoomReset),
                    (
                        if self.diagnostics {
                            "Diagnostics: visible"
                        } else {
                            "Diagnostics: show"
                        },
                        WorkspaceAction::ToggleDiagnostics,
                    ),
                ] {
                    if workbench_button_sized(ui, label, ui.available_width(), &colors, false)
                        .clicked()
                    {
                        actions.push(action);
                    }
                }
                ui.separator();
                ui.add(caption_label("Theme", &colors, false));
                for mode in ThemeMode::ALL {
                    if workbench_button_sized(
                        ui,
                        mode.label(),
                        ui.available_width(),
                        &colors,
                        self.workspace.theme == mode,
                    )
                    .clicked()
                    {
                        actions.push(WorkspaceAction::SetTheme(mode));
                    }
                }
                self.ui_fonts
                    .observe(ui, start, "title or workspace topbar");
            });
    }

    fn left_panel(
        &mut self,
        root_ui: &mut Ui,
        rect: Rect,
        colors: Palette,
        detached: bool,
        actions: &mut Vec<WorkspaceAction>,
    ) {
        child_area(root_ui, rect, Layout::top_down(Align::Min), |ui| {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(0), colors.panel);
            ui.painter().rect_stroke(
                rect.shrink(0.5),
                CornerRadius::same(0),
                Stroke::new(1., colors.border),
                StrokeKind::Inside,
            );
            let inner = rect.shrink(8.);
            child_area(ui, inner, Layout::top_down(Align::Min), |ui| {
                let start_header = paint_mark(ui);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Navigation")
                            .size(FONT_HEADING)
                            .color(colors.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workbench_button_sized(ui, "Close", 56., &colors, false).clicked() {
                            actions.push(WorkspaceAction::ToggleLeft);
                        }
                    });
                });
                if detached
                    && workbench_button_sized(
                        ui,
                        "Return to page",
                        ui.available_width(),
                        &colors,
                        true,
                    )
                    .clicked()
                {
                    actions.push(WorkspaceAction::ReturnToCanvas);
                }
                let tab_width = ((ui.available_width() - 2. * SPACING) / 3.).max(40.);
                ui.scope(|ui| {
                    ui.spacing_mut().button_padding = vec2(4., 4.);
                    ui.horizontal(|ui| {
                        for tab in LeftTab::ALL {
                            let active = self.workspace.left_tab == tab;
                            let text_color = if active {
                                colors.background
                            } else {
                                colors.text
                            };
                            let response = ui.add(
                                Button::new(
                                    RichText::new(tab.label())
                                        .size(FONT_CAPTION)
                                        .color(text_color),
                                )
                                .fill(if active {
                                    colors.accent
                                } else {
                                    colors.panel_raised
                                })
                                .stroke(Stroke::new(
                                    1.,
                                    if active { colors.accent } else { colors.border },
                                ))
                                .min_size(vec2(tab_width, MIN_HIT)),
                            );
                            draw_focus_ring(ui, &response, &colors);
                            if response.clicked() {
                                actions.push(WorkspaceAction::LeftTab(tab));
                            }
                        }
                    });
                });
                self.ui_fonts.observe(ui, start_header, "workspace sidebar");

                match self.workspace.left_tab {
                    LeftTab::Contents => {
                        let start = paint_mark(ui);
                        let rows = self.outline_rows();
                        let active_index = self.outline_active.or_else(|| {
                            rows.iter()
                                .position(|row| row.page == Some((self.index + 1) as usize))
                        });
                        let selected_title = self
                            .outline_focus
                            .and_then(|index| rows.get(index))
                            .map(|row| row.title.clone());
                        let scroll_target = self.scroll_outline_to;
                        let mut scrolled = false;
                        let mut focused_row = None;
                        ScrollArea::vertical()
                            .id_salt("workbench-left-contents-scroll")
                            .auto_shrink([false, false])
                            .max_height(ui.available_height())
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                if let Some(title) = &selected_title {
                                    ui.add(caption_label(
                                        &format!("Selected: {title}"),
                                        &colors,
                                        true,
                                    ));
                                    ui.add_space(4.);
                                }
                                if rows.is_empty() {
                                    ui.add(egui::Label::new(
                                        RichText::new(
                                            "No structural contents for this input. Raw Typst previews have no section map; use page controls or Search.",
                                        )
                                        .size(FONT_CAPTION)
                                        .color(colors.secondary),
                                    )
                                    .wrap());
                                }
                                for (index, row) in rows.iter().enumerate() {
                                    let available = ui.available_width();
                                    let indent = ((row.level.saturating_sub(1)) as f32 * 12.)
                                        .min(available * 0.3);
                                    let row_width = (available - indent).max(48.);
                                    let text_width = (row_width - 40.).max(40.);
                                    let per_line =
                                        (((text_width - 16.) / FONT_CONTENT) as usize).max(4);
                                    let snippet = ellipsize(&row.title, per_line * 2);
                                    let label = two_line_label(&snippet, per_line);
                                    let active = active_index == Some(index);
                                    let (clicked, row_rect) = ui
                                        .horizontal(|ui| {
                                            ui.add_space(indent);
                                            let response = ui.add(styled_button(
                                                &label,
                                                &colors,
                                                active,
                                                Some(text_width),
                                                false,
                                            ));
                                            draw_focus_ring(ui, &response, &colors);
                                            let response = response.on_hover_text(&row.title);
                                            if response.has_focus() {
                                                focused_row = Some(index);
                                            }
                                            let clicked = response.clicked();
                                            let page_label = row
                                                .page
                                                .map_or_else(|| "—".to_string(), |p| p.to_string());
                                            ui.label(
                                                RichText::new(page_label)
                                                    .size(FONT_CAPTION)
                                                    .color(if active {
                                                        colors.accent
                                                    } else {
                                                        colors.secondary
                                                    }),
                                            );
                                            (clicked, response.rect)
                                        })
                                        .inner;
                                    if clicked {
                                        actions.push(WorkspaceAction::OutlineJump(index));
                                    }
                                    if scroll_target == Some(index) {
                                        ui.scroll_to_rect(row_rect, Some(Align::Center));
                                        scrolled = true;
                                    }
                                }
                            });
                        if scrolled {
                            self.scroll_outline_to = None;
                        }
                        if let Some(index) = focused_row
                            && self.outline_focus != Some(index)
                        {
                            self.outline_focus = Some(index);
                        }
                        self.ui_fonts.observe(ui, start, "outline");
                    }
                    LeftTab::Search => {
                        let start = paint_mark(ui);
                        let mut jump = None;
                        ScrollArea::vertical()
                            .id_salt("workbench-left-search-scroll")
                            .auto_shrink([false, false])
                            .max_height(ui.available_height())
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                jump = self.text.search_panel(ui, &self.host, &colors);
                            });
                        self.ui_fonts
                            .observe(ui, start, "search input, result or error");
                        if let Some((page, point)) = jump {
                            if self.index != page {
                                self.page(page);
                                self.outline_active = None;
                            }
                            self.text.reveal = Some(point);
                            ui.ctx().request_repaint();
                        }
                    }
                    LeftTab::Bookmarks => {
                        let start = paint_mark(ui);
                        let supported = (self.title == EDITION && self.edition.is_some())
                            || (self.title == "Local" && self.local_edition.is_some());
                        let resolved_summary = self.resolved_location.as_ref().map(|r| r.summary());
                        let error = self.location_error.clone();
                        let message = self.location_message.clone();
                        ScrollArea::vertical()
                            .id_salt("workbench-left-bookmarks-scroll")
                            .auto_shrink([false, false])
                            .max_height(ui.available_height())
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                if !supported {
                                    ui.add(egui::Label::new(
                                        RichText::new(
                                            "Location files need a Bridge or Local edition layout. Raw Typst previews have no saved reading locations.",
                                        )
                                        .size(FONT_CAPTION)
                                        .color(colors.secondary),
                                    )
                                    .wrap());
                                    return;
                                }
                                ui.add(caption_label(
                                    "Location files stay local and may contain excerpt and context with sensitive text.",
                                    &colors,
                                    true,
                                ));
                                ui.add_space(4.);
                                ui.add(caption_label("Location file path", &colors, false));
                                let path_response = if self.title == EDITION {
                                    ui.add_sized(
                                        [ui.available_width(), MIN_HIT],
                                        TextEdit::singleline(&mut self.bridge_location_path)
                                            .char_limit(1024),
                                    )
                                } else {
                                    ui.add_sized(
                                        [ui.available_width(), MIN_HIT],
                                        TextEdit::singleline(&mut self.local_location_path)
                                            .char_limit(1024),
                                    )
                                };
                                if path_response.has_focus() {
                                    draw_focus_ring(ui, &path_response, &colors);
                                }
                                ui.add_space(4.);
                                let button_width =
                                    ((ui.available_width() - SPACING) / 2.).max(48.);
                                ui.horizontal(|ui| {
                                    if workbench_button_sized(
                                        ui,
                                        "Save location",
                                        button_width,
                                        &colors,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        actions.push(WorkspaceAction::SaveLocation);
                                    }
                                    if workbench_button_sized(
                                        ui,
                                        "Load location",
                                        button_width,
                                        &colors,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        actions.push(WorkspaceAction::LoadLocation);
                                    }
                                });
                                if let Some(summary) = &resolved_summary {
                                    ui.add(caption_label(summary, &colors, true));
                                }
                                if let Some(error) = &error {
                                    ui.add(egui::Label::new(
                                        RichText::new(error)
                                            .size(FONT_CAPTION)
                                            .color(colors.danger),
                                    )
                                    .wrap());
                                }
                                if !message.is_empty() {
                                    ui.add(caption_label(&message, &colors, true));
                                }
                            });
                        self.ui_fonts.observe(ui, start, "bookmark or error");
                    }
                }
            });
        });
    }

    fn right_panel(
        &mut self,
        root_ui: &mut Ui,
        rect: Rect,
        colors: Palette,
        detached: bool,
        zone: WidthZone,
        actions: &mut Vec<WorkspaceAction>,
    ) {
        child_area(root_ui, rect, Layout::top_down(Align::Min), |ui| {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(0), colors.panel);
            ui.painter().rect_stroke(
                rect.shrink(0.5),
                CornerRadius::same(0),
                Stroke::new(1., colors.border),
                StrokeKind::Inside,
            );
            let inner = rect.shrink(8.);
            child_area(ui, inner, Layout::top_down(Align::Min), |ui| {
                let start_header = paint_mark(ui);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Inspector")
                            .size(FONT_HEADING)
                            .color(colors.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workbench_button_sized(ui, "Close", 56., &colors, false).clicked() {
                            actions.push(WorkspaceAction::ToggleRight);
                        }
                    });
                });
                if detached
                    && workbench_button_sized(
                        ui,
                        "Return to page",
                        ui.available_width(),
                        &colors,
                        true,
                    )
                    .clicked()
                {
                    actions.push(WorkspaceAction::ReturnToCanvas);
                }
                self.ui_fonts.observe(ui, start_header, "workspace sidebar");

                ScrollArea::vertical()
                    .id_salt("workbench-right-inspector-scroll")
                    .auto_shrink([false, false])
                    .max_height(ui.available_height())
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        // T56 status integration and T57 recipe_panel both attach at this single inspector
                        // insertion point. No placeholder recipe or status controls are rendered before them.
                        let start_paper = paint_mark(ui);
                        ui.label(
                            RichText::new("Paper")
                                .size(FONT_HEADING)
                                .color(colors.text),
                        );
                        if self.title == EDITION
                            && let Some(edition) = self.edition.as_ref()
                        {
                            let columns = edition.columns();
                            ui.horizontal(|ui| {
                                for target in Columns::ALL {
                                    if workbench_button(
                                        ui,
                                        target.label(),
                                        &colors,
                                        columns == target,
                                    )
                                    .clicked()
                                    {
                                        actions.push(WorkspaceAction::BridgeColumns(target));
                                    }
                                }
                            });
                            let pages = edition
                                .prepared()
                                .map_or(0, |prepared| prepared.pages);
                            let revision = edition
                                .prepared()
                                .map_or((0, 0), |prepared| prepared.revision);
                            ui.add(caption_label(
                                &format!(
                                    "{} | {} pages | print compiles {} | layout gen {} | revision {:?}",
                                    columns.label(),
                                    pages,
                                    edition.print_compiles(),
                                    edition.layout_generation(),
                                    revision
                                ),
                                &colors,
                                true,
                            ));
                        } else if self.title == "Local"
                            && let Some(edition) = self.local_edition.as_ref()
                        {
                            let columns = edition.columns();
                            ui.horizontal(|ui| {
                                for target in Columns::ALL {
                                    if workbench_button(
                                        ui,
                                        target.label(),
                                        &colors,
                                        columns == target,
                                    )
                                    .clicked()
                                    {
                                        actions.push(WorkspaceAction::LocalColumns(target));
                                    }
                                }
                            });
                            ui.add(caption_label(
                                &format!(
                                    "{} | {} pages | print compiles {} | layout gen {} | revision {:?}",
                                    columns.label(),
                                    edition.pages(),
                                    edition.print_compiles(),
                                    edition.layout_generation(),
                                    edition.prepared().revision
                                ),
                                &colors,
                                true,
                            ));
                        } else {
                            ui.add(egui::Label::new(
                                RichText::new(
                                    "Raw Typst preview: paper pages come from the real engine. Structural contents and two-column switching are unavailable.",
                                )
                                .size(FONT_CAPTION)
                                .color(colors.secondary),
                            )
                            .wrap());
                        }
                        self.ui_fonts.observe(ui, start_paper, "workspace sidebar");
                        ui.separator();

                        let start_web = paint_mark(ui);
                        ui.label(
                            RichText::new("Web")
                                .size(FONT_HEADING)
                                .color(colors.text),
                        );
                        if self.title == EDITION
                            && let Some(edition) = self.edition.as_ref()
                        {
                            let current = edition.web_scale();
                            ui.horizontal(|ui| {
                                for scale in [WebScale::Percent100, WebScale::Percent150, WebScale::Percent200] {
                                    if workbench_button(
                                        ui,
                                        scale.label(),
                                        &colors,
                                        current == scale,
                                    )
                                    .clicked()
                                    {
                                        actions.push(WorkspaceAction::BridgeWeb(scale));
                                    }
                                }
                            });
                            ui.add(caption_label(
                                &format!(
                                    "Offline HTML snapshot: {} bytes. No embedded Web preview and no EPUB export.",
                                    edition.web_bytes(current)
                                ),
                                &colors,
                                true,
                            ));
                        } else if self.title == "Local"
                            && let Some(edition) = self.local_edition.as_ref()
                        {
                            let current = edition.web_scale();
                            ui.horizontal(|ui| {
                                for scale in [WebScale::Percent100, WebScale::Percent150, WebScale::Percent200] {
                                    if workbench_button(
                                        ui,
                                        scale.label(),
                                        &colors,
                                        current == scale,
                                    )
                                    .clicked()
                                    {
                                        actions.push(WorkspaceAction::LocalWeb(scale));
                                    }
                                }
                            });
                            ui.add(caption_label(
                                &format!(
                                    "Offline HTML snapshot: {} bytes. No embedded Web preview and no EPUB export.",
                                    edition.current_web_bytes()
                                ),
                                &colors,
                                true,
                            ));
                        } else {
                            ui.add(egui::Label::new(
                                RichText::new(
                                    "Web and EPUB are unavailable for raw .typ input. Paper pages only; no .typ to Web or EPUB conversion.",
                                )
                                .size(FONT_CAPTION)
                                .color(colors.secondary),
                            )
                            .wrap());
                        }
                        self.ui_fonts.observe(ui, start_web, "workspace sidebar");
                        ui.separator();

                        let start_ui = paint_mark(ui);
                        ui.label(
                            RichText::new("UI & text")
                                .size(FONT_HEADING)
                                .color(colors.text),
                        );
                        if let Some(summary) = self.ui_fonts.summary() {
                            let response = ui.add(egui::Label::new(
                                RichText::new(summary)
                                    .size(FONT_CAPTION)
                                    .color(colors.danger),
                            )
                            .wrap());
                            response.on_hover_text(self.ui_fonts.details());
                        } else {
                            ui.add(caption_label(
                                "No missing UI glyphs observed in visible controls.",
                                &colors,
                                true,
                            ));
                        }
                        if self.title == "Local"
                            && let Some(edition) = self.local_edition.as_ref()
                        {
                            let options = edition.options();
                            ui.add(caption_label(
                                &format!(
                                    "Body font: {} | format: {} | title: {}",
                                    options.body_font,
                                    edition.format().as_str(),
                                    edition.title()
                                ),
                                &colors,
                                true,
                            ));
                            if let Some(warning) = edition.warning() {
                                ui.add(egui::Label::new(
                                    RichText::new(format!("Document warning: {warning}"))
                                        .size(FONT_CAPTION)
                                        .color(colors.warning),
                                )
                                .wrap());
                            }
                        }
                        if let Some(error) = &self.local_error {
                            ui.add(egui::Label::new(
                                RichText::new(error)
                                    .size(FONT_CAPTION)
                                    .color(colors.danger),
                            )
                            .wrap());
                        }
                        if self.title == EDITION
                            && let Some(edition) = self.edition.as_ref()
                        {
                            if let Some(anchor) = edition.verified() {
                                ui.add(caption_label(
                                    &format!(
                                        "Bookmark verified: {:?} at page {} ({} fragments)",
                                        anchor.quote,
                                        anchor.page,
                                        anchor.geometry.fragments.len()
                                    ),
                                    &colors,
                                    true,
                                ));
                            } else if let Some(bookmark) = edition.bookmark() {
                                ui.add(caption_label(
                                    &format!(
                                        "Bookmark: {:?} | default {:?}",
                                        bookmark.quote, DEFAULT_QUOTE
                                    ),
                                    &colors,
                                    true,
                                ));
                            }
                            if let Some(error) = edition.locate_error() {
                                ui.add(egui::Label::new(
                                    RichText::new(format!("Bookmark error: {error}"))
                                        .size(FONT_CAPTION)
                                        .color(colors.danger),
                                )
                                .wrap());
                            }
                            if workbench_button(ui, "Relocate quote", &colors, false).clicked() {
                                actions.push(WorkspaceAction::RelocateQuote);
                            }
                        }
                        if !self.location_message.is_empty() {
                            ui.add(caption_label(&self.location_message, &colors, true));
                        }
                        if let Some(error) = &self.location_error {
                            ui.add(egui::Label::new(
                                RichText::new(error)
                                    .size(FONT_CAPTION)
                                    .color(colors.danger),
                            )
                            .wrap());
                        }
                        if self.title != "Local" && self.title != EDITION {
                            ui.add(caption_label(
                                "System UI fonts are used as-is; document fonts come from the input or its font directory. Location files are available in Bridge and Local editions.",
                                &colors,
                                true,
                            ));
                        }
                        self.ui_fonts.observe(ui, start_ui, "workspace sidebar");
                        ui.separator();

                        let start_diag = paint_mark(ui);
                        ui.label(
                            RichText::new("Diagnostics")
                                .size(FONT_HEADING)
                                .color(colors.text),
                        );
                        let toggle_label = if self.diagnostics {
                            "Hide details"
                        } else {
                            "Show details"
                        };
                        if workbench_button(ui, toggle_label, &colors, false).clicked() {
                            actions.push(WorkspaceAction::ToggleDiagnostics);
                        }
                        ui.add(caption_label(
                            &format!(
                                "Layout {} | page {}/{} | zoom {:.0}% | uploads {} | pending {} | stale opens {}",
                                zone.label(),
                                self.index + 1,
                                self.pages,
                                self.camera.zoom * 100.,
                                self.texture.uploads,
                                self.pending.is_some(),
                                self.open_worker.stale_discarded()
                            ),
                            &colors,
                            true,
                        ));
                        if self.diagnostics {
                            if !self.detail.is_empty() {
                                ui.add(caption_label(&self.detail, &colors, true));
                            }
                            if !self.text.metrics.is_empty() {
                                ui.add(caption_label(&self.text.metrics, &colors, true));
                            }
                            if let Some(report) = self.local_memory_report() {
                                ui.add(caption_label(
                                    &format!("Memory: {}", report.summary()),
                                    &colors,
                                    true,
                                ));
                            }
                            if let Some(edition) = &self.edition {
                                let summary = edition.summary();
                                ui.add(caption_label(
                                    &format!(
                                        "Bridge fixture: pages={} compiles={} parse={} gen={} web={} bytes={} | typst={} B sections={} inline={} display={} figures={} content_ids={}",
                                        edition.prepared().map_or(0, |prepared| prepared.pages),
                                        edition.print_compiles(),
                                        edition.parse_count(),
                                        edition.layout_generation(),
                                        edition.web_scale().label(),
                                        edition.current_web_html().source.len(),
                                        edition.prepared().map_or(0, |prepared| prepared.typst_source_bytes),
                                        summary.sections,
                                        summary.inline_math,
                                        summary.display_math,
                                        summary.figures,
                                        summary.content_ids
                                    ),
                                    &colors,
                                    true,
                                ));
                            }
                            if let Some(edition) = &self.local_edition {
                                ui.add(caption_label(
                                    &format!(
                                        "Local {}: {} | pages={} compiles={} parse={} gen={} web={} html={} B source={} B assets={} B",
                                        edition.format().as_str(),
                                        edition.columns().label(),
                                        edition.pages(),
                                        edition.print_compiles(),
                                        edition.source().parse_count(),
                                        edition.layout_generation(),
                                        edition.web_scale().label(),
                                        edition.current_web_bytes(),
                                        edition.source().source_bytes(),
                                        edition.source().asset_bytes()
                                    ),
                                    &colors,
                                    true,
                                ));
                            }
                        }
                        self.ui_fonts
                            .observe(ui, start_diag, "diagnostics or error");
                    });
            });
        });
    }

    fn status_bar(
        &mut self,
        ui: &mut Ui,
        layout: &WorkbenchLayout,
        colors: Palette,
        actions: &mut Vec<WorkspaceAction>,
    ) {
        let start = paint_mark(ui);
        ui.painter()
            .rect_filled(layout.status, CornerRadius::same(0), colors.panel);
        ui.painter().line_segment(
            [
                pos2(layout.status.left(), layout.status.top() + 0.5),
                pos2(layout.status.right(), layout.status.top() + 0.5),
            ],
            Stroke::new(1., colors.border),
        );
        let title = self.current_title();
        let mut text = self.document_state.summary(&title, self.pages);
        let recovery = self.document_state.recovery();
        if !recovery.is_empty() {
            text.push_str(" — ");
            text.push_str(recovery);
        }
        if !self.ui_message.is_empty() {
            text.push_str(" | ");
            text.push_str(&self.ui_message);
        }
        let issue = self.document_state.is_issue();
        let busy = self.document_state.is_busy();
        let color = if issue {
            colors.danger
        } else if busy {
            colors.accent
        } else {
            colors.secondary
        };
        let inner = layout.status.shrink2(vec2(8., 0.));
        child_area(ui, inner, Layout::left_to_right(Align::Center), |ui| {
            let response = ui.add(
                egui::Label::new(RichText::new(&text).size(FONT_CAPTION).color(color)).truncate(),
            );
            let response = response.on_hover_text(&text);
            if issue {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if workbench_button_sized(ui, "Dismiss", 68., &colors, false).clicked() {
                        actions.push(WorkspaceAction::DismissStatus);
                    }
                });
            }
            let _ = response;
        });
        self.ui_fonts.observe(ui, start, "status or error");
    }

    fn title_window(&mut self, ctx: &Context, colors: Palette, actions: &mut Vec<WorkspaceAction>) {
        let title = self.current_title();
        egui::Window::new("Document title")
            .id(Id::unique("inkfacet-title-window"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .max_width(560.)
            .anchor(Align2::CENTER_TOP, vec2(0., 56.))
            .show(ctx, |ui| {
                let start = paint_mark(ui);
                ui.set_min_width(340.);
                ui.set_max_width(540.);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Document title")
                            .size(FONT_HEADING)
                            .color(colors.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workbench_button_sized(ui, "Close", 56., &colors, false).clicked() {
                            actions.push(WorkspaceAction::ToggleTitle);
                        }
                    });
                });
                ui.add(
                    egui::Label::new(RichText::new(&title).size(FONT_CONTENT).color(colors.text))
                        .wrap(),
                );
                self.ui_fonts.observe(ui, start, "title");
            });
    }

    fn open_window(
        &mut self,
        ctx: &Context,
        layout: &WorkbenchLayout,
        colors: Palette,
        actions: &mut Vec<WorkspaceAction>,
    ) {
        let current = self.current_title();
        let state_text = self.document_state.summary(&current, self.pages);
        let pending = self.open_pending_label.clone();
        let error = self.open_error.clone();
        let max_height = (layout.height - 200.).clamp(120., 440.);
        egui::Window::new("Open local input")
            .id(Id::unique("inkfacet-open-window"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_width(560.)
            .max_width(620.)
            .anchor(Align2::CENTER_CENTER, vec2(0., 0.))
            .show(ctx, |ui| {
                let start = paint_mark(ui);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Open local input")
                            .size(FONT_HEADING)
                            .color(colors.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workbench_button_sized(ui, "Close", 56., &colors, false).clicked() {
                            actions.push(WorkspaceAction::CloseOpenPanel);
                        }
                    });
                });
                ScrollArea::vertical()
                    .id_salt("workbench-open-scroll")
                    .auto_shrink([false, false])
                    .max_height(max_height)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(caption_label(
                            &format!("Current: {current}. {state_text}"),
                            &colors,
                            true,
                        ));
                        ui.add_space(4.);
                        ui.add(caption_label("Input path", &colors, false));
                        let path_response = ui.add_sized(
                            [ui.available_width(), MIN_HIT],
                            TextEdit::singleline(&mut self.open_form.input)
                                .char_limit(2048)
                                .hint_text("Trusted local input path"),
                        );
                        if std::mem::take(&mut self.open_focus_pending) {
                            path_response.request_focus();
                        }
                        if path_response.has_focus() {
                            draw_focus_ring(ui, &path_response, &colors);
                        }
                        ui.add_space(4.);
                        ui.add(caption_label("Input format", &colors, false));
                        ui.horizontal_wrapped(|ui| {
                            let current_target = self.open_form.target;
                            for target in OpenTarget::ALL {
                                let active = current_target == target;
                                if workbench_button(ui, target.label(), &colors, active).clicked()
                                    && !active
                                {
                                    self.open_form.target = target;
                                    match target {
                                        OpenTarget::Typst => {
                                            self.open_form.body_font.clear();
                                            self.open_form.assets_dir.clear();
                                            self.open_form.allow_content_newlines = false;
                                        }
                                        OpenTarget::Markdown => {
                                            self.open_form.assets_dir.clear();
                                            self.open_form.allow_content_newlines = false;
                                        }
                                        OpenTarget::ChapterHtml => {
                                            self.open_form.allow_content_newlines = false;
                                        }
                                        OpenTarget::ChapterJson => {}
                                    }
                                    self.open_error = None;
                                }
                            }
                        });
                        let target = self.open_form.target;
                        ui.add_space(4.);
                        if target == OpenTarget::Typst {
                            ui.add(caption_label("Font directory (optional)", &colors, false));
                            let response = ui.add_sized(
                                [ui.available_width(), MIN_HIT],
                                TextEdit::singleline(&mut self.open_form.font_dir)
                                    .char_limit(2048)
                                    .hint_text("Optional Typst font directory"),
                            );
                            if response.has_focus() {
                                draw_focus_ring(ui, &response, &colors);
                            }
                            ui.add(caption_label(
                                "Typst .typ input is paper-only; Web and EPUB are unavailable. Document fonts stay with this input.",
                                &colors,
                                true,
                            ));
                        } else {
                            ui.add(caption_label("Font directory (required)", &colors, false));
                            let response = ui.add_sized(
                                [ui.available_width(), MIN_HIT],
                                TextEdit::singleline(&mut self.open_form.font_dir)
                                    .char_limit(2048)
                                    .hint_text("Trusted font directory"),
                            );
                            if response.has_focus() {
                                draw_focus_ring(ui, &response, &colors);
                            }
                            ui.add_space(4.);
                            ui.add(caption_label("Body font family (required)", &colors, false));
                            let response = ui.add_sized(
                                [ui.available_width(), MIN_HIT],
                                TextEdit::singleline(&mut self.open_form.body_font)
                                    .char_limit(256)
                                    .hint_text("Font family name"),
                            );
                            if response.has_focus() {
                                draw_focus_ring(ui, &response, &colors);
                            }
                            if target != OpenTarget::Markdown {
                                ui.add_space(4.);
                                ui.add(caption_label(
                                    "Assets root (optional HTML/JSON)",
                                    &colors,
                                    false,
                                ));
                                let response = ui.add_sized(
                                    [ui.available_width(), MIN_HIT],
                                    TextEdit::singleline(&mut self.open_form.assets_dir)
                                        .char_limit(2048)
                                        .hint_text("Optional assets directory"),
                                );
                                if response.has_focus() {
                                    draw_focus_ring(ui, &response, &colors);
                                }
                            }
                            if target == OpenTarget::ChapterJson {
                                ui.add_space(4.);
                                let response = ui.add(egui::Checkbox::new(
                                    &mut self.open_form.allow_content_newlines,
                                    "Allow content newlines (chapter-json only)",
                                ));
                                if response.has_focus() {
                                    draw_focus_ring(ui, &response, &colors);
                                }
                            }
                        }
                        if let Some(error) = &error {
                            ui.add_space(4.);
                            ui.add(egui::Label::new(
                                RichText::new(error)
                                    .size(FONT_CAPTION)
                                    .color(colors.danger),
                            )
                            .wrap());
                        }
                        if let Some(label) = &pending {
                            ui.add_space(4.);
                            ui.add(egui::Label::new(
                                RichText::new(format!(
                                    "Opening {label}. Previous document stays available; Open replaces this queued request."
                                ))
                                .size(FONT_CAPTION)
                                .color(colors.accent),
                            )
                            .wrap());
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    let label = if pending.is_some() {
                        "Replace with this input"
                    } else {
                        "Open"
                    };
                    let width = if pending.is_some() { 184. } else { 88. };
                    if workbench_button_sized(ui, label, width, &colors, true).clicked() {
                        actions.push(WorkspaceAction::SubmitOpen);
                    }
                    if pending.is_some()
                        && workbench_button_sized(ui, "Cancel pending", 140., &colors, false)
                            .clicked()
                    {
                        actions.push(WorkspaceAction::CancelOpen);
                    }
                });
                self.ui_fonts.observe(ui, start, "open panel or error");
            });
    }

    fn export_window(
        &mut self,
        ctx: &Context,
        layout: &WorkbenchLayout,
        colors: Palette,
        actions: &mut Vec<WorkspaceAction>,
    ) {
        let capability = self.export_capability();
        let max_height = (layout.height - 220.).clamp(120., 420.);
        let status = self.export_panel_status.clone();
        let ui_message = self.ui_message.clone();
        let live_export = match capability {
            ExportCapability::Bridge => self
                .edition
                .as_ref()
                .and_then(|edition| edition.export())
                .cloned(),
            ExportCapability::LocalEdition => self
                .local_edition
                .as_ref()
                .and_then(|edition| edition.export())
                .cloned(),
            ExportCapability::Unsupported => None,
        };
        let live_owned = live_export
            .as_ref()
            .is_some_and(|export| export.still_owned());
        let (target_label, version_label, web_bytes, target_note) = match capability {
            ExportCapability::Bridge => {
                let edition = self.edition.as_ref().unwrap();
                let pages = edition.prepared().map_or(0, |prepared| prepared.pages);
                let revision = edition
                    .prepared()
                    .map_or((0, 0), |prepared| prepared.revision);
                (
                    "Bridge edition (paper pages and offline Web snapshot)".to_string(),
                    format!(
                        "{} | {} pages | Web {} | print compiles {} | layout gen {} | revision {:?}",
                        edition.columns().label(),
                        pages,
                        edition.web_scale().label(),
                        edition.print_compiles(),
                        edition.layout_generation(),
                        revision
                    ),
                    edition.web_bytes(edition.web_scale()),
                    String::new(),
                )
            }
            ExportCapability::LocalEdition => {
                let edition = self.local_edition.as_ref().unwrap();
                (
                    format!(
                        "Local {} edition: {}",
                        edition.format().as_str(),
                        edition.title()
                    ),
                    format!(
                        "{} | {} pages | Web {} | print compiles {} | layout gen {} | revision {:?}",
                        edition.columns().label(),
                        edition.pages(),
                        edition.web_scale().label(),
                        edition.print_compiles(),
                        edition.layout_generation(),
                        edition.prepared().revision
                    ),
                    edition.current_web_bytes(),
                    edition.warning().map_or_else(String::new, |warning| {
                        format!("Document warning: {warning}")
                    }),
                )
            }
            ExportCapability::Unsupported => (
                "Unsupported input".to_string(),
                String::new(),
                0,
                String::new(),
            ),
        };
        egui::Window::new("Export")
            .id(Id::unique("inkfacet-export-window"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_width(520.)
            .max_width(580.)
            .anchor(Align2::CENTER_CENTER, vec2(0., 0.))
            .show(ctx, |ui| {
                let start = paint_mark(ui);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Export")
                            .size(FONT_HEADING)
                            .color(colors.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if workbench_button_sized(ui, "Close", 56., &colors, false).clicked() {
                            actions.push(WorkspaceAction::CloseExport);
                        }
                    });
                });
                ScrollArea::vertical()
                    .id_salt("workbench-export-scroll")
                    .auto_shrink([false, false])
                    .max_height(max_height)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if capability == ExportCapability::Unsupported {
                            ui.add(egui::Label::new(
                                RichText::new(
                                    "HTML export is unavailable for this raw .typ input. Viewer renders paper only; .typ cannot be converted to Web or EPUB here. Open a Local edition (Markdown, chapter HTML or chapter JSON) or the Bridge edition to export offline HTML.",
                                )
                                .size(FONT_CONTENT)
                                .color(colors.danger),
                            )
                            .wrap());
                            return;
                        }
                        ui.add(caption_label("Target", &colors, false));
                        ui.add(egui::Label::new(
                            RichText::new(&target_label)
                                .size(FONT_CONTENT)
                                .color(colors.text),
                        )
                        .wrap());
                        ui.add(caption_label("Version", &colors, false));
                        ui.add(caption_label(&version_label, &colors, true));
                        ui.add(caption_label(
                            &format!(
                                "HTML output: {web_bytes} bytes. Offline HTML only; no embedded preview and no EPUB.",
                                web_bytes = web_bytes
                            ),
                            &colors,
                            true,
                        ));
                        if !target_note.is_empty() {
                            ui.add(caption_label(&target_note, &colors, true));
                        }
                        ui.add_space(4.);
                        ui.add(caption_label("HTML output path", &colors, false));
                        let path_response = if capability == ExportCapability::Bridge {
                            ui.add_sized(
                                [ui.available_width(), MIN_HIT],
                                TextEdit::singleline(&mut self.export_path).char_limit(1024),
                            )
                        } else {
                            ui.add_sized(
                                [ui.available_width(), MIN_HIT],
                                TextEdit::singleline(&mut self.local_export_path).char_limit(1024),
                            )
                        };
                        if path_response.has_focus() {
                            draw_focus_ring(ui, &path_response, &colors);
                        }
                        ui.add_space(4.);
                        if workbench_button_sized(
                            ui,
                            "Export HTML",
                            ui.available_width(),
                            &colors,
                            true,
                        )
                        .clicked()
                        {
                            actions.push(WorkspaceAction::ConfirmExport);
                        }
                        let copy_width = ((ui.available_width() - SPACING) / 2.).max(48.);
                        ui.horizontal(|ui| {
                            if workbench_button_enabled_sized(
                                ui,
                                "Copy path",
                                copy_width,
                                &colors,
                                false,
                                live_owned,
                            )
                            .clicked()
                            {
                                actions.push(WorkspaceAction::ExportCopyPath);
                            }
                            if workbench_button_enabled_sized(
                                ui,
                                "Open in browser",
                                copy_width,
                                &colors,
                                false,
                                live_owned,
                            )
                            .clicked()
                            {
                                actions.push(WorkspaceAction::ExportOpenBrowser);
                            }
                        });
                        if let Some(status) = &status {
                            ui.add_space(4.);
                            ui.add(egui::Label::new(
                                RichText::new(&status.message)
                                    .size(FONT_CAPTION)
                                    .color(if status.ok {
                                        colors.accent
                                    } else {
                                        colors.danger
                                    }),
                            )
                            .wrap());
                        }
                        if let Some(export) = &live_export {
                            ui.add_space(4.);
                            ui.add(caption_label(
                                &format!(
                                    "Last successful export: {} bytes | Web {} | revision {:?} | path {} | file still owned: {}",
                                    export.bytes(),
                                    export.web_scale().label(),
                                    export.revision(),
                                    export.copy_text(),
                                    export.still_owned()
                                ),
                                &colors,
                                true,
                            ));
                        }
                        if !ui_message.is_empty() {
                            ui.add_space(4.);
                            ui.add(caption_label(&ui_message, &colors, true));
                        }
                    });
                self.ui_fonts.observe(ui, start, "export panel or error");
            });
    }

    fn apply_action(&mut self, ctx: &Context, layout: &WorkbenchLayout, action: WorkspaceAction) {
        match action {
            WorkspaceAction::OpenPanel => {
                self.workspace.open_panel = true;
                self.workspace.export_panel = false;
                self.workspace.title_expanded = false;
                self.workspace.more_open = false;
                self.open_error = None;
                self.open_focus_pending = true;
            }
            WorkspaceAction::CloseOpenPanel => {
                self.workspace.open_panel = false;
                self.open_error = None;
                self.restore_focus(ctx);
            }
            WorkspaceAction::SubmitOpen => self.submit_open(),
            WorkspaceAction::CancelOpen => {
                let had_pending = self.open_worker.cancel();
                self.open_pending_label = None;
                if had_pending {
                    self.document_state = DocumentState::Stale {
                        detail: "Open cancelled before a result was installed".into(),
                    };
                    self.ui_message = "Open cancelled; current document kept".to_string();
                }
            }
            WorkspaceAction::DismissStatus => {
                self.open_error = None;
                if self.document_state.is_issue() {
                    self.document_state = if self.pages > 0 {
                        DocumentState::Ready
                    } else {
                        DocumentState::Empty
                    };
                }
            }
            WorkspaceAction::ToggleMore => {
                self.workspace.more_open = !self.workspace.more_open;
            }
            WorkspaceAction::SelectTarget(name) => {
                self.workspace.more_open = false;
                self.select(name);
            }
            WorkspaceAction::PreviousPage => {
                if self.index > 0 {
                    self.page(self.index - 1);
                    self.outline_active = None;
                }
            }
            WorkspaceAction::NextPage => {
                if self.pages > 0 && self.index + 1 < self.pages as i64 {
                    self.page(self.index + 1);
                    self.outline_active = None;
                }
            }
            WorkspaceAction::CommitPage => match parse_page_input(&self.page_input, self.pages) {
                Ok(index) => {
                    if index != self.index {
                        self.page(index);
                        self.outline_active = None;
                    }
                    self.page_input = (index + 1).to_string();
                    self.page_input_dirty = false;
                }
                Err(error) => {
                    self.ui_message = error;
                    self.page_input = (self.index + 1).to_string();
                    self.page_input_dirty = false;
                }
            },
            WorkspaceAction::ZoomIn => self.step_zoom(1.1, ctx, layout),
            WorkspaceAction::ZoomOut => self.step_zoom(1. / 1.1, ctx, layout),
            WorkspaceAction::FitWidth => {
                self.fit = FitMode::Width;
                self.center = true;
                self.workspace.more_open = false;
            }
            WorkspaceAction::FitPage => {
                self.fit = FitMode::Page;
                self.center = true;
                self.workspace.more_open = false;
            }
            WorkspaceAction::ZoomReset => {
                self.fit = FitMode::Free;
                self.camera.zoom = 1.0;
                self.center = true;
                self.workspace.more_open = false;
            }
            WorkspaceAction::ToggleLeft => {
                self.workspace.toggle_left(layout.width);
                self.workspace.more_open = false;
                self.workspace.title_expanded = false;
            }
            WorkspaceAction::ToggleRight => {
                self.workspace.toggle_right(layout.width);
                self.workspace.more_open = false;
                self.workspace.title_expanded = false;
            }
            WorkspaceAction::ReturnToCanvas => {
                self.workspace.return_to_canvas(layout.width);
                self.workspace.more_open = false;
                self.workspace.title_expanded = false;
                self.restore_focus(ctx);
            }
            WorkspaceAction::SetTheme(mode) => {
                self.workspace.theme = mode;
                self.workspace.more_open = false;
            }
            WorkspaceAction::ToggleTitle => {
                self.workspace.title_expanded = !self.workspace.title_expanded;
                self.workspace.more_open = false;
                if !self.workspace.title_expanded {
                    self.restore_focus(ctx);
                }
            }
            WorkspaceAction::ToggleExport => {
                if self.workspace.export_panel {
                    self.workspace.export_panel = false;
                } else {
                    self.workspace.export_panel = true;
                    self.workspace.open_panel = false;
                    self.workspace.title_expanded = false;
                    self.workspace.more_open = false;
                }
            }
            WorkspaceAction::CloseExport => {
                self.workspace.export_panel = false;
                self.restore_focus(ctx);
            }
            WorkspaceAction::ConfirmExport => match self.export_capability() {
                ExportCapability::Bridge => {
                    let path = self.export_path.trim().to_string();
                    if path.is_empty() {
                        self.export_panel_status = Some(ExportPanelStatus {
                            ok: false,
                            message: "Enter an HTML output path.".into(),
                        });
                    } else {
                        self.export_bridge_html(Path::new(&path));
                    }
                }
                ExportCapability::LocalEdition => {
                    let path = self.local_export_path.trim().to_string();
                    if path.is_empty() {
                        self.export_panel_status = Some(ExportPanelStatus {
                            ok: false,
                            message: "Enter an HTML output path.".into(),
                        });
                    } else {
                        self.export_local_html(Path::new(&path));
                    }
                }
                ExportCapability::Unsupported => {
                    self.export_panel_status = Some(ExportPanelStatus {
                        ok: false,
                        message: "HTML export is unavailable for this raw .typ input.".into(),
                    });
                }
            },
            WorkspaceAction::ExportCopyPath => match self.export_capability() {
                ExportCapability::Bridge => self.copy_edition_path(ctx),
                ExportCapability::LocalEdition => self.copy_local_path(ctx),
                ExportCapability::Unsupported => {
                    self.ui_message = "No successful export to copy".into();
                }
            },
            WorkspaceAction::ExportOpenBrowser => match self.export_capability() {
                ExportCapability::Bridge => self.open_edition_browser(),
                ExportCapability::LocalEdition => self.open_local_browser(),
                ExportCapability::Unsupported => {
                    self.ui_message = "No successful export to open".into();
                }
            },
            WorkspaceAction::LeftTab(tab) => self.workspace.left_tab = tab,
            WorkspaceAction::OutlineJump(index) => {
                if self.title == EDITION {
                    self.bridge_jump(index);
                } else if self.title == "Local" && self.local_edition.is_some() {
                    self.local_jump(index);
                }
            }
            WorkspaceAction::SaveLocation => {
                let path = if self.title == EDITION && self.edition.is_some() {
                    Some(self.bridge_location_path.trim().to_string())
                } else if self.title == "Local" && self.local_edition.is_some() {
                    Some(self.local_location_path.trim().to_string())
                } else {
                    None
                };
                match path {
                    Some(path) if !path.is_empty() => {
                        self.save_reading_location(Path::new(&path));
                    }
                    Some(_) => {
                        self.location_error = Some("Enter a location file path.".into());
                    }
                    None => {
                        self.location_error =
                            Some("Location files need a Bridge or Local edition layout.".into());
                    }
                }
            }
            WorkspaceAction::LoadLocation => {
                let path = if self.title == EDITION && self.edition.is_some() {
                    Some(self.bridge_location_path.trim().to_string())
                } else if self.title == "Local" && self.local_edition.is_some() {
                    Some(self.local_location_path.trim().to_string())
                } else {
                    None
                };
                match path {
                    Some(path) if !path.is_empty() => {
                        self.load_reading_location(Path::new(&path));
                    }
                    Some(_) => {
                        self.location_error = Some("Enter a location file path.".into());
                    }
                    None => {
                        self.location_error =
                            Some("Location files need a Bridge or Local edition layout.".into());
                    }
                }
            }
            WorkspaceAction::ToggleDiagnostics => {
                self.diagnostics = !self.diagnostics;
                self.workspace.more_open = false;
            }
            WorkspaceAction::BridgeColumns(target) => self.switch_edition_columns(target),
            WorkspaceAction::BridgeWeb(scale) => self.set_edition_web_scale(scale),
            WorkspaceAction::LocalColumns(target) => self.switch_local_columns(target),
            WorkspaceAction::LocalWeb(scale) => self.set_local_web_scale(scale),
            WorkspaceAction::RelocateQuote => self.relocate_edition_quote(),
            WorkspaceAction::FocusSearch => {
                if !self.workspace.left_open {
                    self.workspace.toggle_left(layout.width);
                }
                self.workspace.left_tab = LeftTab::Search;
                self.workspace.more_open = false;
                self.text.request_search_focus();
            }
            WorkspaceAction::CloseOverlays => {
                self.workspace.title_expanded = false;
                self.workspace.more_open = false;
                self.restore_focus(ctx);
            }
        }
    }

    fn step_zoom(&mut self, factor: f64, ctx: &Context, layout: &WorkbenchLayout) {
        let zoom = (self.camera.zoom * factor).clamp(0.05, 8.);
        let focus = layout
            .canvas_net
            .map(|rect| [rect.width() as f64 / 2., rect.height() as f64 / 2.])
            .unwrap_or([0., 0.]);
        self.fit = FitMode::Free;
        self.center = false;
        self.camera
            .zoom_at(focus, zoom, f64::from(ctx.pixels_per_point()));
    }

    fn position(&mut self, extent: [f64; 2]) {
        if let Some(previous) = self.canvas_extent
            && previous != extent
        {
            // Keep the paper centered on the canvas as panels open, close or
            // the window resizes; user pans still keep their relative offset.
            self.camera.offset[0] += (extent[0] - previous[0]) / 2.;
            self.camera.offset[1] += (extent[1] - previous[1]) / 2.;
        }
        self.canvas_extent = Some(extent);
        let Some((w, h)) = self.size else { return };
        let page = [f64::from(w), f64::from(h)];
        match self.fit {
            FitMode::Width => {
                self.camera.zoom = (extent[0] / page[0]).clamp(0.05, 8.);
                self.center = true;
            }
            FitMode::Page => {
                self.camera.zoom = (extent[0] / page[0])
                    .min(extent[1] / page[1])
                    .clamp(0.05, 8.);
                self.center = true;
            }
            FitMode::Free => {}
        }
        if let Some((x, y)) = self.text.reveal.take() {
            self.center = false;
            self.camera.offset = [
                extent[0] / 2. - f64::from(x) * self.camera.zoom,
                extent[1] / 2. - f64::from(y) * self.camera.zoom,
            ];
        }
        for i in 0..2 {
            let space = extent[i] - page[i] * self.camera.zoom;
            let offset = &mut self.camera.offset[i];
            if self.center {
                *offset = space / 2.;
            }
            // Always leave a reachable piece of paper after a drag or resize.
            let low = space - extent[i] + MARGIN;
            let high = extent[i] - MARGIN;
            if low <= high {
                *offset = offset.clamp(low, high);
            } else {
                *offset = space / 2.;
            }
        }
        self.center = false;
    }

    fn input(&mut self, response: &egui::Response, dpr: f64) {
        if self.size.is_none() {
            return;
        }
        let mut delta = if self.text.left_pans() || response.dragged_by(egui::PointerButton::Middle)
        {
            response.drag_delta()
        } else {
            egui::Vec2::ZERO
        };
        if response.hovered()
            && let Some(cursor) = response.hover_pos()
        {
            let (scroll, zoom) = response
                .ctx
                .input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
            delta += scroll;
            if zoom != 1. || (self.text.left_pans() && response.double_clicked()) {
                let anchor = cursor - response.rect.min;
                self.fit = FitMode::Free;
                self.center = false;
                let zoom = if response.double_clicked() {
                    if self.camera.zoom < 2. { 2. } else { 1.25 }
                } else {
                    (self.camera.zoom * f64::from(zoom)).clamp(0.05, 8.)
                };
                self.camera
                    .zoom_at([anchor.x.into(), anchor.y.into()], zoom, dpr);
            }
        }
        if delta != egui::Vec2::ZERO {
            self.fit = FitMode::Free;
            self.center = false;
            self.camera.pan([delta.x.into(), delta.y.into()]);
        }
    }

    // Each new document or page clears requested and pending together. For a
    // given page the viewport includes device edges, effective scale and DPR.
    fn refresh(
        &mut self,
        ctx: &Context,
        view: Viewport,
        extent: [f64; 2],
        dpr: f64,
    ) -> Result<(), String> {
        let limit = if self.measure.is_some() {
            VIEW_PIXELS
        } else {
            MAX_PIXELS
        };
        if self.requested != Some(view) {
            self.error = None;
            self.requested = Some(view);
            self.pending = Some(self.host.submit(&self.project, self.index, view, limit)?);
        }
        let Some(key) = &self.pending else {
            return Ok(());
        };
        let Some(frame) = self.host.poll(key)? else {
            return Ok(());
        };
        self.pending = None;
        if view
            .request(frame.size, limit)
            .map_err(|e| e.to_string())?
            .region
            != Some(frame.region)
        {
            return Err("Mismatched viewport".into());
        }
        self.pages = frame.pages;
        self.tile_retained = frame.retained;
        if self.size.replace(frame.size).is_none() && self.measure.is_none() {
            self.position(extent);
            if self
                .camera
                .window(extent, dpr)
                .map_err(|e| e.to_string())?
                .0
                != view
            {
                // First reply supplied page geometry. Never upload it if the
                // resulting centered or fitted view needs a different crop.
                self.requested = None;
                ctx.request_repaint();
                return Ok(());
            }
        }
        let upload = self.texture.submit(ctx, &frame)?;
        if matches!(
            self.document_state,
            DocumentState::FirstOpen | DocumentState::Loading { .. }
        ) {
            self.document_state = if frame.pages == 0 {
                DocumentState::Empty
            } else {
                DocumentState::Ready
            };
        }
        let elapsed = self.launch.elapsed();
        if let Some(m) = &mut self.measure
            && m.record(&frame, Some(upload))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return Ok(());
        }
        if self.texture.uploads == 1 {
            println!(
                "Glow, DPR {dpr}, max edge {}, launch to submission {elapsed:?}",
                ctx.input(|i| i.max_texture_side),
            );
        }
        let [input, start, draw, ready] = frame.marks;
        // Duration's Debug output can use a micro sign absent from both subsets.
        let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.;
        self.detail = format!(
            "{} x {} px at ({}, {})    |    DPR {dpr}\nCache {} KiB    |    {} warnings\nQueue {:.3} ms    Prepare {:.3} ms\nDraw {:.3} ms    Copy {:.3} ms\nSubmit {:.3} ms",
            frame.region.width,
            frame.region.height,
            frame.region.x,
            frame.region.y,
            frame.retained / 1024,
            frame.warnings.len(),
            ms(start - input),
            ms(draw - start),
            ms(ready - draw),
            ms(upload[0]),
            ms(upload[1])
        );
        if self.measure.is_none() && (self.diagnostics || self.texture.uploads == 1) {
            println!(
                "page {}/{} zoom {:.4} upload {} {}",
                self.index + 1,
                self.pages,
                self.camera.zoom,
                self.texture.uploads,
                self.detail
            );
        }
        if frame.generation == 1 {
            for warning in frame.warnings.iter() {
                eprintln!("warning: {warning}");
            }
        }
        // Refresh labels drawn before the canvas without re-submitting work.
        ctx.request_repaint();
        Ok(())
    }

    fn draw_edition_anchor(
        &self,
        response: &egui::Response,
        painter: &egui::Painter,
        target: Rect,
        view: Viewport,
        origin: [f64; 2],
        colors: Palette,
    ) {
        if self.title != EDITION || self.measure.is_some() {
            return;
        }
        let Some(anchor) = self.edition.as_ref().and_then(|edition| edition.verified()) else {
            return;
        };
        let physical = self.index as usize + 1;
        let clipped = painter.with_clip_rect(target);
        for fragment in &anchor.geometry.fragments {
            if fragment.physical != physical {
                continue;
            }
            let corners = [
                fragment.quad.top_left,
                fragment.quad.top_right,
                fragment.quad.bottom_right,
                fragment.quad.bottom_left,
            ];
            let points: Vec<egui::Pos2> = corners
                .into_iter()
                .map(|(x, y)| {
                    let [ux, uy] = view.to_ui([x.into(), y.into()], origin);
                    pos2(
                        response.rect.min.x + ux as f32,
                        response.rect.min.y + uy as f32,
                    )
                })
                .collect();
            let mut outline = points.clone();
            outline.push(points[0]);
            clipped.add(egui::Shape::convex_polygon(
                points,
                Color32::from_rgba_unmultiplied(
                    colors.accent.r(),
                    colors.accent.g(),
                    colors.accent.b(),
                    55,
                ),
                Stroke::new(1.5, colors.accent),
            ));
            clipped.add(egui::Shape::line(outline, Stroke::new(1.5, colors.accent)));
        }
    }

    fn draw_reading_location(
        &self,
        response: &egui::Response,
        painter: &egui::Painter,
        target: Rect,
        view: Viewport,
        origin: [f64; 2],
        colors: Palette,
    ) {
        if self.measure.is_some() {
            return;
        }
        let Some(resolved) = &self.resolved_location else {
            return;
        };
        let physical = self.index as usize + 1;
        let clipped = painter.with_clip_rect(target);
        for fragment in resolved.fragments_on(physical) {
            let corners = [
                fragment.quad.top_left,
                fragment.quad.top_right,
                fragment.quad.bottom_right,
                fragment.quad.bottom_left,
            ];
            let points: Vec<egui::Pos2> = corners
                .into_iter()
                .map(|(x, y)| {
                    let [ux, uy] = view.to_ui([x.into(), y.into()], origin);
                    pos2(
                        response.rect.min.x + ux as f32,
                        response.rect.min.y + uy as f32,
                    )
                })
                .collect();
            let mut outline = points.clone();
            outline.push(points[0]);
            clipped.add(egui::Shape::convex_polygon(
                points,
                Color32::from_rgba_unmultiplied(
                    colors.warning.r(),
                    colors.warning.g(),
                    colors.warning.b(),
                    55,
                ),
                Stroke::new(1.5, colors.warning),
            ));
            clipped.add(egui::Shape::line(outline, Stroke::new(1.5, colors.warning)));
        }
    }

    fn canvas(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        colors: Palette,
        input_enabled: bool,
        _actions: &mut Vec<WorkspaceAction>,
    ) {
        let start = paint_mark(ui);
        let painter = ui.painter().with_clip_rect(area);
        painter.rect_filled(area, CornerRadius::same(0), colors.background);
        let net = area.shrink(PANEL_MARGIN);
        if net.width() < 16. || net.height() < 16. {
            painter.text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                "Canvas is too small; close a side panel or enlarge the window.",
                FontId::proportional(FONT_CONTENT),
                colors.danger,
            );
            self.ui_fonts.observe(ui, start, "page error");
            return;
        }
        let dpr = f64::from(ui.pixels_per_point());
        let sense = if input_enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let response = ui.interact(net, Id::unique("inkfacet-canvas"), sense);
        let extent = [net.width().into(), net.height().into()];
        let window = if let Some(m) = &self.measure {
            m.view(dpr)
                .map(|v| (v, extent.map(|w| (w - 512. / dpr) / 2.)))
        } else {
            if input_enabled {
                self.input(&response, dpr);
            }
            self.position(extent);
            self.camera.window(extent, dpr).map_err(|e| e.to_string())
        };
        let result = window.and_then(|(view, origin)| {
            self.refresh(ui.ctx(), view, extent, dpr)?;
            if self.pending.is_none()
                && self.requested == Some(view)
                && self.error.is_none()
                && let Some(tex) = &self.texture.handle
            {
                let [w, h] = tex.resolution();
                let min = response.rect.min + vec2(origin[0] as f32, origin[1] as f32);
                let target = Rect::from_min_size(min, vec2(w as f32, h as f32) / dpr as f32);
                let shadow = target.translate(vec2(0., 3.)).expand(1.);
                painter.rect_filled(shadow, CornerRadius::same(2), Color32::from_black_alpha(28));
                painter.rect_filled(target, CornerRadius::same(0), Color32::WHITE);
                painter.image(
                    tex.id(),
                    target,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
                painter.rect_stroke(
                    target,
                    CornerRadius::same(0),
                    Stroke::new(1., colors.border),
                    StrokeKind::Inside,
                );
                if self.measure.is_none() {
                    if input_enabled {
                        self.text
                            .poll(ui, &mut self.host, &self.project, self.index);
                    }
                    self.text.overlay(&response, &painter, target, view, origin);
                    self.draw_edition_anchor(&response, &painter, target, view, origin, colors);
                    self.draw_reading_location(&response, &painter, target, view, origin, colors);
                }
                if input_enabled && response.hover_pos().is_some_and(|p| target.contains(p)) {
                    ui.ctx().set_cursor_icon(if !self.text.left_pans() {
                        egui::CursorIcon::Text
                    } else if response.dragged() {
                        egui::CursorIcon::Grabbing
                    } else {
                        egui::CursorIcon::Grab
                    });
                }
            }
            Ok(())
        });
        if let Err(e) = result {
            self.host.invalidate();
            self.pending = None;
            self.texture.handle = None;
            eprintln!("Viewer: {e}");
            self.error = Some(e.clone());
            if matches!(
                self.document_state,
                DocumentState::FirstOpen | DocumentState::Loading { .. }
            ) {
                self.document_state = DocumentState::Failed {
                    error: e,
                    previous: self.current_title(),
                };
            }
        }
        let start_text = paint_mark(ui);
        if let Some(e) = &self.error {
            let message = format!(
                "Could not draw this view. Select a target or use Open.\n{}",
                e.chars().take(80).collect::<String>()
            );
            painter.text(
                net.center(),
                egui::Align2::CENTER_CENTER,
                message,
                FontId::proportional(FONT_CONTENT),
                colors.danger,
            );
        } else if self.pending.is_some() || self.requested.is_none() {
            painter.text(
                net.center(),
                egui::Align2::CENTER_CENTER,
                "Preparing page...",
                FontId::proportional(FONT_HEADING),
                colors.accent,
            );
        }
        self.ui_fonts.observe(ui, start_text, "page error");
    }
}

impl eframe::App for Reader {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.workbench(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.texture.handle = None;
        self.open_worker.shutdown();
        let stats = self.host.shutdown();
        self.edition = None;
        self.local_edition = None;
        self.tile_retained = 0;
        println!(
            "Close: {} uploads, page handle released, worker joined: {stats:?}",
            self.texture.uploads,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_repaint_preserves_texture_and_navigation_releases_it() {
        let ctx = Context::default();
        configure(&ctx);
        let project = Project::new(chapter().join("chapter.typ"), Some(chapter()));
        let mut reader = Reader::new(&ctx, project, false, false, Instant::now());
        let tick = |reader: &mut Reader| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(800., 600.))),
                events: vec![egui::Event::PointerMoved(pos2(410., 326.))],
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                reader.workbench(ui);
            });
            // Stand in for the backend and consume both queues.
            let delta = &mut output.textures_delta;
            let set = delta.set.drain().map(|(id, _)| id).collect::<Vec<_>>();
            (set, std::mem::take(&mut delta.free))
        };
        let wait = |reader: &mut Reader, count| {
            let start = Instant::now();
            while reader.texture.uploads != count {
                tick(reader);
                assert!(reader.error.is_none(), "{:?}", reader.error);
                assert!(start.elapsed().as_secs() < 60);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        wait(&mut reader, 1);
        let id = reader.texture.handle.as_ref().unwrap().id();
        reader.diagnostics = true;
        for _ in 0..3 {
            assert!(!tick(&mut reader).0.contains(&id));
            assert!(reader.pending.is_none());
        }
        assert_eq!(reader.texture.uploads, 1);
        let start = Instant::now();
        while !reader.text.indexed() {
            tick(&mut reader);
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // Text selection, debug geometry and a second repaint produce no new
        // raster delivery and no delta for the page texture.
        reader.text.test_select_first();
        for _ in 0..3 {
            assert!(!tick(&mut reader).0.contains(&id));
            assert!(reader.pending.is_none());
        }
        assert_eq!(reader.texture.uploads, 1);
        assert!(reader.detail.is_ascii());
        reader.page(2);
        assert!(reader.texture.handle.is_none());
        assert!(tick(&mut reader).1.contains(&id));
        reader.page(3);
        wait(&mut reader, 2);
        assert_eq!((reader.index, reader.pages), (3, 5));
        reader.select(CHORD);
        assert!(reader.texture.handle.is_none());
        wait(&mut reader, 3);
        assert_eq!((reader.index, reader.pages), (0, 1));
    }

    fn copy_local_fixture(dir: &Path, fonts: &Path) {
        std::fs::create_dir_all(dir.join("tables")).unwrap();
        for name in [
            "chapter.json",
            "chapter.html",
            "multiline.txt",
            "tables/a.png",
            "tables/b1.jpg",
            "tables/b2.jpg",
            "tables/c.png",
        ] {
            std::fs::copy(
                chapter().join("../edition/chapter-html").join(name),
                dir.join(name),
            )
            .unwrap();
        }
        std::fs::create_dir_all(fonts).unwrap();
        for entry in std::fs::read_dir(chapter()).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_file() {
                std::fs::copy(entry.path(), fonts.join(entry.file_name())).unwrap();
            }
        }
    }

    fn local_options(input: std::path::PathBuf, fonts: std::path::PathBuf) -> LocalEditionOptions {
        LocalEditionOptions {
            input,
            format: crate::project::LocalInputFormat::ChapterJson,
            font_dir: fonts,
            body_font: "InkFacet Chapter".into(),
            assets_dir: None,
            allow_content_newlines: false,
        }
    }

    #[test]
    fn local_edition_interaction_jumps_scales_exports_fails_and_keeps_previous_layout() {
        let ctx = Context::default();
        configure(&ctx);
        let temp = edition_test_dir();
        let fixture = temp.join("fixture");
        let fonts = temp.join("fonts");
        copy_local_fixture(&fixture, &fonts);
        let options = local_options(fixture.join("chapter.json"), fonts.clone());
        let edition = LocalEdition::new(options).unwrap();
        let project = edition.project();
        let mut reader =
            Reader::from_parts(&ctx, project, false, false, Instant::now(), Some(edition));
        wait_uploads(&ctx, &mut reader, 1);
        assert_eq!(reader.title, "Local");
        assert_eq!(reader.document_title, "1 量一块圆石板上的弦");
        assert_eq!(reader.pages, 5);
        wait_text_index(&ctx, &mut reader);
        assert!(reader.text.indexed());
        reader.text.test_select_first();
        assert!(reader.text.test_has_selection());
        reader.text.test_set_query("弦");
        assert!(!reader.text.test_query_is_empty());
        let old_handle = reader.texture.handle.as_ref().unwrap().id();
        let old_uploads = reader.texture.uploads;
        let outline = reader.local_edition.as_ref().unwrap().outline().to_vec();
        let target = outline
            .iter()
            .position(|entry| entry.title.starts_with("3.3"))
            .expect("fixture heading");
        reader.local_jump(target);
        assert!(reader.local_error.is_none(), "{:?}", reader.local_error);
        assert!(reader.texture.handle.is_none());
        assert!(!reader.text.indexed());
        assert!(!reader.text.test_has_selection());
        assert_eq!(reader.texture.uploads, old_uploads);
        assert_eq!(reader.pending, None);
        assert_eq!(reader.requested, None);
        wait_uploads(&ctx, &mut reader, old_uploads + 1);
        assert!(
            !reader
                .texture
                .handle
                .as_ref()
                .is_some_and(|handle| handle.id() == old_handle)
        );
        wait_text_index(&ctx, &mut reader);
        let table_start = reader.index;
        reader.page(reader.index + 1);
        assert!(reader.texture.handle.is_none());
        assert!(!reader.text.indexed());
        wait_uploads(&ctx, &mut reader, old_uploads + 2);
        assert_eq!(reader.index, table_start + 1);
        assert_eq!(reader.pages, 5);

        let project_before_web = reader.project.clone();
        let compiled_before_web = reader.local_edition.as_ref().unwrap().print_compiles();
        let generation_before_web = reader.local_edition.as_ref().unwrap().layout_generation();
        let handle_before_web = reader.texture.handle.as_ref().unwrap().id();
        wait_text_index(&ctx, &mut reader);
        assert!(reader.text.indexed());
        reader.text.test_select_first();
        let export_one = temp.join("local-one.html");
        reader.local_export_path = export_one.to_string_lossy().into_owned();
        reader.export_local_html(&export_one);
        assert!(reader.local_error.is_none(), "{:?}", reader.local_error);
        assert!(reader.local_edition.as_ref().unwrap().export().is_some());
        reader.set_local_web_scale(WebScale::Percent150);
        assert!(reader.local_error.is_none(), "{:?}", reader.local_error);
        assert_eq!(
            reader.local_edition.as_ref().unwrap().web_scale(),
            WebScale::Percent150
        );
        assert_eq!(
            reader.local_edition.as_ref().unwrap().print_compiles(),
            compiled_before_web
        );
        assert_eq!(
            reader.local_edition.as_ref().unwrap().layout_generation(),
            generation_before_web
        );
        assert_eq!(reader.project, project_before_web);
        assert_eq!(
            reader.texture.handle.as_ref().unwrap().id(),
            handle_before_web
        );
        assert!(reader.text.indexed());
        assert!(reader.text.test_has_selection());
        assert!(reader.local_edition.as_ref().unwrap().export().is_none());
        assert!(reader.local_edition.as_ref().unwrap().export().is_none());

        let export_two = temp.join("local-two.html");
        reader.local_export_path = export_two.to_string_lossy().into_owned();
        reader.export_local_html(&export_two);
        assert!(reader.local_edition.as_ref().unwrap().export().is_some());
        let uploads_before_columns = reader.texture.uploads;
        let project_one = reader.project.clone();
        reader.switch_local_columns(Columns::Two);
        assert!(reader.local_error.is_none(), "{:?}", reader.local_error);
        assert_eq!(
            reader.local_edition.as_ref().unwrap().columns(),
            Columns::Two
        );
        assert_eq!(
            reader.local_edition.as_ref().unwrap().print_compiles(),
            compiled_before_web + 1
        );
        assert_eq!(
            reader.local_edition.as_ref().unwrap().layout_generation(),
            generation_before_web + 1
        );
        assert_ne!(reader.project, project_one);
        assert!(reader.texture.handle.is_none());
        assert!(!reader.text.indexed());
        assert!(reader.local_edition.as_ref().unwrap().export().is_none());
        assert_eq!(reader.pages, 0);
        assert_eq!(reader.texture.uploads, uploads_before_columns);
        wait_uploads(&ctx, &mut reader, uploads_before_columns + 1);
        assert_eq!(reader.pages, 3);

        for entry in std::fs::read_dir(&fonts).unwrap() {
            let path = entry.unwrap().path();
            if path
                .extension()
                .is_some_and(|ext| ext == "otf" || ext == "ttf")
            {
                std::fs::remove_file(path).unwrap();
            }
        }
        let handle = reader.texture.handle.as_ref().unwrap().id();
        let previous_project = reader.project.clone();
        reader.switch_local_columns(Columns::One);
        assert!(
            reader
                .local_error
                .as_deref()
                .is_some_and(|error| error.contains("Layout switch failed")),
            "{:?}",
            reader.local_error
        );
        assert_eq!(
            reader.local_edition.as_ref().unwrap().columns(),
            Columns::Two
        );
        assert_eq!(reader.local_edition.as_ref().unwrap().pages(), 3);
        assert_eq!(reader.project, previous_project);
        assert_eq!(reader.pages, 3);
        assert_eq!(reader.texture.handle.as_ref().unwrap().id(), handle);
        reader.set_local_web_scale(WebScale::Percent200);
        assert!(reader.local_error.is_none());
        assert_eq!(
            reader.local_edition.as_ref().unwrap().web_scale(),
            WebScale::Percent200
        );
        assert_eq!(reader.texture.handle.as_ref().unwrap().id(), handle);
        let export_three = temp.join("local-three.html");
        reader.export_local_html(&export_three);
        assert!(reader.local_edition.as_ref().unwrap().export().is_some());
        reader.local_jump(outline.len() - 1);
        assert!(reader.local_error.is_none(), "{:?}", reader.local_error);
        wait_uploads(&ctx, &mut reader, uploads_before_columns + 2);
        assert!(reader.local_memory_report().is_some());
        <Reader as eframe::App>::on_exit(&mut reader, None);
        assert!(reader.local_edition.is_none());
        assert!(reader.texture.handle.is_none());
        std::fs::remove_dir_all(temp).unwrap();
    }

    fn quote_occurrence_on_label(
        edition: &LocalEdition,
        page_number: usize,
        label: &str,
        quote: &str,
    ) -> usize {
        use inkfacet_import_typst::text_query::QueryLimits;
        let page = edition.prepared().document.page_text(page_number).unwrap();
        let scope = page
            .scopes()
            .iter()
            .find(|scope| scope.label == label)
            .unwrap();
        let bounds = scope.page_bytes.clone().unwrap();
        let hits = page.search(quote, QueryLimits::default()).unwrap().hits;
        hits.iter()
            .position(|hit| {
                hit.selection.fragments.iter().all(|fragment| {
                    bounds.start <= fragment.page_bytes.start
                        && fragment.page_bytes.end <= bounds.end
                })
            })
            .expect("quote inside label scope")
    }

    #[test]
    fn local_reading_location_saves_restores_columns_relaunch_and_rejects_bad_files() {
        let ctx = Context::default();
        configure(&ctx);
        let temp = edition_test_dir();
        let fixture = temp.join("fixture");
        let fonts = temp.join("fonts");
        copy_local_fixture(&fixture, &fonts);
        let options = local_options(fixture.join("chapter.json"), fonts.clone());
        let quote = "再复核一次";
        let edition = LocalEdition::new(options.clone()).unwrap();
        let second_page = edition.prepared().label_location("p3135").unwrap().0;
        let occurrence = quote_occurrence_on_label(&edition, second_page, "p3135", quote);
        let project = edition.project();
        let mut reader =
            Reader::from_parts(&ctx, project, false, false, Instant::now(), Some(edition));
        wait_uploads(&ctx, &mut reader, 1);
        wait_text_index(&ctx, &mut reader);
        if reader.index != second_page as i64 - 1 {
            let uploads = reader.texture.uploads;
            reader.page(second_page as i64 - 1);
            wait_uploads(&ctx, &mut reader, uploads + 1);
            wait_text_index(&ctx, &mut reader);
        }
        assert_eq!(reader.index, second_page as i64 - 1);
        assert!(reader.text.test_select_quote(quote, occurrence));
        assert!(reader.text.test_has_selection());
        assert!(reader.resolved_location.is_none());

        let path = temp.join("local-location.json");
        reader.save_reading_location(&path);
        assert!(
            reader.location_error.is_none(),
            "{:?}",
            reader.location_error
        );
        assert!(reader.location_message.contains("Saved verified location"));
        assert!(reader.location_message.contains("sensitive"));
        assert!(!reader.location_message.contains(quote));
        let saved = reader.reading_location.clone().unwrap();
        assert_eq!(saved.bookmark.node_id.as_str(), "p3135");
        assert_eq!(saved.bookmark.quote, quote);
        let resolved = reader.resolved_location.clone().unwrap();
        assert_eq!(resolved.page, second_page);
        assert_eq!(resolved.quote, quote);
        let file_text = std::fs::read_to_string(&path).unwrap();
        assert!(!file_text.contains(temp.to_str().unwrap()));

        reader.switch_local_columns(Columns::Two);
        assert!(reader.local_error.is_none(), "{:?}", reader.local_error);
        assert_eq!(
            reader.local_edition.as_ref().unwrap().columns(),
            Columns::Two
        );
        let uploads = reader.texture.uploads;
        let two_columns = reader.resolved_location.clone().unwrap();
        assert_eq!(two_columns.node_id, "p3135");
        assert_eq!(two_columns.quote, quote);
        assert!(reader.location_message.contains("Re-resolved location"));
        assert_eq!(reader.index, two_columns.page as i64 - 1);
        wait_uploads(&ctx, &mut reader, uploads + 1);
        wait_text_index(&ctx, &mut reader);
        assert_eq!(reader.pages, 3);
        assert_eq!(reader.index, two_columns.page as i64 - 1);

        let relaunch = LocalEdition::new(options.clone()).unwrap();
        let launch_page = relaunch.prepared().label_location("p3135").unwrap().0;
        let mut relaunched = Reader::from_parts(
            &ctx,
            relaunch.project(),
            false,
            false,
            Instant::now(),
            Some(relaunch),
        );
        wait_uploads(&ctx, &mut relaunched, 1);
        wait_text_index(&ctx, &mut relaunched);
        let before_index = relaunched.index;
        relaunched.load_reading_location(&path);
        assert!(
            relaunched.location_error.is_none(),
            "{:?}",
            relaunched.location_error
        );
        assert!(
            relaunched
                .location_message
                .contains("Restored verified location")
        );
        assert!(!relaunched.location_message.contains(quote));
        let restored = relaunched.resolved_location.clone().unwrap();
        assert_eq!(restored.node_id, "p3135");
        assert_eq!(restored.quote, quote);
        assert_eq!(restored.page, launch_page);
        assert_ne!(restored.page, before_index as usize + 1);
        assert_eq!(relaunched.index, restored.page as i64 - 1);
        let uploads = relaunched.texture.uploads;
        wait_uploads(&ctx, &mut relaunched, uploads + 1);
        wait_text_index(&ctx, &mut relaunched);
        assert_eq!(relaunched.pages, 5);
        assert_eq!(relaunched.index, restored.page as i64 - 1);

        let mut wrong = saved.clone();
        wrong.resource_key = "0000000000000000".into();
        let wrong_path = temp.join("wrong-resource.json");
        std::fs::write(&wrong_path, location::encode_location(&wrong).unwrap()).unwrap();
        let index_before_wrong = relaunched.index;
        relaunched.load_reading_location(&wrong_path);
        assert!(relaunched.reading_location.is_none());
        assert!(relaunched.resolved_location.is_none());
        assert_eq!(relaunched.index, index_before_wrong);
        assert!(
            relaunched
                .location_error
                .as_deref()
                .is_some_and(|error| error.contains("different resource")),
            "{:?}",
            relaunched.location_error
        );
        assert!(!relaunched.location_message.contains(quote));

        let corrupt_path = temp.join("corrupt.json");
        std::fs::write(&corrupt_path, b"{not json").unwrap();
        relaunched.load_reading_location(&corrupt_path);
        assert!(relaunched.reading_location.is_none());
        assert!(relaunched.resolved_location.is_none());
        assert_eq!(relaunched.index, index_before_wrong);
        assert!(
            relaunched
                .location_error
                .as_deref()
                .is_some_and(|error| error.contains("invalid location record")),
            "{:?}",
            relaunched.location_error
        );
        let huge_path = temp.join("huge.json");
        std::fs::write(&huge_path, vec![b' '; location::MAX_LOCATION_BYTES + 1]).unwrap();
        relaunched.load_reading_location(&huge_path);
        assert!(relaunched.reading_location.is_none());
        assert!(relaunched.resolved_location.is_none());
        assert_eq!(relaunched.index, index_before_wrong);
        assert!(
            relaunched
                .location_error
                .as_deref()
                .is_some_and(|error| error.contains("64 KiB")),
            "{:?}",
            relaunched.location_error
        );

        let index_before_switch = relaunched.index;
        relaunched.load_reading_location(&path);
        assert!(relaunched.resolved_location.is_some());
        relaunched.select(LESSON);
        assert!(relaunched.reading_location.is_none());
        assert!(relaunched.resolved_location.is_none());
        assert!(relaunched.location_error.is_none());
        assert!(relaunched.location_message.is_empty());
        assert_ne!(relaunched.index, index_before_switch);
        let lesson_uploads = relaunched.texture.uploads;
        wait_uploads(&ctx, &mut relaunched, lesson_uploads + 1);
        assert_eq!(relaunched.pages, 5);
        assert!(!reader.local_location_path.is_empty() && !reader.bridge_location_path.is_empty());
        let _ = tick(&ctx, &mut reader);
        <Reader as eframe::App>::on_exit(&mut reader, None);
        <Reader as eframe::App>::on_exit(&mut relaunched, None);
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn bridge_reading_location_offers_save_restore_columns_and_web_scales_without_private_text() {
        let ctx = Context::default();
        configure(&ctx);
        let project = Project::new(chapter().join("chapter.typ"), Some(chapter()));
        let mut reader = Reader::new(&ctx, project, false, false, Instant::now());
        wait_uploads(&ctx, &mut reader, 1);
        reader.select(EDITION);
        assert!(reader.texture.handle.is_none());
        wait_uploads(&ctx, &mut reader, 2);
        wait_text_index(&ctx, &mut reader);
        let anchor_page = reader.edition.as_ref().unwrap().verified().unwrap().page;
        if reader.index != anchor_page as i64 - 1 {
            let uploads = reader.texture.uploads;
            reader.page(anchor_page as i64 - 1);
            wait_uploads(&ctx, &mut reader, uploads + 1);
            wait_text_index(&ctx, &mut reader);
        }
        let quote = "再走到拱顶";
        assert!(reader.text.test_select_quote(quote, 0));
        let root = edition_test_dir();
        let path = root.join("bridge-location.json");
        reader.save_reading_location(&path);
        assert!(
            reader.location_error.is_none(),
            "{:?}",
            reader.location_error
        );
        assert!(reader.location_message.contains("Saved verified location"));
        assert!(reader.location_message.contains("sensitive"));
        let saved = reader.reading_location.clone().unwrap();
        assert_eq!(
            saved.bookmark.node_id.as_str(),
            crate::edition::DEFAULT_NODE
        );
        assert_eq!(saved.bookmark.quote, quote);
        assert!(reader.resolved_location.is_some());

        reader.switch_edition_columns(Columns::Two);
        assert!(
            reader.location_error.is_none(),
            "{:?}",
            reader.location_error
        );
        let uploads = reader.texture.uploads;
        let two_columns = reader.resolved_location.clone().unwrap();
        assert_eq!(two_columns.node_id, crate::edition::DEFAULT_NODE);
        assert_eq!(two_columns.quote, quote);
        assert_eq!(reader.index, two_columns.page as i64 - 1);
        wait_uploads(&ctx, &mut reader, uploads + 1);
        wait_text_index(&ctx, &mut reader);
        assert_eq!(reader.pages, 4);
        assert_eq!(reader.index, two_columns.page as i64 - 1);

        for scale in [WebScale::Percent150, WebScale::Percent200] {
            let before = reader.resolved_location.clone().unwrap();
            let before_index = reader.index;
            let before_pages = reader.pages;
            reader.set_edition_web_scale(scale);
            assert_eq!(reader.resolved_location.as_ref(), Some(&before));
            assert_eq!(reader.index, before_index);
            assert_eq!(reader.pages, before_pages);
            let _ = tick(&ctx, &mut reader);
            assert_eq!(reader.resolved_location.as_ref(), Some(&before));
        }

        let mut wrong = saved.clone();
        wrong.resource_key = "0000000000000000".into();
        let wrong_path = root.join("wrong.json");
        std::fs::write(&wrong_path, location::encode_location(&wrong).unwrap()).unwrap();
        let index_before = reader.index;
        reader.load_reading_location(&wrong_path);
        assert!(reader.reading_location.is_none());
        assert!(reader.resolved_location.is_none());
        assert_eq!(reader.index, index_before);
        assert!(
            reader
                .location_error
                .as_deref()
                .is_some_and(|error| error.contains("different resource")),
            "{:?}",
            reader.location_error
        );

        reader.load_reading_location(&path);
        assert!(
            reader.location_error.is_none(),
            "{:?}",
            reader.location_error
        );
        assert_eq!(
            reader
                .reading_location
                .as_ref()
                .map(|saved| &saved.bookmark),
            Some(&saved.bookmark)
        );
        let uploads = reader.texture.uploads;
        wait_uploads(&ctx, &mut reader, uploads + 1);
        wait_text_index(&ctx, &mut reader);
        assert_eq!(reader.index, two_columns.page as i64 - 1);

        reader.select(LESSON);
        assert!(reader.reading_location.is_none());
        assert!(reader.resolved_location.is_none());
        assert!(reader.location_error.is_none());
        let uploads = reader.texture.uploads;
        wait_uploads(&ctx, &mut reader, uploads + 1);
        assert_eq!(reader.pages, 5);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn default_ui_fonts_are_independent_and_report_real_missing_scalars() {
        let ctx = Context::default();
        configure(&ctx);
        // This is a deterministic negative control, not a new runtime option.
        ctx.set_font_providers(vec![]);
        let mut diagnostics = UiFontDiagnostics::default();
        diagnostics.begin();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.fonts_mut(|fonts| {
                assert!(fonts.has_glyphs(
                    &FontId::proportional(16.),
                    "UI missing U+91CE. Install a system font and reopen Viewer."
                ));
                assert!(fonts.has_glyphs(&FontId::monospace(16.), "U+91CE"));
                assert!(!fonts.has_glyph(&FontId::proportional(16.), '野'));
            });
            let start = paint_mark(ui);
            ui.label(RichText::new("ASCII").monospace());
            diagnostics.observe(ui, start, "title");
            assert!(diagnostics.summary().is_none());
            let start = paint_mark(ui);
            ui.label(RichText::new("12 野 𠀀").monospace());
            diagnostics.observe(ui, start, "outline");
            assert!(
                diagnostics
                    .details()
                    .contains("UI missing U+91CE (outline, monospace)")
            );
            assert!(
                diagnostics
                    .details()
                    .contains("UI missing U+20000 (outline, monospace)")
            );
            let start = paint_mark(ui);
            ui.label("e\u{0301} 野\u{fe00} \u{200d}");
            diagnostics.observe(ui, start, "sequence");
            assert!(!diagnostics.details().contains("(sequence,"));
            assert!(diagnostics.summary().unwrap().is_ascii());
        });
        output.textures_delta.clear();
    }

    #[test]
    fn missing_ui_diagnostics_are_bounded_and_ignore_clipped_controls() {
        let ctx = Context::default();
        configure(&ctx);
        ctx.set_font_providers(vec![]);
        let mut diagnostics = UiFontDiagnostics::default();
        diagnostics.begin();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let start = paint_mark(ui);
            let clip = ui.clip_rect();
            // Entire label is outside the current clip, as for unshown outline rows.
            ui.painter().text(
                pos2(clip.right() + 100., clip.bottom() + 100.),
                egui::Align2::LEFT_TOP,
                "野",
                FontId::proportional(15.),
                palette(false).text,
            );
            diagnostics.observe(ui, start, "outline");
            assert!(diagnostics.summary().is_none());
            let many = (0x20000..0x20100)
                .filter_map(char::from_u32)
                .collect::<String>();
            let start = paint_mark(ui);
            ui.label(many);
            diagnostics.observe(ui, start, "outline");
            assert!(diagnostics.missing["outline"].len() <= UI_MISSING_PER_CATEGORY);
            assert!(diagnostics.changed);
            assert!(diagnostics.details().contains("report capped"));
        });
        output.textures_delta.clear();
    }

    fn tick(ctx: &Context, reader: &mut Reader) -> Vec<egui::OutputCommand> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(920., 820.))),
            events: vec![egui::Event::PointerMoved(pos2(20., 20.))],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            reader.workbench(ui);
        });
        output.textures_delta.set.clear();
        output.textures_delta.free.clear();
        std::mem::take(&mut output.platform_output.commands)
    }

    fn wait_uploads(ctx: &Context, reader: &mut Reader, count: usize) {
        let start = Instant::now();
        while reader.texture.uploads != count {
            let _ = tick(ctx, reader);
            assert!(reader.error.is_none(), "{:?}", reader.error);
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn wait_text_index(ctx: &Context, reader: &mut Reader) {
        let start = Instant::now();
        while !reader.text.indexed() {
            let _ = tick(ctx, reader);
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn edition_test_dir() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "inkfacet-viewer-app-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn bridge_edition_switches_layouts_web_scales_exports_and_copies_isolated() {
        use inkfacet_import_typst::text_query::Precision;
        let ctx = Context::default();
        configure(&ctx);
        let project = Project::new(chapter().join("chapter.typ"), Some(chapter()));
        let mut reader = Reader::new(&ctx, project, false, false, Instant::now());
        wait_uploads(&ctx, &mut reader, 1);

        reader.select(EDITION);
        assert!(reader.texture.handle.is_none());
        wait_uploads(&ctx, &mut reader, 2);
        assert_eq!(reader.title, EDITION);
        assert_eq!(reader.pages, 5);
        wait_text_index(&ctx, &mut reader);
        assert!(reader.text.indexed());
        let (old_anchor, old_generation, old_temp, old_handle, old_uploads) = {
            let edition = reader.edition.as_ref().unwrap();
            (
                edition.verified().unwrap().clone(),
                edition.layout_generation(),
                edition.prepared().unwrap().temp_path().to_path_buf(),
                reader.texture.handle.as_ref().unwrap().id(),
                reader.texture.uploads,
            )
        };
        assert_eq!(old_anchor.columns, Columns::One);
        assert_eq!(old_anchor.node_id, crate::edition::DEFAULT_NODE);
        assert_eq!(old_anchor.quote, DEFAULT_QUOTE);
        assert_eq!(old_anchor.geometry.precision, Precision::Exact);
        assert!(!old_anchor.geometry.fragments.is_empty());
        assert!(old_temp.is_file());

        reader.switch_edition_columns(Columns::Two);
        assert!(
            reader.texture.handle.is_none(),
            "old frame was not discarded"
        );
        assert!(!reader.text.indexed(), "old text index was not discarded");
        assert_eq!(reader.pages, 0);
        assert_eq!(reader.size, None);
        assert_eq!(reader.pending, None);
        assert_eq!(reader.requested, None);
        assert_eq!(reader.texture.uploads, old_uploads);
        let new_anchor = {
            let edition = reader.edition.as_ref().unwrap();
            let anchor = edition.verified().cloned().unwrap();
            assert_eq!(anchor.columns, Columns::Two);
            assert_eq!(anchor.node_id, crate::edition::DEFAULT_NODE);
            assert_eq!(anchor.quote, DEFAULT_QUOTE);
            assert_eq!(anchor.layout_generation, old_generation + 1);
            assert_ne!(anchor.geometry.fragments, old_anchor.geometry.fragments);
            assert_ne!(anchor.point, old_anchor.point);
            assert_eq!(edition.locate_error(), None);
            anchor
        };
        wait_uploads(&ctx, &mut reader, old_uploads + 1);
        assert_eq!(reader.pages, 4);
        assert_eq!(reader.index, new_anchor.page as i64 - 1);
        assert!(!old_temp.exists(), "old generated source was not cleaned");
        assert!(!old_temp.parent().unwrap().exists());
        let new_temp = reader
            .edition
            .as_ref()
            .unwrap()
            .prepared()
            .unwrap()
            .temp_path()
            .to_path_buf();
        assert_ne!(new_temp, old_temp);
        assert!(new_temp.is_file());
        assert_ne!(
            reader.texture.handle.as_ref().unwrap().id(),
            old_handle,
            "old page texture handle was reused"
        );

        let project_snapshot = reader.project.clone();
        let uploads = reader.texture.uploads;
        let pages = reader.pages;
        let index = reader.index;
        let (generation, compiles, verified) = {
            let edition = reader.edition.as_ref().unwrap();
            (
                edition.layout_generation(),
                edition.print_compiles(),
                edition.verified().cloned(),
            )
        };
        let handle_id = reader.texture.handle.as_ref().unwrap().id();
        for scale in [
            WebScale::Percent150,
            WebScale::Percent200,
            WebScale::Percent100,
        ] {
            reader.set_edition_web_scale(scale);
            assert_eq!(reader.edition.as_ref().unwrap().web_scale(), scale);
            assert_eq!(reader.project, project_snapshot);
            assert_eq!(reader.texture.uploads, uploads);
            for _ in 0..2 {
                let _ = tick(&ctx, &mut reader);
            }
            assert_eq!(reader.texture.uploads, uploads);
            assert_eq!(reader.pages, pages);
            assert_eq!(reader.index, index);
            assert_eq!(reader.texture.handle.as_ref().unwrap().id(), handle_id);
            let edition = reader.edition.as_ref().unwrap();
            assert_eq!(edition.layout_generation(), generation);
            assert_eq!(edition.print_compiles(), compiles);
            assert_eq!(edition.verified(), verified.as_ref());
            assert_eq!(edition.prepared().unwrap().temp_path(), new_temp);
            assert_eq!(
                edition.web_bytes(scale),
                edition.web_html(scale).source.len()
            );
        }

        drop(project_snapshot);
        let root = edition_test_dir();
        let export_path = root.join("bridge edition.html");
        reader.export_bridge_html(&export_path);
        let export = reader.edition.as_ref().unwrap().export().unwrap().clone();
        assert_eq!(export.path(), export_path.as_path());
        assert!(export.still_owned());
        assert_eq!(
            export.bytes(),
            reader
                .edition
                .as_ref()
                .unwrap()
                .current_web_html()
                .source
                .len()
        );
        assert_eq!(
            std::fs::read(&export_path).unwrap(),
            reader
                .edition
                .as_ref()
                .unwrap()
                .current_web_html()
                .source
                .as_bytes()
        );
        let sentinel = root.join("sentinel.html");
        std::fs::write(&sentinel, b"keep").unwrap();
        reader.export_bridge_html(&sentinel);
        assert_eq!(std::fs::read(&sentinel).unwrap(), b"keep");
        assert!(
            reader.ui_message.contains("Export failed"),
            "{}",
            reader.ui_message
        );
        let mut output = ctx.run_ui(Default::default(), |ui| {
            reader.copy_edition_path(ui.ctx());
        });
        let commands = std::mem::take(&mut output.platform_output.commands);
        assert!(commands.iter().any(|command| {
            matches!(command, egui::OutputCommand::CopyText(text) if text == &export.copy_text())
        }));
        let handoff = export.browser_handoff().unwrap();
        assert_eq!(handoff.program(), crate::edition::browser_program());
        assert_eq!(handoff.argument(), export_path.as_path());
        assert!(reader.ui_message.contains("Copy path requested"));

        reader.select(LESSON);
        assert!(reader.edition.as_ref().unwrap().prepared().is_none());
        assert!(reader.texture.handle.is_none());
        wait_uploads(&ctx, &mut reader, uploads + 1);
        assert_eq!(reader.pages, 5);
        assert!(
            !new_temp.exists(),
            "edition temp survived leaving the sample"
        );
        assert_eq!(reader.edition.as_ref().unwrap().parse_count(), 1);
        let lessons_compiles = reader.edition.as_ref().unwrap().print_compiles();
        reader.select(EDITION);
        assert_eq!(reader.edition.as_ref().unwrap().parse_count(), 1);
        wait_uploads(&ctx, &mut reader, uploads + 2);
        assert_eq!(reader.pages, 5);
        assert_eq!(
            reader.edition.as_ref().unwrap().print_compiles(),
            lessons_compiles + 1
        );
        let _ = std::fs::remove_dir_all(&root);
    }
    fn tick_at(
        ctx: &Context,
        reader: &mut Reader,
        size: (f32, f32),
        events: Vec<egui::Event>,
    ) -> Vec<egui::OutputCommand> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(size.0, size.1))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            reader.workbench(ui);
        });
        output.textures_delta.set.clear();
        output.textures_delta.free.clear();
        std::mem::take(&mut output.platform_output.commands)
    }

    fn key_event(key: Key, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn paper_stays_centered_when_window_or_panels_change_canvas_size() {
        let ctx = Context::default();
        configure(&ctx);
        let project = Project::new(chapter().join("chapter.typ"), Some(chapter()));
        let mut reader = Reader::new(&ctx, project, false, false, Instant::now());
        let start = Instant::now();
        while reader.texture.uploads == 0 {
            tick_at(&ctx, &mut reader, (920., 820.), Vec::new());
            assert!(reader.error.is_none(), "{:?}", reader.error);
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(Duration::from_millis(5));
        }
        let (w, h) = reader.size.unwrap();
        let centered = |reader: &Reader, extent: [f64; 2], page: [f64; 2]| {
            [
                (extent[0] - page[0] * reader.camera.zoom) / 2.,
                (extent[1] - page[1] * reader.camera.zoom) / 2.,
            ]
        };
        let page = [f64::from(w), f64::from(h)];
        let medium = [648., 708.];
        let expected = centered(&reader, medium, page);
        assert!((reader.camera.offset[0] - expected[0]).abs() < 0.01);
        assert!((reader.camera.offset[1] - expected[1]).abs() < 0.01);

        tick_at(&ctx, &mut reader, (1440., 900.), Vec::new());
        let wide = [888., 788.];
        let expected = centered(&reader, wide, page);
        assert!((reader.camera.offset[0] - expected[0]).abs() < 0.01);
        assert!((reader.camera.offset[1] - expected[1]).abs() < 0.01);
        let layout = reader.workspace.layout(1440., 900.);
        reader.apply_action(&ctx, &layout, WorkspaceAction::ToggleRight);
        tick_at(&ctx, &mut reader, (1440., 900.), Vec::new());
        let left_only = [1168., 788.];
        let expected = centered(&reader, left_only, page);
        assert!((reader.camera.offset[0] - expected[0]).abs() < 0.01);
        assert!((reader.camera.offset[1] - expected[1]).abs() < 0.01);
        let layout = reader.workspace.layout(1440., 900.);
        reader.apply_action(&ctx, &layout, WorkspaceAction::ToggleLeft);
        tick_at(&ctx, &mut reader, (1440., 900.), Vec::new());
        let full = [1408., 788.];
        let expected = centered(&reader, full, page);
        assert!((reader.camera.offset[0] - expected[0]).abs() < 0.01);
        assert!((reader.camera.offset[1] - expected[1]).abs() < 0.01);
    }

    #[test]
    fn workbench_small_window_theme_dpi_and_keyboard_focus_recovery() {
        let ctx = Context::default();
        configure(&ctx);
        let project = Project::new(chapter().join("chapter.typ"), Some(chapter()));
        let mut reader = Reader::new(&ctx, project, false, false, Instant::now());
        let narrow = (690., 360.);
        let layout = reader.workspace.layout(narrow.0, narrow.1);
        assert!(layout.canvas_net.is_some());
        let start = Instant::now();
        while reader.texture.uploads == 0 {
            tick_at(&ctx, &mut reader, narrow, Vec::new());
            assert!(reader.error.is_none(), "{:?}", reader.error);
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(reader.pages, 5);

        let layout = reader.workspace.layout(narrow.0, narrow.1);
        reader.apply_action(&ctx, &layout, WorkspaceAction::ToggleLeft);
        let detached = reader.workspace.layout(narrow.0, narrow.1);
        assert_eq!(detached.detached, Some(Side::Left));
        assert!(detached.canvas_net.is_none());
        tick_at(&ctx, &mut reader, narrow, Vec::new());
        let detached = reader.workspace.layout(narrow.0, narrow.1);
        reader.apply_action(&ctx, &detached, WorkspaceAction::ReturnToCanvas);
        assert!(
            reader
                .workspace
                .layout(narrow.0, narrow.1)
                .canvas_net
                .is_some()
        );
        tick_at(&ctx, &mut reader, narrow, Vec::new());

        for (theme, expected_dark) in [
            (ThemeMode::Dark, true),
            (ThemeMode::Light, false),
            (ThemeMode::System, false),
        ] {
            let layout = reader.workspace.layout(920., 820.);
            reader.apply_action(&ctx, &layout, WorkspaceAction::SetTheme(theme));
            tick_at(&ctx, &mut reader, (920., 820.), Vec::new());
            assert_eq!(reader.workspace.theme, theme);
            assert_eq!(reader.applied_dark, Some(expected_dark));
        }

        for dpr in [1., 1.25, 2.] {
            ctx.set_pixels_per_point(dpr);
            tick_at(&ctx, &mut reader, (920., 820.), Vec::new());
            assert_eq!(ctx.pixels_per_point(), dpr);
            assert_eq!(reader.pages, 5);
        }
        ctx.set_pixels_per_point(1.);

        let layout = reader.workspace.layout(920., 820.);
        reader.apply_action(&ctx, &layout, WorkspaceAction::OpenPanel);
        tick_at(&ctx, &mut reader, (920., 820.), Vec::new());
        tick_at(&ctx, &mut reader, (920., 820.), Vec::new());
        assert!(reader.workspace.open_panel);
        assert!(ctx.egui_wants_keyboard_input());
        tick_at(
            &ctx,
            &mut reader,
            (920., 820.),
            vec![key_event(Key::ArrowRight, Modifiers::NONE)],
        );
        assert_eq!(reader.index, 0, "editing Open path must not flip pages");
        tick_at(
            &ctx,
            &mut reader,
            (920., 820.),
            vec![key_event(Key::Escape, Modifiers::NONE)],
        );
        assert!(!reader.workspace.open_panel);
        tick_at(&ctx, &mut reader, (920., 820.), Vec::new());

        tick_at(
            &ctx,
            &mut reader,
            (920., 820.),
            vec![key_event(Key::ArrowRight, Modifiers::NONE)],
        );
        assert_eq!(reader.index, 1);
        reader.ime_composing = true;
        tick_at(
            &ctx,
            &mut reader,
            (920., 820.),
            vec![key_event(Key::ArrowRight, Modifiers::NONE)],
        );
        assert_eq!(reader.index, 1, "IME composition must not flip pages");
        reader.ime_composing = false;

        tick_at(
            &ctx,
            &mut reader,
            (920., 820.),
            vec![key_event(Key::O, Modifiers::COMMAND)],
        );
        assert!(reader.workspace.open_panel);
        tick_at(
            &ctx,
            &mut reader,
            (920., 820.),
            vec![key_event(Key::Escape, Modifiers::NONE)],
        );
        assert!(!reader.workspace.open_panel);
        tick_at(
            &ctx,
            &mut reader,
            (920., 820.),
            vec![key_event(Key::Num0, Modifiers::COMMAND)],
        );
        assert_eq!(reader.fit, FitMode::Width);
        tick_at(
            &ctx,
            &mut reader,
            (920., 820.),
            vec![key_event(Key::F, Modifiers::COMMAND)],
        );
        assert_eq!(reader.workspace.left_tab, LeftTab::Search);
        assert!(reader.workspace.left_open);

        reader.workspace.title_expanded = true;
        reader.focus_return = Some(Id::unique("inkfacet-test-return-focus"));
        tick_at(
            &ctx,
            &mut reader,
            (920., 820.),
            vec![key_event(Key::Escape, Modifiers::NONE)],
        );
        assert!(!reader.workspace.title_expanded);
        assert!(reader.focus_return.is_none());
    }

    #[test]
    fn search_status_and_copy_guard_respect_ime_and_selection() {
        let ctx = Context::default();
        configure(&ctx);
        let project = Project::new(chapter().join("chapter.typ"), Some(chapter()));
        let mut reader = Reader::new(&ctx, project, false, false, Instant::now());
        let start = Instant::now();
        while reader.texture.uploads == 0 || !reader.text.indexed() {
            tick_at(&ctx, &mut reader, (920., 820.), Vec::new());
            assert!(reader.error.is_none(), "{:?}", reader.error);
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(Duration::from_millis(5));
        }
        reader.workspace.left_open = true;
        reader.workspace.left_tab = LeftTab::Search;
        reader.text.test_set_query("测量手记");
        let start = Instant::now();
        while reader.text.test_hit_count() == 0 {
            tick_at(&ctx, &mut reader, (920., 820.), Vec::new());
            assert!(start.elapsed().as_secs() < 30);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            reader
                .text
                .test_status()
                .contains("hits on 5 scanned pages")
        );
        assert!(reader.text.test_active_hit().is_none());

        reader.text.test_select_first();
        assert!(reader.text.test_has_selection());
        reader.ime_composing = true;
        let commands = tick_at(&ctx, &mut reader, (920., 820.), vec![egui::Event::Copy]);
        assert!(
            !commands
                .iter()
                .any(|command| matches!(command, egui::OutputCommand::CopyText(_))),
            "IME composition must not copy a page selection"
        );
        reader.ime_composing = false;
        let commands = tick_at(&ctx, &mut reader, (920., 820.), vec![egui::Event::Copy]);
        assert!(commands.iter().any(|command| {
            matches!(command, egui::OutputCommand::CopyText(text) if !text.is_empty())
        }));
    }

    #[test]
    fn failed_open_keeps_previous_bridge_target_and_dismiss_restores_status() {
        let ctx = Context::default();
        configure(&ctx);
        let project = Project::new(chapter().join("chapter.typ"), Some(chapter()));
        let mut reader = Reader::new(&ctx, project, false, false, Instant::now());
        reader.select(EDITION);
        let start = Instant::now();
        while reader.texture.uploads == 0 {
            tick_at(&ctx, &mut reader, (920., 820.), Vec::new());
            assert!(reader.error.is_none(), "{:?}", reader.error);
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(Duration::from_millis(5));
        }
        let old_title = reader.current_title();
        let old_pages = reader.pages;
        let old_compiles = reader.edition.as_ref().unwrap().print_compiles();
        assert_eq!(reader.export_capability(), ExportCapability::Bridge);
        assert!(old_pages > 0);

        reader.open_form = OpenForm {
            input: "definitely-missing-t492.json".into(),
            target: OpenTarget::ChapterJson,
            font_dir: "examples/chapter".into(),
            body_font: "InkFacet Chapter".into(),
            ..Default::default()
        };
        reader.submit_open();
        assert!(reader.document_state.is_busy());
        let start = Instant::now();
        while !matches!(reader.document_state, DocumentState::Failed { .. }) {
            tick_at(&ctx, &mut reader, (920., 820.), Vec::new());
            assert!(start.elapsed().as_secs() < 30);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(reader.title, EDITION);
        assert_eq!(reader.current_title(), old_title);
        assert_eq!(reader.pages, old_pages);
        assert_eq!(
            reader.edition.as_ref().unwrap().print_compiles(),
            old_compiles
        );
        assert!(reader.edition.is_some());
        assert_eq!(reader.export_capability(), ExportCapability::Bridge);
        let summary = reader
            .document_state
            .summary(&reader.current_title(), reader.pages);
        assert!(summary.contains("keeping"));
        assert!(summary.contains(&old_title));
        assert!(!reader.document_state.recovery().is_empty());

        reader.open_form.input.clear();
        reader.submit_open();
        assert!(reader.open_error.is_some());
        assert!(matches!(
            reader.document_state,
            DocumentState::Failed { .. }
        ));
        let layout = reader.workspace.layout(920., 820.);
        reader.apply_action(&ctx, &layout, WorkspaceAction::DismissStatus);
        assert_eq!(reader.document_state, DocumentState::Ready);
    }
    #[test]
    fn presentation_changes_do_not_recompile_and_column_switch_clears_export() {
        let ctx = Context::default();
        configure(&ctx);
        let project = Project::new(chapter().join("chapter.typ"), Some(chapter()));
        let mut reader = Reader::new(&ctx, project, false, false, Instant::now());
        reader.select(EDITION);
        let start = Instant::now();
        while reader.texture.uploads == 0 {
            tick_at(&ctx, &mut reader, (920., 820.), Vec::new());
            assert!(reader.error.is_none(), "{:?}", reader.error);
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(Duration::from_millis(5));
        }
        let edition = reader.edition.as_ref().unwrap();
        let compiles = edition.print_compiles();
        let generation = edition.layout_generation();
        let parse = edition.parse_count();
        for action in [
            WorkspaceAction::SetTheme(ThemeMode::Dark),
            WorkspaceAction::SetTheme(ThemeMode::Light),
            WorkspaceAction::ToggleRight,
            WorkspaceAction::ToggleLeft,
            WorkspaceAction::FitWidth,
            WorkspaceAction::ZoomIn,
            WorkspaceAction::FitPage,
            WorkspaceAction::ZoomOut,
            WorkspaceAction::ZoomReset,
            WorkspaceAction::ToggleMore,
            WorkspaceAction::ToggleMore,
            WorkspaceAction::LeftTab(LeftTab::Search),
            WorkspaceAction::FocusSearch,
        ] {
            let layout = reader.workspace.layout(920., 820.);
            reader.apply_action(&ctx, &layout, action);
            tick_at(&ctx, &mut reader, (920., 820.), Vec::new());
            let edition = reader.edition.as_ref().unwrap();
            assert_eq!(edition.print_compiles(), compiles);
            assert_eq!(edition.layout_generation(), generation);
            assert_eq!(edition.parse_count(), parse);
        }
        let root = std::env::temp_dir().join(format!(
            "inkfacet-viewer-t492-export-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let export_path = root.join("stale-export.html");
        reader.export_path = export_path.display().to_string();
        reader.export_bridge_html(&export_path);
        assert!(reader.edition.as_ref().unwrap().export().is_some());
        assert!(export_path.is_file());
        reader.switch_edition_columns(Columns::Two);
        let edition = reader.edition.as_ref().unwrap();
        assert_eq!(edition.columns(), Columns::Two);
        assert!(edition.export().is_none());
        assert_eq!(edition.print_compiles(), compiles + 1);
        assert_eq!(edition.layout_generation(), generation + 1);
        assert!(
            reader
                .export_panel_status
                .as_ref()
                .is_some_and(|status| !status.ok && status.message.contains("Target changed"))
        );
        let layout = reader.workspace.layout(920., 820.);
        reader.apply_action(&ctx, &layout, WorkspaceAction::ToggleExport);
        assert!(reader.workspace.export_panel);
        assert!(reader.export_capability() == ExportCapability::Bridge);
        let _ = std::fs::remove_dir_all(&root);
    }
}
