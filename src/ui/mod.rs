use std::f32::consts::TAU;

use egui::{
    pos2, vec2, Align, Color32, Context, Frame, Image, Margin, Pos2, RichText, Rounding, Sense,
    Stroke, Ui, Vec2,
};

use crate::cover_art::CoverArtCache;
use crate::player::Player;
use crate::settings::PlayerSettings;

mod queue;
mod style;
mod torrent;
mod widgets;

use queue::draw_queue_overlay;
pub use style::apply_theme;
use style::*;
use torrent::draw_torrent_sheet;
use widgets::*;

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

pub(super) fn draw_progress_bar(ui: &mut Ui, player: &mut Player) {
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

