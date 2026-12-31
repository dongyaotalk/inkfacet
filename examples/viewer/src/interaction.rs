//! Host policies over public importer evidence. None of this changes the raster.
use inkfacet_import_typst::{
    Document, PageText, TextLimits,
    text_query::{PageFragment, QueryLimits, SearchMatch},
};
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};

pub const QUERY_BYTES: usize = 256;
const CACHE_PAGES: usize = 5;
const CACHE_BYTES: usize = 2 << 20;

pub fn limits() -> QueryLimits {
    QueryLimits {
        query_bytes: QUERY_BYTES,
        pages: 64,
        scan_bytes: 1 << 20,
        hits: 128,
        fragments: 2048,
        result_bytes: 256 << 10,
    }
}

#[derive(Default)]
pub struct Scan {
    pub hits: Vec<SearchMatch>,
    pub gap: bool,
    pub truncated: bool,
    pub pages: usize,
}

#[derive(Default)]
pub struct TextCache {
    // One instance per compiled document (worker/session, revision and layout).
    pages: VecDeque<Arc<PageText>>,
    bytes: usize,
    builds: usize,
}

pub struct TextReply {
    pub index: Arc<PageText>,
    pub scan: Option<Scan>,
    pub elapsed: Duration,
    pub cached: usize,
    pub builds: usize,
}

impl TextCache {
    fn index(&mut self, doc: &Document, physical: usize) -> Result<Arc<PageText>, String> {
        if let Some(i) = self.pages.iter().position(|p| p.physical() == physical) {
            let hit = self.pages.remove(i).expect("found above");
            self.pages.push_back(hit.clone());
            return Ok(hit);
        }
        let index = Arc::new(
            doc.page_text_with_limits(
                physical,
                TextLimits {
                    index_bytes: CACHE_BYTES,
                    text_bytes: 128 << 10,
                    scratch_bytes: 1 << 20,
                    ..TextLimits::default()
                },
            )
            .map_err(|e| e.to_string())?,
        );
        let size = index.accounted_bytes();
        if size > CACHE_BYTES {
            return Err("Text index exceeds cache budget".into());
        }
        while self.pages.len() >= CACHE_PAGES || self.bytes > CACHE_BYTES - size {
            let old = self.pages.pop_front().expect("an entry must be present");
            self.bytes -= old.accounted_bytes();
        }
        self.bytes += size;
        self.builds += 1;
        self.pages.push_back(index.clone());
        Ok(index)
    }

    pub fn read(
        &mut self,
        doc: &Document,
        physical: usize,
        query: Option<&str>,
        current: impl Fn() -> bool,
    ) -> Result<TextReply, String> {
        let start = Instant::now();
        let check = || {
            if current() {
                Ok(())
            } else {
                Err(String::from("Text request cancelled"))
            }
        };
        check()?;
        let index = self.index(doc, physical)?;
        let scan = if let Some(q) = query {
            let mut budget = limits();
            if q.len() > budget.query_bytes {
                return Err("Query too long".into());
            }
            let mut result = Scan::default();
            if !q.is_empty() {
                for n in 1..=doc.pages() {
                    check()?;
                    if budget.pages == 0 || budget.hits == 0 || budget.scan_bytes == 0 {
                        result.truncated = true;
                        break;
                    }
                    let page = if n == physical {
                        index.clone()
                    } else {
                        self.index(doc, n)?
                    };
                    let found = page.search(q, budget).map_err(|e| e.to_string())?;
                    check()?;
                    result.pages += 1;
                    result.gap |= found.coverage_gap;
                    result.truncated = found.resume.is_some();
                    budget.pages -= 1;
                    budget.scan_bytes = budget.scan_bytes.saturating_sub(page.text().len());
                    for h in found.hits {
                        let bytes = size_of::<SearchMatch>()
                            + h.selection.copy.len()
                            + h.selection.fragments.len() * size_of::<PageFragment>();
                        budget.result_bytes = budget
                            .result_bytes
                            .checked_sub(bytes)
                            .ok_or("Text result exceeds budget")?;
                        budget.fragments = budget
                            .fragments
                            .checked_sub(h.selection.fragments.len())
                            .ok_or("Fragment budget exceeded")?;
                        budget.hits -= 1;
                        result.hits.push(h);
                    }
                    if result.truncated {
                        break;
                    }
                }
            }
            Some(result)
        } else {
            None
        };
        check()?;
        Ok(TextReply {
            index,
            scan,
            elapsed: start.elapsed(),
            cached: self.bytes,
            builds: self.builds,
        })
    }
}

use crate::workspace::Palette;
use crate::{
    host::{Host, Project, TextKey},
    viewport::Viewport,
};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Stroke, StrokeKind, Ui};
use inkfacet_import_typst::{
    text_index::{SelectionQuad, TextRect},
    text_query::{Precision, Selection},
};

#[derive(Default, Clone, Copy, PartialEq)]
enum Mode {
    #[default]
    Pan,
    Text,
    Box,
}

#[derive(Default)]
pub struct Interaction {
    query: String,
    dirty: bool,
    pending: Option<TextKey>,
    index: Option<Arc<PageText>>,
    results: Option<Scan>,
    active: Option<usize>,
    selection: Option<Selection>,
    anchor: Option<(f32, f32)>,
    error: Option<String>,
    note: String,
    mode: Mode,
    debug: bool,
    focus_search: bool,
    ime_composing: bool,
    pub reveal: Option<(f32, f32)>,
    pub metrics: String,
}

impl Interaction {
    #[cfg(test)]
    pub(crate) fn indexed(&self) -> bool {
        self.index.is_some()
    }
    #[cfg(test)]
    pub(crate) fn test_has_selection(&self) -> bool {
        self.selection.is_some()
    }
    pub fn selection(&self) -> Option<&Selection> {
        self.selection.as_ref()
    }
    #[cfg(test)]
    pub(crate) fn test_select_quote(&mut self, quote: &str, occurrence: usize) -> bool {
        let Some(index) = self.index.as_ref() else {
            return false;
        };
        let Ok(found) = index.search(quote, limits()) else {
            return false;
        };
        let Some(hit) = found.hits.into_iter().nth(occurrence) else {
            return false;
        };
        self.mode = Mode::Text;
        self.selection = Some(hit.selection);
        self.debug = true;
        true
    }
    #[cfg(test)]
    pub(crate) fn test_query_is_empty(&self) -> bool {
        self.query.is_empty()
    }
    #[cfg(test)]
    pub(crate) fn test_set_query(&mut self, query: &str) {
        self.query = query.to_string();
        self.dirty = true;
    }
    #[cfg(test)]
    pub(crate) fn test_status(&self) -> String {
        self.status_text()
    }
    #[cfg(test)]
    pub(crate) fn test_hit_count(&self) -> usize {
        self.results.as_ref().map_or(0, |r| r.hits.len())
    }
    #[cfg(test)]
    pub(crate) fn test_active_hit(&self) -> Option<usize> {
        self.active
    }
    pub fn request_search_focus(&mut self) {
        self.focus_search = true;
    }
    pub fn set_ime_composing(&mut self, active: bool) {
        self.ime_composing = active;
    }
    #[cfg(test)]
    pub(crate) fn test_select_first(&mut self) {
        let index = self.index.as_ref().expect("text ready");
        let c = index
            .clusters()
            .iter()
            .find(|c| c.selection.is_some() && c.mapped)
            .unwrap();
        let q = c.selection.unwrap();
        let pt = (
            (q.top_left.0 + q.bottom_right.0) / 2.,
            (q.top_left.1 + q.bottom_right.1) / 2.,
        );
        self.mode = Mode::Text;
        self.choose(pt, pt);
        assert!(self.selection.as_ref().is_some_and(|s| !s.copy.is_empty()));
        self.debug = true;
    }
    pub fn left_pans(&self) -> bool {
        self.mode == Mode::Pan
    }
    pub fn leave(&mut self) {
        self.pending = None;
        self.index = None;
        self.selection = None;
        self.anchor = None;
        self.error = None;
        self.note.clear();
        self.reveal = None;
    }
    pub fn reset_for_new_edition(&mut self) {
        *self = Self::default();
    }
    fn edit(&mut self, host: &Host) {
        host.cancel_text();
        self.pending = None;
        self.results = None;
        self.active = None;
        self.error = None;
        self.dirty = !self.query.is_empty();
        self.reveal = None;
    }
    // Called only when an actual raster of this page is on screen. No .submit().
    pub fn poll(&mut self, ui: &Ui, host: &mut Host, project: &Project, index: i64) {
        if self.error.is_some() {
            return;
        }
        if self.pending.is_none() && (self.index.is_none() || self.dirty) {
            match host.request_text(project, index, self.dirty.then_some(self.query.as_str())) {
                Ok(key) => self.pending = Some(key),
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            }
        }
        let Some(key) = &self.pending else { return };
        match host.poll_text(key) {
            Ok(None) => (),
            Err(e) => {
                self.pending = None;
                self.error = Some(e);
            }
            Ok(Some(reply)) => {
                self.pending = None;
                self.metrics = format!(
                    "Index builds {} | retained {} KiB | text job {:.2} ms",
                    reply.builds,
                    reply.cached / 1024,
                    reply.elapsed.as_secs_f64() * 1000.
                );
                self.index = Some(reply.index);
                if let Some(scan) = reply.scan {
                    self.results = Some(scan);
                    self.dirty = false;
                }
                ui.ctx().request_repaint();
            }
        }
    }
    fn step(&mut self, forward: bool) -> Option<(i64, (f32, f32))> {
        let hits = &self.results.as_ref()?.hits;
        let n = hits.len();
        if n == 0 {
            return None;
        }
        let i = match (self.active, forward) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        let f = hits[i].selection.fragments.first()?;
        self.active = Some(i);
        Some((
            i64::try_from(f.physical).ok()?.checked_sub(1)?,
            f.quad.top_left,
        ))
    }
    pub fn status_text(&self) -> String {
        let status = if let Some(e) = &self.error {
            format!("Text: {e}")
        } else if self.dirty {
            "Scanning...".into()
        } else if let Some(r) = &self.results {
            format!(
                "{} / {} hits on {} scanned pages{}{}",
                self.active.map_or(0, |i| i + 1),
                r.hits.len(),
                r.pages,
                if r.truncated { " (limit reached)" } else { "" },
                if r.gap { " | partial mapping" } else { "" }
            )
        } else if self.index.is_none() {
            "Preparing text...".into()
        } else {
            "Ready".into()
        };
        if self.note.is_empty() {
            status
        } else {
            format!("{status} | {}", self.note)
        }
    }
    fn control_focus(ui: &Ui, response: &egui::Response, palette: &Palette) {
        if response.has_focus() {
            ui.painter().rect_stroke(
                response.rect.expand(2.),
                CornerRadius::same(2),
                Stroke::new(2., palette.accent),
                StrokeKind::Outside,
            );
        }
    }
    fn selection_panel(&mut self, ui: &mut Ui, palette: &Palette) {
        ui.horizontal(|ui| {
            for (mode, label) in [(Mode::Pan, "Pan"), (Mode::Text, "Text"), (Mode::Box, "Box")] {
                let active = self.mode == mode;
                let button = egui::Button::new(RichText::new(label).color(if active {
                    palette.background
                } else {
                    palette.text
                }))
                .min_size(egui::vec2(32., 32.))
                .fill(if active {
                    palette.accent
                } else {
                    Color32::TRANSPARENT
                });
                let response = ui.add(button);
                Self::control_focus(ui, &response, palette);
                if response.clicked() && !active {
                    self.mode = mode;
                    self.anchor = None;
                }
            }
        });
        let copy = self.selection.as_ref().filter(|s| !s.copy.is_empty());
        let shortcut = !ui.ctx().egui_wants_keyboard_input()
            && !self.ime_composing
            && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        let copy_response = ui.add_enabled(
            copy.is_some(),
            egui::Button::new("Copy").min_size(egui::vec2(32., 32.)),
        );
        Self::control_focus(ui, &copy_response, palette);
        let click = copy_response.clicked();
        if let Some(s) = copy
            && (click || shortcut)
        {
            ui.ctx().copy_text(s.copy.clone());
        }
        let geometry = ui.add_sized(
            [ui.available_width(), 32.],
            egui::Checkbox::new(&mut self.debug, "Geometry"),
        );
        Self::control_focus(ui, &geometry, palette);
    }
    /// Search and selection controls hosted by the left Search tab. All text
    /// limits, scan pages, hit wrap and cancellation stay in `Interaction`.
    pub fn search_panel(
        &mut self,
        ui: &mut Ui,
        host: &Host,
        palette: &Palette,
    ) -> Option<(i64, (f32, f32))> {
        let mut jump = None;
        let field = ui.add_sized(
            [ui.available_width(), 32.],
            egui::TextEdit::singleline(&mut self.query).char_limit(QUERY_BYTES),
        );
        if std::mem::take(&mut self.focus_search) {
            field.request_focus();
        }
        Self::control_focus(ui, &field, palette);
        if field.changed() {
            self.edit(host);
        }
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let has = self.results.as_ref().is_some_and(|r| !r.hits.is_empty());
        ui.horizontal(|ui| {
            let back = ui.add_enabled(
                has,
                egui::Button::new("Back hit").min_size(egui::vec2(32., 32.)),
            );
            Self::control_focus(ui, &back, palette);
            if back.clicked() {
                jump = self.step(false);
            }
            let next = ui.add_enabled(
                has,
                egui::Button::new("Next hit").min_size(egui::vec2(32., 32.)),
            );
            Self::control_focus(ui, &next, palette);
            if next.clicked() || (has && enter) {
                jump = self.step(true);
            }
        });
        let status = self.status_text();
        ui.add(egui::Label::new(status).wrap());
        ui.separator();
        self.selection_panel(ui, palette);
        jump
    }
    fn choose(&mut self, a: (f32, f32), b: (f32, f32)) {
        let Some(index) = &self.index else { return };
        let result = if self.mode == Mode::Box && a != b {
            index.select_rect(
                TextRect {
                    min: (a.0.min(b.0), a.1.min(b.1)),
                    max: (a.0.max(b.0), a.1.max(b.1)),
                },
                limits(),
            )
        } else {
            (|| match (index.hit_test(a)?, index.hit_test(b)?) {
                (Some(x), Some(y)) => index.select_between(&x, &y, limits()),
                _ => Ok(Selection::default()),
            })()
        };
        self.selection = None;
        match result {
            Ok(s) => {
                self.note = if s.copy.is_empty() {
                    "No text here"
                } else if s.precision == Precision::ExpandedToCluster {
                    "Whole cluster selected"
                } else {
                    "Selection ready"
                }
                .into();
                self.selection = Some(s);
            }
            Err(e) => self.note = e.to_string(),
        }
    }
    pub fn overlay(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        target: Rect,
        view: Viewport,
        origin: [f64; 2],
    ) {
        let pt = |pos: Pos2| {
            let local = pos - response.rect.min;
            let [x, y] = view.to_page([local.x.into(), local.y.into()], origin);
            (x as f32, y as f32)
        };
        if self.mode != Mode::Pan {
            let press = response.ctx.input(|i| i.pointer.press_origin());
            let inside = press.filter(|p| target.contains(*p));
            if response.drag_started_by(egui::PointerButton::Primary) {
                self.anchor = inside.map(pt);
            }
            if response.clicked_by(egui::PointerButton::Primary)
                && let Some(pos) = response
                    .interact_pointer_pos()
                    .filter(|p| target.contains(*p))
            {
                let p = pt(pos);
                self.choose(p, p);
            }
            if (response.dragged_by(egui::PointerButton::Primary)
                || response.drag_stopped_by(egui::PointerButton::Primary))
                && let (Some(a), Some(b)) = (self.anchor, response.interact_pointer_pos())
            {
                self.choose(a, pt(target.clamp(b)));
            }
            if response.drag_stopped() {
                self.anchor = None
            }
        }
        let Some(index) = &self.index else { return };
        let painter = painter.with_clip_rect(target.intersect(response.rect));
        let project = |(x, y): (f32, f32)| {
            let [x, y] = view.to_ui([x.into(), y.into()], origin);
            response.rect.min + egui::vec2(x as f32, y as f32)
        };
        let poly = |q: SelectionQuad, color: Color32| {
            let points = [q.top_left, q.top_right, q.bottom_right, q.bottom_left].map(project);
            if Rect::from_points(&points).intersects(painter.clip_rect()) {
                painter.add(egui::Shape::convex_polygon(
                    points.to_vec(),
                    color,
                    Stroke::NONE,
                ));
            }
        };
        if let Some(r) = &self.results {
            for (i, h) in r.hits.iter().enumerate() {
                for f in &h.selection.fragments {
                    if f.belongs_to(index) {
                        poly(
                            f.quad,
                            if self.active == Some(i) {
                                Color32::from_rgba_unmultiplied(245, 122, 0, 133)
                            } else {
                                Color32::from_rgba_unmultiplied(255, 200, 0, 68)
                            },
                        );
                    }
                }
            }
        }
        if let Some(s) = &self.selection {
            for f in &s.fragments {
                if f.belongs_to(index) {
                    poly(f.quad, Color32::from_rgba_unmultiplied(0, 100, 200, 105));
                }
            }
        }
        if self.debug {
            for c in index.clusters() {
                if let Some(q) = c.selection {
                    let a = project(c.baseline_start);
                    let b = project(c.baseline_end);
                    if Rect::from_two_pos(a, b)
                        .expand(1.)
                        .intersects(painter.clip_rect())
                    {
                        poly(q, Color32::from_rgba_unmultiplied(20, 150, 100, 25));
                        painter.line_segment([a, b], Stroke::new(0.7, Color32::DARK_GREEN));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkfacet_import_typst::{Options, compile};
    fn open(name: &str) -> Document {
        compile(
            &crate::chapter().join(name),
            &Options {
                font_dir: Some(crate::chapter()),
                ..Default::default()
            },
        )
        .unwrap()
    }
    fn center(p: &PageText, i: usize) -> (f32, f32) {
        let q = p.clusters()[i].selection.unwrap();
        (
            (q.top_left.0 + q.bottom_right.0) / 2.,
            (q.top_left.1 + q.bottom_right.1) / 2.,
        )
    }
    #[test]
    fn both_fixtures_select_real_letters_and_keep_bounded_cache() {
        for (name, n, needle) in [
            ("chapter.typ", 4, "木工在样板上"),
            ("../chord.typ", 1, "圆与弦"),
        ] {
            let doc = open(name);
            let mut cache = TextCache::default();
            let first = cache.read(&doc, n, Some(needle), || true).unwrap();
            println!(
                "public fixture {name} first {:?}, retained {} B",
                first.elapsed, first.cached
            );
            assert!(first.cached <= CACHE_BYTES && cache.pages.len() <= CACHE_PAGES);
            let scan = first.scan.unwrap();
            assert_eq!(scan.pages, doc.pages());
            assert!(!scan.truncated);
            assert_eq!(scan.hits.len(), 1);
            let hit = &scan.hits[0].selection;
            assert_eq!(hit.copy, needle);
            let f = hit.fragments.first().unwrap();
            assert!(f.belongs_to(&first.index));
            let x = center(&first.index, f.clusters.start);
            let y = center(&first.index, hit.fragments.last().unwrap().clusters.end - 1);
            let mut ui = Interaction {
                index: Some(first.index),
                mode: Mode::Text,
                ..Default::default()
            };
            ui.choose(y, x);
            assert_eq!(ui.selection.take().unwrap().copy, needle);
            ui.choose(x, x);
            assert_eq!(
                ui.selection.take().unwrap().copy,
                needle.chars().next().unwrap().to_string()
            );
            ui.mode = Mode::Box;
            ui.choose((x.0 - 1., x.1 - 1.), (x.0 + 1., x.1 + 1.));
            assert_eq!(
                ui.selection.take().unwrap().copy,
                needle.chars().next().unwrap().to_string()
            );
            ui.choose((1., 1.), (1., 1.));
            assert!(ui.selection.take().unwrap().copy.is_empty());
            let repeat = cache.read(&doc, n, Some(needle), || true).unwrap();
            println!(
                "repeat {:?}, {} builds, retained {} B",
                repeat.elapsed, repeat.builds, repeat.cached
            );
            let absent = cache.read(&doc, n, Some("NO_SUCH_MATCH"), || true).unwrap();
            assert!(absent.scan.unwrap().hits.is_empty());
            assert!(
                cache
                    .read(&doc, n, Some(&"a".repeat(QUERY_BYTES + 1)), || true)
                    .is_err()
            );
            assert!(cache.read(&doc, n, Some(needle), || false).is_err());
            if doc.pages() > 1 {
                let scan = cache
                    .read(&doc, n, Some("测量手记"), || true)
                    .unwrap()
                    .scan
                    .unwrap();
                let pages: std::collections::BTreeSet<_> = scan
                    .hits
                    .iter()
                    .map(|h| h.selection.fragments[0].physical)
                    .collect();
                assert_eq!(pages.len(), 5);
                let mut ui = Interaction {
                    results: Some(scan),
                    ..Default::default()
                };
                assert_eq!(ui.step(false).unwrap().0, 4);
                assert_eq!(ui.step(true).unwrap().0, 0);
            }
        }
    }
}

#[cfg(test)]
#[test]
fn grapheme_spaces_and_truncation_are_engine_evidence() {
    let root = std::env::temp_dir().join(format!("inkfacet-viewer-query-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let file = root.join("sample.typ");
    std::fs::write(
        &file,
        r##"#set text(font:"Libertinus Serif")
office fi é   #for _ in range(160) { [aa ] }"##,
    )
    .unwrap();
    let document = inkfacet_import_typst::compile(&file, &Default::default()).unwrap();
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(root).unwrap();
    let mut cache = TextCache::default();
    let first = cache.read(&document, 1, Some("fi"), || true).unwrap();
    let scan = first.scan.unwrap();
    let match0 = &scan.hits[0].selection;
    assert_eq!(match0.precision, Precision::ExpandedToCluster);
    assert_eq!(match0.copy, "ffi");
    assert!(
        cache
            .read(&document, 1, Some("\u{301}"), || true)
            .unwrap()
            .scan
            .unwrap()
            .hits
            .is_empty()
    );
    let r = cache
        .read(&document, 1, Some(" "), || true)
        .unwrap()
        .scan
        .unwrap();
    assert!(r.hits.iter().all(|h| h.selection.copy == " "));
    let r = cache
        .read(&document, 1, Some("aa"), || true)
        .unwrap()
        .scan
        .unwrap();
    assert!(r.truncated);
    assert_eq!(r.hits.len(), limits().hits);
    assert!(cache.bytes <= CACHE_BYTES);
}
