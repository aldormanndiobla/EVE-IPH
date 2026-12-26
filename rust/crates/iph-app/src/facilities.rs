use eframe::egui::{self, Ui};
use iph_core::{
    db::Named,
    facility::{Facility, FacilityConfig, Purpose, Site},
};

use crate::{app::Session, widgets};

const RIG_SLOTS: usize = 3;

pub struct FacilityTab {
    purpose: Purpose,
    search: String,
    systems: Vec<Named>,
    /// Choices for the purpose, system and structure named by the key.
    choices: Option<(Key, Choices)>,
}

/// Purpose, solar system and, if chosen, structure type.
type Key = (Purpose, i64, Option<i64>);

struct Choices {
    system: String,
    stations: Vec<Named>,
    structures: Vec<Named>,
    rigs: Vec<Named>,
}

impl Default for FacilityTab {
    fn default() -> Self {
        Self { purpose: Purpose::Manufacturing, search: String::new(), systems: Vec::new(), choices: None }
    }
}

fn load_choices(session: &Session, purpose: Purpose, system: i64, structure: Option<i64>) -> iph_core::Result<Choices> {
    let db = &session.db;
    Ok(Choices {
        system: db.system_name(system)?.unwrap_or_default(),
        stations: db.stations_in(system)?,
        structures: db.structures_for(purpose.activity())?,
        rigs: structure.map_or(Ok(Vec::new()), |id| db.rigs_for(purpose.activity(), id))?,
    })
}

impl FacilityTab {
    pub fn show(&mut self, ui: &mut Ui, session: &mut Session) {
        egui::Panel::left("purposes").default_size(200.0).show(ui, |ui| {
            ui.add_space(6.0);
            for purpose in Purpose::ALL {
                ui.selectable_value(&mut self.purpose, purpose, purpose.label());
            }
        });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.edit(ui, session));
        });
    }

    fn edit(&mut self, ui: &mut Ui, session: &mut Session) {
        let purpose = self.purpose;
        ui.heading(purpose.label());
        let Some(mut config) = session.profile.planner.facilities.get(&purpose).cloned() else { return };
        let structure = match config.site {
            Site::Structure { type_id, .. } => Some(type_id),
            Site::Station(_) => None,
        };
        let key = (purpose, config.system_id, structure);
        if self.choices.as_ref().is_none_or(|(k, _)| *k != key) {
            let loaded = load_choices(session, purpose, config.system_id, structure);
            self.choices = session.check(loaded).map(|c| (key, c));
        }
        let Some((_, choices)) = &self.choices else { return };

        ui.horizontal(|ui| {
            ui.label("Solar system");
            ui.strong(&choices.system);
            if ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search to change").desired_width(180.0)).changed() {
                let found = if self.search.trim().is_empty() { Ok(Vec::new()) } else { session.db.search_systems(&self.search, 12) };
                self.systems = session.check(found).unwrap_or_default();
            }
        });
        let mut moved = None;
        ui.horizontal_wrapped(|ui| {
            for system in &self.systems {
                if ui.button(&system.name).clicked() {
                    moved = Some(system.id);
                }
            }
        });

        ui.horizontal(|ui| {
            let mut upwell = structure.is_some();
            ui.radio_value(&mut upwell, false, "Station");
            ui.radio_value(&mut upwell, true, "Upwell structure");
            if upwell != structure.is_some() {
                config.site = match (upwell, choices.structures.first()) {
                    (true, Some(s)) => Site::Structure { type_id: s.id, rigs: Vec::new() },
                    // 0 is no station, so the user is asked to choose one.
                    _ => Site::Station(choices.stations.first().map_or(0, |s| s.id)),
                };
            }
        });
        match &mut config.site {
            Site::Station(id) => {
                let mut chosen = (*id != 0).then_some(*id);
                if choices.stations.is_empty() {
                    ui.colored_label(ui.visuals().warn_fg_color, "This system has no stations.");
                } else if widgets::choose(ui, "Station name", 480.0, &mut chosen, &choices.stations, None) {
                    *id = chosen.unwrap_or(0);
                }
            }
            Site::Structure { type_id, rigs } => {
                let mut chosen = Some(*type_id);
                if widgets::choose(ui, "Structure type", 240.0, &mut chosen, &choices.structures, None)
                    && let Some(id) = chosen
                {
                    // Rigs only fit one size of structure.
                    (*type_id, *rigs) = (id, Vec::new());
                }
                let mut slots: Vec<Option<i64>> = rigs.iter().copied().map(Some).collect();
                slots.resize(RIG_SLOTS, None);
                let mut changed = false;
                for (i, slot) in slots.iter_mut().enumerate() {
                    changed |= widgets::choose(ui, &format!("Rig {}", i + 1), 480.0, slot, &choices.rigs, Some("No rig"));
                }
                if changed {
                    *rigs = slots.into_iter().flatten().collect();
                }
            }
        }

        ui.separator();
        ui.checkbox(&mut config.include_usage, "Include job costs");
        ui.horizontal(|ui| {
            let name = "Faction warfare upgrade level";
            ui.label(name);
            widgets::name(ui.add(egui::DragValue::new(&mut config.fw_level).range(0..=5)), name);
        });
        self.overrides(ui, session, &mut config);

        if let Some(id) = moved {
            self.search.clear();
            self.systems.clear();
            config.system_id = id;
            if let Site::Station(station) = &mut config.site {
                let stations = session.db.stations_in(id);
                *station = session.check(stations).and_then(|s| s.first().map(|s| s.id)).unwrap_or(0);
            }
        }
        session.profile.planner.facilities.insert(purpose, config.clone());

        ui.separator();
        if ui.button("Use this facility for everything it can do").clicked() {
            let planner = &mut session.profile.planner;
            let mut copied = 0;
            for other in Purpose::ALL {
                if Facility::load(&session.db, other, &config, &planner.skills, &planner.settings).is_ok() {
                    // Hand-set multipliers were meant for one purpose only.
                    let config = FacilityConfig { material: None, time: None, cost: None, tax: None, ..config.clone() };
                    if other != purpose {
                        planner.facilities.insert(other, config);
                    }
                    copied += 1;
                }
            }
            session.message = Some(format!("Set for {copied} of {} purposes.", Purpose::ALL.len()));
        }
    }

    /// Calculated tax and multipliers, each of which can be replaced.
    fn overrides(&self, ui: &mut Ui, session: &Session, config: &mut FacilityConfig) {
        let planner = &session.profile.planner;
        let facility = match Facility::load(&session.db, self.purpose, config, &planner.skills, &planner.settings) {
            Ok(facility) => facility,
            Err(e) => {
                ui.colored_label(widgets::bad(ui), e.to_string());
                return;
            }
        };
        ui.label(format!("Cost index: {:.2}%", facility.cost_index * 100.0));
        let reprocessing = self.purpose == Purpose::Reprocessing;
        egui::Grid::new("multipliers").num_columns(3).show(ui, |ui| {
            let mut edit = |name: &str, value: &mut Option<f64>, calculated: f64, percent: bool| {
                ui.label(name);
                let mut manual = value.is_some();
                if ui.checkbox(&mut manual, "Set by hand").changed() {
                    *value = manual.then_some(calculated);
                }
                match value {
                    Some(v) if percent => drop(widgets::percent(ui, name, v, 1.0)),
                    Some(v) => drop(widgets::name(ui.add(egui::DragValue::new(v).range(0.0..=2.0).speed(0.001).max_decimals(4)), name)),
                    None if percent => drop(ui.label(format!("{:.2}%", calculated * 100.0))),
                    None => drop(ui.label(format!("{calculated:.4}"))),
                }
                ui.end_row();
            };
            edit("Facility tax", &mut config.tax, facility.tax, true);
            edit(if reprocessing { "Base yield" } else { "Material multiplier" }, &mut config.material, facility.material, reprocessing);
            if !reprocessing {
                edit("Time multiplier", &mut config.time, facility.time, false);
                edit("Cost multiplier", &mut config.cost, facility.cost, false);
            }
        });
        if matches!(&config.site, Site::Structure { rigs, .. } if !rigs.is_empty()) {
            ui.weak("Rig bonuses depend on the item, so they are added when a blueprint is calculated.");
        }
    }
}
