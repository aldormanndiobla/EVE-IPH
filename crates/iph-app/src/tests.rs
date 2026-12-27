//! Drives the interface without a window.
//!
//! Needs EVE_IPH_TEST_DB, a copy of the program's database. Set
//! EVE_IPH_SCREENSHOTS to a folder to save a picture of every tab as well.

use std::path::PathBuf;

use eframe::egui;
use egui_kittest::{Harness, kittest::Queryable};
use iph_core::{
    BlueprintRequest,
    shopping::{BuyList, Entry},
};

use crate::{
    app::{App, Session, State, Tab, Tabs},
    profile::{Paths, Profile},
};

const RIFTER: i64 = 691;
const WOLF: i64 = 11372;

struct Fixture {
    ui: Harness<'static, App>,
    paths: Paths,
    folder: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn paths(test: &str) -> (Paths, PathBuf) {
    let folder = std::env::temp_dir().join(format!("iph-app-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    (Paths { database: folder.join("eveiph.sqlite"), profile: folder.join("profile.json") }, folder)
}

fn start((paths, folder): (Paths, PathBuf)) -> Fixture {
    let mut builder = Harness::builder().with_size([1280.0, 820.0]);
    if std::env::var_os("EVE_IPH_SCREENSHOTS").is_some() {
        builder = builder.wgpu();
    }
    let app_paths = paths.clone();
    let mut ui = builder.build_eframe(move |cc| App::new(cc.egui_ctx.clone(), app_paths));
    ui.run();
    Fixture { ui, paths, folder }
}

fn open(test: &str) -> Option<Fixture> {
    let Some(source) = std::env::var_os("EVE_IPH_TEST_DB") else {
        eprintln!("skipped: set EVE_IPH_TEST_DB to a copy of the program's database");
        return None;
    };
    let (paths, folder) = paths(test);
    std::fs::copy(source, &paths.database).unwrap();
    Some(start((paths, folder)))
}

impl Fixture {
    fn ready(&mut self) -> (&mut Session, &mut Tabs) {
        match &mut self.ui.state_mut().state {
            State::Ready(session, tabs) => (session, tabs),
            State::Setup { error, .. } => panic!("not ready: {error:?}"),
        }
    }

    fn select(&mut self, id: i64) {
        let (session, tabs) = self.ready();
        tabs.current = Tab::Blueprints;
        tabs.blueprints.select(session, id);
        self.ui.run();
    }

    fn go(&mut self, tab: Tab) {
        self.ready().1.current = tab;
        self.ui.run();
        assert_eq!(self.ready().0.message, None);
    }

    fn click(&mut self, label: &str) {
        self.ui.get_by_label(label).click();
        self.ui.run();
    }

    fn picture(&mut self, name: &str) {
        if let Some(folder) = std::env::var_os("EVE_IPH_SCREENSHOTS") {
            self.ui.render().unwrap().save(PathBuf::from(folder).join(format!("{name}.png"))).unwrap();
        }
    }
}

#[test]
fn asks_for_a_database_first() {
    let mut f = start(paths("setup"));
    f.ui.get_by_label("Download database (about 80 MB)");
    f.picture("setup");
}

#[test]
fn reports_a_file_that_is_not_a_database() {
    let p = paths("corrupt");
    std::fs::write(&p.0.database, "not a database").unwrap();
    let f = start(p);
    f.ui.get_by_label("Try again");
}

#[test]
fn blueprint_options_change_the_result() {
    let Some(mut f) = open("blueprints") else { return };
    f.select(RIFTER);
    let cost = |f: &mut Fixture| f.ready().1.blueprints.result.as_ref().unwrap().raw.cost;
    let before = cost(&mut f);
    f.click("Ignore minerals");
    assert!(cost(&mut f) < before);
    f.click("Ignore minerals");
    f.picture("rifter");
    for label in ["Market value", "Time with components", "Tritanium"] {
        assert!(f.ui.get_by_label(label).rect().right() < 1280.0, "{label} is off-screen");
    }

    f.select(WOLF);
    f.click("Build or buy");
    for view in ["Raw materials", "Leftovers", "Invention", "Skills", "Components"] {
        f.click(view);
        f.picture(&format!("wolf {view}"));
    }
    let jobs = f.ready().1.blueprints.result.as_ref().unwrap().built_items.len();
    f.click(&format!("Jobs to run ({jobs})"));
    f.picture("wolf jobs");
}

#[test]
fn every_tab_draws() {
    let Some(mut f) = open("tabs") else { return };
    for (id, build_buy) in [(RIFTER, false), (WOLF, true)] {
        let request = BlueprintRequest { blueprint_id: id, runs: 10, build_buy, ..Default::default() };
        f.ready().0.profile.shopping.add(Entry { request, buy: BuyList::Raw });
    }
    for (tab, name) in Tab::ALL {
        f.go(tab);
        f.picture(name);
    }
}

#[test]
fn facility_changes_to_a_structure() {
    let Some(mut f) = open("facility") else { return };
    f.go(Tab::Facilities);
    f.click("Upwell structure");
    f.picture("structure");
    f.click("Use this facility for everything it can do");
    assert!(f.ready().0.message.as_ref().unwrap().starts_with("Set for "));
}

#[test]
fn reprocesses_an_item() {
    let Some(mut f) = open("reprocess") else { return };
    f.go(Tab::Reprocessing);
    f.ui.get_by_role(egui::accesskit::Role::TextInput).focus();
    f.ui.run();
    f.ui.get_by_role(egui::accesskit::Role::TextInput).type_text("Compressed Veldspar");
    f.ui.run();
    f.click("Compressed Veldspar");
    f.ui.get_by_label("Tritanium");
    f.picture("veldspar");
}

#[test]
fn settings_survive_a_restart() {
    let Some(mut f) = open("restart") else { return };
    f.select(WOLF);
    f.go(Tab::Character);
    // Rates are stored as fractions but shown as percentages.
    assert_eq!(f.ui.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Sales tax before skills").value().as_deref(), Some("4.50%"));
    let (session, _) = f.ready();
    session.profile.planner.set_all_skills(&session.db, 5).unwrap();
    f.ui.run();
    let saved = f.ready().0.profile.clone();
    let path = f.paths.profile.clone();
    let (loaded, problem) = Profile::load(&path, &f.ready().0.db).unwrap();
    assert_eq!((loaded, problem), (saved, None));
}

#[test]
fn unreadable_settings_are_kept() {
    let Some(mut f) = open("unreadable") else { return };
    std::fs::write(&f.paths.profile, "{ broken").unwrap();
    let path = f.paths.profile.clone();
    let (_, problem) = Profile::load(&path, &f.ready().0.db).unwrap();
    assert!(problem.is_some());
    assert_eq!(std::fs::read_to_string(path.with_extension("unreadable.json")).unwrap(), "{ broken");
}

/// Steps until work finishes; `run` would wait for the spinner to stop.
fn wait(f: &mut Fixture, mut done: impl FnMut(&App) -> bool) {
    for _ in 0..6000 {
        f.ui.step();
        if done(f.ui.state()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the work did not finish in two minutes");
}

fn idle(app: &App) -> bool {
    matches!(&app.state, State::Ready(session, _) if session.worker.is_none())
}

impl Fixture {
    /// Runs the manufacturing list for items matching `text`.
    fn list(&mut self, text: &str) {
        let options = &mut self.ready().0.profile.manufacturing.options;
        options.text = text.into();
        options.runs = 10;
        self.go(Tab::Manufacturing);
        self.ui.get_by_label("Calculate").click();
        self.ui.step();
        wait(self, idle);
        self.ui.run();
    }

    fn names(&mut self) -> Vec<String> {
        let list = &self.ready().1.manufacturing;
        let rows = &list.scan.as_ref().unwrap().rows;
        list.shown.iter().map(|&i| rows[i].listed.item.clone()).collect()
    }
}

#[test]
fn manufacturing_list_sorts_and_limits() {
    let Some(mut f) = open("list") else { return };
    f.list("");
    assert!(f.names().len() > 4000);
    let list = &f.ready().1.manufacturing;
    let scan = list.scan.as_ref().unwrap();
    assert_eq!(scan.failures, []);
    let iph: Vec<f64> = list.shown.iter().map(|&i| scan.rows[i].totals.isk_per_hour).collect();
    assert!(iph.is_sorted_by(|a, b| a >= b), "best ISK per hour first");
    f.picture("list");
    assert!(f.ui.get_by_label("Time").rect().right() < 1280.0, "the default columns fit");

    // Clicking a heading sorts by it, and again reverses it.
    f.click("Item");
    let names = f.names();
    assert!(names.is_sorted_by_key(|n| n.to_lowercase()));
    f.click("Item");
    assert!(f.names().iter().rev().is_sorted_by_key(|n| n.to_lowercase()));

    f.ready().0.profile.manufacturing.limits.profit = Some(1e6);
    f.ui.run();
    let limited = f.names().len();
    assert!(limited > 0 && limited < names.len());
    f.click("Limits (on)");
    f.picture("list limits");
    f.click("Remove all limits");
    assert_eq!(f.names().len(), names.len());
}

#[test]
fn manufacturing_list_opens_and_shops() {
    let Some(mut f) = open("list-open") else { return };
    f.list("wolf");
    let profit = |f: &mut Fixture| f.ready().1.manufacturing.scan.as_ref().unwrap().rows[0].totals.profit;
    let listed = profit(&mut f);
    f.ui.get_all_by_label("Wolf").next().unwrap().click_secondary();
    f.ui.run();
    f.picture("list menu");
    f.click("Add to shopping list");
    assert_eq!(f.ready().0.profile.shopping.entries.len(), 1);
    f.ui.get_all_by_label("Wolf").next().unwrap().click_secondary();
    f.ui.run();
    f.click("Open in Blueprints");
    let (_, tabs) = f.ready();
    assert_eq!(tabs.current, Tab::Blueprints);
    assert_eq!(tabs.blueprints.result.as_ref().unwrap().component.profit, listed);

    // Changing a price makes the list out of date.
    f.ready().0.message = None;
    f.ready().0.revision += 1;
    f.go(Tab::Manufacturing);
    f.ui.get_by_label("Something has changed since. Calculate again to update.");
}

#[test]
fn manufacturing_list_can_be_stopped() {
    let Some(mut f) = open("list-stop") else { return };
    f.go(Tab::Manufacturing);
    f.ui.get_by_label("Calculate").click();
    f.ui.step();
    f.ui.step();
    f.ui.get_by_label("Stop").click();
    f.ui.step();
    wait(&mut f, idle);
    f.ui.run();
    assert!(f.ready().1.manufacturing.scan.as_ref().unwrap().cancelled);
}

#[test]
fn mining_follows_the_ship() {
    let Some(mut f) = open("mining") else { return };
    f.go(Tab::Mining);
    f.ui.get_by_label("Skills you still need: Mining Frigate 1, Mining 1");
    let best = |f: &mut Fixture| f.ready().1.mining.result.rows[0].isk_per_hour;
    let before = best(&mut f);
    assert!(before > 0.0);
    f.picture("mining venture");

    let (session, _) = f.ready();
    session.profile.planner.set_all_skills(&session.db, 5).unwrap();
    f.ui.run();
    assert!(best(&mut f) > before, "better skills mine more");
    f.ui.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Ship").click();
    f.ui.run();
    f.click("Hulk");
    f.ui.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Miner").click();
    f.ui.run();
    f.click("Modulated Strip Miner II");
    f.click("Type A II");
    f.click("Compressed");
    // Make room, since only what is in view can be clicked.
    f.click("Where");
    f.click("Booster");
    f.click("Boosted by a fleet mate");
    let (session, tabs) = f.ready();
    assert_eq!(session.profile.mining.ore.lasers, 2);
    assert!(tabs.mining.result.rows.iter().is_sorted_by(|a, b| a.isk_per_hour >= b.isk_per_hour));
    f.picture("mining hulk");
    for heading in ["Name", "Waste"] {
        assert!(f.ui.get_by_label(heading).rect().right() < 1280.0, "{heading} is off-screen");
    }
    f.click("Name");
    assert!(f.ready().1.mining.result.rows.iter().is_sorted_by_key(|r| &r.name));

    // High sec has no gas, but wormholes do.
    f.ready().0.profile.mining.spaces.insert(iph_core::mining::Space::Wormhole);
    for harvest in ["Ice", "Gas"] {
        f.click(harvest);
        assert_eq!(f.ready().0.message, None);
        assert!(!f.ready().1.mining.result.rows.is_empty());
        f.picture(&format!("mining {harvest}"));
    }
}

#[test]
fn datacores_add_up() {
    let Some(mut f) = open("datacores") else { return };
    f.go(Tab::Datacores);
    assert!(f.ready().1.datacores.result.rows.is_empty(), "no science skills are trained");
    f.click("Agents I cannot use yet");
    assert!(f.ready().1.datacores.result.rows.iter().all(|r| r.needs.is_some() && !r.best));
    f.picture("datacores untrained");
    f.click("Agents I cannot use yet");

    let (session, _) = f.ready();
    session.profile.planner.set_all_skills(&session.db, 5).unwrap();
    for id in [500001, 1000010, 1000019, 1000020] {
        session.profile.datacores.standings.insert(id, 8.0);
    }
    f.ui.run();
    let best: Vec<_> = f.ready().1.datacores.result.rows.iter().filter(|r| r.best).cloned().collect();
    assert_eq!(best.len(), 6);
    for row in &best[..2] {
        f.click(&format!("Use {} for {}", row.agent.name, row.field.name));
    }
    let total = f.ready().1.datacores.result.chosen_per_hour();
    assert!((total - best[0].isk_per_hour - best[1].isk_per_hour).abs() < 0.01);
    f.picture("datacores chosen");
    f.click("Copy");
    f.click("Agent");
    f.click("Level");
    assert!(f.ready().1.datacores.result.rows.iter().is_sorted_by(|a, b| a.level >= b.level));

    // Choosing local prices asks for a download first.
    f.ready().0.profile.datacores.price = iph_core::datacores::PriceFrom::Region;
    f.ui.run();
    f.ui.get_by_label("Local prices are not known yet. Download them under Selling.");
    f.ui.get_by_label("Download these prices");
    assert_eq!(f.ready().0.message, None);
}

/// Uses the network, so run it with `--ignored`.
#[test]
#[ignore = "downloads prices"]
fn local_datacore_prices_download() {
    let Some(mut f) = open("local prices") else { return };
    let (session, _) = f.ready();
    session.profile.planner.set_all_skills(&session.db, 5).unwrap();
    session.profile.datacores.price = iph_core::datacores::PriceFrom::Region;
    // The Forge, where there are always buyers.
    session.profile.datacores.region = Some(10000002);
    f.go(Tab::Datacores);
    f.ui.get_by_label("Download these prices").click();
    f.ui.step();
    f.ui.step();
    assert!(f.ready().0.worker.is_some(), "the download starts");
    for _ in 0..600 {
        if f.ready().0.worker.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        f.ui.step();
    }
    assert!(f.ready().0.worker.is_none(), "still downloading");
    assert_eq!(f.ready().0.message, None);
    f.ui.run();
    assert!(f.ready().1.datacores.result.rows.iter().any(|r| r.price.is_some_and(|p| p > 0.0)));
}

/// Uses the network, so run it with `--ignored`.
#[test]
#[ignore]
fn sales_history_downloads() {
    let Some(mut f) = open("list-sales") else { return };
    f.list("rifter, slasher, wolf, jaguar, thrasher");
    f.ui.get_by_label("Update sales").click();
    f.ui.step();
    wait(&mut f, idle);
    assert!(f.ready().0.message.as_ref().unwrap().starts_with("Updated the sales of"));
    f.ready().0.message = None;
    f.ui.run();
    f.picture("list sales");
    assert!(!f.names().is_empty());
    let list = &f.ready().1.manufacturing;
    assert!(list.sales_known() > 3);
    // It is all current now, so nothing is downloaded again.
    f.click("Update sales");
    assert_eq!(f.ready().0.message.as_deref(), Some("Sales are already up to date."));
}

/// Uses the network, so run it with `--ignored`.
#[test]
#[ignore]
fn first_run_downloads_everything() {
    let mut f = start(paths("download"));
    f.ui.get_by_label("Download database (about 80 MB)").click();
    f.ui.step();
    wait(&mut f, |app| matches!(app.state, State::Ready(..)) || matches!(&app.state, State::Setup { error: Some(_), .. }));
    f.ui.step();
    assert!(f.ready().1.current == Tab::Prices, "a new database has no prices");
    f.ui.get_by_label("Update prices").click();
    f.ui.step();
    wait(&mut f, |app| matches!(&app.state, State::Ready(session, _) if session.message.is_some()));
    let message = f.ready().0.message.clone().unwrap();
    assert!(message.starts_with("Updated the prices"), "{message}");
    f.select(RIFTER);
    let bp = f.ready().1.blueprints.result.as_ref().unwrap();
    assert!(bp.market_value > 0.0 && bp.usage.total() > 0.0);
}
