use std::f32::consts::TAU;
use std::path::PathBuf;

use egui::{
    pos2, vec2, Align, Color32, Context, Frame, Image, Margin, Pos2, RichText, Rounding, Sense,
    Stroke, Ui, Vec2,
};

use crate::core_protocol::NavMode;
use crate::cover_art::CoverArtCache;
use crate::player::Player;
use crate::settings::PlayerSettings;

const GLASS_FILL: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 28);
const GLASS_FILL_STRONG: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 45);
const GLASS_STROKE: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 55);
/// Тёмное матовое стекло для overlay: затемняет яркий фон, чтобы текст читался.
const SHEET_FILL: Color32 = Color32::from_rgba_premultiplied(10, 12, 18, 180);
const MINI_FILL: Color32 = Color32::from_rgba_premultiplied(22, 25, 34, 205);
const ACCENT: Color32 = Color32::from_rgb(120, 170, 210);
const ACCENT_BRIGHT: Color32 = Color32::from_rgb(180, 210, 240);
const TEXT: Color32 = Color32::from_rgb(245, 248, 255);
const TEXT_DIM: Color32 = Color32::from_rgba_premultiplied(235, 240, 255, 170);
const TEXT_FAINT: Color32 = Color32::from_rgba_premultiplied(225, 232, 255, 115);
const LIKE: Color32 = Color32::from_rgb(240, 130, 150);
const ROUNDING: f32 = 22.0;

// --- Размеры и отступы главного экрана ---
/// Максимальная ширина колонки контента (трек-инфо, ползунки, декор).
const CONTENT_WIDTH: f32 = 320.0;
/// Внутренние поля верхней/нижней панелей.
const PANEL_MARGIN: f32 = 18.0;
const COVER_DIAMETER: f32 = 240.0;
const HEADER_BUTTON: f32 = 38.0;
const TRANSPORT_PRIMARY: f32 = 88.0;
const TRANSPORT_SECONDARY: f32 = 60.0;
const TRANSPORT_GAP: f32 = 30.0;
const DECOR_TOGGLE: f32 = 44.0;
const CLOSE_BUTTON: f32 = 32.0;
const VOLUME_SLIDER_WIDTH: f32 = 130.0;
const VOLUME_SLIDER_HEIGHT: f32 = 18.0;
const PROGRESS_BAR_HEIGHT: f32 = 6.0;
const PROGRESS_BAR_RADIUS: f32 = 3.0;
const PROGRESS_HANDLE_RADIUS: f32 = 4.0;

// Вертикальный ритм между секциями.
const GAP_TIGHT: f32 = 4.0;
const GAP_SMALL: f32 = 10.0;
const GAP_MEDIUM: f32 = 18.0;
const GAP_LARGE: f32 = 28.0;

// Типографика.
const FONT_TITLE: f32 = 24.0;
const FONT_ARTIST: f32 = 15.0;
const FONT_HEADING: f32 = 16.0;
const FONT_BODY: f32 = 14.0;
const FONT_META: f32 = 12.0;
const FONT_SMALL: f32 = 11.0;

// Кольцо обложки.
const RING_RADIUS_FACTOR: f32 = 0.46;
const DISC_RADIUS_FACTOR: f32 = 0.34;
const RING_HANDLE_RADIUS: f32 = 8.0;
const RING_HIT_PAD: f32 = 14.0;
const RING_BG_WIDTH: f32 = 2.0;
const RING_ARC_WIDTH: f32 = 3.0;
const RING_ARC_SEGMENTS: usize = 64;
const COVER_PLACEHOLDER_FONT: f32 = 36.0;
const COVER_PULSE_GAIN: f32 = 4.0;

// Мягкое свечение вокруг границ: затухающие обводки, расходящиеся на ~GLOW_SPREAD px.
const GLOW_SPREAD: f32 = 5.0;
const GLOW_LAYERS: [(f32, u8); 3] = [(2.0, 16), (1.2, 28), (0.5, 42)];

// Бегущая строка для длинных названий.
const MARQUEE_SPEED: f32 = 28.0;
const MARQUEE_GAP: f32 = 36.0;
const QUEUE_ROW_HEIGHT: f32 = 30.0;

// Overlay очереди.
const QUEUE_OVERLAY_HEIGHT_FRACTION: f32 = 0.74;
const QUEUE_OVERLAY_ANIM: f32 = 0.34;
/// Torrent-панель — компактный bottom sheet, не перекрывает транспорт и Repeat.
const TORRENT_OVERLAY_HEIGHT_FRACTION: f32 = 0.48;
const TORRENT_ROW_BASE_HEIGHT: f32 = 108.0;
const TORRENT_FILE_LINE_HEIGHT: f32 = 16.0;
const TORRENT_FILES_PREVIEW_MAX: usize = 5;

// Мини-плеер в overlay (текущий трек + транспорт + прогресс).
const MINI_PLAYER_HEIGHT: f32 = 96.0;
const MINI_COVER: f32 = 46.0;
const MINI_ICON: f32 = 30.0;

/// Декоративные переключатели без логики в core.
pub struct DecorativeToggles {
    pub shuffle_on: bool,
    pub repeat_on: bool,
}

/// Состояние скрытого torrent UI (easter egg: 7× Repeat).
pub struct TorrentUiState {
    pub unlock_clicks: u8,
    pub unlock_last_click: Option<std::time::Instant>,
    /// Разблокировано в этой сессии (до обновления snapshot из core).
    pub unlocked_local: bool,
    pub overlay_open: bool,
    pub magnet_input: String,
    pub overwrite_files: bool,
    pub history_expanded: bool,
}

impl TorrentUiState {
    pub fn new() -> Self {
        Self {
            unlock_clicks: 0,
            unlock_last_click: None,
            unlocked_local: false,
            overlay_open: false,
            magnet_input: String::new(),
            overwrite_files: false,
            history_expanded: true,
        }
    }
}

const UNLOCK_CLICKS_REQUIRED: u8 = 7;
const UNLOCK_CLICK_RESET_SECS: f64 = 5.0;

/// Флаги действий UI, собираемые за один кадр отрисовки.
pub struct UiActions {
    pub open_media: bool,
    pub open_torrent_file: bool,
    pub pick_download_dir: bool,
}

/// Применяет glassmorphism-тему egui поверх WGSL-фона.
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

fn panel_frame() -> Frame {
    Frame::none().inner_margin(Margin::symmetric(PANEL_MARGIN, PANEL_MARGIN))
}

fn glow_color(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(180, 210, 240, alpha)
}

/// Свечение вокруг круглой границы: несколько затухающих обводок поверх `base_width`.
fn glow_circle(painter: &egui::Painter, center: Pos2, radius: f32, base_width: f32) {
    for (extra, alpha) in GLOW_LAYERS {
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(base_width + GLOW_SPREAD * extra, glow_color(alpha)),
        );
    }
}

/// Подпись с горизонтальной прокруткой (marquee), если текст не влезает в `max_width`.
/// Ограничивает видимую ширину и плавно прокручивает длинное название по кругу.
fn marquee_label(ui: &mut Ui, text: &str, max_width: f32, font: egui::FontId, color: Color32) {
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
fn marquee_in_rect(ui: &Ui, rect: egui::Rect, text: &str, font: egui::FontId, color: Color32) {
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

/// Свечение вокруг прямоугольной границы (панель, мини-плеер).
fn glow_rect(painter: &egui::Painter, rect: egui::Rect, rounding: Rounding, base_width: f32) {
    for (extra, alpha) in GLOW_LAYERS {
        painter.rect_stroke(
            rect,
            rounding,
            Stroke::new(base_width + GLOW_SPREAD * extra, glow_color(alpha)),
        );
    }
}

/// Горизонтальный ряд фиксированной ширины `width`, центрируемый родителем
/// (внутри `top_down(Center)`). Кнопки центрируются по вертикали в высоте `height`.
fn centered_row(ui: &mut Ui, width: f32, height: f32, gap: f32, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(width, height),
        egui::Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing = vec2(gap, 0.0);
            add(ui);
        },
    );
}

/// Рисует UI поверх визуального эффекта: экран Now Playing и overlay очереди.
///
/// Раскладка: header сверху, транспорт/обложка по центру, прогресс/громкость снизу.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    ctx: &Context,
    settings: &mut PlayerSettings,
    player: &mut Player,
    queue_overlay_open: &mut bool,
    actions: &mut UiActions,
    decorative: &mut DecorativeToggles,
    cover_art: &mut CoverArtCache,
    torrent_ui: &mut TorrentUiState,
) {
    if player.torrent_unlocked() {
        torrent_ui.unlocked_local = true;
    }

    let queue_progress = ctx.animate_bool_with_time(
        egui::Id::new("queue_overlay"),
        *queue_overlay_open,
        QUEUE_OVERLAY_ANIM,
    );
    let queue_eased = ease_out_cubic(queue_progress);
    let torrent_progress = ctx.animate_bool_with_time(
        egui::Id::new("torrent_overlay"),
        torrent_ui.overlay_open,
        QUEUE_OVERLAY_ANIM,
    );
    let torrent_eased = ease_out_cubic(torrent_progress);

    let torrent_overlay_visible = torrent_ui.overlay_open || torrent_eased > 0.001;

    let overlay_active = *queue_overlay_open || queue_eased > 0.001;

    let enabled = !overlay_active;
    let main_opacity = 1.0 - queue_eased;

    egui::TopBottomPanel::top("qmok_header")
        .frame(panel_frame())
        .show_separator_line(false)
        .show(ctx, |ui| {
            ui.set_opacity(main_opacity);
            ui.add_enabled_ui(enabled, |ui| {
                draw_header(ui, player, queue_overlay_open, actions);
            });
        });

    egui::TopBottomPanel::bottom("qmok_controls")
        .frame(panel_frame())
        .show_separator_line(false)
        .show(ctx, |ui| {
            ui.set_opacity(main_opacity);
            ui.add_enabled_ui(enabled, |ui| {
                draw_bottom_controls(ui, player);
            });
        });

    if torrent_overlay_visible {
        let sheet_height =
            ctx.screen_rect().height() * TORRENT_OVERLAY_HEIGHT_FRACTION * torrent_eased;
        if sheet_height > 1.0 {
            egui::TopBottomPanel::bottom("torrent_overlay")
                .exact_height(sheet_height)
                .frame(
                    Frame::none()
                        .fill(SHEET_FILL)
                        .stroke(Stroke::new(1.0, GLASS_STROKE))
                        .rounding(Rounding {
                            nw: ROUNDING,
                            ne: ROUNDING,
                            sw: 0.0,
                            se: 0.0,
                        })
                        .inner_margin(Margin::symmetric(GAP_LARGE * 0.7, GAP_MEDIUM)),
                )
                .show_separator_line(false)
                .show(ctx, |ui| {
                    ui.set_opacity(torrent_eased);
                    draw_torrent_sheet(ui, player, torrent_ui, actions);
                });
        }
    }

    egui::CentralPanel::default()
        .frame(Frame::none())
        .show(ctx, |ui| {
            ui.set_opacity(main_opacity);
            ui.add_enabled_ui(enabled, |ui| {
                draw_now_playing(
                    ui,
                    ctx,
                    player,
                    settings,
                    decorative,
                    queue_overlay_open,
                    cover_art,
                    torrent_ui,
                );
            });
        });

    if overlay_active && (queue_eased > 0.001 || *queue_overlay_open) {
        draw_queue_overlay(ctx, player, queue_eased, queue_overlay_open, cover_art);
    }
}

/// Сглаживание ease-out cubic для максимально плавного появления overlay.
fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Центральный блок: обложка, заголовок/исполнитель, транспорт, декор —
/// собран в одну вертикально центрированную колонку.
#[allow(clippy::too_many_arguments)]
fn draw_now_playing(
    ui: &mut Ui,
    ctx: &Context,
    player: &mut Player,
    settings: &PlayerSettings,
    decorative: &mut DecorativeToggles,
    queue_overlay_open: &mut bool,
    cover_art: &mut CoverArtCache,
    torrent_ui: &mut TorrentUiState,
) {
    ui.allocate_ui_with_layout(
        ui.available_size(),
        egui::Layout::top_down(Align::Center).with_main_align(Align::Center),
        |ui| {
            draw_cover_ring(ui, ctx, player, cover_art);

            ui.add_space(GAP_LARGE);
            draw_track_info(ui, player, settings, queue_overlay_open);

            ui.add_space(GAP_LARGE);
            draw_transport_row(ui, player);

            ui.add_space(GAP_LARGE);
            draw_decorative_row(ui, player, decorative, torrent_ui);
        },
    );
}

fn draw_header(
    ui: &mut Ui,
    player: &mut Player,
    queue_overlay_open: &mut bool,
    actions: &mut UiActions,
) {
    // Кнопка выбора файла — на левом краю; очередь — на правом.
    ui.horizontal(|ui| {
        if glass_icon_button(ui, Glyph::Open, HEADER_BUTTON, false).clicked() {
            actions.open_media = true;
        }
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if glass_icon_button(ui, Glyph::Queue, HEADER_BUTTON, false).clicked() {
                let opening = !*queue_overlay_open;
                *queue_overlay_open = opening;
                if opening {
                    player.refresh_library_albums();
                }
            }
        });
    });

    ui.add_space(GAP_TIGHT);
    ui.vertical_centered(|ui| {
        draw_status(ui, player);
    });
}

fn draw_status(ui: &mut Ui, player: &Player) {
    let (label, color) = if player.time.playing {
        (
            if player.has_track() {
                "Playing"
            } else {
                "Live"
            },
            ACCENT_BRIGHT,
        )
    } else {
        ("Paused", TEXT_DIM)
    };

    ui.label(RichText::new(label).color(color).size(FONT_META));
}

fn draw_bottom_controls(ui: &mut Ui, player: &mut Player) {
    ui.vertical_centered(|ui| {
        ui.set_max_width(CONTENT_WIDTH);
        draw_progress_bar(ui, player);
        ui.add_space(GAP_SMALL);
        draw_volume_control(ui, player);
    });
}

fn draw_cover_ring(ui: &mut Ui, ctx: &Context, player: &mut Player, cover_art: &mut CoverArtCache) {
    let diameter = COVER_DIAMETER;
    let (rect, response) =
        ui.allocate_exact_size(vec2(diameter, diameter), Sense::click_and_drag());
    if !ui.is_rect_visible(rect) {
        return;
    }

    let painter = ui.painter();
    let center = rect.center();
    let audio = player.audio_level();
    let disc_radius = diameter * DISC_RADIUS_FACTOR;
    let ring_radius = diameter * RING_RADIUS_FACTOR;

    let duration = player.duration();
    let mut fraction = if duration > 0.0 {
        (player.display_position() / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let end_angle = -TAU * 0.25 + fraction * TAU;
    let handle = pos2(
        center.x + ring_radius * end_angle.cos(),
        center.y + ring_radius * end_angle.sin(),
    );

    if duration > 0.0 {
        if let Some(pointer) = response.interact_pointer_pos() {
            let on_ring = ring_hit(center, pointer, disc_radius, ring_radius, RING_HIT_PAD);
            let on_handle = (pointer - handle).length() <= RING_HANDLE_RADIUS + RING_HIT_PAD;
            let ring_drag = ui.ctx().is_being_dragged(response.id);
            let seeking = on_ring || on_handle || ring_drag;

            if response.dragged() && seeking {
                fraction = pointer_angle_fraction(center, pointer);
                player.scrub_to(fraction * duration);
            } else if (response.clicked() && seeking) || (response.drag_stopped() && ring_drag) {
                fraction = pointer_angle_fraction(center, pointer);
                player.seek_fraction(fraction);
            }
        }
    }

    // Пересчёт после scrub/seek
    fraction = if duration > 0.0 {
        (player.display_position() / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let end_angle = -TAU * 0.25 + fraction * TAU;
    let handle = pos2(
        center.x + ring_radius * end_angle.cos(),
        center.y + ring_radius * end_angle.sin(),
    );

    // Внешнее кольцо (фон) со свечением
    glow_circle(painter, center, ring_radius, RING_BG_WIDTH);
    painter.circle_stroke(
        center,
        ring_radius,
        Stroke::new(
            RING_BG_WIDTH,
            Color32::from_rgba_premultiplied(255, 255, 255, 45),
        ),
    );

    // Дуга прогресса
    if fraction > 0.001 {
        let arc_points = arc_points(
            center,
            ring_radius,
            -TAU * 0.25,
            fraction * TAU,
            RING_ARC_SEGMENTS,
        );
        if arc_points.len() >= 2 {
            painter.add(egui::Shape::line(
                arc_points,
                Stroke::new(RING_ARC_WIDTH, Color32::WHITE),
            ));
        }
    }

    painter.circle_filled(handle, RING_HANDLE_RADIUS, Color32::WHITE);
    if response.hovered() || response.dragged() {
        painter.circle_stroke(
            handle,
            RING_HANDLE_RADIUS + 3.0,
            Stroke::new(1.0, Color32::from_rgba_premultiplied(255, 255, 255, 120)),
        );
    }

    let disc_size = disc_radius * 2.0;
    let disc_rect = egui::Rect::from_center_size(center, Vec2::splat(disc_size));
    let cover_texture = cover_art
        .texture(ctx, player.track_path().as_deref())
        .map(|tex| tex.id());

    if let Some(texture_id) = cover_texture {
        ui.put(
            disc_rect,
            Image::new((texture_id, disc_rect.size()))
                .rounding(Rounding::same(disc_radius))
                .sense(Sense::hover()),
        );
    } else {
        let pulse = audio * COVER_PULSE_GAIN;
        painter.circle_filled(
            center,
            disc_radius + pulse,
            Color32::from_rgba_premultiplied(255, 255, 255, 12),
        );
        painter.circle_stroke(
            center,
            disc_radius,
            Stroke::new(1.0, Color32::from_rgba_premultiplied(255, 255, 255, 50)),
        );
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            "♪",
            egui::FontId::proportional(COVER_PLACEHOLDER_FONT),
            Color32::from_rgba_premultiplied(255, 255, 255, 120),
        );
    }
}

fn ring_hit(center: Pos2, pointer: Pos2, disc_radius: f32, ring_radius: f32, pad: f32) -> bool {
    let dist = (pointer - center).length();
    dist >= disc_radius && dist <= ring_radius + pad
}

fn pointer_angle_fraction(center: Pos2, pointer: Pos2) -> f32 {
    let dx = pointer.x - center.x;
    let dy = pointer.y - center.y;
    let angle = dy.atan2(dx);
    let start = -TAU * 0.25;
    (angle - start).rem_euclid(TAU) / TAU
}

fn arc_points(center: Pos2, radius: f32, start: f32, sweep: f32, segments: usize) -> Vec<Pos2> {
    let segments = segments.max(2);
    (0..=segments)
        .map(|i| {
            let t = start + sweep * (i as f32 / segments as f32);
            pos2(center.x + radius * t.cos(), center.y + radius * t.sin())
        })
        .collect()
}

fn draw_track_info(
    ui: &mut Ui,
    player: &mut Player,
    settings: &PlayerSettings,
    queue_overlay_open: &mut bool,
) {
    ui.vertical_centered(|ui| {
        ui.set_max_width(CONTENT_WIDTH);
        let max_w = ui.available_width().min(CONTENT_WIDTH);
        marquee_label(
            ui,
            &player.display_title(),
            max_w,
            egui::FontId::proportional(FONT_TITLE),
            TEXT,
        );

        if let Some(artist) = player.track_artist() {
            ui.add_space(GAP_TIGHT);
            marquee_label(
                ui,
                &artist,
                max_w,
                egui::FontId::proportional(FONT_ARTIST),
                TEXT_DIM,
            );
        }

        ui.add_space(GAP_TIGHT);
        let queue = player.queue_label();
        let meta = if queue.is_empty() {
            format!("{} · {}", player.nav_mode_label(), settings.effect.name())
        } else {
            format!(
                "{} · {} · {}",
                player.nav_mode_label(),
                queue,
                settings.effect.name()
            )
        };

        let response = ui.add(
            egui::Label::new(RichText::new(meta).color(TEXT_FAINT).size(FONT_META))
                .sense(Sense::click()),
        );
        if response.clicked() {
            player.refresh_library_albums();
            *queue_overlay_open = true;
        }
    });
}

fn draw_transport_row(ui: &mut Ui, player: &mut Player) {
    let row_width = TRANSPORT_SECONDARY * 2.0 + TRANSPORT_PRIMARY + TRANSPORT_GAP * 2.0;
    centered_row(ui, row_width, TRANSPORT_PRIMARY, TRANSPORT_GAP, |ui| {
        if glass_icon_button(ui, Glyph::Prev, TRANSPORT_SECONDARY, false).clicked() {
            player.prev_track();
        }

        if player.time.playing {
            if glass_icon_button(ui, Glyph::Pause, TRANSPORT_PRIMARY, true).clicked() {
                player.pause();
            }
        } else if glass_icon_button(ui, Glyph::Play, TRANSPORT_PRIMARY, true).clicked() {
            player.play();
        }

        if glass_icon_button(ui, Glyph::Next, TRANSPORT_SECONDARY, false).clicked() {
            player.next_track();
        }
    });
}

/// Декоративные переключатели; Repeat — easter egg для torrent UI.
fn draw_decorative_row(
    ui: &mut Ui,
    player: &mut Player,
    decorative: &mut DecorativeToggles,
    torrent_ui: &mut TorrentUiState,
) {
    let row_width = ui.available_width().min(CONTENT_WIDTH);
    ui.allocate_ui_with_layout(
        vec2(row_width, DECOR_TOGGLE),
        egui::Layout::left_to_right(Align::Center),
        |ui| {
            ui.columns(3, |cols| {
                cols[0].vertical_centered(|ui| {
                    if flat_icon_button(ui, Glyph::Shuffle, DECOR_TOGGLE, decorative.shuffle_on)
                        .clicked()
                    {
                        decorative.shuffle_on = !decorative.shuffle_on;
                    }
                });
                cols[1].vertical_centered(|ui| {
                    if flat_icon_button(ui, Glyph::Heart, DECOR_TOGGLE, player.track_liked())
                        .clicked()
                        && player.has_track()
                    {
                        player.toggle_track_like();
                    }
                });
                cols[2].vertical_centered(|ui| {
                    if flat_icon_button(ui, Glyph::Repeat, DECOR_TOGGLE, decorative.repeat_on)
                        .clicked()
                    {
                        handle_repeat_click(player, torrent_ui, decorative);
                    }
                });
            });
        },
    );
}

fn torrent_feature_unlocked(player: &Player, torrent_ui: &TorrentUiState) -> bool {
    torrent_ui.unlocked_local || player.torrent_unlocked()
}

fn handle_repeat_click(
    player: &mut Player,
    torrent_ui: &mut TorrentUiState,
    decorative: &mut DecorativeToggles,
) {
    decorative.repeat_on = !decorative.repeat_on;

    let now = std::time::Instant::now();
    if let Some(last) = torrent_ui.unlock_last_click {
        if now.duration_since(last).as_secs_f64() > UNLOCK_CLICK_RESET_SECS {
            torrent_ui.unlock_clicks = 0;
        }
    }
    torrent_ui.unlock_last_click = Some(now);

    torrent_ui.unlock_clicks = torrent_ui.unlock_clicks.saturating_add(1);
    if torrent_ui.unlock_clicks < UNLOCK_CLICKS_REQUIRED {
        return;
    }

    torrent_ui.unlock_clicks = 0;
    if !torrent_feature_unlocked(player, torrent_ui) {
        player.set_torrent_unlocked(true);
        torrent_ui.unlocked_local = true;
    }
    if !torrent_ui.overlay_open {
        torrent_ui.overlay_open = true;
    }
}

fn draw_torrent_sheet(
    ui: &mut Ui,
    player: &mut Player,
    torrent_ui: &mut TorrentUiState,
    actions: &mut UiActions,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Family downloads")
                .color(TEXT)
                .size(FONT_HEADING)
                .strong(),
        );
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if glass_icon_button(ui, Glyph::Close, CLOSE_BUTTON, false).clicked() {
                torrent_ui.overlay_open = false;
            }
        });
    });

    let entries = player.torrent_entries();
    let history = player.torrent_history();
    if entries.iter().any(|entry| entry.state.is_connecting())
        || history.iter().any(|h| {
            matches!(
                h.verify_status,
                crate::torrent_protocol::TorrentVerifyStatus::Verifying { .. }
            )
        })
    {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
    }

    let scroll_height = ui.available_height().max(0.0);
    let mut remove_hash: Option<String> = None;
    let mut pause_hash: Option<String> = None;
    let mut resume_active_hash: Option<String> = None;
    let mut verify_hash: Option<String> = None;
    let mut resume_hash: Option<String> = None;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .max_height(scroll_height)
        .show(ui, |ui| {
            ui.add_space(GAP_SMALL);
            ui.label(
                RichText::new("Magnet or .torrent — audio and cover art only")
                    .color(TEXT_DIM)
                    .size(FONT_META),
            );
            ui.add_space(GAP_SMALL);

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Magnet link").color(TEXT_DIM).size(FONT_META));
                    ui.add(
                        egui::TextEdit::multiline(&mut torrent_ui.magnet_input)
                            .desired_width(ui.available_width() - 88.0)
                            .desired_rows(2)
                            .hint_text("magnet:?xt=urn:btih:…"),
                    );
                });
                ui.add_space(GAP_TIGHT);
                ui.vertical_centered(|ui| {
                    ui.add_space(16.0);
                    if ui.button(RichText::new("Add").color(TEXT)).clicked() {
                        let magnet = torrent_ui.magnet_input.trim().to_string();
                        if !magnet.is_empty() {
                            player.add_magnet(magnet, torrent_ui.overwrite_files);
                            torrent_ui.magnet_input.clear();
                        }
                    }
                });
            });

            ui.add_space(GAP_TIGHT);
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut torrent_ui.overwrite_files,
                    RichText::new("Replace if already in list")
                        .color(TEXT_DIM)
                        .size(FONT_META),
                );
            });
            ui.add_space(GAP_TIGHT);
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new("Open .torrent").color(TEXT))
                    .clicked()
                {
                    actions.open_torrent_file = true;
                }
            });

            ui.add_space(GAP_SMALL);
            let download_dir = player.torrent_download_dir();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Save to:").color(TEXT_DIM).size(FONT_META));
                ui.label(
                    RichText::new(download_dir.display().to_string())
                        .color(TEXT)
                        .size(FONT_SMALL),
                );
                if ui.button(RichText::new("Change…").color(TEXT)).clicked() {
                    actions.pick_download_dir = true;
                }
            });

            ui.add_space(GAP_SMALL);

            if !history.is_empty() {
                ui.collapsing(
                    RichText::new(format!("Previous downloads ({})", history.len()))
                        .color(TEXT_DIM)
                        .size(FONT_META),
                    |ui| {
                        torrent_ui.history_expanded = true;
                        for item in &history {
                            if let Some(action) = draw_torrent_history_row(ui, item) {
                                match action {
                                    TorrentHistoryAction::Verify => {
                                        verify_hash = Some(item.info_hash.clone());
                                    }
                                    TorrentHistoryAction::Resume => {
                                        resume_hash = Some(item.info_hash.clone());
                                    }
                                }
                            }
                        }
                    },
                );
                if torrent_ui.history_expanded {
                    ui.add_space(GAP_TIGHT);
                }
            }

            ui.label(
                RichText::new("Active downloads")
                    .color(TEXT_DIM)
                    .size(FONT_META),
            );
            ui.add_space(GAP_TIGHT);
            if entries.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(GAP_LARGE);
                    ui.label(
                        RichText::new("No downloads yet")
                            .color(TEXT_DIM)
                            .size(FONT_BODY),
                    );
                });
            } else {
                for entry in &entries {
                    if let Some(action) = draw_torrent_row(ui, entry) {
                        match action {
                            TorrentRowAction::Remove => {
                                remove_hash = Some(entry.info_hash.clone());
                            }
                            TorrentRowAction::Pause => {
                                pause_hash = Some(entry.info_hash.clone());
                            }
                            TorrentRowAction::Resume => {
                                resume_active_hash = Some(entry.info_hash.clone());
                            }
                        }
                    }
                }
            }
        });

    if let Some(info_hash) = verify_hash {
        player.verify_torrent_history(info_hash);
    }
    if let Some(info_hash) = resume_hash {
        player.resume_torrent_history(info_hash);
    }
    if let Some(info_hash) = remove_hash {
        player.remove_torrent(info_hash);
    }
    if let Some(info_hash) = pause_hash {
        player.pause_torrent(info_hash);
    }
    if let Some(info_hash) = resume_active_hash {
        player.resume_torrent(info_hash);
    }
}

enum TorrentRowAction {
    Remove,
    Pause,
    Resume,
}

enum TorrentHistoryAction {
    Verify,
    Resume,
}

fn draw_torrent_history_row(
    ui: &mut Ui,
    entry: &crate::torrent_protocol::TorrentHistoryEntry,
) -> Option<TorrentHistoryAction> {
    let mut action = None;
    let verify_when = entry
        .last_verified_at
        .map(format_history_when)
        .unwrap_or_else(|| "never".to_string());
    ui.allocate_ui(vec2(ui.available_width(), 88.0), |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let title_width = (ui.available_width() - 148.0).max(80.0);
                marquee_label(
                    ui,
                    &entry.name,
                    title_width,
                    egui::FontId::proportional(FONT_BODY),
                    TEXT,
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if entry.has_metadata
                        && ui
                            .button(RichText::new("Resume").color(TEXT).size(FONT_SMALL))
                            .clicked()
                    {
                        action = Some(TorrentHistoryAction::Resume);
                    }
                    if entry.has_metadata
                        && ui
                            .button(RichText::new("Verify").color(TEXT).size(FONT_SMALL))
                            .clicked()
                    {
                        action = Some(TorrentHistoryAction::Verify);
                    }
                });
            });
            ui.label(
                RichText::new(format!(
                    "hash {} · {} audio · {} · last verify {} · {}",
                    short_hash(&entry.info_hash),
                    entry.audio_file_count(),
                    format_bytes(entry.total_bytes),
                    verify_when,
                    verify_status_label(&entry.verify_status),
                ))
                .color(TEXT_FAINT)
                .size(FONT_SMALL),
            );
            if !entry.output_dir.as_os_str().is_empty() {
                ui.label(
                    RichText::new(format!("→ {}", entry.output_dir.display()))
                        .color(TEXT_FAINT)
                        .size(FONT_SMALL),
                );
            }
            if let crate::torrent_protocol::TorrentVerifyStatus::Verifying { progress } =
                &entry.verify_status
            {
                let (rect, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), PROGRESS_BAR_HEIGHT),
                    Sense::hover(),
                );
                let painter = ui.painter();
                painter.rect_filled(rect, PROGRESS_BAR_RADIUS, GLASS_FILL);
                let fill = egui::Rect::from_min_max(
                    rect.min,
                    pos2(
                        rect.min.x + rect.width() * progress.clamp(0.0, 1.0),
                        rect.max.y,
                    ),
                );
                painter.rect_filled(fill, PROGRESS_BAR_RADIUS, ACCENT);
            } else if let crate::torrent_protocol::TorrentVerifyStatus::Failed(msg) =
                &entry.verify_status
            {
                ui.label(
                    RichText::new(msg)
                        .color(Color32::from_rgb(240, 130, 150))
                        .size(FONT_SMALL),
                );
            } else if !entry.has_metadata {
                ui.label(
                    RichText::new("No .torrent saved — re-add once to verify or resume")
                        .color(TEXT_DIM)
                        .size(FONT_SMALL),
                );
            }
        });
    });
    action
}

fn verify_status_label(status: &crate::torrent_protocol::TorrentVerifyStatus) -> String {
    match status {
        crate::torrent_protocol::TorrentVerifyStatus::Verifying { progress } => {
            format!("verifying {:.0}%", progress * 100.0)
        }
        other => other.label().to_string(),
    }
}

fn format_history_when(secs: u64) -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(secs);
    let age = now.saturating_sub(secs);
    if age < 60 {
        "just now".to_string()
    } else if age < 3600 {
        format!("{} min ago", age / 60)
    } else if age < 86_400 {
        format!("{} h ago", age / 3600)
    } else {
        format!("{} d ago", age / 86_400)
    }
}

fn draw_torrent_row(
    ui: &mut Ui,
    entry: &crate::torrent_protocol::TorrentEntry,
) -> Option<TorrentRowAction> {
    let mut action = None;
    let connecting = entry.state.is_connecting();
    let can_pause = matches!(
        entry.state,
        crate::torrent_protocol::TorrentState::Downloading
            | crate::torrent_protocol::TorrentState::Seeding
    );
    let can_resume = matches!(entry.state, crate::torrent_protocol::TorrentState::Paused);
    let row_height = torrent_row_height(entry);
    ui.allocate_ui(vec2(ui.available_width(), row_height), |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let controls_width = if can_pause || can_resume { 88.0 } else { 44.0 };
                let title_width = (ui.available_width() - controls_width - 40.0).max(80.0);
                marquee_label(
                    ui,
                    &entry.name,
                    title_width,
                    egui::FontId::proportional(FONT_BODY),
                    TEXT,
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if glass_icon_button(ui, Glyph::Close, CLOSE_BUTTON, false).clicked() {
                        action = Some(TorrentRowAction::Remove);
                    }
                    if can_pause
                        && glass_icon_button(ui, Glyph::Pause, CLOSE_BUTTON, false).clicked()
                    {
                        action = Some(TorrentRowAction::Pause);
                    }
                    if can_resume
                        && glass_icon_button(ui, Glyph::Play, CLOSE_BUTTON, false).clicked()
                    {
                        action = Some(TorrentRowAction::Resume);
                    }
                    let pct = if connecting {
                        "…".to_string()
                    } else {
                        format!("{:.0}%", entry.progress * 100.0)
                    };
                    ui.label(RichText::new(pct).color(TEXT_DIM).size(FONT_META));
                });
            });

            if !entry.info_hash.starts_with("pending-")
                && !entry.info_hash.starts_with("pending-file-")
            {
                ui.label(
                    RichText::new(format!(
                        "hash {} · {} audio · {} covers · {} selected",
                        short_hash(&entry.info_hash),
                        entry.audio_file_count(),
                        entry.image_file_count(),
                        entry.files.len(),
                    ))
                    .color(TEXT_FAINT)
                    .size(FONT_SMALL),
                );
            } else if !entry.files.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "{} audio · {} covers · {} selected",
                        entry.audio_file_count(),
                        entry.image_file_count(),
                        entry.files.len(),
                    ))
                    .color(TEXT_FAINT)
                    .size(FONT_SMALL),
                );
            }

            if !connecting && entry.total_bytes > 0 {
                ui.label(
                    RichText::new(format!(
                        "{} / {} · up {} · ratio {:.2}",
                        format_bytes(entry.downloaded_bytes),
                        format_bytes(entry.total_bytes),
                        format_bytes(entry.uploaded_bytes),
                        ratio_value(entry.uploaded_bytes, entry.downloaded_bytes),
                    ))
                    .color(TEXT_DIM)
                    .size(FONT_SMALL),
                );
            }

            if !connecting && !entry.output_dir.as_os_str().is_empty() {
                ui.label(
                    RichText::new(format!("→ {}", entry.output_dir.display()))
                        .color(TEXT_FAINT)
                        .size(FONT_SMALL),
                );
            }

            ui.horizontal(|ui| {
                if let Some(stage) = entry.state.connect_stage() {
                    ui.label(RichText::new(stage).color(ACCENT_BRIGHT).size(FONT_SMALL));
                } else {
                    ui.label(
                        RichText::new(entry.state.label())
                            .color(TEXT_DIM)
                            .size(FONT_SMALL),
                    );
                }
                if entry.download_speed > 0 || entry.upload_speed > 0 {
                    ui.label(
                        RichText::new(format!(
                            "↓ {} ↑ {}",
                            format_bytes_per_sec(entry.download_speed),
                            format_bytes_per_sec(entry.upload_speed),
                        ))
                        .color(TEXT_FAINT)
                        .size(FONT_SMALL),
                    );
                }
                if let Some(eta) = &entry.eta_label {
                    ui.label(
                        RichText::new(format!("eta {eta}"))
                            .color(TEXT_FAINT)
                            .size(FONT_SMALL),
                    );
                }
            });

            if let Some(error) = entry.state.error_message() {
                ui.label(
                    RichText::new(error)
                        .color(Color32::from_rgb(240, 130, 150))
                        .size(FONT_SMALL),
                );
            } else if !entry.files.is_empty() {
                draw_torrent_files(ui, &entry.files);
            }

            let progress = entry.progress.clamp(0.0, 1.0);
            let (rect, _) = ui.allocate_exact_size(
                vec2(ui.available_width(), PROGRESS_BAR_HEIGHT),
                Sense::hover(),
            );
            let painter = ui.painter();
            painter.rect_filled(rect, PROGRESS_BAR_RADIUS, GLASS_FILL);
            if connecting {
                let t = ui.ctx().input(|input| input.time) as f32;
                let pulse = ((t * 1.8).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                let fill_w = rect.width() * (0.18 + pulse * 0.22);
                let travel = (t * 0.55).fract();
                let mut fill_min_x = rect.min.x + (rect.width() - fill_w) * travel;
                fill_min_x = fill_min_x.min(rect.max.x - fill_w);
                let fill = egui::Rect::from_min_max(
                    pos2(fill_min_x, rect.min.y),
                    pos2(fill_min_x + fill_w, rect.max.y),
                );
                painter.rect_filled(fill, PROGRESS_BAR_RADIUS, ACCENT);
            } else if progress > 0.0 {
                let fill = egui::Rect::from_min_max(
                    rect.min,
                    pos2(rect.min.x + rect.width() * progress, rect.max.y),
                );
                painter.rect_filled(fill, PROGRESS_BAR_RADIUS, ACCENT);
            }
        });
    });
    ui.add_space(GAP_TIGHT);
    action
}

fn torrent_row_height(entry: &crate::torrent_protocol::TorrentEntry) -> f32 {
    let mut height = TORRENT_ROW_BASE_HEIGHT;
    if !entry.files.is_empty() {
        let shown = entry.files.len().min(TORRENT_FILES_PREVIEW_MAX);
        let extra = usize::from(entry.files.len() > TORRENT_FILES_PREVIEW_MAX);
        height += (shown + extra) as f32 * TORRENT_FILE_LINE_HEIGHT;
    }
    height
}

fn draw_torrent_files(ui: &mut Ui, files: &[crate::torrent_protocol::TorrentFileEntry]) {
    for file in files.iter().take(TORRENT_FILES_PREVIEW_MAX) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(file.kind.label())
                    .color(
                        if file.kind == crate::torrent_protocol::TorrentFileKind::Audio {
                            ACCENT_BRIGHT
                        } else {
                            TEXT_DIM
                        },
                    )
                    .size(FONT_SMALL),
            );
            let name_width = (ui.available_width() - 72.0).max(60.0);
            marquee_label(
                ui,
                &file.name,
                name_width,
                egui::FontId::proportional(FONT_SMALL),
                TEXT_FAINT,
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format_bytes(file.size_bytes))
                        .color(TEXT_FAINT)
                        .size(FONT_SMALL),
                );
            });
        });
    }
    if files.len() > TORRENT_FILES_PREVIEW_MAX {
        ui.label(
            RichText::new(format!(
                "+{} more files",
                files.len() - TORRENT_FILES_PREVIEW_MAX
            ))
            .color(TEXT_FAINT)
            .size(FONT_SMALL),
        );
    }
}

fn short_hash(hash: &str) -> String {
    hash.chars().take(8).collect()
}

fn ratio_value(uploaded: u64, downloaded: u64) -> f64 {
    if downloaded == 0 {
        0.0
    } else {
        uploaded as f64 / downloaded as f64
    }
}

fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * KIB;
    const GIB: f64 = 1024.0 * MIB;
    if bytes as f64 >= GIB {
        format!("{:.1} GiB", bytes as f64 / GIB)
    } else if bytes as f64 >= MIB {
        format!("{:.1} MiB", bytes as f64 / MIB)
    } else if bytes as f64 >= KIB {
        format!("{:.0} KiB", bytes as f64 / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn format_bytes_per_sec(bps: u64) -> String {
    if bps >= 1024 * 1024 {
        format!("{:.1} MiB/s", bps as f64 / (1024.0 * 1024.0))
    } else if bps >= 1024 {
        format!("{:.0} KiB/s", bps / 1024)
    } else {
        format!("{bps} B/s")
    }
}

fn draw_queue_overlay(
    ctx: &Context,
    player: &mut Player,
    eased: f32,
    queue_overlay_open: &mut bool,
    cover_art: &mut CoverArtCache,
) {
    let screen = ctx.screen_rect();
    let panel_height = screen.height() * QUEUE_OVERLAY_HEIGHT_FRACTION;
    let visible_height = panel_height * eased;
    let panel_top = screen.bottom() - visible_height;
    let current_index = player.queue_index();

    // Прозрачный перехватчик кликов над листом — закрывает overlay, фон не затемняем.
    if eased > 0.01 {
        let scrim_rect = egui::Rect::from_min_max(screen.min, pos2(screen.right(), panel_top));
        egui::Area::new(egui::Id::new("queue_overlay_scrim"))
            .fixed_pos(scrim_rect.min)
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                if ui.allocate_rect(scrim_rect, Sense::click()).clicked() {
                    *queue_overlay_open = false;
                }
            });
    }

    egui::Area::new(egui::Id::new("queue_overlay_sheet"))
        .fixed_pos(pos2(screen.left(), panel_top))
        .order(egui::Order::Foreground)
        .interactable(true)
        .show(ctx, |ui| {
            ui.set_width(screen.width());
            ui.set_height(visible_height);
            // Плавное проявление содержимого вместе с выездом панели.
            ui.set_opacity(eased);

            let sheet_rounding = Rounding {
                nw: ROUNDING,
                ne: ROUNDING,
                sw: 0.0,
                se: 0.0,
            };
            let sheet = Frame::none()
                .fill(SHEET_FILL)
                .stroke(Stroke::new(1.0, GLASS_STROKE))
                .rounding(sheet_rounding)
                .inner_margin(Margin::symmetric(GAP_LARGE * 0.7, GAP_MEDIUM))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} · {} tracks",
                                player.nav_mode_label(),
                                player.queue().len()
                            ))
                            .color(TEXT)
                            .size(FONT_HEADING)
                            .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if glass_icon_button(ui, Glyph::Close, CLOSE_BUTTON, false).clicked() {
                                *queue_overlay_open = false;
                            }
                        });
                    });

                    ui.add_space(GAP_TIGHT);
                    draw_queue_source_selector(ui, player);
                    ui.add_space(GAP_SMALL);

                    // Резервируем место под мини-плеер, прижатый к низу панели.
                    let show_mini = player.has_track();
                    let reserved = if show_mini {
                        MINI_PLAYER_HEIGHT + GAP_SMALL
                    } else {
                        0.0
                    };
                    let list_height = (ui.available_height() - reserved).max(0.0);

                    let queue: Vec<_> = player.queue().to_vec();
                    if queue.is_empty() {
                        ui.allocate_ui(vec2(ui.available_width(), list_height), |ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(GAP_LARGE);
                                ui.label(
                                    RichText::new("No tracks in queue")
                                        .color(TEXT_DIM)
                                        .size(FONT_BODY),
                                );
                                ui.label(
                                    RichText::new("Open file or folder (O)")
                                        .color(TEXT_DIM)
                                        .size(FONT_META),
                                );
                            });
                        });
                    } else {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(list_height)
                            .show(ui, |ui| {
                                for entry in queue {
                                    let is_current = entry.index == current_index;
                                    let response = draw_queue_row(ui, &entry.title, is_current);
                                    if response.clicked() && !is_current {
                                        player.play_queue_index(entry.index);
                                    }
                                }
                            });
                    }

                    if show_mini {
                        ui.add_space(GAP_SMALL);
                        draw_mini_player(ui, ctx, player, cover_art);
                    }
                });

            glow_rect(ui.painter(), sheet.response.rect, sheet_rounding, 1.0);
        });
}

/// Мини-плеер текущего трека внизу overlay: обложка, название/исполнитель,
/// like / play-pause / next и тонкий прогресс с таймингами.
fn draw_mini_player(
    ui: &mut Ui,
    ctx: &Context,
    player: &mut Player,
    cover_art: &mut CoverArtCache,
) {
    let mini_rounding = Rounding::same(ROUNDING * 0.7);
    let mini = Frame::none()
        .fill(MINI_FILL)
        .stroke(Stroke::new(1.0, GLASS_STROKE))
        .rounding(mini_rounding)
        .inner_margin(Margin::symmetric(GAP_SMALL, GAP_SMALL))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.horizontal(|ui| {
                draw_mini_cover(ui, ctx, player, cover_art);
                ui.add_space(GAP_SMALL);

                let controls_width = MINI_ICON * 3.0 + GAP_SMALL * 2.0;
                let text_width = (ui.available_width() - controls_width - GAP_SMALL).max(0.0);

                ui.allocate_ui_with_layout(
                    vec2(text_width, MINI_COVER),
                    egui::Layout::top_down(Align::Min),
                    |ui| {
                        ui.add_space(GAP_TIGHT);
                        let mw = ui.available_width();
                        marquee_label(
                            ui,
                            &player.display_title(),
                            mw,
                            egui::FontId::proportional(FONT_BODY),
                            TEXT,
                        );
                        if let Some(artist) = player.track_artist() {
                            marquee_label(
                                ui,
                                &artist,
                                mw,
                                egui::FontId::proportional(FONT_SMALL),
                                TEXT_DIM,
                            );
                        }
                    },
                );

                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing = vec2(GAP_SMALL, 0.0);
                    if flat_icon_button(ui, Glyph::Next, MINI_ICON, false).clicked() {
                        player.next_track();
                    }
                    let play_glyph = if player.time.playing {
                        Glyph::Pause
                    } else {
                        Glyph::Play
                    };
                    if flat_icon_button(ui, play_glyph, MINI_ICON, false).clicked() {
                        player.toggle_playback();
                    }
                    if flat_icon_button(ui, Glyph::Heart, MINI_ICON, player.track_liked()).clicked()
                        && player.has_track()
                    {
                        player.toggle_track_like();
                    }
                });
            });

            ui.add_space(GAP_TIGHT);
            draw_progress_bar(ui, player);
        });

    glow_rect(ui.painter(), mini.response.rect, mini_rounding, 1.0);
}

fn draw_mini_cover(ui: &mut Ui, ctx: &Context, player: &Player, cover_art: &mut CoverArtCache) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(MINI_COVER), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let rounding = Rounding::same(MINI_COVER * 0.22);
    if let Some(texture) = cover_art.texture(ctx, player.track_path().as_deref()) {
        let id = texture.id();
        ui.put(
            rect,
            Image::new((id, rect.size()))
                .rounding(rounding)
                .sense(Sense::hover()),
        );
    } else {
        let painter = ui.painter();
        painter.rect_filled(rect, rounding, GLASS_FILL);
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "♪",
            egui::FontId::proportional(MINI_COVER * 0.5),
            TEXT_DIM,
        );
    }
}

/// Строка трека в overlay: выделение/hover + название бегущей строкой при переполнении.
fn draw_queue_row(ui: &mut Ui, title: &str, is_current: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, QUEUE_ROW_HEIGHT), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if is_current {
            painter.rect_filled(
                rect,
                GAP_TIGHT,
                Color32::from_rgba_unmultiplied(120, 170, 210, 55),
            );
        } else if response.hovered() {
            painter.rect_filled(rect, GAP_TIGHT, Color32::from_white_alpha(18));
        }

        let color = if is_current { ACCENT_BRIGHT } else { TEXT };
        let label = if is_current {
            format!("▶ {title}")
        } else {
            title.to_owned()
        };
        let text_rect = egui::Rect::from_min_max(
            pos2(rect.left() + GAP_SMALL, rect.top()),
            pos2(rect.right() - GAP_SMALL, rect.bottom()),
        );
        marquee_in_rect(
            ui,
            text_rect,
            &label,
            egui::FontId::proportional(FONT_BODY),
            color,
        );
    }
    response
}

/// Выбор альбома (подпапка library root); лайкнутые — в начале списка.
fn draw_album_dropdown(ui: &mut Ui, player: &mut Player) {
    let albums: Vec<_> = player.library_albums().to_vec();
    if albums.is_empty() {
        return;
    }

    let active_folder = player.active_album_folder();
    let selected_name = albums
        .iter()
        .find(|album| Some(album.folder_path.as_str()) == active_folder.as_deref())
        .map(|album| album.name.clone())
        .or_else(|| albums.first().map(|album| album.name.clone()))
        .unwrap_or_else(|| "Album".to_string());

    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, QUEUE_ROW_HEIGHT), Sense::click());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, GAP_TIGHT, MINI_FILL);
        if response.hovered() {
            painter.rect_filled(rect, GAP_TIGHT, Color32::from_white_alpha(14));
        }
        painter.rect_stroke(rect, GAP_TIGHT, Stroke::new(1.0, GLASS_STROKE));

        let arrow_cx = rect.right() - GAP_MEDIUM;
        let cy = rect.center().y;
        let s = 5.0;
        painter.add(egui::Shape::convex_polygon(
            vec![
                pos2(arrow_cx - s, cy - s * 0.5),
                pos2(arrow_cx + s, cy - s * 0.5),
                pos2(arrow_cx, cy + s * 0.7),
            ],
            TEXT_DIM,
            Stroke::NONE,
        ));

        let text_rect = egui::Rect::from_min_max(
            pos2(rect.left() + GAP_SMALL, rect.top()),
            pos2(arrow_cx - s - GAP_SMALL, rect.bottom()),
        );
        marquee_in_rect(
            ui,
            text_rect,
            &selected_name,
            egui::FontId::proportional(FONT_BODY),
            TEXT,
        );
    }

    let popup_id = ui.make_persistent_id("active_album_popup");
    if response.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }

    {
        let visuals = ui.visuals_mut();
        visuals.window_fill = Color32::from_rgba_premultiplied(16, 19, 28, 244);
        visuals.window_stroke = Stroke::new(1.0, GLASS_STROKE);
    }
    egui::popup_below_widget(
        ui,
        popup_id,
        &response,
        egui::PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.set_min_width(width);
            for album in albums {
                let label = if album.has_liked {
                    format!("♥ {}", album.name)
                } else {
                    album.name.clone()
                };
                let is_active = active_folder.as_deref() == Some(album.folder_path.as_str());
                if ui.selectable_label(is_active, label).clicked() {
                    player.set_active_album(PathBuf::from(&album.folder_path));
                }
            }
        },
    );
}

/// Выбор активного плейлиста: имя — бегущей строкой, выпадающий список в тёмном поповере.
fn draw_playlist_dropdown(ui: &mut Ui, player: &mut Player) {
    let playlists: Vec<_> = player.playlists().to_vec();
    let albums: Vec<_> = player.library_albums().to_vec();
    let active_id = player.active_playlist_id();
    let selected_name = playlists
        .iter()
        .find(|pl| pl.id == active_id)
        .map(|pl| pl.name.clone())
        .unwrap_or_else(|| "default".to_string());

    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, QUEUE_ROW_HEIGHT), Sense::click());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, GAP_TIGHT, MINI_FILL);
        if response.hovered() {
            painter.rect_filled(rect, GAP_TIGHT, Color32::from_white_alpha(14));
        }
        painter.rect_stroke(rect, GAP_TIGHT, Stroke::new(1.0, GLASS_STROKE));

        // Стрелка вниз справа.
        let arrow_cx = rect.right() - GAP_MEDIUM;
        let cy = rect.center().y;
        let s = 5.0;
        painter.add(egui::Shape::convex_polygon(
            vec![
                pos2(arrow_cx - s, cy - s * 0.5),
                pos2(arrow_cx + s, cy - s * 0.5),
                pos2(arrow_cx, cy + s * 0.7),
            ],
            TEXT_DIM,
            Stroke::NONE,
        ));

        let text_rect = egui::Rect::from_min_max(
            pos2(rect.left() + GAP_SMALL, rect.top()),
            pos2(arrow_cx - s - GAP_SMALL, rect.bottom()),
        );
        marquee_in_rect(
            ui,
            text_rect,
            &selected_name,
            egui::FontId::proportional(FONT_BODY),
            TEXT,
        );
    }

    let popup_id = ui.make_persistent_id("active_playlist_popup");
    if response.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }

    // Почти непрозрачный фон поповера, чтобы список читался поверх яркого визуала.
    {
        let visuals = ui.visuals_mut();
        visuals.window_fill = Color32::from_rgba_premultiplied(16, 19, 28, 244);
        visuals.window_stroke = Stroke::new(1.0, GLASS_STROKE);
    }
    egui::popup_below_widget(
        ui,
        popup_id,
        &response,
        egui::PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.set_min_width(width);
            let mut sorted: Vec<_> = playlists.iter().collect();
            sorted.sort_by(|a, b| {
                let a_liked = albums
                    .iter()
                    .find(|al| al.name == a.name)
                    .is_some_and(|al| al.has_liked);
                let b_liked = albums
                    .iter()
                    .find(|al| al.name == b.name)
                    .is_some_and(|al| al.has_liked);
                match (a_liked, b_liked) {
                    (true, false) => std::cmp::Ordering::Less,
                    (false, true) => std::cmp::Ordering::Greater,
                    _ => a.name.cmp(&b.name),
                }
            });
            for playlist in sorted {
                let has_liked = albums
                    .iter()
                    .find(|al| al.name == playlist.name)
                    .is_some_and(|al| al.has_liked);
                let label = if has_liked && playlist.name != crate::playlist::LIKED_PLAYLIST_NAME {
                    format!("♥ {}", playlist.name)
                } else {
                    playlist.name.clone()
                };
                if ui
                    .selectable_label(playlist.id == active_id, label)
                    .clicked()
                {
                    player.set_active_playlist(playlist.id);
                }
            }
        },
    );
}

fn draw_queue_source_selector(ui: &mut Ui, player: &mut Player) {
    ui.horizontal(|ui| {
        if ui
            .selectable_label(player.nav_mode() == NavMode::Album, "Album")
            .clicked()
        {
            player.set_nav_mode(NavMode::Album);
        }
        if ui
            .selectable_label(player.nav_mode() == NavMode::Playlist, "Playlist")
            .clicked()
        {
            player.set_nav_mode(NavMode::Playlist);
        }
    });

    if player.nav_mode() == NavMode::Playlist {
        ui.add_space(GAP_TIGHT);
        draw_playlist_dropdown(ui, player);

        if player.has_library_root() {
            ui.add_space(GAP_TIGHT);
            if ui
                .button(RichText::new("Import subfolders → playlists").color(TEXT))
                .clicked()
            {
                player.rebuild_subdir_playlists();
            }
            ui.label(
                RichText::new("One playlist per subfolder (rglob inside each)")
                    .color(TEXT_DIM)
                    .size(FONT_SMALL),
            );
        }
    } else if player.has_library_root() {
        ui.add_space(GAP_TIGHT);
        draw_album_dropdown(ui, player);
        ui.label(
            RichText::new("Tracks from the selected album folder")
                .color(TEXT_DIM)
                .size(FONT_SMALL),
        );
    } else {
        ui.label(
            RichText::new("Queue from the current album folder")
                .color(TEXT_DIM)
                .size(FONT_META),
        );
    }
}

fn draw_volume_control(ui: &mut Ui, player: &mut Player) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("vol").color(TEXT_DIM).size(FONT_META));
        let mut volume = player.volume();
        let response = ui.add_sized(
            [VOLUME_SLIDER_WIDTH, VOLUME_SLIDER_HEIGHT],
            egui::Slider::new(&mut volume, 0.0..=1.0).show_value(false),
        );
        if response.changed() {
            player.set_volume(volume);
        }
        ui.label(
            RichText::new(format!("{:.0}%", volume * 100.0))
                .color(TEXT_DIM)
                .size(FONT_SMALL),
        );
    });
}

fn draw_progress_bar(ui: &mut Ui, player: &mut Player) {
    let duration = player.duration();
    let mut position = player.display_position();

    ui.vertical(|ui| {
        let bar_width = ui.available_width().clamp(120.0, CONTENT_WIDTH);
        let (rect, response) = ui.allocate_exact_size(
            vec2(bar_width, PROGRESS_BAR_HEIGHT),
            Sense::click_and_drag(),
        );

        if duration > 0.0 {
            if let Some(pointer) = response.interact_pointer_pos() {
                if response.clicked() || response.dragged() || response.drag_stopped() {
                    let seek_fraction = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                    position = seek_fraction * duration;

                    if response.dragged() {
                        player.scrub_to(position);
                    }
                    if (response.clicked() && !response.dragged()) || response.drag_stopped() {
                        player.seek_fraction(seek_fraction);
                    }
                }
            }
        }

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let fraction = if duration > 0.0 {
                (position / duration).clamp(0.0, 1.0)
            } else {
                0.0
            };

            painter.rect_filled(
                rect,
                PROGRESS_BAR_RADIUS,
                Color32::from_rgba_premultiplied(255, 255, 255, 35),
            );

            if fraction > 0.0 {
                let mut fill = rect;
                fill.set_width(rect.width() * fraction);
                painter.rect_filled(fill, PROGRESS_BAR_RADIUS, ACCENT);
            }

            let handle_x = rect.left() + rect.width() * fraction;
            painter.circle_filled(
                pos2(handle_x, rect.center().y),
                PROGRESS_HANDLE_RADIUS,
                ACCENT_BRIGHT,
            );
        }

        ui.allocate_ui(vec2(bar_width, 0.0), |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format_time(position))
                        .color(TEXT_DIM)
                        .size(FONT_SMALL),
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(if duration > 0.0 {
                            format!("-{}", format_time((duration - position).max(0.0)))
                        } else {
                            "--:--".to_string()
                        })
                        .color(TEXT_DIM)
                        .size(FONT_SMALL),
                    );
                });
            });
        });
    });
}

fn format_time(seconds: f32) -> String {
    let total = seconds.max(0.0) as u32;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Набор векторных иконок UI (рисуются painter'ом, без иконочных шрифтов).
#[derive(Clone, Copy, PartialEq)]
enum Glyph {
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

/// Круглая «стеклянная» кнопка с векторной иконкой (транспорт, header).
fn glass_icon_button(ui: &mut Ui, glyph: Glyph, diameter: f32, primary: bool) -> egui::Response {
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
fn flat_icon_button(ui: &mut Ui, glyph: Glyph, box_size: f32, active: bool) -> egui::Response {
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

/// Рисует векторную иконку, вписанную в квадрат `2*half` вокруг `center`.
fn draw_glyph(painter: &egui::Painter, glyph: Glyph, center: Pos2, half: f32, color: Color32) {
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
fn arrowhead(painter: &egui::Painter, tip: Pos2, dir: Vec2, size: f32, color: Color32) {
    let dir = dir.normalized();
    let perp = vec2(-dir.y, dir.x);
    let back = tip - dir * size;
    painter.add(egui::Shape::convex_polygon(
        vec![tip, back + perp * size * 0.6, back - perp * size * 0.6],
        color,
        Stroke::NONE,
    ));
}
