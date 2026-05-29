use egui::{pos2, vec2, Align, Color32, RichText, Sense, Ui};

use crate::player::Player;
use crate::util;

use super::style::*;
use super::widgets::*;
use super::{TorrentUiState, UiActions};

pub(super) fn draw_torrent_sheet(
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
    let now = util::now_unix();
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

fn format_bytes_rate(bytes: u64, per_sec: bool) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * KIB;
    const GIB: f64 = 1024.0 * MIB;
    let suffix = if per_sec { "/s" } else { "" };
    if bytes as f64 >= GIB {
        format!("{:.1} GiB{suffix}", bytes as f64 / GIB)
    } else if bytes as f64 >= MIB {
        format!("{:.1} MiB{suffix}", bytes as f64 / MIB)
    } else if bytes as f64 >= KIB {
        format!("{:.0} KiB{suffix}", bytes as f64 / KIB)
    } else {
        format!("{bytes} B{suffix}")
    }
}

fn format_bytes(bytes: u64) -> String {
    format_bytes_rate(bytes, false)
}

fn format_bytes_per_sec(bps: u64) -> String {
    format_bytes_rate(bps, true)
}
