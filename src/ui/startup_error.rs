use super::theme::*;
use eframe::egui;
use rust_i18n::t;

/// Fatal startup diagnostics shown instead of the unusable chess interface.
pub struct StartupErrorApp {
    error: String,
    copied: bool,
}

impl StartupErrorApp {
    pub fn new(error: String) -> Self {
        Self {
            error,
            copied: false,
        }
    }
}

impl eframe::App for StartupErrorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        apply_visuals(ui.ctx());
        ui.centered_and_justified(|ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(560.0);
                modal_frame().show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        let (mark_rect, _) =
                            ui.allocate_exact_size(egui::vec2(58.0, 58.0), egui::Sense::hover());
                        draw_logo_mark(ui, mark_rect, 32.0);
                        ui.add_space(18.0);
                        ui.label(
                            egui::RichText::new(t!("startup_error.title"))
                                .strong()
                                .size(24.0)
                                .color(C_TEXT),
                        );
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new(t!("startup_error.description"))
                                .size(13.0)
                                .color(C_MUTED),
                        );
                        ui.add_space(18.0);
                        egui::Frame::NONE
                            .fill(C_RED_SOFT)
                            .stroke(egui::Stroke::new(1.0, C_RED_STROKE))
                            .corner_radius(10)
                            .inner_margin(12)
                            .show(ui, |ui| {
                                ui.set_width(500.0);
                                egui::ScrollArea::vertical()
                                    .max_height(180.0)
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&self.error)
                                                    .size(12.5)
                                                    .color(C_TEXT),
                                            )
                                            .selectable(true)
                                            .wrap(),
                                        );
                                    });
                            });
                        ui.add_space(18.0);
                        ui.horizontal(|ui| {
                            if ghost_button(ui, &t!("startup_error.copy"), true, 168.0) {
                                ui.ctx().copy_text(self.error.clone());
                                self.copied = true;
                            }
                            ui.add_space(10.0);
                            if primary_button(ui, &t!("startup_error.quit")) {
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        });
                        if self.copied {
                            ui.add_space(8.0);
                            ui.small(t!("startup_error.copied"));
                        }
                    });
                });
            });
        });
    }
}
