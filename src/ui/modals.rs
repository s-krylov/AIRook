use super::ChessApp;
use super::theme::*;
use crate::i18n::Language;
use chess::{ChessMove, Color};
use eframe::egui;
use eframe::egui::Widget;
use rust_i18n::t;

impl ChessApp {
    pub(super) fn open_settings(&mut self) {
        self.settings_key = self
            .services
            .config
            .network
            .api_key
            .clone()
            .unwrap_or_default();
        self.settings_base_url = self
            .services
            .config
            .network
            .base_url
            .clone()
            .unwrap_or_default();
        self.settings_model = self
            .services
            .config
            .network
            .model
            .clone()
            .unwrap_or_default();
        self.settings_language =
            Language::from_code(self.services.config.network.language.as_deref());
        self.settings_error = None;
        self.settings_open = true;
    }

    fn save_settings(&mut self) {
        if self.pending_settings.is_some() {
            return;
        }
        let key = non_empty(self.settings_key.trim());
        let base_url = non_empty(self.settings_base_url.trim());
        let model = non_empty(self.settings_model.trim());
        let language = self.settings_language.code().to_string();
        match self
            .services
            .db
            .save_settings(key, base_url, model, language)
        {
            Ok(request_id) => {
                self.pending_settings = Some(request_id);
                self.settings_error = None;
            }
            Err(error) => self.settings_error = Some(error),
        }
    }

    fn clear_settings_key(&mut self) {
        if self.pending_clear_key.is_some() {
            return;
        }
        match self.services.db.clear_key() {
            Ok(request_id) => {
                self.pending_clear_key = Some(request_id);
                self.settings_error = None;
            }
            Err(error) => self.settings_error = Some(error),
        }
    }

    pub(super) fn draw_settings_modal(&mut self, ui: &mut egui::Ui) {
        if !self.settings_open {
            return;
        }
        let mut close = false;
        egui::Modal::new(egui::Id::unique("settings-modal"))
            .frame(modal_frame())
            .backdrop_color(egui::Color32::from_black_alpha(150))
            .show(ui.ctx(), |ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(t!("settings.title"))
                            .strong()
                            .size(17.0)
                            .color(C_TEXT),
                    );
                    ui.small(t!("settings.description"));
                    ui.add_space(12.0);
                    settings_label(ui, t!("settings.api_key").as_ref());
                    egui::TextEdit::singleline(&mut self.settings_key)
                        .password(true)
                        .desired_width(440.0)
                        .hint_text("sk-...")
                        .ui(ui);
                    ui.add_space(10.0);
                    settings_label(ui, t!("settings.base_url").as_ref());
                    egui::TextEdit::singleline(&mut self.settings_base_url)
                        .desired_width(440.0)
                        .hint_text("https://api.openai.com/v1")
                        .ui(ui);
                    ui.add_space(10.0);
                    settings_label(ui, t!("settings.model").as_ref());
                    egui::TextEdit::singleline(&mut self.settings_model)
                        .desired_width(440.0)
                        .hint_text("gpt-4o-mini")
                        .ui(ui);
                    ui.add_space(10.0);
                    settings_label(ui, t!("settings.language").as_ref());
                    egui::ComboBox::from_id_salt("settings-language")
                        .selected_text(self.settings_language.label())
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for language in Language::ALL {
                                ui.selectable_value(
                                    &mut self.settings_language,
                                    language,
                                    language.label(),
                                );
                            }
                        });
                    if let Some(error) = &self.settings_error {
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new(error.to_string())
                                .size(11.5)
                                .color(C_RED),
                        );
                    }
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        if primary_button_enabled(
                            ui,
                            &t!("settings.save"),
                            self.pending_settings.is_none(),
                        ) {
                            self.save_settings();
                        }
                        ui.add_space(10.0);
                        if ghost_button(ui, &t!("settings.close"), true, 110.0) {
                            close = true;
                        }
                    });
                    ui.add_space(8.0);
                    if ghost_button(
                        ui,
                        &t!("settings.clear_key"),
                        self.services.config.network.api_key.is_some()
                            && self.pending_clear_key.is_none(),
                        130.0,
                    ) {
                        self.clear_settings_key();
                    }
                });
            });
        if close {
            self.settings_open = false;
        }
    }

    pub(super) fn draw_saves_modal(&mut self, ui: &mut egui::Ui) {
        if !self.saves_open {
            return;
        }
        let saves = self.saves.clone();
        let mut close = false;
        let mut load_id = None;
        let mut delete_id = None;
        let mut confirm_delete = None;
        let mut cancel_delete = false;
        let mut autosave_change = None;
        egui::Modal::new(egui::Id::unique("saves-modal"))
            .frame(modal_frame())
            .backdrop_color(egui::Color32::from_black_alpha(150))
            .show(ui.ctx(), |ui| {
                ui.set_min_width(520.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(t!("saves.title"))
                            .strong()
                            .size(17.0)
                            .color(C_TEXT),
                    );
                    ui.small(t!("saves.description"));
                    ui.add_space(12.0);
                    let mut autosave = self.autosave_enabled();
                    if ui
                        .add_enabled(
                            self.pending_autosave_setting.is_none(),
                            egui::Checkbox::new(&mut autosave, t!("saves.autosave_toggle")),
                        )
                        .changed()
                    {
                        autosave_change = Some(autosave);
                    }
                    ui.add_space(12.0);
                    if let Some(error) = &self.saves_error {
                        ui.label(
                            egui::RichText::new(error.to_string())
                                .size(11.5)
                                .color(C_RED),
                        );
                        ui.add_space(8.0);
                    }
                    if saves.is_empty() {
                        ui.label(
                            egui::RichText::new(t!("saves.empty"))
                                .size(13.0)
                                .color(C_MUTED),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(390.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for save in &saves {
                                    draw_save_row(
                                        ui,
                                        save,
                                        self.pending_delete_save == Some(save.id),
                                        self.pending_load.is_none(),
                                        &mut load_id,
                                        &mut delete_id,
                                        &mut confirm_delete,
                                        &mut cancel_delete,
                                    );
                                }
                            });
                    }
                    ui.add_space(10.0);
                    if ghost_button(ui, &t!("saves.close"), true, 110.0) {
                        close = true;
                    }
                });
            });
        if let Some(enabled) = autosave_change {
            self.set_autosave(enabled);
        }
        if let Some(id) = load_id {
            self.load_saved_game(id);
            return;
        }
        if let Some(id) = delete_id {
            self.delete_saved_game(id);
        }
        if let Some(id) = confirm_delete {
            self.pending_delete_save = Some(id);
        }
        if cancel_delete {
            self.pending_delete_save = None;
        }
        if close {
            self.saves_open = false;
            self.pending_delete_save = None;
        }
    }

    pub(super) fn draw_promotion_modal(&mut self, ui: &mut egui::Ui, now: f64) {
        let Some((from, to)) = self.pending_promo else {
            return;
        };
        let human_color = self
            .game()
            .map(|game| game.human_color)
            .unwrap_or(self.services.config.human_color);
        let mut chosen = None;
        let mut cancel = false;
        egui::Modal::new(egui::Id::unique("promotion-modal"))
            .frame(modal_frame())
            .backdrop_color(egui::Color32::from_black_alpha(150))
            .show(ui.ctx(), |ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(t!("promotion.title"))
                            .strong()
                            .size(17.0)
                            .color(C_TEXT),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        for piece in chess::PROMOTION_PIECES {
                            let (rect, response) = ui
                                .allocate_exact_size(egui::vec2(64.0, 64.0), egui::Sense::click());
                            let hovered = response.hovered();
                            ui.painter().rect_filled(
                                rect,
                                egui::CornerRadius::same(10),
                                if hovered { C_ACCENT_SOFT } else { C_PANEL_2 },
                            );
                            ui.painter().rect_stroke(
                                rect,
                                egui::CornerRadius::same(10),
                                egui::Stroke::new(
                                    1.0,
                                    if hovered { C_ACCENT_STROKE } else { C_BORDER },
                                ),
                                egui::StrokeKind::Outside,
                            );
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                piece_glyph(piece, human_color),
                                egui::FontId::proportional(40.0),
                                C_TEXT,
                            );
                            if response.clicked() {
                                chosen = Some(piece);
                            }
                        }
                    });
                    ui.add_space(12.0);
                    if ghost_button(ui, &t!("promotion.cancel"), true, 110.0) {
                        cancel = true;
                    }
                });
            });
        if let Some(piece) = chosen {
            self.pending_promo = None;
            let mv = ChessMove::new(from, to, Some(piece));
            if self.game().is_some_and(|game| game.board.legal(mv)) {
                self.apply_human_move(mv, now);
            }
        }
        if cancel {
            self.pending_promo = None;
        }
    }
}

fn non_empty(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_string())
}

fn settings_label(ui: &mut egui::Ui, label: &str) {
    ui.label(
        egui::RichText::new(label)
            .size(10.5)
            .strong()
            .color(C_MUTED),
    );
    ui.add_space(4.0);
}

#[allow(clippy::too_many_arguments)]
fn draw_save_row(
    ui: &mut egui::Ui,
    save: &crate::storage::SaveSummary,
    pending_delete: bool,
    load_enabled: bool,
    load_id: &mut Option<i64>,
    delete_id: &mut Option<i64>,
    confirm_delete: &mut Option<i64>,
    cancel_delete: &mut bool,
) {
    egui::Frame::NONE
        .fill(C_PANEL_2)
        .stroke(egui::Stroke::new(1.0, C_BORDER))
        .corner_radius(12)
        .inner_margin(12)
        .show(ui, |ui| {
            let title = if save.is_autosave {
                t!("saves.autosave_name").to_string()
            } else {
                save.name.clone()
            };
            ui.label(
                egui::RichText::new(title)
                    .strong()
                    .size(13.0)
                    .color(if save.is_autosave { C_ACCENT } else { C_TEXT }),
            );
            ui.add_space(4.0);
            let color = if save.human_color == Color::White {
                t!("color.white_lower")
            } else {
                t!("color.black_lower")
            };
            ui.small(t!(
                "saves.meta",
                moves = save.move_count,
                color = color,
                difficulty = save.difficulty.label(),
                updated = save.updated_at.as_str()
            ));
            ui.add_space(10.0);
            if pending_delete {
                ui.label(
                    egui::RichText::new(t!("saves.delete_confirm"))
                        .size(12.0)
                        .color(C_RED),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ghost_button(ui, &t!("saves.delete_yes"), true, 110.0) {
                        *delete_id = Some(save.id);
                    }
                    ui.add_space(8.0);
                    if ghost_button(ui, &t!("saves.delete_no"), true, 90.0) {
                        *cancel_delete = true;
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    if ghost_button(ui, &t!("saves.load"), load_enabled, 120.0) {
                        *load_id = Some(save.id);
                    }
                    ui.add_space(8.0);
                    if ghost_button(ui, &t!("saves.delete"), true, 100.0) {
                        *confirm_delete = Some(save.id);
                    }
                });
            }
        });
    ui.add_space(8.0);
}
