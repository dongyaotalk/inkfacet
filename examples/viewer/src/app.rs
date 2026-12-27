//! One native viewport. The UI owns no compiler, scene, session or retained raster.
use crate::{
    Measurement, VIEW_PIXELS, chapter,
    host::{Host, Key, Project},
    texture::{MAX_PIXELS, Texture},
    viewport::{Camera, Viewport},
};
use eframe::egui::{self, Button, Color32, Context, FontId, Rect, RichText, Ui, pos2, vec2};
use std::time::Instant;

const TEAL: Color32 = Color32::from_rgb(0, 102, 99);
const INK: Color32 = Color32::from_rgb(23, 45, 56);
const DESK: Color32 = Color32::from_rgb(225, 233, 233);
const LESSON: &str = "从一段旧拱桥量出半径";
const CHORD: &str = "圆与弦";
const MARGIN: f64 = 20.;

fn configure(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::empty();
    for (name, bytes) in [
        (
            "Chapter",
            include_bytes!("../../chapter/InkFacetChapter.otf").as_slice(),
        ),
        (
            "Sample",
            include_bytes!("../../fonts/InkFacetSample.otf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), egui::FontData::from_static(bytes).into());
        for family in fonts.families.values_mut() {
            family.push(name.into());
        }
    }
    ctx.set_fonts(fonts);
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

pub fn open(input: Project, local: bool, timing: bool) -> Result<(), String> {
    let launch = Instant::now();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([920., 820.])
            .with_min_inner_size([690., 360.]),
        centered: true,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "InkFacet",
        options,
        Box::new(move |cc| {
            if cc.gl.is_none() {
                return Err("Glow context unavailable".into());
            }
            configure(&cc.egui_ctx);
            Ok(Box::new(Reader::new(
                &cc.egui_ctx,
                input,
                local,
                timing,
                launch,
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
    launch: Instant,
    measure: Option<Measurement>,
}

impl Reader {
    fn new(ctx: &Context, project: Project, local: bool, timing: bool, launch: Instant) -> Self {
        let repaint = ctx.clone();
        Self {
            host: Host::with_wake(move || repaint.request_repaint()),
            local: local.then(|| project.clone()),
            project,
            title: if local { "Local" } else { LESSON },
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
        self.detail.clear();
        self.error = None;
        self.index = index;
        self.size = None;
        self.center = true;
        self.camera.offset = [MARGIN; 2];
    }

    fn select(&mut self, name: &'static str) {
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
        self.page(0);
    }

    fn controls(&mut self, ui: &mut Ui) {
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
                    for name in [LESSON, CHORD, "Local"] {
                        if name == "Local" && self.local.is_none() {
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
        let jump = egui::Frame::new()
            .fill(Color32::WHITE)
            .inner_margin(6)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.text.toolbar(ui, &self.host)
            })
            .inner;
        if let Some((page, point)) = jump {
            if self.index != page {
                self.page(page)
            }
            self.text.reveal = Some(point);
            ui.ctx().request_repaint();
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
        if self.diagnostics {
            egui::Window::new("Diagnostics")
                .resizable(false)
                .collapsible(false)
                .anchor(egui::Align2::RIGHT_TOP, [-12., rect.top() + 12.])
                .show(ui.ctx(), |ui| {
                    ui.label(format!(
                        "CPU / Glow    |    {} uploads    {}",
                        self.texture.uploads,
                        cursor_text.unwrap_or_default()
                    ));
                    if self.pending.is_none() && self.error.is_none() && self.requested.is_some() {
                        ui.label(&self.detail);
                        ui.label(&self.text.metrics);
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
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.texture.handle = None;
        println!(
            "Close: {} uploads, page handle released, worker joined: {:?}",
            self.texture.uploads,
            self.host.shutdown()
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

    #[test]
    fn repository_fonts_cover_the_controls() {
        let ctx = Context::default();
        configure(&ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.fonts_mut(|fonts| {
                let font = FontId::proportional(16.);
                let controls = "Local InkFacet Diagnostics Hide details Prev Next Fit width Reset - + / 0123456789%";
                for text in [LESSON, CHORD, controls] {
                    assert!(fonts.has_glyphs(&font,text),"{text}");
                }
            });
        });
        output.textures_delta.clear();
    }
}
