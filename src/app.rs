use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use egui_winit::State as EguiState;
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::core::CoreHandle;
use crate::core_protocol::CoreCommand;
use crate::cover_art::CoverArtCache;
use crate::effects::EffectKind;
use crate::error_log;
use crate::frame_profile::{FrameProfiler, PhaseGuard};
use crate::player::Player;
use crate::renderer::Renderer;
use crate::settings::PlayerSettings;
use crate::torrent::TorrentHandle;
use crate::ui;

const FOCUSED_FRAME_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 60);
const UNFOCUSED_FRAME_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 30);

pub struct App {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    player: Option<Player>,
    settings: PlayerSettings,
    egui_ctx: egui::Context,
    egui_state: Option<EguiState>,
    window_focused: bool,
    window_occluded: bool,
    last_redraw: Instant,
    queue_overlay_open: bool,
    /// Визуальные заглушки — без логики в core.
    decorative: ui::DecorativeToggles,
    cover_art: CoverArtCache,
    torrent: Option<TorrentHandle>,
    torrent_ui: ui::TorrentUiState,
}

impl App {
    pub fn new() -> Self {
        Self {
            window: None,
            renderer: None,
            player: None,
            settings: PlayerSettings::default(),
            egui_ctx: {
                let ctx = egui::Context::default();
                ui::apply_theme(&ctx);
                ctx
            },
            egui_state: None,
            window_focused: true,
            window_occluded: false,
            last_redraw: Instant::now(),
            queue_overlay_open: false,
            decorative: ui::DecorativeToggles {
                shuffle_on: false,
                repeat_on: false,
            },
            cover_art: CoverArtCache::new(),
            torrent: None,
            torrent_ui: ui::TorrentUiState::new(),
        }
    }

    pub fn run(core: CoreHandle, torrent: TorrentHandle) -> Result<()> {
        let event_loop = EventLoop::new()?;

        let mut app = Self::new();
        let mut player = Player::new(&core);
        player.attach_torrent(&torrent);
        app.player = Some(player);
        app.torrent = Some(torrent);

        let result = event_loop.run_app(&mut app);

        if let Some(torrent) = app.torrent.take() {
            torrent.send(crate::torrent_protocol::TorrentCommand::Shutdown);
            torrent.join();
        }
        core.send(CoreCommand::Shutdown);
        core.join();

        result.map_err(Into::into)
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn animation_active(&self) -> bool {
        !self.window_occluded
    }

    fn frame_interval(&self) -> Option<Duration> {
        if self.window_occluded {
            return None;
        }
        Some(if self.window_focused {
            FOCUSED_FRAME_INTERVAL
        } else {
            UNFOCUSED_FRAME_INTERVAL
        })
    }

    fn install_repaint_callback(window: &Arc<Window>, ctx: &egui::Context) {
        let window = Arc::downgrade(window);
        ctx.set_request_repaint_callback(move |_info| {
            if let Some(window) = window.upgrade() {
                window.request_redraw();
            }
        });
    }

    fn schedule_next_frame(
        &mut self,
        event_loop: &ActiveEventLoop,
        egui_delay: Duration,
    ) {
        let Some(interval) = self.frame_interval() else {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        };

        let wake_in = interval.min(egui_delay);
        event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + wake_in));
    }

    fn init_failed(context: &str, err: impl std::fmt::Display) -> ! {
        error_log::fatal(context, &err);
    }
}

impl ApplicationHandler for App {
    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) && self.animation_active() {
            self.request_redraw();
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let window = match event_loop.create_window(
            Window::default_attributes()
                .with_title("qmok visual player")
                .with_inner_size(winit::dpi::LogicalSize::new(420.0, 760.0))
                .with_resizable(false),
        ) {
            Ok(w) => Arc::new(w),
            Err(err) => Self::init_failed("window", err),
        };

        let egui_state = EguiState::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );

        let renderer = match pollster::block_on(Renderer::new(window.clone(), &self.settings)) {
            Ok(r) => r,
            Err(err) => Self::init_failed("renderer", err),
        };

        Self::install_repaint_callback(&window, &self.egui_ctx);

        self.window = Some(window.clone());
        self.egui_state = Some(egui_state);
        self.renderer = Some(renderer);
        window.request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(window) = self.window.clone() else {
            return;
        };

        if let Some(egui_state) = self.egui_state.as_mut() {
            let response = egui_state.on_window_event(&window, &event);
            if response.consumed {
                self.request_redraw();
                return;
            }
        }

        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Focused(focused) => {
                self.window_focused = focused;
                self.request_redraw();
            }
            WindowEvent::Occluded(occluded) => {
                self.window_occluded = occluded;
                if !occluded {
                    self.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize(size.width, size.height);
                }
                self.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if !self.animation_active() {
                    event_loop.set_control_flow(ControlFlow::Wait);
                    return;
                }

                if let Some(interval) = self.frame_interval() {
                    let since_last = self.last_redraw.elapsed();
                    if since_last < interval {
                        event_loop.set_control_flow(ControlFlow::WaitUntil(
                            Instant::now() + interval.saturating_sub(since_last),
                        ));
                        return;
                    }
                }

                window.pre_present_notify();
                self.last_redraw = Instant::now();

                let mut profile = FrameProfiler::begin();

                let Some(player) = self.player.as_mut() else {
                    return;
                };
                {
                    let _phase = PhaseGuard::new(&mut profile, "tick");
                    player.tick();
                }

                let Some(renderer) = self.renderer.as_mut() else {
                    return;
                };
                let Some(egui_state) = self.egui_state.as_mut() else {
                    return;
                };

                let raw_input = {
                    let _phase = PhaseGuard::new(&mut profile, "egui_input");
                    egui_state.take_egui_input(&window)
                };
                let mut actions = ui::UiActions {
                    open_media: false,
                    open_torrent_file: false,
                    pick_download_dir: false,
                };
                let full_output = {
                    let _phase = PhaseGuard::new(&mut profile, "egui_run");
                    self.egui_ctx.run(raw_input, |ctx| {
                        ui::draw(
                            ctx,
                            &mut self.settings,
                            player,
                            &mut self.queue_overlay_open,
                            &mut actions,
                            &mut self.decorative,
                            &mut self.cover_art,
                            &mut self.torrent_ui,
                        );
                    })
                };
                let egui_delay = full_output
                    .viewport_output
                    .get(&egui::ViewportId::ROOT)
                    .map(|output| output.repaint_delay)
                    .unwrap_or(Duration::MAX);

                let egui_primitives = {
                    let _phase = PhaseGuard::new(&mut profile, "tessellate");
                    self.egui_ctx.tessellate(
                        full_output.shapes.clone(),
                        full_output.pixels_per_point,
                    )
                };

                {
                    let _phase = PhaseGuard::new(&mut profile, "render");
                    if let Err(err) = renderer.render(
                        &window,
                        &self.settings,
                        player.visual_frame(),
                        &full_output,
                        &egui_primitives,
                    ) {
                        error_log::append("render", err);
                    }
                }

                egui_state.handle_platform_output(&window, full_output.platform_output);

                if actions.open_media {
                    let _ = player.open_audio_dialog();
                }

                if actions.open_torrent_file {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Torrent", &["torrent"])
                        .pick_file()
                    {
                        player.add_torrent_file(path, self.torrent_ui.overwrite_files);
                    }
                }
                if actions.pick_download_dir {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        player.set_torrent_download_dir(dir);
                    }
                }

                self.schedule_next_frame(event_loop, egui_delay);
                profile.finish();
            }
            WindowEvent::CursorMoved { .. } | WindowEvent::MouseInput { .. } => {
                self.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                let Some(player) = self.player.as_mut() else {
                    return;
                };

                let repeat = event.repeat;

                match event.logical_key {
                    Key::Character(ref key) if key.as_str() == "=" || key.as_str() == "+" => {
                        self.settings.increase_intensity();
                    }
                    Key::Character(ref key) if key.as_str() == "-" => {
                        self.settings.decrease_intensity();
                    }
                    Key::Character(ref key) if key.as_str() == "[" => {
                        player.adjust_volume(-0.05);
                    }
                    Key::Character(ref key) if key.as_str() == "]" => {
                        player.adjust_volume(0.05);
                    }
                    _ if repeat => {}
                    Key::Named(NamedKey::Escape) => {
                        if self.torrent_ui.overlay_open {
                            self.torrent_ui.overlay_open = false;
                        } else if self.queue_overlay_open {
                            self.queue_overlay_open = false;
                        } else {
                            event_loop.exit();
                        }
                    }
                    Key::Named(NamedKey::Space) => player.toggle_playback(),
                    Key::Character(ref key) if key.as_str().eq_ignore_ascii_case("q") => {
                        let opening = !self.queue_overlay_open;
                        self.queue_overlay_open = opening;
                        if opening {
                            player.refresh_library_albums();
                        }
                    }
                    Key::Character(ref key) if key.as_str().eq_ignore_ascii_case("o") => {
                        let _ = player.open_audio_dialog();
                    }
                    Key::Character(ref key) if key.as_str() == "," => player.prev_track(),
                    Key::Character(ref key) if key.as_str() == "." => player.next_track(),
                    Key::Character(ref key) if key.as_str().eq_ignore_ascii_case("n") => {
                        self.settings.next_effect();
                    }
                    Key::Character(ref key) if key.as_str().eq_ignore_ascii_case("b") => {
                        self.settings.prev_effect();
                    }
                    Key::Character(ref key) if key.as_str().eq_ignore_ascii_case("p") => {
                        player.toggle_nav_mode();
                    }
                    Key::Character(ref key) if key.as_str() == "1" => {
                        self.settings.effect = EffectKind::ConcentricBloom;
                    }
                    Key::Character(ref key) if key.as_str() == "2" => {
                        self.settings.effect = EffectKind::BlurredGradient;
                    }
                    Key::Character(ref key) if key.as_str() == "3" => {
                        self.settings.effect = EffectKind::Plasma;
                    }
                    Key::Character(ref key) if key.as_str() == "4" => {
                        self.settings.effect = EffectKind::NoiseFlow;
                    }
                    _ => {}
                }

                self.request_redraw();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {}
}
