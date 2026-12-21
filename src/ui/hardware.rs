//! Hardware monitor: CPU (total, per thread, clock), GPU (load, temperature, clocks, power, fans, VRAM through
//! NVML), memory (with the sticks from SMBIOS), every physical disk's activity and speed, and the system itself.
//! Numbers come from `sys::monitor`, sampled once a second while this page is open.

use super::cards::panel;
use super::chart;
use crate::app::App;
use crate::sys::human_size;
use crate::sys::monitor::{self, Hw};
use crate::theme::{font, glyph, icon, light, semi, Palette};
use egui::{pos2, vec2, Align2, Color32, Rect, Ui};

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let hw = if app.cli.demo { monitor::demo().0 } else { monitor::hw() };
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    let sub = if hw.ready { format!("Live, every second  \u{00B7}  up {}", uptime(hw.uptime_s)) } else { "Reading sensors...".to_string() };
    let body = crate::app::page_title(ui, &p, content, "Hardware", &sub);
    if !hw.ready {
        return;
    }
    let gap = 16.0;
    let two = body.width() >= 820.0;
    let cw = if two { (body.width() - gap) / 2.0 } else { body.width() };
    let disks_h = 64.0 + hw.disks.len() as f32 * 74.0;
    let mem_h = 236.0 + hw.ram.len() as f32 * 22.0;
    let (h_cpu, h_gpu) = (318.0f32, 318.0f32);
    let sys_h = 150.0;
    let total = if two { h_cpu.max(h_gpu) + gap + mem_h.max(disks_h) + gap + sys_h } else { h_cpu + h_gpu + mem_h + disks_h + sys_h + gap * 4.0 };
    super::scroll_body(ui, body, "hw-scroll", total, |ui, r| {
        let at = |col: usize, y: f32, h: f32| Rect::from_min_size(pos2(r.left() + col as f32 * (cw + gap), r.top() + y), vec2(cw, h));
        let (cpu_r, gpu_r, mem_r, disk_r, sys_r) = if two {
            let y2 = h_cpu.max(h_gpu) + gap;
            let y3 = y2 + mem_h.max(disks_h) + gap;
            (at(0, 0.0, h_cpu), at(1, 0.0, h_gpu), at(0, y2, mem_h), at(1, y2, disks_h), Rect::from_min_size(pos2(r.left(), r.top() + y3), vec2(r.width(), sys_h)))
        } else {
            let mut y = 0.0;
            let mut next = |h: f32| {
                let q = at(0, y, h);
                y += h + gap;
                q
            };
            (next(h_cpu), next(h_gpu), next(mem_h), next(disks_h), next(sys_h))
        };
        cpu(ui, &p, cpu_r, &hw);
        gpu(ui, &p, gpu_r, &hw);
        memory(ui, &p, mem_r, &hw);
        disks(ui, &p, disk_r, &hw);
        system(ui, &p, sys_r, &hw);
    });
}

fn uptime(s: u64) -> String {
    let (d, h, m) = (s / 86400, s / 3600 % 24, s / 60 % 60);
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else {
        format!("{h}h {m}m")
    }
}

/// Panel header: coloured glyph, title, a dim second line; the big value on the right.
fn head(ui: &Ui, p: &Palette, r: Rect, g: &str, col: Color32, title: &str, sub: &str, value: &str) {
    let pt = ui.painter();
    pt.circle_filled(pos2(r.left() + 34.0, r.top() + 36.0), 16.0, col.gamma_multiply(if p.dark { 0.2 } else { 0.14 }));
    pt.text(pos2(r.left() + 34.0, r.top() + 36.0), Align2::CENTER_CENTER, g, icon(16.0), col);
    let clip = pt.with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 120.0, r.bottom())));
    clip.text(pos2(r.left() + 60.0, r.top() + 27.0), Align2::LEFT_CENTER, title, semi(15.0), p.text);
    clip.text(pos2(r.left() + 60.0, r.top() + 46.0), Align2::LEFT_CENTER, sub, font(12.0), p.text2);
    pt.text(pos2(r.right() - 20.0, r.top() + 36.0), Align2::RIGHT_CENTER, value, light(30.0), p.text);
}

/// "label  value" pairs in a row of columns.
fn stats(ui: &Ui, p: &Palette, x: f32, y: f32, w: f32, items: &[(&str, String)]) {
    let n = items.len().max(1) as f32;
    let cw = w / n;
    for (i, (k, v)) in items.iter().enumerate() {
        let cx = x + i as f32 * cw;
        let clip = ui.painter().with_clip_rect(Rect::from_min_size(pos2(cx, y - 2.0), vec2(cw - 8.0, 44.0)));
        clip.text(pos2(cx, y), Align2::LEFT_TOP, *k, font(12.0), p.text3);
        clip.text(pos2(cx, y + 17.0), Align2::LEFT_TOP, v, semi(15.0), p.text);
    }
}

fn bar(ui: &Ui, p: &Palette, r: Rect, frac: f32, col: Color32) {
    ui.painter().rect_filled(r, r.height() / 2.0, p.g(if p.dark { 0x3A } else { 0xE2 }));
    let f = Rect::from_min_size(r.min, vec2(r.width() * frac.clamp(0.0, 1.0), r.height()));
    if f.width() > 0.5 {
        ui.painter().rect_filled(f, r.height() / 2.0, col);
    }
}

fn cpu(ui: &Ui, p: &Palette, r: Rect, hw: &Hw) {
    panel(ui, p, r);
    let short = hw.cpu_name.replace("(R)", "").replace("(TM)", "").replace(" CPU", "").replace("  ", " ");
    head(ui, p, r, glyph::PROCESSES, p.cpu, "CPU", &short, &format!("{:.0}%", hw.cpu));
    let g = Rect::from_min_max(pos2(r.left() + 20.0, r.top() + 68.0), pos2(r.right() - 20.0, r.top() + 168.0));
    chart::grid(ui.painter(), p, g);
    chart::area(ui.painter(), g, &hw.cpu_hist, 100.0, p.cpu, p.cpu.gamma_multiply(0.22));
    stats(ui, p, r.left() + 20.0, g.bottom() + 12.0, r.width() - 40.0, &[
        ("Speed", if hw.mhz > 0.0 { format!("{:.2} GHz", hw.mhz / 1000.0) } else { "-".into() }),
        ("Base", format!("{:.2} GHz", hw.base_mhz as f32 / 1000.0)),
        ("Cores", hw.cores.to_string()),
        ("Threads", hw.threads.to_string()),
    ]);
    // one small bar per logical processor
    let n = hw.per_core.len();
    if n > 0 {
        let top = g.bottom() + 62.0;
        let avail = r.bottom() - 16.0 - top;
        let cols = n.min(((r.width() - 40.0) / 14.0) as usize).max(1);
        let rows = n.div_ceil(cols);
        let bw = (r.width() - 40.0 - (cols as f32 - 1.0) * 3.0) / cols as f32;
        let bh = ((avail - (rows as f32 - 1.0) * 4.0) / rows as f32).max(6.0);
        for (i, v) in hw.per_core.iter().enumerate() {
            let x = r.left() + 20.0 + (i % cols) as f32 * (bw + 3.0);
            let y = top + (i / cols) as f32 * (bh + 4.0);
            let cell = Rect::from_min_size(pos2(x, y), vec2(bw, bh));
            ui.painter().rect_filled(cell, 2.0, p.cpu.gamma_multiply(0.12));
            let f = Rect::from_min_max(pos2(x, cell.bottom() - bh * v / 100.0), cell.max);
            ui.painter().rect_filled(f, 2.0, p.cpu);
        }
    }
}

fn gpu(ui: &Ui, p: &Palette, r: Rect, hw: &Hw) {
    panel(ui, p, r);
    let Some(g) = &hw.gpu else { return };
    let sub = if g.driver.is_empty() { g.name.clone() } else { format!("{}  \u{00B7}  driver {}", g.name, g.driver) };
    head(ui, p, r, glyph::GPU, p.gpu, "GPU", &sub, &format!("{:.0}%", g.util));
    let gr = Rect::from_min_max(pos2(r.left() + 20.0, r.top() + 68.0), pos2(r.right() - 20.0, r.top() + 168.0));
    chart::grid(ui.painter(), p, gr);
    chart::area(ui.painter(), gr, &g.util_hist, 100.0, p.gpu, p.gpu.gamma_multiply(0.22));
    if !g.temp_hist.is_empty() {
        // temperature as a second line, 0..100 C
        let hot = Color32::from_rgb(0xF7, 0x8B, 0x4A);
        chart::line(ui.painter(), gr, &g.temp_hist, 100.0, hot);
        ui.painter().text(gr.right_top() + vec2(-6.0, 6.0), Align2::RIGHT_TOP, "temperature", font(11.0), hot);
    }
    let fans = if g.fans.is_empty() { "-".to_string() } else { format!("{}%", g.fans.iter().max().unwrap_or(&0)) };
    stats(ui, p, r.left() + 20.0, gr.bottom() + 12.0, r.width() - 40.0, &[
        ("Temperature", g.temp.map_or("-".into(), |t| format!("{t:.0} \u{00B0}C"))),
        ("Core clock", if g.core_mhz > 0 { format!("{} MHz", g.core_mhz) } else { "-".into() }),
        ("Memory clock", if g.mem_mhz > 0 { format!("{} MHz", g.mem_mhz) } else { "-".into() }),
        ("Fans", fans),
    ]);
    let y = gr.bottom() + 66.0;
    let half = (r.width() - 40.0 - 20.0) / 2.0;
    let meter = |x: f32, label: &str, val: String, frac: f32, col: Color32| {
        ui.painter().text(pos2(x, y), Align2::LEFT_TOP, label, font(12.0), p.text3);
        ui.painter().text(pos2(x + half, y), Align2::RIGHT_TOP, val, font(12.0), p.text2);
        bar(ui, p, Rect::from_min_size(pos2(x, y + 20.0), vec2(half, 6.0)), frac, col);
    };
    if g.power_limit_w > 0.0 {
        meter(r.left() + 20.0, "Power", format!("{:.0} / {:.0} W", g.power_w, g.power_limit_w), g.power_w / g.power_limit_w, p.gpu);
    }
    if g.vram_total > 0 {
        meter(r.left() + 40.0 + half, "VRAM", format!("{} / {}", human_size(g.vram_used), human_size(g.vram_total)), g.vram_used as f32 / g.vram_total as f32, p.mem);
    }
}

fn memory(ui: &Ui, p: &Palette, r: Rect, hw: &Hw) {
    panel(ui, p, r);
    let pct = hw.mem_used as f32 / hw.mem_total.max(1) as f32 * 100.0;
    let sticks = if hw.ram.is_empty() { String::new() } else { format!("{} sticks  \u{00B7}  {} MT/s", hw.ram.len(), hw.ram[0].mts) };
    head(ui, p, r, glyph::MEMORY, p.mem, "Memory", &sticks, &format!("{pct:.0}%"));
    let gr = Rect::from_min_max(pos2(r.left() + 20.0, r.top() + 68.0), pos2(r.right() - 20.0, r.top() + 140.0));
    chart::grid(ui.painter(), p, gr);
    chart::area(ui.painter(), gr, &hw.mem_hist, 100.0, p.mem, p.mem.gamma_multiply(0.22));
    stats(ui, p, r.left() + 20.0, gr.bottom() + 12.0, r.width() - 40.0, &[
        ("In use", human_size(hw.mem_used)),
        ("Total", human_size(hw.mem_total)),
        ("Committed", format!("{:.1} / {:.0} GB", hw.commit_used as f64 / 1073741824.0, hw.commit_limit as f64 / 1073741824.0)),
    ]);
    // the sticks, one per line
    let y0 = gr.bottom() + 64.0;
    let cw = r.width() - 40.0;
    for (i, s) in hw.ram.iter().enumerate() {
        let x = r.left() + 20.0;
        let y = y0 + i as f32 * 22.0;
        let what = [format!("{} GB", s.size_mb / 1024), format!("{} MT/s", s.mts), s.maker.clone(), s.part.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  \u{00B7}  ");
        let clip = ui.painter().with_clip_rect(Rect::from_min_size(pos2(x, y - 2.0), vec2(cw - 10.0, 20.0)));
        clip.text(pos2(x, y), Align2::LEFT_TOP, &s.slot, font(12.0), p.text3);
        clip.text(pos2(x + 96.0, y), Align2::LEFT_TOP, what, font(12.0), p.text);
    }
}

fn disks(ui: &Ui, p: &Palette, r: Rect, hw: &Hw) {
    panel(ui, p, r);
    let busiest = hw.disks.iter().map(|d| d.active).fold(0.0, f32::max);
    head(ui, p, r, "\u{EDA2}", p.disk, "Disks", &format!("{} physical", hw.disks.len()), &format!("{busiest:.0}%"));
    for (i, d) in hw.disks.iter().enumerate() {
        let y = r.top() + 64.0 + i as f32 * 74.0;
        let row = Rect::from_min_max(pos2(r.left() + 20.0, y), pos2(r.right() - 20.0, y + 64.0));
        let gw = (row.width() * 0.42).min(220.0);
        let gr = Rect::from_min_max(pos2(row.right() - gw, row.top() + 6.0), pos2(row.right(), row.bottom() - 6.0));
        chart::grid(ui.painter(), p, gr);
        chart::area(ui.painter(), gr, &d.hist, 100.0, p.disk, p.disk.gamma_multiply(0.22));
        let letters = d.name.split_whitespace().skip(1).collect::<Vec<_>>().join(" ");
        let num = d.name.split_whitespace().next().unwrap_or("");
        let title = if d.model.is_empty() { format!("Disk {num}") } else { d.model.clone() };
        let clip = ui.painter().with_clip_rect(Rect::from_min_max(row.min, pos2(gr.left() - 12.0, row.bottom())));
        clip.text(pos2(row.left(), row.top() + 12.0), Align2::LEFT_CENTER, format!("{letters}  {title}"), semi(13.0), p.text);
        clip.text(pos2(row.left(), row.top() + 32.0), Align2::LEFT_CENTER, format!("{:.0}% active", d.active), font(12.0), p.text2);
        clip.text(pos2(row.left(), row.top() + 50.0), Align2::LEFT_CENTER, format!("Read {}/s   Write {}/s", human_size(d.read as u64), human_size(d.write as u64)), font(12.0), p.text3);
    }
}

fn system(ui: &Ui, p: &Palette, r: Rect, hw: &Hw) {
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 20.0, r.top() + 22.0), Align2::LEFT_CENTER, "System", semi(14.0), p.text);
    stats(ui, p, r.left() + 20.0, r.top() + 42.0, r.width() - 40.0, &[("Windows", hw.os.clone()), ("Up for", uptime(hw.uptime_s))]);
    stats(ui, p, r.left() + 20.0, r.top() + 92.0, r.width() - 40.0, &[
        ("Motherboard", if hw.board.is_empty() { "-".into() } else { hw.board.clone() }),
        ("BIOS", if hw.bios.is_empty() { "-".into() } else { hw.bios.clone() }),
    ]);
}

/// One line for the Home tile: "CPU 23% · GPU 61% 66 °C · RAM 31%".
pub fn tile_line() -> String {
    let hw = monitor::peek_hw();
    let Some(hw) = hw else { return "CPU, GPU, RAM, disks, live".into() };
    let mut s = format!("CPU {:.0}%", hw.cpu);
    if let Some(g) = &hw.gpu {
        s += &format!("  \u{00B7}  GPU {:.0}%", g.util);
        if let Some(t) = g.temp {
            s += &format!(" {t:.0} \u{00B0}C");
        }
    }
    s
}
