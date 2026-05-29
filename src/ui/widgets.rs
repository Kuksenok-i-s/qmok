use egui::{pos2, vec2, Align, Color32, Sense, Stroke, Ui, Vec2};

use super::style::{draw_glyph, glow_circle, ACCENT_BRIGHT, Glyph, LIKE, MARQUEE_GAP, MARQUEE_SPEED, TEXT};

/// Подпись с горизонтальной прокруткой (marquee), если текст не влезает в `max_width`.
/// Ограничивает видимую ширину и плавно прокручивает длинное название по кругу.
pub(crate) fn marquee_label(ui: &mut Ui, text: &str, max_width: f32, font: egui::FontId, color: Color32) {
    let size = ui.fonts(|f| {
        f.layout_no_wrap(text.to_owned(), font.clone(), color)
            .size()
    });
    let visible_w = size.x.min(max_width).max(0.0);

    let (rect, _) = ui.allocate_exact_size(vec2(visible_w, size.y), Sense::hover());
    if ui.is_rect_visible(rect) {
        marquee_in_rect(ui, rect, text, font, color);
    }
}

/// Рисует текст внутри `rect` с обрезкой; при переполнении — бегущая строка.
pub(crate) fn marquee_in_rect(ui: &Ui, rect: egui::Rect, text: &str, font: egui::FontId, color: Color32) {
    let galley = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font, color));
    let text_w = galley.size().x;
    let y = rect.top() + (rect.height() - galley.size().y) * 0.5;
    let painter = ui.painter().with_clip_rect(rect);

    if text_w <= rect.width() + 0.5 {
        painter.galley(pos2(rect.left(), y), galley, color);
        return;
    }

    let period = text_w + MARQUEE_GAP;
    let offset = (ui.input(|i| i.time) as f32 * MARQUEE_SPEED).rem_euclid(period);
    painter.galley(pos2(rect.left() - offset, y), galley.clone(), color);
    painter.galley(pos2(rect.left() - offset + period, y), galley, color);
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_nanos(1_000_000_000 / 30));
}
/// Горизонтальный ряд фиксированной ширины `width`, центрируемый родителем
/// (внутри `top_down(Center)`). Кнопки центрируются по вертикали в высоте `height`.
pub(crate) fn centered_row(ui: &mut Ui, width: f32, height: f32, gap: f32, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(width, height),
        egui::Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing = vec2(gap, 0.0);
            add(ui);
        },
    );
}

/// Круглая «стеклянная» кнопка с векторной иконкой (транспорт, header).
pub(crate) fn glass_icon_button(ui: &mut Ui, glyph: Glyph, diameter: f32, primary: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }

    let painter = ui.painter();
    let center = rect.center();
    let radius = diameter * 0.5;

    let highlight = if response.is_pointer_button_down_on() {
        1.0
    } else if response.hovered() {
        0.7
    } else {
        0.0
    };

    // (A) Тёмная матовая подложка — гарантирует контраст на светлом фоне эффекта.
    let scrim_alpha =
        ((if primary { 165.0_f32 } else { 140.0 }) + highlight * 30.0).min(220.0) as u8;
    painter.circle_filled(
        center,
        radius,
        Color32::from_rgba_unmultiplied(10, 12, 18, scrim_alpha),
    );

    // Светлый блик-заливка поверх подложки сохраняет «стеклянный» вид.
    let fill_alpha = if primary {
        18.0 + highlight * 28.0
    } else {
        highlight * 32.0
    };
    if fill_alpha > 0.5 {
        painter.circle_filled(center, radius, Color32::from_white_alpha(fill_alpha as u8));
    }

    glow_circle(painter, center, radius, 1.5);

    let stroke_alpha =
        (130.0_f32 + highlight * 90.0 + if primary { 35.0 } else { 0.0 }).min(255.0) as u8;
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(
            1.5 + highlight * 0.5,
            Color32::from_white_alpha(stroke_alpha),
        ),
    );

    // (B) Тень под иконкой для дополнительного контраста, затем сама белая иконка.
    let half = radius * if primary { 0.44 } else { 0.42 };
    draw_glyph(
        painter,
        glyph,
        center + vec2(0.0, 1.5),
        half,
        Color32::from_black_alpha(150),
    );
    draw_glyph(painter, glyph, center, half, Color32::WHITE);

    response
}

/// Плоская иконочная кнопка без обводки (декор-ряд, мини-плеер).
pub(crate) fn flat_icon_button(ui: &mut Ui, glyph: Glyph, box_size: f32, active: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(box_size), Sense::click());
    if ui.is_rect_visible(rect) {
        let color = if glyph == Glyph::Heart && active {
            LIKE
        } else if active {
            ACCENT_BRIGHT
        } else if response.hovered() {
            TEXT
        } else {
            Color32::from_white_alpha(170)
        };
        let half = box_size * 0.28;
        // Тёмная тень под иконкой, чтобы плоские кнопки не терялись на светлом фоне.
        draw_glyph(
            ui.painter(),
            glyph,
            rect.center() + vec2(0.0, 1.2),
            half,
            Color32::from_black_alpha(140),
        );
        draw_glyph(ui.painter(), glyph, rect.center(), half, color);
    }
    response
}
