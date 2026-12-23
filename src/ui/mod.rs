pub mod alarms;
pub mod calories;
pub mod profile;
pub mod fitness;
pub mod apps;
pub mod art;
pub mod ask;
pub mod auth;
pub mod calc;
pub mod chart;
pub mod clipboard;
pub mod disk;
pub mod hardware;
pub mod network;
pub mod speed;
pub mod calendar;
pub mod themes;
pub mod clock;
pub mod cards;
pub mod dash;
pub mod color;
pub mod colorlab;
pub mod compress;
pub mod convert;
pub mod demo;
pub mod find;
pub mod geo;
pub mod map;
pub mod mixer;
pub mod input;
pub mod mini;
pub mod graph;
pub mod home;
pub mod settings;
pub mod sounds;
pub mod overlays;
pub mod rx;
pub mod setup;
pub mod stopwatch;
pub mod timer;
pub mod toolbox;
pub mod weather;
pub mod widgets;

/// A scrolling area over a page body for pages that lay out absolutely: `f` gets a rect `height` tall.
pub fn scroll_body(ui: &mut egui::Ui, body: egui::Rect, salt: &str, height: f32, f: impl FnOnce(&mut egui::Ui, egui::Rect)) {
    let area = egui::Rect::from_min_max(body.min, egui::pos2(body.right() + 14.0, body.bottom() + 20.0));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(area));
    cui.set_clip_rect(area.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(&mut cui, |ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(body.width(), height), egui::Sense::hover());
        f(ui, r);
        ui.add_space(20.0);
    });
}
