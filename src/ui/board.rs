use super::ChessApp;
use super::theme::*;
use chess::{Color, File, Piece, Rank, Square};
use eframe::egui;
use rust_i18n::t;

#[derive(Clone, Copy)]
struct BoardGeometry {
    rect: egui::Rect,
    cell: f32,
    flipped: bool,
}

impl BoardGeometry {
    fn new(rect: egui::Rect, flipped: bool) -> Self {
        Self {
            rect,
            cell: rect.width() / 8.0,
            flipped,
        }
    }

    fn square(self, row: usize, col: usize) -> Square {
        let (file_idx, rank_idx) = if self.flipped {
            (7 - col, row)
        } else {
            (col, 7 - row)
        };
        Square::make_square(Rank::from_index(rank_idx), File::from_index(file_idx))
    }

    fn square_rect(self, square: Square) -> egui::Rect {
        let file_idx = square.get_file().to_index();
        let rank_idx = square.get_rank().to_index();
        let (col, row) = if self.flipped {
            (7 - file_idx, rank_idx)
        } else {
            (file_idx, 7 - rank_idx)
        };
        egui::Rect::from_min_size(
            egui::pos2(
                self.rect.left() + col as f32 * self.cell,
                self.rect.top() + row as f32 * self.cell,
            ),
            egui::vec2(self.cell, self.cell),
        )
    }

    fn square_center(self, square: Square) -> egui::Pos2 {
        self.square_rect(square).center()
    }

    fn square_from_pos(self, pos: egui::Pos2) -> Option<Square> {
        let rel_x = pos.x - self.rect.left();
        let rel_y = pos.y - self.rect.top();
        if rel_x < 0.0 || rel_y < 0.0 || rel_x >= self.rect.width() || rel_y >= self.rect.height() {
            return None;
        }
        let col = (rel_x / self.cell) as usize;
        let row = (rel_y / self.cell) as usize;
        Some(self.square(row, col))
    }
}

impl ChessApp {
    pub(super) fn draw_empty_state(&mut self, ui: &mut egui::Ui) {
        ui.centered_and_justified(|ui| {
            ui.vertical_centered(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(58.0, 58.0), egui::Sense::hover());
                draw_logo_mark(ui, rect, 32.0);
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new(t!("app.title"))
                        .strong()
                        .size(28.0)
                        .color(C_TEXT),
                );
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(t!("empty_state.hint"))
                        .size(14.0)
                        .color(C_MUTED),
                );
                ui.add_space(22.0);
                if primary_button(ui, &t!("top_bar.new_game")) {
                    self.new_game();
                }
                ui.add_space(10.0);
                if ghost_button(ui, &t!("top_bar.saves"), true, 168.0) {
                    self.open_saves();
                }
            });
        });
    }

    pub(super) fn draw_board(&mut self, ui: &mut egui::Ui, board_size: f32, now: f64) {
        let flipped = self
            .game()
            .is_some_and(|game| game.human_color == Color::Black);
        let frame = egui::Frame::NONE
            .fill(C_FRAME)
            .stroke(egui::Stroke::new(1.0, C_BORDER))
            .corner_radius(16)
            .shadow(egui::Shadow {
                offset: [0, 12],
                blur: 26,
                spread: 0,
                color: egui::Color32::from_black_alpha(110),
            })
            .inner_margin(12);

        let (rect, response) = frame
            .show(ui, |ui| {
                let (rect, response) = ui
                    .allocate_exact_size(egui::vec2(board_size, board_size), egui::Sense::click());
                let session = self.game_session.as_ref().unwrap();
                let game = &session.game;
                let board = &game.board;
                let geometry = BoardGeometry::new(rect, flipped);
                let selected_moves: Vec<chess::ChessMove> = match self.selected {
                    Some(selected) => chess::MoveGen::new_legal(board)
                        .filter(|mv| mv.get_source() == selected)
                        .collect(),
                    None => Vec::new(),
                };
                let anim_state = self.anim.as_ref().and_then(|anim| {
                    let progress = ((now - anim.started) / ANIM_SECS).clamp(0.0, 1.0) as f32;
                    (progress < 1.0).then_some((
                        anim.piece,
                        anim.from,
                        anim.to,
                        egui::emath::ease_in_ease_out(progress),
                    ))
                });
                let side = board.side_to_move();
                let in_check = board.checkers().popcnt() > 0;
                let king_sq = board.king_square(side);

                for row in 0..8usize {
                    for col in 0..8usize {
                        let square = geometry.square(row, col);
                        let square_rect = geometry.square_rect(square);
                        let file_idx = square.get_file().to_index();
                        let rank_idx = square.get_rank().to_index();
                        let is_light = (file_idx + rank_idx) % 2 == 1;
                        ui.painter().rect_filled(
                            square_rect,
                            0,
                            if is_light { C_LIGHT_SQ } else { C_DARK_SQ },
                        );

                        if session
                            .last_move
                            .is_some_and(|(from, to)| square == from || square == to)
                        {
                            ui.painter().rect_filled(square_rect, 0, C_GOLD_TINT);
                        }
                        if self.selected == Some(square) {
                            ui.painter().rect_filled(square_rect, 0, C_SELECT_TINT);
                        }
                        if in_check && square == king_sq {
                            ui.painter().rect_filled(square_rect, 0, C_CHECK_TINT);
                            ui.painter().rect_stroke(
                                square_rect,
                                0,
                                egui::Stroke::new(3.0, C_RED),
                                egui::StrokeKind::Inside,
                            );
                        }

                        let coord_color = if is_light {
                            egui::Color32::from_rgba_premultiplied(0x20, 0x18, 0x10, 150)
                        } else {
                            egui::Color32::from_rgba_premultiplied(0xff, 0xff, 0xff, 190)
                        };
                        if row == 7 {
                            let file_label = (b'a' + file_idx as u8) as char;
                            ui.painter().text(
                                egui::pos2(square_rect.right() - 4.0, square_rect.bottom() - 2.0),
                                egui::Align2::RIGHT_BOTTOM,
                                file_label.to_string(),
                                egui::FontId::proportional(geometry.cell * 0.16),
                                coord_color,
                            );
                        }
                        if col == 0 {
                            let rank_label = (b'1' + rank_idx as u8) as char;
                            ui.painter().text(
                                egui::pos2(square_rect.left() + 3.0, square_rect.top() + 2.0),
                                egui::Align2::LEFT_TOP,
                                rank_label.to_string(),
                                egui::FontId::proportional(geometry.cell * 0.16),
                                coord_color,
                            );
                        }

                        if selected_moves.iter().any(|mv| {
                            mv.get_dest() == square || game.castling_rook_source(mv) == Some(square)
                        }) {
                            let center = square_rect.center();
                            if board.piece_on(square).is_none() {
                                ui.painter()
                                    .circle_filled(center, geometry.cell * 0.11, C_DOT);
                            } else {
                                ui.painter().circle_stroke(
                                    center,
                                    geometry.cell * 0.36,
                                    egui::Stroke::new(3.5, C_DOT),
                                );
                            }
                        }

                        let animating_this = anim_state
                            .as_ref()
                            .is_some_and(|(_, _, to, _)| *to == square);
                        if !animating_this && let Some(piece) = board.piece_on(square) {
                            let color = board.color_on(square).unwrap_or(Color::White);
                            draw_piece(ui, square_rect.center(), piece, color, geometry.cell);
                        }
                    }
                }

                if let Some((piece, from, to, progress)) = anim_state {
                    let from_pos = geometry.square_center(from);
                    let to_pos = geometry.square_center(to);
                    let pos = from_pos + (to_pos - from_pos) * progress;
                    let color = board.color_on(to).unwrap_or(Color::White);
                    draw_piece(ui, pos, piece, color, geometry.cell);
                }

                ui.painter().rect_stroke(
                    rect,
                    0,
                    egui::Stroke::new(2.0, egui::Color32::from_rgb(0x40, 0x2a, 0x14)),
                    egui::StrokeKind::Outside,
                );
                (rect, response)
            })
            .inner;

        if response.clicked()
            && let Some(square) = response
                .interact_pointer_pos()
                .and_then(|pos| BoardGeometry::new(rect, flipped).square_from_pos(pos))
        {
            self.on_click(square, now);
        }
    }
}

fn draw_piece(ui: &egui::Ui, pos: egui::Pos2, piece: Piece, color: Color, cell: f32) {
    let glyph = piece_glyph(piece, color);
    let font = egui::FontId::proportional(cell * 0.66);
    ui.painter().text(
        pos + egui::vec2(1.5, 2.5),
        egui::Align2::CENTER_CENTER,
        glyph,
        font.clone(),
        egui::Color32::from_black_alpha(80),
    );
    ui.painter()
        .text(pos, egui::Align2::CENTER_CENTER, glyph, font, C_PIECE);
}
