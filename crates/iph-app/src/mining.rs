//! Mining: which ore, ice or gas pays best for a ship.

use eframe::egui::{self, DragValue, RichText, Ui};
use iph_core::{
    Planner, format,
    mining::{
        Booster, Choice, Crystal, Harvest, Mining, Module, ORCA, OTHER_SHIP, Options, PORPOISE, RORQUAL, Rig, Row, Sale, Security, Setup,
        Space,
    },
};

use crate::{
    app::Session,
    blueprints::broker,
    widgets::{self, ROW, heading, isk, right, section, toggle, toggles, whole},
};

/// Heading, width and whether it holds numbers.
const COLUMNS: [(&str, f32, bool); 9] = [
    ("Name", 200.0, false),
    ("Sold as", 85.0, false),
    ("Crystal", 80.0, false),
    ("ISK per hour", 125.0, true),
    ("Units per hour", 105.0, true),
    ("Value each", 100.0, true),
    ("Yield", 65.0, true),
    ("Cycle", 65.0, true),
    ("Waste", 95.0, true),
];
const ISK_PER_HOUR: usize = 3;

/// What the ship and booster can be fitted with.
#[derive(Default)]
struct Lists {
    ships: Vec<Choice>,
    lasers: Vec<Choice>,
    upgrades: Vec<Choice>,
    implants: Vec<Choice>,
    drones: Vec<Choice>,
    booster_drones: Vec<Choice>,
    rigs: Vec<Rig>,
    slots: (i64, i64, usize),
    max_drones: i64,
    max_booster_drones: i64,
    crystals: bool,
}

pub struct MiningTab {
    pub result: Mining,
    lists: Lists,
    /// What the result was calculated from.
    used: Option<(Options, Planner, u64)>,
    sort: (usize, bool),
}

impl Default for MiningTab {
    fn default() -> Self {
        Self { result: Mining::default(), lists: Lists::default(), used: None, sort: (ISK_PER_HOUR, true) }
    }
}

impl MiningTab {
    fn update(&mut self, session: &mut Session) {
        let Session { db, profile, .. } = session;
        let (options, planner) = (&mut profile.mining, &profile.planner);
        if self.used.as_ref().is_some_and(|(o, p, r)| o == options && p == planner && *r == session.revision) {
            return;
        }
        let mut calculate = || {
            let skills = &planner.skills;
            options.fit(db, skills)?;
            let (harvest, setup) = (options.harvest, options.setup());
            let count = |ship, drone: Option<i64>| drone.map_or(Ok(0), |d| db.max_drones(ship, d));
            let lists = Lists {
                ships: db.mining_ships(harvest, skills)?,
                lasers: db.mining_modules(harvest, setup.ship, skills)?,
                upgrades: db.mining_upgrades(harvest, skills)?,
                implants: db.mining_implants(harvest, skills)?,
                drones: db.mining_drones(harvest, setup.ship, skills)?,
                booster_drones: db.mining_drones(harvest, options.booster.ship, skills)?,
                rigs: db.mining_rigs(harvest, setup.ship)?,
                slots: db.mining_slots(harvest, setup.ship, skills)?,
                max_drones: count(setup.ship, setup.drone)?,
                max_booster_drones: count(options.booster.ship, options.booster.drone)?,
                crystals: db.takes_crystals(setup.laser)?,
            };
            Ok((lists, options.calculate(db, planner)?))
        };
        let result = calculate();
        // Kept even after a failure, so that it is not retried every frame.
        self.used = Some((options.clone(), planner.clone(), session.revision));
        if let Some((lists, result)) = session.check(result) {
            (self.lists, self.result) = (lists, result);
            self.arrange();
        }
    }

    fn arrange(&mut self) {
        let (column, descending) = self.sort;
        self.result.rows.sort_by(|a, b| {
            let order = match column {
                0 => a.name.cmp(&b.name),
                1 => a.sale.cmp(&b.sale),
                2 => a.crystal.cmp(&b.crystal),
                4 => a.units_per_hour.total_cmp(&b.units_per_hour),
                5 => a.unit_value.total_cmp(&b.unit_value),
                6 => a.refine_rate.unwrap_or(0.0).total_cmp(&b.refine_rate.unwrap_or(0.0)),
                7 => a.cycle.total_cmp(&b.cycle),
                8 => a.waste_chance.total_cmp(&b.waste_chance),
                _ => a.isk_per_hour.total_cmp(&b.isk_per_hour),
            };
            if descending { order.reverse() } else { order }
        });
    }

    pub fn show(&mut self, ui: &mut Ui, session: &mut Session) {
        self.update(session);
        egui::Panel::left("mining options").default_size(265.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.options(ui, &mut session.profile.mining));
        });
        egui::CentralPanel::default().show(ui, |ui| {
            // A choice just made has not been calculated yet.
            self.update(session);
            self.results(ui, &session.profile.mining);
        });
    }

    fn options(&self, ui: &mut Ui, o: &mut Options) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for &harvest in Harvest::ALL {
                ui.selectable_value(&mut o.harvest, harvest, harvest.label());
            }
        });
        section(ui, "Ship", true, |ui| self.ship(ui, o));
        section(ui, "Where", true, |ui| {
            ui.horizontal_wrapped(|ui| Security::ALL.iter().for_each(|&s| toggle(ui, &mut o.security, s, s.label())));
            toggles(ui, &mut o.spaces, Space::ALL, Space::label);
            if o.spaces.contains(&Space::Wormhole) {
                ui.label("Wormhole classes");
                ui.horizontal_wrapped(|ui| (1..=6).for_each(|class| toggle(ui, &mut o.classes, class, &format!("C{class}"))));
            }
            ui.checkbox(&mut o.rich, "Richer kinds").on_hover_text("Such as Concentrated Veldspar.");
            if o.harvest == Harvest::Ore {
                ui.checkbox(&mut o.a0, "Ores of A0 stars");
                ui.checkbox(&mut o.edencom, "EDENCOM system").on_hover_text("Mining is 10% faster in EDENCOM Fortress systems.");
            }
        });
        section(ui, "Selling", true, |ui| {
            ui.horizontal_wrapped(|ui| {
                for &sale in Sale::ALL {
                    if sale != Sale::Refined || o.harvest != Harvest::Gas {
                        toggle(ui, &mut o.sales, sale, sale.label());
                    }
                }
            });
            ui.checkbox(&mut o.tax, "Sales tax");
            broker(ui, &mut o.fee);
        });
        section(ui, "Fleet and hauling", false, |ui| {
            egui::Grid::new("fleet").num_columns(2).show(ui, |ui| whole(ui, "Miners like this", &mut o.miners, 1..=250));
            ui.checkbox(&mut o.hauled, "Someone else hauls");
            if !o.hauled {
                egui::Grid::new("hauling").num_columns(2).show(ui, |ui| {
                    whole(ui, "Round trip (seconds)", &mut o.round_trip, 0..=86_400);
                    let mut own = o.hold.is_none();
                    if ui.checkbox(&mut own, "Fill the ship's hold").changed() {
                        o.hold = (!own).then_some(self.result.hold);
                    }
                    if let Some(hold) = &mut o.hold {
                        widgets::name(ui.add(DragValue::new(hold).range(0.0..=1e7).suffix(" m³")), "Hold");
                    }
                    ui.end_row();
                });
            }
        });
        section(ui, "Booster", false, |ui| {
            ui.checkbox(&mut o.boosted, "Boosted by a fleet mate");
            if o.boosted {
                self.booster(ui, &mut o.booster, o.harvest);
            }
        });
    }

    fn ship(&self, ui: &mut Ui, o: &mut Options) {
        let lists = &self.lists;
        let harvest = o.harvest;
        // The lists belong to the harvest calculated last.
        if self.used.as_ref().is_none_or(|(used, ..)| used.harvest != harvest) {
            return;
        }
        let setup = o.setup_mut();
        let mut ship = setup.ship;
        pick(ui, "Ship", &mut ship, &lists.ships);
        if ship != setup.ship {
            // Fit the new ship out afresh, but keep what suits any ship.
            *setup = Setup { upgrade: setup.upgrade, implant: setup.implant, michi: setup.michi, drone: setup.drone, ..Setup::new(ship) };
        }
        if !lists.lasers.is_empty() {
            pick(ui, "Miner", &mut setup.laser, &lists.lasers);
            number(ui, "Miners fitted", &mut setup.lasers, 1, lists.slots.0);
            if !lists.upgrades.is_empty() && lists.slots.1 > 0 {
                pick_or_none(ui, "Upgrade", "No mining upgrades", &mut setup.upgrade, &lists.upgrades);
                if setup.upgrade.is_some() {
                    number(ui, "Upgrades fitted", &mut setup.upgrades, 1, lists.slots.1);
                }
            }
        }
        if !lists.drones.is_empty() {
            pick_or_none(ui, "Drones", "No mining drones", &mut setup.drone, &lists.drones);
            if setup.drone.is_some() {
                number(ui, "Drones out", &mut setup.drones, 1, lists.max_drones);
            }
        }
        if lists.rigs.len() > 1 {
            for (i, rig) in setup.rigs.iter_mut().enumerate().take(lists.slots.2) {
                pick_rig(ui, &format!("Rig {}", i + 1), rig, &lists.rigs);
            }
        }
        if !lists.lasers.is_empty() {
            pick_or_none(ui, "Implant", "No mining implant", &mut setup.implant, &lists.implants);
            if harvest == Harvest::Ore {
                ui.checkbox(&mut setup.michi, "Michi's Excavation Augmentor");
            }
            ui.horizontal(|ui| {
                let mut on = setup.cycle.is_some();
                let hint = "Use the cycle time the game shows. It replaces every bonus to speed, crystals included.";
                if ui.checkbox(&mut on, "Set cycle time").on_hover_text(hint).changed() {
                    setup.cycle = on.then_some(self.result.cycle.max(1.0));
                }
                if let Some(cycle) = &mut setup.cycle {
                    widgets::name(ui.add(DragValue::new(cycle).range(1.0..=1000.0).max_decimals(1).suffix(" s")), "Cycle time");
                }
            });
        }
        if lists.crystals {
            ui.label("Crystals to compare");
            toggles(ui, &mut o.crystals, Crystal::ALL, Crystal::label);
        }
    }

    fn booster(&self, ui: &mut Ui, b: &mut Booster, harvest: Harvest) {
        let ships = [(PORPOISE, "Porpoise"), (ORCA, "Orca"), (RORQUAL, "Rorqual"), (OTHER_SHIP, "Other ship")];
        let ship = ships.iter().find(|s| s.0 == b.ship).map_or("Unknown", |s| s.1);
        let combo = egui::ComboBox::from_id_salt("booster ship").width(ui.available_width()).selected_text(ship).show_ui(ui, |ui| {
            for (id, name) in ships {
                if ui.selectable_value(&mut b.ship, id, name).changed() {
                    b.drones = i64::MAX;
                }
            }
        });
        widgets::name(combo.response, "Booster ship");
        egui::Grid::new("booster").num_columns(2).show(ui, |ui| {
            module(ui, "Faster cycles", &mut b.cycle);
            module(ui, "Longer range", &mut b.range);
            level(ui, "Mining Director", &mut b.director);
            if b.ship != OTHER_SHIP {
                level(ui, "Ship skill", &mut b.ship_skill);
                module(ui, "Industrial core", &mut b.core);
                if b.core != Module::Off {
                    level(ui, "Reconfiguration", &mut b.reconfiguration);
                }
            }
        });
        ui.checkbox(&mut b.mindlink, "Mining Foreman Mindlink");
        if b.ship != OTHER_SHIP && harvest != Harvest::Gas {
            // Their skills are not the ones on the Skills tab.
            let drones: Vec<_> = self.lists.booster_drones.iter().map(|d| Choice { usable: true, ..d.clone() }).collect();
            pick_or_none(ui, "Booster drones", "No booster drones", &mut b.drone, &drones);
            if b.drone.is_some() {
                number(ui, "Booster drones out", &mut b.drones, 1, self.lists.max_booster_drones);
                egui::Grid::new("booster drones").num_columns(2).show(ui, |ui| level(ui, "Drone skills", &mut b.drone_skill));
                for (i, rig) in b.rigs.iter_mut().enumerate() {
                    pick_rig(ui, &format!("Booster rig {}", i + 1), rig, &[Rig::Empty, Rig::Drone1, Rig::Drone2]);
                }
            }
        }
    }

    fn results(&mut self, ui: &mut Ui, o: &Options) {
        let m = &self.result;
        let warn = ui.visuals().warn_fg_color;
        ui.horizontal_wrapped(|ui| {
            let volume = |v: f64| format!("{} m³", format::integer(v.round() as i64));
            let mut facts = Vec::new();
            if m.laser_yield > 0.0 {
                facts.push(("Miners", format!("{} an hour", volume(m.laser_yield))));
            }
            if m.drone_yield > 0.0 {
                facts.push(("Drones", format!("{} an hour", volume(m.drone_yield))));
            }
            if m.booster_yield > 0.0 {
                facts.push(("Booster's drones", format!("{} an hour", volume(m.booster_yield))));
            }
            if m.laser_yield > 0.0 {
                facts.push(("Cycle", format!("{:.1} s", m.cycle)));
                facts.push(("Range", format!("{:.1} km", m.range / 1000.0)));
            }
            facts.push(("Hold", volume(m.hold)));
            if m.fuel_cost > 0.0 {
                facts.push(("Heavy water", format!("{} an hour", format::isk(m.fuel_cost))));
            }
            for (name, value) in facts {
                ui.weak(name);
                ui.label(value);
                ui.add_space(8.0);
            }
        });
        if !m.missing.is_empty() {
            ui.colored_label(warn, format!("Skills you still need: {}", m.missing.join(", ")));
        }
        ui.separator();
        if m.rows.is_empty() {
            let none = m.laser_yield + m.drone_yield + m.booster_yield <= 0.0;
            let why = if none {
                "This ship has nothing to mine with. Choose some drones."
            } else if o.sales.is_empty() {
                "Choose how to sell under Selling."
            } else {
                "Nothing here matches. Choose more places under Where."
            };
            ui.centered_and_justified(|ui| ui.weak(why));
            return;
        }
        let mut sort = self.sort;
        let rows = &m.rows;
        egui::ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
            let mut table = egui_extras::TableBuilder::new(ui)
                .id_salt("mining")
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .striped(true)
                .auto_shrink([false, false]);
            for (_, width, _) in COLUMNS {
                table = table.column(egui_extras::Column::initial(width).at_least(35.0).clip(true).resizable(true));
            }
            let table = table.header(ROW, |mut header| {
                for (i, (name, _, numeric)) in COLUMNS.into_iter().enumerate() {
                    header.col(|ui| {
                        let sorted = (sort.0 == i).then_some(sort.1);
                        if heading(ui, name, numeric, sorted).clicked() {
                            sort = (i, if sort.0 == i { !sort.1 } else { numeric });
                        }
                    });
                }
            });
            table.body(|body| {
                body.rows(ROW, rows.len(), |mut line| {
                    let row = &rows[line.index()];
                    cells(&mut line, row);
                })
            });
        });
        if sort != self.sort {
            self.sort = sort;
            self.arrange();
        }
    }
}

fn cells(line: &mut egui_extras::TableRow, row: &Row) {
    line.col(|ui| {
        ui.label(&row.name);
        ui.weak(row.note);
    });
    line.col(|ui| drop(ui.label(row.sale.label())));
    line.col(|ui| {
        let name = row.crystal.map_or("–", Crystal::label);
        if row.usable {
            ui.label(name);
        } else {
            ui.colored_label(ui.visuals().warn_fg_color, name).on_hover_text("You lack skills to use this crystal");
        }
    });
    line.col(|ui| right(ui, widgets::profit(ui, row.isk_per_hour)));
    let units = |n: f64| if n < 1000.0 { format!("{n:.1}") } else { format::integer(n.round() as i64) };
    line.col(|ui| {
        let drones = format!("{} of them from drones", units(row.drone_units_per_hour));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(units(row.units_per_hour)).on_hover_text(drones));
    });
    isk(line, row.unit_value);
    line.col(|ui| right(ui, row.refine_rate.map_or("–".into(), |r| format!("{:.1}%", r * 100.0))));
    line.col(|ui| right(ui, format!("{:.1} s", row.cycle)));
    line.col(|ui| {
        right(ui, if row.waste_chance > 0.0 { format!("{:.1}% × {:.0}", row.waste_chance * 100.0, row.waste_volume) } else { "–".into() })
    });
}

fn styled(ui: &Ui, choice: &Choice) -> RichText {
    let text = RichText::new(&choice.name);
    if choice.usable { text } else { text.color(ui.visuals().warn_fg_color) }
}

/// Drop-down in which things you lack the skills for are orange.
fn pick(ui: &mut Ui, title: &str, current: &mut i64, choices: &[Choice]) {
    let chosen = choices.iter().find(|c| c.id == *current).map_or(RichText::new("Choose…"), |c| styled(ui, c));
    let combo =
        egui::ComboBox::from_id_salt(title).width(ui.available_width()).height(480.0).selected_text(chosen).truncate().show_ui(ui, |ui| {
            for choice in choices {
                ui.selectable_value(current, choice.id, styled(ui, choice));
            }
        });
    widgets::name(combo.response, title);
}

fn pick_or_none(ui: &mut Ui, title: &str, none: &str, current: &mut Option<i64>, choices: &[Choice]) {
    let mut all = vec![Choice { id: 0, name: none.into(), usable: true }];
    all.extend_from_slice(choices);
    let mut id = current.unwrap_or(0);
    pick(ui, title, &mut id, &all);
    *current = (id != 0).then_some(id);
}

fn pick_rig(ui: &mut Ui, title: &str, current: &mut Rig, choices: &[Rig]) {
    let combo = egui::ComboBox::from_id_salt(title).width(ui.available_width()).selected_text(current.label()).truncate();
    let combo = combo.show_ui(ui, |ui| choices.iter().for_each(|&rig| drop(ui.selectable_value(current, rig, rig.label()))));
    widgets::name(combo.response, title);
}

fn number(ui: &mut Ui, name: &str, value: &mut i64, min: i64, max: i64) {
    ui.horizontal(|ui| {
        widgets::name(ui.add(DragValue::new(value).range(min..=max.max(min))), name);
        ui.label(name);
        ui.weak(format!("up to {max}"));
    });
}

fn module(ui: &mut Ui, name: &str, value: &mut Module) {
    ui.label(name);
    let combo = egui::ComboBox::from_id_salt(name).selected_text(value.label());
    let combo = combo.show_ui(ui, |ui| Module::ALL.iter().for_each(|&m| drop(ui.selectable_value(value, m, m.label()))));
    widgets::name(combo.response, name);
    ui.end_row();
}

fn level(ui: &mut Ui, name: &str, value: &mut u8) {
    ui.label(name);
    widgets::name(ui.add(DragValue::new(value).range(0..=5)), name);
    ui.end_row();
}
