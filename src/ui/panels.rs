use super::theme::*;
use super::{AppError, ChessApp};
use crate::game::Difficulty;
use crate::game_session::GameSession;
use chess::{Color, Piece};
use eframe::egui;
use rust_i18n::t;

impl ChessApp {
    pub(super) fn draw_top_bar(&mut self, ui: &mut egui::Ui) {
        panel_frame(C_PANEL).inner_margin(10).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (mark_rect, _) =
                    ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                draw_logo_mark(ui, mark_rect, 19.0);
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(t!("app.title"))
                            .strong()
                            .size(15.0)
                            .color(C_TEXT),
                    );
                    ui.small(t!("app.subtitle"));
                });
                ui.add_space(18.0);
                draw_divider(ui);
                ui.add_space(18.0);

                let difficulty = segmented(
                    ui,
                    &[
                        (Difficulty::Beginner.label(), Difficulty::Beginner),
                        (Difficulty::Intermediate.label(), Difficulty::Intermediate),
                        (Difficulty::Expert.label(), Difficulty::Expert),
                    ],
                    self.services.config.difficulty,
                );
                if let Some(difficulty) = difficulty {
                    self.set_difficulty(difficulty);
                }
                ui.add_space(14.0);
                draw_divider(ui);
                ui.add_space(14.0);

                let color = segmented(
                    ui,
                    &[
                        (t!("color.white").to_string(), Color::White),
                        (t!("color.black").to_string(), Color::Black),
                    ],
                    self.services.config.human_color,
                );
                if let Some(color) = color {
                    self.set_human_color(color);
                }

                let remaining = ui.available_width();
                ui.add_space((remaining - 438.0).max(8.0));
                if ghost_button(ui, &t!("top_bar.saves"), true, 110.0) {
                    self.open_saves();
                }
                ui.add_space(10.0);
                if ghost_button(ui, &t!("top_bar.settings"), true, 118.0) {
                    self.open_settings();
                }
                ui.add_space(10.0);
                if primary_button(ui, &t!("top_bar.new_game")) {
                    self.new_game();
                }
            });
        });
    }

    fn draw_status_card(&self, ui: &mut egui::Ui, now: f64) {
        panel_frame(C_PANEL).show(ui, |ui| {
            ui.horizontal(|ui| {
                if self.worker.is_in_flight() {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                    draw_spinner(ui, rect.center(), 7.5, now);
                    ui.add_space(10.0);
                }
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(self.status.text())
                            .strong()
                            .size(13.5)
                            .color(C_TEXT),
                    );
                    ui.small(t!("board.backend", backend = self.backend_text.as_str()));
                });
            });
        });
    }

    fn draw_player_card(
        ui: &mut egui::Ui,
        name: &str,
        color: Color,
        difficulty: Difficulty,
        captured: &[Piece],
        is_turn: bool,
        now: f64,
    ) {
        egui::Frame::NONE
            .fill(C_PANEL_2)
            .stroke(egui::Stroke::new(
                1.5,
                if is_turn { C_ACCENT } else { C_BORDER },
            ))
            .corner_radius(12)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (avatar_rect, _) =
                        ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
                    let (avatar_bg, avatar_glyph, avatar_fg) = match color {
                        Color::White => (C_TEXT, "♙", C_GOLD_DARK),
                        Color::Black => (C_PANEL, "♟", C_TEXT),
                    };
                    ui.painter()
                        .rect_filled(avatar_rect, egui::CornerRadius::same(10), avatar_bg);
                    ui.painter().rect_stroke(
                        avatar_rect,
                        egui::CornerRadius::same(10),
                        egui::Stroke::new(1.0, C_BORDER),
                        egui::StrokeKind::Outside,
                    );
                    ui.painter().text(
                        avatar_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        avatar_glyph,
                        egui::FontId::proportional(19.0),
                        avatar_fg,
                    );
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(name).strong().size(13.0).color(C_TEXT));
                        let color_word = if color == Color::White {
                            t!("color.white_lower")
                        } else {
                            t!("color.black_lower")
                        };
                        ui.small(format!("{} · {}", color_word, difficulty.label()));
                        if !captured.is_empty() {
                            let glyphs: String = captured
                                .iter()
                                .map(|piece| piece_glyph(*piece, !color))
                                .collect();
                            ui.small(egui::RichText::new(glyphs).size(12.0).color(C_MUTED));
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if is_turn {
                            let pulse = 0.55 + 0.45 * (now * 2.4).sin().abs();
                            let (dot_rect, _) = ui
                                .allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                            ui.painter().circle_filled(
                                dot_rect.center(),
                                5.0,
                                egui::Color32::from_rgba_premultiplied(
                                    0xe0,
                                    0xa8,
                                    0x3f,
                                    (60.0 + 170.0 * pulse) as u8,
                                ),
                            );
                        }
                    });
                });
            });
    }

    fn draw_players(&self, ui: &mut egui::Ui, now: f64) {
        let session = self.game_session.as_ref().unwrap();
        let human_color = session.game.human_color;
        let side_to_move = session.game.side_to_move();
        let difficulty = session.game.difficulty;

        Self::draw_player_card(
            ui,
            &t!("board.you"),
            human_color,
            difficulty,
            session.captured_by(human_color),
            side_to_move == human_color,
            now,
        );
        ui.add_space(8.0);
        Self::draw_player_card(
            ui,
            &t!("board.ai"),
            !human_color,
            difficulty,
            session.captured_by(!human_color),
            side_to_move != human_color,
            now,
        );
    }

    fn draw_history(&self, ui: &mut egui::Ui) {
        panel_frame(C_PANEL).show(ui, |ui| {
            ui.label(
                egui::RichText::new(t!("history.title"))
                    .size(10.5)
                    .color(C_MUTED)
                    .strong(),
            );
            ui.add_space(6.0);
            let history = &self.game_session.as_ref().unwrap().history;
            if history.is_empty() {
                ui.small(t!("history.empty"));
                return;
            }
            let last_idx = history.len() - 1;
            let cell_w = ((ui.available_width() - 36.0) / 2.0).max(52.0);
            egui::ScrollArea::vertical()
                .max_height(170.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        for (pair_idx, pair) in history.chunks(2).enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("{}.", pair_idx + 1))
                                        .size(10.5)
                                        .color(C_MUTED),
                                );
                                ui.add_space(6.0);
                                let index = pair_idx * 2;
                                draw_move_cell(ui, &pair[0].san, cell_w, index == last_idx);
                                if let Some(black) = pair.get(1) {
                                    ui.add_space(4.0);
                                    draw_move_cell(ui, &black.san, cell_w, index + 1 == last_idx);
                                } else {
                                    ui.add_space(cell_w + 4.0);
                                }
                            });
                            ui.add_space(3.0);
                        }
                    });
                });
        });
    }

    fn draw_hint_card(ui: &mut egui::Ui, hint: &str) {
        panel_frame(C_PANEL_2)
            .stroke(egui::Stroke::new(1.0, C_ACCENT_STROKE))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(t!("hint_card.title"))
                        .size(10.5)
                        .color(C_ACCENT)
                        .strong(),
                );
                ui.add_space(4.0);
                ui.label(egui::RichText::new(hint).size(12.5).color(C_TEXT));
            });
    }

    fn draw_error_card(ui: &mut egui::Ui, error: &str) {
        panel_frame(C_RED_SOFT)
            .stroke(egui::Stroke::new(1.0, C_RED_STROKE))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(t!("error_card.title"))
                        .size(10.5)
                        .color(C_RED)
                        .strong(),
                );
                ui.add_space(4.0);
                ui.label(egui::RichText::new(error).size(12.5).color(C_TEXT));
            });
    }

    fn draw_actions(&mut self, ui: &mut egui::Ui) {
        let hint_enabled = !self.worker.is_in_flight()
            && self
                .game_session
                .as_ref()
                .is_some_and(GameSession::can_request_hint);
        let retry_enabled = matches!(self.error.as_ref(), Some(AppError::AiMove(_)))
            && !self.worker.is_in_flight()
            && self
                .game_session
                .as_ref()
                .is_some_and(GameSession::can_request_ai_move);
        let save_enabled = self.game_session.as_ref().is_some_and(|session| {
            self.pending_manual_save
                .is_none_or(|(_, generation)| generation != session.generation)
        });
        let half = ((ui.available_width() - 10.0) / 2.0).max(80.0);
        ui.horizontal(|ui| {
            if ghost_button(ui, &t!("actions.hint"), hint_enabled, half) {
                self.spawn_hint();
            }
            ui.add_space(10.0);
            if ghost_button(ui, &t!("actions.retry_ai"), retry_enabled, half) {
                self.error = None;
                self.spawn_ai_move();
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ghost_button(ui, &t!("actions.save"), save_enabled, half) {
                self.save_game();
            }
            ui.add_space(10.0);
            if ghost_button(ui, &t!("actions.saved_games"), true, half) {
                self.open_saves();
            }
        });
        ui.add_space(8.0);
        let mut autosave = self.autosave_enabled();
        if ui
            .add_enabled(
                self.pending_autosave_setting.is_none(),
                egui::Checkbox::new(&mut autosave, t!("saves.autosave_toggle")),
            )
            .changed()
        {
            self.set_autosave(autosave);
        }
    }

    pub(super) fn draw_side_panel(&mut self, ui: &mut egui::Ui, now: f64) {
        self.draw_status_card(ui, now);
        ui.add_space(12.0);
        self.draw_players(ui, now);
        ui.add_space(12.0);
        self.draw_history(ui);
        if let Some(hint) = self.hint_text.as_deref() {
            ui.add_space(12.0);
            Self::draw_hint_card(ui, hint);
        }
        if let Some(error) = self.error.as_ref() {
            ui.add_space(12.0);
            Self::draw_error_card(ui, &error.to_string());
        }
        ui.add_space(12.0);
        self.draw_actions(ui);
    }
}

fn draw_divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(1.0, 28.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0, C_BORDER);
}

fn draw_move_cell(ui: &mut egui::Ui, san: &str, width: f32, current: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 22.0), egui::Sense::hover());
    if current {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(6), C_ACCENT_SOFT);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        san,
        egui::FontId::proportional(12.5),
        if current { C_ACCENT } else { C_TEXT },
    );
}
