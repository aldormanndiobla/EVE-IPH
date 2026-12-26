use eframe::egui::{self, Align, Color32, Layout, RichText, Ui};
use egui_extras::{Column, TableBuilder, TableRow};
use iph_core::{db::Named, format};

pub const ROW: f32 = 20.0;

pub fn good(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(110, 200, 130) } else { Color32::from_rgb(20, 120, 50) }
}

pub fn bad(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(240, 120, 110) } else { Color32::from_rgb(180, 30, 30) }
}

/// One full-width choice in a list.
pub fn item(ui: &mut Ui, selected: bool, name: &str) -> egui::Response {
    let button = egui::Button::selectable(selected, name).truncate();
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), ROW), Layout::top_down_justified(Align::Min), |ui| ui.add(button)).inner
}

pub fn right(ui: &mut Ui, text: impl Into<egui::WidgetText>) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(text));
}

pub fn number(row: &mut TableRow, value: i64) {
    row.col(|ui| right(ui, format::integer(value)));
}

pub fn isk(row: &mut TableRow, value: f64) {
    row.col(|ui| right(ui, format::isk(value)));
}

/// A table with a scrolling body. Columns are (heading, width, numeric); the
/// first takes the space left over, so its width is ignored.
pub fn table(ui: &mut Ui, id: &str, columns: &[(&str, f32, bool)], body: impl FnOnce(egui_extras::TableBody)) {
    let height = ui.available_height();
    let mut builder = TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .auto_shrink([false, false])
        .max_scroll_height(height)
        .cell_layout(Layout::left_to_right(Align::Center))
        .column(Column::remainder().at_least(180.0).clip(true));
    for (_, width, _) in &columns[1..] {
        builder = builder.column(Column::exact(*width).clip(true));
    }
    builder
        .header(ROW, |mut row| {
            for (name, _, numeric) in columns {
                row.col(|ui| {
                    if *numeric {
                        right(ui, RichText::new(*name).strong());
                    } else {
                        ui.strong(*name);
                    }
                });
            }
        })
        .body(body);
}

/// A grid row with a name on the left and its value on the right.
pub fn figure(ui: &mut Ui, name: &str, value: impl Into<egui::WidgetText>) {
    ui.label(name);
    // The cell needs a width, or it takes all that is left of the window.
    let size = egui::vec2(125.0, ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| ui.add(egui::Label::new(value).extend()));
    ui.end_row();
}

pub fn profit(ui: &Ui, value: f64) -> RichText {
    let color = if value < 0.0 { bad(ui) } else { good(ui) };
    RichText::new(format::isk(value)).color(color)
}

/// Names a control for screen readers when it has no label of its own.
pub fn name(response: egui::Response, name: &str) -> egui::Response {
    response.ctx.accesskit_node_builder(response.id, |node| node.set_label(name));
    response
}

/// Drop-down called `title`. Returns true when the choice changed.
pub fn choose(ui: &mut Ui, title: &str, width: f32, current: &mut Option<i64>, options: &[Named], none: Option<&str>) -> bool {
    let before = *current;
    let text = match *current {
        Some(id) => options.iter().find(|o| o.id == id).map_or("Unknown", |o| &o.name),
        None => none.unwrap_or("Choose…"),
    };
    let combo = egui::ComboBox::from_id_salt(title).width(width).selected_text(text).truncate().show_ui(ui, |ui| {
        if let Some(none) = none {
            ui.selectable_value(current, None, none);
        }
        for option in options {
            ui.selectable_value(current, Some(option.id), &option.name);
        }
    });
    name(combo.response, title);
    *current != before
}

/// Edits a fraction as a percentage.
pub fn percent(ui: &mut Ui, title: &str, value: &mut f64, max: f64) -> egui::Response {
    let mut shown = *value * 100.0;
    let input = egui::DragValue::new(&mut shown).range(0.0..=max * 100.0).speed(0.05).max_decimals(3).suffix("%");
    let response = name(ui.add(input), title);
    if response.changed() {
        *value = shown / 100.0;
    }
    response
}

pub fn count(ui: &mut Ui, name: &str, value: &mut i64, max: i64) -> bool {
    let label = ui.label(name);
    ui.add(egui::DragValue::new(value).range(1..=max)).labelled_by(label.id).changed()
}
