//! Screen ruler (Ctrl+Alt+R, or Toolbox): freezes the screen into a bitmap, covers every monitor with a topmost
//! window showing that frame, and measures on it in physical pixels.
//!   1 Spacing     lines run from the cursor to the nearest colour edge each way: the gap's width x height
//!   2 Horizontal  just the horizontal line
//!   3 Vertical    just the vertical line
//!   4 Bounds      drag a box
//!   5 Angle       a protractor: click the corner, click the first arm, the second arm follows the cursor
//!                 (before the first arm it measures from horizontal); Shift snaps to 15 degrees
//! Click copies the size, arrows nudge the cursor a pixel (Shift: 10), Tab cycles modes, Esc / right-click exits.
//! Plain GDI on its own thread; each move only repaints the rectangles the overlay touched (old + new).

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static HWND_NOW: AtomicIsize = AtomicIsize::new(0);
/// 0x00BBGGRR accent for the lines
static ACCENT: AtomicU32 = AtomicU32::new(0x0036_5AFF);

/// an edge = this much change between neighbouring pixels (any channel), or this much drift from the start colour
const STEP: u8 = 6;
const DRIFT: u8 = 48;
const MODES: [&str; 5] = ["Spacing", "Horizontal", "Vertical", "Bounds", "Angle"];
const ANGLE: usize = 4;
/// the mode it opens in: the last one used
static START: AtomicUsize = AtomicUsize::new(0);

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Open the ruler straight in a mode (3 = Bounds, 4 = Angle), or close it if it's up.
pub fn open_mode(accent: [u8; 3], mode: usize) {
    if !active() {
        START.store(mode.min(MODES.len() - 1), Ordering::Relaxed);
    }
    toggle(accent);
}

/// Open the ruler (or close it if it's up). `accent` is RGB.
pub fn toggle(accent: [u8; 3]) {
    ACCENT.store(accent[0] as u32 | (accent[1] as u32) << 8 | (accent[2] as u32) << 16, Ordering::Relaxed);
    if ACTIVE.swap(true, Ordering::SeqCst) {
        let h = HWND_NOW.load(Ordering::Relaxed);
        if h != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(h as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        return;
    }
    let ok = std::thread::Builder::new().name("ruler".into()).spawn(|| unsafe {
        run();
        HWND_NOW.store(0, Ordering::Relaxed);
        ACTIVE.store(false, Ordering::SeqCst);
    });
    if ok.is_err() {
        ACTIVE.store(false, Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------- measuring (pure, tested)

#[inline]
fn same(a: u32, b: u32, tol: u8) -> bool {
    let d = |s: u32| ((a >> s & 0xFF) as i32 - (b >> s & 0xFF) as i32).unsigned_abs() as u8;
    d(0) <= tol && d(8) <= tol && d(16) <= tol
}

/// From (x, y): how far the surface under it runs left / right / up / down, stopping at a sharp step between
/// neighbouring pixels (a border, even a faint one) or once a smooth gradient has drifted too far.
/// Inclusive pixel bounds (l, r, t, b).
pub fn spans(px: &[u32], w: usize, h: usize, x: usize, y: usize) -> (usize, usize, usize, usize) {
    let c = px[y * w + x];
    let ok = |prev: u32, next: u32| same(prev, next, STEP) && same(next, c, DRIFT);
    let (mut l, mut r, mut t, mut b) = (x, x, y, y);
    while l > 0 && ok(px[y * w + l], px[y * w + l - 1]) {
        l -= 1;
    }
    while r + 1 < w && ok(px[y * w + r], px[y * w + r + 1]) {
        r += 1;
    }
    while t > 0 && ok(px[t * w + x], px[(t - 1) * w + x]) {
        t -= 1;
    }
    while b + 1 < h && ok(px[b * w + x], px[(b + 1) * w + x]) {
        b += 1;
    }
    (l, r, t, b)
}

// ---------------------------------------------------------------- state + overlay geometry

struct Ruler {
    hwnd: Option<HWND>,
    w: i32,
    h: i32,
    base_dc: HDC,
    base_bmp: HBITMAP,
    bits: *const u32,
    mode: usize,
    cur: (i32, i32),
    anchor: Option<(i32, i32)>,
    boxed: Option<RECT>,
    /// Angle mode: the corner, the first arm's end, the second arm's end once clicked
    vertex: Option<(i32, i32)>,
    arm_a: Option<(i32, i32)>,
    arm_b: Option<(i32, i32)>,
    copied: bool,
    /// monitor the toolbar sits on (client coords)
    home: RECT,
    /// (scale, big font, small font)
    fonts: Option<(f32, HFONT, HFONT)>,
    last: Vec<RECT>,
    /// client = screen - origin
    origin: (i32, i32),
}

struct Overlay {
    hline: Option<(i32, i32, i32)>,
    vline: Option<(i32, i32, i32)>,
    rect: Option<RECT>,
    mag: RECT,
    label: RECT,
    t1: String,
    t2: String,
    scale: f32,
    proto: Option<Proto>,
}

/// The protractor: centred on the corner, its flat edge along the first arm (or horizontal), the half on the
/// second arm's side. Angles in radians, maths style (counter-clockwise, y up).
struct Proto {
    c: (i32, i32),
    base: f64,
    side: f64,
    sweep: f64,
    r: i32,
    a: Option<(i32, i32)>,
    b: (i32, i32),
}

/// Screen-space direction of a vector, maths style (y up), in radians.
fn dir(v: (i32, i32), p: (i32, i32)) -> f64 {
    (-((p.1 - v.1) as f64)).atan2((p.0 - v.0) as f64)
}

/// Wrap to (-pi, pi].
fn wrap(a: f64) -> f64 {
    let t = std::f64::consts::TAU;
    let mut a = a % t;
    if a <= -std::f64::consts::PI {
        a += t;
    }
    if a > std::f64::consts::PI {
        a -= t;
    }
    a
}

fn polar(c: (i32, i32), r: f64, t: f64) -> (i32, i32) {
    ((c.0 as f64 + r * t.cos()).round() as i32, (c.1 as f64 - r * t.sin()).round() as i32)
}

/// The angle between two arms from one corner, in degrees: (0..=180, which side of arm A arm B is on).
pub fn angle_between(v: (i32, i32), a: (i32, i32), b: (i32, i32)) -> (f64, f64) {
    let d = wrap(dir(v, b) - dir(v, a));
    (d.abs().to_degrees(), if d < 0.0 { -1.0 } else { 1.0 })
}

fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}

fn grow(r: RECT, d: i32) -> RECT {
    rc(r.left - d, r.top - d, r.right + d, r.bottom + d)
}

impl Ruler {
    fn px(&self) -> &[u32] {
        unsafe { std::slice::from_raw_parts(self.bits, (self.w * self.h) as usize) }
    }

    /// The monitor under client point p (client coords) and its scale.
    fn monitor_at(&self, p: (i32, i32)) -> (RECT, f32) {
        if self.hwnd.is_none() {
            return (rc(0, 0, self.w, self.h), 1.0);
        }
        unsafe {
            let m = MonitorFromPoint(POINT { x: p.0 + self.origin.0, y: p.1 + self.origin.1 }, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(m, &mut mi);
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let r = mi.rcMonitor;
            (rc(r.left - self.origin.0, r.top - self.origin.1, r.right - self.origin.0, r.bottom - self.origin.1), dx as f32 / 96.0)
        }
    }

    fn overlay(&self) -> Overlay {
        let (mon, scale) = self.monitor_at(self.cur);
        let (cx, cy) = (self.cur.0.clamp(0, self.w - 1), self.cur.1.clamp(0, self.h - 1));
        let c = self.px()[(cy * self.w + cx) as usize];
        let hex = format!("#{:02X}{:02X}{:02X}", c >> 16 & 0xFF, c >> 8 & 0xFF, c & 0xFF);
        let (mut hline, mut vline, mut rect) = (None, None, None);
        let t1;
        let mut t2x = None;
        let mut proto = None;
        if self.mode == ANGLE {
            let r = (190.0 * scale).round() as i32;
            match self.vertex {
                None => t1 = "Click the corner".to_string(),
                Some(v) => {
                    let b = self.arm_b.unwrap_or_else(|| self.moving_end(v));
                    let (base, a_end) = match self.arm_a {
                        Some(a) => (dir(v, a), Some(a)),
                        None => (0.0, None),
                    };
                    let d = wrap(dir(v, b) - base);
                    let sweep = d.abs().to_degrees();
                    t1 = if v == b { "Move to aim".to_string() } else { format!("{sweep:.1}\u{00B0}") };
                    let len = (((b.0 - v.0) as f64).powi(2) + ((b.1 - v.1) as f64).powi(2)).sqrt();
                    t2x = Some(if a_end.is_none() { format!("from horizontal  \u{00B7}  {len:.0} px") } else { format!("reflex {:.1}\u{00B0}", 360.0 - sweep) });
                    proto = Some(Proto { c: v, base, side: if d < 0.0 { -1.0 } else { 1.0 }, sweep, r, a: a_end, b });
                }
            }
        } else if self.mode == 3 {
            let r = match (self.anchor, self.boxed) {
                (Some(a), _) => Some(rc(a.0.min(cx), a.1.min(cy), a.0.max(cx), a.1.max(cy))),
                (None, Some(b)) => Some(b),
                _ => None,
            };
            rect = r;
            t1 = r.map_or("Drag a box".to_string(), |r| format!("{} \u{00D7} {}", r.right - r.left + 1, r.bottom - r.top + 1));
        } else {
            let (l, r, t, b) = spans(self.px(), self.w as usize, self.h as usize, cx as usize, cy as usize);
            let (l, r, t, b) = (l as i32, r as i32, t as i32, b as i32);
            if self.mode != 2 {
                hline = Some((l, r, cy));
            }
            if self.mode != 1 {
                vline = Some((t, b, cx));
            }
            t1 = match self.mode {
                1 => format!("{} px", r - l + 1),
                2 => format!("{} px", b - t + 1),
                _ => format!("{} \u{00D7} {}", r - l + 1, b - t + 1),
            };
        }
        let t2 = if self.copied { "Copied".to_string() } else { t2x.unwrap_or_else(|| format!("{}, {}   {hex}", cx + self.origin.0, cy + self.origin.1)) };
        // magnifier + label beside the cursor, flipped away from the monitor's edges
        let s = |v: f32| (v * scale).round() as i32;
        let m = s(120.0);
        // the Angle readout ("from horizontal  ·  1234 px") is longer than the others
        let lw = s(if self.mode == ANGLE { 200.0 } else { 150.0 });
        let lh = s(52.0);
        let off = s(22.0);
        let right = cx + off + m.max(lw) < mon.right;
        let down = cy + off + m + s(8.0) + lh < mon.bottom;
        let mx = if right { cx + off } else { cx - off - m };
        let my = if down { cy + off } else { cy - off - m - s(8.0) - lh };
        let mag = rc(mx, my, mx + m, my + m);
        let lx = if right { mx } else { mx + m - lw };
        let label = rc(lx, mag.bottom + s(8.0), lx + lw, mag.bottom + s(8.0) + lh);
        Overlay { hline, vline, rect, mag, label, t1, t2, scale, proto }
    }

    /// Where the arm that follows the cursor ends: the cursor, turned to the nearest 15 degrees with Shift.
    fn moving_end(&self, v: (i32, i32)) -> (i32, i32) {
        let p = (self.cur.0.clamp(0, self.w - 1), self.cur.1.clamp(0, self.h - 1));
        if p == v || unsafe { GetKeyState(VK_SHIFT.0 as i32) } >= 0 {
            return p;
        }
        let base = self.arm_a.map_or(0.0, |a| dir(v, a));
        let step = 15f64.to_radians();
        let t = base + (wrap(dir(v, p) - base) / step).round() * step;
        let len = (((p.0 - v.0) as f64).powi(2) + ((p.1 - v.1) as f64).powi(2)).sqrt();
        polar(v, len, t)
    }

    fn toolbar(&self, scale: f32) -> RECT {
        let s = |v: f32| (v * scale).round() as i32;
        let w = s(650.0);
        let cx = (self.home.left + self.home.right) / 2;
        rc(cx - w / 2, self.home.top + s(18.0), cx + w / 2, self.home.top + s(18.0) + s(40.0))
    }
}

fn dirty(o: &Overlay) -> Vec<RECT> {
    let pad = (8.0 * o.scale) as i32 + 4;
    let mut v = vec![grow(o.mag, 4), grow(o.label, 4)];
    if let Some((x0, x1, y)) = o.hline {
        v.push(rc(x0 - pad, y - pad, x1 + pad + 1, y + pad + 1));
    }
    if let Some((y0, y1, x)) = o.vline {
        v.push(rc(x - pad, y0 - pad, x + pad + 1, y1 + pad + 1));
    }
    if let Some(pr) = &o.proto {
        let e = pr.r + pad + (30.0 * o.scale) as i32;
        v.push(rc(pr.c.0 - e, pr.c.1 - e, pr.c.0 + e + 1, pr.c.1 + e + 1));
        for end in [pr.a, Some(pr.b)].into_iter().flatten() {
            let far = arm_end(pr.c, end, pr.r);
            v.push(rc(pr.c.0.min(far.0) - pad, pr.c.1.min(far.1) - pad, pr.c.0.max(far.0) + pad + 1, pr.c.1.max(far.1) + pad + 1));
        }
    }
    if let Some(r) = o.rect {
        // four thin strips, not the whole box
        v.push(rc(r.left - pad, r.top - pad, r.right + pad + 1, r.top + pad + 1));
        v.push(rc(r.left - pad, r.bottom - pad, r.right + pad + 1, r.bottom + pad + 1));
        v.push(rc(r.left - pad, r.top - pad, r.left + pad + 1, r.bottom + pad + 1));
        v.push(rc(r.right - pad, r.top - pad, r.right + pad + 1, r.bottom + pad + 1));
    }
    v
}

// ---------------------------------------------------------------- painting

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

unsafe fn fonts(st: &mut Ruler, scale: f32) -> (HFONT, HFONT) {
    if let Some((s, a, b)) = st.fonts {
        if (s - scale).abs() < 0.01 {
            return (a, b);
        }
        let _ = DeleteObject(a.into());
        let _ = DeleteObject(b.into());
    }
    let mk = |px: f32, weight: i32| CreateFontW(-(px * scale).round() as i32, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
    let a = mk(17.0, 600);
    let b = mk(12.5, 400);
    st.fonts = Some((scale, a, b));
    (a, b)
}

unsafe fn line(dc: HDC, a: (i32, i32), b: (i32, i32), accent: COLORREF, scale: f32) {
    // dark halo under a crisp accent line, so it reads on any background
    let wd = ((scale).round() as i32).max(1);
    for (col, width) in [(rgb(12, 12, 12), wd + 2), (accent, wd)] {
        let pen = CreatePen(PS_SOLID, width, col);
        let old = SelectObject(dc, pen.into());
        let _ = MoveToEx(dc, a.0, a.1, None);
        let _ = LineTo(dc, b.0, b.1);
        SelectObject(dc, old);
        let _ = DeleteObject(pen.into());
    }
}

/// Many segments in one go: every dark halo first, then every coloured line, two pens in all.
unsafe fn segs(dc: HDC, v: &[((i32, i32), (i32, i32))], col: COLORREF, width: i32) {
    for (c, wd) in [(rgb(12, 12, 12), width + 2), (col, width)] {
        let pen = CreatePen(PS_SOLID, wd, c);
        let old = SelectObject(dc, pen.into());
        for (a, b) in v {
            let _ = MoveToEx(dc, a.0, a.1, None);
            let _ = LineTo(dc, b.0, b.1);
        }
        SelectObject(dc, old);
        let _ = DeleteObject(pen.into());
    }
}

/// An arm is drawn at least a bit past the protractor's edge, so short arms still cross the scale.
fn arm_end(c: (i32, i32), p: (i32, i32), r: i32) -> (i32, i32) {
    let len = (((p.0 - c.0) as f64).powi(2) + ((p.1 - c.1) as f64).powi(2)).sqrt();
    let want = r as f64 * 1.12;
    if len >= want || len < 0.5 {
        p
    } else {
        polar(c, want, dir(c, p))
    }
}

/// The protractor: a dimmed half disc (glass), its rim with 1/5/10 degree ticks and numbers every 10, the flat
/// edge along arm A, the arms in the accent colour and the measured sweep as an arc with its value.
unsafe fn protractor(dc: HDC, pr: &Proto, accent: COLORREF, scale: f32, small: HFONT) {
    let s = |v: f32| (v * scale).round() as i32;
    let (c, r) = (pr.c, pr.r as f64);
    let at = |deg: f64, rad: f64| polar(c, rad, pr.base + pr.side * deg.to_radians());
    // glass: the half disc, darkened through a clip region (regions are in device units: undo the viewport shift)
    let mut org = POINT::default();
    let _ = GetViewportOrgEx(dc, &mut org);
    let disc = CreateEllipticRgn(c.0 - pr.r, c.1 - pr.r, c.0 + pr.r + 1, c.1 + pr.r + 1);
    let far = 4.0 * r;
    let half: Vec<POINT> = [at(0.0, far), at(90.0, far * 1.5), at(180.0, far)].iter().map(|p| POINT { x: p.0, y: p.1 }).collect();
    let tri = CreatePolygonRgn(&[half[0], half[1], half[2]], WINDING);
    let _ = CombineRgn(Some(disc), Some(disc), Some(tri), RGN_AND);
    let _ = OffsetRgn(disc, org.x, org.y);
    let _ = SelectClipRgn(dc, Some(disc));
    if let Some((src, bmp, bits)) = dib(dc, 1, 1) {
        *(bits as *mut u32) = 0x0010_1010;
        let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 150, AlphaFormat: 0 };
        let _ = AlphaBlend(dc, c.0 - pr.r, c.1 - pr.r, pr.r * 2 + 1, pr.r * 2 + 1, src, 0, 0, 1, 1, bf);
        let _ = DeleteDC(src);
        let _ = DeleteObject(bmp.into());
    }
    let _ = SelectClipRgn(dc, None);
    let _ = DeleteObject(disc.into());
    let _ = DeleteObject(tri.into());
    // rim + flat edge + ticks
    let white = rgb(235, 235, 235);
    let mut v = Vec::with_capacity(260);
    let mut prev = at(0.0, r);
    for i in 1..=90 {
        let p = at(i as f64 * 2.0, r);
        v.push((prev, p));
        prev = p;
    }
    v.push((at(0.0, r), at(180.0, r)));
    for d in 0..=180 {
        let len = if d % 10 == 0 { 15.0 } else if d % 5 == 0 { 10.0 } else { 5.0 };
        v.push((at(d as f64, r), at(d as f64, r - s(len) as f64)));
    }
    segs(dc, &v, white, 1);
    // numbers every 10 degrees (every 30 if the scale got small)
    let old = SelectObject(dc, small.into());
    SetBkMode(dc, TRANSPARENT);
    let every = if pr.r >= s(150.0) { 10 } else { 30 };
    for d in (0..=180).step_by(every) {
        let label = d.to_string();
        let w: Vec<u16> = label.encode_utf16().collect();
        let mut sz = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &w, &mut sz);
        let p = at(d as f64, r - s(27.0) as f64);
        let (x, y) = (p.0 - sz.cx / 2, p.1 - sz.cy / 2);
        text(dc, x + 1, y + 1, &label, rgb(8, 8, 8));
        text(dc, x, y, &label, if d % 90 == 0 { white } else { rgb(190, 190, 190) });
    }
    // arms, the measured arc and the corner
    let wd = (scale.round() as i32).max(1);
    let mut arms = Vec::new();
    if let Some(a) = pr.a {
        arms.push((c, arm_end(c, a, pr.r)));
    }
    if pr.b != c {
        arms.push((c, arm_end(c, pr.b, pr.r)));
    }
    segs(dc, &arms, accent, wd + 1);
    if pr.sweep > 0.05 {
        let ar = r * 0.34;
        let n = ((pr.sweep / 3.0).ceil() as usize).max(2);
        let mut arc = Vec::with_capacity(n);
        let mut q = at(0.0, ar);
        for i in 1..=n {
            let p = at(pr.sweep * i as f64 / n as f64, ar);
            arc.push((q, p));
            q = p;
        }
        segs(dc, &arc, accent, wd + 1);
        // the value on the bisector, in a small dark pill
        let label = format!("{:.1}\u{00B0}", pr.sweep);
        let w: Vec<u16> = label.encode_utf16().collect();
        let mut sz = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &w, &mut sz);
        let p = at(pr.sweep / 2.0, r * 0.56);
        let pill = rc(p.0 - sz.cx / 2 - s(7.0), p.1 - sz.cy / 2 - s(3.0), p.0 + sz.cx / 2 + s(7.0), p.1 + sz.cy / 2 + s(3.0));
        round_box(dc, pill, rgb(24, 24, 24), accent, s(10.0));
        text(dc, p.0 - sz.cx / 2, p.1 - sz.cy / 2, &label, rgb(255, 255, 255));
    }
    SelectObject(dc, old);
    let k = s(4.0);
    round_box(dc, rc(c.0 - k, c.1 - k, c.0 + k + 1, c.1 + k + 1), accent, rgb(12, 12, 12), k * 2);
}

unsafe fn text(dc: HDC, x: i32, y: i32, s: &str, col: COLORREF) -> SIZE {
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut sz = SIZE::default();
    let _ = GetTextExtentPoint32W(dc, &w, &mut sz);
    SetTextColor(dc, col);
    let _ = TextOutW(dc, x, y, &w);
    sz
}

unsafe fn round_box(dc: HDC, r: RECT, fill: COLORREF, border: COLORREF, rad: i32) {
    let br = CreateSolidBrush(fill);
    let pen = CreatePen(PS_SOLID, 1, border);
    let (ob, op) = (SelectObject(dc, br.into()), SelectObject(dc, pen.into()));
    let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, rad, rad);
    SelectObject(dc, ob);
    SelectObject(dc, op);
    let _ = DeleteObject(br.into());
    let _ = DeleteObject(pen.into());
}

/// Draw the frozen frame for `clip` plus every overlay part into `dc` (client coordinates).
unsafe fn paint(st: &mut Ruler, dc: HDC, clip: RECT) {
    let _ = BitBlt(dc, clip.left, clip.top, clip.right - clip.left, clip.bottom - clip.top, Some(st.base_dc), clip.left, clip.top, SRCCOPY);
    let o = st.overlay();
    let accent = COLORREF(ACCENT.load(Ordering::Relaxed));
    let s = |v: f32| (v * o.scale).round() as i32;
    let tick = s(6.0);
    if let Some((x0, x1, y)) = o.hline {
        line(dc, (x0, y), (x1 + 1, y), accent, o.scale);
        line(dc, (x0, y - tick), (x0, y + tick + 1), accent, o.scale);
        line(dc, (x1, y - tick), (x1, y + tick + 1), accent, o.scale);
    }
    if let Some((y0, y1, x)) = o.vline {
        line(dc, (x, y0), (x, y1 + 1), accent, o.scale);
        line(dc, (x - tick, y0), (x + tick + 1, y0), accent, o.scale);
        line(dc, (x - tick, y1), (x + tick + 1, y1), accent, o.scale);
    }
    if let Some(r) = o.rect {
        line(dc, (r.left, r.top), (r.right, r.top), accent, o.scale);
        line(dc, (r.right, r.top), (r.right, r.bottom), accent, o.scale);
        line(dc, (r.right, r.bottom), (r.left, r.bottom), accent, o.scale);
        line(dc, (r.left, r.bottom), (r.left, r.top), accent, o.scale);
    }
    if let Some(pr) = &o.proto {
        let (_, small) = fonts(st, o.scale);
        protractor(dc, pr, accent, o.scale, small);
    }
    // magnifier: 15 x 15 pixels at 8x, the centre pixel boxed
    let m = o.mag;
    round_box(dc, grow(m, 2), rgb(12, 12, 12), rgb(70, 70, 70), s(6.0));
    let (cx, cy) = st.cur;
    SetStretchBltMode(dc, COLORONCOLOR);
    let _ = StretchBlt(dc, m.left, m.top, m.right - m.left, m.bottom - m.top, Some(st.base_dc), cx - 7, cy - 7, 15, 15, SRCCOPY);
    let cell = (m.right - m.left) as f32 / 15.0;
    let c0 = (m.left as f32 + 7.0 * cell).round() as i32;
    let c1 = (m.top as f32 + 7.0 * cell).round() as i32;
    let cs = cell.round() as i32;
    for (col, d) in [(rgb(12, 12, 12), 1), (rgb(255, 255, 255), 0)] {
        let pen = CreatePen(PS_SOLID, 1, col);
        let op = SelectObject(dc, pen.into());
        let ob = SelectObject(dc, GetStockObject(NULL_BRUSH));
        let _ = Rectangle(dc, c0 - d - 1, c1 - d - 1, c0 + cs + d + 1, c1 + cs + d + 1);
        SelectObject(dc, op);
        SelectObject(dc, ob);
        let _ = DeleteObject(pen.into());
    }
    // label
    let (big, small) = fonts(st, o.scale);
    round_box(dc, o.label, rgb(30, 30, 30), rgb(62, 62, 62), s(10.0));
    SetBkMode(dc, TRANSPARENT);
    let ob = SelectObject(dc, big.into());
    // text never leaves the label box: anything outside it would sit outside the repainted area and leave a trail
    let saved = SaveDC(dc);
    let _ = IntersectClipRect(dc, o.label.left + 1, o.label.top + 1, o.label.right - s(6.0), o.label.bottom - 1);
    text(dc, o.label.left + s(12.0), o.label.top + s(7.0), &o.t1, rgb(255, 255, 255));
    SelectObject(dc, small.into());
    let c2 = if st.copied { accent } else { rgb(160, 160, 160) };
    text(dc, o.label.left + s(12.0), o.label.top + s(30.0), &o.t2, c2);
    let _ = RestoreDC(dc, saved);
    SelectObject(dc, ob);
    // toolbar (only drawn where it intersects the clip)
    let (_, hs) = st.monitor_at((st.home.left + 1, st.home.top + 1));
    let tb = st.toolbar(hs);
    let mut tmp = RECT::default();
    if IntersectRect(&mut tmp, &tb, &clip).as_bool() {
        let s2 = |v: f32| (v * hs).round() as i32;
        let (big2, small2) = fonts(st, hs);
        round_box(dc, tb, rgb(32, 32, 32), rgb(66, 66, 66), s2(14.0));
        let ob = SelectObject(dc, small2.into());
        let mut x = tb.left + s2(10.0);
        for (i, name) in MODES.iter().enumerate() {
            let label = format!("{}  {}", i + 1, name);
            let w: Vec<u16> = label.encode_utf16().collect();
            let mut sz = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &w, &mut sz);
            let item = rc(x, tb.top + s2(6.0), x + sz.cx + s2(20.0), tb.bottom - s2(6.0));
            if i == st.mode {
                round_box(dc, item, accent, accent, s2(8.0));
            }
            let col = if i == st.mode { rgb(16, 16, 16) } else { rgb(220, 220, 220) };
            text(dc, item.left + s2(10.0), (item.top + item.bottom - sz.cy) / 2, &label, col);
            x = item.right + s2(4.0);
        }
        text(dc, x + s2(10.0), (tb.top + tb.bottom) / 2 - s2(8.0), "Click copies  \u{00B7}  Esc exits", rgb(150, 150, 150));
        SelectObject(dc, ob);
        let _ = big2;
    }
}

// ---------------------------------------------------------------- window

thread_local! {
    static ST: RefCell<Option<Ruler>> = const { RefCell::new(None) };
}

unsafe fn capture() -> Option<(i32, i32, i32, i32, HDC, HBITMAP, *const u32)> {
    let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
    let (vw, vh) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
    if vw <= 0 || vh <= 0 {
        return None;
    }
    let screen = GetDC(None);
    let (dc, bmp, bits) = dib(screen, vw, vh)?;
    let _ = BitBlt(dc, 0, 0, vw, vh, Some(screen), vx, vy, SRCCOPY | CAPTUREBLT);
    ReleaseDC(None, screen);
    Some((vx, vy, vw, vh, dc, bmp, bits))
}

unsafe fn dib(like: HDC, w: i32, h: i32) -> Option<(HDC, HBITMAP, *const u32)> {
    let dc = CreateCompatibleDC(Some(like));
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
    SelectObject(dc, bmp.into());
    Some((dc, bmp, bits as *const u32))
}

unsafe fn run() {
    let Some((vx, vy, vw, vh, dc, bmp, bits)) = capture() else { return };
    let Ok(hinst) = GetModuleHandleW(None) else { return };
    static REG: std::sync::Once = std::sync::Once::new();
    REG.call_once(|| {
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hinst.into(), lpszClassName: w!("KainzToolsRuler"), hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
    });
    let mut cp = POINT::default();
    let _ = GetCursorPos(&mut cp);
    let mut st = Ruler { hwnd: None, w: vw, h: vh, base_dc: dc, base_bmp: bmp, bits, mode: START.load(Ordering::Relaxed), cur: (cp.x - vx, cp.y - vy), anchor: None, boxed: None, vertex: None, arm_a: None, arm_b: None, copied: false, home: rc(0, 0, vw, vh), fonts: None, last: Vec::new(), origin: (vx, vy) };
    let Ok(hwnd) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("KainzToolsRuler"), w!("Screen ruler"), WS_POPUP, vx, vy, vw, vh, None, None, Some(hinst.into()), None) else {
        let _ = DeleteDC(dc);
        let _ = DeleteObject(bmp.into());
        return;
    };
    st.hwnd = Some(hwnd);
    st.home = st.monitor_at(st.cur).0;
    ST.with(|s| *s.borrow_mut() = Some(st));
    HWND_NOW.store(hwnd.0 as isize, Ordering::Relaxed);
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetFocus(Some(hwnd));
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    ST.with(|s| {
        if let Some(st) = s.borrow_mut().take() {
            let _ = DeleteDC(st.base_dc);
            let _ = DeleteObject(st.base_bmp.into());
            if let Some((_, a, b)) = st.fonts {
                let _ = DeleteObject(a.into());
                let _ = DeleteObject(b.into());
            }
        }
    });
}

fn invalidate(hwnd: HWND, rects: &[RECT]) {
    for r in rects {
        unsafe {
            let _ = InvalidateRect(Some(hwnd), Some(r), false);
        }
    }
}

/// Recompute after any change: repaint what the overlay covered before and covers now.
fn refresh(st: &mut Ruler) {
    let Some(hwnd) = st.hwnd else { return };
    let now = dirty(&st.overlay());
    invalidate(hwnd, &st.last);
    invalidate(hwnd, &now);
    st.last = now;
}

fn copy_now(st: &mut Ruler) {
    let t1 = st.overlay().t1;
    if t1.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        let s = t1.replace(" \u{00D7} ", " x ");
        super::copy(&s);
        st.copied = true;
        if let Some(h) = st.hwnd {
            unsafe {
                SetTimer(Some(h), 1, 900, None);
            }
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let with = |f: &mut dyn FnMut(&mut Ruler)| ST.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            f(st);
        }
    });
    let xy = || ((lp.0 & 0xFFFF) as i16 as i32, (lp.0 >> 16 & 0xFFFF) as i16 as i32);
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let r = ps.rcPaint;
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            if w > 0 && h > 0 {
                // paint into a back buffer the size of the dirty box, then one blit: no flicker
                let mem = CreateCompatibleDC(Some(hdc));
                let bmp = CreateCompatibleBitmap(hdc, w, h);
                let old = SelectObject(mem, bmp.into());
                let _ = SetViewportOrgEx(mem, -r.left, -r.top, None);
                with(&mut |st| paint(st, mem, r));
                let _ = SetViewportOrgEx(mem, 0, 0, None);
                let _ = BitBlt(hdc, r.left, r.top, w, h, Some(mem), 0, 0, SRCCOPY);
                SelectObject(mem, old);
                let _ = DeleteObject(bmp.into());
                let _ = DeleteDC(mem);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let p = xy();
            with(&mut |st| {
                if st.cur != p {
                    st.cur = p;
                    refresh(st);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let p = xy();
            with(&mut |st| {
                if st.mode == ANGLE {
                    // corner -> first arm -> second arm (copies) -> the next click starts over
                    match (st.vertex, st.arm_a, st.arm_b) {
                        (Some(v), None, None) => st.arm_a = Some(st.moving_end(v)).filter(|a| *a != v),
                        (Some(v), Some(_), None) => {
                            let b = st.moving_end(v);
                            if b != v {
                                st.arm_b = Some(b);
                                copy_now(st);
                            }
                        }
                        _ => {
                            st.vertex = Some(p);
                            st.arm_a = None;
                            st.arm_b = None;
                        }
                    }
                } else if st.mode == 3 {
                    st.anchor = Some(p);
                    st.boxed = None;
                    SetCapture(hwnd);
                } else {
                    copy_now(st);
                }
                refresh(st);
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            with(&mut |st| {
                if let (3, Some(_)) = (st.mode, st.anchor) {
                    st.boxed = st.overlay().rect;
                    st.anchor = None;
                    let _ = ReleaseCapture();
                    copy_now(st);
                    refresh(st);
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_TIMER => {
            let _ = KillTimer(Some(hwnd), 1);
            with(&mut |st| {
                st.copied = false;
                refresh(st);
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let k = wp.0 as u32;
            if k == 0x1B {
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let step = if shift { 10 } else { 1 };
            let nudge = match k {
                0x25 => Some((-step, 0)),
                0x27 => Some((step, 0)),
                0x26 => Some((0, -step)),
                0x28 => Some((0, step)),
                _ => None,
            };
            if let Some((dx, dy)) = nudge {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let _ = SetCursorPos(p.x + dx, p.y + dy);
                return LRESULT(0);
            }
            with(&mut |st| {
                let before = st.mode;
                match k {
                    0x31..=0x35 => st.mode = (k - 0x31) as usize,
                    0x61..=0x65 => st.mode = (k - 0x61) as usize,
                    0x09 => st.mode = (st.mode + if shift { MODES.len() - 1 } else { 1 }) % MODES.len(),
                    // Backspace steps back a click in Angle mode
                    0x08 if st.mode == ANGLE => {
                        if st.arm_b.take().is_none() && st.arm_a.take().is_none() {
                            st.vertex = None;
                        }
                    }
                    0x43 => copy_now(st),
                    _ => {}
                }
                if st.mode != before {
                    START.store(st.mode, Ordering::Relaxed);
                    st.anchor = None;
                    st.boxed = None;
                    st.vertex = None;
                    st.arm_a = None;
                    st.arm_b = None;
                    let (_, s) = st.monitor_at((st.home.left + 1, st.home.top + 1));
                    let tb = st.toolbar(s);
                    invalidate(hwnd, &[grow(tb, 2)]);
                }
                refresh(st);
            });
            LRESULT(0)
        }
        WM_KEYUP => {
            // Shift let go: the snapped arm goes back to the cursor
            if wp.0 as u32 == VK_SHIFT.0 as u32 {
                with(&mut |st| refresh(st));
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            // clicked away / Alt+Tab: get out of the way
            if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Screenshot automation (--ruler x,y,mode): draw the overlay onto an RGBA frame, no window, no screen read.
pub fn overlay_rgba(rgba: &mut [u8], w: usize, h: usize, at: (i32, i32), mode: usize, accent: [u8; 3]) {
    unsafe {
        ACCENT.store(accent[0] as u32 | (accent[1] as u32) << 8 | (accent[2] as u32) << 16, Ordering::Relaxed);
        let screen = GetDC(None);
        let Some((bdc, bbmp, bbits)) = dib(screen, w as i32, h as i32) else { return };
        let Some((tdc, tbmp, tbits)) = dib(screen, w as i32, h as i32) else { return };
        ReleaseDC(None, screen);
        let base = std::slice::from_raw_parts_mut(bbits as *mut u32, w * h);
        for (d, s) in base.iter_mut().zip(rgba.chunks_exact(4)) {
            *d = (s[0] as u32) << 16 | (s[1] as u32) << 8 | s[2] as u32;
        }
        let mut st = Ruler { hwnd: None, w: w as i32, h: h as i32, base_dc: bdc, base_bmp: bbmp, bits: bbits, mode: mode.min(MODES.len() - 1), cur: at, anchor: None, boxed: None, vertex: None, arm_a: None, arm_b: None, copied: false, home: rc(0, 0, w as i32, h as i32), fonts: None, last: Vec::new(), origin: (0, 0) };
        if st.mode == 3 {
            st.boxed = Some(rc(at.0 - 260, at.1 - 150, at.0, at.1));
        }
        if st.mode == ANGLE {
            let v = (at.0 - 250, at.1 + 130);
            st.vertex = Some(v);
            st.arm_a = Some((v.0 + 330, v.1 + 70));
        }
        paint(&mut st, tdc, rc(0, 0, w as i32, h as i32));
        let _ = GdiFlush();
        let out = std::slice::from_raw_parts(tbits, w * h);
        for (d, s) in rgba.chunks_exact_mut(4).zip(out.iter()) {
            d[0] = (s >> 16 & 0xFF) as u8;
            d[1] = (s >> 8 & 0xFF) as u8;
            d[2] = (s & 0xFF) as u8;
            d[3] = 255;
        }
        if let Some((_, a, b)) = st.fonts {
            let _ = DeleteObject(a.into());
            let _ = DeleteObject(b.into());
        }
        let _ = DeleteDC(bdc);
        let _ = DeleteObject(bbmp.into());
        let _ = DeleteDC(tdc);
        let _ = DeleteObject(tbmp.into());
        let _ = PCWSTR::null();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_find_edges() {
        // 20 x 10 white, a 6 x 4 grey box at (5, 3)
        let (w, h) = (20usize, 10usize);
        let mut px = vec![0x00FF_FFFFu32; w * h];
        for y in 3..7 {
            for x in 5..11 {
                px[y * w + x] = 0x0080_8080;
            }
        }
        assert_eq!(spans(&px, w, h, 7, 4), (5, 10, 3, 6));
        // outside: runs to the image edges horizontally on row 1
        assert_eq!(spans(&px, w, h, 2, 1), (0, 19, 0, 9));
        // a faint border (12 levels, dark UI cards) still stops it
        px[4 * w + 11] = 0x008C_8C8C;
        assert_eq!(spans(&px, w, h, 7, 4).1, 10);
        // a smooth gradient doesn't: 2 levels per pixel across a row
        let mut g = vec![0u32; 40];
        for (i, v) in g.iter_mut().enumerate() {
            let c = 40 + i as u32 * 2;
            *v = c << 16 | c << 8 | c;
        }
        assert_eq!(spans(&g, 40, 1, 0, 0).1, 24);
    }

    #[test]
    fn angles() {
        let v = (100, 100);
        // screen y is down: (200, 0) from the corner is up-right, 45 degrees from the horizontal arm
        let (a, side) = angle_between(v, (200, 100), (200, 0));
        assert!((a - 45.0).abs() < 1e-9 && side > 0.0);
        let (a, side) = angle_between(v, (200, 100), (200, 200));
        assert!((a - 45.0).abs() < 1e-9 && side < 0.0);
        // across the +-180 seam: 170 and -170 degrees are 20 apart
        let p170 = polar(v, 100.0, 170f64.to_radians());
        let m170 = polar(v, 100.0, (-170f64).to_radians());
        assert!((angle_between(v, p170, m170).0 - 20.0).abs() < 1.5);
        assert!((angle_between(v, (0, 100), (200, 100)).0 - 180.0).abs() < 1e-9);
    }
}
