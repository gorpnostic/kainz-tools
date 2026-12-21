//! Network monitor: download/upload for the adapter you're online with, ping to your router and to the internet
//! (1.1.1.1) with packet loss, every adapter, and which apps have connections open. From `sys::monitor`.

use super::cards::panel;
use super::chart;
use crate::app::App;
use crate::sys::human_size;
use crate::sys::monitor::{self, Adapter, Net};
use crate::theme::{font, icon, light, semi, Palette};
use egui::{pos2, vec2, Align2, Color32, Rect, Ui};

const UP: Color32 = Color32::from_rgb(0xF7, 0x8B, 0x4A);

/// Bytes per second as bits, the way speeds are sold: "18.4 Mbps".
pub fn rate(bytes_s: f64) -> String {
    let b = bytes_s * 8.0;
    if b < 1e3 {
        format!("{b:.0} bps")
    } else if b < 1e6 {
        format!("{:.0} Kbps", b / 1e3)
    } else if b < 1e9 {
        format!("{:.1} Mbps", b / 1e6)
    } else {
        format!("{:.2} Gbps", b / 1e9)
    }
}

fn link(bps: u64) -> String {
    if bps == 0 {
        "-".into()
    } else if bps >= 1_000_000_000 {
        format!("{} Gbps", bps as f64 / 1e9)
    } else {
        format!("{} Mbps", bps / 1_000_000)
    }
}

/// The adapter you're online through: has a gateway, most traffic.
fn primary(net: &Net) -> Option<&Adapter> {
    net.adapters.iter().filter(|a| !a.gateway.is_empty()).max_by(|a, b| (a.recv + a.send).total_cmp(&(b.recv + b.send))).or(net.adapters.first())
}

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let net = if app.cli.demo { monitor::demo().1 } else { monitor::net() };
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    let sub = match primary(&net) {
        Some(a) if net.ready => format!("{}  \u{00B7}  {}", a.alias, link(a.link_bps)),
        _ if net.ready => "No network adapters are up".to_string(),
        _ => "Reading adapters...".to_string(),
    };
    let body = crate::app::page_title(ui, &p, content, "Network", &sub);
    if !net.ready {
        return;
    }
    let gap = 16.0;
    let two = body.width() >= 820.0;
    let cw = if two { (body.width() - gap) / 2.0 } else { body.width() };
    let h_top = 276.0;
    let h_ping = 250.0;
    let h_ad = (64.0 + net.adapters.len() as f32 * 58.0).max(if two { h_ping } else { 0.0 });
    let n_apps = net.apps.len().min(40);
    let h_apps = 92.0 + n_apps.max(1) as f32 * 30.0;
    let total = if two { h_top + gap + h_ping.max(h_ad) + gap + h_apps } else { h_top + h_ping + h_ad + h_apps + gap * 3.0 };
    super::scroll_body(ui, body, "net-scroll", total, |ui, r| {
        let top = Rect::from_min_size(r.min, vec2(r.width(), h_top));
        let y2 = top.bottom() + gap;
        let (ping_r, ad_r, y3) = if two {
            let row = h_ping.max(h_ad);
            (Rect::from_min_size(pos2(r.left(), y2), vec2(cw, row)), Rect::from_min_size(pos2(r.left() + cw + gap, y2), vec2(cw, row)), y2 + row + gap)
        } else {
            (Rect::from_min_size(pos2(r.left(), y2), vec2(cw, h_ping)), Rect::from_min_size(pos2(r.left(), y2 + h_ping + gap), vec2(cw, h_ad)), y2 + h_ping + gap + h_ad + gap)
        };
        let apps_r = Rect::from_min_size(pos2(r.left(), y3), vec2(r.width(), h_apps));
        throughput(ui, &p, top, &net);
        ping(ui, &p, ping_r, &net);
        adapters(ui, &p, ad_r, &net);
        apps(ui, &p, apps_r, &net, n_apps);
    });
}

fn head(ui: &Ui, p: &Palette, r: Rect, g: &str, col: Color32, title: &str, sub: &str, right: f32) {
    let pt = ui.painter();
    pt.circle_filled(pos2(r.left() + 34.0, r.top() + 36.0), 16.0, col.gamma_multiply(if p.dark { 0.2 } else { 0.14 }));
    pt.text(pos2(r.left() + 34.0, r.top() + 36.0), Align2::CENTER_CENTER, g, icon(16.0), col);
    let clip = pt.with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - right, r.bottom())));
    clip.text(pos2(r.left() + 60.0, r.top() + 27.0), Align2::LEFT_CENTER, title, semi(15.0), p.text);
    clip.text(pos2(r.left() + 60.0, r.top() + 46.0), Align2::LEFT_CENTER, sub, font(12.0), p.text2);
}

fn stats(ui: &Ui, p: &Palette, x: f32, y: f32, w: f32, items: &[(&str, String, Option<Color32>)]) {
    let cw = w / items.len().max(1) as f32;
    for (i, (k, v, dot)) in items.iter().enumerate() {
        let cx = x + i as f32 * cw;
        let clip = ui.painter().with_clip_rect(Rect::from_min_size(pos2(cx, y - 2.0), vec2(cw - 8.0, 44.0)));
        let mut lx = cx;
        if let Some(c) = dot {
            clip.circle_filled(pos2(cx + 4.0, y + 7.0), 4.0, *c);
            lx += 13.0;
        }
        clip.text(pos2(lx, y), Align2::LEFT_TOP, *k, font(12.0), p.text3);
        clip.text(pos2(cx, y + 17.0), Align2::LEFT_TOP, v, semi(15.0), p.text);
    }
}

fn throughput(ui: &Ui, p: &Palette, r: Rect, net: &Net) {
    panel(ui, p, r);
    let Some(a) = primary(net) else {
        ui.painter().text(r.center(), Align2::CENTER_CENTER, "Not connected", font(14.0), p.text2);
        return;
    };
    let kind = if a.desc.is_empty() { a.kind.clone() } else { a.desc.clone() };
    let g = if a.kind.contains("Wi") { "\u{E701}" } else { "\u{E839}" };
    head(ui, p, r, g, p.net, &a.alias, &kind, 280.0);
    // big down / up on the right
    let pt = ui.painter();
    pt.text(pos2(r.right() - 20.0, r.top() + 30.0), Align2::RIGHT_CENTER, rate(a.send), light(20.0), p.text);
    let up_w = pt.layout_no_wrap(rate(a.send), light(20.0), p.text).size().x;
    pt.text(pos2(r.right() - 26.0 - up_w, r.top() + 30.0), Align2::RIGHT_CENTER, "\u{E74A}", icon(12.0), UP);
    let x2 = r.right() - 50.0 - up_w;
    pt.text(pos2(x2, r.top() + 30.0), Align2::RIGHT_CENTER, rate(a.recv), light(20.0), p.text);
    let dn_w = pt.layout_no_wrap(rate(a.recv), light(20.0), p.text).size().x;
    pt.text(pos2(x2 - 6.0 - dn_w, r.top() + 30.0), Align2::RIGHT_CENTER, "\u{E74B}", icon(12.0), p.net);

    let gr = Rect::from_min_max(pos2(r.left() + 20.0, r.top() + 68.0), pos2(r.right() - 20.0, r.top() + 196.0));
    chart::grid(pt, p, gr);
    let peak = a.recv_hist.iter().chain(a.send_hist.iter()).copied().filter(|v| v.is_finite()).fold(0.0f32, f32::max);
    // scale in bits so the axis reads like a speed
    let max_bits = chart::nice_max((peak * 8.0).max(1e6));
    let max = max_bits / 8.0;
    chart::area(pt, gr, &a.recv_hist, max, p.net, p.net.gamma_multiply(0.22));
    chart::line(pt, gr, &a.send_hist, max, UP);
    pt.text(gr.left_top() + vec2(6.0, 5.0), Align2::LEFT_TOP, rate(max as f64), font(11.0), p.text3);
    pt.text(gr.left_bottom() + vec2(6.0, -5.0), Align2::LEFT_BOTTOM, "60 seconds", font(11.0), p.text3);
    stats(ui, p, r.left() + 20.0, gr.bottom() + 14.0, r.width() - 40.0, &[
        ("Download", rate(a.recv), Some(p.net)),
        ("Upload", rate(a.send), Some(UP)),
        ("Down since open", human_size(a.received), None),
        ("Up since open", human_size(a.sent), None),
        ("IPv4", if a.ipv4.is_empty() { "-".into() } else { a.ipv4.clone() }, None),
        ("Link", link(a.link_bps), None),
    ]);
}

fn ping(ui: &Ui, p: &Palette, r: Rect, net: &Net) {
    panel(ui, p, r);
    let loss = if net.pings > 0 { net.lost as f32 / net.pings as f32 * 100.0 } else { 0.0 };
    head(ui, p, r, "\u{E9D9}", p.accent, "Ping", &format!("Router {}  \u{00B7}  internet {}", if net.gateway.is_empty() { "-" } else { &net.gateway }, monitor::PING_HOST), 130.0);
    let ms = |v: Option<f32>| match v {
        Some(v) if v < 1.0 => "<1 ms".to_string(),
        Some(v) => format!("{v:.0} ms"),
        None if net.pings == 0 => "-".into(),
        None => "lost".into(),
    };
    ui.painter().text(pos2(r.right() - 20.0, r.top() + 36.0), Align2::RIGHT_CENTER, ms(net.ping_web), light(30.0), p.text);
    let gr = Rect::from_min_max(pos2(r.left() + 20.0, r.top() + 68.0), pos2(r.right() - 20.0, r.bottom() - 70.0));
    chart::grid(ui.painter(), p, gr);
    let peak = net.web_hist.iter().chain(net.gw_hist.iter()).copied().filter(|v| v.is_finite()).fold(0.0f32, f32::max);
    let max = chart::nice_max(peak.max(20.0));
    // lost pings: a red tick at the top of the graph
    let n = net.web_hist.len();
    for (i, v) in net.web_hist.iter().enumerate() {
        if v.is_nan() {
            let x = gr.right() - (n - 1 - i) as f32 * gr.width() / (monitor::HIST - 1) as f32;
            ui.painter().line_segment([pos2(x, gr.top()), pos2(x, gr.bottom())], egui::Stroke::new(2.0, Color32::from_rgb(0xE8, 0x48, 0x55).gamma_multiply(0.7)));
        }
    }
    chart::area(ui.painter(), gr, &net.web_hist, max, p.net, p.net.gamma_multiply(0.18));
    chart::line(ui.painter(), gr, &net.gw_hist, max, p.accent);
    ui.painter().text(gr.left_top() + vec2(6.0, 5.0), Align2::LEFT_TOP, format!("{max:.0} ms"), font(11.0), p.text3);
    stats(ui, p, r.left() + 20.0, gr.bottom() + 14.0, r.width() - 40.0, &[
        ("Internet", ms(net.ping_web), Some(p.net)),
        ("Router", ms(net.ping_gw), Some(p.accent)),
        ("Packet loss", format!("{loss:.1}%"), None),
    ]);
}

fn adapters(ui: &Ui, p: &Palette, r: Rect, net: &Net) {
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 20.0, r.top() + 24.0), Align2::LEFT_CENTER, "Adapters", semi(15.0), p.text);
    ui.painter().text(pos2(r.right() - 20.0, r.top() + 24.0), Align2::RIGHT_CENTER, format!("{} up", net.adapters.len()), font(12.0), p.text3);
    for (i, a) in net.adapters.iter().enumerate() {
        let y = r.top() + 52.0 + i as f32 * 58.0;
        let row = Rect::from_min_max(pos2(r.left() + 20.0, y), pos2(r.right() - 20.0, y + 50.0));
        if i > 0 {
            ui.painter().rect_filled(Rect::from_min_size(pos2(row.left(), y - 5.0), vec2(row.width(), 1.0)), 0.0, p.divider);
        }
        let g = if a.kind.contains("Wi") { "\u{E701}" } else { "\u{E839}" };
        ui.painter().text(pos2(row.left() + 10.0, row.top() + 16.0), Align2::CENTER_CENTER, g, icon(14.0), p.net);
        let rates = format!("\u{2193} {}   \u{2191} {}", rate(a.recv), rate(a.send));
        let rw = ui.painter().layout_no_wrap(rates.clone(), font(12.0), p.text2).size().x;
        ui.painter().text(pos2(row.right(), row.top() + 16.0), Align2::RIGHT_CENTER, rates, font(12.0), p.text2);
        let clip = ui.painter().with_clip_rect(Rect::from_min_max(row.min, pos2(row.right() - rw - 12.0, row.bottom())));
        clip.text(pos2(row.left() + 28.0, row.top() + 16.0), Align2::LEFT_CENTER, format!("{}  \u{00B7}  {}", a.alias, link(a.link_bps)), semi(13.0), p.text);
        let ip = [a.ipv4.as_str(), a.ipv6.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("   ");
        let line2 = if ip.is_empty() { a.desc.clone() } else { format!("{ip}   {}", a.desc) };
        let clip2 = ui.painter().with_clip_rect(row);
        clip2.text(pos2(row.left() + 28.0, row.top() + 36.0), Align2::LEFT_CENTER, line2, font(12.0), p.text3);
    }
}

fn apps(ui: &Ui, p: &Palette, r: Rect, net: &Net, n: usize) {
    panel(ui, p, r);
    let total: u32 = net.apps.iter().map(|a| a.established).sum();
    ui.painter().text(pos2(r.left() + 20.0, r.top() + 24.0), Align2::LEFT_CENTER, "Apps on the network", semi(15.0), p.text);
    ui.painter().text(pos2(r.right() - 20.0, r.top() + 24.0), Align2::RIGHT_CENTER, format!("{total} open connections  \u{00B7}  {} apps", net.apps.len()), font(12.0), p.text3);
    // columns: name | connections bar | listening | udp | talking to
    let x0 = r.left() + 20.0;
    let w = r.width() - 40.0;
    let cols = [x0, x0 + w * 0.26, x0 + w * 0.48, x0 + w * 0.58, x0 + w * 0.68];
    let hy = r.top() + 58.0;
    for (i, h) in ["App", "Connections", "Listening", "UDP", "Talking to"].iter().enumerate() {
        ui.painter().text(pos2(cols[i], hy), Align2::LEFT_CENTER, *h, font(12.0), p.text3);
    }
    ui.painter().rect_filled(Rect::from_min_size(pos2(x0, hy + 14.0), vec2(w, 1.0)), 0.0, p.divider);
    let most = net.apps.iter().map(|a| a.established).max().unwrap_or(1).max(1);
    for (i, a) in net.apps.iter().take(n).enumerate() {
        let y = hy + 34.0 + i as f32 * 30.0;
        let cell = |c: usize| Rect::from_min_max(pos2(cols[c], y - 12.0), pos2(if c + 1 < cols.len() { cols[c + 1] - 10.0 } else { x0 + w }, y + 12.0));
        ui.painter().with_clip_rect(cell(0)).text(pos2(cols[0], y), Align2::LEFT_CENTER, &a.name, font(13.0), p.text);
        let bw = (cols[2] - cols[1] - 60.0).max(20.0);
        let bar = Rect::from_min_size(pos2(cols[1], y - 3.0), vec2(bw, 6.0));
        ui.painter().rect_filled(bar, 3.0, p.g(if p.dark { 0x3A } else { 0xE2 }));
        if a.established > 0 {
            ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2((bw * a.established as f32 / most as f32).max(6.0), 6.0)), 3.0, p.net);
        }
        ui.painter().text(pos2(bar.right() + 10.0, y), Align2::LEFT_CENTER, a.established.to_string(), font(13.0), p.text);
        ui.painter().text(pos2(cols[2], y), Align2::LEFT_CENTER, if a.listening > 0 { a.listening.to_string() } else { "-".into() }, font(13.0), p.text2);
        ui.painter().text(pos2(cols[3], y), Align2::LEFT_CENTER, if a.udp > 0 { a.udp.to_string() } else { "-".into() }, font(13.0), p.text2);
        let more = if a.remotes.len() > 2 { format!("  +{}", a.remotes.len() - 2) } else { String::new() };
        let to = format!("{}{more}", a.remotes.iter().take(2).cloned().collect::<Vec<_>>().join(", "));
        ui.painter().with_clip_rect(cell(4)).text(pos2(cols[4], y), Align2::LEFT_CENTER, if to.is_empty() { "-".to_string() } else { to }, font(12.0), p.text3);
    }
    if net.apps.is_empty() {
        ui.painter().text(pos2(x0, hy + 34.0), Align2::LEFT_CENTER, "No connections right now", font(13.0), p.text2);
    }
}

/// Home tile line: "↓ 2.3 Mbps · ↑ 41 Kbps · 14 ms".
pub fn tile_line() -> String {
    let Some(net) = monitor::peek_net() else { return "Speed, ping, apps online".into() };
    let Some(a) = primary(&net) else { return "Not connected".into() };
    let mut s = format!("\u{2193} {}  \u{2191} {}", rate(a.recv), rate(a.send));
    if let Some(v) = net.ping_web {
        s += &format!("  \u{00B7}  {v:.0} ms");
    }
    s
}
