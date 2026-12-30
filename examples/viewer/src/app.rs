//! One native viewport. The UI owns no compiler, scene, session or retained raster.
use crate::{
    Measurement, VIEW_PIXELS, chapter,
    edition::{Columns, DEFAULT_QUOTE, EditionShowcase, ExportedHtml, WebScale},
    host::{Host, Key, Project},
    location::{self, LocationError, LocationIdentity, ReadingLocation, ResolvedLocation},
    project::{LocalEdition, LocalEditionOptions, MemoryReport, PreparedLocalLayout},
    texture::{MAX_PIXELS, Texture},
    viewport::{Camera, Viewport},
};
use eframe::egui::{self, Button, Color32, Context, FontId, Rect, RichText, Ui, pos2, vec2};
use inkfacet_import_typst::PageText;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Instant,
};

const TEAL: Color32 = Color32::from_rgb(0, 102, 99);
const INK: Color32 = Color32::from_rgb(23, 45, 56);
const DESK: Color32 = Color32::from_rgb(225, 233, 233);
const LESSON: &str = "从一段旧拱桥量出半径";
const CHORD: &str = "圆与弦";
const EDITION: &str = "Bridge editions";
const MARGIN: f64 = 20.;

type AnchorJump = (usize, (f32, f32));

enum EditionAction {
    Columns(Columns),
    WebScale(WebScale),
    Relocate,
    SaveLocation,
    LoadLocation,
    Export,
    CopyPath,
    OpenBrowser,
}

enum LocalAction {
    Columns(Columns),
    WebScale(WebScale),
    Jump(usize),
    SaveLocation,
    LoadLocation,
    Export,
    CopyPath,
    OpenBrowser,
}

pub enum OpenInput {
    Typst { project: Project, local: bool },
    Local(LocalEditionOptions),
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
    ctx.set_theme(egui::Theme::Light);
    ctx.options_mut(|o| {
        o.zoom_with_keyboard = false;
        // At most one page image submission per native repaint.
        o.max_passes = 1.try_into().unwrap();
    });
    ctx.global_style_mut(|s| {
        s.spacing.button_padding = vec2(10., 6.);
        s.spacing.item_spacing = vec2(7., 0.);
        s.visuals.override_text_color = Some(INK);
        s.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(238, 243, 243);
        s.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(204, 233, 228);
        s.visuals.selection.bg_fill = TEAL;
        s.text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(15.));
    });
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
    fit: bool,
    center: bool,
    requested: Option<Viewport>,
    pending: Option<Key>,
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
        Self {
            host: Host::with_wake(move || repaint.request_repaint()),
            local: (local && local_edition.is_none()).then(|| project.clone()),
            project,
            title,
            index: if timing { 3 } else { 0 },
            pages: 0,
            size: None,
            camera: Camera {
                zoom: 1.25,
                offset: [MARGIN; 2],
            },
            fit: false,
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
        self.camera.offset = [MARGIN; 2];
    }

    fn clear_reading_location(&mut self) {
        self.reading_location = None;
        self.resolved_location = None;
        self.location_error = None;
        self.location_message.clear();
    }

    fn select(&mut self, name: &'static str) {
        self.clear_reading_location();
        if self.title == EDITION
            && name != EDITION
            && let Some(edition) = self.edition.as_mut()
        {
            edition.deactivate();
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
        self.camera.zoom = 1.25;
        self.fit = false;
        self.ui_message.clear();
        self.document_title = name.to_string();
        self.page(0);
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
        self.camera.zoom = 1.25;
        self.fit = false;
        self.local_error = None;
        self.ui_message = warning.map_or(message.clone(), |warning| {
            format!("{message}; warning: {warning}")
        });
        self.page(0);
    }

    fn select_edition(&mut self) {
        if self.edition.is_none() {
            match EditionShowcase::new() {
                Ok(edition) => self.edition = Some(edition),
                Err(error) => {
                    self.ui_message = format!("Bridge edition failed: {error}");
                    return;
                }
            }
        }
        let anchor = match self.edition.as_mut().unwrap().ensure_initial_layout() {
            Ok(anchor) => anchor,
            Err(error) => {
                self.ui_message = format!("Bridge edition failed: {error}");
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
        self.project = project;
        self.text = Default::default();
        self.title = EDITION;
        self.pages = 0;
        self.camera.zoom = 1.25;
        self.fit = false;
        self.ui_message = "Bridge edition: 1 column, Web 100%".to_string();
        self.page(0);
        if let Some(anchor) = anchor {
            self.jump_to_anchor(anchor.page, anchor.point);
        }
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
                self.camera.offset = [MARGIN; 2];
                self.project = project;
                self.ui_message = message.clone();
                self.resolved_location = None;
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
                self.ui_message = format!(
                    "Exported {} bytes (Web {}) to {}",
                    export.bytes(),
                    export.web_scale().label(),
                    export.path().display()
                );
            }
            Err(error) => {
                self.ui_message = format!("Export failed: {error}");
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
                self.camera.offset = [MARGIN; 2];
                self.project = project;
                self.local_error = None;
                self.ui_message = message.clone();
                self.resolved_location = None;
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
                self.ui_message = format!(
                    "Exported {} bytes (Web {}) to {}",
                    export.bytes(),
                    export.web_scale().label(),
                    export.path().display()
                );
            }
            Err(error) => {
                let message = format!("Export failed: {error}");
                self.local_error = Some(message.clone());
                self.ui_message = message;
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

    fn local_edition_toolbar(&mut self, ui: &mut Ui) {
        if self.title != "Local" {
            return;
        }
        let Some(edition) = self.local_edition.as_ref() else {
            return;
        };
        let columns = edition.columns();
        let web_scale = edition.web_scale();
        let pages = edition.pages();
        let generation = edition.layout_generation();
        let print_compiles = edition.print_compiles();
        let parse_count = edition.source().parse_count();
        let anchors = edition.layout_nodes();
        let snapshots = edition.source().snapshot_count();
        let source_bytes = edition.source().source_bytes();
        let web_bytes = edition.current_web_bytes();
        let web_summary = format!(
            "Web {}: {} B / {} B budget",
            web_scale.label(),
            web_bytes,
            crate::edition::HTML_BUDGET_BYTES
        );
        let export = edition.export().map(|export| {
            format!(
                "export: {} B, Web {} (rev {}.{})",
                export.bytes(),
                export.web_scale().label(),
                export.revision().0,
                export.revision().1
            )
        });
        let has_export = edition.export().is_some();
        let outline = edition.outline().to_vec();
        let warning = edition.warning().map(str::to_string);
        let title = edition.title().to_string();
        let format = edition.format().as_str();
        let memory = edition.memory_report(self.tile_retained).summary();
        let local_error = self.local_error.clone();
        let ui_message = self.ui_message.clone();
        let location_error = self.location_error.clone();
        let location_message = self.location_message.clone();
        let has_location = self.resolved_location.is_some();
        let export_path = &mut self.local_export_path;
        let location_path = &mut self.local_location_path;
        let ui_fonts = &mut self.ui_fonts;
        let mut action = None;
        egui::Frame::new()
            .fill(Color32::WHITE)
            .inner_margin(6)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let start = paint_mark(ui);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{title} ({format})")).strong());
                    ui.label(
                        RichText::new(format!(
                            "{} page(s), {source_bytes} source B, {snapshots} images, labels {}",
                            pages,
                            outline.len()
                        ))
                        .size(13.),
                    );
                });
                ui_fonts.observe(ui, start, "title");
                let start = paint_mark(ui);
                if let Some(warning) = &warning {
                    ui.label(
                        RichText::new(format!("warning: {warning}"))
                            .size(13.)
                            .color(Color32::from_rgb(150, 94, 20)),
                    );
                }
                if let Some(error) = &local_error {
                    ui.label(
                        RichText::new(error)
                            .size(13.)
                            .color(Color32::from_rgb(143, 47, 22)),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Print:").strong());
                    for option in Columns::ALL {
                        let active = columns == option;
                        let button = Button::new(option.label()).fill(if active {
                            TEAL
                        } else {
                            Color32::from_rgb(238, 243, 243)
                        });
                        if ui.add(button).clicked() && !active {
                            action = Some(LocalAction::Columns(option));
                        }
                    }
                    ui.separator();
                    ui.label(RichText::new("Web:").strong());
                    for option in WebScale::ALL {
                        let active = web_scale == option;
                        let button = Button::new(option.label()).fill(if active {
                            TEAL
                        } else {
                            Color32::from_rgb(238, 243, 243)
                        });
                        if ui.add(button).clicked() && !active {
                            action = Some(LocalAction::WebScale(option));
                        }
                    }
                    ui.label(RichText::new(web_summary).size(13.));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("HTML path:").strong());
                    ui.add(egui::TextEdit::singleline(export_path).desired_width(280.));
                    if ui.button("Export HTML").clicked() {
                        action = Some(LocalAction::Export);
                    }
                    if ui
                        .add_enabled(has_export, Button::new("Copy path"))
                        .clicked()
                    {
                        action = Some(LocalAction::CopyPath);
                    }
                    if ui
                        .add_enabled(has_export, Button::new("Open browser"))
                        .clicked()
                    {
                        action = Some(LocalAction::OpenBrowser);
                    }
                    if let Some(export) = &export {
                        ui.label(RichText::new(export.clone()).size(13.));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Location path:").strong());
                    ui.add(egui::TextEdit::singleline(location_path).desired_width(260.));
                    if ui.button("Save location").clicked() {
                        action = Some(LocalAction::SaveLocation);
                    }
                    if ui.button("Load location").clicked() {
                        action = Some(LocalAction::LoadLocation);
                    }
                    if has_location {
                        ui.label(RichText::new("location highlight active").size(13.).color(TEAL));
                    }
                });
                ui.label(
                    RichText::new("Location files stay local and may contain excerpt and context with sensitive text.")
                        .size(12.)
                        .color(Color32::from_rgb(150, 94, 20)),
                );
                if let Some(error) = &location_error {
                    ui.label(
                        RichText::new(error)
                            .size(13.)
                            .color(Color32::from_rgb(143, 47, 22)),
                    );
                }
                if !location_message.is_empty() {
                    ui.label(RichText::new(location_message.clone()).size(13.));
                }
                ui.label(
                    RichText::new(format!(
                        "parse {parse_count}, anchors {anchors}, print compiles {print_compiles}, layout generation {generation} | {memory}"
                    ))
                    .size(13.)
                    .color(TEAL),
                );
                ui.label(RichText::new(ui_message.clone()).size(13.));
                ui_fonts.observe(ui, start, "edition, paths, bookmark or error");
                let start = paint_mark(ui);
                ui.label(RichText::new("Contents:").strong());
                egui::ScrollArea::vertical()
                    .id_salt("local-contents")
                    .max_height(120.)
                    .show(ui, |ui| {
                        for (index, entry) in outline.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.add_space(
                                    entry.level.saturating_sub(1) as f32 * 14.,
                                );
                                let label = entry.title.clone();
                                if ui.selectable_label(false, label).clicked() {
                                    action = Some(LocalAction::Jump(index));
                                }
                            });
                        }
                    });
                ui_fonts.observe(ui, start, "outline");
            });
        match action {
            Some(LocalAction::Columns(columns)) => self.switch_local_columns(columns),
            Some(LocalAction::WebScale(scale)) => self.set_local_web_scale(scale),
            Some(LocalAction::Jump(index)) => self.local_jump(index),
            Some(LocalAction::SaveLocation) => {
                let path = self.local_location_path.trim().to_string();
                self.save_reading_location(Path::new(&path));
            }
            Some(LocalAction::LoadLocation) => {
                let path = self.local_location_path.trim().to_string();
                self.load_reading_location(Path::new(&path));
            }
            Some(LocalAction::Export) => {
                let path = self.local_export_path.trim().to_string();
                self.export_local_html(Path::new(&path));
            }
            Some(LocalAction::CopyPath) => self.copy_local_path(ui.ctx()),
            Some(LocalAction::OpenBrowser) => self.open_local_browser(),
            None => {}
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        self.ui_fonts.begin();
        let report = self.ui_fonts.summary();
        let start = paint_mark(ui);
        egui::Frame::new()
            .fill(INK)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("InkFacet")
                            .size(21.)
                            .color(Color32::WHITE)
                            .strong(),
                    );
                    ui.add_space(12.);
                    for name in [LESSON, CHORD, EDITION, "Local"] {
                        if name == "Local" && self.local.is_none() && self.local_edition.is_none() {
                            continue;
                        }
                        let active = self.title == name;
                        let button = Button::new(
                            RichText::new(name).size(16.).color(Color32::WHITE),
                        )
                        .fill(if active {
                            TEAL
                        } else {
                            Color32::from_rgb(48, 73, 84)
                        });
                        if ui.add(button).clicked() {
                            self.select(name);
                        }
                    }
                    if self.title == "Local" && self.local_edition.is_some() {
                        ui.add_space(12.);
                        ui.label(
                            RichText::new(&self.document_title)
                                .size(15.)
                                .color(Color32::WHITE),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(if self.diagnostics {
                                "Hide details"
                            } else {
                                "Diagnostics"
                            })
                            .clicked()
                        {
                            self.diagnostics = !self.diagnostics;
                        }
                    });
                });
            });
        self.ui_fonts.observe(ui, start, "window controls or title");
        if let Some(error) = report {
            egui::Frame::new()
                .fill(Color32::from_rgb(255, 242, 224))
                .inner_margin(4)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(error)
                            .size(13.)
                            .color(Color32::from_rgb(143, 47, 22)),
                    )
                    .on_hover_ui(|ui| {
                        ui.label(self.ui_fonts.details());
                    });
                });
        }
        let start = paint_mark(ui);
        egui::Frame::new()
            .fill(Color32::WHITE)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_width(ui.available_width());
                    let prev = self.index > 0;
                    let next = self.index + 1 < self.pages as i64;
                    if ui.add_enabled(prev, Button::new("Prev")).clicked()
                        || prev
                            && !ui.ctx().egui_wants_keyboard_input()
                            && ui.input(|i| i.key_pressed(egui::Key::ArrowLeft))
                    {
                        self.page(self.index - 1);
                    }
                    let pages = if self.pages == 0 {
                        "-".into()
                    } else {
                        self.pages.to_string()
                    };
                    ui.label(RichText::new(format!(" {} / {pages} ", self.index + 1)).size(15.));
                    if ui.add_enabled(next, Button::new("Next")).clicked()
                        || next
                            && !ui.ctx().egui_wants_keyboard_input()
                            && ui.input(|i| i.key_pressed(egui::Key::ArrowRight))
                    {
                        self.page(self.index + 1);
                    }
                    ui.separator();
                    for (text, zoom) in [
                        ("-", self.camera.zoom / 1.2),
                        ("+", self.camera.zoom * 1.2),
                        ("125%", 1.25),
                        ("200%", 2.),
                    ] {
                        if ui.button(text).clicked() {
                            self.fit = false;
                            self.camera.zoom = zoom.clamp(0.05, 8.);
                            self.center = true;
                        }
                    }
                    if ui.button("Fit width").clicked() {
                        self.fit = true;
                        self.center = true;
                    }
                    if ui.button("Reset").clicked() {
                        self.fit = false;
                        self.camera.zoom = 1.;
                        self.center = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.1}%", self.camera.zoom * 100.))
                                .size(16.)
                                .color(TEAL),
                        );
                    });
                });
            });
        self.ui_fonts.observe(ui, start, "navigation");
        self.edition_toolbar(ui);
        self.local_edition_toolbar(ui);
        let start = paint_mark(ui);
        let jump = egui::Frame::new()
            .fill(Color32::WHITE)
            .inner_margin(6)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.text.toolbar(ui, &self.host)
            })
            .inner;
        self.ui_fonts
            .observe(ui, start, "search input, result or error");
        if let Some((page, point)) = jump {
            if self.index != page {
                self.page(page)
            }
            self.text.reveal = Some(point);
            ui.ctx().request_repaint();
        }
    }
    fn edition_toolbar(&mut self, ui: &mut Ui) {
        if self.title != EDITION {
            return;
        }
        let Some(edition) = self.edition.as_ref() else {
            return;
        };
        let columns = edition.columns();
        let web_scale = edition.web_scale();
        let verified = edition.verified().map(|anchor| {
            format!(
                "verified {} p{} ({:.1}, {:.1}) {} frags",
                anchor.node_id,
                anchor.page,
                anchor.point.0,
                anchor.point.1,
                anchor.geometry.fragments.len()
            )
        });
        let locate_error = edition.locate_error().map(|error| error.to_string());
        let bookmark = edition.bookmark().map(|bookmark| {
            format!(
                "quote {:?} [{}..{}]",
                bookmark.quote, bookmark.range.start, bookmark.range.end
            )
        });
        let web_summary = format!(
            "Web {}: {} B / {} B budget",
            web_scale.label(),
            edition.web_bytes(web_scale),
            crate::edition::HTML_BUDGET_BYTES
        );
        let export = edition.export().map(|export| {
            format!(
                "export: {} B, Web {} (rev {}.{})",
                export.bytes(),
                export.web_scale().label(),
                export.revision().0,
                export.revision().1
            )
        });
        let has_bookmark = edition.bookmark().is_some();
        let has_export = edition.export().is_some();
        let print_compiles = edition.print_compiles();
        let generation = edition.layout_generation();
        let parse_count = edition.parse_count();
        let summary = edition.summary().clone();
        let labels = edition
            .prepared()
            .map_or(0, |prepared| prepared.labels.len());
        let export_path = &mut self.export_path;
        let location_path = &mut self.bridge_location_path;
        let location_error = self.location_error.clone();
        let location_message = self.location_message.clone();
        let has_location = self.resolved_location.is_some();
        let ui_message = self.ui_message.clone();
        let mut action = None;
        let start = paint_mark(ui);
        egui::Frame::new()
            .fill(Color32::WHITE)
            .inner_margin(6)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Print:").strong());
                    for option in Columns::ALL {
                        let active = columns == option;
                        let button = Button::new(option.label()).fill(if active {
                            TEAL
                        } else {
                            Color32::from_rgb(238, 243, 243)
                        });
                        if ui.add(button).clicked() && !active {
                            action = Some(EditionAction::Columns(option));
                        }
                    }
                    ui.separator();
                    ui.label(RichText::new("Web:").strong());
                    for option in WebScale::ALL {
                        let active = web_scale == option;
                        let button = Button::new(option.label()).fill(if active {
                            TEAL
                        } else {
                            Color32::from_rgb(238, 243, 243)
                        });
                        if ui.add(button).clicked() && !active {
                            action = Some(EditionAction::WebScale(option));
                        }
                    }
                    ui.label(RichText::new(web_summary.clone()).size(13.));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Quote:").strong());
                    ui.label(
                        RichText::new(bookmark.unwrap_or_else(|| format!("default {DEFAULT_QUOTE:?}")))
                            .size(13.),
                    );
                    if let Some(verified) = &verified {
                        ui.label(RichText::new(verified).size(13.).color(TEAL));
                    }
                    if let Some(error) = &locate_error {
                        ui.label(
                            RichText::new(format!("not mapped: {error}; no automatic jump"))
                                .size(13.)
                                .color(Color32::from_rgb(143, 47, 22)),
                        );
                    }
                    if ui
                        .add_enabled(has_bookmark, Button::new("Re-locate quote"))
                        .clicked()
                    {
                        action = Some(EditionAction::Relocate);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("HTML path:").strong());
                    ui.add(egui::TextEdit::singleline(export_path).desired_width(280.));
                    if ui.button("Export HTML").clicked() {
                        action = Some(EditionAction::Export);
                    }
                    if ui
                        .add_enabled(has_export, Button::new("Copy path"))
                        .clicked()
                    {
                        action = Some(EditionAction::CopyPath);
                    }
                    if ui
                        .add_enabled(has_export, Button::new("Open browser"))
                        .clicked()
                    {
                        action = Some(EditionAction::OpenBrowser);
                    }
                    if let Some(export) = &export {
                        ui.label(RichText::new(export).size(13.));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Location path:").strong());
                    ui.add(egui::TextEdit::singleline(location_path).desired_width(260.));
                    if ui.button("Save location").clicked() {
                        action = Some(EditionAction::SaveLocation);
                    }
                    if ui.button("Load location").clicked() {
                        action = Some(EditionAction::LoadLocation);
                    }
                    if has_location {
                        ui.label(RichText::new("location highlight active").size(13.).color(TEAL));
                    }
                });
                ui.label(
                    RichText::new("Location files stay local and may contain excerpt and context with sensitive text.")
                        .size(12.)
                        .color(Color32::from_rgb(150, 94, 20)),
                );
                if let Some(error) = &location_error {
                    ui.label(
                        RichText::new(error)
                            .size(13.)
                            .color(Color32::from_rgb(143, 47, 22)),
                    );
                }
                if !location_message.is_empty() {
                    ui.label(RichText::new(location_message.clone()).size(13.));
                }
                ui.label(
                    RichText::new(format!(
                        "parse {parse_count}, {} sections / {} IDs / {} inline / {} display, labels {labels}, print compiles {print_compiles}, layout generation {generation} | {ui_message}",
                        summary.sections, summary.content_ids, summary.inline_math, summary.display_math
                    ))
                    .size(13.)
                    .color(TEAL),
                );
            });
        self.ui_fonts
            .observe(ui, start, "bridge edition, quote, paths or bookmark");
        match action {
            Some(EditionAction::Columns(columns)) => self.switch_edition_columns(columns),
            Some(EditionAction::WebScale(scale)) => self.set_edition_web_scale(scale),
            Some(EditionAction::Relocate) => self.relocate_edition_quote(),
            Some(EditionAction::SaveLocation) => {
                let path = self.bridge_location_path.trim().to_string();
                self.save_reading_location(Path::new(&path));
            }
            Some(EditionAction::LoadLocation) => {
                let path = self.bridge_location_path.trim().to_string();
                self.load_reading_location(Path::new(&path));
            }
            Some(EditionAction::Export) => {
                let path = self.export_path.trim().to_string();
                self.export_bridge_html(Path::new(&path));
            }
            Some(EditionAction::CopyPath) => self.copy_edition_path(ui.ctx()),
            Some(EditionAction::OpenBrowser) => self.open_edition_browser(),
            None => {}
        }
    }

    fn position(&mut self, extent: [f64; 2]) {
        let Some((w, h)) = self.size else { return };
        let page = [f64::from(w), f64::from(h)];
        if self.fit {
            self.camera.zoom = ((extent[0] - 2. * MARGIN) / page[0]).clamp(0.05, 8.);
            self.camera.offset[0] = (extent[0] - page[0] * self.camera.zoom) / 2.;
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
                *offset = (space / 2.).max(MARGIN);
            }
            // Always leave a reachable piece of paper after a drag or resize.
            *offset = offset.clamp(space - extent[i] + MARGIN, extent[i] - MARGIN);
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
        if let Some(cursor) = response.hover_pos() {
            let (scroll, zoom) = response
                .ctx
                .input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
            delta += scroll;
            if zoom != 1. || (self.text.left_pans() && response.double_clicked()) {
                let anchor = cursor - response.rect.min;
                self.fit = false;
                let zoom = if response.double_clicked() {
                    if self.camera.zoom < 2. { 2. } else { 1.25 }
                } else {
                    (self.camera.zoom * f64::from(zoom)).clamp(0.05, 8.)
                };
                self.camera
                    .zoom_at([anchor.x.into(), anchor.y.into()], zoom, dpr);
            }
        }
        if delta.x != 0. {
            self.fit = false;
        }
        self.camera.pan([delta.x.into(), delta.y.into()]);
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
                Color32::from_rgba_unmultiplied(0, 102, 99, 55),
                egui::Stroke::new(1.5, TEAL),
            ));
            clipped.add(egui::Shape::line(outline, egui::Stroke::new(1.5, TEAL)));
        }
    }

    fn draw_reading_location(
        &self,
        response: &egui::Response,
        painter: &egui::Painter,
        target: Rect,
        view: Viewport,
        origin: [f64; 2],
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
                Color32::from_rgba_unmultiplied(196, 116, 20, 55),
                egui::Stroke::new(1.5, Color32::from_rgb(160, 88, 12)),
            ));
            clipped.add(egui::Shape::line(
                outline,
                egui::Stroke::new(1.5, Color32::from_rgb(160, 88, 12)),
            ));
        }
    }

    fn canvas(&mut self, ui: &mut Ui) {
        let dpr = f64::from(ui.pixels_per_point());
        let (response, painter) =
            ui.allocate_painter(ui.available_size(), egui::Sense::click_and_drag());
        let rect = response.rect;
        painter.rect_filled(rect, 0, DESK);
        if rect.width() < 2. * MARGIN as f32 || rect.height() < 2. * MARGIN as f32 {
            return;
        }
        let extent = [rect.width().into(), rect.height().into()];
        let window = if let Some(m) = &self.measure {
            m.view(dpr)
                .map(|v| (v, extent.map(|w| (w - 512. / dpr) / 2.)))
        } else {
            self.input(&response, dpr);
            self.position(extent);
            self.camera.window(extent, dpr).map_err(|e| e.to_string())
        };
        let mut cursor_text = None;
        let result = window.and_then(|(view, origin)| {
            self.refresh(ui.ctx(), view, extent, dpr)?;
            if self.pending.is_none()
                && self.requested == Some(view)
                && self.error.is_none()
                && let Some(tex) = &self.texture.handle
            {
                let [w, h] = tex.resolution();
                let min = rect.min + vec2(origin[0] as f32, origin[1] as f32);
                let target =
                    Rect::from_min_size(min, vec2(w as f32, h as f32) / ui.pixels_per_point());
                painter.rect_filled(
                    target.translate(vec2(0., 3.)).expand(1.),
                    2,
                    Color32::from_black_alpha(28),
                );
                painter.rect_filled(target, 0, Color32::WHITE);
                painter.image(
                    tex.id(),
                    target,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
                if self.measure.is_none() {
                    self.text
                        .poll(ui, &mut self.host, &self.project, self.index);
                    self.text.overlay(&response, &painter, target, view, origin);
                    self.draw_edition_anchor(&response, &painter, target, view, origin);
                    self.draw_reading_location(&response, &painter, target, view, origin);
                }
                if let Some(p) = response.hover_pos().filter(|p| target.contains(*p)) {
                    ui.ctx().set_cursor_icon(if !self.text.left_pans() {
                        egui::CursorIcon::Text
                    } else if response.dragged() {
                        egui::CursorIcon::Grabbing
                    } else {
                        egui::CursorIcon::Grab
                    });
                    let p = p - rect.min;
                    let [x, y] = view.to_page([p.x.into(), p.y.into()], origin);
                    cursor_text = Some(format!("{x:.1}, {y:.1} pt"));
                }
            }
            Ok(())
        });
        if let Err(e) = result {
            self.host.invalidate();
            self.pending = None;
            self.texture.handle = None;
            eprintln!("Viewer: {e}");
            self.error = Some(e);
        }
        let start = paint_mark(ui);
        if let Some(e) = &self.error {
            let message = format!(
                "Could not draw this view. Select a sample or retry.\n{}",
                e.chars().take(80).collect::<String>()
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                message,
                FontId::proportional(14.),
                Color32::from_rgb(143, 47, 22),
            );
        } else if self.pending.is_some() || self.requested.is_none() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Preparing page...",
                FontId::proportional(16.),
                TEAL,
            );
        }
        self.ui_fonts.observe(ui, start, "page error");
        if self.diagnostics {
            egui::Window::new("Diagnostics")
                .resizable(false)
                .collapsible(false)
                .anchor(egui::Align2::RIGHT_TOP, [-12., rect.top() + 12.])
                .show(ui.ctx(), |ui| {
                    let start = paint_mark(ui);
                    ui.label(format!(
                        "CPU / Glow    |    {} uploads    {}",
                        self.texture.uploads,
                        cursor_text.unwrap_or_default()
                    ));
                    if self.pending.is_none() && self.error.is_none() && self.requested.is_some() {
                        ui.label(&self.detail);
                        ui.label(&self.text.metrics);
                        if let Some(edition) = &self.edition {
                            ui.label(format!(
                                "Bridge: {:?} pages={} compiles={} gen={} web={} html={} B source={}",
                                edition.columns(),
                                edition.prepared().map_or(0, |prepared| prepared.pages),
                                edition.print_compiles(),
                                edition.layout_generation(),
                                edition.web_scale().label(),
                                edition.web_bytes(edition.web_scale()),
                                edition.prepared().map_or(0, |prepared| prepared.typst_source_bytes),
                            ));
                            if let Some(error) = edition.locate_error() {
                                ui.label(format!("Bookmark error: {error}"));
                            }
                        }
                        if let Some(edition) = &self.local_edition {
                            ui.label(format!(
                                "Local {}: {} | pages={} compiles={} gen={} web={} html={} B source={} B assets={} B",
                                edition.format().as_str(),
                                edition.columns().label(),
                                edition.pages(),
                                edition.print_compiles(),
                                edition.layout_generation(),
                                edition.web_scale().label(),
                                edition.current_web_bytes(),
                                edition.source().source_bytes(),
                                edition.source().asset_bytes(),
                            ));
                        }
                        if let Some(report) = self.local_memory_report() {
                            ui.label(format!("Memory: {}", report.summary()));
                        }
                    }
                    self.ui_fonts.observe(ui, start, "diagnostics or error");
                    if let Some(summary) = self.ui_fonts.summary() {
                        ui.label(summary).on_hover_ui(|ui| { ui.label(self.ui_fonts.details()); });
                    }
                });
        }
    }
}

impl eframe::App for Reader {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        // A native close request can leave a final repaint in the event queue.
        if self.measure.as_ref().is_some_and(Measurement::finished) {
            return;
        }
        if self.measure.is_none() {
            self.controls(ui);
        }
        self.canvas(ui);
        if self.ui_fonts.changed {
            ui.ctx().request_repaint();
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.texture.handle = None;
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
                reader.controls(ui);
                reader.canvas(ui);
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
                INK,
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
            reader.controls(ui);
            reader.canvas(ui);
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
}
