use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use egui_winit::State as EguiState;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::core::CoreHandle;
use crate::core_protocol::CoreCommand;
use crate::effects::EffectKind;
use crate::error_log;
use crate::player::Player;
use crate::renderer::Renderer;
use crate::settings::PlayerSettings;
use crate::ui;

const UNFOCUSED_FRAME_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 30);

pub struct App {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    player: Option<Player>,
    settings: PlayerSettings,
    egui_ctx: egui::Context,
    egui_state: Option<EguiState>,
    window_focused: bool,
    last_redraw: Instant,
    queue_overlay_open: bool,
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
            last_redraw: Instant::now(),
            queue_overlay_open: false,
        }
    }

    pub fn run(core: CoreHandle) -> Result<()> {
        let event_loop = EventLoop::new()?;
        event_loop.set_control_flow(ControlFlow::Poll);

        let mut app = Self::new();
        app.player = Some(Player::new(&core));

        let result = event_loop.run_app(&mut app);

        core.send(CoreCommand::Shutdown);
        core.join();

        result.map_err(Into::into)
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn init_failed(context: &str, err: impl std::fmt::Display) -> ! {
        error_log::fatal(context, &err);
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let window = match event_loop
            .create_window(
                Window::default_attributes()
                    .with_title("qmok visual player")
                    .with_inner_size(winit::dpi::LogicalSize::new(960.0, 540.0))
                    .with_min_inner_size(winit::dpi::LogicalSize::new(480.0, 360.0))
                    .with_resizable(true),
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
            WindowEvent::Resized(size) => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize(size.width, size.height);
                }
                self.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if !self.window_focused && self.last_redraw.elapsed() < UNFOCUSED_FRAME_INTERVAL {
                    self.request_redraw();
                    return;
                }
                self.last_redraw = Instant::now();

                let Some(player) = self.player.as_mut() else {
                    return;
                };
                player.tick();

                let Some(renderer) = self.renderer.as_mut() else {
                    return;
                };
                let Some(egui_state) = self.egui_state.as_mut() else {
                    return;
                };

                let raw_input = egui_state.take_egui_input(&window);
                let mut open_track = false;
                let mut open_folder = false;
                let full_output = self.egui_ctx.run(raw_input, |ctx| {
                    ui::draw(
                        ctx,
                        &mut self.settings,
                        player,
                        &mut self.queue_overlay_open,
                        &mut open_track,
                        &mut open_folder,
                    );
                });
                let egui_primitives = self.egui_ctx.tessellate(
                    full_output.shapes.clone(),
                    full_output.pixels_per_point,
                );

                if let Err(err) = renderer.render(
                    &window,
                    &self.settings,
                    player.visual_frame(),
                    &full_output,
                    &egui_primitives,
                ) {
                    error_log::append("render", err);
                }

                egui_state.handle_platform_output(&window, full_output.platform_output);

                if open_track {
                    let _ = player.open_audio_dialog();
                }
                if open_folder {
                    let _ = player.open_folder_dialog();
                }

                self.request_redraw();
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
                        if self.queue_overlay_open {
                            self.queue_overlay_open = false;
                        } else {
                            event_loop.exit();
                        }
                    }
                    Key::Named(NamedKey::Space) => player.toggle_playback(),
                    Key::Character(ref key) if key.as_str().eq_ignore_ascii_case("q") => {
                        self.queue_overlay_open = !self.queue_overlay_open;
                    }
                    Key::Character(ref key) if key.as_str().eq_ignore_ascii_case("o") => {
                        let _ = player.open_audio_dialog();
                    }
                    Key::Character(ref key) if key.as_str().eq_ignore_ascii_case("f") => {
                        let _ = player.open_folder_dialog();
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
                        self.settings.effect = EffectKind::BlurredGradient;
                    }
                    Key::Character(ref key) if key.as_str() == "2" => {
                        self.settings.effect = EffectKind::Plasma;
                    }
                    Key::Character(ref key) if key.as_str() == "3" => {
                        self.settings.effect = EffectKind::NoiseFlow;
                    }
                    _ => {}
                }

                self.request_redraw();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        self.request_redraw();
    }
}
