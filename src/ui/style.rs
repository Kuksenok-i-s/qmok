use egui::{pos2, vec2, Color32, Context, Frame, Margin, Pos2, Rounding, Stroke, Vec2};

pub(crate) const GLASS_FILL: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 28);
pub(crate) const GLASS_FILL_STRONG: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 45);
pub(crate) const GLASS_STROKE: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 55);
/// Тёмное матовое стекло для overlay: затемняет яркий фон, чтобы текст читался.
pub(crate) const SHEET_FILL: Color32 = Color32::from_rgba_premultiplied(10, 12, 18, 180);
pub(crate) const MINI_FILL: Color32 = Color32::from_rgba_premultiplied(22, 25, 34, 205);
pub(crate) const ACCENT: Color32 = Color32::from_rgb(120, 170, 210);
pub(crate) const ACCENT_BRIGHT: Color32 = Color32::from_rgb(180, 210, 240);
pub(crate) const TEXT: Color32 = Color32::from_rgb(245, 248, 255);
pub(crate) const TEXT_DIM: Color32 = Color32::from_rgba_premultiplied(235, 240, 255, 170);
pub(crate) const TEXT_FAINT: Color32 = Color32::from_rgba_premultiplied(225, 232, 255, 115);
pub(crate) const LIKE: Color32 = Color32::from_rgb(240, 130, 150);
pub(crate) const ROUNDING: f32 = 22.0;

// --- Размеры и отступы главного экрана ---
/// Максимальная ширина колонки контента (трек-инфо, ползунки, декор).
pub(crate) const CONTENT_WIDTH: f32 = 320.0;
/// Внутренние поля верхней/нижней панелей.
pub(crate) const PANEL_MARGIN: f32 = 18.0;
pub(crate) const COVER_DIAMETER: f32 = 240.0;
pub(crate) const HEADER_BUTTON: f32 = 38.0;
pub(crate) const TRANSPORT_PRIMARY: f32 = 88.0;
pub(crate) const TRANSPORT_SECONDARY: f32 = 60.0;
pub(crate) const TRANSPORT_GAP: f32 = 30.0;
pub(crate) const DECOR_TOGGLE: f32 = 44.0;
pub(crate) const CLOSE_BUTTON: f32 = 32.0;
pub(crate) const VOLUME_SLIDER_WIDTH: f32 = 130.0;
pub(crate) const VOLUME_SLIDER_HEIGHT: f32 = 18.0;
pub(crate) const PROGRESS_BAR_HEIGHT: f32 = 6.0;
pub(crate) const PROGRESS_BAR_RADIUS: f32 = 3.0;
pub(crate) const PROGRESS_HANDLE_RADIUS: f32 = 4.0;

// Вертикальный ритм между секциями.
pub(crate) const GAP_TIGHT: f32 = 4.0;
pub(crate) const GAP_SMALL: f32 = 10.0;
pub(crate) const GAP_MEDIUM: f32 = 18.0;
pub(crate) const GAP_LARGE: f32 = 28.0;

// Типографика.
pub(crate) const FONT_TITLE: f32 = 24.0;
pub(crate) const FONT_ARTIST: f32 = 15.0;
pub(crate) const FONT_HEADING: f32 = 16.0;
pub(crate) const FONT_BODY: f32 = 14.0;
pub(crate) const FONT_META: f32 = 12.0;
pub(crate) const FONT_SMALL: f32 = 11.0;

// Кольцо обложки.
pub(crate) const RING_RADIUS_FACTOR: f32 = 0.46;
pub(crate) const DISC_RADIUS_FACTOR: f32 = 0.34;
pub(crate) const RING_HANDLE_RADIUS: f32 = 8.0;
pub(crate) const RING_HIT_PAD: f32 = 14.0;
pub(crate) const RING_BG_WIDTH: f32 = 2.0;
pub(crate) const RING_ARC_WIDTH: f32 = 3.0;
pub(crate) const RING_ARC_SEGMENTS: usize = 64;
pub(crate) const COVER_PLACEHOLDER_FONT: f32 = 36.0;
pub(crate) const COVER_PULSE_GAIN: f32 = 4.0;

// Мягкое свечение вокруг границ: затухающие обводки, расходящиеся на ~GLOW_SPREAD px.
pub(crate) const GLOW_SPREAD: f32 = 5.0;
pub(crate) const GLOW_LAYERS: [(f32, u8); 3] = [(2.0, 16), (1.2, 28), (0.5, 42)];

// Бегущая строка для длинных названий.
pub(crate) const MARQUEE_SPEED: f32 = 28.0;
pub(crate) const MARQUEE_GAP: f32 = 36.0;
pub(crate) const QUEUE_ROW_HEIGHT: f32 = 30.0;

// Overlay очереди.
pub(crate) const QUEUE_OVERLAY_HEIGHT_FRACTION: f32 = 0.74;
pub(crate) const QUEUE_OVERLAY_ANIM: f32 = 0.34;
/// Torrent-панель — компактный bottom sheet, не перекрывает транспорт и Repeat.
pub(crate) const TORRENT_OVERLAY_HEIGHT_FRACTION: f32 = 0.48;
pub(crate) const TORRENT_ROW_BASE_HEIGHT: f32 = 108.0;
pub(crate) const TORRENT_FILE_LINE_HEIGHT: f32 = 16.0;
pub(crate) const TORRENT_FILES_PREVIEW_MAX: usize = 5;

// Мини-плеер в overlay (текущий трек + транспорт + прогресс).
pub(crate) const MINI_PLAYER_HEIGHT: f32 = 96.0;
pub(crate) const MINI_COVER: f32 = 46.0;
pub(crate) const MINI_ICON: f32 = 30.0;

pub fn apply_theme(ctx: &Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = Color32::TRANSPARENT;
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.extreme_bg_color = Color32::TRANSPARENT;
    visuals.faint_bg_color = GLASS_FILL;
    visuals.window_shadow = egui::epaint::Shadow {
        offset: vec2(0.0, 8.0),
        blur: 24.0,
        spread: 0.0,
        color: Color32::from_rgba_premultiplied(0, 0, 0, 80),
    };
    visuals.window_rounding = Rounding::same(ROUNDING);
    visuals.widgets.noninteractive.bg_fill = GLASS_FILL;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM);
    visuals.widgets.inactive.bg_fill = GLASS_FILL_STRONG;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.bg_fill = Color32::from_rgba_premultiplied(255, 255, 255, 65);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, ACCENT_BRIGHT);
    visuals.widgets.active.bg_fill = Color32::from_rgba_premultiplied(255, 255, 255, 85);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, ACCENT_BRIGHT);
    visuals.selection.bg_fill = Color32::from_rgba_premultiplied(120, 170, 210, 60);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.inactive.rounding = Rounding::same(14.0);
    visuals.widgets.active.rounding = Rounding::same(14.0);
    visuals.widgets.hovered.rounding = Rounding::same(14.0);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = vec2(10.0, 8.0);
    style.spacing.button_padding = vec2(14.0, 10.0);
    style.spacing.slider_width = 140.0;

    ctx.set_visuals(visuals);
    ctx.set_style(style);
}

pub(crate) fn panel_frame() -> Frame {
    Frame::none().inner_margin(Margin::symmetric(PANEL_MARGIN, PANEL_MARGIN))
}
pub(crate) fn glow_color(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(180, 210, 240, alpha)
}
pub(crate) fn glow_circle(painter: &egui::Painter, center: Pos2, radius: f32, base_width: f32) {
    for (extra, alpha) in GLOW_LAYERS {
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(base_width + GLOW_SPREAD * extra, glow_color(alpha)),
        );
    }
}
/// Свечение вокруг прямоугольной границы (панель, мини-плеер).
pub(crate) fn glow_rect(painter: &egui::Painter, rect: egui::Rect, rounding: Rounding, base_width: f32) {
    for (extra, alpha) in GLOW_LAYERS {
        painter.rect_stroke(
            rect,
            rounding,
            Stroke::new(base_width + GLOW_SPREAD * extra, glow_color(alpha)),
        );
    }
}
/// Набор векторных иконок UI (рисуются painter'ом, без иконочных шрифтов).
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Glyph {
    Prev,
    Next,
    Play,
    Pause,
    Shuffle,
    Repeat,
    Heart,
    Queue,
    Open,
    Close,
}

/// Рисует векторную иконку, вписанную в квадрат `2*half` вокруг `center`.
pub(crate) fn draw_glyph(painter: &egui::Painter, glyph: Glyph, center: Pos2, half: f32, color: Color32) {
    let stroke = Stroke::new((half * 0.16).max(1.6), color);
    match glyph {
        Glyph::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(center.x - half * 0.5, center.y - half * 0.78),
                    pos2(center.x - half * 0.5, center.y + half * 0.78),
                    pos2(center.x + half * 0.82, center.y),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Glyph::Pause => {
            let bar_w = half * 0.34;
            let gap = half * 0.3;
            for sign in [-1.0_f32, 1.0] {
                let cx = center.x + sign * (gap + bar_w * 0.5);
                let rect =
                    egui::Rect::from_center_size(pos2(cx, center.y), vec2(bar_w, half * 1.5));
                painter.rect_filled(rect, bar_w * 0.4, color);
            }
        }
        Glyph::Prev | Glyph::Next => {
            let dir = if glyph == Glyph::Next { 1.0 } else { -1.0 };
            let bar_w = half * 0.22;
            // Палочка у дальнего края, треугольник остриём к ней.
            let bar_rect = egui::Rect::from_center_size(
                pos2(center.x + dir * half * 0.72, center.y),
                vec2(bar_w, half * 1.42),
            );
            painter.rect_filled(bar_rect, bar_w * 0.4, color);
            let base_x = center.x - dir * half * 0.2;
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(base_x, center.y - half * 0.78),
                    pos2(base_x, center.y + half * 0.78),
                    pos2(center.x + dir * half * 0.55, center.y),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Glyph::Close => {
            let d = half * 0.7;
            painter.line_segment(
                [
                    pos2(center.x - d, center.y - d),
                    pos2(center.x + d, center.y + d),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(center.x + d, center.y - d),
                    pos2(center.x - d, center.y + d),
                ],
                stroke,
            );
        }
        Glyph::Queue => {
            let w = half * 1.25;
            for i in -1..=1 {
                let y = center.y + i as f32 * half * 0.55;
                painter.line_segment(
                    [pos2(center.x - w * 0.5, y), pos2(center.x + w * 0.5, y)],
                    stroke,
                );
            }
        }
        Glyph::Open => {
            let d = half * 0.72;
            painter.line_segment(
                [pos2(center.x - d, center.y), pos2(center.x + d, center.y)],
                stroke,
            );
            painter.line_segment(
                [pos2(center.x, center.y - d), pos2(center.x, center.y + d)],
                stroke,
            );
        }
        Glyph::Shuffle => {
            let lx = center.x - half * 0.95;
            let rx = center.x + half * 0.55;
            let ty = center.y - half * 0.55;
            let by = center.y + half * 0.55;
            painter.line_segment([pos2(lx, ty), pos2(rx, by)], stroke);
            arrowhead(painter, pos2(rx, by), vec2(1.0, 1.0), half * 0.42, color);
            painter.line_segment([pos2(lx, by), pos2(rx, ty)], stroke);
            arrowhead(painter, pos2(rx, ty), vec2(1.0, -1.0), half * 0.42, color);
        }
        Glyph::Repeat => {
            let rect = egui::Rect::from_center_size(center, vec2(half * 1.7, half * 1.15));
            painter.rect_stroke(rect, half * 0.45, stroke);
            arrowhead(
                painter,
                pos2(rect.center().x + half * 0.5, rect.top()),
                vec2(1.0, 0.0),
                half * 0.46,
                color,
            );
        }
        Glyph::Heart => {
            let r = half * 0.5;
            let lobe_y = center.y - half * 0.22;
            let lx = center.x - r * 0.85;
            let rx = center.x + r * 0.85;
            painter.circle_filled(pos2(lx, lobe_y), r, color);
            painter.circle_filled(pos2(rx, lobe_y), r, color);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(lx - r, lobe_y + r * 0.1),
                    pos2(rx + r, lobe_y + r * 0.1),
                    pos2(center.x, center.y + half * 0.9),
                ],
                color,
                Stroke::NONE,
            ));
        }
    }
}

/// Залитая стрелка-наконечник в точке `tip`, направленная вдоль `dir`.
pub(crate) fn arrowhead(painter: &egui::Painter, tip: Pos2, dir: Vec2, size: f32, color: Color32) {
    let dir = dir.normalized();
    let perp = vec2(-dir.y, dir.x);
    let back = tip - dir * size;
    painter.add(egui::Shape::convex_polygon(
        vec![tip, back + perp * size * 0.6, back - perp * size * 0.6],
        color,
        Stroke::NONE,
    ));
}
