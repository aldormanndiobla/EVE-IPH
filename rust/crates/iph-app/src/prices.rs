use eframe::egui::{self, Ui};
use iph_core::{db::PriceRow, format, market::PriceKind};

use crate::{
    app::Session,
    widgets::{self, ROW, isk},
    worker::Worker,
};

const HUBS: [(i64, &str); 5] = [(30000142, "Jita"), (30002187, "Amarr"), (30002659, "Dodixie"), (30002510, "Rens"), (30002053, "Hek")];

#[derive(Default)]
pub struct PriceTab {
    search: String,
    found: Vec<PriceRow>,
    coverage: (i64, i64, i64),
    searched: Option<(String, u64)>,
}

impl PriceTab {
    pub fn show(&mut self, ui: &mut Ui, session: &mut Session) {
        let search = (self.search.clone(), session.revision);
        if self.searched.as_ref() != Some(&search) {
            let found = session.db.search_prices(&search.0, 500);
            self.found = session.check(found).unwrap_or_default();
            let coverage = session.db.price_coverage();
            self.coverage = session.check(coverage).unwrap_or_default();
            self.searched = Some(search);
        }
        egui::CentralPanel::default().show(ui, |ui| {
            let (market, adjusted, indices) = self.coverage;
            if market == 0 || adjusted == 0 || indices == 0 {
                ui.colored_label(ui.visuals().warn_fg_color, "Costs will be wrong until you update prices.");
            }
            ui.horizontal(|ui| {
                let profile = &mut session.profile;
                let hub = HUBS.iter().find(|h| h.0 == profile.price_location).map_or("Unknown", |h| h.1);
                let combo = egui::ComboBox::from_id_salt("hub").selected_text(hub).show_ui(ui, |ui| {
                    for (id, name) in HUBS {
                        ui.selectable_value(&mut profile.price_location, id, name);
                    }
                });
                widgets::name(combo.response, "Market");
                let combo = egui::ComboBox::from_id_salt("kind").selected_text(profile.price_kind.label()).show_ui(ui, |ui| {
                    for kind in PriceKind::ALL {
                        ui.selectable_value(&mut profile.price_kind, kind, kind.label());
                    }
                });
                widgets::name(combo.response, "Price to use");
                if ui.add_enabled(session.worker.is_none(), egui::Button::new("Update prices")).clicked() {
                    let items = session.db.market_items();
                    if let Some(items) = session.check(items) {
                        session.worker =
                            Some(Worker::prices(ui.ctx().clone(), items, session.profile.price_kind, session.profile.price_location));
                    }
                }
                ui.weak("Prices you typed in are replaced by an update.");
            });
            ui.label(format!(
                "{} items have a market price, {} have an adjusted price, and {} cost indices are known.",
                format::integer(market),
                format::integer(adjusted),
                format::integer(indices)
            ));
            ui.separator();
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search items").desired_width(320.0));
            let columns = [
                ("Item", 0.0, false),
                ("Group", 240.0, false),
                ("Price", 170.0, false),
                ("Adjusted price", 150.0, true),
                ("Source", 130.0, false),
            ];
            let mut edited = None;
            widgets::table(ui, "prices", &columns, |body| {
                body.rows(ROW, self.found.len(), |mut row| {
                    let item = &mut self.found[row.index()];
                    row.col(|ui| drop(ui.label(&item.name)));
                    row.col(|ui| drop(ui.label(&item.group)));
                    row.col(|ui| {
                        let speed = (item.price * 0.002).max(0.01);
                        let value = egui::DragValue::new(&mut item.price).range(0.0..=1e15).speed(speed).max_decimals(2);
                        let response =
                            ui.add(value.custom_formatter(|n, _| format::isk(n)).custom_parser(|s| s.replace(',', "").trim().parse().ok()));
                        let response = widgets::name(response, &format!("Price of {}", item.name));
                        if response.drag_stopped() || (response.changed() && !response.dragged()) {
                            edited = Some((item.type_id, item.price));
                        }
                    });
                    isk(&mut row, item.adjusted_price);
                    row.col(|ui| drop(ui.label(&item.price_type)));
                });
            });
            if let Some((id, price)) = edited {
                let result = session.db.set_price(id, price);
                session.check(result);
                session.revision += 1;
            }
        });
    }
}
