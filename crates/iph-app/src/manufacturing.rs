//! The manufacturing list: what is worth building, out of everything.

use std::{
    cmp::Ordering,
    collections::{BTreeSet, HashMap},
};

use eframe::egui::{self, Align, DragValue, Layout, RichText, Ui};
use egui_extras::{Column as Width, TableBuilder};
use iph_core::{
    BlueprintRequest, Planner,
    blueprint::ReactionDepth,
    db::Named,
    format, ids,
    manufacturing::{Compare, Decryptors, Kind, Options, Race, Relic, Row, Sales, Scan, Scope, Size, Tech},
    shopping::{BuyList, Entry},
};
use serde::{Deserialize, Serialize};

use crate::{
    app::Session,
    blueprints::{broker, depth_name},
    widgets::{self, ROW, right},
    worker::Worker,
};

const REGIONS: [(i64, &str); 5] = [
    (ids::REGION_THE_FORGE, "The Forge"),
    (10000043, "Domain"),
    (10000032, "Sinq Laison"),
    (10000030, "Heimatar"),
    (10000042, "Metropolis"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Column {
    Item,
    Group,
    Category,
    Tech,
    Owned,
    Inputs,
    Compare,
    Me,
    Te,
    Runs,
    Blueprints,
    Units,
    Cost,
    MarketValue,
    Profit,
    Margin,
    ReturnOnCost,
    IskPerHour,
    SalesRatio,
    SalesRatioIph,
    Trend,
    Sold,
    Orders,
    PerOrder,
    Time,
    JobCosts,
    Taxes,
    BrokerFees,
    InventionCost,
    CopyCost,
    InventionChance,
    Volume,
}

/// What a cell holds: shown as text, sorted by value.
#[derive(Debug, Clone, PartialEq)]
enum Cell {
    Text(String),
    Isk(f64),
    Count(i64),
    Percent(f64),
    Ratio(f64),
    Time(f64),
    Unknown,
}

impl Cell {
    fn text(&self) -> String {
        match self {
            Cell::Text(s) => s.clone(),
            Cell::Isk(n) => format::isk(*n),
            Cell::Count(n) => format::integer(*n),
            Cell::Percent(n) => format!("{:.2}%", n * 100.0),
            Cell::Ratio(n) => format!("{n:.2}"),
            Cell::Time(s) => format::duration(*s),
            Cell::Unknown => "–".into(),
        }
    }

    /// Without the punctuation that spreadsheets misread.
    fn csv(&self) -> String {
        match self {
            Cell::Text(s) if s.contains([',', '"']) => format!("\"{}\"", s.replace('"', "\"\"")),
            Cell::Text(s) => s.clone(),
            Cell::Isk(n) | Cell::Ratio(n) => format!("{n:.2}"),
            Cell::Count(n) => n.to_string(),
            Cell::Percent(n) => format!("{n:.4}"),
            Cell::Time(s) => format!("{s:.0}"),
            Cell::Unknown => String::new(),
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Cell::Isk(n) | Cell::Percent(n) | Cell::Ratio(n) | Cell::Time(n) => Some(*n),
            Cell::Count(n) => Some(*n as f64),
            Cell::Text(_) | Cell::Unknown => None,
        }
    }

    /// Unknown values go last whichever way the list is sorted.
    fn compare(&self, other: &Cell, descending: bool) -> Ordering {
        let order = match (self, other) {
            (Cell::Unknown, Cell::Unknown) => return Ordering::Equal,
            (Cell::Unknown, _) => return Ordering::Greater,
            (_, Cell::Unknown) => return Ordering::Less,
            (Cell::Text(a), Cell::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
            _ => self.number().unwrap_or_default().total_cmp(&other.number().unwrap_or_default()),
        };
        if descending { order.reverse() } else { order }
    }
}

impl Column {
    /// Every column with its heading, width and explanation.
    const ALL: [(Column, &str, f32, &str); 32] = [
        (Column::Item, "Item", 180.0, ""),
        (Column::Group, "Group", 150.0, ""),
        (Column::Category, "Category", 100.0, ""),
        (Column::Tech, "Tech", 60.0, ""),
        (Column::Owned, "Owned", 80.0, "Whether you own the blueprint, or one to invent it from"),
        (Column::Inputs, "Decryptor and relic", 125.0, ""),
        (Column::Compare, "Buying", 95.0, "Which materials are bought"),
        (Column::Me, "ME", 40.0, ""),
        (Column::Te, "TE", 40.0, ""),
        (Column::Runs, "Runs", 60.0, ""),
        (Column::Blueprints, "Blueprints", 80.0, "Blueprints used"),
        (Column::Units, "Units", 70.0, "Units made"),
        (Column::Cost, "Total cost", 130.0, ""),
        (Column::MarketValue, "Market value", 130.0, ""),
        (Column::Profit, "Profit", 125.0, ""),
        (Column::Margin, "Margin", 70.0, "Profit as a share of the market value"),
        (Column::ReturnOnCost, "Return", 80.0, "Profit as a share of the cost"),
        (Column::IskPerHour, "ISK per hour", 115.0, ""),
        (
            Column::SalesRatio,
            "Sales ratio",
            80.0,
            "Units sold a day over units you can make a day. Above 1, the market takes all you can make.",
        ),
        (Column::SalesRatioIph, "Ratio × ISK/h", 125.0, "Sales ratio times ISK per hour"),
        (Column::Trend, "Price trend", 85.0, "How far the average price moved over the period"),
        (Column::Sold, "Units sold", 90.0, "Units sold in the region over the period"),
        (Column::Orders, "Sales", 70.0, "Orders filled in the region over the period"),
        (Column::PerOrder, "Units per sale", 100.0, ""),
        (Column::Time, "Time", 90.0, "Production time, with components if you build them"),
        (Column::JobCosts, "Job costs", 120.0, ""),
        (Column::Taxes, "Sales tax", 110.0, ""),
        (Column::BrokerFees, "Broker fee", 110.0, ""),
        (Column::InventionCost, "Invention cost", 120.0, ""),
        (Column::CopyCost, "Copy cost", 110.0, ""),
        (Column::InventionChance, "Chance", 70.0, "Chance of invention succeeding"),
        (Column::Volume, "Volume (m³)", 110.0, ""),
    ];

    fn is_text(self) -> bool {
        matches!(self, Self::Item | Self::Group | Self::Category | Self::Tech | Self::Owned | Self::Inputs | Self::Compare)
    }

    fn cell(self, row: &Row, sales: Option<&Sales>, per_unit: bool) -> Cell {
        let share = if per_unit { row.units.max(1) as f64 } else { 1.0 };
        let isk = |n: f64| Cell::Isk(n / share);
        let known = |cell: Option<Cell>| cell.unwrap_or(Cell::Unknown);
        let ratio = || sales.and_then(|s| row.sales_ratio(s));
        match self {
            Self::Item => Cell::Text(row.listed.item.clone()),
            Self::Group => Cell::Text(row.listed.group.clone()),
            Self::Category => Cell::Text(row.listed.category.clone()),
            Self::Tech => Cell::Text(row.listed.tech.label().into()),
            Self::Owned => Cell::Text(row.ownership.label().into()),
            Self::Inputs => Cell::Text(row.inputs.clone()),
            Self::Compare => Cell::Text(row.compare.label().into()),
            Self::Me => Cell::Count(row.me),
            Self::Te => Cell::Count(row.te),
            Self::Runs => Cell::Count(row.request.runs),
            Self::Blueprints => Cell::Count(row.num_blueprints),
            Self::Units => Cell::Count(row.units),
            Self::Cost => isk(row.totals.cost),
            Self::MarketValue => isk(row.market_value),
            Self::Profit => isk(row.totals.profit),
            Self::Margin => Cell::Percent(row.totals.margin),
            Self::ReturnOnCost => Cell::Percent(row.return_on_cost()),
            Self::IskPerHour => Cell::Isk(row.totals.isk_per_hour),
            Self::SalesRatio => known(ratio().map(Cell::Ratio)),
            Self::SalesRatioIph => known(ratio().map(|r| Cell::Isk(r * row.totals.isk_per_hour))),
            Self::Trend => known(sales.map(|s| Cell::Percent(s.trend))),
            Self::Sold => known(sales.map(|s| Cell::Count(s.volume))),
            Self::Orders => known(sales.map(|s| Cell::Count(s.orders))),
            Self::PerOrder => known(sales.filter(|s| s.orders > 0).map(|s| Cell::Ratio(s.volume as f64 / s.orders as f64))),
            Self::Time => Cell::Time(row.time / share),
            Self::JobCosts => isk(row.job_costs),
            Self::Taxes => isk(row.taxes),
            Self::BrokerFees => isk(row.broker_fees),
            Self::InventionCost => isk(row.invention_cost),
            Self::CopyCost => isk(row.copy_cost),
            Self::InventionChance => known(row.invention_chance.map(Cell::Percent)),
            Self::Volume => isk(row.volume),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrendFilter {
    #[default]
    Any,
    Rising,
    Falling,
}

/// Limits on results. They apply at once, without calculating again.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub profit: Option<f64>,
    pub margin: Option<f64>,
    pub isk_per_hour: Option<f64>,
    pub min_hours: Option<f64>,
    pub max_hours: Option<f64>,
    pub sold: Option<f64>,
    pub sales_ratio: Option<f64>,
    pub trend: TrendFilter,
    /// Leave out items without sales data.
    pub known_sales: bool,
}

impl Limits {
    fn allow(&self, row: &Row, sales: Option<&Sales>) -> bool {
        let at_least = |limit: Option<f64>, value: f64| limit.is_none_or(|l| value >= l);
        let ratio = sales.and_then(|s| row.sales_ratio(s));
        let trend = sales.map_or(0.0, |s| s.trend);
        at_least(self.profit, row.totals.profit)
            && at_least(self.margin, row.totals.margin)
            && at_least(self.isk_per_hour, row.totals.isk_per_hour)
            && at_least(self.min_hours, row.time / 3600.0)
            && self.max_hours.is_none_or(|max| row.time / 3600.0 <= max)
            && at_least(self.sold, sales.map_or(0.0, |s| s.volume as f64))
            // Items without data are for `known_sales` to decide.
            && ratio.is_none_or(|r| at_least(self.sales_ratio, r))
            && (!self.known_sales || sales.is_some())
            && match self.trend {
                TrendFilter::Any => true,
                TrendFilter::Rising => trend >= 0.0,
                TrendFilter::Falling => trend <= 0.0,
            }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListSettings {
    pub options: Options,
    pub limits: Limits,
    pub columns: BTreeSet<Column>,
    pub sort: Column,
    pub descending: bool,
    pub per_unit: bool,
    pub region: i64,
    pub days: i64,
}

impl Default for ListSettings {
    fn default() -> Self {
        use Column::*;
        Self {
            options: Options::default(),
            limits: Limits::default(),
            columns: [Item, Tech, Inputs, Compare, Profit, Margin, IskPerHour, SalesRatio, Time].into(),
            sort: IskPerHour,
            descending: true,
            per_unit: false,
            region: ids::REGION_THE_FORGE,
            days: 7,
        }
    }
}

#[derive(Default)]
pub struct ListTab {
    pub scan: Option<Scan>,
    /// What the results were calculated from.
    used: Option<(Options, Planner, u64)>,
    pending: Option<(Options, Planner, u64)>,
    sales: HashMap<i64, Sales>,
    sales_for: Option<(i64, i64)>,
    /// Rows to show, in order, and the settings that decided it.
    pub shown: Vec<usize>,
    shown_for: Option<(Limits, Column, bool, bool)>,
    groups: Vec<String>,
    decryptors: Vec<Named>,
}

enum Action {
    Open(usize),
    Shop(usize),
    Favorite(usize),
}

impl ListTab {
    /// Takes the results of a calculation, or `None` if it failed.
    pub fn finish(&mut self, scan: Option<Scan>) {
        let pending = self.pending.take();
        if scan.is_some() {
            (self.scan, self.used) = (scan, pending);
            self.sales_changed();
        }
    }

    /// How many items have sales data.
    #[cfg(test)]
    pub fn sales_known(&self) -> usize {
        self.sales.len()
    }

    pub fn sales_changed(&mut self) {
        self.sales_for = None;
    }

    fn load_lists(&mut self, session: &mut Session) {
        if self.groups.is_empty() {
            let listed = session.db.listed_blueprints();
            let groups: BTreeSet<String> = session.check(listed).unwrap_or_default().into_iter().map(|b| b.group).collect();
            self.groups = groups.into_iter().collect();
            let decryptors = session.db.decryptors();
            let decryptors = session.check(decryptors).unwrap_or_default();
            self.decryptors = std::iter::once(Named { id: 0, name: "No decryptor".into() })
                .chain(decryptors.into_iter().map(|d| Named { id: d.type_id, name: d.name }))
                .collect();
        }
    }

    fn arrange(&mut self, session: &mut Session) {
        let Some(scan) = &self.scan else { return };
        let settings = &session.profile.manufacturing;
        let period = (settings.region, settings.days);
        if self.sales_for != Some(period) {
            let items: BTreeSet<i64> = scan.rows.iter().map(|r| r.listed.item_id).collect();
            let sales = session.db.sales(settings.region, settings.days, items);
            self.sales = session.check(sales).unwrap_or_default();
            self.sales_for = Some(period);
            self.shown_for = None;
        }
        let settings = &session.profile.manufacturing;
        let wanted = (settings.limits.clone(), settings.sort, settings.descending, settings.per_unit);
        if self.shown_for.as_ref() == Some(&wanted) {
            return;
        }
        let sales = |row: &Row| self.sales.get(&row.listed.item_id);
        let mut rows: Vec<(usize, Cell)> = (scan.rows.iter().enumerate())
            .filter(|(_, row)| settings.limits.allow(row, sales(row)))
            .map(|(i, row)| (i, settings.sort.cell(row, sales(row), settings.per_unit)))
            .collect();
        rows.sort_by(|a, b| a.1.compare(&b.1, settings.descending));
        self.shown = rows.into_iter().map(|(i, _)| i).collect();
        self.shown_for = Some(wanted);
    }

    /// Returns a build to open on the Blueprints tab, if one was chosen.
    pub fn show(&mut self, ui: &mut Ui, session: &mut Session) -> Option<BlueprintRequest> {
        self.load_lists(session);
        egui::Panel::left("list options").default_size(245.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.options(ui, &mut session.profile.manufacturing.options));
        });
        let action = egui::CentralPanel::default().show(ui, |ui| self.results(ui, session)).inner?;
        let row = &mut self.scan.as_mut()?.rows[match action {
            Action::Open(i) | Action::Shop(i) | Action::Favorite(i) => i,
        }];
        match action {
            Action::Open(_) => return Some(row.request.clone()),
            Action::Shop(_) => {
                let buy = if row.compare == Compare::Components { BuyList::Components } else { BuyList::Raw };
                session.profile.shopping.add(Entry { request: row.request.clone(), buy });
                session.message = Some(format!("Added {} to the shopping list.", row.listed.item));
            }
            Action::Favorite(_) => {
                let (id, favorite) = (row.listed.blueprint_id, !row.listed.favorite);
                let result = session.db.set_favorite(id, favorite);
                if session.check(result).is_some() {
                    for row in self.scan.iter_mut().flat_map(|s| &mut s.rows).filter(|r| r.listed.blueprint_id == id) {
                        row.listed.favorite = favorite;
                    }
                }
            }
        }
        None
    }

    fn options(&self, ui: &mut Ui, o: &mut Options) {
        ui.add_space(6.0);
        let search = egui::TextEdit::singleline(&mut o.text).hint_text("Items, such as: hulk, skiff").desired_width(f32::INFINITY);
        ui.add(search).on_hover_text("Commas separate items. Put NOT before any to leave out: mining crystal not rig, jaspet");
        let combo = egui::ComboBox::from_id_salt("group").width(ui.available_width()).truncate();
        let combo = combo.selected_text(o.group.as_deref().unwrap_or("All groups")).show_ui(ui, |ui| {
            ui.selectable_value(&mut o.group, None, "All groups");
            for group in &self.groups {
                ui.selectable_value(&mut o.group, Some(group.clone()), group);
            }
        });
        widgets::name(combo.response, "Group");

        section(ui, "Blueprints", true, |ui| {
            for &scope in Scope::ALL {
                ui.radio_value(&mut o.scope, scope, scope.label());
            }
            if o.scope == Scope::Owned {
                ui.checkbox(&mut o.include_inventable, "T2 I can invent from them");
                ui.checkbox(&mut o.include_t3, "All T3");
            }
            ui.checkbox(&mut o.npc_blueprints, "Only those sold by NPCs");
            ui.checkbox(&mut o.only_can_build, "Only those I can build");
            ui.checkbox(&mut o.only_can_invent, "Only those I can invent");
        });
        section(ui, "Tech", true, |ui| toggles(ui, &mut o.tech, Tech::ALL, Tech::label));
        section(ui, "Item types", false, |ui| toggles(ui, &mut o.kinds, Kind::ALL, Kind::label));
        section(ui, "Race", false, |ui| toggles(ui, &mut o.races, Race::ALL, Race::label));
        section(ui, "Size", false, |ui| toggles(ui, &mut o.sizes, Size::ALL, Size::label));
        section(ui, "Production", true, |ui| {
            let compared = |c: Option<Compare>| c.map_or("Components and raw materials", Compare::label);
            let combo = egui::ComboBox::from_id_salt("compare").width(ui.available_width()).selected_text(compared(o.compare));
            let combo = combo.show_ui(ui, |ui| {
                for choice in std::iter::once(None).chain(Compare::ALL.iter().copied().map(Some)) {
                    ui.selectable_value(&mut o.compare, choice, compared(choice));
                }
            });
            widgets::name(combo.response, "Materials to compare");
            let combo = egui::ComboBox::from_id_salt("list depth").width(ui.available_width()).selected_text(depth_name(o.depth));
            let combo = combo.show_ui(ui, |ui| {
                for depth in [ReactionDepth::Advanced, ReactionDepth::Processed, ReactionDepth::Raw] {
                    ui.selectable_value(&mut o.depth, depth, depth_name(depth));
                }
            });
            widgets::name(combo.response, "Moon materials");
            egui::Grid::new("production").num_columns(2).show(ui, |ui| {
                for (name, value, max) in [
                    ("Runs", &mut o.runs, 1_000_000),
                    ("Production lines", &mut o.lines, 1000),
                    ("Lab lines", &mut o.lab_lines, 1000),
                    ("Blueprints", &mut o.num_blueprints, 1000),
                ] {
                    whole(ui, name, value, 1..=max);
                }
                whole(ui, "ME if not owned", &mut o.me, 0..=10);
                whole(ui, "TE if not owned", &mut o.te, 0..=20);
            });
            ui.checkbox(&mut o.auto_blueprints, "Use as many invented copies as needed");
        });
        section(ui, "Invention", false, |ui| self.invention(ui, o));
        section(ui, "Costs", false, |ui| {
            ui.checkbox(&mut o.tax, "Sales tax");
            broker(ui, &mut o.fee);
            ui.checkbox(&mut o.sell_excess, "Sell leftovers");
            ui.checkbox(&mut o.ignore_minerals, "Ignore minerals");
            ui.checkbox(&mut o.ignore_t1_item, "Ignore T1 item");
            ui.checkbox(&mut o.include_blueprint_cost, "Add blueprint prices")
                .on_hover_text("Uses the prices you have set for blueprint copies on the Prices tab.");
        });
    }

    fn invention(&self, ui: &mut Ui, o: &mut Options) {
        ui.checkbox(&mut o.ignore_invention, "Ignore invention costs");
        let each = matches!(o.decryptors, Decryptors::Each(_));
        if ui.radio(each, "Chosen decryptors").clicked() && !each {
            o.decryptors = Decryptors::Each([0].into());
        }
        if let Decryptors::Each(chosen) = &mut o.decryptors {
            ui.indent("decryptors", |ui| {
                for d in &self.decryptors {
                    toggle(ui, chosen, d.id, &d.name);
                }
            });
        }
        ui.radio_value(&mut o.decryptors, Decryptors::BestProfit, "Best decryptor for profit");
        ui.radio_value(&mut o.decryptors, Decryptors::BestIskPerHour, "Best decryptor for ISK per hour");
        ui.horizontal(|ui| {
            ui.label("Decryptors for");
            ui.checkbox(&mut o.decryptors_for_t2, "T2");
            ui.checkbox(&mut o.decryptors_for_t3, "T3");
        });
        ui.label("Relics for T3");
        toggles(ui, &mut o.relics, Relic::ALL, Relic::label);
    }

    fn results(&mut self, ui: &mut Ui, session: &mut Session) -> Option<Action> {
        ui.horizontal_wrapped(|ui| {
            let idle = session.worker.is_none();
            if ui.add_enabled(idle, egui::Button::new(RichText::new("Calculate").strong())).clicked() {
                let (options, planner) = (session.profile.manufacturing.options.clone(), session.profile.planner.clone());
                self.pending = Some((options.clone(), planner.clone(), session.revision));
                session.worker = Some(Worker::scan(ui.ctx().clone(), session.database.clone(), planner, options));
            }
            self.history(ui, session, idle);
            columns_menu(ui, &mut session.profile.manufacturing.columns);
            ui.checkbox(&mut session.profile.manufacturing.per_unit, "Per unit").on_hover_text("Show costs and times for one unit.");
            limits(ui, &mut session.profile.manufacturing.limits);
            if ui.add_enabled(!self.shown.is_empty(), egui::Button::new("Copy as CSV")).clicked() {
                ui.ctx().copy_text(self.csv(&session.profile.manufacturing));
            }
        });
        self.arrange(session);
        let Some(scan) = &self.scan else {
            ui.centered_and_justified(|ui| ui.weak("Choose what to compare, then press Calculate."));
            return None;
        };
        ui.horizontal(|ui| {
            let (shown, all) = (self.shown.len() as i64, scan.rows.len() as i64);
            ui.label(if shown == all {
                format!("{} results", format::integer(all))
            } else {
                format!("{} of {} results are within your limits", format::integer(shown), format::integer(all))
            });
            let warn = ui.visuals().warn_fg_color;
            if scan.cancelled {
                ui.colored_label(warn, "Stopped early, so some items are missing.");
            }
            if !scan.failures.is_empty() {
                let list: Vec<_> = scan.failures.iter().take(20).map(|(item, why)| format!("{item}: {why}")).collect();
                ui.colored_label(warn, format!("{} could not be calculated", scan.failures.len())).on_hover_text(list.join("\n"));
            }
            let settings = &session.profile.manufacturing;
            let current =
                self.used.as_ref().is_some_and(|(o, p, r)| (o, p, *r) == (&settings.options, &session.profile.planner, session.revision));
            if !current {
                ui.colored_label(warn, "Something has changed since. Calculate again to update.");
            }
        });
        self.table(ui, &mut session.profile.manufacturing)
    }

    fn history(&mut self, ui: &mut Ui, session: &mut Session, idle: bool) {
        let settings = &mut session.profile.manufacturing;
        let region = REGIONS.iter().find(|r| r.0 == settings.region).map_or("Unknown", |r| r.1);
        let button = ui
            .add_enabled(idle && !self.shown.is_empty(), egui::Button::new("Update sales"))
            .on_hover_text("Downloads what each item shown has sold. EVE allows about 300 items a minute, so narrow the list first.");
        if button.clicked()
            && let Some(scan) = &self.scan
        {
            // In list order, so the best are done first if it is stopped.
            let mut seen = BTreeSet::new();
            let items: Vec<i64> = self.shown.iter().map(|&i| scan.rows[i].listed.item_id).filter(|id| seen.insert(*id)).collect();
            let region = settings.region;
            let due = session.db.history_due(region, items);
            match session.check(due) {
                Some(due) if due.is_empty() => session.message = Some("Sales are already up to date.".into()),
                Some(due) => session.worker = Some(Worker::history(ui.ctx().clone(), session.database.clone(), region, due)),
                None => {}
            }
        }
        let settings = &mut session.profile.manufacturing;
        let combo = egui::ComboBox::from_id_salt("region").width(95.0).selected_text(region).show_ui(ui, |ui| {
            for (id, name) in REGIONS {
                ui.selectable_value(&mut settings.region, id, name);
            }
        });
        widgets::name(combo.response, "Sales region");
        widgets::name(ui.add(DragValue::new(&mut settings.days).range(2..=365).suffix(" days")), "Days of sales");
    }

    fn csv(&self, settings: &ListSettings) -> String {
        let Some(scan) = &self.scan else { return String::new() };
        let columns: Vec<_> = Column::ALL.iter().filter(|c| settings.columns.contains(&c.0)).collect();
        let line = |cells: Vec<String>| cells.join(",") + "\n";
        let mut out = line(columns.iter().map(|c| c.1.to_owned()).collect());
        for &i in &self.shown {
            let row = &scan.rows[i];
            let sales = self.sales.get(&row.listed.item_id);
            out += &line(columns.iter().map(|c| c.0.cell(row, sales, settings.per_unit).csv()).collect());
        }
        out
    }

    fn table(&self, ui: &mut Ui, settings: &mut ListSettings) -> Option<Action> {
        let scan = self.scan.as_ref()?;
        let columns: Vec<_> = Column::ALL.iter().filter(|c| settings.columns.contains(&c.0)).collect();
        let mut action = None;
        egui::ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
            let mut table = TableBuilder::new(ui)
                .id_salt("manufacturing")
                .striped(true)
                .sense(egui::Sense::click())
                .auto_shrink([false, false])
                .cell_layout(Layout::left_to_right(Align::Center));
            for (_, _, width, _) in &columns {
                table = table.column(Width::initial(*width).at_least(35.0).clip(true).resizable(true));
            }
            let table = table.header(ROW, |mut header| {
                for (column, name, _, about) in &columns {
                    header.col(|ui| {
                        let heading = egui::Button::new(RichText::new(*name).strong()).frame(false);
                        let layout =
                            if column.is_text() { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) };
                        let mut response = ui
                            .with_layout(layout, |ui| {
                                let response = ui.add(heading);
                                if settings.sort == *column {
                                    sort_mark(ui, settings.descending);
                                }
                                response
                            })
                            .inner;
                        if !about.is_empty() {
                            response = response.on_hover_text(*about);
                        }
                        if response.clicked() {
                            // Names read best from A, and numbers from the largest.
                            settings.descending = if settings.sort == *column { !settings.descending } else { !column.is_text() };
                            settings.sort = *column;
                        }
                    });
                }
            });
            table.body(|body| {
                body.rows(ROW, self.shown.len(), |mut line| {
                    let index = self.shown[line.index()];
                    let row = &scan.rows[index];
                    let sales = self.sales.get(&row.listed.item_id);
                    for (column, ..) in &columns {
                        line.col(|ui| cell(ui, *column, row, column.cell(row, sales, settings.per_unit)));
                    }
                    let response = line.response();
                    if response.double_clicked() {
                        action = Some(Action::Open(index));
                    }
                    response.context_menu(|ui| {
                        if ui.button("Open in Blueprints").clicked() {
                            action = Some(Action::Open(index));
                        }
                        if ui.button("Add to shopping list").clicked() {
                            action = Some(Action::Shop(index));
                        }
                        if ui.button(if row.listed.favorite { "Remove from favourites" } else { "Add to favourites" }).clicked() {
                            action = Some(Action::Favorite(index));
                        }
                        if ui.button("Copy name").clicked() {
                            ui.ctx().copy_text(row.listed.item.clone());
                        }
                    });
                });
            });
        });
        action
    }
}

fn cell(ui: &mut Ui, column: Column, row: &Row, cell: Cell) {
    let text = RichText::new(cell.text());
    let label = |text| egui::Label::new(text).selectable(false).truncate();
    if column == Column::Item {
        let missing = match (row.can_build, row.can_invent) {
            (true, true) => None,
            (false, _) => Some("You lack skills to build this"),
            _ => Some("You lack skills to invent this"),
        };
        match missing {
            Some(why) => ui.add(label(text.color(ui.visuals().warn_fg_color))).on_hover_text(why),
            None => ui.add(label(text)),
        };
    } else if column.is_text() {
        ui.add(label(text));
    } else {
        let signed = matches!(column, Column::Profit | Column::IskPerHour | Column::SalesRatioIph | Column::Trend);
        let text = match cell.number() {
            Some(n) if signed && n < 0.0 => text.color(widgets::bad(ui)),
            Some(n) if signed && n > 0.0 => text.color(widgets::good(ui)),
            _ => text,
        };
        right(ui, text);
    }
}

/// A small triangle pointing down for largest first. The fonts have none.
fn sort_mark(ui: &mut Ui, descending: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 5.0), egui::Sense::hover());
    let points = if descending {
        vec![rect.left_top(), rect.right_top(), rect.center_bottom()]
    } else {
        vec![rect.left_bottom(), rect.center_top(), rect.right_bottom()]
    };
    ui.painter().add(egui::Shape::convex_polygon(points, ui.visuals().strong_text_color(), egui::Stroke::NONE));
}

fn section(ui: &mut Ui, name: &str, open: bool, add: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(name).strong()).id_salt(name).default_open(open).show(ui, add);
}

fn toggle<T: Ord>(ui: &mut Ui, set: &mut BTreeSet<T>, value: T, name: &str) {
    let mut on = set.contains(&value);
    if ui.checkbox(&mut on, name).changed() {
        if on {
            set.insert(value)
        } else {
            set.remove(&value)
        };
    }
}

fn toggles<T: Ord + Copy>(ui: &mut Ui, set: &mut BTreeSet<T>, all: &[T], label: fn(T) -> &'static str) {
    if all.len() > 4 {
        ui.horizontal(|ui| {
            if ui.small_button("All").clicked() {
                set.extend(all);
            }
            if ui.small_button("None").clicked() {
                set.clear();
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        for &value in all {
            toggle(ui, set, value, label(value));
        }
    });
}

fn whole(ui: &mut Ui, name: &str, value: &mut i64, range: std::ops::RangeInclusive<i64>) {
    ui.label(name);
    widgets::name(ui.add(DragValue::new(value).range(range)), name);
    ui.end_row();
}

fn columns_menu(ui: &mut Ui, columns: &mut BTreeSet<Column>) {
    stay_open("Columns", ui, |ui| {
        for (column, name, _, _) in Column::ALL {
            // The item is always shown, or rows could not be told apart.
            ui.add_enabled_ui(column != Column::Item, |ui| toggle(ui, columns, column, name));
        }
    });
}

/// A menu that closes when the user clicks elsewhere, not on each choice.
fn stay_open(name: &str, ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let config = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    egui::containers::menu::MenuButton::new(name).config(config).ui(ui, |ui| {
        egui::ScrollArea::vertical().max_height(520.0).show(ui, add);
    });
}

fn limits(ui: &mut Ui, limits: &mut Limits) {
    let active = *limits != Limits::default();
    stay_open(if active { "Limits (on)" } else { "Limits" }, ui, |ui| {
        egui::Grid::new("limits").num_columns(2).show(ui, |ui| {
            // Name, value, starting value, unit, and what one unit is stored as.
            for (name, value, start, unit, scale) in [
                ("Profit of at least", &mut limits.profit, 0.0, " ISK", 1.0),
                ("Margin of at least", &mut limits.margin, 0.0, "%", 0.01),
                ("ISK per hour of at least", &mut limits.isk_per_hour, 0.0, " ISK", 1.0),
                ("Time of at least", &mut limits.min_hours, 0.0, " hours", 1.0),
                ("Time of at most", &mut limits.max_hours, 24.0, " hours", 1.0),
                ("Units sold of at least", &mut limits.sold, 1.0, "", 1.0),
                ("Sales ratio of at least", &mut limits.sales_ratio, 1.0, "", 1.0),
            ] {
                let mut on = value.is_some();
                if ui.checkbox(&mut on, name).changed() {
                    *value = on.then_some(start);
                }
                if let Some(value) = value {
                    let mut shown = *value / scale;
                    let speed = shown.abs().max(1.0) * 0.01;
                    let input = DragValue::new(&mut shown).suffix(unit).max_decimals(2).speed(speed);
                    if widgets::name(ui.add(input), name).changed() {
                        *value = shown * scale;
                    }
                }
                ui.end_row();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Price trend");
            ui.selectable_value(&mut limits.trend, TrendFilter::Any, "Any");
            ui.selectable_value(&mut limits.trend, TrendFilter::Rising, "Rising");
            ui.selectable_value(&mut limits.trend, TrendFilter::Falling, "Falling");
        });
        ui.checkbox(&mut limits.known_sales, "Only items with sales data");
        if active && ui.button("Remove all limits").clicked() {
            *limits = Limits::default();
        }
    });
}
