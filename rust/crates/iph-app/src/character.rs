use eframe::egui::{self, DragValue, Ui};

use crate::{app::Session, widgets};

pub fn show(ui: &mut Ui, session: &mut Session) {
    egui::Panel::right("settings").default_size(430.0).show(ui, |ui| {
        ui.add_space(6.0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| settings(ui, session));
    });
    egui::CentralPanel::default().show(ui, |ui| skills(ui, session));
}

fn skills(ui: &mut Ui, session: &mut Session) {
    ui.horizontal(|ui| {
        ui.heading("Skills");
        ui.label("Set all to");
        for level in 0..=5 {
            if ui.button(level.to_string()).clicked() {
                let result = session.profile.planner.set_all_skills(&session.db, level);
                session.check(result);
            }
        }
    });
    let groups = session.profile.planner.skills_by_group(&session.db);
    let Some(groups) = session.check(groups) else { return };
    let skills = &mut session.profile.planner.skills;
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for (group, list) in groups {
            egui::CollapsingHeader::new(&group).default_open(true).show(ui, |ui| {
                egui::Grid::new(&group).num_columns(7).striped(true).min_col_width(18.0).show(ui, |ui| {
                    for skill in list {
                        let current = skills.level(skill.id);
                        ui.label(&skill.name);
                        for level in 0..=5u8 {
                            if ui.selectable_label(current == i64::from(level), level.to_string()).clicked() {
                                skills.set(skill.id, level);
                            }
                        }
                        ui.end_row();
                    }
                });
            });
        }
    });
}

fn settings(ui: &mut Ui, session: &mut Session) {
    let s = &mut session.profile.planner.settings;
    ui.heading("Settings");
    ui.checkbox(&mut s.alpha_account, "Alpha account");
    ui.checkbox(&mut s.pirate_faction_member, "Member of a pirate faction militia");
    ui.checkbox(&mut s.always_buy_fuel_blocks, "Always buy fuel blocks");
    ui.checkbox(&mut s.always_buy_rams, "Always buy R.A.M.s");
    ui.checkbox(&mut s.suggest_build_unowned, "Suggest building with blueprints I don't own");
    ui.checkbox(&mut s.ignore_bpc_invention_cost, "Leave invention costs out of components");
    ui.separator();
    egui::Grid::new("rates").num_columns(2).show(ui, |ui| {
        for (name, value) in [
            ("Sales tax before skills", &mut s.base_sales_tax),
            ("Broker fee before skills", &mut s.base_broker_fee),
            ("SCC broker surcharge", &mut s.scc_broker_surcharge),
            ("SCC industry surcharge", &mut s.scc_industry_surcharge),
            ("Alpha industry tax", &mut s.alpha_tax),
            ("Structure tax", &mut s.structure_tax),
            ("Station tax", &mut s.station_tax),
            ("Manufacturing implant", &mut s.manufacturing_implant),
            ("Copying implant", &mut s.copy_implant),
            ("Reprocessing implant", &mut s.refining_implant),
        ] {
            ui.label(name);
            widgets::percent(ui, name, value, 1.0);
            ui.end_row();
        }
        for (name, value) in [
            ("Broker faction standing", &mut s.broker_faction_standing),
            ("Broker corporation standing", &mut s.broker_corp_standing),
            ("Reprocessing standing", &mut s.reprocessing_standing),
        ] {
            ui.label(name);
            widgets::name(ui.add(DragValue::new(value).range(-10.0..=10.0).speed(0.05).max_decimals(2)), name);
            ui.end_row();
        }
        ui.label("Default ME for blueprints I don't own");
        widgets::name(ui.add(DragValue::new(&mut s.default_me).range(0..=10)), "Default ME");
        ui.end_row();
        ui.label("Default TE for blueprints I don't own");
        widgets::name(ui.add(DragValue::new(&mut s.default_te).range(0..=20)), "Default TE");
        ui.end_row();
    });
}
