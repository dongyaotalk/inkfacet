//! Cooperative cancellation and generation-guarded headless reader sessions.

use super::{Limits, PreparedPage, Raster, Surface, View};
use inkfacet_scene::{Error, Request};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// A cloneable cancellation flag. Cloning and checking are lock-free.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Request cancellation. Existing observers of all clones see this immediately.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    // Each call to Session::next_ticket allocates a fresh flag, even across sessions.
    fn same_request(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Monotonic request generation assigned by a [`Session`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Generation(pub u64);

impl Generation {
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// One request's generation and cancellation token. A ticket is invalidated
/// automatically when the session advances to the next generation.
#[derive(Clone, Debug)]
pub struct Ticket {
    generation: Generation,
    cancel: CancelToken,
}

impl Ticket {
    pub fn generation(&self) -> Generation {
        self.generation
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub fn cancel_token(&self) -> &CancelToken {
        &self.cancel
    }
}

/// Metadata of the last frame committed for the session's active generation.
#[derive(Clone, Copy, Debug)]
pub struct ActiveFrame {
    generation: Generation,
    request: Request,
}

impl ActiveFrame {
    pub fn generation(&self) -> Generation {
        self.generation
    }

    pub fn request(&self) -> Request {
        self.request
    }
}

/// A rendered frame bound to the session request that produced it.
/// It becomes the active result only after [`Session::commit`] accepts it.
pub struct Frame {
    generation: Generation,
    cancel: CancelToken,
    request: Request,
    raster: Raster,
}

impl Frame {
    pub fn generation(&self) -> Generation {
        self.generation
    }

    pub fn request(&self) -> Request {
        self.request
    }

    pub fn raster(&self) -> &Raster {
        &self.raster
    }

    pub fn into_raster(self) -> Raster {
        self.raster
    }
}

/// A headless pan-and-zoom session over one immutable [`PreparedPage`].
///
/// The session owns one bounded [`View`]. Calling [`next_ticket`](Self::next_ticket)
/// cancels the previous generation's token and increments the generation, so a
/// stale [`Ticket`] cannot trim retained cells, render, or commit a frame as
/// the active result.
pub struct Session<'a> {
    page: &'a PreparedPage,
    view: View<'a>,
    generation: Generation,
    cancel: CancelToken,
    active: Option<ActiveFrame>,
}

impl<'a> Session<'a> {
    pub fn new(page: &'a PreparedPage, limits: Limits, capacity: u64) -> Self {
        Self {
            page,
            view: page.view(limits, capacity),
            generation: Generation(0),
            cancel: CancelToken::new(),
            active: None,
        }
    }

    pub fn page(&self) -> &'a PreparedPage {
        self.page
    }

    /// Start a new request generation, cancelling the previous token.
    pub fn next_ticket(&mut self) -> Ticket {
        self.cancel.cancel();
        self.generation = Generation(self.generation.0 + 1);
        self.cancel = CancelToken::new();
        Ticket {
            generation: self.generation,
            cancel: self.cancel.clone(),
        }
    }

    /// Alias for [`next_ticket`](Self::next_ticket).
    pub fn begin(&mut self) -> Ticket {
        self.next_ticket()
    }

    pub fn generation(&self) -> Generation {
        self.generation
    }

    pub fn active(&self) -> Option<ActiveFrame> {
        self.active
    }

    pub fn retained_bytes(&self) -> u64 {
        self.view.retained_bytes()
    }

    pub fn render(&mut self, ticket: &Ticket, request: Request) -> Result<Frame, Error> {
        self.render_observed(ticket, request, |_, _, _| {})
    }

    /// Render through the session's view only when `ticket` is still current
    /// and uncancelled. Stale or foreign tickets fail before touching retained cells.
    pub fn render_observed(
        &mut self,
        ticket: &Ticket,
        request: Request,
        observe: impl FnMut(Surface, u32, u32),
    ) -> Result<Frame, Error> {
        self.ensure_current(ticket)?;
        let raster = self
            .view
            .render_observed_with_cancel(request, &self.cancel, observe)?;
        Ok(Frame {
            generation: self.generation,
            cancel: self.cancel.clone(),
            request,
            raster,
        })
    }

    /// Publish a frame only when both it and the ticket belong to this
    /// session's current, uncancelled request.
    pub fn commit(&mut self, ticket: &Ticket, frame: Frame) -> Result<Frame, Error> {
        self.ensure_current(ticket)?;
        if frame.generation != self.generation || !frame.cancel.same_request(&self.cancel) {
            return Err(Error::Cancelled);
        }
        self.active = Some(ActiveFrame {
            generation: self.generation,
            request: frame.request,
        });
        Ok(frame)
    }

    fn ensure_current(&self, ticket: &Ticket) -> Result<(), Error> {
        if ticket.generation != self.generation
            || !ticket.cancel.same_request(&self.cancel)
            || self.cancel.is_cancelled()
        {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}
