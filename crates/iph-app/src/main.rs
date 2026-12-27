//! EVE Isk per Hour: works out what building things in EVE Online costs.

mod app;
mod blueprints;
mod character;
mod datacores;
mod facilities;
mod manufacturing;
mod mining;
mod prices;
mod profile;
mod reprocess;
mod shopping;
#[cfg(test)]
mod tests;
mod widgets;
mod worker;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1280.0, 820.0]).with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native("eve-iph", options, Box::new(|cc| Ok(Box::new(app::App::new(cc.egui_ctx.clone(), profile::Paths::find()?)))))
}
