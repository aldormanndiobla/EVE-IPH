use std::path::PathBuf;

use eframe::egui::{self, RichText, Ui};
use iph_core::{Db, Result};

use crate::{
    blueprints::BlueprintTab,
    character,
    datacores::DatacoreTab,
    facilities::FacilityTab,
    manufacturing::ListTab,
    mining::MiningTab,
    prices::PriceTab,
    profile::{Paths, Profile},
    reprocess::ReprocessTab,
    shopping::ShoppingTab,
    worker::{Event, Worker},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Blueprints,
    Manufacturing,
    Shopping,
    Mining,
    Datacores,
    Reprocessing,
    Prices,
    Facilities,
    Character,
}

impl Tab {
    pub const ALL: [(Tab, &'static str); 9] = [
        (Tab::Blueprints, "Blueprints"),
        (Tab::Manufacturing, "Manufacturing list"),
        (Tab::Shopping, "Shopping list"),
        (Tab::Mining, "Mining"),
        (Tab::Datacores, "Datacores"),
        (Tab::Reprocessing, "Reprocessing"),
        (Tab::Prices, "Prices"),
        (Tab::Facilities, "Facilities"),
        (Tab::Character, "Skills and settings"),
    ];
}

/// What every tab works with.
pub struct Session {
    pub db: Db,
    /// For workers, which open their own connections.
    pub database: PathBuf,
    pub profile: Profile,
    /// Goes up whenever stored prices or blueprints change, so that tabs know
    /// their results are out of date.
    pub revision: u64,
    /// Shown until dismissed.
    pub message: Option<String>,
    pub worker: Option<Worker>,
    saved: Profile,
}

impl Session {
    /// Reports a failure and returns the value otherwise.
    pub fn check<T>(&mut self, result: Result<T>) -> Option<T> {
        result.map_err(|e| self.message = Some(format!("Error: {e}"))).ok()
    }
}

pub struct Tabs {
    pub current: Tab,
    pub blueprints: BlueprintTab,
    pub manufacturing: ListTab,
    shopping: ShoppingTab,
    pub mining: MiningTab,
    pub datacores: DatacoreTab,
    reprocess: ReprocessTab,
    prices: PriceTab,
    facilities: FacilityTab,
}

pub enum State {
    /// There is no usable database yet.
    Setup {
        error: Option<String>,
        worker: Option<Worker>,
    },
    Ready(Box<Session>, Box<Tabs>),
}

pub struct App {
    paths: Paths,
    pub state: State,
}

impl App {
    pub fn new(ctx: egui::Context, paths: Paths) -> Self {
        ctx.all_styles_mut(|style| style.spacing.item_spacing = egui::vec2(8.0, 5.0));
        let mut app = Self { paths, state: State::Setup { error: None, worker: None } };
        if app.paths.database.exists() {
            app.open();
        }
        app
    }

    fn open(&mut self) {
        let open = || {
            let db = Db::open(&self.paths.database)?;
            let (profile, message) = Profile::load(&self.paths.profile, &db)?;
            Ok::<_, iph_core::Error>(Session {
                db,
                database: self.paths.database.clone(),
                saved: profile.clone(),
                profile,
                revision: 0,
                message,
                worker: None,
            })
        };
        self.state = match open() {
            Ok(mut session) => {
                let priced = session.db.price_coverage().is_ok_and(|(market, ..)| market > 0);
                let tabs = Tabs {
                    // Nothing can be costed until prices are downloaded.
                    current: if priced { Tab::Blueprints } else { Tab::Prices },
                    blueprints: BlueprintTab::new(&mut session),
                    manufacturing: ListTab::default(),
                    shopping: ShoppingTab::default(),
                    mining: MiningTab::default(),
                    datacores: DatacoreTab::default(),
                    reprocess: ReprocessTab::default(),
                    prices: PriceTab::default(),
                    facilities: FacilityTab::default(),
                };
                State::Ready(Box::new(session), Box::new(tabs))
            }
            Err(e) => State::Setup { error: Some(format!("{} could not be opened: {e}", self.paths.database.display())), worker: None },
        };
    }

    fn save(&mut self) {
        if let State::Ready(session, _) = &mut self.state
            && session.profile != session.saved
        {
            // Not retried every time if it fails; the next change tries again.
            session.saved = session.profile.clone();
            let result = session.profile.save(&self.paths.profile);
            session.check(result);
        }
    }

    fn setup(&mut self, ui: &mut Ui) {
        let State::Setup { error, worker } = &mut self.state else { return };
        let mut open = false;
        if let Some(event) = worker.as_mut().and_then(Worker::poll) {
            *worker = None;
            match event {
                Event::Database(Ok(())) => open = true,
                Event::Database(Err(e)) => *error = Some(e.to_string()),
                _ => *error = Some("The download stopped unexpectedly.".into()),
            }
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(120.0);
                ui.heading("EVE Isk per Hour");
                ui.label("The program needs its database of blueprints, items and solar systems.");
                ui.weak(self.paths.database.display().to_string());
                ui.add_space(12.0);
                if let Some(worker) = worker {
                    ui.spinner();
                    ui.label(&worker.status);
                } else if self.paths.database.exists() {
                    open |= ui.button("Try again").clicked();
                } else if ui.button("Download database (about 80 MB)").clicked() {
                    *error = None;
                    *worker = Some(Worker::database(ui.ctx().clone(), self.paths.database.clone()));
                }
                if let Some(error) = error {
                    ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                }
            });
        });
        if open {
            self.open();
            // This frame drew the setup page, so show the result straight away.
            ui.ctx().request_repaint();
        }
    }
}

fn poll(session: &mut Session, tabs: &mut Tabs) {
    let Some(event) = session.worker.as_mut().and_then(Worker::poll) else { return };
    session.worker = None;
    let result = match event {
        Event::Prices(result) => result,
        Event::Scan(result) => {
            let scan = session.check(result);
            return tabs.manufacturing.finish(scan);
        }
        Event::LocalPrices(prices, result) => {
            // Some may have arrived even if it then failed.
            tabs.datacores.add_prices(prices);
            session.check(result);
            return;
        }
        Event::History(result) => {
            // Some may have been saved even if it then failed.
            tabs.manufacturing.sales_changed();
            if let Some(saved) = session.check(result) {
                session.message = Some(format!("Updated the sales of {} items.", iph_core::format::integer(saved as i64)));
            }
            return;
        }
        _ => {
            session.message = Some("The work stopped unexpectedly.".into());
            return;
        }
    };
    let result = result.and_then(|update| {
        session.db.save_adjusted_prices(&update.adjusted)?;
        session.db.save_cost_indices(&update.indices)?;
        session.db.save_market_prices(&update.market, update.kind, update.location)
    });
    session.revision += 1;
    if let Some(count) = session.check(result) {
        session.message = Some(format!("Updated the prices of {} items.", iph_core::format::integer(count as i64)));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let State::Ready(session, tabs) = &mut self.state else {
            return self.setup(ui);
        };
        poll(session, tabs);
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for (tab, name) in Tab::ALL {
                    ui.selectable_value(&mut tabs.current, tab, RichText::new(name).size(15.0));
                }
                if let Some(worker) = &session.worker {
                    ui.separator();
                    ui.spinner();
                    ui.label(&worker.status);
                    if worker.can_cancel && ui.button("Stop").clicked() {
                        worker.cancel();
                    }
                }
            });
            if let Some(message) = session.message.clone() {
                ui.horizontal(|ui| {
                    if ui.button("Dismiss").clicked() {
                        session.message = None;
                    }
                    ui.label(message);
                });
            }
            ui.add_space(4.0);
        });
        match tabs.current {
            Tab::Blueprints => tabs.blueprints.show(ui, session),
            Tab::Manufacturing => {
                if let Some(request) = tabs.manufacturing.show(ui, session) {
                    tabs.blueprints.open(session, request);
                    tabs.current = Tab::Blueprints;
                }
            }
            Tab::Shopping => tabs.shopping.show(ui, session),
            Tab::Mining => tabs.mining.show(ui, session),
            Tab::Datacores => tabs.datacores.show(ui, session),
            Tab::Reprocessing => tabs.reprocess.show(ui, session),
            Tab::Prices => tabs.prices.show(ui, session),
            Tab::Facilities => tabs.facilities.show(ui, session),
            Tab::Character => character::show(ui, session),
        }
        // Wait for a drag or typing to finish before writing.
        if !ui.input(|i| i.pointer.any_down()) && ui.memory(|m| m.focused().is_none()) {
            self.save();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save();
    }
}
