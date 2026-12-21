//! Live system numbers for the Hardware and Network pages, sampled once a second on a background thread, and only
//! while one of those pages asked for them in the last few seconds (no cost when nobody is looking).
//!
//! Sources: PDH (the counters Task Manager reads) for CPU, disks and non-NVIDIA GPUs; NVML (ships with the NVIDIA
//! driver) for GPU temperature, clocks, power, fans and VRAM; GlobalMemoryStatusEx; SMBIOS for RAM sticks, board
//! and BIOS; the interface table for network throughput; ICMP echo for ping; the TCP/UDP owner tables for which apps
//! have connections open. The PDH and network approach is KainzProcesses' / kainz-taskmgr's.

use super::pdh::{Counter, Query};
use super::reg::{reg_close, reg_dword, reg_open, reg_string, HKLM};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const HIST: usize = 60;
pub type Series = VecDeque<f32>;

fn push(s: &mut Series, v: f32) {
    if s.len() >= HIST {
        s.pop_front();
    }
    s.push_back(v);
}

#[derive(Clone, Default)]
pub struct Gpu {
    pub name: String,
    pub driver: String,
    pub util: f32,
    pub temp: Option<f32>,
    pub core_mhz: u32,
    pub mem_mhz: u32,
    pub power_w: f32,
    pub power_limit_w: f32,
    pub fans: Vec<u32>,
    pub vram_used: u64,
    pub vram_total: u64,
    pub util_hist: Series,
    pub temp_hist: Series,
}

#[derive(Clone, Default)]
pub struct Disk {
    pub name: String,
    pub model: String,
    pub active: f32,
    pub read: f64,
    pub write: f64,
    pub hist: Series,
}

#[derive(Clone, Default)]
pub struct Ram {
    pub slot: String,
    pub size_mb: u64,
    /// running speed (configured), and what the stick is rated for
    pub mts: u32,
    pub rated: u32,
    pub maker: String,
    pub part: String,
}

#[derive(Clone, Default)]
pub struct Hw {
    pub ready: bool,
    pub cpu_name: String,
    pub base_mhz: u32,
    pub cores: u32,
    pub threads: u32,
    pub cpu: f32,
    pub cpu_hist: Series,
    pub per_core: Vec<f32>,
    pub mhz: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub mem_hist: Series,
    pub commit_used: u64,
    pub commit_limit: u64,
    pub gpu: Option<Gpu>,
    pub disks: Vec<Disk>,
    pub ram: Vec<Ram>,
    pub os: String,
    pub board: String,
    pub bios: String,
    pub uptime_s: u64,
}

#[derive(Clone, Default)]
pub struct Adapter {
    pub alias: String,
    pub desc: String,
    pub kind: String,
    pub link_bps: u64,
    pub ipv4: String,
    pub ipv6: String,
    pub gateway: String,
    /// bytes per second
    pub send: f64,
    pub recv: f64,
    pub send_hist: Series,
    pub recv_hist: Series,
    /// bytes since the page was first opened
    pub sent: u64,
    pub received: u64,
}

#[derive(Clone, Default)]
pub struct AppConn {
    pub name: String,
    pub pid: u32,
    pub established: u32,
    pub listening: u32,
    pub udp: u32,
    pub remotes: Vec<String>,
}

#[derive(Clone, Default)]
pub struct Net {
    pub ready: bool,
    pub adapters: Vec<Adapter>,
    pub gateway: String,
    /// last round trip in ms (None = lost / not yet)
    pub ping_gw: Option<f32>,
    pub ping_web: Option<f32>,
    /// NaN where a ping was lost
    pub gw_hist: Series,
    pub web_hist: Series,
    pub pings: u32,
    pub lost: u32,
    pub apps: Vec<AppConn>,
}

pub const PING_HOST: &str = "1.1.1.1";

static HW: Mutex<Option<Hw>> = Mutex::new(None);
static NET: Mutex<Option<Net>> = Mutex::new(None);
static WANT_HW: AtomicI64 = AtomicI64::new(0);
static WANT_NET: AtomicI64 = AtomicI64::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);

fn wanted(a: &AtomicI64) -> bool {
    super::now_ms() - a.load(Ordering::Relaxed) < 4000
}

fn ensure_started() {
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::Builder::new().name("monitor".into()).spawn(sampler).ok();
    std::thread::Builder::new().name("ping".into()).spawn(pinger).ok();
}

/// The Hardware page is open: keep sampling. Returns the latest numbers.
pub fn hw() -> Hw {
    WANT_HW.store(super::now_ms(), Ordering::Relaxed);
    ensure_started();
    HW.lock().unwrap().clone().unwrap_or_default()
}

/// The last hardware sample without asking for more (Home tile): None if the page was never opened.
pub fn peek_hw() -> Option<Hw> {
    if !wanted(&WANT_HW) {
        return None;
    }
    HW.lock().unwrap().clone()
}

/// The last network sample without asking for more (Home tile).
pub fn peek_net() -> Option<Net> {
    if !wanted(&WANT_NET) {
        return None;
    }
    NET.lock().unwrap().clone()
}

pub fn net() -> Net {
    WANT_NET.store(super::now_ms(), Ordering::Relaxed);
    ensure_started();
    NET.lock().unwrap().clone().unwrap_or_default()
}

// ---------------------------------------------------------------- sampler thread

struct HwCounters {
    q: Query,
    util: Option<Counter>,
    cores: Option<Counter>,
    perf: Option<Counter>,
    idle: Option<Counter>,
    read: Option<Counter>,
    write: Option<Counter>,
    gpu3d: Option<Counter>,
}

fn sampler() {
    let mut hw = Hw::default();
    let mut net = Net::default();
    let mut pdh: Option<HwCounters> = None;
    let mut netst = NetState::default();
    let mut names: HashMap<u32, String> = HashMap::new();
    let mut tick = 0u64;
    let mut arr = Vec::new();
    let mut buf = Vec::new();
    loop {
        let t0 = Instant::now();
        if wanted(&WANT_HW) {
            if !hw.ready {
                static_facts(&mut hw);
            }
            let c = pdh.get_or_insert_with(|| {
                let mut q = Query::new();
                let c = HwCounters {
                    util: q.add("\\Processor Information(_Total)\\% Processor Utility"),
                    cores: q.add("\\Processor Information(*)\\% Processor Utility"),
                    perf: q.add("\\Processor Information(_Total)\\% Processor Performance"),
                    idle: q.add("\\PhysicalDisk(*)\\% Idle Time"),
                    read: q.add("\\PhysicalDisk(*)\\Disk Read Bytes/sec"),
                    write: q.add("\\PhysicalDisk(*)\\Disk Write Bytes/sec"),
                    gpu3d: q.add("\\GPU Engine(*engtype_3D)\\Utilization Percentage"),
                    q,
                };
                // rate counters need two samples: take the first now so the page never opens on zeros
                c.q.collect();
                std::thread::sleep(Duration::from_millis(250));
                c
            });
            sample_hw(&mut hw, c, &mut arr, &mut buf);
            *HW.lock().unwrap() = Some(hw.clone());
        }
        if wanted(&WANT_NET) {
            sample_net(&mut net, &mut netst);
            if tick % 2 == 0 {
                net.apps = connections(&mut names);
            }
            net.ready = true;
            let mut g = NET.lock().unwrap();
            // the ping thread owns the ping fields
            if let Some(old) = g.as_ref() {
                net.ping_gw = old.ping_gw;
                net.ping_web = old.ping_web;
                net.gw_hist = old.gw_hist.clone();
                net.web_hist = old.web_hist.clone();
                net.pings = old.pings;
                net.lost = old.lost;
            }
            *g = Some(net.clone());
        }
        tick += 1;
        let idle = !wanted(&WANT_HW) && !wanted(&WANT_NET);
        let period = if idle { Duration::from_millis(500) } else { Duration::from_millis(1000) };
        std::thread::sleep(period.saturating_sub(t0.elapsed()));
    }
}

fn sample_hw(hw: &mut Hw, c: &HwCounters, arr: &mut Vec<(String, f64)>, buf: &mut Vec<u64>) {
    c.q.collect();
    if let Some(v) = c.util.and_then(|u| c.q.value(u)) {
        hw.cpu = (v as f32).clamp(0.0, 100.0);
        push(&mut hw.cpu_hist, hw.cpu);
    }
    if let Some(k) = c.cores {
        c.q.array(k, arr, buf);
        let mut cores: Vec<(u32, u32, f32)> = arr
            .iter()
            .filter_map(|(n, v)| {
                let (g, i) = n.split_once(',')?;
                Some((g.parse().ok()?, i.parse().ok()?, (*v as f32).clamp(0.0, 100.0)))
            })
            .collect();
        cores.sort_by_key(|c| (c.0, c.1));
        hw.per_core = cores.into_iter().map(|c| c.2).collect();
    }
    if let Some(v) = c.perf.and_then(|u| c.q.value(u)) {
        hw.mhz = hw.base_mhz as f32 * v as f32 / 100.0;
    }
    // disks: "0 C:", "1 D: E:"
    let mut disks: Vec<Disk> = Vec::new();
    let mut get = |ctr: Option<Counter>, f: &mut dyn FnMut(&mut Disk, f64)| {
        if let Some(k) = ctr {
            c.q.array(k, arr, buf);
            for (n, v) in arr.iter() {
                if n == "_Total" {
                    continue;
                }
                let i = match disks.iter().position(|d| &d.name == n) {
                    Some(i) => i,
                    None => {
                        disks.push(Disk { name: n.clone(), ..Default::default() });
                        disks.len() - 1
                    }
                };
                f(&mut disks[i], *v);
            }
        }
    };
    get(c.idle, &mut |d, v| d.active = (100.0 - v as f32).clamp(0.0, 100.0));
    get(c.read, &mut |d, v| d.read = v);
    get(c.write, &mut |d, v| d.write = v);
    disks.sort_by(|a, b| a.name.cmp(&b.name));
    let models = disk_models();
    for d in &mut disks {
        let old = hw.disks.iter().find(|o| o.name == d.name);
        d.hist = old.map(|o| o.hist.clone()).unwrap_or_default();
        push(&mut d.hist, d.active);
        let num: usize = d.name.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(usize::MAX);
        d.model = models.get(num).cloned().unwrap_or_default();
    }
    hw.disks = disks;
    // memory
    unsafe {
        use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut m).is_ok() {
            hw.mem_total = m.ullTotalPhys;
            hw.mem_used = m.ullTotalPhys - m.ullAvailPhys;
            hw.commit_limit = m.ullTotalPageFile;
            hw.commit_used = m.ullTotalPageFile - m.ullAvailPageFile;
            push(&mut hw.mem_hist, hw.mem_used as f32 / hw.mem_total.max(1) as f32 * 100.0);
        }
        hw.uptime_s = GetTickCount64() / 1000;
    }
    // GPU: NVML when there's an NVIDIA card, else the 3D engine counter
    let mut g = match nvml::read() {
        Some(s) => Gpu {
            name: s.name,
            driver: s.driver,
            util: s.util as f32,
            temp: Some(s.temp),
            core_mhz: s.core_mhz,
            mem_mhz: s.mem_mhz,
            power_w: s.power_w,
            power_limit_w: s.power_limit_w,
            fans: s.fans,
            vram_used: s.vram_used,
            vram_total: s.vram_total,
            ..Default::default()
        },
        None => {
            let mut util = 0.0;
            if let Some(k) = c.gpu3d {
                c.q.array(k, arr, buf);
                util = arr.iter().map(|(_, v)| *v as f32).sum::<f32>().min(100.0);
            }
            Gpu { name: "GPU".into(), util, ..Default::default() }
        }
    };
    if let Some(old) = &hw.gpu {
        g.util_hist = old.util_hist.clone();
        g.temp_hist = old.temp_hist.clone();
    }
    push(&mut g.util_hist, g.util);
    if let Some(t) = g.temp {
        push(&mut g.temp_hist, t);
    }
    hw.gpu = Some(g);
    hw.ready = true;
}

/// Things that don't change: CPU name and topology, OS, board, BIOS, RAM sticks.
fn static_facts(hw: &mut Hw) {
    if let Some(k) = reg_open(HKLM, "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0") {
        hw.cpu_name = reg_string(k, "ProcessorNameString").unwrap_or_default().trim().to_string();
        hw.base_mhz = reg_dword(k, "~MHz").unwrap_or(0);
        reg_close(k);
    }
    let (cores, threads) = topology();
    hw.cores = cores;
    hw.threads = threads;
    if let Some(k) = reg_open(HKLM, "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion") {
        let mut name = reg_string(k, "ProductName").unwrap_or_else(|| "Windows".into());
        let build: u32 = reg_string(k, "CurrentBuildNumber").and_then(|b| b.parse().ok()).unwrap_or(0);
        // the registry still says "Windows 10" on 11
        if build >= 22000 {
            name = name.replace("Windows 10", "Windows 11");
        }
        let ver = reg_string(k, "DisplayVersion").unwrap_or_default();
        let ubr = reg_dword(k, "UBR").unwrap_or(0);
        hw.os = format!("{name} {ver}  \u{00B7}  build {build}.{ubr}");
        reg_close(k);
    }
    let sm = smbios();
    hw.board = sm.board;
    hw.bios = sm.bios;
    hw.ram = sm.ram;
}

fn topology() -> (u32, u32) {
    use windows::Win32::System::SystemInformation::*;
    let mut cores = 0;
    let mut threads = 0;
    unsafe {
        let mut len = 0u32;
        let _ = GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut len);
        let mut buf = vec![0u8; len as usize];
        if GetLogicalProcessorInformationEx(RelationProcessorCore, Some(buf.as_mut_ptr() as *mut _), &mut len).is_ok() {
            let mut off = 0usize;
            while off < len as usize {
                let e = &*(buf.as_ptr().add(off) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX);
                if e.Relationship == RelationProcessorCore {
                    cores += 1;
                    let p = &e.Anonymous.Processor;
                    threads += if p.Flags == 1 { 2 } else { 1 };
                }
                off += e.Size as usize;
            }
        }
    }
    (cores, threads)
}

/// "SCSI\Disk&Ven_NVMe&Prod_Samsung_SSD_970\..." per disk number, from the disk driver's enum key.
fn disk_models() -> Vec<String> {
    static CACHE: Mutex<Option<Vec<String>>> = Mutex::new(None);
    if let Some(v) = CACHE.lock().unwrap().clone() {
        return v;
    }
    let mut out = Vec::new();
    if let Some(k) = reg_open(HKLM, "SYSTEM\\CurrentControlSet\\Services\\disk\\Enum") {
        let n = reg_dword(k, "Count").unwrap_or(0);
        for i in 0..n {
            let id = reg_string(k, &i.to_string()).unwrap_or_default();
            let prod = id.split('&').find_map(|p| p.strip_prefix("Prod_")).map(|p| p.split('\\').next().unwrap_or(p).replace('_', " ")).unwrap_or_default();
            let ven = id.split('&').find_map(|p| p.strip_prefix("Ven_")).unwrap_or("").replace('_', " ");
            let name = if ven.is_empty() || ven == "NVMe" || prod.starts_with(&ven) { prod } else { format!("{ven} {prod}") };
            out.push(name.trim().to_string());
        }
        reg_close(k);
    }
    *CACHE.lock().unwrap() = Some(out.clone());
    out
}

#[derive(Default)]
struct Smbios {
    board: String,
    bios: String,
    ram: Vec<Ram>,
}

/// Board, BIOS and memory sticks from the SMBIOS table (what CPU-Z's Memory/SPD tabs start from).
fn smbios() -> Smbios {
    use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, FIRMWARE_TABLE_PROVIDER};
    let mut out = Smbios::default();
    let rsmb = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
    let n = unsafe { GetSystemFirmwareTable(rsmb, 0, None) } as usize;
    if n < 8 {
        return out;
    }
    let mut b = vec![0u8; n];
    if unsafe { GetSystemFirmwareTable(rsmb, 0, Some(&mut b)) } as usize != n {
        return out;
    }
    parse_smbios(&b[8..], &mut out);
    out
}

fn parse_smbios(t: &[u8], out: &mut Smbios) {
    let mut o = 0usize;
    while o + 4 <= t.len() {
        let (kind, len) = (t[o], t[o + 1] as usize);
        if len < 4 || o + len > t.len() {
            break;
        }
        let f = &t[o..o + len];
        // the strings follow the formatted area, ending with a double null
        let mut strings = Vec::new();
        let mut s = o + len;
        loop {
            let end = t[s..].iter().position(|&c| c == 0).map(|e| s + e).unwrap_or(t.len());
            if end == s {
                s += 1;
                break;
            }
            strings.push(String::from_utf8_lossy(&t[s..end]).trim().to_string());
            s = end + 1;
            if s >= t.len() {
                break;
            }
        }
        if strings.is_empty() {
            s += 1;
        }
        let st = |i: usize| f.get(i).and_then(|&k| if k == 0 { None } else { strings.get(k as usize - 1).cloned() }).unwrap_or_default();
        let w = |i: usize| f.get(i..i + 2).map(|x| u16::from_le_bytes([x[0], x[1]])).unwrap_or(0);
        match kind {
            0 => out.bios = format!("{} {}", st(4), st(5)).trim().to_string(),
            2 => out.board = format!("{} {}", st(4), st(5)).trim().to_string(),
            17 => {
                let mut size = w(0x0C) as u64;
                if size == 0x7FFF {
                    size = f.get(0x1C..0x20).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as u64).unwrap_or(0);
                } else if size & 0x8000 != 0 {
                    size = (size & 0x7FFF) / 1024;
                }
                if size > 0 && size != 0xFFFF {
                    let conf = w(0x20) as u32;
                    let rated = w(0x15) as u32;
                    out.ram.push(Ram { slot: st(0x10), size_mb: size, mts: if conf > 0 { conf } else { rated }, rated, maker: st(0x17), part: st(0x1A) });
                }
            }
            127 => break,
            _ => {}
        }
        o = s;
    }
}

// ---------------------------------------------------------------- network

#[derive(Default)]
struct NetState {
    prev: HashMap<u64, (u64, u64)>,
    base: HashMap<u64, (u64, u64)>,
    at: Option<Instant>,
    addrs: HashMap<u64, (String, String, String)>,
    addrs_at: Option<Instant>,
}

fn sample_net(net: &mut Net, st: &mut NetState) {
    use windows::Win32::NetworkManagement::IpHelper::*;
    if st.addrs_at.is_none_or(|t| t.elapsed().as_secs() >= 10) {
        st.addrs = addresses();
        st.addrs_at = Some(Instant::now());
    }
    let now = Instant::now();
    let dt = st.at.map(|t| now.duration_since(t).as_secs_f64()).unwrap_or(0.0);
    st.at = Some(now);
    let mut out = Vec::new();
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return;
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        for r in rows {
            let filter = r.InterfaceAndOperStatusFlags._bitfield & 2 != 0;
            let up = r.OperStatus.0 == 1 && r.MediaConnectState.0 == 1;
            if filter || !up {
                continue;
            }
            let desc = super::from_wide(&r.Description);
            if ["WAN Miniport", "Hyper-V", "Kernel Debug", "Wi-Fi Direct", "Loopback", "Tunnel", "Virtual", "VPN"].iter().any(|x| desc.contains(x)) {
                continue;
            }
            let kind = match r.Type {
                71 => "Wi-Fi",
                6 if desc.contains("Bluetooth") => continue,
                6 => "Ethernet",
                243 | 244 => "Mobile",
                _ => continue,
            };
            let luid = r.InterfaceLuid.Value;
            let pr = st.prev.entry(luid).or_insert((r.InOctets, r.OutOctets));
            let base = *st.base.entry(luid).or_insert((r.InOctets, r.OutOctets));
            let (send, recv) = if dt > 0.0 { (r.OutOctets.saturating_sub(pr.1) as f64 / dt, r.InOctets.saturating_sub(pr.0) as f64 / dt) } else { (0.0, 0.0) };
            *pr = (r.InOctets, r.OutOctets);
            let old = net.adapters.iter().find(|a| a.desc == desc);
            let (mut sh, mut rh) = old.map(|a| (a.send_hist.clone(), a.recv_hist.clone())).unwrap_or_default();
            push(&mut sh, send as f32);
            push(&mut rh, recv as f32);
            let (v4, v6, gw) = st.addrs.get(&luid).cloned().unwrap_or_default();
            out.push(Adapter {
                alias: super::from_wide(&r.Alias),
                desc,
                kind: kind.into(),
                link_bps: r.ReceiveLinkSpeed.max(r.TransmitLinkSpeed),
                ipv4: v4,
                ipv6: v6,
                gateway: gw,
                send,
                recv,
                send_hist: sh,
                recv_hist: rh,
                sent: r.OutOctets.saturating_sub(base.1),
                received: r.InOctets.saturating_sub(base.0),
            });
        }
        FreeMibTable(table as *const _);
    }
    out.sort_by_key(|a| (a.kind != "Ethernet", a.alias.clone()));
    net.gateway = out.iter().find(|a| !a.gateway.is_empty()).map(|a| a.gateway.clone()).unwrap_or_default();
    net.adapters = out;
}

/// LUID -> (IPv4, IPv6, IPv4 gateway)
fn addresses() -> HashMap<u64, (String, String, String)> {
    use windows::Win32::NetworkManagement::IpHelper::*;
    let mut map = HashMap::new();
    unsafe {
        let mut size = 32 * 1024u32;
        let mut buf = vec![0u64; size as usize / 8];
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER | GAA_FLAG_INCLUDE_GATEWAYS;
        let mut st = GetAdaptersAddresses(0, flags, None, Some(buf.as_mut_ptr() as *mut _), &mut size);
        if st == 111 {
            buf.resize(size as usize / 8 + 1, 0);
            st = GetAdaptersAddresses(0, flags, None, Some(buf.as_mut_ptr() as *mut _), &mut size);
        }
        if st != 0 {
            return map;
        }
        let ip = |sa: *const windows::Win32::Networking::WinSock::SOCKADDR, len: i32| -> (u16, String) {
            if sa.is_null() {
                return (0, String::new());
            }
            let fam = (*sa).sa_family.0;
            let b = std::slice::from_raw_parts(sa as *const u8, len as usize);
            if fam == 2 && b.len() >= 8 {
                (2, format!("{}.{}.{}.{}", b[4], b[5], b[6], b[7]))
            } else if fam == 23 && b.len() >= 24 {
                let words: Vec<u16> = (0..8).map(|i| u16::from_be_bytes([b[8 + i * 2], b[9 + i * 2]])).collect();
                (23, fmt_v6(&words))
            } else {
                (0, String::new())
            }
        };
        let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !p.is_null() {
            let a = &*p;
            let (mut v4, mut v6, mut gw) = (String::new(), String::new(), String::new());
            let mut u = a.FirstUnicastAddress;
            while !u.is_null() {
                let (fam, s) = ip((*u).Address.lpSockaddr, (*u).Address.iSockaddrLength);
                if fam == 2 && v4.is_empty() {
                    v4 = s;
                } else if fam == 23 && (v6.is_empty() || v6.starts_with("fe80") && !s.starts_with("fe80")) {
                    v6 = s;
                }
                u = (*u).Next;
            }
            let mut g = a.FirstGatewayAddress;
            while !g.is_null() {
                let (fam, s) = ip((*g).Address.lpSockaddr, (*g).Address.iSockaddrLength);
                if fam == 2 && gw.is_empty() {
                    gw = s;
                }
                g = (*g).Next;
            }
            map.insert(a.Luid.Value, (v4, v6, gw));
            p = a.Next;
        }
    }
    map
}

fn fmt_v6(w: &[u16]) -> String {
    let (mut best, mut best_len, mut i) = (usize::MAX, 0, 0);
    while i < 8 {
        if w[i] == 0 {
            let s = i;
            while i < 8 && w[i] == 0 {
                i += 1;
            }
            if i - s > best_len && i - s >= 2 {
                best = s;
                best_len = i - s;
            }
        } else {
            i += 1;
        }
    }
    let part = |r: &[u16]| r.iter().map(|x| format!("{x:x}")).collect::<Vec<_>>().join(":");
    if best == usize::MAX {
        part(w)
    } else {
        format!("{}::{}", part(&w[..best]), part(&w[best + best_len..]))
    }
}

/// Which apps have sockets open: established and listening TCP (v4 + v6) and UDP, by process.
fn connections(names: &mut HashMap<u32, String>) -> Vec<AppConn> {
    use windows::Win32::NetworkManagement::IpHelper::*;
    use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
    let mut by: HashMap<u32, AppConn> = HashMap::new();
    let get = |af: u32, tcp: bool| -> Vec<u8> {
        let mut size = 0u32;
        unsafe {
            let call = |buf: Option<*mut core::ffi::c_void>, size: &mut u32| {
                if tcp {
                    GetExtendedTcpTable(buf, size, false, af, TCP_TABLE_OWNER_PID_ALL, 0)
                } else {
                    GetExtendedUdpTable(buf, size, false, af, UDP_TABLE_OWNER_PID, 0)
                }
            };
            let _ = call(None, &mut size);
            let mut buf = vec![0u8; size as usize + 4096];
            size = buf.len() as u32;
            if call(Some(buf.as_mut_ptr() as *mut _), &mut size) != 0 {
                return Vec::new();
            }
            buf
        }
    };
    let u32_at = |b: &[u8], o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0);
    fn entry(by: &mut HashMap<u32, AppConn>, pid: u32) -> &mut AppConn {
        by.entry(pid).or_insert_with(|| AppConn { pid, ..Default::default() })
    }
    // MIB_TCPROW_OWNER_PID: state, local addr, local port, remote addr, remote port, pid (6 x u32)
    let t4 = get(AF_INET.0 as u32, true);
    for i in 0..u32_at(&t4, 0) as usize {
        let o = 4 + i * 24;
        let (state, raddr, pid) = (u32_at(&t4, o), u32_at(&t4, o + 12), u32_at(&t4, o + 20));
        let e = entry(&mut by, pid);
        if state == 5 {
            e.established += 1;
            let b = raddr.to_le_bytes();
            if b[0] != 127 {
                let s = format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3]);
                if !e.remotes.contains(&s) {
                    e.remotes.push(s);
                }
            }
        } else if state == 2 {
            e.listening += 1;
        }
    }
    // MIB_TCP6ROW_OWNER_PID: local addr[16], scope, port, remote addr[16], scope, port, state, pid (56 bytes)
    let t6 = get(AF_INET6.0 as u32, true);
    for i in 0..u32_at(&t6, 0) as usize {
        let o = 4 + i * 56;
        let (state, pid) = (u32_at(&t6, o + 48), u32_at(&t6, o + 52));
        let e = entry(&mut by, pid);
        if state == 5 {
            e.established += 1;
        } else if state == 2 {
            e.listening += 1;
        }
    }
    for af in [AF_INET.0 as u32, AF_INET6.0 as u32] {
        let u = get(af, false);
        let row = if af == AF_INET.0 as u32 { 12 } else { 28 };
        for i in 0..u32_at(&u, 0) as usize {
            let pid = u32_at(&u, 4 + i * row + row - 4);
            entry(&mut by, pid).udp += 1;
        }
    }
    // names from a process snapshot: no handle is ever opened to another process
    if by.keys().any(|pid| !names.contains_key(pid)) {
        *names = super::clipwatch::process_names();
    }
    // one row per app name (Chrome and friends run many processes)
    let mut merged: HashMap<String, AppConn> = HashMap::new();
    for a in by.into_values().filter(|a| a.pid != 0) {
        let name = names.get(&a.pid).cloned().unwrap_or_else(|| format!("PID {}", a.pid));
        let m = merged.entry(name.clone()).or_insert_with(|| AppConn { name, pid: a.pid, ..Default::default() });
        m.established += a.established;
        m.listening += a.listening;
        m.udp += a.udp;
        for r in a.remotes {
            if !m.remotes.contains(&r) {
                m.remotes.push(r);
            }
        }
    }
    let mut out: Vec<AppConn> = merged.into_values().collect();
    out.sort_by(|a, b| (b.established, b.listening + b.udp).cmp(&(a.established, a.listening + a.udp)).then(a.name.cmp(&b.name)));
    out
}

// ---------------------------------------------------------------- ping

fn pinger() {
    use windows::Win32::NetworkManagement::IpHelper::*;
    let Ok(h) = (unsafe { IcmpCreateFile() }) else { return };
    let ping = |ip: &str| -> Option<f32> {
        let o: Vec<u8> = ip.split('.').filter_map(|x| x.parse().ok()).collect();
        if o.len() != 4 {
            return None;
        }
        let dest = u32::from_le_bytes([o[0], o[1], o[2], o[3]]);
        let data = *b"KainzTools ping!";
        let mut reply = [0u8; 256];
        unsafe {
            let n = IcmpSendEcho(h, dest, data.as_ptr() as *const _, data.len() as u16, None, reply.as_mut_ptr() as *mut _, reply.len() as u32, 1000);
            let r = &*(reply.as_ptr() as *const ICMP_ECHO_REPLY);
            (n > 0 && r.Status == 0).then_some(r.RoundTripTime as f32)
        }
    };
    loop {
        let t0 = Instant::now();
        if wanted(&WANT_NET) {
            let gw = NET.lock().unwrap().as_ref().map(|n| n.gateway.clone()).unwrap_or_default();
            let g = if gw.is_empty() { None } else { ping(&gw) };
            let w = ping(PING_HOST);
            if let Some(n) = NET.lock().unwrap().as_mut() {
                n.ping_gw = g;
                n.ping_web = w;
                push(&mut n.gw_hist, g.unwrap_or(f32::NAN));
                push(&mut n.web_hist, w.unwrap_or(f32::NAN));
                n.pings += 1;
                n.lost += w.is_none() as u32;
            }
        }
        std::thread::sleep(Duration::from_millis(1000).saturating_sub(t0.elapsed()));
    }
}

// ---------------------------------------------------------------- NVML (read-only subset of KainzProcesses' nvml.rs)

mod nvml {
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use windows::core::{PCSTR, PCWSTR};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

    type Dev = *mut c_void;
    type R = i32;

    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        total: u64,
        free: u64,
        used: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Util {
        gpu: u32,
        memory: u32,
    }

    macro_rules! api {
        ($($name:ident : fn($($a:ty),*);)*) => {
            #[allow(non_snake_case)]
            struct Api { $($name: Option<unsafe extern "C" fn($($a),*) -> R>,)* }
            impl Api {
                #[allow(non_snake_case)]
                unsafe fn load(m: windows::Win32::Foundation::HMODULE) -> Api {
                    Api { $($name: GetProcAddress(m, PCSTR(concat!(stringify!($name), "\0").as_ptr())).map(|f| std::mem::transmute(f)),)* }
                }
            }
        };
    }

    api! {
        nvmlInit_v2: fn();
        nvmlDeviceGetCount_v2: fn(*mut u32);
        nvmlDeviceGetHandleByIndex_v2: fn(u32, *mut Dev);
        nvmlDeviceGetName: fn(Dev, *mut u8, u32);
        nvmlSystemGetDriverVersion: fn(*mut u8, u32);
        nvmlDeviceGetTemperature: fn(Dev, u32, *mut u32);
        nvmlDeviceGetNumFans: fn(Dev, *mut u32);
        nvmlDeviceGetFanSpeed_v2: fn(Dev, u32, *mut u32);
        nvmlDeviceGetPowerUsage: fn(Dev, *mut u32);
        nvmlDeviceGetEnforcedPowerLimit: fn(Dev, *mut u32);
        nvmlDeviceGetClockInfo: fn(Dev, u32, *mut u32);
        nvmlDeviceGetMemoryInfo: fn(Dev, *mut Memory);
        nvmlDeviceGetUtilizationRates: fn(Dev, *mut Util);
    }

    struct Nvml {
        api: Api,
        dev: usize,
        name: String,
        driver: String,
    }
    unsafe impl Send for Nvml {}
    unsafe impl Sync for Nvml {}

    fn nvml() -> Option<&'static Nvml> {
        static N: OnceLock<Option<Nvml>> = OnceLock::new();
        N.get_or_init(|| unsafe {
            let w: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
            let m = LoadLibraryExW(PCWSTR(w.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let api = Api::load(m);
            if api.nvmlInit_v2?() != 0 {
                return None;
            }
            let mut n = 0u32;
            if api.nvmlDeviceGetCount_v2?(&mut n) != 0 || n == 0 {
                return None;
            }
            let mut dev: Dev = std::ptr::null_mut();
            if api.nvmlDeviceGetHandleByIndex_v2?(0, &mut dev) != 0 {
                return None;
            }
            let cstr = |b: &[u8]| String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]).to_string();
            let mut buf = [0u8; 96];
            let name = api.nvmlDeviceGetName.map(|f| f(dev, buf.as_mut_ptr(), 96)).filter(|r| *r == 0).map(|_| cstr(&buf)).unwrap_or_else(|| "NVIDIA GPU".into());
            let mut buf = [0u8; 96];
            let driver = api.nvmlSystemGetDriverVersion.map(|f| f(buf.as_mut_ptr(), 96)).filter(|r| *r == 0).map(|_| cstr(&buf)).unwrap_or_default();
            Some(Nvml { api, dev: dev as usize, name, driver })
        })
        .as_ref()
    }

    pub struct Sensors {
        pub name: String,
        pub driver: String,
        pub temp: f32,
        pub fans: Vec<u32>,
        pub power_w: f32,
        pub power_limit_w: f32,
        pub core_mhz: u32,
        pub mem_mhz: u32,
        pub vram_used: u64,
        pub vram_total: u64,
        pub util: u32,
    }

    macro_rules! get {
        ($n:expr, $f:ident, $($a:expr),*) => {
            $n.api.$f.map_or(false, |f| unsafe { f($n.dev as Dev, $($a),*) } == 0)
        };
    }

    pub fn read() -> Option<Sensors> {
        let n = nvml()?;
        let mut s = Sensors { name: n.name.clone(), driver: n.driver.clone(), temp: 0.0, fans: Vec::new(), power_w: 0.0, power_limit_w: 0.0, core_mhz: 0, mem_mhz: 0, vram_used: 0, vram_total: 0, util: 0 };
        let mut v = 0u32;
        if get!(n, nvmlDeviceGetTemperature, 0, &mut v) {
            s.temp = v as f32;
        }
        let mut fans = 0u32;
        if get!(n, nvmlDeviceGetNumFans, &mut fans) {
            for i in 0..fans.min(4) {
                if get!(n, nvmlDeviceGetFanSpeed_v2, i, &mut v) {
                    s.fans.push(v);
                }
            }
        }
        if get!(n, nvmlDeviceGetPowerUsage, &mut v) {
            s.power_w = v as f32 / 1000.0;
        }
        if get!(n, nvmlDeviceGetEnforcedPowerLimit, &mut v) {
            s.power_limit_w = v as f32 / 1000.0;
        }
        if get!(n, nvmlDeviceGetClockInfo, 0, &mut v) {
            s.core_mhz = v;
        }
        if get!(n, nvmlDeviceGetClockInfo, 2, &mut v) {
            s.mem_mhz = v;
        }
        let mut m = Memory::default();
        if get!(n, nvmlDeviceGetMemoryInfo, &mut m) {
            s.vram_used = m.used;
            s.vram_total = m.total;
        }
        let mut u = Util::default();
        if get!(n, nvmlDeviceGetUtilizationRates, &mut u) {
            s.util = u.gpu;
        }
        Some(s)
    }
}

/// Fake but plausible numbers for screenshot runs (--demo): no PDH, no network.
pub fn demo() -> (Hw, Net) {
    let wave = |n: usize, base: f32, amp: f32, k: f32| -> Series { (0..HIST).map(|i| (base + amp * ((i as f32 * k).sin() * 0.6 + (i as f32 * k * 2.7).cos() * 0.4)).max(0.0)).take(n).collect() };
    let mut hw = Hw {
        ready: true,
        cpu_name: "Intel(R) Core(TM) i9-10940X CPU @ 3.30GHz".into(),
        base_mhz: 3312,
        cores: 14,
        threads: 28,
        cpu: 23.0,
        cpu_hist: wave(HIST, 22.0, 14.0, 0.31),
        per_core: (0..28).map(|i| ((i * 37 % 100) as f32 * 0.6 + 4.0).min(100.0)).collect(),
        mhz: 4290.0,
        mem_used: 21_400_000_000,
        mem_total: 68_400_000_000,
        mem_hist: wave(HIST, 31.0, 2.0, 0.1),
        commit_used: 30_100_000_000,
        commit_limit: 78_000_000_000,
        os: "Windows 11 Pro 25H2  \u{00B7}  build 26200.7462".into(),
        board: "ASUSTeK COMPUTER INC. PRIME X299-A II".into(),
        bios: "American Megatrends Inc. 0702".into(),
        uptime_s: 3 * 86400 + 4 * 3600 + 22 * 60,
        ..Default::default()
    };
    hw.gpu = Some(Gpu {
        name: "NVIDIA GeForce RTX 2080 Ti".into(),
        driver: "581.57".into(),
        util: 61.0,
        temp: Some(66.0),
        core_mhz: 1860,
        mem_mhz: 7000,
        power_w: 182.0,
        power_limit_w: 260.0,
        fans: vec![48, 48],
        vram_used: 6_900_000_000,
        vram_total: 11_811_160_064,
        util_hist: wave(HIST, 55.0, 25.0, 0.22),
        temp_hist: wave(HIST, 64.0, 3.0, 0.08),
    });
    hw.disks = vec![
        Disk { name: "0 C:".into(), model: "Samsung SSD 970 EVO Plus 1TB".into(), active: 7.0, read: 2_400_000.0, write: 860_000.0, hist: wave(HIST, 6.0, 6.0, 0.5) },
        Disk { name: "1 D:".into(), model: "WDC WD221KFGX".into(), active: 2.0, read: 0.0, write: 120_000.0, hist: wave(HIST, 2.0, 2.0, 0.4) },
    ];
    hw.ram = (0..4).map(|i| Ram { slot: format!("DIMM_{}", ["A1", "B1", "C1", "D1"][i]), size_mb: 16384, mts: 3200, rated: 3200, maker: "G Skill Intl".into(), part: "F4-3200C16-16GTZR".into() }).collect();
    let net = Net {
        ready: true,
        adapters: vec![Adapter {
            alias: "Ethernet".into(),
            desc: "Intel(R) Ethernet Connection I219-V".into(),
            kind: "Ethernet".into(),
            link_bps: 1_000_000_000,
            ipv4: "192.168.1.42".into(),
            ipv6: "fe80::1c2b:9f4e:12a0:7d31".into(),
            gateway: "192.168.1.1".into(),
            send: 41_000.0,
            recv: 2_310_000.0,
            send_hist: wave(HIST, 40_000.0, 30_000.0, 0.4),
            recv_hist: wave(HIST, 1_600_000.0, 1_500_000.0, 0.27),
            sent: 84_000_000,
            received: 1_920_000_000,
        }],
        gateway: "192.168.1.1".into(),
        ping_gw: Some(1.0),
        ping_web: Some(14.0),
        gw_hist: wave(HIST, 1.0, 0.6, 0.9),
        web_hist: (0..HIST).map(|i| if i == 41 { f32::NAN } else { 14.0 + ((i as f32 * 0.7).sin() * 3.0) + if i % 17 == 3 { 22.0 } else { 0.0 } }).collect(),
        pings: 812,
        lost: 1,
        apps: [("chrome", 38, 0, 12), ("Discord", 9, 1, 4), ("steam", 6, 2, 3), ("svchost", 4, 19, 31), ("Spotify", 3, 1, 2), ("Code", 2, 0, 1), ("System", 0, 9, 6)]
            .iter()
            .enumerate()
            .map(|(i, (n, e, l, u))| AppConn { name: n.to_string(), pid: 1000 + i as u32 * 340, established: *e, listening: *l, udp: *u, remotes: if *e > 0 { vec!["142.250.74.110".into(), "162.159.135.232".into()] } else { vec![] } })
            .collect(),
    };
    (hw, net)
}

#[cfg(test)]
mod tests {
    /// Live: one hardware + network sample. `cargo test --release -- --ignored monitor --nocapture`
    #[test]
    #[ignore]
    fn monitor_live() {
        let _ = super::hw();
        let _ = super::net();
        std::thread::sleep(std::time::Duration::from_millis(3500));
        let h = super::hw();
        let n = super::net();
        println!("cpu {} ({}c/{}t) {:.0}% {:.0} MHz, cores {}", h.cpu_name, h.cores, h.threads, h.cpu, h.mhz, h.per_core.len());
        println!("mem {}/{} MB, os {}, board {}, bios {}", h.mem_used >> 20, h.mem_total >> 20, h.os, h.board, h.bios);
        for r in &h.ram {
            println!("ram {} {} MB {} MT/s (rated {}) '{}' '{}'", r.slot, r.size_mb, r.mts, r.rated, r.maker, r.part);
        }
        if let Some(g) = &h.gpu {
            println!("gpu {} {:.0}% {:?}C {} MHz {:.0}/{:.0} W vram {}/{} MB fans {:?}", g.name, g.util, g.temp, g.core_mhz, g.power_w, g.power_limit_w, g.vram_used >> 20, g.vram_total >> 20, g.fans);
        }
        for d in &h.disks {
            println!("disk {} '{}' {:.0}% r {:.0} w {:.0}", d.name, d.model, d.active, d.read, d.write);
        }
        for a in &n.adapters {
            println!("net {} {} {} link {} v4 {} gw {} down {:.0} up {:.0}", a.alias, a.kind, a.desc, a.link_bps, a.ipv4, a.gateway, a.recv, a.send);
        }
        println!("ping gw {:?} web {:?}; {} apps with sockets", n.ping_gw, n.ping_web, n.apps.len());
        for a in n.apps.iter().take(6) {
            println!("  {} est {} listen {} udp {}", a.name, a.established, a.listening, a.udp);
        }
        assert!(h.ready && h.mem_total > 0);
    }
}
