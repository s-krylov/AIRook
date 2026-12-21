use chess::{Color, Piece};
use eframe::egui;

pub(super) const C_BG: egui::Color32 = egui::Color32::from_rgb(0x0d, 0x0f, 0x14);
pub(super) const C_PANEL: egui::Color32 = egui::Color32::from_rgb(0x16, 0x1a, 0x23);
pub(super) const C_PANEL_2: egui::Color32 = egui::Color32::from_rgb(0x1c, 0x21, 0x30);
pub(super) const C_FRAME: egui::Color32 = egui::Color32::from_rgb(0x1c, 0x22, 0x2e);
pub(super) const C_BORDER: egui::Color32 =
    egui::Color32::from_rgba_premultiplied(0xff, 0xff, 0xff, 18);
pub(super) const C_TEXT: egui::Color32 = egui::Color32::from_rgb(0xe8, 0xea, 0xf0);
pub(super) const C_MUTED: egui::Color32 = egui::Color32::from_rgb(0x8a, 0x90, 0xa2);
pub(super) const C_ACCENT: egui::Color32 = egui::Color32::from_rgb(0xe0, 0xa8, 0x3f);
pub(super) const C_ACCENT_LIGHT: egui::Color32 = egui::Color32::from_rgb(0xf2, 0xc1, 0x5a);
pub(super) const C_ACCENT_DARK: egui::Color32 = egui::Color32::from_rgb(0xc8, 0x8a, 0x26);
pub(super) const C_ACCENT_SOFT: egui::Color32 =
    egui::Color32::from_rgba_premultiplied(0xe0, 0xa8, 0x3f, 42);
pub(super) const C_ACCENT_STROKE: egui::Color32 =
    egui::Color32::from_rgba_premultiplied(0xe0, 0xa8, 0x3f, 96);
pub(super) const C_RED: egui::Color32 = egui::Color32::from_rgb(0xe0, 0x5c, 0x5c);
pub(super) const C_RED_SOFT: egui::Color32 =
    egui::Color32::from_rgba_premultiplied(0xe0, 0x5c, 0x5c, 32);
pub(super) const C_RED_STROKE: egui::Color32 =
    egui::Color32::from_rgba_premultiplied(0xe0, 0x5c, 0x5c, 100);
pub(super) const C_LIGHT_SQ: egui::Color32 = egui::Color32::from_rgb(0xe8, 0xd8, 0xbd);
pub(super) const C_DARK_SQ: egui::Color32 = egui::Color32::from_rgb(0x7d, 0x61, 0x46);
pub(super) const C_PIECE: egui::Color32 = egui::Color32::from_rgb(0x1e, 0x18, 0x12);
pub(super) const C_GOLD_DARK: egui::Color32 = egui::Color32::from_rgb(0x24, 0x1a, 0x08);
pub(super) const C_GOLD_TINT: egui::Color32 =
    egui::Color32::from_rgba_premultiplied(0xe0, 0xa8, 0x3f, 62);
pub(super) const C_SELECT_TINT: egui::Color32 =
    egui::Color32::from_rgba_premultiplied(0xe0, 0xa8, 0x3f, 108);
pub(super) const C_CHECK_TINT: egui::Color32 =
    egui::Color32::from_rgba_premultiplied(0xe0, 0x5c, 0x5c, 85);
pub(super) const C_DOT: egui::Color32 =
    egui::Color32::from_rgba_premultiplied(0x14, 0x10, 0x08, 88);
pub(super) const ANIM_SECS: f64 = 0.22;

pub(super) fn piece_glyph(piece: Piece, color: Color) -> &'static str {
    match (piece, color) {
        (Piece::King, Color::White) => "♔",
        (Piece::Queen, Color::White) => "♕",
        (Piece::Rook, Color::White) => "♖",
        (Piece::Bishop, Color::White) => "♗",
        (Piece::Knight, Color::White) => "♘",
        (Piece::Pawn, Color::White) => "♙",
        (Piece::King, Color::Black) => "♚",
        (Piece::Queen, Color::Black) => "♛",
        (Piece::Rook, Color::Black) => "♜",
        (Piece::Bishop, Color::Black) => "♝",
        (Piece::Knight, Color::Black) => "♞",
        (Piece::Pawn, Color::Black) => "♟",
    }
}

pub(super) fn panel_frame(fill: egui::Color32) -> egui::Frame {
    egui::Frame::NONE
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, C_BORDER))
        .corner_radius(14)
        .inner_margin(12)
}

pub(super) fn modal_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(C_PANEL)
        .stroke(egui::Stroke::new(1.0, C_BORDER))
        .corner_radius(16)
        .shadow(egui::Shadow {
            offset: [0, 16],
            blur: 30,
            spread: 0,
            color: egui::Color32::from_black_alpha(120),
        })
        .inner_margin(20)
}

pub(super) fn apply_visuals(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = C_BG;
    visuals.panel_fill = C_BG;
    visuals.extreme_bg_color = C_BG;
    visuals.faint_bg_color = C_PANEL_2;
    visuals.selection.bg_fill = C_ACCENT;
    visuals.selection.stroke = egui::Stroke::new(1.0, C_ACCENT);
    visuals.hyperlink_color = C_ACCENT;
    visuals.window_corner_radius = egui::CornerRadius::same(8);
    visuals.window_shadow = egui::Shadow::NONE;
    ctx.set_visuals(visuals);
}

/// Draw a small rotating arc (spinner).
pub(super) fn draw_spinner(ui: &egui::Ui, center: egui::Pos2, radius: f32, now: f64) {
    let painter = ui.painter();
    painter.circle_stroke(center, radius, egui::Stroke::new(2.5, C_ACCENT_SOFT));
    let start = (now * 4.5) % std::f64::consts::TAU;
    let mut prev = center + egui::vec2(start.cos() as f32, start.sin() as f32) * radius;
    for i in 1..=10 {
        let angle = start + (i as f64) * 0.18;
        let point = center + egui::vec2(angle.cos() as f32, angle.sin() as f32) * radius;
        painter.line_segment([prev, point], egui::Stroke::new(2.5, C_ACCENT));
        prev = point;
    }
}

/// Gold primary button. Returns true if clicked.
pub(super) fn primary_button(ui: &mut egui::Ui, label: &str) -> bool {
    primary_button_enabled(ui, label, true)
}

pub(super) fn primary_button_enabled(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(168.0, 36.0), egui::Sense::click());
    let fill = if !enabled {
        C_PANEL_2
    } else if response.is_pointer_button_down_on() {
        C_ACCENT_DARK
    } else if response.hovered() {
        C_ACCENT_LIGHT
    } else {
        C_ACCENT
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(10), fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.0),
        if enabled { C_GOLD_DARK } else { C_MUTED },
    );
    enabled && response.clicked()
}

/// Ghost button. Returns true if clicked (and enabled).
pub(super) fn ghost_button(ui: &mut egui::Ui, label: &str, enabled: bool, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 38.0), egui::Sense::click());
    let hovered = response.hovered() && enabled;
    let fill = if hovered { C_ACCENT_SOFT } else { C_PANEL_2 };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(10), fill);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(10),
        egui::Stroke::new(1.0, if hovered { C_ACCENT_STROKE } else { C_BORDER }),
        egui::StrokeKind::Outside,
    );
    let text_color = if !enabled {
        C_MUTED
    } else if hovered {
        C_ACCENT
    } else {
        C_TEXT
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(12.5),
        text_color,
    );
    enabled && response.clicked()
}

/// Segmented pill control. Returns the clicked value if different from `selected`.
pub(super) fn segmented<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    options: &[(String, T)],
    selected: T,
) -> Option<T> {
    let widths: Vec<f32> = options
        .iter()
        .map(|(label, _)| label.chars().count() as f32 * 7.4 + 22.0)
        .collect();
    let total = widths.iter().sum::<f32>() + 6.0 + (options.len() - 1) as f32 * 2.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(total, 32.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(9), C_PANEL_2);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(9),
        egui::Stroke::new(1.0, C_BORDER),
        egui::StrokeKind::Outside,
    );
    let mut clicked = None;
    let mut x = rect.left() + 3.0;
    for ((label, value), width) in options.iter().zip(widths) {
        let item_rect =
            egui::Rect::from_min_size(egui::pos2(x, rect.top() + 3.0), egui::vec2(width, 26.0));
        let response = ui.interact(
            item_rect,
            ui.scope_id().with(("seg", label)),
            egui::Sense::click(),
        );
        if *value == selected {
            ui.painter()
                .rect_filled(item_rect, egui::CornerRadius::same(7), C_ACCENT_SOFT);
        } else if response.hovered() {
            ui.painter()
                .rect_filled(item_rect, egui::CornerRadius::same(7), C_PANEL);
        }
        ui.painter().text(
            item_rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(12.0),
            if *value == selected {
                C_ACCENT
            } else {
                C_MUTED
            },
        );
        if response.clicked() && *value != selected {
            clicked = Some(*value);
        }
        x += width + 2.0;
    }
    clicked
}

pub(super) fn draw_logo_mark(ui: &mut egui::Ui, rect: egui::Rect, font_size: f32) {
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same((rect.height() * 0.3) as u8),
        C_ACCENT,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "♞",
        egui::FontId::proportional(font_size),
        C_GOLD_DARK,
    );
}
