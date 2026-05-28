use egui::{
    vec2, Align, Color32, Context, Frame, Margin, RichText, Rounding, Sense, Stroke, Ui, Vec2,
};

use crate::core_protocol::NavMode;
use crate::player::Player;
use crate::settings::PlayerSettings;

const BG: Color32 = Color32::from_rgba_premultiplied(12, 6, 28, 210);
const PANEL: Color32 = Color32::from_rgba_premultiplied(20, 8, 48, 230);
const ACCENT_PINK: Color32 = Color32::from_rgb(242, 64, 140);
const ACCENT_CYAN: Color32 = Color32::from_rgb(26, 191, 242);
const ACCENT_PURPLE: Color32 = Color32::from_rgb(120, 52, 220);
const TEXT: Color32 = Color32::from_rgb(235, 228, 255);
const TEXT_DIM: Color32 = Color32::from_rgb(160, 145, 195);

/// Применяет тёмную неоновую тему egui под стиль визуальных эффектов.
pub fn apply_theme(ctx: &Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = PANEL;
    visuals.panel_fill = BG;
    visuals.extreme_bg_color = Color32::from_rgb(8, 4, 18);
    visuals.faint_bg_color = Color32::from_rgba_premultiplied(30, 12, 60, 180);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: vec2(0.0, 8.0),
        blur: 18.0,
        spread: 0.0,
        color: Color32::from_rgba_premultiplied(120, 30, 180, 60),
    };
    visuals.window_rounding = Rounding::same(14.0);
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgba_premultiplied(24, 10, 52, 160);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM);
    visuals.widgets.inactive.bg_fill = Color32::from_rgba_premultiplied(36, 14, 72, 200);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.bg_fill = Color32::from_rgba_premultiplied(90, 28, 120, 220);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, ACCENT_PINK);
    visuals.widgets.active.bg_fill = Color32::from_rgba_premultiplied(130, 36, 170, 240);
    visuals.widgets.active.fg_stroke = Stroke::new(2.0, ACCENT_CYAN);
    visuals.selection.bg_fill = Color32::from_rgba_premultiplied(26, 191, 242, 80);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_CYAN);
    visuals.widgets.inactive.rounding = Rounding::same(10.0);
    visuals.widgets.active.rounding = Rounding::same(10.0);
    visuals.widgets.hovered.rounding = Rounding::same(10.0);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = vec2(10.0, 8.0);
    style.spacing.button_padding = vec2(14.0, 10.0);
    style.spacing.slider_width = 140.0;

    ctx.set_visuals(visuals);
    ctx.set_style(style);
}

/// Рисует UI поверх визуального эффекта: панель плеера и overlay очереди.
pub fn draw(
    ctx: &Context,
    settings: &mut PlayerSettings,
    player: &mut Player,
    queue_overlay_open: &mut bool,
    open_track: &mut bool,
    open_folder: &mut bool,
) {
    let progress =
        ctx.animate_bool_with_time(egui::Id::new("queue_overlay"), *queue_overlay_open, 0.22);
    let overlay_active = *queue_overlay_open || progress > 0.001;

    draw_player_bar(
        ctx,
        settings,
        player,
        queue_overlay_open,
        open_track,
        open_folder,
        overlay_active,
    );

    if overlay_active {
        draw_queue_overlay(ctx, player, progress, queue_overlay_open);
    }
}

fn draw_player_bar(
    ctx: &Context,
    settings: &mut PlayerSettings,
    player: &mut Player,
    queue_overlay_open: &mut bool,
    open_track: &mut bool,
    open_folder: &mut bool,
    overlay_active: bool,
) {
    let pulse = (player.time.elapsed * 2.4).sin() * 0.5 + 0.5;

    egui::TopBottomPanel::bottom("player_bar")
        .frame(
            Frame::none()
                .fill(BG)
                .stroke(Stroke::new(
                    1.0,
                    Color32::from_rgba_premultiplied(
                        (90.0 + pulse * 80.0) as u8,
                        (20.0 + pulse * 30.0) as u8,
                        (140.0 + pulse * 60.0) as u8,
                        180,
                    ),
                ))
                .inner_margin(Margin::symmetric(20.0, 14.0)),
        )
        .show(ctx, |ui| {
            if overlay_active {
                ui.disable();
            }

            ui.horizontal(|ui| {
                if neon_control_button(ui, "☰", ACCENT_PURPLE, false).clicked() {
                    *queue_overlay_open = !*queue_overlay_open;
                }

                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(player.track_name())
                            .color(ACCENT_CYAN)
                            .size(15.0)
                            .strong(),
                    );
                    let queue = player.queue_label();
                    let subtitle = if queue.is_empty() {
                        format!(
                            "{}  ·  {}",
                            player.nav_mode_label(),
                            settings.effect.name()
                        )
                    } else {
                        format!(
                            "{} {}  ·  {}",
                            player.nav_mode_label(),
                            queue,
                            settings.effect.name()
                        )
                    };
                    let response = ui.add(
                        egui::Label::new(RichText::new(subtitle).color(TEXT_DIM).size(12.0))
                            .sense(Sense::click()),
                    );
                    if response.clicked() {
                        *queue_overlay_open = true;
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.label(status_badge(player));
                });
            });

            ui.add_space(6.0);
            draw_progress_bar(ui, player);
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing = vec2(14.0, 0.0);

                    if neon_control_button(ui, "♫", ACCENT_PURPLE, false).clicked() {
                        *open_track = true;
                    }

                    if neon_control_button(ui, "📁", ACCENT_PURPLE, false).clicked() {
                        *open_folder = true;
                    }

                    if neon_control_button(ui, "◀", ACCENT_PURPLE, false).clicked() {
                        player.prev_track();
                    }

                    if player.time.playing {
                        if neon_control_button(ui, "❚❚", ACCENT_PINK, true).clicked() {
                            player.pause();
                        }
                    } else if neon_control_button(ui, "▶", ACCENT_CYAN, true).clicked() {
                        player.play();
                    }

                    if neon_control_button(ui, "■", ACCENT_PINK, false).clicked() {
                        player.stop();
                    }

                    if neon_control_button(ui, "▶▶", ACCENT_PURPLE, false).clicked() {
                        player.next_track();
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    draw_volume_control(ui, player);
                });
            });
        });
}

fn draw_queue_overlay(
    ctx: &Context,
    player: &mut Player,
    progress: f32,
    queue_overlay_open: &mut bool,
) {
    let screen = ctx.screen_rect();
    let panel_height = screen.height() * 0.62;
    let visible_height = panel_height * progress;
    let panel_top = screen.bottom() - visible_height;
    let current_index = player.queue_index();

    if progress > 0.01 {
        let scrim_rect = egui::Rect::from_min_max(screen.min, egui::pos2(screen.right(), panel_top));
        egui::Area::new(egui::Id::new("queue_overlay_scrim"))
            .fixed_pos(scrim_rect.min)
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                let response = ui.allocate_rect(scrim_rect, Sense::click());
                ui.painter().rect_filled(
                    scrim_rect,
                    0.0,
                    Color32::from_rgba_premultiplied(0, 0, 0, (130.0 * progress) as u8),
                );
                if response.clicked() {
                    *queue_overlay_open = false;
                }
            });
    }

    egui::Area::new(egui::Id::new("queue_overlay_sheet"))
        .fixed_pos(egui::pos2(screen.left(), panel_top))
        .order(egui::Order::Foreground)
        .interactable(true)
        .show(ctx, |ui| {
            ui.set_width(screen.width());
            ui.set_height(visible_height);

            Frame::none()
                .fill(PANEL)
                .stroke(Stroke::new(1.0, ACCENT_PURPLE))
                .rounding(Rounding {
                    nw: 16.0,
                    ne: 16.0,
                    sw: 0.0,
                    se: 0.0,
                })
                .inner_margin(Margin::symmetric(20.0, 16.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} · {} tracks",
                                player.nav_mode_label(),
                                player.queue().len()
                            ))
                            .color(ACCENT_CYAN)
                            .size(16.0)
                            .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .button(RichText::new("✕").color(TEXT).size(16.0))
                                .clicked()
                            {
                                *queue_overlay_open = false;
                            }
                        });
                    });

                    ui.add_space(6.0);
                    draw_queue_source_selector(ui, player);
                    ui.add_space(8.0);

                    let queue = player.queue();
                    if queue.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(24.0);
                            ui.label(
                                RichText::new("No tracks in queue")
                                    .color(TEXT_DIM)
                                    .size(14.0),
                            );
                            ui.label(
                                RichText::new("Open folder (F) or file (O)")
                                    .color(TEXT_DIM)
                                    .size(12.0),
                            );
                        });
                        return;
                    }

                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for entry in queue {
                                let is_current = entry.index == current_index;
                                let label = if is_current {
                                    format!("▶ {}", entry.title)
                                } else {
                                    entry.title.clone()
                                };

                                let response = ui.selectable_label(is_current, label);
                                if response.clicked() && !is_current {
                                    player.play_queue_index(entry.index);
                                    *queue_overlay_open = false;
                                }
                            }
                        });
                });
        });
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
        ui.add_space(4.0);
        let playlists = player.playlists();
        let active_id = player.active_playlist_id();
        let selected_name = playlists
            .iter()
            .find(|pl| pl.id == active_id)
            .map(|pl| pl.name.as_str())
            .unwrap_or("default");

        egui::ComboBox::from_id_salt("active_playlist")
            .selected_text(selected_name)
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for playlist in playlists {
                    if ui
                        .selectable_label(playlist.id == active_id, &playlist.name)
                        .clicked()
                    {
                        player.set_active_playlist(playlist.id);
                    }
                }
            });

        if player.has_library_root() {
            ui.add_space(6.0);
            if ui
                .button(RichText::new("Import subfolders → playlists").color(TEXT))
                .clicked()
            {
                player.rebuild_subdir_playlists();
            }
            ui.label(
                RichText::new("One playlist per subfolder (rglob inside each)")
                    .color(TEXT_DIM)
                    .size(11.0),
            );
        }
    } else {
        ui.label(
            RichText::new("Queue from the current album folder")
                .color(TEXT_DIM)
                .size(12.0),
        );
    }
}

fn draw_volume_control(ui: &mut Ui, player: &mut Player) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("vol").color(TEXT_DIM).size(12.0));
        let mut volume = player.volume();
        let response = ui.add(
            egui::Slider::new(&mut volume, 0.0..=1.0).show_value(false),
        );
        if response.changed() {
            player.set_volume(volume);
        }
        ui.label(
            RichText::new(format!("{:.0}%", volume * 100.0))
                .color(TEXT_DIM)
                .size(11.0),
        );
    });
}

fn draw_progress_bar(ui: &mut Ui, player: &mut Player) {
    let duration = player.duration();
    let mut position = player.display_position();

    ui.vertical(|ui| {
        let bar_width = ui.available_width().max(120.0);
        let (rect, response) =
            ui.allocate_exact_size(vec2(bar_width, 12.0), Sense::click_and_drag());

        if duration > 0.0 {
            if let Some(pointer) = response.interact_pointer_pos() {
                if response.clicked() || response.dragged() || response.drag_stopped() {
                    let seek_fraction =
                        ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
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
            let radius = 6.0;
            let fraction = if duration > 0.0 {
                (position / duration).clamp(0.0, 1.0)
            } else {
                0.0
            };

            painter.rect_filled(rect, radius, Color32::from_rgba_premultiplied(30, 12, 60, 200));

            if fraction > 0.0 {
                let mut fill = rect;
                fill.set_width(rect.width() * fraction);
                painter.rect_filled(fill, radius, ACCENT_PINK);
                painter.rect_stroke(fill, radius, Stroke::new(1.0, ACCENT_CYAN));
            }

            let handle_x = rect.left() + rect.width() * fraction;
            painter.circle_filled(
                egui::pos2(handle_x, rect.center().y),
                5.0,
                ACCENT_CYAN,
            );
        }

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format_time(position))
                    .color(TEXT_DIM)
                    .size(11.0),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(if duration > 0.0 {
                        format_time(duration)
                    } else {
                        "--:--".to_string()
                    })
                    .color(TEXT_DIM)
                    .size(11.0),
                );
            });
        });
    });
}

fn format_time(seconds: f32) -> String {
    let total = seconds.max(0.0) as u32;
    format!("{}:{:02}", total / 60, total % 60)
}

fn status_badge(player: &Player) -> RichText {
    if player.time.playing {
        RichText::new(if player.has_track() {
            "● LIVE + AUDIO"
        } else {
            "● LIVE"
        })
        .color(ACCENT_CYAN)
        .size(12.0)
        .strong()
    } else {
        RichText::new("⏸ PAUSED")
            .color(ACCENT_PINK)
            .size(12.0)
            .strong()
    }
}

fn neon_control_button(ui: &mut Ui, label: &str, accent: Color32, primary: bool) -> egui::Response {
    let size = if primary { Vec2::splat(56.0) } else { Vec2::splat(46.0) };

    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let center = rect.center();
        let radius = rect.width() * 0.5;

        let glow_strength = if response.is_pointer_button_down_on() {
            1.0
        } else if response.hovered() {
            0.75
        } else if primary {
            0.45
        } else {
            0.25
        };

        painter.circle_filled(
            center,
            radius + 6.0,
            Color32::from_rgba_premultiplied(
                accent.r(),
                accent.g(),
                accent.b(),
                (28.0 + glow_strength * 40.0) as u8,
            ),
        );
        painter.circle_filled(
            center,
            radius,
            Color32::from_rgba_premultiplied(
                (accent.r() as f32 * 0.18) as u8,
                (accent.g() as f32 * 0.12) as u8,
                (accent.b() as f32 * 0.28) as u8,
                (150.0 + glow_strength * 80.0) as u8,
            ),
        );
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(1.5 + glow_strength, accent),
        );

        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(if primary { 18.0 } else { 15.0 }),
            TEXT,
        );
    }

    response
}
