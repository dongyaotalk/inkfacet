//! The worker owns compilation and rendering. Only owned results cross threads.
use crate::viewport::{Viewport, physical};
use inkfacet_import_typst::{Document as CompiledDocument, Options, compile};
use inkfacet_render_cpu::{PreparedPage, Raster, Session, Ticket};
use inkfacet_scene::Region;
use std::{
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::Instant,
};

#[cfg(feature = "desktop")]
use crate::interaction::{TextCache, TextReply};

pub const CACHE_BYTES: u64 = 2 << 20;

enum Source {
    File {
        path: PathBuf,
        fonts: Option<PathBuf>,
    },
    #[cfg(feature = "desktop")]
    Prepared {
        path: PathBuf,
        fonts: Option<PathBuf>,
        document: Arc<CompiledDocument>,
    },
    #[cfg(feature = "desktop")]
    Generated {
        file: Arc<crate::edition::GeneratedTypst>,
        fonts: Option<PathBuf>,
    },
    #[cfg(feature = "desktop")]
    Local {
        prepared: Arc<crate::project::PreparedLocalLayout>,
    },
}

impl std::fmt::Debug for Source {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Source")
            .field("path", self.path())
            .finish_non_exhaustive()
    }
}

impl Source {
    fn path(&self) -> &PathBuf {
        match self {
            Self::File { path, .. } => path,
            #[cfg(feature = "desktop")]
            Self::Prepared { path, .. } => path,
            #[cfg(feature = "desktop")]
            Self::Generated { file, .. } => file.path_buf(),
            #[cfg(feature = "desktop")]
            Self::Local { prepared } => prepared.path_buf(),
        }
    }

    fn fonts(&self) -> Option<PathBuf> {
        match self {
            Self::File { fonts, .. } => fonts.clone(),
            #[cfg(feature = "desktop")]
            Self::Prepared { fonts, .. } => fonts.clone(),
            #[cfg(feature = "desktop")]
            Self::Generated { fonts, .. } => fonts.clone(),
            #[cfg(feature = "desktop")]
            Self::Local { prepared } => Some(prepared.font_dir().to_path_buf()),
        }
    }
}

// Clones share one open instance. Reopening the same path gets a new identity;
// generated sources stay owned through the shared generated-file handle.
#[derive(Clone, Debug)]
pub struct Project {
    source: Arc<Source>,
    pub revision: u64,
    pub layout: u64,
}

impl Project {
    pub fn new(path: PathBuf, fonts: Option<PathBuf>) -> Self {
        Self {
            source: Arc::new(Source::File { path, fonts }),
            revision: 0,
            layout: 0,
        }
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn prepared_file(
        path: PathBuf,
        fonts: Option<PathBuf>,
        document: Arc<CompiledDocument>,
    ) -> Self {
        Self {
            source: Arc::new(Source::Prepared {
                path,
                fonts,
                document,
            }),
            revision: 0,
            layout: 0,
        }
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn generated(
        file: Arc<crate::edition::GeneratedTypst>,
        fonts: Option<PathBuf>,
    ) -> Self {
        Self {
            source: Arc::new(Source::Generated { file, fonts }),
            revision: 0,
            layout: 0,
        }
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn local(prepared: Arc<crate::project::PreparedLocalLayout>) -> Self {
        Self {
            source: Arc::new(Source::Local { prepared }),
            revision: 0,
            layout: 0,
        }
    }

    #[cfg(feature = "desktop")]
    fn local_prepared(&self) -> Option<&Arc<crate::project::PreparedLocalLayout>> {
        match self.source.as_ref() {
            Source::Local { prepared } => Some(prepared),
            _ => None,
        }
    }

    #[cfg(feature = "desktop")]
    fn prepared_document(&self) -> Option<&Arc<CompiledDocument>> {
        match self.source.as_ref() {
            Source::Prepared { document, .. } => Some(document),
            _ => None,
        }
    }

    pub fn path(&self) -> &std::path::Path {
        self.source.path()
    }

    pub fn font_dir(&self) -> Option<PathBuf> {
        self.source.fonts()
    }
}

impl PartialEq for Project {
    fn eq(&self, other: &Self) -> bool {
        if self.revision != other.revision || self.layout != other.layout {
            return false;
        }
        match (self.source.as_ref(), other.source.as_ref()) {
            (Source::File { .. }, Source::File { .. }) => Arc::ptr_eq(&self.source, &other.source),
            #[cfg(feature = "desktop")]
            (
                Source::Prepared {
                    path: left_path,
                    fonts: left_fonts,
                    document: left_document,
                },
                Source::Prepared {
                    path: right_path,
                    fonts: right_fonts,
                    document: right_document,
                },
            ) => {
                left_path == right_path
                    && left_fonts == right_fonts
                    && Arc::ptr_eq(left_document, right_document)
            }
            #[cfg(feature = "desktop")]
            (
                Source::Generated {
                    file: left,
                    fonts: left_fonts,
                },
                Source::Generated {
                    file: right,
                    fonts: right_fonts,
                },
            ) => Arc::ptr_eq(left, right) && left_fonts == right_fonts,
            #[cfg(feature = "desktop")]
            (Source::Local { prepared: left }, Source::Local { prepared: right }) => {
                Arc::ptr_eq(left, right)
            }
            #[cfg(feature = "desktop")]
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    worker: thread::ThreadId,
    project: Project,
    physical: usize,
    serial: u64,
    view: Viewport,
    max_pixels: u64,
}

#[cfg(feature = "desktop")]
#[derive(Clone, PartialEq, Debug)]
pub struct TextKey {
    worker: thread::ThreadId,
    project: Project,
    physical: usize,
    serial: u64,
}

enum Work {
    Render(Job),
    #[cfg(feature = "desktop")]
    Text(TextKey, Option<String>),
}

struct Job {
    key: Key,
    input: Instant,
    started: Instant,
}

pub struct Display {
    pub size: (f32, f32),
    // Submission, dequeue, start of draw, committed pixels.
    pub marks: [Instant; 4],
    pub pages: usize,
    pub region: Region,
    pub raster: Raster,
    pub retained: u64,
    pub generation: u64,
    pub warnings: Arc<[String]>,
}

#[derive(Default, Debug, Clone, Copy)]
pub struct Stats {
    pub peak_pending: usize,
    pub peak_active: usize,
    pub peak_ready: usize,
    pub replacements: u64,
    pub cancellations: u64,
    pub discarded: u64,
    #[cfg(feature = "desktop")]
    pub discarded_text: u64,
    pub delivered: u64,
    pub peak_output: usize,
    pub peak_retained: u64,
}

#[derive(Default)]
struct Slots {
    latest: Option<Key>,
    pending: Option<(Key, Instant)>,
    busy: bool,
    ticket: Option<Ticket>,
    ready: Option<(Key, Result<Display, String>)>,
    closed: bool,
    stats: Stats,
    #[cfg(feature = "desktop")]
    text: TextSlots,
}

#[cfg(feature = "desktop")]
#[derive(Default)]
struct TextSlots {
    presented: Option<(Project, usize)>,
    latest: Option<TextKey>,
    pending: Option<(TextKey, Option<String>)>,
    ready: Option<Result<TextReply, String>>,
}

impl Slots {
    #[cfg(feature = "desktop")]
    fn cancel_text(&mut self) {
        let pending = self.text.pending.take().is_some();
        let ready = self.text.ready.take().is_some();
        if pending || ready {
            self.stats.discarded_text += 1;
        }
        self.text.latest = None;
    }
    fn leave_page(&mut self) {
        self.invalidate();
        #[cfg(feature = "desktop")]
        {
            self.cancel_text();
            self.text.presented = None;
        }
    }
    fn idle(&self) -> bool {
        #[cfg(feature = "desktop")]
        if self.text.pending.is_some() {
            return false;
        }
        self.pending.is_none()
    }
    fn invalidate(&mut self) {
        self.latest = None;
        if self.pending.take().is_some() {
            self.stats.replacements += 1;
        }
        if let Some(ticket) = self.ticket.take() {
            ticket.cancel();
            self.stats.cancellations += 1;
        }
        if self.ready.take().is_some() {
            self.stats.discarded += 1;
        }
    }

    fn sample(&mut self) {
        self.stats.peak_pending = self.stats.peak_pending.max(self.pending.is_some() as usize);
        self.stats.peak_active = self.stats.peak_active.max(self.busy as usize);
        self.stats.peak_ready = self.stats.peak_ready.max(self.ready.is_some() as usize);
    }
}

#[derive(Default)]
struct Mailbox {
    slots: Mutex<Slots>,
    changed: Condvar,
    wake: Option<Box<dyn Fn() + Send + Sync>>,
}

impl Mailbox {
    fn next(&self) -> Option<Work> {
        let mut s = self
            .changed
            .wait_while(self.slots.lock().unwrap(), |s| !s.closed && s.idle())
            .unwrap();
        // A waiting raster has priority. Same-page resizes keep text valid.
        #[cfg(feature = "desktop")]
        if s.pending.is_none()
            && let Some((key, query)) = s.text.pending.take()
        {
            return Some(Work::Text(key, query));
        }
        let (key, input) = s.pending.take()?;
        s.busy = true;
        s.sample();
        Some(Work::Render(Job {
            key,
            input,
            started: Instant::now(),
        }))
    }

    fn current(&self, key: &Key) -> bool {
        self.slots.lock().unwrap().latest.as_ref() == Some(key)
    }

    fn finish(&self, key: &Key, output: Result<Display, String>) {
        let mut s = self.slots.lock().unwrap();
        s.busy = false;
        s.ticket = None;
        if s.latest.as_ref() == Some(key) {
            if let Ok(out) = &output {
                s.stats.peak_output = s.stats.peak_output.max(out.raster.pixels().len());
                s.stats.peak_retained = s.stats.peak_retained.max(out.retained);
            }
            s.ready = Some((key.clone(), output));
            s.sample();
            drop(s);
            self.notify();
        } else {
            // Errors have exactly the same freshness requirement as pixels.
            s.stats.discarded += 1;
        }
    }

    fn close(&self) {
        let mut s = self.slots.lock().unwrap();
        s.closed = true;
        s.leave_page();
        drop(s);
        self.notify();
    }

    // A UI callback may take its own locks.
    fn notify(&self) {
        self.changed.notify_all();
        if let Some(wake) = &self.wake {
            wake();
        }
    }
}

pub struct Host {
    shared: Arc<Mailbox>,
    serial: u64,
    worker: Option<JoinHandle<()>>,
}

impl Host {
    pub fn new() -> Self {
        Self::start(|_| {})
    }

    fn start(hook: impl FnMut(Stage) + Send + 'static) -> Self {
        Self::spawn(hook, None)
    }

    #[cfg(feature = "desktop")]
    pub fn with_wake(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::spawn(|_| {}, Some(Box::new(wake)))
    }

    fn spawn(
        hook: impl FnMut(Stage) + Send + 'static,
        wake: Option<Box<dyn Fn() + Send + Sync>>,
    ) -> Self {
        let shared = Arc::new(Mailbox {
            wake,
            ..Default::default()
        });
        let queue = shared.clone();
        let worker = thread::spawn(move || {
            // Wake a waiting consumer even if the worker unwinds.
            struct OnExit(Arc<Mailbox>);
            impl Drop for OnExit {
                fn drop(&mut self) {
                    self.0.close();
                }
            }
            let guard = OnExit(queue);
            run(&guard.0, hook);
        });
        Self {
            shared,
            serial: 0,
            worker: Some(worker),
        }
    }

    pub fn submit(
        &mut self,
        project: &Project,
        index: i64,
        view: Viewport,
        max_pixels: u64,
    ) -> Result<Key, String> {
        let input = Instant::now();
        let key = Key {
            worker: self.worker.as_ref().ok_or("worker closed")?.thread().id(),
            project: project.clone(),
            physical: physical(index)?,
            serial: self
                .serial
                .checked_add(1)
                .ok_or("request counter exhausted")?,
            view,
            max_pixels,
        };
        let mut s = self.shared.slots.lock().unwrap();
        if s.closed {
            return Err("worker closed".into());
        }
        self.serial = key.serial;
        #[cfg(feature = "desktop")]
        if s.text
            .presented
            .as_ref()
            .is_some_and(|(p, n)| p != project || *n != key.physical)
        {
            s.leave_page();
        }
        s.invalidate();
        s.latest = Some(key.clone());
        s.pending = Some((key.clone(), input));
        s.sample();
        self.shared.changed.notify_all();
        Ok(key)
    }

    // Terminal callers may wait. A window only polls on a repaint.
    pub fn receive(&self, key: &Key) -> Result<Display, String> {
        let mut slots = self.shared.slots.lock().unwrap();
        loop {
            if let Some(display) = Self::take(&mut slots, key)? {
                return Ok(display);
            }
            slots = self.shared.changed.wait(slots).unwrap();
        }
    }

    #[cfg(any(feature = "desktop", test))]
    pub fn poll(&self, key: &Key) -> Result<Option<Display>, String> {
        Self::take(&mut self.shared.slots.lock().unwrap(), key)
    }

    #[cfg(feature = "desktop")]
    pub fn invalidate(&self) {
        self.shared.slots.lock().unwrap().leave_page();
    }

    #[cfg(feature = "desktop")]
    pub fn cancel_text(&self) {
        self.shared.slots.lock().unwrap().cancel_text();
    }

    #[cfg(feature = "desktop")]
    pub fn request_text(
        &mut self,
        project: &Project,
        index: i64,
        query: Option<&str>,
    ) -> Result<TextKey, String> {
        let mut s = self.shared.slots.lock().unwrap();
        let physical = physical(index)?;
        if s.closed || s.text.presented.as_ref() != Some(&(project.clone(), physical)) {
            return Err("Page no longer active".into());
        }
        s.cancel_text();
        if query.is_some_and(|q| q.len() > crate::interaction::QUERY_BYTES) {
            return Err("Query too long".into());
        }
        self.serial = self
            .serial
            .checked_add(1)
            .ok_or("request counter exhausted")?;
        let key = TextKey {
            worker: self.worker.as_ref().ok_or("worker closed")?.thread().id(),
            project: project.clone(),
            physical,
            serial: self.serial,
        };
        s.text.latest = Some(key.clone());
        s.text.pending = Some((key.clone(), query.map(str::to_owned)));
        self.shared.changed.notify_all();
        Ok(key)
    }

    #[cfg(feature = "desktop")]
    pub fn poll_text(&self, key: &TextKey) -> Result<Option<TextReply>, String> {
        let mut s = self.shared.slots.lock().unwrap();
        if s.closed || s.text.latest.as_ref() != Some(key) {
            return Err("Text request cancelled".into());
        }
        let Some(result) = s.text.ready.take() else {
            return Ok(None);
        };
        s.text.latest = None;
        result.map(Some)
    }

    fn take(s: &mut Slots, key: &Key) -> Result<Option<Display>, String> {
        if s.closed {
            return Err("worker closed".into());
        }
        if s.latest.as_ref() != Some(key) || s.ready.as_ref().is_some_and(|(k, _)| k != key) {
            return Err("superseded request".into());
        }
        let Some((_, result)) = s.ready.take() else {
            return Ok(None);
        };
        s.latest = None;
        if result.is_ok() {
            s.stats.delivered += 1;
            #[cfg(feature = "desktop")]
            {
                s.text.presented = Some((key.project.clone(), key.physical));
            }
        }
        result.map(Some)
    }

    pub fn shutdown(&mut self) -> Stats {
        self.shared.close();
        if let Some(worker) = self.worker.take() {
            worker.join().expect("viewer worker panicked");
        }
        self.shared.slots.lock().unwrap().stats
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.shutdown();
    }
}

// Test barriers run outside the lock. The normal probe uses a no-op callback.
#[derive(Clone, Copy, PartialEq)]
enum Stage {
    BeforeRegister,
    Registered,
    Committed,
    BeforeDelivery,
    #[cfg(feature = "desktop")]
    TextReady,
}

enum Compiled {
    Owned(CompiledDocument),
    #[cfg(feature = "desktop")]
    Prepared(Arc<CompiledDocument>),
    #[cfg(feature = "desktop")]
    Local(Arc<crate::project::PreparedLocalLayout>),
}

impl Compiled {
    fn document(&self) -> &CompiledDocument {
        match self {
            Self::Owned(document) => document,
            #[cfg(feature = "desktop")]
            Self::Prepared(document) => document,
            #[cfg(feature = "desktop")]
            Self::Local(prepared) => &prepared.document,
        }
    }

    fn warnings(&self) -> Arc<[String]> {
        match self {
            Self::Owned(document) => document.warnings.clone().into(),
            #[cfg(feature = "desktop")]
            Self::Prepared(document) => document.warnings.clone().into(),
            #[cfg(feature = "desktop")]
            Self::Local(prepared) => prepared.warnings.clone(),
        }
    }
}

fn run(queue: &Mailbox, mut hook: impl FnMut(Stage)) {
    // Text is accepted only after the first delivered raster.
    let Some(Work::Render(mut job)) = queue.next() else {
        return;
    };
    'document: loop {
        let project = job.key.project.clone();
        let options = Options {
            font_dir: project.font_dir(),
            ..Default::default()
        };
        #[cfg(feature = "desktop")]
        let document: Result<Compiled, String> =
            if let Some(prepared) = project.local_prepared().cloned() {
                Ok(Compiled::Local(prepared))
            } else if let Some(prepared) = project.prepared_document().cloned() {
                Ok(Compiled::Prepared(prepared))
            } else {
                compile(project.path(), &options)
                    .map(Compiled::Owned)
                    .map_err(|e| e.to_string())
            };
        #[cfg(not(feature = "desktop"))]
        let document: Result<Compiled, String> = compile(project.path(), &options)
            .map(Compiled::Owned)
            .map_err(|e| e.to_string());
        // This cache belongs to this worker, open instance, revision and layout.
        #[cfg(feature = "desktop")]
        let mut cache = TextCache::default();
        let warnings: Arc<[String]> = document
            .as_ref()
            .map(Compiled::warnings)
            .unwrap_or_default();
        'page: loop {
            let physical = job.key.physical;
            let prepared = document.as_ref().map_err(Clone::clone).and_then(|doc| {
                if !queue.current(&job.key) {
                    return Err("superseded during compilation".into());
                }
                let scene = doc
                    .document()
                    .import(physical, Default::default())
                    .map_err(|e| e.to_string())?
                    .scene;
                let page = PreparedPage::new(&scene).map_err(|e| e.to_string())?;
                Ok((page, scene.size, doc.document().pages()))
            });
            let mut session = prepared.as_ref().map(|(page, size, count)| {
                (
                    Session::new(page, Default::default(), CACHE_BYTES),
                    *size,
                    *count,
                )
            });
            loop {
                let output = match &mut session {
                    Ok((session, size, pages)) => {
                        draw(queue, &job, session, *size, *pages, &warnings, &mut hook)
                    }
                    Err(error) => Err((*error).clone()),
                };
                hook(Stage::BeforeDelivery);
                queue.finish(&job.key, output);
                let Some(next) = queue.next() else { return };
                #[cfg(feature = "desktop")]
                let next = {
                    let mut work = next;
                    while let Work::Text(key, query) = work {
                        let current =
                            || queue.slots.lock().unwrap().text.latest.as_ref() == Some(&key);
                        let output = document.as_ref().map_err(Clone::clone).and_then(|doc| {
                            if project != key.project || physical != key.physical {
                                return Err("Layout changed".into());
                            }
                            cache.read(doc.document(), physical, query.as_deref(), current)
                        });
                        hook(Stage::TextReady);
                        let mut s = queue.slots.lock().unwrap();
                        if s.text.latest.as_ref() == Some(&key) {
                            s.text.ready = Some(output);
                            drop(s);
                            queue.notify();
                        } else {
                            s.stats.discarded_text += 1;
                            // Never wait for more work while holding the mailbox mutex.
                            drop(s);
                        }
                        let Some(next) = queue.next() else { return };
                        work = next;
                    }
                    work
                };
                match next {
                    Work::Render(next) => job = next,
                    #[cfg(feature = "desktop")]
                    Work::Text(..) => unreachable!(),
                }
                if job.key.project != project {
                    continue 'document;
                }
                if job.key.physical != physical || prepared.is_err() {
                    continue 'page;
                }
            }
        }
    }
}

fn draw(
    queue: &Mailbox,
    job: &Job,
    session: &mut Session<'_>,
    size: (f32, f32),
    pages: usize,
    warnings: &Arc<[String]>,
    hook: &mut impl FnMut(Stage),
) -> Result<Display, String> {
    let key = &job.key;
    let drawing = Instant::now();
    let request = key
        .view
        .request(size, key.max_pixels)
        .map_err(|e| e.to_string())?;
    let ticket = session.next_ticket();
    hook(Stage::BeforeRegister);
    {
        let mut s = queue.slots.lock().unwrap();
        // No cancellation can fall between checking freshness and registration.
        if s.latest.as_ref() != Some(key) {
            ticket.cancel();
            s.stats.cancellations += 1;
            return Err("superseded before registration".into());
        }
        s.ticket = Some(ticket.clone());
    }
    hook(Stage::Registered);
    let frame = session
        .render(&ticket, request)
        .map_err(|e| e.to_string())?;
    let frame = session.commit(&ticket, frame).map_err(|e| e.to_string())?;
    hook(Stage::Committed);
    Ok(Display {
        size,
        marks: [job.input, job.started, drawing, Instant::now()],
        warnings: warnings.clone(),
        pages,
        region: request.region.expect("viewport is clipped"),
        generation: frame.generation().value(),
        raster: frame.into_raster(),
        retained: session.retained_bytes(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chapter;
    use inkfacet_scene::{Error, PageScene, Request};
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    fn lesson() -> Project {
        Project::new(chapter().join("chapter.typ"), Some(chapter()))
    }

    fn view() -> Viewport {
        Viewport::new(1., 2., [100., 100., 228., 228.]).unwrap()
    }

    const PIXELS: u64 = 256 * 256;

    #[test]
    fn polling_never_delivers_an_old_page_or_scale() {
        let mut host = Host::new();
        let p = lesson();
        let old = submit(&mut host, &p, 0);
        wait_until_ready(&host);
        let current = submit(&mut host, &p, 1);
        assert!(host.poll(&old).is_err());
        let mut wrong = current.clone();
        wrong.view = Viewport::new(2., 1., [200., 200., 456., 456.]).unwrap();
        assert!(host.poll(&wrong).is_err());
        wait_until_ready(&host);
        assert_eq!(host.poll(&current).unwrap().unwrap().generation, 1);
        assert!(host.poll(&current).is_err());
    }

    fn submit(host: &mut Host, project: &Project, index: i64) -> Key {
        host.submit(project, index, view(), PIXELS).unwrap()
    }

    // A two-phase barrier outside the queue lock. Timeouts only guard against
    // a broken fixture or test leaving a worker suspended until CI times out.
    struct Gate {
        arrived: mpsc::Receiver<()>,
        resume: mpsc::Sender<()>,
    }

    impl Gate {
        fn wait(&self) {
            self.arrived.recv_timeout(Duration::from_secs(30)).unwrap();
        }
        fn release(self) {
            self.resume.send(()).unwrap();
        }
    }

    fn paused(stage: Stage) -> (Host, Gate) {
        let (report, arrived) = mpsc::channel();
        let (resume, release) = mpsc::channel();
        let mut once = Some(report);
        let host = Host::start(move |at| {
            if at == stage
                && let Some(tx) = once.take()
            {
                tx.send(()).unwrap();
                let _ = release.recv_timeout(Duration::from_secs(30));
            }
        });
        (host, Gate { arrived, resume })
    }

    #[test]
    fn identical_first_requests_on_different_workers_do_not_alias() {
        let project = lesson();
        let mut a = Host::new();
        let mut b = Host::new();
        let foreign = submit(&mut a, &project, 0);
        let local = submit(&mut b, &project, 0);
        assert!(b.receive(&foreign).is_err());
        assert!(b.receive(&local).is_ok());
    }

    #[test]
    fn generation_alone_must_not_accept_a_late_page() {
        for reopen in [false, true] {
            let source = lesson();
            let (mut host, gate) = paused(Stage::Committed);
            let old = submit(&mut host, &source, 0);
            gate.wait();
            let old_generation = host
                .shared
                .slots
                .lock()
                .unwrap()
                .ticket
                .as_ref()
                .unwrap()
                .generation();
            let new = if reopen {
                submit(&mut host, &lesson(), 0)
            } else {
                submit(&mut host, &source, 1)
            };
            gate.release();
            assert!(host.receive(&old).is_err());
            let frame = host.receive(&new).unwrap();
            // A generation-only receiver would accept both committed frames.
            assert_eq!(old_generation.value(), frame.generation);
            let stats = host.shutdown();
            assert_eq!((stats.delivered, stats.discarded), (1, 1));
        }
    }

    #[test]
    fn replacement_before_and_after_registration_only_delivers_latest() {
        for stage in [Stage::BeforeRegister, Stage::Registered] {
            let (mut host, gate) = paused(stage);
            let project = lesson();
            let old = submit(&mut host, &project, 0);
            gate.wait();
            let registered = host.shared.slots.lock().unwrap().ticket.clone();
            for index in [1, 2, 3, 4, 0] {
                submit(&mut host, &project, index);
            }
            let latest = submit(&mut host, &project, 0);
            gate.release();
            assert_eq!(
                registered.as_ref().is_some_and(Ticket::is_cancelled),
                stage == Stage::Registered
            );
            assert!(host.receive(&old).is_err());
            assert_eq!(host.receive(&latest).unwrap().generation, 2);
            let stats = host.shutdown();
            assert_eq!(
                (stats.peak_pending, stats.peak_active, stats.peak_ready),
                (1, 1, 1)
            );
            assert_eq!(
                (
                    stats.replacements,
                    stats.cancellations,
                    stats.discarded,
                    stats.delivered
                ),
                (5, 1, 1, 1)
            );
            println!("replacement: {stats:?}");
        }
    }

    #[test]
    fn stale_errors_and_old_ready_slots_cannot_overwrite_new_input() {
        let (mut host, gate) = paused(Stage::BeforeDelivery);
        let mut project = lesson();
        let error = submit(&mut host, &project, 5);
        gate.wait();
        let first = submit(&mut host, &project, 0);
        gate.release();
        assert!(host.receive(&error).is_err());
        wait_until_ready(&host);
        project.revision += 1;
        let second = submit(&mut host, &project, 0);
        assert!(host.receive(&first).is_err());
        assert_eq!(host.receive(&second).unwrap().generation, 1);
        project.layout += 1;
        let third = submit(&mut host, &project, 0);
        assert_eq!(host.receive(&third).unwrap().generation, 1);
        assert_eq!(host.shutdown().discarded, 2);
    }

    fn wait_until_ready(host: &Host) {
        let shared = &host.shared;
        let s = shared
            .changed
            .wait_while(shared.slots.lock().unwrap(), |s| {
                !s.closed && s.ready.is_none()
            })
            .unwrap();
        assert!(s.ready.is_some());
    }

    #[test]
    fn close_wakes_worker_with_full_result_or_in_flight_work() {
        let project = lesson();
        let mut host = Host::new();
        let key = submit(&mut host, &project, 0);
        wait_until_ready(&host);
        assert_eq!(host.shutdown().discarded, 1);
        assert!(host.receive(&key).is_err());
        assert!(host.submit(&project, 0, view(), PIXELS).is_err());

        let (mut host, gate) = paused(Stage::Registered);
        submit(&mut host, &project, 0);
        gate.wait();
        submit(&mut host, &project, 1);
        host.shared.close();
        gate.release();
        let stats = host.shutdown();
        assert_eq!((stats.cancellations, stats.delivered), (1, 0));
    }

    #[test]
    fn bad_page_and_short_budget_fail_without_poisoning_the_worker() {
        let mut host = Host::new();
        let p = lesson();
        assert!(host.submit(&p, -1, view(), PIXELS).is_err());
        let past = submit(&mut host, &p, 5);
        assert!(
            host.receive(&past)
                .err()
                .unwrap()
                .contains("physical page 6")
        );
        let short = host.submit(&p, 0, view(), PIXELS - 1).unwrap();
        assert!(host.receive(&short).err().unwrap().contains("65536 pixels"));
        let exact = submit(&mut host, &p, 0);
        assert_eq!(host.receive(&exact).unwrap().raster.size(), (256, 256));
    }

    #[test]
    fn foreign_tickets_and_frames_fail_and_pixels_stay_premultiplied() {
        for (background, pixel) in [
            ([255, 0, 0, 128], [128, 0, 0, 128]),
            ([255, 50, 20, 0], [0; 4]),
        ] {
            let page = PreparedPage::new(&PageScene {
                size: (3., 2.),
                background,
                items: vec![],
                fonts: vec![],
                images: vec![],
            })
            .unwrap();
            let mut a = Session::new(&page, Default::default(), 0);
            let mut b = Session::new(&page, Default::default(), 0);
            let ta = a.next_ticket();
            let tb = b.next_ticket();
            assert_eq!(ta.generation(), tb.generation());
            assert!(matches!(
                b.render(&ta, Request::default()),
                Err(Error::Cancelled)
            ));
            let foreign = a.render(&ta, Request::default()).unwrap();
            assert!(matches!(b.commit(&tb, foreign), Err(Error::Cancelled)));
            let local = b.render(&tb, Request::default()).unwrap();
            let raster = b.commit(&tb, local).unwrap().into_raster();
            assert_eq!(raster.size(), (3, 2));
            assert_eq!(raster.pixels(), pixel.repeat(6));
        }
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn late_text_with_same_query_is_never_accepted_and_stale_worker_wakes() {
        let (mut host, gate) = paused(Stage::TextReady);
        let project = lesson();
        let key = submit(&mut host, &project, 0);
        host.receive(&key).unwrap();
        let stale = host.request_text(&project, 0, Some("半径")).unwrap();
        gate.wait();
        let new = host.request_text(&project, 0, Some("半径")).unwrap();
        gate.release();
        assert!(host.poll_text(&stale).is_err());
        let limit = Instant::now() + Duration::from_secs(30);
        let reply = loop {
            if let Some(reply) = host.poll_text(&new).unwrap() {
                break reply;
            }
            assert!(Instant::now() < limit);
            thread::yield_now();
        };
        assert!(!reply.scan.unwrap().hits.is_empty());
        let old = host.request_text(&project, 0, None).unwrap();
        let next = submit(&mut host, &project, 3);
        assert!(host.poll_text(&old).is_err());
        host.receive(&next).unwrap();
        let closed = host.request_text(&project, 3, None).unwrap();
        assert!(host.shutdown().discarded_text >= 1);
        assert!(host.poll_text(&closed).is_err());
    }

    fn compile_direct(p: &Project) -> inkfacet_import_typst::Document {
        compile(
            p.path(),
            &Options {
                font_dir: p.font_dir(),
                ..Default::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn real_windows_match_full_pages_across_tiles_and_at_last_pixels() {
        let chord = Project::new(chapter().join("../chord.typ"), None);
        let mut host = Host::new();
        for (project, pages) in [(lesson(), 5), (chord, 1)] {
            let doc = compile_direct(&project);
            assert_eq!(doc.pages(), pages);
            for physical in 1..=pages {
                let scene = doc.import(physical, Default::default()).unwrap().scene;
                let direct = PreparedPage::new(&scene).unwrap();
                for scale in [1.25, 2.] {
                    let whole = direct
                        .render(Request {
                            scale,
                            ..Default::default()
                        })
                        .unwrap();
                    let (w, h) = whole.size();
                    // Off-grid partitions cover every pixel exactly once.
                    let mut covered = 0;
                    for (x, right) in [(0, 257), (257, w)] {
                        let split = 263.min(h - 1);
                        for (y, bottom) in [(0, split), (split, h)] {
                            let bounds = [x, y, right, bottom].map(f64::from);
                            let window = Viewport::new(f64::from(scale), 1., bounds).unwrap();
                            let key = host
                                .submit(
                                    &project,
                                    physical as i64 - 1,
                                    window,
                                    u64::from(right - x) * u64::from(bottom - y),
                                )
                                .unwrap();
                            let out = host.receive(&key).unwrap();
                            assert_eq!(out.pages, pages);
                            assert_eq!(out.raster.size(), (right - x, bottom - y));
                            assert_eq!(
                                out.region,
                                Region {
                                    x,
                                    y,
                                    width: right - x,
                                    height: bottom - y
                                }
                            );
                            assert!(out.retained <= CACHE_BYTES);
                            let stride = (right - x) as usize * 4;
                            let bytes = out.raster.pixels();
                            assert_eq!(bytes.len(), stride * (bottom - y) as usize);
                            for (row, buf) in bytes.chunks_exact(stride).enumerate() {
                                let start = ((y as usize + row) * w as usize + x as usize) * 4;
                                assert!(
                                    buf == &whole.pixels()[start..start + stride],
                                    "page {physical} scale {scale} row {row} {:?}",
                                    out.region
                                );
                            }
                            covered += bytes.len();
                        }
                    }
                    assert_eq!(covered, whole.pixels().len());
                    println!("page {physical}/{pages} {scale}x {w}x{h} {covered} matching bytes");
                }
            }
        }
        assert_eq!(host.shutdown().delivered, 48);
    }

    // Wall time is diagnostic. Correctness does not depend on a fast machine.
    fn measure(name: &str, mut sample: impl FnMut() -> Raster) -> Raster {
        let start = Instant::now();
        let first = sample();
        let first_ready = start.elapsed();
        let mut times = Vec::with_capacity(100);
        for i in 0..110 {
            let start = Instant::now();
            let raster = sample();
            let elapsed = start.elapsed();
            assert!(raster.pixels() == first.pixels());
            if i >= 10 {
                times.push(elapsed);
            }
        }
        times.sort_unstable();
        println!(
            "{name} first={first_ready:?}, warm n=100 median={:?}, p95={:?}",
            (times[49] + times[50]) / 2,
            times[94]
        );
        first
    }

    #[test]
    fn compare_direct_and_queued() {
        let project = lesson();
        let expected = {
            // Keep initialization outside the steady-state comparison.
            let start = Instant::now();
            let compiled = compile_direct(&project);
            let scene = compiled.import(4, Default::default()).unwrap().scene;
            let page = PreparedPage::new(&scene).unwrap();
            let mut direct = Session::new(&page, Default::default(), CACHE_BYTES);
            let request = view().request(scene.size, PIXELS).unwrap();
            println!("direct preparation {:?}", start.elapsed());
            measure("direct", || {
                let ticket = direct.next_ticket();
                let frame = direct.render(&ticket, request).unwrap();
                direct.commit(&ticket, frame).unwrap().into_raster()
            })
        };
        let mut host = Host::new();
        let actual = measure("queued", || {
            let key = submit(&mut host, &project, 3);
            host.receive(&key).unwrap().raster
        });
        assert!(actual.pixels() == expected.pixels());
        println!("{:?}", host.shutdown());
    }
}
