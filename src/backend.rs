//! The window loop (from KainzProcesses): winit + egui-winit for input, our CPU rasteriser for pixels, softbuffer
//! (GDI) to present. No GPU context, so the window opens in ~0.1 s and the process stays small.

use crate::app::App;
use crate::raster::Raster;
use egui::{ViewportBuilder, ViewportId};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

#[derive(Debug)]
pub enum UserEvent {
    Repaint(Duration),
    /// second launch: bring the window up
    Show,
    /// a global hotkey (sys::hotkeys ids)
    Hotkey(i32),
    /// Quit from the tray menu: really exit, whatever close-to-tray says
    Quit,
}

pub struct Opts {
    pub headless: bool,
    /// start minimized to the taskbar (the "start with Windows" launch)
    pub minimized: bool,
    /// the tray icon is on: a minimized start stays hidden in the tray instead
    pub tray: bool,
}

type Builder = Box<dyn FnOnce(&egui::Context, &Window, EventLoopProxy<UserEvent>) -> App>;

struct Runner {
    builder: Option<Builder>,
    vp: ViewportBuilder,
    headless: bool,
    minimized: bool,
    tray: bool,
    ctx: egui::Context,
    proxy: EventLoopProxy<UserEvent>,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    state: Option<egui_winit::State>,
    app: Option<App>,
    raster: Raster,
    info: egui::ViewportInfo,
    next_repaint: Option<Instant>,
    shown: bool,
}

pub fn run(vp: ViewportBuilder, opts: Opts, builder: Builder) {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build().expect("event loop");
    let proxy = event_loop.create_proxy();
    let ctx = egui::Context::default();
    {
        let proxy = proxy.clone();
        ctx.set_request_repaint_callback(move |info| {
            let _ = proxy.send_event(UserEvent::Repaint(info.delay));
        });
    }
    let mut r = Runner {
        builder: Some(builder),
        vp,
        headless: opts.headless,
        minimized: opts.minimized,
        tray: opts.tray,
        ctx,
        proxy,
        window: None,
        surface: None,
        state: None,
        app: None,
        raster: Raster::new(),
        info: Default::default(),
        next_repaint: Some(Instant::now()),
        shown: false,
    };
    let _ = event_loop.run_app(&mut r);
    if let Some(app) = r.app.as_mut() {
        app.on_exit();
    }
    crate::sys::tray::shutdown();
}

impl Runner {
    fn show(&mut self) {
        let Some(w) = self.window.clone() else { return };
        w.set_visible(true);
        if w.is_minimized() == Some(true) {
            w.set_minimized(false);
        }
        w.focus_window();
        crate::sys::force_foreground();
        self.wake();
    }

    /// The X button, Alt+F4 or the taskbar's Close: hide to the tray when that's on, else quit.
    fn close(&mut self, el: &ActiveEventLoop) {
        let (Some(w), Some(app)) = (self.window.clone(), self.app.as_mut()) else {
            el.exit();
            return;
        };
        if !self.headless && app.closes_to_tray() {
            w.set_visible(false);
            app.on_hide();
        } else {
            el.exit();
        }
    }

    fn paint(&mut self, el: &ActiveEventLoop) {
        let (Some(window), Some(state), Some(app)) = (self.window.clone(), self.state.as_mut(), self.app.as_mut()) else {
            return;
        };
        let t0 = Instant::now();
        egui_winit::update_viewport_info(&mut self.info, &self.ctx, &window, false);
        let mut raw = state.take_egui_input(&window);
        if self.headless {
            crate::script::feed(&mut raw);
        }
        raw.viewports.insert(ViewportId::ROOT, self.info.clone());
        let full = self.ctx.run_ui(raw, |ui| app.ui(ui));
        state.handle_platform_output(&window, full.platform_output);
        let ppp = full.pixels_per_point;
        let size = window.inner_size();
        let (w, h) = (size.width.max(1) as usize, size.height.max(1) as usize);
        self.raster.resize(w, h);
        self.raster.set_textures(&full.textures_delta);
        let prims = self.ctx.tessellate(full.shapes, ppp);
        self.raster.render(&prims, ppp, app.pal.window);
        self.raster.free_textures(&full.textures_delta);
        if let Some(surface) = self.surface.as_mut() {
            if surface.resize(NonZeroU32::new(w as u32).unwrap(), NonZeroU32::new(h as u32).unwrap()).is_ok() {
                if let Ok(mut buf) = surface.buffer_mut() {
                    if buf.len() == self.raster.fb.len() {
                        buf.copy_from_slice(&self.raster.fb);
                    }
                    let _ = buf.present();
                }
            }
        }
        if !self.shown && !self.headless {
            if self.minimized && self.tray {
                // start with Windows + tray icon: stay out of the taskbar until the icon (or Ctrl+Alt+T) opens it
            } else {
                window.set_visible(true);
                if self.minimized {
                    window.set_minimized(true);
                }
            }
            self.shown = true;
            crate::log("window shown");
        }
        let mut actions = Vec::new();
        let mut repaint = Duration::MAX;
        for (id, out) in full.viewport_output {
            if id != ViewportId::ROOT {
                continue;
            }
            repaint = out.repaint_delay;
            egui_winit::process_viewport_commands(&self.ctx, &mut self.info, out.commands, &window, &mut actions);
        }
        for a in actions {
            if let egui_winit::ActionRequested::Screenshot(cb) = a {
                let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &self.raster.rgba());
                cb.complete(std::sync::Arc::new(img));
            }
        }
        let close = self.info.events.iter().any(|e| matches!(e, egui::ViewportEvent::Close));
        let quit = self.app.as_mut().map_or(false, |a| std::mem::take(&mut a.quit_requested));
        self.info.events.clear();
        if close || quit {
            self.close(el);
            return;
        }
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        if let Some(app) = self.app.as_mut() {
            app.frame_ms = app.frame_ms * 0.9 + ms * 0.1;
        }
        if std::env::var_os("KTM_FRAMES").is_some() {
            crate::log(&format!("frame {ms:.2} ms ({} prims)", prims.len()));
        }
        if repaint < Duration::from_secs(3600) {
            self.schedule(Instant::now() + repaint);
        }
    }

    /// Ask for a frame. A hidden window gets no WM_PAINT, so headless runs (and the very first frame, which
    /// is painted before the window is shown) paint straight from about_to_wait.
    fn wake(&mut self) {
        if self.headless || !self.shown {
            self.schedule(Instant::now());
        } else if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn schedule(&mut self, at: Instant) {
        self.next_repaint = Some(self.next_repaint.map_or(at, |n| n.min(at)));
    }
}

impl ApplicationHandler<UserEvent> for Runner {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = egui_winit::create_winit_window_attributes(&self.ctx, self.vp.clone()).with_visible(false);
        let window = Rc::new(el.create_window(attrs).expect("window"));
        let context = softbuffer::Context::new(window.clone()).expect("softbuffer");
        self.surface = Some(softbuffer::Surface::new(&context, window.clone()).expect("surface"));
        let state = egui_winit::State::new(self.ctx.clone(), ViewportId::ROOT, &window, Some(window.scale_factor() as f32), None, Some(8192));
        self.state = Some(state);
        egui_winit::update_viewport_info(&mut self.info, &self.ctx, &window, true);
        if let Some(b) = self.builder.take() {
            self.app = Some(b(&self.ctx, &window, self.proxy.clone()));
        }
        self.window = Some(window.clone());
        self.wake();
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, ev: UserEvent) {
        match ev {
            UserEvent::Repaint(d) => {
                self.schedule(Instant::now() + d);
                if d.is_zero() {
                    self.wake();
                }
            }
            UserEvent::Show => self.show(),
            UserEvent::Quit => _el.exit(),
            UserEvent::Hotkey(id) => {
                if id == crate::sys::hotkeys::SHOW {
                    self.show();
                }
                if let Some(app) = self.app.as_mut() {
                    app.on_hotkey(id);
                }
                self.wake();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(window) = self.window.clone() else {
            return;
        };
        match &event {
            WindowEvent::CloseRequested => {
                self.close(el);
                return;
            }
            WindowEvent::RedrawRequested => {
                self.next_repaint = None;
                self.paint(el);
                return;
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.wake(),
            // the Input test page wants physical keys, scan codes and every button (sys::input)
            WindowEvent::KeyboardInput { event: e, is_synthetic: false, .. } => crate::sys::input::key(&e.physical_key, e.state.is_pressed(), e.repeat),
            WindowEvent::MouseInput { state, button, .. } => crate::sys::input::button(*button, state.is_pressed()),
            WindowEvent::MouseWheel { delta, .. } => crate::sys::input::wheel(*delta),
            WindowEvent::Focused(false) => crate::sys::input::blur(),
            _ => {}
        }
        if let Some(state) = self.state.as_mut() {
            if state.on_window_event(&window, &event).repaint {
                self.wake();
            }
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _id: winit::event::DeviceId, event: winit::event::DeviceEvent) {
        if let (winit::event::DeviceEvent::MouseMotion { delta }, Some(state)) = (event, self.state.as_mut()) {
            state.on_mouse_motion(delta);
            crate::sys::input::raw(delta.0, delta.1);
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        match self.next_repaint {
            Some(t) if t <= Instant::now() => {
                self.next_repaint = None;
                if self.headless || !self.shown {
                    self.paint(el);
                } else if let Some(w) = &self.window {
                    w.request_redraw();
                }
                match self.next_repaint {
                    Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
                    None => el.set_control_flow(ControlFlow::Wait),
                }
            }
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
}
