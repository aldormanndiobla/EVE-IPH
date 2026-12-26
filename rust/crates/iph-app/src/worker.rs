//! Downloads, run on a background thread so the window stays responsive.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{Receiver, TryRecvError, channel},
};

use eframe::egui;
use iph_core::{
    Result,
    market::{self, AdjustedPrice, ItemStats, PriceKind, SystemIndices},
};

pub struct PriceUpdate {
    pub adjusted: Vec<AdjustedPrice>,
    pub indices: Vec<SystemIndices>,
    pub market: HashMap<i64, ItemStats>,
    pub kind: PriceKind,
    pub location: i64,
}

pub enum Event {
    Progress(String),
    Database(Result<()>),
    Prices(Result<Box<PriceUpdate>>),
    /// The thread ended without reporting a result.
    Stopped,
}

/// A running download.
pub struct Worker {
    events: Receiver<Event>,
    pub status: String,
}

impl Worker {
    fn start(ctx: egui::Context, job: impl FnOnce(&dyn Fn(Event)) + Send + 'static) -> Self {
        let (sender, events) = channel();
        std::thread::spawn(move || {
            job(&|event| {
                // Fails only once the window has gone.
                let _ = sender.send(event);
                ctx.request_repaint();
            });
            drop(sender);
            ctx.request_repaint();
        });
        Self { events, status: "Connecting…".into() }
    }

    pub fn database(ctx: egui::Context, path: PathBuf) -> Self {
        Self::start(ctx, move |send| {
            let progress = |bytes| send(Event::Progress(format!("Downloaded {} MB", bytes / 1_000_000)));
            send(Event::Database(market::download_database(&path, progress)));
        })
    }

    pub fn prices(ctx: egui::Context, items: Vec<i64>, kind: PriceKind, location: i64) -> Self {
        Self::start(ctx, move |send| {
            let fetch = || {
                let agent = market::agent();
                send(Event::Progress("Downloading adjusted prices…".into()));
                let adjusted = market::fetch_adjusted_prices(&agent)?;
                send(Event::Progress("Downloading cost indices…".into()));
                let indices = market::fetch_cost_indices(&agent)?;
                let progress = |done| send(Event::Progress(format!("Market prices: {done} of {}", items.len())));
                let market = market::fetch_market(&agent, location, &items, progress)?;
                Ok(Box::new(PriceUpdate { adjusted, indices, market, kind, location }))
            };
            send(Event::Prices(fetch()));
        })
    }

    /// The final event once finished; progress only updates `status`.
    pub fn poll(&mut self) -> Option<Event> {
        loop {
            match self.events.try_recv() {
                Ok(Event::Progress(status)) => self.status = status,
                Ok(event) => return Some(event),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => return Some(Event::Stopped),
            }
        }
    }
}
