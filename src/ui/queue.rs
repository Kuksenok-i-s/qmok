use std::path::PathBuf;

use egui::{
    pos2, vec2, Align, Color32, Context, Frame, Image, Margin, RichText, Rounding, Sense,
    Stroke, Ui, Vec2,
};

use crate::core_protocol::NavMode;
use crate::cover_art::CoverArtCache;
use crate::player::Player;

use super::style::*;
use super::widgets::*;
use super::draw_progress_bar;

pub(super) fn draw_queue_overlay(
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

