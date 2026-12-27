//! Downloads, run on a background thread so the window stays responsive.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
    time::{Duration, Instant},
};

use eframe::egui;
use iph_core::{
    Db, Planner, Result,
    datacores::LocalPrices,
    manufacturing::{self, Options, Scan},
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
    Scan(Result<Scan>),
    /// How many sales histories were saved.
    History(Result<usize>),
    /// What arrived, and whether all of it did.
    LocalPrices(LocalPrices, Result<()>),
    /// The thread ended without reporting a result.
    Stopped,
}

/// A download or calculation in progress.
pub struct Worker {
    events: Receiver<Event>,
    cancel: Arc<AtomicBool>,
    /// Whether `cancel` has any effect.
    pub can_cancel: bool,
    pub status: String,
}

/// Dropping a worker, by closing the window say, stops it soon after.
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Worker {
    fn start(ctx: egui::Context, job: impl FnOnce(&(dyn Fn(Event) + Sync), &AtomicBool) + Send + 'static) -> Self {
        let (sender, events) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancelled = cancel.clone();
        std::thread::spawn(move || {
            let send = |event| {
                // Fails only once the window has gone.
                let _ = sender.send(event);
                ctx.request_repaint();
            };
            job(&send, &cancelled);
            drop(sender);
            ctx.request_repaint();
        });
        Self { events, cancel, can_cancel: false, status: "Connecting…".into() }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn scan(ctx: egui::Context, database: PathBuf, planner: Planner, options: Options) -> Self {
        let mut worker = Self::start(ctx, move |send, cancel| {
            let scan = || {
                let jobs = options.jobs(&Db::open(&database)?)?;
                // Leave a core for the window.
                let threads = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).clamp(1, 8));
                let progress = |done| {
                    if done % 50 == 0 {
                        send(Event::Progress(format!("Calculated {done} of {}", jobs.len())));
                    }
                };
                manufacturing::run(&database, &planner, &options, &jobs, threads, cancel, progress)
            };
            send(Event::Scan(scan()));
        });
        (worker.can_cancel, worker.status) = (true, "Listing blueprints…".into());
        worker
    }

    /// Fetches sales histories, saving each as it arrives so that stopping
    /// early keeps what was done.
    pub fn history(ctx: egui::Context, database: PathBuf, region: i64, items: Vec<i64>) -> Self {
        let mut worker = Self::start(ctx, move |send, cancel| {
            let fetch = || {
                let mut db = Db::open(&database)?;
                let agent = market::agent();
                let pace = Duration::from_secs(60) / market::HISTORY_PER_MINUTE;
                let mut saved = 0;
                for &item in &items {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let started = Instant::now();
                    db.save_history(region, item, &market::fetch_history(&agent, region, item)?)?;
                    saved += 1;
                    send(Event::Progress(format!("Sales history: {saved} of {}", items.len())));
                    std::thread::sleep(pace.saturating_sub(started.elapsed()));
                }
                Ok(saved)
            };
            send(Event::History(fetch()));
        });
        worker.can_cancel = true;
        worker
    }

    /// Fetches the best buy orders for items in each region or system.
    pub fn local_prices(ctx: egui::Context, wanted: BTreeMap<i64, BTreeSet<i64>>) -> Self {
        let mut worker = Self::start(ctx, move |send, cancel| {
            let mut prices = LocalPrices::new();
            let mut fetch = || {
                let agent = market::agent();
                for (done, (&location, items)) in wanted.iter().enumerate() {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    send(Event::Progress(format!("Local prices: {done} of {} places", wanted.len())));
                    let items: Vec<_> = items.iter().copied().collect();
                    let stats = market::fetch_market(&agent, location, &items, |_| {})?;
                    prices.extend(stats.iter().map(|(&item, stats)| ((location, item), PriceKind::MaxBuy.pick(stats))));
                }
                Ok(())
            };
            let result = fetch();
            send(Event::LocalPrices(prices, result));
        });
        worker.can_cancel = true;
        worker
    }

    pub fn database(ctx: egui::Context, path: PathBuf) -> Self {
        Self::start(ctx, move |send, _| {
            let progress = |bytes| send(Event::Progress(format!("Downloaded {} MB", bytes / 1_000_000)));
            send(Event::Database(market::download_database(&path, progress)));
        })
    }

    pub fn prices(ctx: egui::Context, items: Vec<i64>, kind: PriceKind, location: i64) -> Self {
        Self::start(ctx, move |send, _| {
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
