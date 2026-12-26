use eframe::egui::{self, Ui};
use iph_core::{db::PriceRow, facility::Purpose, fees::BrokerFee, format, reprocessing::reprocess};

use crate::{
    app::Session,
    blueprints::broker,
    widgets::{self, ROW, figure, isk, number},
};

pub struct ReprocessTab {
    search: String,
    found: Vec<PriceRow>,
    searched: Option<(String, u64)>,
    item: Option<PriceRow>,
    quantity: i64,
    tax: bool,
    fee: BrokerFee,
}

impl Default for ReprocessTab {
    fn default() -> Self {
        Self { search: String::new(), found: Vec::new(), searched: None, item: None, quantity: 1000, tax: true, fee: BrokerFee::None }
    }
}

impl ReprocessTab {
    pub fn show(&mut self, ui: &mut Ui, session: &mut Session) {
        egui::Panel::left("reprocess items").default_size(290.0).show(ui, |ui| {
            ui.add_space(6.0);
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search ores and items").desired_width(f32::INFINITY));
            let search = (self.search.clone(), session.revision);
            if self.searched.as_ref() != Some(&search) {
                let found = session.db.search_prices(&search.0, 200);
                self.found = session.check(found).unwrap_or_default();
                // Pick up a new price for the item being shown.
                if let Some(item) = &mut self.item
                    && let Ok(price) = session.db.price(item.type_id)
                {
                    item.price = price;
                }
                self.searched = Some(search);
            }
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW, self.found.len(), |ui, rows| {
                for item in &self.found[rows] {
                    let selected = self.item.as_ref().is_some_and(|i| i.type_id == item.type_id);
                    if widgets::item(ui, selected, &item.name).on_hover_text(&item.group).clicked() {
                        self.item = Some(item.clone());
                    }
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| self.result(ui, session));
    }

    fn result(&mut self, ui: &mut Ui, session: &Session) {
        let Some(item) = &self.item else {
            ui.centered_and_justified(|ui| ui.weak("Choose an ore or item from the list."));
            return;
        };
        ui.heading(&item.name);
        ui.horizontal(|ui| {
            widgets::count(ui, "Quantity", &mut self.quantity, 1_000_000_000_000);
            ui.checkbox(&mut self.tax, "Sales tax");
            broker(ui, &mut self.fee);
        });
        let planner = &session.profile.planner;
        let result = planner.facility(&session.db, Purpose::Reprocessing).and_then(|plant| {
            let result =
                reprocess(&session.db, &plant, &planner.skills, &planner.settings, item.type_id, self.quantity, self.tax, self.fee)?;
            Ok((plant, result))
        });
        let (plant, result) = match result {
            Ok(result) => result,
            Err(e) => {
                ui.colored_label(widgets::bad(ui), e.to_string());
                return;
            }
        };
        ui.separator();
        ui.label(&plant.name);
        egui::Grid::new("reprocessed").num_columns(2).show(ui, |ui| {
            figure(ui, "Yield", format!("{:.2}%", result.rate * 100.0));
            figure(ui, "Facility tax", format::isk(result.facility_tax));
            figure(ui, "Value of materials", format::isk(result.materials.total_cost()));
            figure(ui, "After tax and fees", format::isk(result.net_value));
            figure(ui, "Value if sold as is", format::isk(item.price * self.quantity as f64));
            figure(ui, "Units left over", format::integer(result.leftover));
        });
        ui.separator();
        if result.materials.is_empty() {
            ui.weak("This gives no materials. The item may not be reprocessable, or there may be too few units for a batch.");
            return;
        }
        let rows = result.materials.sorted_by_cost();
        let columns = [("Material", 0.0, false), ("Quantity", 120.0, true), ("Cost each", 130.0, true), ("Total", 160.0, true)];
        widgets::table(ui, "reprocessed materials", &columns, |body| {
            body.rows(ROW, rows.len(), |mut row| {
                let m = rows[row.index()];
                row.col(|ui| drop(ui.label(&m.name)));
                number(&mut row, m.quantity);
                isk(&mut row, m.price);
                isk(&mut row, m.total_cost());
            });
        });
    }
}
