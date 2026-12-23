//! The window loop (from KainzProcesses): winit + egui-winit for input, our CPU rasteriser for pixels, softbuffer
//! (GDI) to present. No GPU context, so the window opens in ~0.1 s and the process stays small.

use crate::app::App;
use crate::raster::Raster;
use egui::{Color32, ViewportBuilder, ViewportId};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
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
    /// an AI app asked for something (ai::serve)
    Ai,
}

pub struct Opts {
    pub headless: bool,
    /// start minimized to the taskbar (the "start with Windows" launch)
    pub minimized: bool,
    /// the tray icon is on: a minimized start stays hidden in the tray instead
    pub tray: bool,
    /// UI zoom from the start (Settings > Size, or the Wine guess), so the window opens at the right size
    pub zoom: f32,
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
    info: egui::ViewportInfo,
    next_repaint: Option<Instant>,
    shown: bool,
}

pub fn run(vp: ViewportBuilder, opts: Opts, builder: Builder) {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build().expect("event loop");
    let proxy = event_loop.create_proxy();
    let ctx = egui::Context::default();
    if (opts.zoom - 1.0).abs() > 0.001 {
        ctx.options_mut(|o| o.zoom_factor = opts.zoom.clamp(0.5, 3.0));
    }
    if !opts.headless {
        // overlays are real windows (immediate viewports), painted by render_overlay below
        ctx.set_embed_viewports(false);
        egui::Context::set_immediate_viewport_renderer(render_overlay);
    }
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
        // overlays render inside this pass (render_overlay); the ones it doesn't show this time close
        EVENT_LOOP.with(|e| e.set(el as *const ActiveEventLoop));
        OVERLAYS.with(|c| c.borrow_mut().values_mut().for_each(|o| o.seen = false));
        OVL_REPAINT.with(|c| c.set(Duration::MAX));
        let mut full = self.ctx.run_ui(raw, |ui| app.ui(ui));
        EVENT_LOOP.with(|e| e.set(std::ptr::null()));
        OVERLAYS.with(|c| c.borrow_mut().retain(|_, o| o.seen));
        state.handle_platform_output(&window, full.platform_output);
        let ppp = full.pixels_per_point;
        let size = window.inner_size();
        let (w, h) = (size.width.max(1) as usize, size.height.max(1) as usize);
        // hidden in the tray (frames only run for the overlays): skip painting the main window
        let paint_main = self.headless || !self.shown || main_visible(&window);
        let prims = if paint_main { self.ctx.tessellate(full.shapes, ppp) } else { Vec::new() };
        RASTER.with(|r| {
            let mut r = r.borrow_mut();
            r.set_textures(&full.textures_delta);
            if paint_main {
                r.resize(w, h);
                r.render(&prims, ppp, app.pal.window);
                if let Some(surface) = self.surface.as_mut() {
                    if surface.resize(NonZeroU32::new(w as u32).unwrap(), NonZeroU32::new(h as u32).unwrap()).is_ok() {
                        if let Ok(mut buf) = surface.buffer_mut() {
                            if buf.len() == r.fb.len() {
                                buf.copy_from_slice(&r.fb);
                            }
                            let _ = buf.present();
                        }
                    }
                }
            }
            r.free_textures(&mut full.textures_delta);
        });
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
        let mut repaint = OVL_REPAINT.with(|c| c.get());
        for (id, out) in full.viewport_output {
            if id != ViewportId::ROOT {
                continue;
            }
            repaint = repaint.min(out.repaint_delay);
            egui_winit::process_viewport_commands(&self.ctx, &mut self.info, out.commands, &window, &mut actions);
        }
        for a in actions {
            if let egui_winit::ActionRequested::Screenshot(cb) = a {
                let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &RASTER.with(|r| r.borrow().rgba()));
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
        if crate::sys::take_show_request() {
            self.show();
        }
    }

    /// Frames come from about_to_wait instead of WM_PAINT: headless, before the first show, and while the
    /// window is hidden but overlays still need frames.
    fn direct(&self) -> bool {
        self.headless || !self.shown || (OVERLAYS_LIVE.with(|c| c.get()) && !self.window.as_ref().is_some_and(|w| main_visible(w)))
    }

    /// Ask for a frame. A hidden window gets no WM_PAINT, so headless runs (and the very first frame, which
    /// is painted before the window is shown) paint straight from about_to_wait.
    fn wake(&mut self) {
        if self.direct() {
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
            // straight away, not in a frame: there are no frames while the window sits in the tray
            UserEvent::Ai => {
                if let Some(app) = self.app.as_mut() {
                    crate::ai::serve::pump(app, &self.ctx);
                }
                self.wake();
            }
            UserEvent::Show => self.show(),
            UserEvent::Quit => _el.exit(),
            UserEvent::Hotkey(id) => {
                if id == crate::sys::hotkeys::SHOW || id == crate::sys::hotkeys::ASK {
                    self.show();
                }
                if let Some(app) = self.app.as_mut() {
                    app.on_hotkey(id);
                }
                self.wake();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(window) = self.window.clone() else {
            return;
        };
        if id != window.id() {
            // an overlay: its input goes to its own egui-winit state; any event gets a new frame
            let mut hit = false;
            OVERLAYS.with(|c| {
                if let Ok(mut m) = c.try_borrow_mut() {
                    for (vid, o) in m.iter_mut() {
                        if o.window.id() == id {
                            hit = true;
                            if matches!(event, WindowEvent::CloseRequested) {
                                CLOSED.with(|v| v.borrow_mut().push(*vid));
                            }
                            let _ = o.state.on_window_event(&o.window, &event);
                        }
                    }
                }
            });
            if hit {
                self.schedule(Instant::now());
                if !self.direct() {
                    window.request_redraw();
                }
            }
            return;
        }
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
                if self.direct() {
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

// ---------------------------------------------------------------- overlays

fn main_visible(w: &Window) -> bool {
    w.is_visible().unwrap_or(true) && w.is_minimized() != Some(true)
}

/// Window-level looks egui's builder can't say: opacity, click-through, no focus stealing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct OvlStyle {
    pub alpha: u8,
    pub through: bool,
    /// clicking it doesn't take focus from the app you're in (off for widgets you type into)
    pub no_activate: bool,
    pub dark: bool,
    /// what shows behind the widget (its card colour)
    pub bg: Color32,
}

struct Ovl {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    state: egui_winit::State,
    info: egui::ViewportInfo,
    builder: ViewportBuilder,
    fb: Vec<u32>,
    seen: bool,
    shown: bool,
    applied: Option<OvlStyle>,
}

thread_local! {
    static OVERLAYS: RefCell<HashMap<ViewportId, Ovl>> = RefCell::new(HashMap::new());
    static STYLES: RefCell<HashMap<ViewportId, OvlStyle>> = RefCell::new(HashMap::new());
    static CLOSED: RefCell<Vec<ViewportId>> = const { RefCell::new(Vec::new()) };
    static EVENT_LOOP: Cell<*const ActiveEventLoop> = const { Cell::new(std::ptr::null()) };
    /// one texture store for every window
    static RASTER: RefCell<Raster> = RefCell::new(Raster::new());
    static OVL_REPAINT: Cell<Duration> = const { Cell::new(Duration::MAX) };
    static OVERLAYS_LIVE: Cell<bool> = const { Cell::new(false) };
}

/// The app sets each overlay's window style before showing it.
pub fn overlay_style(id: ViewportId, s: OvlStyle) {
    STYLES.with(|m| {
        m.borrow_mut().insert(id, s);
    });
}

/// Whether any overlay wants frames (then a hidden main window keeps running its frames).
pub fn set_overlays_live(on: bool) {
    OVERLAYS_LIVE.with(|c| c.set(on));
}

/// Overlays closed with Alt+F4 since the last call.
pub fn take_closed() -> Vec<ViewportId> {
    CLOSED.with(|v| std::mem::take(&mut *v.borrow_mut()))
}

fn hwnd_of(w: &Window) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let h = w.window_handle().ok()?;
    let RawWindowHandle::Win32(h) = h.as_raw() else { return None };
    Some(windows::Win32::Foundation::HWND(h.hwnd.get() as *mut _))
}

fn apply_style(w: &Window, s: OvlStyle) {
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE};
    use windows::Win32::UI::WindowsAndMessaging::*;
    let Some(hwnd) = hwnd_of(w) else { return };
    unsafe {
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        ex |= WS_EX_TOOLWINDOW.0;
        ex &= !WS_EX_APPWINDOW.0;
        let layered = s.alpha < 255 || s.through;
        for (on, bit) in [(layered, WS_EX_LAYERED.0), (s.through, WS_EX_TRANSPARENT.0), (s.no_activate, WS_EX_NOACTIVATE.0)] {
            if on { ex |= bit } else { ex &= !bit }
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
        if layered {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), s.alpha, LWA_ALPHA);
        }
        let round: u32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, 4);
        let dark: u32 = s.dark as u32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// egui calls this from inside the main window's frame for every overlay shown: one window per overlay,
/// its own input, painted with the shared textures.
fn render_overlay(ctx: &egui::Context, vp: egui::ImmediateViewport<'_>) {
    let egui::ImmediateViewport { ids, builder, mut viewport_ui_cb } = vp;
    let id = ids.this;
    let el = EVENT_LOOP.with(|e| e.get());
    OVERLAYS.with(|cell| {
        let Ok(mut map) = cell.try_borrow_mut() else { return };
        if !map.contains_key(&id) {
            if el.is_null() {
                return;
            }
            // SAFETY: set for the length of Runner::paint, which this runs inside
            let el = unsafe { &*el };
            let attrs = egui_winit::create_winit_window_attributes(ctx, builder.clone()).with_visible(false);
            let Ok(window) = el.create_window(attrs) else { return };
            let window = Rc::new(window);
            let Ok(context) = softbuffer::Context::new(window.clone()) else { return };
            let Ok(surface) = softbuffer::Surface::new(&context, window.clone()) else { return };
            let state = egui_winit::State::new(ctx.clone(), id, &window, Some(window.scale_factor() as f32), None, Some(2048));
            let mut info = egui::ViewportInfo::default();
            egui_winit::update_viewport_info(&mut info, ctx, &window, true);
            map.insert(id, Ovl { window, surface, state, info, builder: builder.clone(), fb: Vec::new(), seen: false, shown: false, applied: None });
        }
        let Some(o) = map.get_mut(&id) else { return };
        o.seen = true;
        if o.builder != builder {
            let (cmds, _) = o.builder.patch(builder.clone());
            let mut acts = Vec::new();
            egui_winit::process_viewport_commands(ctx, &mut o.info, cmds, &o.window, &mut acts);
        }
        let style = STYLES.with(|m| m.borrow().get(&id).copied());
        if let Some(s) = style {
            if o.applied != Some(s) {
                apply_style(&o.window, s);
                o.applied = Some(s);
            }
        }
        egui_winit::update_viewport_info(&mut o.info, ctx, &o.window, false);
        let mut raw = o.state.take_egui_input(&o.window);
        raw.viewports.insert(id, o.info.clone());
        let mut out = ctx.run_ui(raw, |ui| viewport_ui_cb(ui));
        o.state.handle_platform_output(&o.window, out.platform_output);
        let ppp = out.pixels_per_point;
        let size = o.window.inner_size();
        let (w, h) = (size.width.max(1) as usize, size.height.max(1) as usize);
        if o.fb.len() != w * h {
            o.fb = vec![0; w * h];
        }
        let prims = ctx.tessellate(out.shapes, ppp);
        let bg = style.map_or(Color32::from_gray(0x2B), |s| s.bg);
        RASTER.with(|r| {
            let mut r = r.borrow_mut();
            r.set_textures(&out.textures_delta);
            r.render_into(&mut o.fb, w, h, &prims, ppp, bg);
            r.free_textures(&mut out.textures_delta);
        });
        if o.surface.resize(NonZeroU32::new(w as u32).unwrap(), NonZeroU32::new(h as u32).unwrap()).is_ok() {
            if let Ok(mut buf) = o.surface.buffer_mut() {
                if buf.len() == o.fb.len() {
                    buf.copy_from_slice(&o.fb);
                }
                let _ = buf.present();
            }
        }
        if !o.shown {
            // after the first frame is painted, and without taking focus from whatever you're doing
            if let Some(hwnd) = hwnd_of(&o.window) {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE);
                }
            }
            o.shown = true;
        }
        for (vid, vo) in out.viewport_output {
            if vid == id {
                OVL_REPAINT.with(|c| c.set(c.get().min(vo.repaint_delay)));
                let mut acts = Vec::new();
                egui_winit::process_viewport_commands(ctx, &mut o.info, vo.commands, &o.window, &mut acts);
            }
        }
        if o.info.events.iter().any(|e| matches!(e, egui::ViewportEvent::Close)) {
            CLOSED.with(|v| v.borrow_mut().push(id));
        }
        o.info.events.clear();
    });
}
