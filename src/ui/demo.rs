//! --demo: sample content for screenshots (never saved).
use super::weather;

use crate::app::App;
use crate::ui::{graph, timer};

pub fn seed(app: &mut App) {
    let now = crate::sys::now_ms();
    app.s.color.hsv = [212.0, 0.68, 0.98];
    app.find.query = "notepad".into();
    super::apps::demo(app, 0);
    super::auth::demo(app, 0);
    app.input.demo();
    super::calendar::demo(app);
    super::fitness::seed_demo(app);
    super::calories::seed_demo(app);
    super::profile::demo(app);
    super::speed::demo(app, 0);
    super::clipboard::demo(&mut app.clip);
    app.s.color.pal_scheme = 2;
    app.s.color.pal_seed = 0;
    app.s.color.pal_lock = vec![false, false, false, true, false];
    app.s.color.fg = [0xFF, 0x5A, 0x36];
    app.s.color.bg = [0xFF, 0xFF, 0xFF];
    app.s.color.history = vec![[0xFF, 0x5A, 0x36], [0x4C, 0xC2, 0xFF], [0x6C, 0xCB, 0x5F], [0xF2, 0xA3, 0x3A], [0x9C, 0x7B, 0xF2], [0x1E, 0x1E, 0x2E], [0xE8, 0x6A, 0xC5], [0xFF, 0xD8, 0x66], [0x2B, 0x2B, 0x2B], [0x3F, 0xB8, 0xD8], [0xFF, 0xFF, 0xFF], [0x7C, 0xB9, 0x19]];
    app.s.timers.clear();
    timer::add(app, "Pizza", 15 * 60_000, true);
    if let Some(t) = app.s.timers.first_mut() {
        t.end_ms = Some(now + 4 * 60_000 + 12_000);
    }
    timer::add(app, "Focus", 25 * 60_000, false);
    if let Some(t) = app.s.timers.first_mut() {
        t.left_ms = 17 * 60_000 + 40_000;
    }
    timer::add(app, "Tea", 3 * 60_000, true);
    if let Some(t) = app.s.timers.first_mut() {
        t.end_ms = Some(now + 51_000);
    }
    app.s.watch = crate::ui::stopwatch::Watch { start_ms: Some(now - 83_450), acc_ms: 0, laps: vec![19_870, 40_120, 61_030] };
    app.s.calc.history = vec![("1920\u{00D7}1080".into(), "2,073,600".into()), ("sqrt(2)".into(), "1.41421356237".into()), ("0.1+0.2".into(), "0.3".into()), ("2^32".into(), "4,294,967,296".into())];
    app.s.calc.ans = 2_073_600.0;
    app.calc.expr = "144*16/9".into();
    app.s.graph.funcs = vec![graph::Func { text: "sin(x)".into(), color: 0, visible: true }, graph::Func { text: "x^2/4 - 1".into(), color: 1, visible: true }, graph::Func { text: "e^(-x^2)".into(), color: 2, visible: true }];
    app.s.graph.view = [0.5, 0.0, 70.0];
    app.s.convert.cat = 0;
    app.s.convert.value = "180".into();
    app.s.convert.from[0] = 1;
    app.s.convert.to[0] = 5;
    app.toolbox.text = "Pick any pixel on screen".into();
    app.toolbox.ts_in = "1797791400".into();
    app.toolbox.b64_in = "KainzTools".into();
    app.s.toolbox.qr_text = "https://example.com/kainztools".into();
    app.s.toolbox.rand_list = "pizza, sushi, tacos, ramen".into();
    app.toolbox.rand_out = "sushi".into();
    let mut tokyo = demo_forecast();
    tokyo.current.temp = 6.4;
    tokyo.current.code = 0;
    tokyo.current.is_day = false;
    let mut london = demo_forecast();
    london.current.temp = 8.9;
    london.current.code = 61;
    app.s.weather.places = vec![
        weather::Place { name: "Cupertino".into(), region: "California, United States".into(), lat: 37.323, lon: -122.032, here: true, tz: "America/Los_Angeles".into(), fc: Some(demo_forecast()) },
        weather::Place { name: "Tokyo".into(), region: "Japan".into(), lat: 35.6762, lon: 139.6503, here: false, tz: "Asia/Tokyo".into(), fc: Some(tokyo) },
        weather::Place { name: "London".into(), region: "England, United Kingdom".into(), lat: 51.5072, lon: -0.1276, here: false, tz: "Europe/London".into(), fc: Some(london) },
    ];
    app.s.clock.cities = [3usize, 1, 0, 6, 4, 2].iter().map(|k| super::clock::quick_place(*k)).collect();
    app.s.clock.h12 = Some(std::env::var("KT_H12").is_ok_and(|v| v == "1"));
    app.s.weather.fahrenheit = Some(false);
}

/// A fixed spring day: partly cloudy, rain moving in on Saturday.
fn demo_forecast() -> weather::Forecast {
    use weather::{Current, Day, Forecast, Hour};
    let temps = [17.2, 18.3, 20.6, 22.8, 23.9, 25.0, 25.6, 25.0, 23.9, 22.2, 20.0, 18.3, 16.7, 15.6, 14.4, 13.9, 13.3, 12.8, 12.2, 11.7, 11.7, 12.2, 13.3, 15.0, 16.7];
    let codes = [2, 1, 0, 0, 0, 0, 1, 1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 1, 1, 2, 2, 3, 3];
    let hourly = (0..25)
        .map(|i| {
            let h = (9 + i) % 24;
            Hour { time: format!("2026-04-{:02}T{h:02}:00", 14 + (9 + i) / 24), temp: temps[i], code: codes[i], pop: if i > 21 { 30.0 } else { 0.0 }, is_day: (7..19).contains(&h) }
        })
        .collect();
    let days = [(2, 25.6, 11.7, 0.0, 6.0), (1, 26.7, 12.2, 0.0, 7.0), (0, 27.8, 12.2, 0.0, 7.0), (3, 23.3, 13.3, 10.0, 5.0), (63, 17.8, 11.1, 80.0, 2.0), (80, 16.1, 10.0, 60.0, 3.0), (2, 20.0, 9.4, 10.0, 6.0), (0, 22.8, 10.6, 0.0, 7.0), (1, 24.4, 11.7, 0.0, 7.0), (2, 21.7, 12.2, 20.0, 6.0)];
    let daily = days
        .iter()
        .enumerate()
        .map(|(i, &(code, max, min, pop, uv))| Day {
            date: format!("2026-04-{:02}", 14 + i),
            code,
            max,
            min,
            sunrise: format!("2026-04-{:02}T06:{:02}", 14 + i, 32 - i),
            sunset: format!("2026-04-{:02}T19:{:02}", 14 + i, 41 + i),
            uv,
            pop,
            precip: if pop > 50.0 { 6.4 } else { 0.0 },
        })
        .collect();
    Forecast {
        tz: "America/Los_Angeles".into(),
        fetched_ms: crate::sys::now_ms() - 4 * 60_000,
        current: Current { time: "2026-04-14T09:41".into(), temp: 17.2, feels: 16.4, humidity: 64.0, dew: 10.2, is_day: true, code: 2, pressure: 1016.0, wind: 14.0, wind_dir: 300.0, gusts: 24.0, visibility: 24_000.0 },
        hourly,
        daily,
    }
}
