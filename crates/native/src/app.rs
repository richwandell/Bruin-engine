//! The window and its events, handed to the game as a browser would.

use crate::js::{Game, Host};
use crate::surface::Window;
use crate::Options;
use rquickjs::TypedArray;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{
    DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{WindowAttributes, WindowId};

/// Frames to wait for a screenshot, which bgfx hands over a little late.
const CAPTURE_FRAMES: u32 = 5;
/// The display sets the pace of a game that is drawing. This holds back one
/// that is not, or whose window is hidden, from spinning as fast as it can.
const SHORTEST_FRAME: Duration = Duration::from_millis(4);

struct App {
    options: Options,
    window: Option<Arc<winit::window::Window>>,
    game: Option<Game>,
    frame: u32,
    last_frame: Instant,
    pointer: Option<(f64, f64)>,
    /// The mouse buttons held, as `MouseEvent.buttons`.
    buttons: u32,
    outcome: Result<(), String>,
}

pub fn run(options: Options) -> Result<(), String> {
    let events = EventLoop::new().map_err(|e| e.to_string())?;
    events.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        options,
        window: None,
        game: None,
        frame: 0,
        last_frame: Instant::now(),
        pointer: None,
        buttons: 0,
        outcome: Ok(()),
    };
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    app.outcome
}

impl App {
    fn start(&mut self, events: &ActiveEventLoop) -> Result<(), String> {
        let attributes = WindowAttributes::default()
            .with_title(&self.options.title)
            .with_inner_size(LogicalSize::new(1280.0, 720.0));
        let window = Arc::new(
            events
                .create_window(attributes)
                .map_err(|e| e.to_string())?,
        );
        self.window = Some(window.clone());

        let bundle = &self.options.bundle;
        let source = std::fs::read(bundle)
            .map_err(|e| format!("could not read {}: {e}", bundle.display()))?;
        let host = Host {
            window: Window::new(window.clone()),
            assets: self.options.assets.clone(),
            bundle: bundle.parent().unwrap_or(bundle).to_owned(),
            data: (self.options.data.clone())
                .unwrap_or_else(|| crate::storage::folder(&self.options.title)),
            mute: self.options.mute,
        };
        // The game reads the window's size as it starts.
        let sized = Game::start(host, "game.js", source, |game| self.resized(game))
            .map_err(|e| e.to_string())?;
        self.game = Some(sized);
        window.focus_window();
        Ok(())
    }

    fn resized(&self, game: &Game) {
        let Some(window) = &self.window else { return };
        let scale = window.scale_factor();
        let size = window.inner_size().to_logical::<f64>(scale);
        game.call("__resize", |details| {
            details.set("width", size.width.round())?;
            details.set("height", size.height.round())?;
            details.set("ratio", scale)
        });
    }

    fn pointer_event(&self, kind: &str, moved: (f64, f64)) {
        let Some(game) = &self.game else { return };
        let (x, y) = self.pointer.unwrap_or_default();
        game.call("__emit", |details| {
            details.set("target", "canvas")?;
            details.set("type", kind)?;
            details.set("clientX", x)?;
            details.set("clientY", y)?;
            details.set("movementX", moved.0)?;
            details.set("movementY", moved.1)?;
            details.set("buttons", self.buttons)?;
            details.set("pointerId", 1)
        });
    }

    fn redraw(&mut self, events: &ActiveEventLoop) {
        std::thread::sleep(SHORTEST_FRAME.saturating_sub(self.last_frame.elapsed()));
        self.last_frame = Instant::now();
        let Some(game) = &self.game else { return };
        self.frame += 1;
        let wanted = self.options.frames;
        if wanted == Some(self.frame) && self.options.screenshot.is_some() {
            bruin_render::request_screenshot();
        }
        // Every frame, since a window losing focus lets go of its keys.
        for code in &self.options.press {
            key(game, code, true, false);
        }
        game.call("__frame", |_| Ok(()));
        let Some(wanted) = wanted else { return };
        let late = self.frame >= wanted + CAPTURE_FRAMES;
        let picture = bruin_render::take_screenshot();
        if let (Some(path), Some(shot)) = (&self.options.screenshot, &picture) {
            let saved = image::save_buffer(
                path,
                &shot.pixels,
                shot.width,
                shot.height,
                image::ColorType::Rgba8,
            );
            if let Err(error) = saved {
                self.outcome = Err(format!("could not save the screenshot: {error}"));
            }
        }
        let done = match self.options.screenshot {
            Some(_) => picture.is_some() || late,
            None => self.frame >= wanted,
        };
        if done {
            if self.options.screenshot.is_some() && picture.is_none() {
                self.outcome = Err("no screenshot arrived".into());
            }
            if game.failed() {
                self.outcome = Err("the game threw an error".into());
            }
            events.exit();
        }
    }
}

fn key(game: &Game, code: &str, down: bool, repeat: bool) {
    // winit's names are the web's, but for the command keys.
    let code = code.replace("Super", "Meta");
    game.call("__emit", |details| {
        details.set("target", "window")?;
        details.set("type", if down { "keydown" } else { "keyup" })?;
        details.set("key", if code.starts_with("Meta") { "Meta" } else { "" })?;
        details.set("repeat", repeat)?;
        details.set("code", code.as_str())
    });
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        if let Err(error) = self.start(events) {
            self.outcome = Err(error);
            events.exit();
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(game) = &self.game {
                    self.resized(game);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let (Some(game), PhysicalKey::Code(code)) = (&self.game, event.physical_key) else {
                    return;
                };
                let down = event.state == ElementState::Pressed;
                key(game, &format!("{code:?}"), down, event.repeat);
            }
            WindowEvent::Focused(false) => {
                self.buttons = 0;
                if let Some(game) = &self.game {
                    game.call("__emit", |details| {
                        details.set("target", "window")?;
                        details.set("type", "blur")
                    });
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let Some(window) = &self.window else { return };
                let PhysicalPosition { x, y } = position;
                let scale = window.scale_factor();
                let now = (x / scale, y / scale);
                let before = self.pointer.replace(now).unwrap_or(now);
                self.pointer_event("pointermove", (now.0 - before.0, now.1 - before.1));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let bit = match button {
                    MouseButton::Left => 1,
                    MouseButton::Right => 2,
                    MouseButton::Middle => 4,
                    _ => return,
                };
                if state == ElementState::Pressed {
                    self.buttons |= bit;
                    self.pointer_event("pointerdown", (0.0, 0.0));
                } else {
                    self.buttons &= !bit;
                    self.pointer_event("pointerup", (0.0, 0.0));
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let Some(game) = &self.game else { return };
                // A browser counts down as positive, in pixels or lines.
                let (amount, mode) = match delta {
                    MouseScrollDelta::LineDelta(_, y) => (-f64::from(y), 1),
                    MouseScrollDelta::PixelDelta(p) => (-p.y, 0),
                };
                game.call("__emit", |details| {
                    details.set("target", "canvas")?;
                    details.set("type", "wheel")?;
                    details.set("deltaY", amount)?;
                    details.set("deltaMode", mode)
                });
            }
            WindowEvent::DroppedFile(path) => {
                let (Some(game), Ok(bytes)) = (&self.game, std::fs::read(&path)) else {
                    return;
                };
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                game.call("__drop", |details| {
                    let bytes = TypedArray::new(details.ctx().clone(), bytes)?;
                    details.set("name", name.as_ref())?;
                    details.set("bytes", bytes)
                });
            }
            WindowEvent::RedrawRequested => self.redraw(events),
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        // A locked pointer does not move, so its movement comes from the mouse.
        if let (DeviceEvent::MouseMotion { delta }, Some(game)) = (event, &self.game) {
            game.call("__locked_motion", |details| {
                details.set("movementX", delta.0)?;
                details.set("movementY", delta.1)?;
                details.set("buttons", self.buttons)
            });
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}
