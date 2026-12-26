use eframe::egui::{self, RichText, Ui};
use iph_core::{
    Blueprint, BlueprintRequest,
    blueprint::{ReactionDepth, Totals},
    db::{BlueprintSummary, Named, OwnedBlueprint},
    fees::BrokerFee,
    format,
    ids::group,
    material::{Material, Materials},
    planner::DecryptorChoice,
    shopping::{BuyList, Entry},
};

use crate::{
    app::Session,
    widgets::{self, ROW, figure, isk, number, right},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Components,
    Raw,
    Built,
    Excess,
    Invention,
    Skills,
}

pub struct BlueprintTab {
    search: String,
    tech: Option<i64>,
    found: Vec<BlueprintSummary>,
    searched: Option<(String, Option<i64>)>,
    sources: Vec<Named>,
    decryptors: Vec<Named>,
    pub result: Option<Blueprint>,
    error: Option<String>,
    calculated: Option<(BlueprintRequest, iph_core::Planner, u64)>,
    view: View,
}

impl BlueprintTab {
    pub fn new(session: &mut Session) -> Self {
        let decryptors = session.db.decryptors().map(|all| all.into_iter().map(|d| Named { id: d.type_id, name: d.name }).collect());
        let decryptors = session.check(decryptors).unwrap_or_default();
        let mut tab = Self {
            search: String::new(),
            tech: None,
            found: Vec::new(),
            searched: None,
            sources: Vec::new(),
            decryptors,
            result: None,
            error: None,
            calculated: None,
            view: View::Components,
        };
        tab.load_sources(session);
        tab
    }

    fn load_sources(&mut self, session: &mut Session) {
        let sources = session.db.invention_sources(session.profile.request.blueprint_id);
        self.sources = session.check(sources).unwrap_or_default();
    }

    pub fn select(&mut self, session: &mut Session, id: i64) {
        let info = session.db.blueprint(id);
        let owned = session.db.owned_blueprint(id);
        let (Some(Some(info)), Some(owned)) = (session.check(info), session.check(owned)) else { return };
        let settings = &session.profile.planner.settings;
        let (me, te) = match owned {
            Some(bp) => (bp.me, bp.te),
            None if info.tech_level > 1 || group::is_reaction(info.item_group_id) => (0, 0),
            None => (settings.default_me, settings.default_te),
        };
        let request = &mut session.profile.request;
        request.blueprint_id = id;
        (request.me, request.te) = (me, te);
        request.invention_source = None;
        request.overrides.clear();
        self.load_sources(session);
    }

    /// Shows a build set up on another tab.
    pub fn open(&mut self, session: &mut Session, request: BlueprintRequest) {
        session.profile.request = request;
        self.load_sources(session);
    }

    fn calculate(&mut self, session: &Session) {
        let now = (&session.profile.request, &session.profile.planner, session.revision);
        if now.0.blueprint_id == 0 || self.calculated.as_ref().is_some_and(|(r, p, v)| (r, p, *v) == now) {
            return;
        }
        match now.1.calculate(&session.db, now.0) {
            Ok(bp) => (self.result, self.error) = (Some(bp), None),
            Err(e) => (self.result, self.error) = (None, Some(e.to_string())),
        }
        self.calculated = Some((now.0.clone(), now.1.clone(), now.2));
    }

    pub fn show(&mut self, ui: &mut Ui, session: &mut Session) {
        egui::Panel::left("blueprint list").default_size(290.0).show(ui, |ui| self.list(ui, session));
        egui::CentralPanel::default().show(ui, |ui| {
            if session.profile.request.blueprint_id == 0 {
                ui.centered_and_justified(|ui| ui.weak("Choose a blueprint from the list."));
                return;
            }
            // Before drawing, so changes made on other tabs show at once.
            self.calculate(session);
            self.options(ui, session);
            ui.separator();
            self.calculate(session);
            if let Some(error) = &self.error {
                ui.colored_label(widgets::bad(ui), error);
            }
            if let Some(bp) = &self.result {
                summary(ui, bp);
                ui.separator();
                details(ui, session, bp, &mut self.view);
            }
        });
    }

    fn list(&mut self, ui: &mut Ui, session: &mut Session) {
        ui.add_space(6.0);
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search blueprints").desired_width(f32::INFINITY));
        ui.horizontal(|ui| {
            for (value, name) in [(None, "All"), (Some(1), "T1"), (Some(2), "T2"), (Some(3), "T3")] {
                ui.selectable_value(&mut self.tech, value, name);
            }
        });
        let search = (self.search.clone(), self.tech);
        if self.searched.as_ref() != Some(&search) {
            let found = session.db.search_blueprints(&search.0, search.1, 5000);
            self.found = session.check(found).unwrap_or_default();
            self.searched = Some(search);
        }
        ui.separator();
        let mut chosen = None;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW, self.found.len(), |ui, rows| {
            for bp in &self.found[rows] {
                let selected = bp.id == session.profile.request.blueprint_id;
                let name = bp.name.strip_suffix(" Blueprint").unwrap_or(&bp.name);
                if widgets::item(ui, selected, name).on_hover_text(&bp.item_group).clicked() {
                    chosen = Some(bp.id);
                }
            }
        });
        if let Some(id) = chosen {
            self.select(session, id);
        }
    }

    fn options(&mut self, ui: &mut Ui, session: &mut Session) {
        let id = session.profile.request.blueprint_id;
        let owned = session.db.owned_blueprint(id);
        let owned = session.check(owned).flatten();
        let was_favorite = session.db.is_favorite(id);
        let was_favorite = session.check(was_favorite).unwrap_or_default();
        let mut favorite = was_favorite;
        let request = &mut session.profile.request;
        let invented = !self.sources.is_empty() && request.invent;
        let title = self.result.as_ref().map_or(String::new(), |bp| bp.info.name.clone());
        ui.horizontal(|ui| {
            ui.heading(title);
            if let Some(bp) = owned {
                ui.weak(format!("Owned at ME {} / TE {}", bp.me, bp.te));
            }
            ui.checkbox(&mut favorite, "Favourite");
        });
        ui.horizontal_wrapped(|ui| {
            widgets::count(ui, "Runs", &mut request.runs, 1_000_000);
            ui.add_enabled_ui(!invented, |ui| {
                ui.label("ME");
                widgets::name(ui.add(egui::DragValue::new(&mut request.me).range(0..=10)), "ME");
                ui.label("TE");
                widgets::name(ui.add(egui::DragValue::new(&mut request.te).range(0..=20)), "TE");
            })
            .response
            .on_disabled_hover_text("Invented blueprints get their ME and TE from the decryptor.");
            widgets::count(ui, "Blueprints", &mut request.num_blueprints, 1000);
            widgets::count(ui, "Production lines", &mut request.lines, 1000);
            if invented {
                widgets::count(ui, "Lab lines", &mut request.lab_lines, 1000);
            }
        });
        if !self.sources.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut request.invent, "Invent");
                if !request.invent {
                    return;
                }
                if self.sources.len() > 1 {
                    let mut source = request.invention_source.or(self.sources.first().map(|s| s.id));
                    if widgets::choose(ui, "Invent from", 200.0, &mut source, &self.sources, None) {
                        request.invention_source = source;
                    }
                }
                decryptor(ui, &mut request.decryptor, &self.decryptors);
                ui.checkbox(&mut request.include_invention_cost, "Invention cost");
                ui.checkbox(&mut request.include_copy_cost, "Copy cost");
                ui.checkbox(&mut request.include_lab_fees, "Lab fees");
                ui.checkbox(&mut request.include_invention_time, "Invention time");
                ui.checkbox(&mut request.include_copy_time, "Copy time");
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut request.build_buy, "Build or buy").on_hover_text("Buy each component that costs less than building it.");
            ui.checkbox(&mut request.sell_excess, "Sell leftovers");
            ui.checkbox(&mut request.ignore_minerals, "Ignore minerals");
            ui.checkbox(&mut request.ignore_t1_item, "Ignore T1 item");
            ui.checkbox(&mut request.tax, "Sales tax");
            broker(ui, &mut request.fee);
            let depth = egui::ComboBox::from_id_salt("depth").selected_text(depth_name(request.depth)).show_ui(ui, |ui| {
                for depth in [ReactionDepth::Advanced, ReactionDepth::Processed, ReactionDepth::Raw] {
                    ui.selectable_value(&mut request.depth, depth, depth_name(depth));
                }
            });
            widgets::name(depth.response, "Moon materials");
            ui.label("Extra costs");
            let extra = egui::DragValue::new(&mut request.additional_costs).range(0.0..=1e15).speed(1000.0).max_decimals(2);
            widgets::name(ui.add(extra), "Extra costs");
        });
        if favorite != was_favorite {
            let result = session.db.set_favorite(id, favorite);
            session.check(result);
        }
        let request = session.profile.request.clone();
        ui.horizontal(|ui| {
            for (name, buy) in
                [("Add raw materials to shopping list", BuyList::Raw), ("Add components to shopping list", BuyList::Components)]
            {
                if ui.add_enabled(self.result.is_some(), egui::Button::new(name)).clicked() {
                    session.profile.shopping.add(Entry { request: request.clone(), buy });
                    session.message = Some(format!("Added {} runs to the shopping list.", format::integer(request.runs)));
                }
            }
            let levels = OwnedBlueprint { me: request.me, te: request.te };
            let mut change = None;
            if !invented && owned != Some(levels) && ui.button(format!("Save as owned at ME {} / TE {}", levels.me, levels.te)).clicked() {
                change = Some(Some(levels));
            }
            if owned.is_some() && ui.button("Remove from owned").clicked() {
                change = Some(None);
            }
            if let Some(owned) = change {
                let result = session.db.set_owned_blueprint(id, owned);
                session.check(result);
                session.revision += 1;
            }
        });
    }
}

pub fn depth_name(depth: ReactionDepth) -> &'static str {
    match depth {
        ReactionDepth::Advanced => "Buy advanced moon materials",
        ReactionDepth::Processed => "Buy processed moon materials",
        ReactionDepth::Raw => "React from raw moon materials",
    }
}

pub fn broker(ui: &mut Ui, fee: &mut BrokerFee) {
    let name = match fee {
        BrokerFee::None => "No broker fee",
        BrokerFee::Standard => "Station broker fee",
        BrokerFee::Fixed(_) => "Structure broker fee",
    };
    let combo = egui::ComboBox::from_id_salt("broker").selected_text(name).show_ui(ui, |ui| {
        ui.selectable_value(fee, BrokerFee::None, "No broker fee");
        ui.selectable_value(fee, BrokerFee::Standard, "Station broker fee");
        if ui.selectable_label(matches!(fee, BrokerFee::Fixed(_)), "Structure broker fee").clicked() {
            *fee = BrokerFee::Fixed(0.01);
        }
    });
    widgets::name(combo.response, "Broker fee");
    if let BrokerFee::Fixed(rate) = fee {
        widgets::percent(ui, "Broker fee rate", rate, 1.0);
    }
}

fn decryptor(ui: &mut Ui, choice: &mut DecryptorChoice, all: &[Named]) {
    let name = match choice {
        DecryptorChoice::None => "No decryptor",
        DecryptorChoice::BestProfit => "Best decryptor for profit",
        DecryptorChoice::BestIskPerHour => "Best decryptor for ISK per hour",
        DecryptorChoice::Specific(id) => all.iter().find(|d| d.id == *id).map_or("Unknown", |d| &d.name),
    };
    let combo = egui::ComboBox::from_id_salt("decryptor").width(210.0).selected_text(name).show_ui(ui, |ui| {
        ui.selectable_value(choice, DecryptorChoice::None, "No decryptor");
        ui.selectable_value(choice, DecryptorChoice::BestProfit, "Best decryptor for profit");
        ui.selectable_value(choice, DecryptorChoice::BestIskPerHour, "Best decryptor for ISK per hour");
        for d in all {
            ui.selectable_value(choice, DecryptorChoice::Specific(d.id), &d.name);
        }
    });
    widgets::name(combo.response, "Decryptor");
}

fn summary(ui: &mut Ui, bp: &Blueprint) {
    let totals = |ui: &mut Ui, name: &str, t: &Totals| {
        egui::Grid::new(name).num_columns(2).show(ui, |ui| {
            ui.strong(name);
            ui.end_row();
            figure(ui, "Total cost", format::isk(t.cost));
            figure(ui, "Profit", widgets::profit(ui, t.profit));
            figure(ui, "Margin", format!("{:.2}%", t.margin * 100.0));
            figure(ui, "ISK per hour", widgets::profit(ui, t.isk_per_hour));
        });
    };
    // The dividers fill the height they are given, so it has to be limited.
    let size = egui::vec2(ui.available_width(), 130.0);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Min), |ui| {
        totals(ui, "Buy components", &bp.component);
        ui.separator();
        totals(ui, "Buy raw materials", &bp.raw);
        ui.separator();
        egui::Grid::new("sale").num_columns(2).show(ui, |ui| {
            figure(ui, "Market value", format::isk(bp.market_value));
            figure(ui, "Taxes and fees", format::isk(bp.taxes + bp.broker_fees));
            figure(ui, "Job costs", format::isk(bp.usage.total()));
            figure(ui, "Job time", format::duration(bp.production_time));
            figure(ui, "Time with components", format::duration(bp.total_time));
        });
        ui.separator();
        ui.vertical(|ui| {
            ui.label(format!("ME {} / TE {}", bp.me, bp.te));
            ui.label(&bp.facility.name);
            ui.label(format!("{}, cost index {:.2}%", bp.facility.system_name, bp.facility.cost_index * 100.0));
            let (color, text) = match (bp.can_build, bp.can_build_all) {
                (true, true) => (widgets::good(ui), "You can build this and its components"),
                (true, false) => (ui.visuals().warn_fg_color, "You can build this but not every component"),
                _ => (widgets::bad(ui), "You lack skills to build this"),
            };
            ui.colored_label(color, text);
            if bp.market_value == 0.0 {
                ui.colored_label(ui.visuals().warn_fg_color, "This item has no market price");
            }
        });
    });
}

fn details(ui: &mut Ui, session: &mut Session, bp: &Blueprint, view: &mut View) {
    ui.horizontal(|ui| {
        ui.selectable_value(view, View::Components, "Components");
        ui.selectable_value(view, View::Raw, "Raw materials");
        ui.selectable_value(view, View::Built, format!("Jobs to run ({})", bp.built_items.len()));
        ui.selectable_value(view, View::Excess, "Leftovers");
        if bp.invention.is_some() {
            ui.selectable_value(view, View::Invention, "Invention");
        }
        ui.selectable_value(view, View::Skills, "Skills");
        if !session.profile.request.overrides.is_empty() && ui.button("Reset build choices").clicked() {
            session.profile.request.overrides.clear();
        }
    });
    match view {
        View::Components => {
            let choose = session.profile.request.build_buy;
            materials(ui, "components", &bp.component_materials, |ui, m| {
                if choose && m.me.is_some() {
                    let mut build = m.build;
                    if ui.checkbox(&mut build, "Build").changed() {
                        session.profile.request.overrides.insert(m.type_id, build);
                    }
                }
            });
        }
        View::Raw => materials(ui, "raw", &bp.raw_materials, |_, _| ()),
        View::Excess => materials(ui, "excess", &bp.excess_materials, |_, _| ()),
        View::Built => built(ui, bp),
        View::Invention => match &bp.invention {
            Some(_) => invention(ui, bp),
            None => *view = View::Components,
        },
        View::Skills => skills(ui, session, bp),
    }
}

/// `extra` fills the last column of each row.
fn materials(ui: &mut Ui, id: &str, list: &Materials, mut extra: impl FnMut(&mut Ui, &Material)) {
    if list.is_empty() {
        ui.weak("None");
        return;
    }
    ui.label(format!("{} ISK, {} m³", format::isk(list.total_cost()), format::isk(list.total_volume())));
    let rows = list.sorted_by_cost();
    let columns =
        [("Material", 0.0, false), ("Quantity", 110.0, true), ("Cost each", 130.0, true), ("Total cost", 150.0, true), ("", 80.0, false)];
    widgets::table(ui, id, &columns, |body| {
        body.rows(ROW, rows.len(), |mut row| {
            let m = rows[row.index()];
            row.col(|ui| {
                let name = RichText::new(&m.name);
                let missing = m.price == 0.0;
                ui.label(if missing { name.color(ui.visuals().warn_fg_color) } else { name }).on_hover_text(if missing {
                    format!("{}: no price", m.group)
                } else {
                    m.group.clone()
                });
            });
            number(&mut row, m.quantity);
            isk(&mut row, m.price);
            isk(&mut row, m.total_cost());
            row.col(|ui| extra(ui, m));
        });
    });
}

fn built(ui: &mut Ui, bp: &Blueprint) {
    let rows: Vec<_> = bp.built_items.iter().collect();
    let columns = [
        ("Component", 0.0, false),
        ("Runs", 80.0, true),
        ("Needed", 100.0, true),
        ("Made", 100.0, true),
        ("ME / TE", 80.0, true),
        ("Facility", 260.0, false),
    ];
    widgets::table(ui, "built", &columns, |body| {
        body.rows(ROW, rows.len(), |mut row| {
            let item = rows[row.index()];
            row.col(|ui| drop(ui.label(format::without_runs(&item.name))));
            number(&mut row, item.runs);
            number(&mut row, item.quantity);
            number(&mut row, item.runs * item.portion_size);
            row.col(|ui| right(ui, format!("{} / {}", item.me, item.te)));
            row.col(|ui| drop(ui.label(&item.facility.name)));
        });
    });
}

fn invention(ui: &mut Ui, bp: &Blueprint) {
    let Some(inv) = &bp.invention else { return };
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.label(format!("Invented from {}", inv.source_name));
        ui.label(if inv.decryptor.is_none() { "No decryptor" } else { &inv.decryptor.name });
        egui::Grid::new("invention").num_columns(2).show(ui, |ui| {
            figure(ui, "Chance of success", format!("{:.2}%", inv.chance * 100.0));
            figure(ui, "Jobs on average", format::integer(inv.jobs));
            figure(ui, "Runs per success", format::integer(inv.runs_per_copy));
            figure(ui, "Invention materials", format::isk(inv.cost));
            figure(ui, "Copy materials", format::isk(inv.copy_cost));
            figure(ui, "Invention job fees", format::isk(bp.usage.invention));
            figure(ui, "Copy job fees", format::isk(bp.usage.copying));
            let time = |seconds| if seconds > 0.0 { format::duration(seconds) } else { "Not included".into() };
            figure(ui, "Invention time", time(inv.time));
            figure(ui, "Copy time", time(inv.copy_time));
        });
        if !inv.can_invent {
            ui.colored_label(ui.visuals().warn_fg_color, "You lack skills to invent this, so the chance assumes level 4 in each.");
        }
        for (name, list) in [("Materials for invention", &inv.materials), ("Materials for copying", &inv.copy_materials)] {
            if !list.is_empty() {
                ui.strong(name);
                for m in list.iter() {
                    ui.label(format!("{} × {}", format::integer(m.quantity), m.name));
                }
            }
        }
    });
}

fn skills(ui: &mut Ui, session: &Session, bp: &Blueprint) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for (name, list) in [("For this blueprint", &bp.required_skills), ("For its components", &bp.component_skills)] {
            if list.is_empty() {
                continue;
            }
            ui.strong(name);
            egui::Grid::new(name).num_columns(3).striped(true).show(ui, |ui| {
                for s in list.iter() {
                    let level = session.profile.planner.skills.level(s.type_id);
                    let color = if level >= s.level { widgets::good(ui) } else { widgets::bad(ui) };
                    ui.label(&s.name);
                    ui.label(format!("needs {}", s.level));
                    ui.colored_label(color, format!("you have {level}"));
                    ui.end_row();
                }
            });
        }
    });
}
