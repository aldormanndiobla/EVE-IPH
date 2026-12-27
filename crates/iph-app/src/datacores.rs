//! Datacores: which research agents pay best.

use std::collections::{BTreeMap, BTreeSet};

use eframe::egui::{self, DragValue, Ui};
use iph_core::{
    Planner,
    datacores::{Datacores, Lists, LocalPrices, Options, PriceFrom, Row},
    db::Named,
    format,
};

use crate::{
    app::Session,
    blueprints::broker,
    widgets::{self, right, section},
    worker::Worker,
};

/// Heading, width and whether it holds numbers.
const COLUMNS: [(&str, f32, bool); 9] = [
    ("", 22.0, false),
    ("Agent", 170.0, false),
    ("Level", 50.0, true),
    ("Field", 175.0, false),
    ("ISK per hour", 100.0, true),
    ("Cores a day", 85.0, true),
    ("Core price", 90.0, true),
    ("Corporation", 125.0, false),
    ("Station", 320.0, false),
];
const ISK_PER_HOUR: usize = 4;

pub struct DatacoreTab {
    pub result: Datacores,
    lists: Option<Lists>,
    /// Kept until the program closes.
    pub local: LocalPrices,
    /// What the result was calculated from.
    used: Option<(Options, Planner, u64)>,
    sort: (usize, bool),
}

impl Default for DatacoreTab {
    fn default() -> Self {
        Self { result: Datacores::default(), lists: None, local: LocalPrices::new(), used: None, sort: (ISK_PER_HOUR, true) }
    }
}

impl DatacoreTab {
    pub fn add_prices(&mut self, prices: LocalPrices) {
        self.local.extend(prices);
        self.used = None;
    }

    fn update(&mut self, session: &mut Session) {
        if self.lists.is_none() {
            let lists = session.db.research_lists();
            // Empty after a failure, so that it is not retried every frame.
            self.lists = Some(session.check(lists).unwrap_or_default());
        }
        let (options, planner) = (&session.profile.datacores, &session.profile.planner);
        if self.used.as_ref().is_some_and(|(o, p, r)| o == options && p == planner && *r == session.revision) {
            return;
        }
        let result = options.calculate(&session.db, planner, &self.local);
        self.used = Some((options.clone(), planner.clone(), session.revision));
        if let Some(result) = session.check(result) {
            self.result = result;
            self.arrange();
        }
    }

    fn arrange(&mut self) {
        let (column, descending) = self.sort;
        self.result.rows.sort_by(|a, b| {
            let order = match column {
                1 => a.agent.name.cmp(&b.agent.name),
                2 => a.level.cmp(&b.level),
                3 => a.field.name.cmp(&b.field.name),
                5 => a.cores_per_day.total_cmp(&b.cores_per_day),
                6 => a.price.unwrap_or(0.0).total_cmp(&b.price.unwrap_or(0.0)),
                7 => a.corporation.name.cmp(&b.corporation.name),
                8 => a.station.cmp(&b.station),
                _ => a.isk_per_hour.total_cmp(&b.isk_per_hour),
            };
            if descending { order.reverse() } else { order }
        });
    }

    pub fn show(&mut self, ui: &mut Ui, session: &mut Session) {
        self.update(session);
        egui::Panel::left("datacore options").default_size(275.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.options(ui, session));
        });
        egui::CentralPanel::default().show(ui, |ui| {
            // A choice just made has not been calculated yet.
            self.update(session);
            self.results(ui, session);
        });
    }

    fn options(&self, ui: &mut Ui, session: &mut Session) {
        let lists = self.lists.as_ref().expect("filled by update");
        let mut download = false;
        let o = &mut session.profile.datacores;
        ui.add_space(6.0);
        section(ui, "Your agents", true, |ui| self.chosen(ui, o));
        section(ui, "Standings", true, |ui| {
            ui.weak("Enter them before skills. Untick a corporation to hide it.");
            egui::Grid::new("standings").num_columns(2).show(ui, |ui| {
                for faction in &lists.factions {
                    ui.label(&faction.name);
                    standing(ui, &mut o.standings, faction);
                    ui.end_row();
                }
                for corporation in &lists.corporations {
                    shown(ui, &mut o.hidden_corporations, corporation);
                    standing(ui, &mut o.standings, corporation);
                    ui.end_row();
                }
            });
        });
        section(ui, "Selling", true, |ui| {
            let combo =
                egui::ComboBox::from_id_salt("datacore price").width(ui.available_width()).selected_text(o.price.label()).truncate();
            let combo = combo.show_ui(ui, |ui| {
                for &price in PriceFrom::ALL {
                    ui.selectable_value(&mut o.price, price, price.label());
                }
            });
            widgets::name(combo.response, "Datacore price");
            if o.price != PriceFrom::Stored {
                let hint = "For the agents listed. Kept until you close the program.";
                download =
                    ui.add_enabled(session.worker.is_none(), egui::Button::new("Download these prices")).on_hover_text(hint).clicked();
            }
            ui.checkbox(&mut o.tax, "Sales tax");
            broker(ui, &mut o.fee);
        });
        section(ui, "Where", true, |ui| {
            ui.checkbox(&mut o.unusable, "Agents I cannot use yet");
            ui.horizontal(|ui| {
                ui.checkbox(&mut o.high_sec, "High sec");
                ui.checkbox(&mut o.low_sec, "Low and null sec");
            });
            widgets::choose(ui, "Region", ui.available_width(), &mut o.region, &lists.regions, Some("All regions"));
            ui.label("Space held by");
            lists.spaces.iter().for_each(|space| shown(ui, &mut o.hidden_space, space));
        });
        section(ui, "Fields", false, |ui| {
            ui.horizontal(|ui| {
                if ui.small_button("All").clicked() {
                    o.hidden_fields.clear();
                }
                if ui.small_button("None").clicked() {
                    o.hidden_fields.extend(lists.fields.iter().map(|f| f.id));
                }
            });
            lists.fields.iter().for_each(|field| shown(ui, &mut o.hidden_fields, field));
        });
        if download {
            let by_region = o.price == PriceFrom::Region;
            let mut wanted: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
            for row in self.result.rows.iter().chain(&self.result.chosen) {
                wanted.entry(if by_region { row.region.id } else { row.system_id }).or_default().insert(row.datacore_id);
            }
            session.worker = Some(Worker::local_prices(ui.ctx().clone(), wanted));
        }
    }

    fn chosen(&self, ui: &mut Ui, o: &mut Options) {
        let Datacores { chosen, limit, .. } = &self.result;
        if chosen.is_empty() {
            ui.weak(format!("Tick agents in the list to add up their income. You can use {limit} at once."));
            return;
        }
        egui::Grid::new("chosen agents").num_columns(2).show(ui, |ui| {
            ui.weak("Chosen");
            ui.weak("Standing");
            ui.end_row();
            for row in chosen {
                let mut keep = true;
                ui.checkbox(&mut keep, &row.agent.name).on_hover_text(format!("{}\n{}", row.field.name, row.station));
                if !keep {
                    o.chosen.remove(&row.agent.id);
                }
                standing(ui, &mut o.standings, &row.agent);
                ui.end_row();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Together");
            ui.label(widgets::profit(ui, self.result.chosen_per_hour()));
            ui.label("an hour");
        });
        if chosen.len() > *limit {
            ui.colored_label(ui.visuals().warn_fg_color, format!("Your skills allow only {limit} at once."));
        }
        if ui.button("Copy").on_hover_text("Ready to paste into a spreadsheet").clicked() {
            ui.ctx().copy_text(as_text(chosen));
        }
    }

    fn results(&mut self, ui: &mut Ui, session: &mut Session) {
        let o = &mut session.profile.datacores;
        let found = &self.result;
        ui.horizontal_wrapped(|ui| {
            ui.weak("Agents at once");
            ui.label(found.limit.to_string());
            ui.add_space(8.0);
            ui.weak("Best agents together");
            ui.label(format!("{} an hour", format::isk(found.best_per_hour())));
        });
        ui.separator();
        if found.rows.is_empty() {
            let why = if o.unusable {
                "Nothing here matches. Choose more under Where, Fields and Standings."
            } else {
                "No agent will work for you here. Set your science skills on the Skills tab and your standings on the left, \
                 or tick \"Agents I cannot use yet\"."
            };
            ui.centered_and_justified(|ui| ui.weak(why));
            return;
        }
        if o.price != PriceFrom::Stored && found.rows.iter().all(|r| r.price.is_none()) {
            ui.colored_label(ui.visuals().warn_fg_color, "Local prices are not known yet. Download them under Selling.");
        }
        let full = found.chosen.len() >= found.limit;
        let mut sort = self.sort;
        widgets::sortable(ui, "datacores", &COLUMNS, &mut sort, found.rows.len(), |line, i| cells(line, &found.rows[i], o, full));
        if sort != self.sort {
            self.sort = sort;
            self.arrange();
        }
    }
}

fn cells(line: &mut egui_extras::TableRow, row: &Row, o: &mut Options, full: bool) {
    line.col(|ui| {
        let current = o.chosen.get(&row.agent.id).copied();
        let mut on = current == Some(row.field.id);
        // Another field of a chosen agent takes its place.
        let response = ui.add_enabled(on || current.is_some() || !full, egui::Checkbox::without_text(&mut on));
        if widgets::name(response, &format!("Use {} for {}", row.agent.name, row.field.name)).changed() {
            if on {
                o.chosen.insert(row.agent.id, row.field.id);
            } else {
                o.chosen.remove(&row.agent.id);
            }
        }
    });
    line.col(|ui| {
        if let Some(needs) = &row.needs {
            ui.colored_label(ui.visuals().warn_fg_color, &row.agent.name).on_hover_text(needs);
        } else {
            ui.label(&row.agent.name);
        }
        if row.best {
            ui.colored_label(widgets::good(ui), "best");
        }
    });
    line.col(|ui| right(ui, row.level.to_string()));
    line.col(|ui| drop(ui.label(&row.field.name)));
    line.col(|ui| match row.price {
        Some(_) => right(ui, widgets::profit(ui, row.isk_per_hour)),
        None => right(ui, "–"),
    });
    line.col(|ui| right(ui, format!("{:.2}", row.cores_per_day)));
    line.col(|ui| right(ui, row.price.map_or("–".into(), format::isk)));
    line.col(|ui| drop(ui.label(&row.corporation.name)));
    line.col(|ui| {
        let security = format!("{:.1}", row.security);
        if row.security >= 0.45 {
            ui.weak(security)
        } else {
            ui.colored_label(widgets::bad(ui), security)
        };
        ui.label(&row.station).on_hover_text(format!("{}, {}", row.station, row.region.name));
    });
}

/// Checkbox for something listed unless hidden.
fn shown(ui: &mut Ui, hidden: &mut BTreeSet<i64>, thing: &Named) {
    let mut on = !hidden.contains(&thing.id);
    if ui.checkbox(&mut on, &thing.name).changed() {
        if on {
            hidden.remove(&thing.id)
        } else {
            hidden.insert(thing.id)
        };
    }
}

fn standing(ui: &mut Ui, standings: &mut BTreeMap<i64, f64>, with: &Named) {
    let mut value = standings.get(&with.id).copied().unwrap_or(0.0);
    let input = DragValue::new(&mut value).range(-10.0..=10.0).speed(0.05).max_decimals(2);
    if widgets::name(ui.add(input), &format!("Standing with {}", with.name)).changed() {
        standings.insert(with.id, value);
    }
}

fn as_text(rows: &[Row]) -> String {
    let mut text = String::from("Agent\tLevel\tCorporation\tStation\tField\tISK per hour\n");
    for r in rows {
        let line = [&r.agent.name, &r.level.to_string(), &r.corporation.name, &r.station, &r.field.name, &format!("{:.2}", r.isk_per_hour)];
        text += &line.map(String::as_str).join("\t");
        text.push('\n');
    }
    text
}
