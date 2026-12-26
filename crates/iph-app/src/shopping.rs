use eframe::egui::{self, Ui};
use iph_core::{
    Planner, format,
    shopping::{BuyList, ShoppingList, ShoppingPlan},
};

use crate::{
    app::Session,
    widgets::{self, ROW, isk, number},
};

#[derive(Default)]
pub struct ShoppingTab {
    plan: ShoppingPlan,
    planned: Option<(ShoppingList, Planner, u64)>,
}

impl ShoppingTab {
    fn calculate(&mut self, session: &mut Session) {
        let (list, planner) = (&session.profile.shopping, &session.profile.planner);
        if self.planned.as_ref().is_some_and(|(l, p, v)| l == list && p == planner && *v == session.revision) {
            return;
        }
        self.planned = Some((list.clone(), planner.clone(), session.revision));
        let plan = list.plan(&session.db, planner);
        self.plan = session.check(plan).unwrap_or_default();
    }

    pub fn show(&mut self, ui: &mut Ui, session: &mut Session) {
        self.calculate(session);
        egui::Panel::left("builds").default_size(400.0).show(ui, |ui| self.builds(ui, session));
        self.calculate(session);
        egui::CentralPanel::default().show(ui, |ui| self.lines(ui, session));
    }

    fn builds(&mut self, ui: &mut Ui, session: &mut Session) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.heading("Builds");
            if !session.profile.shopping.entries.is_empty() && ui.button("Clear all").clicked() {
                session.profile.shopping = ShoppingList::default();
            }
        });
        let list = &mut session.profile.shopping;
        if list.entries.is_empty() {
            ui.weak("Add builds from the Blueprints tab.");
            return;
        }
        let mut remove = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (i, entry) in list.entries.iter_mut().enumerate() {
                let bp = self.plan.items.get(i);
                ui.strong(bp.map_or("Could not be calculated", |bp| &bp.info.name));
                ui.horizontal(|ui| {
                    widgets::count(ui, "Runs", &mut entry.request.runs, 1_000_000);
                    if entry.request.build_buy {
                        ui.label("Build or buy");
                    } else {
                        ui.selectable_value(&mut entry.buy, BuyList::Raw, "Raw materials");
                        ui.selectable_value(&mut entry.buy, BuyList::Components, "Components");
                    }
                    if ui.button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
                ui.separator();
            }
        });
        if let Some(i) = remove {
            list.entries.remove(i);
        }
    }

    fn lines(&mut self, ui: &mut Ui, session: &mut Session) {
        let plan = &self.plan;
        ui.horizontal(|ui| {
            ui.heading("To buy");
            for (name, text) in [
                ("Copy for multibuy", ShoppingPlan::multibuy as fn(&_) -> _),
                ("Copy as text", ShoppingPlan::text),
                ("Copy as CSV", ShoppingPlan::csv),
            ] {
                if ui.add_enabled(!plan.lines.is_empty(), egui::Button::new(name)).clicked() {
                    ui.ctx().copy_text(text(plan));
                }
            }
        });
        egui::Grid::new("shopping totals").num_columns(6).show(ui, |ui| {
            ui.label("Materials to buy");
            ui.label(format::isk(plan.cost));
            ui.label("Volume");
            ui.label(format!("{} m³", format::isk(plan.volume)));
            ui.end_row();
            ui.label("Job costs");
            ui.label(format::isk(plan.job_costs));
            ui.label("Market value");
            ui.label(format::isk(plan.market_value));
            ui.label("Profit");
            ui.label(widgets::profit(ui, plan.profit));
            ui.end_row();
        });
        let columns = [
            ("Material", 0.0, false),
            ("Needed", 100.0, true),
            ("On hand", 90.0, false),
            ("To buy", 100.0, true),
            ("Cost each", 120.0, true),
            ("Total cost", 140.0, true),
        ];
        let on_hand = &mut session.profile.shopping.on_hand;
        widgets::table(ui, "shopping", &columns, |body| {
            body.rows(ROW, plan.lines.len(), |mut row| {
                let line = &plan.lines[row.index()];
                row.col(|ui| drop(ui.label(&line.material.name).on_hover_text(&line.material.group)));
                number(&mut row, line.material.quantity);
                row.col(|ui| {
                    let mut have = line.on_hand;
                    let input = ui.add(egui::DragValue::new(&mut have).range(0..=i64::MAX / 4));
                    if widgets::name(input, &format!("{} on hand", line.material.name)).changed() {
                        if have == 0 {
                            on_hand.remove(&line.material.type_id)
                        } else {
                            on_hand.insert(line.material.type_id, have)
                        };
                    }
                });
                number(&mut row, line.needed);
                isk(&mut row, line.material.price);
                isk(&mut row, line.cost());
            });
        });
    }
}
