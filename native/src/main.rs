// mochy drawn natively, opens the window and feeds it input, or renders frames headless with --snapshot and --bench

// a release build on windows opens no console window behind the app
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audio;
mod backend;
mod canvas;
mod gfx;
#[cfg(target_os = "linux")]
mod gnome_panel;
mod images;
mod pages;
mod shell;
mod theme;
mod transport;
#[cfg(target_os = "linux")]
mod tray;
mod ui;
mod widgets;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, ResizeDirection, UserAttentionType, Window, WindowAttributes, WindowId};

// the window's size and smallest size
const WINDOW_WIDTH: f32 = 1240.0;
const WINDOW_HEIGHT: f32 = 800.0;
const MIN_WIDTH: f32 = 640.0;
const MIN_HEIGHT: f32 = 540.0;

// while the window is hidden, playback is looked after this often, so the next song still starts and errors still show
const BACKGROUND_TICK: Duration = Duration::from_millis(250);

// how close to the window's edge the pointer has to be to resize a window that has no frame of its own
const RESIZE_EDGE: f32 = 6.0;

// two presses on the top strip this close together maximise the window
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

// the strip along the top that drags the window, matching finder's 52pt unified toolbar on mac
const DRAG_STRIP: f32 = if cfg!(target_os = "macos") { 52.0 } else { 44.0 };

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--audio-check") {
        if let Err(e) = audio_check() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--snapshot" || a == "--bench") {
        if let Err(e) = headless(&args) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    let event_loop = match EventLoop::with_user_event().build() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Couldn't start the window system ({e}).");
            std::process::exit(1);
        }
    };
    let mut app = App { running: None, proxy: Arc::new(Mutex::new(event_loop.create_proxy())) };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("The window closed unexpectedly ({e}).");
    }
}

struct App {
    running: Option<Running>,
    // how the backend's thread nudges the window when an answer lands
    proxy: Arc<Mutex<EventLoopProxy<()>>>,
}

struct WindowView {
    // drop the surface before the window so wgpu releases swapchain bindings before wl_surface
    surface: wgpu::Surface<'static>,
    window: Arc<Window>,
    config: wgpu::SurfaceConfiguration,
}

struct Running {
    view: Option<WindowView>,
    gpu: gfx::Gpu,
    renderer: gfx::Renderer,
    text: gfx::TextSystem,
    scene: gfx::Scene,
    ui: ui::Ui,
    shell: shell::Shell,
    modifiers: ModifiersState,
    started: Instant,
    last_frame: Instant,
    last_logical_size: LogicalSize<f32>,
    last_scale: f64,
    last_maximized: bool,
    preferred_format: wgpu::TextureFormat,
    focused: bool,
    occluded: bool,
    // wayland pauses frame callbacks when minimized without Occluded events, so stalled redraws switch to background ticks
    redraw_pending_since: Option<Instant>,
    frame_stalled: bool,
    // set when input or backend replies land, or when animations want another frame right away
    dirty: bool,
    next_wake: Option<Instant>,
    // when the hidden-window playback tick runs next
    next_background: Option<Instant>,
    // the resize edge under the pointer on a frameless window, and when the top strip was last pressed
    edge: Option<ResizeDirection>,
    chrome_pressed: Option<Instant>,
    pending_show: Option<Option<String>>,
    close_requested: bool,
    // tells macos the app is busy while music plays, so a hidden window isn't put to sleep
    #[cfg(target_os = "macos")]
    awake: mac_activity::Awake,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        let proxy = self.proxy.clone();
        let wake: backend::Wake = Arc::new(move || {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(());
            }
        });
        match Running::open(event_loop, wake) {
            Ok(r) => self.running = Some(r),
            Err(e) => {
                eprintln!("{e}");
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(r) = &mut self.running else { return };
        let Some(window) = r.view.as_ref().filter(|v| v.window.id() == id).map(|v| v.window.clone()) else {
            return;
        };
        let scale = window.scale_factor();
        r.last_scale = scale;
        match event {
            WindowEvent::CloseRequested => {
                r.request_close();
                if r.close_requested {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => r.resize(size.width, size.height),
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                r.resize(size.width, size.height);
            }
            WindowEvent::Focused(focused) => {
                r.focused = focused;
                #[cfg(target_os = "linux")]
                r.shell.set_tray_window_state(true, focused);
            }
            WindowEvent::Occluded(hidden) => {
                r.occluded = hidden;
                if hidden {
                    r.redraw_pending_since = None;
                    r.frame_stalled = false;
                } else {
                    r.dirty = true;
                }
                r.shell.set_hidden(hidden || r.frame_stalled);
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (x, y) = ((position.x / scale) as f32, (position.y / scale) as f32);
                r.ui.input.moved(x, y);
                r.update_edge(x, y);
                r.dirty = true;
            }
            WindowEvent::CursorLeft { .. } => {
                r.ui.input.left();
                r.dirty = true;
            }
            // ctrl-click is the mac's right click
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } if cfg!(target_os = "macos") && r.modifiers.control_key() => {
                r.ui.input.secondary = true;
                r.dirty = true;
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => {
                r.ui.input.secondary = true;
                r.dirty = true;
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Back, .. } => {
                r.ui.input.back = true;
                r.dirty = true;
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let down = state == ElementState::Pressed;
                let on_chrome = r.ui.input.pointer.is_some_and(|(_, y)| y < DRAG_STRIP) && !r.ui.over_anything();
                let edge = r.edge.filter(|_| down);
                if let Some(edge) = edge {
                    let _ = window.drag_resize_window(edge);
                } else if down && on_chrome {
                    // a second press soon after the first maximises, like double-clicking a title bar
                    let double = r.chrome_pressed.is_some_and(|at| at.elapsed() < DOUBLE_CLICK);
                    r.chrome_pressed = Some(Instant::now());
                    if double && !cfg!(target_os = "macos") {
                        window.set_maximized(!window.is_maximized());
                    } else {
                        let _ = window.drag_window();
                    }
                } else {
                    r.ui.input.button(down);
                }
                r.dirty = true;
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy, direct) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (-x * 48.0, -y * 48.0, false),
                    MouseScrollDelta::PixelDelta(p) => (-(p.x / scale) as f32, -(p.y / scale) as f32, true),
                };
                // a plain mouse wheel moves shelves sideways while shift is held, like in a browser
                let (dx, dy) = if r.modifiers.shift_key() && dx == 0.0 { (dy, 0.0) } else { (dx, dy) };
                r.ui.input.scrolled(dx, dy, direct);
                r.dirty = true;
            }
            WindowEvent::ModifiersChanged(m) => r.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                // the mac's command key, ctrl everywhere else
                let cmd = if cfg!(target_os = "macos") { r.modifiers.super_key() } else { r.modifiers.control_key() };
                if r.ui.has_focus() {
                    match &event.logical_key {
                        Key::Named(NamedKey::Backspace) => {
                            r.ui.input.backspace = true;
                            r.dirty = true;
                            return;
                        }
                        Key::Named(NamedKey::Enter) => {
                            r.ui.input.enter = true;
                            r.dirty = true;
                            return;
                        }
                        Key::Named(NamedKey::Escape) => {
                            r.ui.input.escape = true;
                            r.dirty = true;
                            return;
                        }
                        Key::Character(c) if cmd && c.eq_ignore_ascii_case("v") => {
                            r.ui.input.paste = true;
                            r.dirty = true;
                            return;
                        }
                        Key::Character(c) if cmd && c == "," && !event.repeat => {
                            r.ui.blur();
                            if r.shell.shortcut(",", true, r.modifiers.alt_key()) {
                                r.dirty = true;
                            }
                            return;
                        }
                        _ => {}
                    }
                    if !cmd && !r.modifiers.alt_key() {
                        if let Some(txt) = event.text.as_deref() {
                            if !txt.is_empty() && !txt.chars().all(char::is_control) {
                                r.ui.input.typed.push_str(txt);
                                r.dirty = true;
                            }
                        }
                    }
                    return;
                }
                if event.repeat {
                    return;
                }
                let key = match &event.logical_key {
                    Key::Character(c) => c.to_lowercase(),
                    Key::Named(NamedKey::Space) => " ".to_string(),
                    Key::Named(NamedKey::ArrowRight) => "right".to_string(),
                    Key::Named(NamedKey::ArrowLeft) => "left".to_string(),
                    Key::Named(NamedKey::Escape) => "escape".to_string(),
                    _ => return,
                };
                if r.shell.shortcut(&key, cmd, r.modifiers.alt_key()) {
                    r.dirty = true;
                }
            }
            WindowEvent::RedrawRequested => r.frame(),
            _ => {}
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, _event: ()) {
        if let Some(r) = &mut self.running {
            r.dirty = true;
            if r.view.is_some() && !r.occluded && !r.frame_stalled {
                r.queue_redraw(Instant::now());
            }
        }
    }

    // only redraws while something is moving, on input, or when a scheduled tick (hero turn, progress bar) comes due
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(r) = &mut self.running else { return };
        if r.close_requested {
            event_loop.exit();
            return;
        }
        #[cfg(target_os = "macos")]
        r.awake.set(r.shell.playing());
        let now = Instant::now();
        if r.view.is_some()
            && !r.occluded
            && !r.frame_stalled
            && r.redraw_pending_since
                .is_some_and(|at| now.saturating_duration_since(at) >= BACKGROUND_TICK)
        {
            r.frame_stalled = true;
            r.shell.set_hidden(true);
            r.dirty = true;
        }
        if r.view.is_none() || r.occluded || r.frame_stalled {
            // nothing is drawn, but the music and tray actions are still looked after
            let active = r.shell.needs_background();
            if r.dirty || (active && r.next_background.is_none_or(|at| now >= at)) {
                r.dirty = false;
                r.shell.background(r.started.elapsed().as_secs_f32());
                r.apply_window_requests();
                if r.close_requested {
                    event_loop.exit();
                    return;
                }
                if let Some(token) = r.pending_show.take() {
                    r.show_window(event_loop, token);
                }
                r.next_background = r.shell.needs_background().then_some(now + BACKGROUND_TICK);
            }
            if r.view.is_none() || r.occluded || r.frame_stalled {
                let wakeup = r
                    .next_background
                    .into_iter()
                    .chain(r.redraw_pending_since.map(|at| at + BACKGROUND_TICK))
                    .min();
                if let Some(at) = wakeup {
                    event_loop.set_control_flow(ControlFlow::WaitUntil(at));
                } else {
                    event_loop.set_control_flow(ControlFlow::Wait);
                }
                return;
            }
        }
        #[cfg(target_os = "linux")]
        if r.dirty {
            // process tray commands right away even if a recent minimize paused wayland frame callbacks
            r.shell.poll_tray();
            r.shell.sync_tray();
            r.apply_window_requests();
            if r.close_requested {
                event_loop.exit();
                return;
            }
            if let Some(token) = r.pending_show.take() {
                r.show_window(event_loop, token);
            }
            if r.view.is_none() || r.occluded {
                let wakeup = r.shell.needs_background().then_some(now + BACKGROUND_TICK);
                if let Some(at) = wakeup {
                    event_loop.set_control_flow(ControlFlow::WaitUntil(at));
                } else {
                    event_loop.set_control_flow(ControlFlow::Wait);
                }
                return;
            }
        }
        let due = r.next_wake.is_some_and(|at| now >= at);
        if r.dirty || due {
            r.dirty = false;
            r.next_wake = None;
            r.queue_redraw(now);
        }
        let deadline = r
            .next_wake
            .into_iter()
            .chain(r.redraw_pending_since.map(|at| at + BACKGROUND_TICK))
            .min();
        if let Some(at) = deadline {
            event_loop.set_control_flow(ControlFlow::WaitUntil(at));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

impl Running {
    fn open(event_loop: &ActiveEventLoop, wake: backend::Wake) -> Result<Self, String> {
        let logical = LogicalSize::new(WINDOW_WIDTH, WINDOW_HEIGHT);
        let attrs = build_window_attributes(logical, false, None);
        let window = Arc::new(event_loop.create_window(attrs).map_err(|e| format!("Couldn't open the window ({e})."))?);
        #[cfg(target_os = "macos")]
        style_macos_window(&window);
        let instance = gfx::Gpu::instance();
        let surface = instance.create_surface(window.clone()).map_err(|e| format!("Couldn't draw into the window ({e})."))?;
        let gpu = gfx::Gpu::new(instance, Some(&surface))?;
        let last_scale = window.scale_factor();
        let view = configure_window_view(&gpu, window, surface, None)?;
        let preferred_format = view.config.format;

        let text = gfx::TextSystem::new_fast(wake.clone());
        let mut renderer = gfx::Renderer::new(&gpu, &text);
        let mut shell = shell::Shell::new(&gpu, &mut renderer, wake)?;
        #[cfg(target_os = "linux")]
        shell.start_tray();
        Ok(Self {
            view: Some(view),
            gpu,
            renderer,
            text,
            scene: gfx::Scene::new(),
            ui: ui::Ui::new(),
            shell,
            modifiers: ModifiersState::empty(),
            started: Instant::now(),
            last_frame: Instant::now(),
            last_logical_size: logical,
            last_scale,
            last_maximized: false,
            preferred_format,
            focused: true,
            occluded: false,
            redraw_pending_since: None,
            frame_stalled: false,
            dirty: true,
            next_wake: None,
            next_background: None,
            edge: None,
            chrome_pressed: None,
            pending_show: None,
            close_requested: false,
            #[cfg(target_os = "macos")]
            awake: mac_activity::Awake::default(),
        })
    }

    // a frameless window resizes from its edges, the pointer changes over them and a press there starts the resize
    fn update_edge(&mut self, x: f32, y: f32) {
        // the maximised flag is read once a frame, since asking the window on every mouse move can be a round trip to the display server
        if cfg!(target_os = "macos") || self.shell.maximized {
            self.edge = None;
            return;
        }
        let Some(view) = &self.view else { return };
        let size = view.window.inner_size();
        let scale = view.window.scale_factor() as f32;
        let (w, h) = (size.width as f32 / scale, size.height as f32 / scale);
        let (left, right, top, bottom) = (x < RESIZE_EDGE, x > w - RESIZE_EDGE, y < RESIZE_EDGE, y > h - RESIZE_EDGE);
        let edge = match (left, right, top, bottom) {
            (true, _, true, _) => Some(ResizeDirection::NorthWest),
            (_, true, true, _) => Some(ResizeDirection::NorthEast),
            (true, _, _, true) => Some(ResizeDirection::SouthWest),
            (_, true, _, true) => Some(ResizeDirection::SouthEast),
            (true, ..) => Some(ResizeDirection::West),
            (_, true, ..) => Some(ResizeDirection::East),
            (_, _, true, _) => Some(ResizeDirection::North),
            (.., true) => Some(ResizeDirection::South),
            _ => None,
        };
        if edge != self.edge {
            self.edge = edge;
            let cursor = match edge {
                Some(ResizeDirection::West | ResizeDirection::East) => CursorIcon::EwResize,
                Some(ResizeDirection::North | ResizeDirection::South) => CursorIcon::NsResize,
                Some(ResizeDirection::NorthWest | ResizeDirection::SouthEast) => CursorIcon::NwseResize,
                Some(ResizeDirection::NorthEast | ResizeDirection::SouthWest) => CursorIcon::NeswResize,
                None => CursorIcon::Default,
            };
            view.window.set_cursor(cursor);
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        if let Some(view) = &mut self.view {
            let scale = view.window.scale_factor();
            self.last_scale = scale;
            if !view.window.is_maximized() {
                self.last_logical_size = LogicalSize::new((width as f64 / scale) as f32, (height as f64 / scale) as f32);
            }
            view.config.width = width;
            view.config.height = height;
            view.surface.configure(&self.gpu.device, &view.config);
            self.dirty = true;
            self.queue_redraw(Instant::now());
        }
    }

    fn queue_redraw(&mut self, now: Instant) {
        if let Some(view) = &self.view {
            self.redraw_pending_since.get_or_insert(now);
            view.window.request_redraw();
        }
    }

    fn frame(&mut self) {
        let Some(view_state) = &mut self.view else { return };
        let now = Instant::now();
        self.redraw_pending_since = None;
        if self.frame_stalled {
            self.frame_stalled = false;
            self.shell.set_hidden(self.occluded);
        }
        let dt = (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let time = self.started.elapsed().as_secs_f32();

        if self.text.poll_fonts() {
            self.dirty = true;
        }
        self.shell.pump(&self.gpu, &mut self.renderer);
        let size = view_state.window.inner_size();
        let scale = view_state.window.scale_factor() as f32;
        let (lw, lh) = (size.width as f32 / scale, size.height as f32 / scale);
        self.scene.begin(lw, lh, scale);
        self.ui.begin(time, dt);
        self.shell.frame(&mut self.ui, &mut self.scene, &mut self.text, time);
        let ui_moving = self.ui.end();

        let frame = match view_state.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                view_state.surface.configure(&self.gpu.device, &view_state.config);
                self.dirty = true;
                return;
            }
            _ => return,
        };
        let target_view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let target = Some((&target_view, view_state.config.format));
        self.renderer.render(&self.gpu, &mut self.scene, &mut self.text, size.width, size.height, target);
        view_state.window.pre_present_notify();
        self.gpu.queue.present(frame);
        self.shell.end_frame(&mut self.renderer);
        self.apply_window_requests();

        if self.view.is_none() || self.occluded {
            self.dirty = false;
            self.next_wake = None;
            return;
        }
        if ui_moving || self.close_requested {
            self.dirty = true;
            self.next_wake = None;
        } else if let Some(delay) = self.shell.next_wakeup(&self.ui, lh, time) {
            if delay.is_zero() {
                self.dirty = true;
                self.next_wake = None;
            } else {
                self.next_wake = Some(Instant::now() + delay);
            }
        } else {
            self.next_wake = None;
        }
    }

    fn request_close(&mut self) {
        if self.shell.should_close_to_tray() {
            self.hide_to_tray();
        } else {
            self.close_requested = true;
        }
    }

    fn hide_to_tray(&mut self) {
        let Some(view) = self.view.take() else { return };
        self.last_maximized = view.window.is_maximized();
        let size = view.window.inner_size();
        let scale = view.window.scale_factor();
        self.last_scale = scale;
        if !self.last_maximized && size.width > 0 && size.height > 0 {
            self.last_logical_size = LogicalSize::new((size.width as f64 / scale) as f32, (size.height as f64 / scale) as f32);
        }
        self.edge = None;
        self.chrome_pressed = None;
        self.modifiers = ModifiersState::empty();
        self.focused = false;
        self.redraw_pending_since = None;
        self.frame_stalled = false;
        self.dirty = false;
        self.next_wake = None;
        self.pending_show = None;
        if is_wayland_window(&view.window) {
            // winit ignores set_visible(false) on wayland, so dropping view destroys only the toplevel while keeping gpu and audio alive
            drop(view);
        } else {
            view.window.set_visible(false);
            self.occluded = true;
            self.view = Some(view);
        }
        self.shell.set_hidden(true);
        #[cfg(target_os = "linux")]
        self.shell.set_tray_window_state(false, false);
    }

    fn show_window(&mut self, event_loop: &ActiveEventLoop, token: Option<String>) {
        if let Some(view) = &self.view {
            let is_wayland = is_wayland_window(&view.window);
            if is_wayland && self.frame_stalled && token.is_some() {
                // recreate minimized wayland window so the compositor applies the fresh tray xdg activation token
                self.view = None;
            } else {
                view.window.set_visible(true);
                view.window.set_minimized(false);
                view.window.focus_window();
                if is_wayland {
                    view.window.request_user_attention(Some(UserAttentionType::Critical));
                }
                self.occluded = false;
                self.frame_stalled = false;
                self.shell.set_hidden(false);
                #[cfg(target_os = "linux")]
                self.shell.set_tray_window_state(true, self.focused);
                self.dirty = true;
                self.queue_redraw(Instant::now());
                return;
            }
        }
        let attrs = build_window_attributes(self.last_logical_size, self.last_maximized, token);
        let Ok(window) = event_loop.create_window(attrs).map(Arc::new) else {
            return;
        };
        #[cfg(target_os = "macos")]
        style_macos_window(&window);
        let Ok(surface) = self.gpu.instance.create_surface(window.clone()) else {
            return;
        };
        let Ok(view) = configure_window_view(&self.gpu, window, surface, Some(self.preferred_format)) else {
            return;
        };
        self.view = Some(view);
        self.last_frame = Instant::now();
        self.focused = true;
        self.occluded = false;
        self.frame_stalled = false;
        self.redraw_pending_since = None;
        self.shell.set_hidden(false);
        #[cfg(target_os = "linux")]
        self.shell.set_tray_window_state(true, true);
        self.dirty = true;
        self.queue_redraw(Instant::now());
    }

    fn apply_window_requests(&mut self) {
        if let Some(view) = &self.view {
            self.shell.maximized = view.window.is_maximized();
        }
        match self.shell.window_request.take() {
            Some(shell::WindowRequest::Minimize) => {
                if let Some(view) = &self.view {
                    view.window.set_minimized(true);
                }
            }
            Some(shell::WindowRequest::ToggleMaximize) => {
                if let Some(view) = &self.view {
                    view.window.set_maximized(!view.window.is_maximized());
                }
            }
            Some(shell::WindowRequest::Close) => self.request_close(),
            Some(shell::WindowRequest::Hide) => self.hide_to_tray(),
            Some(shell::WindowRequest::Show) => {
                #[cfg(target_os = "linux")]
                let token = self.shell.take_tray_activation_token();
                #[cfg(not(target_os = "linux"))]
                let token = None;
                self.pending_show = Some(token);
            }
            Some(shell::WindowRequest::Quit) => self.close_requested = true,
            None => {}
        }
    }
}

fn is_wayland_window(window: &Window) -> bool {
    #[cfg(target_os = "linux")]
    {
        use winit::platform::wayland::WindowExtWayland;
        window.xdg_toplevel().is_some()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = window;
        false
    }
}

fn build_window_attributes(
    size: LogicalSize<f32>,
    maximized: bool,
    activation_token: Option<String>,
) -> WindowAttributes {
    let attrs = Window::default_attributes()
        .with_title("Mochy")
        .with_inner_size(size)
        .with_min_inner_size(LogicalSize::new(MIN_WIDTH, MIN_HEIGHT))
        .with_maximized(maximized);
    // the mac keeps its own traffic lights, sitting on top of our content
    #[cfg(target_os = "macos")]
    let attrs = {
        use winit::platform::macos::WindowAttributesExtMacOS;
        attrs.with_titlebar_transparent(true).with_title_hidden(true).with_fullsize_content_view(true)
    };
    // windows and linux draw their own window buttons, so the system's title bar goes, and the taskbar gets the app's icon
    #[cfg(not(target_os = "macos"))]
    let attrs = attrs.with_decorations(false).with_window_icon(window_icon());
    #[cfg(target_os = "linux")]
    let attrs = {
        use winit::platform::wayland::WindowAttributesExtWayland;
        let attrs = attrs.with_name("mochy", "mochy");
        if let Some(token) = activation_token {
            use winit::platform::startup_notify::WindowAttributesExtStartupNotify;
            attrs.with_activation_token(winit::window::ActivationToken::from_raw(token))
        } else {
            attrs
        }
    };
    #[cfg(not(target_os = "linux"))]
    let _ = activation_token;
    #[cfg(target_os = "windows")]
    let attrs = {
        use winit::platform::windows::WindowAttributesExtWindows;
        attrs.with_undecorated_shadow(true)
    };
    attrs
}

fn configure_window_view(
    gpu: &gfx::Gpu,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    preferred_format: Option<wgpu::TextureFormat>,
) -> Result<WindowView, String> {
    let caps = surface.get_capabilities(&gpu.adapter);
    let format = preferred_format
        .filter(|f| caps.formats.contains(f))
        .or_else(|| caps.formats.iter().copied().find(|f| !f.is_srgb()))
        .or_else(|| caps.formats.first().copied())
        .ok_or("This window can't be drawn into.")?;
    let size = window.inner_size();
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: size.width.max(1),
        height: size.height.max(1),
        present_mode: wgpu::PresentMode::AutoVsync,
        desired_maximum_frame_latency: 2,
        alpha_mode: caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto),
        view_formats: vec![],
    };
    surface.configure(&gpu.device, &config);
    Ok(WindowView { surface, window, config })
}

// macos naps apps whose windows are hidden, which held back the next song, so an activity held while playing keeps it awake
#[cfg(target_os = "macos")]
mod mac_activity {
    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, NSString};

    #[derive(Default)]
    pub struct Awake {
        token: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    }

    impl Awake {
        pub fn set(&mut self, on: bool) {
            match (on, self.token.is_some()) {
                (true, false) => {
                    let info = NSProcessInfo::processInfo();
                    let reason = NSString::from_str("Playing music");
                    self.token = Some(info.beginActivityWithOptions_reason(NSActivityOptions::UserInitiatedAllowingIdleSystemSleep, &reason));
                }
                (false, true) => {
                    if let Some(token) = self.token.take() {
                        unsafe { NSProcessInfo::processInfo().endActivity(&token) };
                    }
                }
                _ => {}
            }
        }
    }
}

// gives the window macos finder's unified toolbar traffic-light inset without showing a separator line
#[cfg(target_os = "macos")]
fn style_macos_window(window: &Window) {
    use objc2_app_kit::{NSView, NSWindowDidExitFullScreenNotification, NSWindowWillEnterFullScreenNotification};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else { return };
    let view: &NSView = unsafe { &*(appkit.ns_view.as_ptr() as *const NSView) };
    let Some(ns_window) = view.window() else { return };
    set_finder_toolbar(&ns_window, true);
    // in fullscreen the empty toolbar drops down with the menu bar as a blank gray strip over the rail, so it steps aside there
    unsafe {
        on_fullscreen_change(&ns_window, NSWindowWillEnterFullScreenNotification, false);
        on_fullscreen_change(&ns_window, NSWindowDidExitFullScreenNotification, true);
    }
}

// puts the empty unified toolbar that insets the traffic lights on the window, or takes it off
#[cfg(target_os = "macos")]
fn set_finder_toolbar(ns_window: &objc2_app_kit::NSWindow, on: bool) {
    use objc2::MainThreadOnly;
    use objc2_app_kit::{NSToolbar, NSWindowToolbarStyle};

    if !on {
        ns_window.setToolbar(None);
        return;
    }
    let Some(mtm) = objc2::MainThreadMarker::new() else { return };
    let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), objc2_foundation::ns_string!("mochy-toolbar"));
    ns_window.setToolbar(Some(&toolbar));
    ns_window.setToolbarStyle(NSWindowToolbarStyle::Unified);
}

// turns the toolbar on or off whenever this window posts the given fullscreen notification
#[cfg(target_os = "macos")]
unsafe fn on_fullscreen_change(ns_window: &objc2_app_kit::NSWindow, name: &objc2_foundation::NSNotificationName, toolbar: bool) {
    use objc2_app_kit::NSWindow;
    use objc2_foundation::{NSNotification, NSNotificationCenter};

    let block = block2::RcBlock::new(move |note: std::ptr::NonNull<NSNotification>| {
        let Some(window) = note.as_ref().object().and_then(|o| o.downcast::<NSWindow>().ok()) else { return };
        set_finder_toolbar(&window, toolbar);
    });
    let token = NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(Some(name), Some(ns_window), None, &block);
    // the window lives as long as the app, so the observer is kept for good rather than removed
    std::mem::forget(token);
}

// the app's icon for the taskbar and window switcher on windows and linux
#[cfg(not(target_os = "macos"))]
fn window_icon() -> Option<winit::window::Icon> {
    let decoded = image::load_from_memory(include_bytes!("../assets/app-icons/128x128@2x.png")).ok()?.to_rgba8();
    let (w, h) = decoded.dimensions();
    winit::window::Icon::from_rgba(decoded.into_raw(), w, h).ok()
}

// --snapshot out.png saves a frame, --bench n times n, and both take --scale --time --size --scroll --sidebar --pane --tab --pick --open --full --full-at --queue and --pointer x,y
fn headless(args: &[String]) -> Result<(), String> {
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    let number = |name: &str, default: f32| value(name).and_then(|v| v.parse().ok()).unwrap_or(default);
    let pair = |name: &str| value(name).and_then(|s| s.split_once(['x', ','])).and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)));
    let scale = number("--scale", 2.0);
    let time = number("--time", 8.0);
    let (w, h) = pair("--size").unwrap_or((WINDOW_WIDTH, WINDOW_HEIGHT));
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);

    let profile = args.iter().any(|a| a == "--profile");
    let t0 = Instant::now();
    let gpu = gfx::Gpu::new(gfx::Gpu::instance(), None)?;
    let t_gpu = t0.elapsed();
    let mut text = gfx::TextSystem::new();
    let t_text = t0.elapsed() - t_gpu;
    let mut renderer = gfx::Renderer::new(&gpu, &text);
    let t_ren = t0.elapsed() - t_gpu - t_text;
    let mut shell = shell::Shell::new(&gpu, &mut renderer, Arc::new(|| {}))?;
    let t_shell = t0.elapsed() - t_gpu - t_text - t_ren;
    if profile {
        let info = gpu.adapter.get_info();
        println!("adapter: {} ({:?}, {:?})", info.name, info.device_type, info.backend);
        println!(
            "startup: total={:.1}ms gpu={:.1}ms text={:.1}ms renderer={:.1}ms shell={:.1}ms",
            t0.elapsed().as_secs_f64() * 1000.0,
            t_gpu.as_secs_f64() * 1000.0,
            t_text.as_secs_f64() * 1000.0,
            t_ren.as_secs_f64() * 1000.0,
            t_shell.as_secs_f64() * 1000.0,
        );
    }
    shell.sidebar_open = args.iter().any(|a| a == "--sidebar");
    shell.pane = match value("--pane").map(String::as_str) {
        Some("queue") => Some(shell::PaneTab::Queue),
        Some("lyrics") => Some(shell::PaneTab::Lyrics),
        _ => None,
    };
    shell.tab = match value("--tab").map(String::as_str) {
        Some("library") => shell::Tab::Library,
        Some("search") => shell::Tab::Search,
        _ => shell::Tab::Home,
    };
    let t_ui0 = Instant::now();
    let mut ui = ui::Ui::new();
    if profile {
        println!("ui/icons startup: {:.1}ms", t_ui0.elapsed().as_secs_f64() * 1000.0);
    }
    ui.input.pointer = pair("--pointer");
    let mut scene = gfx::Scene::new();
    // a stand-in for the window's surface, so headless runs go through the same last copy a real window does
    let surface_format = wgpu::TextureFormat::Bgra8Unorm;
    let stand_in = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("stand-in surface"),
        size: wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: surface_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let stand_in = stand_in.create_view(&wgpu::TextureViewDescriptor::default());

    let pick = args.iter().any(|a| a == "--pick");
    let mut draw = |ui: &mut ui::Ui, shell: &mut shell::Shell, t: f32| {
        shell.pump_all(&gpu, &mut renderer);
        scene.begin(w, h, scale);
        ui.begin(t, 1.0 / 60.0);
        shell.frame(ui, &mut scene, &mut text, t);
        ui.end();
        renderer.render(&gpu, &mut scene, &mut text, pw, ph, Some((&stand_in, surface_format)));
        shell.end_frame(&mut renderer);
    };

    // frames keep coming until the feed, the covers it asked for and any lyrics have landed, or twenty seconds pass
    let deadline = Instant::now() + Duration::from_secs(45);
    draw(&mut ui, &mut shell, time - 2.0);
    let mut picked = false;
    // a home with no songs on it plays the first playlist instead, so a picked song is always there to look at
    let mut borrowed = false;
    while shell.waiting() || shell.route_waiting() || (pick && !picked) {
        if pick && !picked && !shell.waiting() && !shell.route_waiting() {
            if borrowed {
                picked = shell.play_route();
                shell.route = None;
                if !picked {
                    eprintln!("nothing on the home page could be played");
                    break;
                }
            } else if shell.pick_first() {
                picked = true;
            } else {
                borrowed = shell.open_first();
                if !borrowed {
                    break;
                }
            }
        }
        if Instant::now() > deadline {
            eprintln!("still waiting on the network after 45 seconds, saving what's there");
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        draw(&mut ui, &mut shell, time - 2.0);
    }
    // an album or playlist page, the full player (pinned partway open with --full-at) and its queue, each waiting for what it asks for
    let flag = |name: &str| args.iter().any(|a| a == name);
    if flag("--open") {
        if shell.open_first() {
            shell.route_progress = Some(1.0);
        } else {
            eprintln!("this time youtube's home has no albums or playlists on it to open");
        }
    }
    if let Some(q) = value("--search") {
        shell.snapshot_search(q);
        let deadline = Instant::now() + Duration::from_secs(20);
        while shell.route_waiting() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            draw(&mut ui, &mut shell, time - 2.0);
        }
        if flag("--open-artist") && !shell.snapshot_open_artist() {
            eprintln!("that search found no artist to open");
        }
        if flag("--play-result") {
            if shell.snapshot_play_result() {
                // the song's stream and lyrics come next, so they're waited for too
                let deadline = Instant::now() + Duration::from_secs(25);
                while (shell.waiting() || !shell.player.has_song()) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(50));
                    draw(&mut ui, &mut shell, time - 2.0);
                }
            } else {
                eprintln!("that search found no song to play");
            }
        }
    }
    if flag("--fake-words") {
        shell.fake_word_timing();
    }
    // a moment into the song, so the lyrics have a line being sung
    if let Some(at) = value("--seek").and_then(|v| v.parse::<f64>().ok()) {
        shell.player.seek(at);
        std::thread::sleep(Duration::from_millis(400));
    }
    if flag("--full") {
        shell.full_open = true;
        shell.queue_open = flag("--queue");
        if flag("--menu") {
            shell.open_menu_for_current();
        }
        // pinned fully open unless asked otherwise, since the frames here never move the clock and the slide would never finish
        shell.full_progress = Some(value("--full-at").and_then(|v| v.parse().ok()).unwrap_or(1.0));
    }
    if flag("--settings") {
        shell.open_settings(value("--settings-cat").map(String::as_str), value("--settings-sub").map(String::as_str));
    }
    if flag("--onboarding") {
        shell.open_onboarding(value("--onboarding-step").map(String::as_str), value("--onboarding-modal").map(String::as_str));
    }
    draw(&mut ui, &mut shell, time - 2.0);
    let deadline = Instant::now() + Duration::from_secs(20);
    while (shell.waiting() || shell.route_waiting()) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        draw(&mut ui, &mut shell, time - 2.0);
    }
    // the next frames see hovers and scrolls and let their animations finish, a second apart
    if let Some(hero_idx) = value("--hero").and_then(|v| v.parse::<usize>().ok()) {
        // --hero-age leaves the slide that many seconds old, so a bench can run through the middle of it
        shell.set_hero(hero_idx, time - number("--hero-age", 3.0));
        draw(&mut ui, &mut shell, time - 1.5);
    }
    ui.scroll_to(ui::id("home"), number("--scroll", 0.0));
    draw(&mut ui, &mut shell, time - 1.0);
    draw(&mut ui, &mut shell, time);

    if let Some(n) = value("--bench").and_then(|v| v.parse::<u32>().ok()) {
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        text.shape_misses = 0;
        text.layout_hits = 0;
        let (start, mut cpu, mut ui_s, mut ren_s) = (Instant::now(), 0.0, 0.0, 0.0);
        let (mut plan_us, mut encode_us, mut submit_us) = (0u64, 0u64, 0u64);
        for i in 0..n {
            let frame = Instant::now();
            let t = time + i as f32 / 60.0;
            shell.pump(&gpu, &mut renderer);
            scene.begin(w, h, scale);
            ui.begin(t, 1.0 / 60.0);
            shell.frame(&mut ui, &mut scene, &mut text, t);
            ui.end();
            let mid = Instant::now();
            renderer.render(&gpu, &mut scene, &mut text, pw, ph, Some((&stand_in, surface_format)));
            shell.end_frame(&mut renderer);
            let done = Instant::now();
            ui_s += (mid - frame).as_secs_f64();
            ren_s += (done - mid).as_secs_f64();
            cpu += (done - frame).as_secs_f64();
            plan_us += renderer.last_stats.plan_us;
            encode_us += renderer.last_stats.encode_us;
            submit_us += renderer.last_stats.submit_us;
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        }
        let per = |secs: f64| secs * 1000.0 / n.max(1) as f64;
        let (total, cpu) = (per(start.elapsed().as_secs_f64()), per(cpu));
        println!("{n} frames at {pw}x{ph}: {total:.2} ms each, {cpu:.2} ms of it building and submitting, the rest waiting on the gpu");
        if profile {
            let s = renderer.last_stats;
            let nf = n.max(1) as f64;
            println!(
                "profile: ui={:.2}ms ren={:.2}ms (plan={:.2}ms enc={:.2}ms sub={:.2}ms) gpu_wait={:.2}ms | passes={} rpasses={} draws={} quads={} layers={} backdrops={} fills={} pool={} | text: cached={} misses={:.1}/f hits={:.1}/f",
                per(ui_s),
                per(ren_s),
                plan_us as f64 / 1000.0 / nf,
                encode_us as f64 / 1000.0 / nf,
                submit_us as f64 / 1000.0 / nf,
                total - cpu,
                s.passes,
                s.render_passes,
                s.draws,
                s.quads,
                s.layers,
                s.backdrops,
                s.fills,
                s.pool_items,
                text.cached_layouts(),
                text.shape_misses as f64 / nf,
                text.layout_hits as f64 / nf,
            );
        }
    }

    if let Some(path) = value("--snapshot") {
        let (width, height, pixels) = renderer.read_pixels(&gpu).ok_or("The frame couldn't be read back.")?;
        image::save_buffer(path, &pixels, width, height, image::ColorType::Rgba8).map_err(|e| format!("Couldn't save {path} ({e})."))?;
        println!("saved {path} ({width}x{height})");
    }
    Ok(())
}

// plays the first song on the home page with the volume at zero for a few seconds, to check streaming, decoding and the speaker without a sound
fn audio_check() -> Result<(), String> {
    let gpu = gfx::Gpu::new(gfx::Gpu::instance(), None)?;
    let text = gfx::TextSystem::new();
    let mut renderer = gfx::Renderer::new(&gpu, &text);
    let mut shell = shell::Shell::new(&gpu, &mut renderer, Arc::new(|| {}))?;
    shell.player.set_volume(0.0);
    let started = Instant::now();
    let mut picked = false;
    let mut reported_load = false;
    loop {
        shell.pump(&gpu, &mut renderer);
        if !picked && shell.feed_ready() {
            if !shell.pick_first() {
                return Err("This time youtube's home has no songs on it, only playlists. Run the check again.".into());
            }
            picked = true;
            println!("picked a song after {:.1}s", started.elapsed().as_secs_f32());
        }
        if let Some(e) = shell.player.error() {
            return Err(format!("playback failed: {e}"));
        }
        if !reported_load && shell.player.has_song() && !shell.player.buffering() {
            println!("first sound after {:.1}s, the song is {:.0}s long", started.elapsed().as_secs_f32(), shell.player.duration());
            reported_load = true;
        }
        if shell.player.position() > 4.0 {
            println!("played to {:.2}s, silently", shell.player.position());
            shell.player.seek(60.0);
            std::thread::sleep(Duration::from_millis(600));
            println!("after seeking to 60s the speaker is at {:.2}s", shell.player.position());
            return Ok(());
        }
        if started.elapsed() > Duration::from_secs(40) {
            return Err(format!("nothing played within 40s (picked: {picked}, position {:.2}s)", shell.player.position()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
