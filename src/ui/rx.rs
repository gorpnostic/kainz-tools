//! Regex helper (in the Toolbox): build a pattern from plain-English pieces, read what any pattern means line by
//! line, test it on your own text with the matches highlighted, try a replacement, start from ready-made patterns,
//! and copy it for JavaScript, Python, C# or Rust. Uses Rust's regex engine (no lookarounds or backreferences).

use super::cards::{self, panel};
use super::widgets::{self as w, MenuItem};
use crate::app::{App, Page};
use crate::theme::{font, icon, semi, Palette};
use egui::{self, pos2, vec2, Align2, Color32, FontId, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use regex_syntax::ast::{self, Ast};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub pattern: String,
    pub text: String,
    pub replace: String,
    pub icase: bool,
    pub multi: bool,
    pub dotall: bool,
}

impl Default for Saved {
    fn default() -> Self {
        let p = &PRESETS[0];
        Saved { pattern: p.1.into(), text: p.2.into(), replace: String::new(), icase: false, multi: false, dotall: false }
    }
}

#[derive(Default)]
pub struct State {
    /// text typed into "Add text"
    piece: String,
    count: f32,
    cache: Option<(u64, Result<Run, String>)>,
}

/// One compile + search over the test text.
#[derive(Clone, Debug)]
struct Run {
    /// byte ranges of whole matches, then their groups
    hits: Vec<(usize, usize, Vec<Option<(usize, usize)>>)>,
    names: Vec<Option<String>>,
    more: bool,
    replaced: Option<String>,
}

/// (name, pattern, sample text, replacement)
pub const PRESETS: [(&str, &str, &str, &str); 16] = [
    ("Email address", r"[\w.+-]+@[\w-]+\.[\w.-]+", "Write to kai@example.com or support@my-site.co.uk, not to @someone.", ""),
    ("Web link", r"https?://[^\s]+", "Docs at https://example.com/guide and http://test.org/a?b=1 (not ftp://x)", ""),
    ("Phone number (US)", r"\(?\d{3}\)?[\s.-]?\d{3}[\s.-]?\d{4}", "Call (555) 123-4567 or 555.987.6543, fax 5551112222", ""),
    ("Date 2026-12-23", r"(\d{4})-(\d{2})-(\d{2})", "Due 2026-12-23, moved from 2026-11-30", "$3/$2/$1"),
    ("Date 12/23/2026", r"\d{1,2}/\d{1,2}/\d{4}", "Born 4/7/1999, joined 12/23/2026", ""),
    ("Time 10:32 or 6pm", r"\b\d{1,2}(:\d{2})?\s?([ap]m)?\b", "Meet at 10:32, lunch 12:30pm, gym 6pm", ""),
    ("Number", r"-?\d+(\.\d+)?", "Temps: 21.5, -3 and 100 degrees", ""),
    ("Price", r"\$\d+(\.\d{2})?", "Was $49.99, now $35 (save $14.99)", ""),
    ("IP address", r"\b(\d{1,3}\.){3}\d{1,3}\b", "Router 192.168.1.1, DNS 1.1.1.1, version 1.2.3", ""),
    ("Hex color", r"#([0-9a-fA-F]{6}|[0-9a-fA-F]{3})\b", "Accent #4CC2FF, text #FFF, not #12345", ""),
    ("Hashtag", r"#\w+", "Loving the new build #rust #egui #kainztools", ""),
    ("Text in quotes", r#""([^"]*)""#, r#"She said "hi" and then "see you later"."#, "'$1'"),
    ("Words with a capital", r"\b[A-Z][a-z]+\b", "Kainz met Alex in Paris on Monday", ""),
    ("Picture file names", r"(?i)\b[\w-]+\.(png|jpe?g|gif|webp)\b", "cat.png, notes.txt, Holiday-2.JPG, logo.svg", ""),
    ("Extra spaces", r" {2,}", "Too   many    spaces  here", " "),
    ("Start of every line", r"(?m)^", "first\nsecond\nthird", "> "),
];

/// Pieces you can add: (label, regex, tip)
const PIECES: [(&str, &str, &str); 10] = [
    ("Digit", r"\d", "0-9"),
    ("Letter", "[a-zA-Z]", "a-z or A-Z"),
    ("Letter or digit", "[a-zA-Z0-9]", "a-z, A-Z or 0-9"),
    ("Word character", r"\w", "letters, digits and _"),
    ("Space", r"\s", "space, tab or new line"),
    ("Any character", ".", "anything but a new line"),
    ("Start of line", "^", "only matches at the start (of the text, or of each line with Multiline)"),
    ("End of line", "$", "only matches at the end"),
    ("Word edge", r"\b", "between a word character and a non-word one"),
    ("Or", "|", "either what's before or what's after"),
];

/// How many: (label, suffix, tip)
const COUNTS: [(&str, &str, &str); 3] = [("Maybe", "?", "0 or 1 time"), ("1 or more", "+", "as many as there are"), ("0 or more", "*", "any number, even none")];

fn key(s: &Saved) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (&s.pattern, &s.text, &s.replace, s.icase, s.multi, s.dotall).hash(&mut h);
    h.finish()
}

fn build(s: &Saved) -> Result<::regex::Regex, String> {
    ::regex::RegexBuilder::new(&s.pattern)
        .case_insensitive(s.icase)
        .multi_line(s.multi)
        .dot_matches_new_line(s.dotall)
        .size_limit(1 << 22)
        .build()
        .map_err(|e| match e {
            ::regex::Error::Syntax(m) => friendly_error(&s.pattern, &m),
            ::regex::Error::CompiledTooBig(_) => "That pattern is too big".into(),
            e => e.to_string(),
        })
}

/// The engine's error, shortened, with a hint for things other regex flavours allow.
fn friendly_error(pat: &str, msg: &str) -> String {
    if pat.contains("(?=") || pat.contains("(?!") || pat.contains("(?<=") || pat.contains("(?<!") {
        return "Lookarounds like (?= ) aren't supported here (Rust's engine). Match the text and use a group instead".into();
    }
    if pat.contains(r"\1") || pat.contains(r"\2") {
        return r"Backreferences like \1 aren't supported here (Rust's engine)".into();
    }
    let last = msg.lines().filter(|l| l.starts_with("error:")).last().unwrap_or(msg.lines().last().unwrap_or(msg));
    let t = last.trim_start_matches("error:").trim();
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn run(s: &Saved) -> Result<Run, String> {
    let re = build(s)?;
    let names = re.capture_names().skip(1).map(|n| n.map(String::from)).collect();
    let mut hits = Vec::new();
    let mut more = false;
    for c in re.captures_iter(&s.text) {
        if hits.len() >= 500 {
            more = true;
            break;
        }
        let m = c.get(0).unwrap();
        let groups = (1..c.len()).map(|i| c.get(i).map(|g| (g.start(), g.end()))).collect();
        hits.push((m.start(), m.end(), groups));
    }
    let replaced = (!s.replace.is_empty()).then(|| re.replace_all(&s.text, s.replace.as_str()).into_owned());
    Ok(Run { hits, names, more, replaced })
}

// ---------------------------------------------------------------- explain

/// One line of "what it means": nesting depth, the bit of the pattern, the words.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub depth: usize,
    pub token: String,
    pub text: String,
    pub kind: u8,
}

const K_TEXT: u8 = 0;
const K_CLASS: u8 = 1;
const K_COUNT: u8 = 2;
const K_GROUP: u8 = 3;
const K_ANCHOR: u8 = 4;

pub fn explain(pat: &str) -> Result<Vec<Line>, String> {
    let a = ast::parse::Parser::new().parse(pat).map_err(|e| friendly_error(pat, &e.to_string()))?;
    let mut out = Vec::new();
    walk(pat, &a, 0, &mut out);
    Ok(out)
}

fn src(pat: &str, sp: &ast::Span) -> String {
    pat.get(sp.start.offset..sp.end.offset).unwrap_or("").to_string()
}

fn char_name(c: char) -> String {
    match c {
        ' ' => "a space".into(),
        '\t' => "a tab".into(),
        '\n' => "a new line".into(),
        '\r' => "a carriage return".into(),
        '.' => "a dot".into(),
        _ => format!("\u{201C}{c}\u{201D}"),
    }
}

/// (singular, plural) words for something that can be counted, or None for things that need their own lines.
fn noun(pat: &str, a: &Ast) -> Option<(String, String)> {
    Some(match a {
        Ast::Literal(l) => {
            let n = char_name(l.c);
            (n.clone(), format!("{n} characters"))
        }
        Ast::Dot(_) => ("any character".into(), "characters of any kind".into()),
        Ast::ClassPerl(c) => {
            let (s, p) = match c.kind {
                ast::ClassPerlKind::Digit => ("a digit", "digits"),
                ast::ClassPerlKind::Space => ("a space (or tab, new line)", "spaces (or tabs, new lines)"),
                ast::ClassPerlKind::Word => ("a word character (letter, digit or _)", "word characters (letters, digits, _)"),
            };
            if c.negated {
                (format!("anything but {}", s.trim_start_matches("a ")), format!("characters that aren't {p}"))
            } else {
                (s.into(), p.into())
            }
        }
        Ast::ClassUnicode(c) => {
            let name = match &c.kind {
                ast::ClassUnicodeKind::OneLetter('L') => "letter (any language)".to_string(),
                ast::ClassUnicodeKind::OneLetter('N') => "number (any script)".to_string(),
                ast::ClassUnicodeKind::OneLetter(l) => format!("character of Unicode class {l}"),
                ast::ClassUnicodeKind::Named(n) => format!("{n} character"),
                ast::ClassUnicodeKind::NamedValue { name, value, .. } => format!("{name}={value} character"),
            };
            if c.negated { (format!("anything but a {name}"), format!("non-{name}s")) } else { (format!("a {name}"), format!("{name}s")) }
        }
        Ast::ClassBracketed(b) => {
            let set = set_words(pat, &b.kind);
            if b.negated {
                (format!("any character except {set}"), format!("characters other than {set}"))
            } else {
                (format!("one of {set}"), format!("characters from {set}"))
            }
        }
        _ => return None,
    })
}

fn set_words(pat: &str, s: &ast::ClassSet) -> String {
    match s {
        ast::ClassSet::Item(it) => item_words(pat, it),
        ast::ClassSet::BinaryOp(op) => format!("{} {} {}", set_words(pat, &op.lhs), match op.kind {
            ast::ClassSetBinaryOpKind::Intersection => "and also",
            ast::ClassSetBinaryOpKind::Difference => "minus",
            ast::ClassSetBinaryOpKind::SymmetricDifference => "or (not both)",
        }, set_words(pat, &op.rhs)),
    }
}

fn item_words(pat: &str, it: &ast::ClassSetItem) -> String {
    use ast::ClassSetItem as I;
    match it {
        I::Empty(_) => "nothing".into(),
        I::Literal(l) => char_name(l.c),
        I::Range(r) => match (r.start.c, r.end.c) {
            ('a', 'z') => "a-z".into(),
            ('A', 'Z') => "A-Z".into(),
            ('0', '9') => "0-9".into(),
            (a, b) => format!("{a}-{b}"),
        },
        I::Ascii(a) => format!("[:{}:]", src(pat, &a.span).trim_matches(|c| c == '[' || c == ']' || c == ':')),
        I::Unicode(_) | I::Perl(_) => {
            let a = match it {
                I::Perl(p) => Ast::ClassPerl(Box::new(p.clone())),
                I::Unicode(u) => Ast::ClassUnicode(Box::new(u.clone())),
                _ => unreachable!(),
            };
            noun(pat, &a).map(|n| n.1).unwrap_or_default()
        }
        I::Bracketed(b) => format!("({})", set_words(pat, &b.kind)),
        I::Union(u) => {
            let parts: Vec<String> = u.items.iter().map(|i| item_words(pat, i)).collect();
            match parts.len() {
                0 => "nothing".into(),
                1 => parts[0].clone(),
                n => format!("{} or {}", parts[..n - 1].join(", "), parts[n - 1]),
            }
        }
    }
}

fn how_many(r: &ast::Repetition) -> (String, String) {
    let lazy = if r.greedy { "" } else { " (as few as it can)" };
    let n = match &r.op.kind {
        ast::RepetitionKind::ZeroOrOne => "maybe".to_string(),
        ast::RepetitionKind::ZeroOrMore => "0 or more".to_string(),
        ast::RepetitionKind::OneOrMore => "1 or more".to_string(),
        ast::RepetitionKind::Range(ast::RepetitionRange::Exactly(n)) => format!("exactly {n}"),
        ast::RepetitionKind::Range(ast::RepetitionRange::AtLeast(n)) => format!("{n} or more"),
        ast::RepetitionKind::Range(ast::RepetitionRange::Bounded(a, b)) => format!("{a} to {b}"),
    };
    (n, lazy.to_string())
}

fn walk(pat: &str, a: &Ast, d: usize, out: &mut Vec<Line>) {
    let line = |out: &mut Vec<Line>, token: String, text: String, kind: u8| out.push(Line { depth: d, token, text, kind });
    match a {
        Ast::Empty(_) => {}
        Ast::Flags(f) => {
            let t = src(pat, &f.span);
            let mut on = Vec::new();
            for it in &f.flags.items {
                if let ast::FlagsItemKind::Flag(fl) = &it.kind {
                    on.push(match fl {
                        ast::Flag::CaseInsensitive => "ignore upper/lower case",
                        ast::Flag::MultiLine => "^ and $ match at every line",
                        ast::Flag::DotMatchesNewLine => ". also matches new lines",
                        ast::Flag::SwapGreed => "counts take as few as they can",
                        ast::Flag::Unicode => "Unicode",
                        ast::Flag::CRLF => "Windows line ends",
                        ast::Flag::IgnoreWhitespace => "spaces in the pattern are ignored",
                    });
                }
            }
            line(out, t, format!("Setting: {}", on.join(", ")), K_ANCHOR);
        }
        Ast::Literal(_) | Ast::Dot(_) | Ast::ClassPerl(_) | Ast::ClassUnicode(_) | Ast::ClassBracketed(_) => {
            let (s, _) = noun(pat, a).unwrap_or_default();
            let kind = if matches!(a, Ast::Literal(_)) { K_TEXT } else { K_CLASS };
            line(out, src(pat, &a.span()), cap(&s), kind);
        }
        Ast::Assertion(x) => {
            let t = match x.kind {
                ast::AssertionKind::StartLine => "Start of the line",
                ast::AssertionKind::EndLine => "End of the line",
                ast::AssertionKind::StartText => "Start of the whole text",
                ast::AssertionKind::EndText => "End of the whole text",
                ast::AssertionKind::WordBoundary => "Edge of a word",
                ast::AssertionKind::NotWordBoundary => "Not at the edge of a word",
                ast::AssertionKind::WordBoundaryStart | ast::AssertionKind::WordBoundaryStartAngle | ast::AssertionKind::WordBoundaryStartHalf => "Start of a word",
                ast::AssertionKind::WordBoundaryEnd | ast::AssertionKind::WordBoundaryEndAngle | ast::AssertionKind::WordBoundaryEndHalf => "End of a word",
            };
            line(out, src(pat, &x.span), t.into(), K_ANCHOR);
        }
        Ast::Repetition(r) => {
            let (n, lazy) = how_many(r);
            match noun(pat, &r.ast) {
                Some((s, p)) => {
                    let one = matches!(r.op.kind, ast::RepetitionKind::ZeroOrOne | ast::RepetitionKind::Range(ast::RepetitionRange::Exactly(1)));
                    let t = if n == "maybe" { format!("Maybe {s}") } else if one { format!("{} {s}", cap(&n)) } else { format!("{} {p}", cap(&n)) };
                    line(out, src(pat, &r.span), format!("{t}{lazy}"), K_COUNT);
                }
                None => {
                    let t = if n == "maybe" { "Maybe (optional):".to_string() } else { format!("{} times:", cap(&n)) };
                    line(out, src(pat, &r.op.span), format!("{t}{lazy}"), K_COUNT);
                    walk(pat, &r.ast, d + 1, out);
                }
            }
        }
        Ast::Group(g) => {
            let head = match &g.kind {
                ast::GroupKind::CaptureIndex(i) => format!("Group {i} (remembered, use ${i} in Replace):"),
                ast::GroupKind::CaptureName { name, .. } => format!("Group \u{201C}{}\u{201D} (use ${{{}}} in Replace):", name.name, name.name),
                ast::GroupKind::NonCapturing(_) => "Together:".to_string(),
            };
            let whole = src(pat, &g.span);
            let open = match &g.kind {
                ast::GroupKind::CaptureIndex(_) => "(".to_string(),
                ast::GroupKind::CaptureName { .. } => whole.find('>').map_or("(".to_string(), |i| whole[..=i].to_string()),
                ast::GroupKind::NonCapturing(_) => whole.find(':').map_or("(".to_string(), |i| whole[..=i].to_string()),
            };
            line(out, open, head, K_GROUP);
            walk(pat, &g.ast, d + 1, out);
        }
        Ast::Alternation(alt) => {
            for (i, b) in alt.asts.iter().enumerate() {
                out.push(Line { depth: d, token: if i == 0 { String::new() } else { "|".into() }, text: if i == 0 { "Either:".into() } else { "Or:".into() }, kind: K_GROUP });
                walk(pat, b, d + 1, out);
            }
        }
        Ast::Concat(c) => {
            // runs of plain characters read as one piece of text
            let mut run = String::new();
            let mut run_src = String::new();
            let flush = |out: &mut Vec<Line>, run: &mut String, run_src: &mut String| {
                if run.chars().count() > 1 {
                    out.push(Line { depth: d, token: std::mem::take(run_src), text: format!("The text \u{201C}{}\u{201D}", std::mem::take(run)), kind: K_TEXT });
                } else if !run.is_empty() {
                    let ch = run.chars().next().unwrap();
                    out.push(Line { depth: d, token: std::mem::take(run_src), text: cap(&char_name(ch)), kind: K_TEXT });
                    run.clear();
                }
            };
            for x in &c.asts {
                if let Ast::Literal(l) = x {
                    run.push(l.c);
                    run_src.push_str(&src(pat, &l.span));
                } else {
                    flush(out, &mut run, &mut run_src);
                    walk(pat, x, d, out);
                }
            }
            flush(out, &mut run, &mut run_src);
        }
    }
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Escape text so it matches literally.
pub fn escape(s: &str) -> String {
    ::regex::escape(s)
}

/// The pattern written for another language.
pub fn copy_as(s: &Saved, lang: usize) -> String {
    let p = &s.pattern;
    match lang {
        1 => {
            let mut f = String::from("g");
            if s.icase {
                f.push('i');
            }
            if s.multi {
                f.push('m');
            }
            if s.dotall {
                f.push('s');
            }
            format!("/{}/{f}", p.replace('/', "\\/"))
        }
        2 => {
            let mut fl = Vec::new();
            if s.icase {
                fl.push("re.I");
            }
            if s.multi {
                fl.push("re.M");
            }
            if s.dotall {
                fl.push("re.S");
            }
            if fl.is_empty() { format!("re.compile(r\"{}\")", p.replace('"', "\\\"")) } else { format!("re.compile(r\"{}\", {})", p.replace('"', "\\\""), fl.join(" | ")) }
        }
        3 => format!("new Regex(@\"{}\"{})", p.replace('"', "\"\""), {
            let mut o = Vec::new();
            if s.icase {
                o.push("RegexOptions.IgnoreCase");
            }
            if s.multi {
                o.push("RegexOptions.Multiline");
            }
            if s.dotall {
                o.push("RegexOptions.Singleline");
            }
            if o.is_empty() { String::new() } else { format!(", {}", o.join(" | ")) }
        }),
        4 => {
            let mut fl = String::new();
            if s.icase {
                fl.push('i');
            }
            if s.multi {
                fl.push('m');
            }
            if s.dotall {
                fl.push('s');
            }
            let body = if fl.is_empty() { p.clone() } else { format!("(?{fl}){p}") };
            let hashes = if body.contains('"') { "#" } else { "" };
            format!("Regex::new(r{hashes}\"{body}\"{hashes})")
        }
        _ => p.clone(),
    }
}

/// Where the last piece of the top level starts (byte offset), for wrapping it in a group.
fn last_piece(pat: &str) -> Option<usize> {
    let a = ast::parse::Parser::new().parse(pat).ok()?;
    let last = match &a {
        Ast::Concat(c) => c.asts.last()?.clone(),
        Ast::Alternation(_) => return Some(0),
        x => x.clone(),
    };
    Some(last.span().start.offset)
}

// ---------------------------------------------------------------- the card

pub const HEIGHT: f32 = 640.0;

pub fn card(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    let hue = Page::Toolbox.hue();
    panel(ui, &p, r);
    cards::badge(ui.painter(), pos2(r.left() + 30.0, r.top() + 30.0), 16.0, "\u{E943}", hue);
    ui.painter().text(pos2(r.left() + 56.0, r.top() + 22.0), Align2::LEFT_CENTER, "Regex helper", semi(14.0), p.text);
    ui.painter().text(pos2(r.left() + 56.0, r.top() + 40.0), Align2::LEFT_CENTER, "Build a pattern from pieces, see what it means, try it on your text", font(12.0), p.text2);

    // picks from the menus
    if let Some(id) = app.take_pick("rxp:") {
        if let Some(pr) = id[4..].parse::<usize>().ok().and_then(|i| PRESETS.get(i)) {
            let s = &mut app.s.rx;
            s.pattern = pr.1.into();
            s.text = pr.2.into();
            s.replace = pr.3.into();
            s.icase = false;
            s.multi = false;
            s.dotall = false;
        }
    }
    if let Some(id) = app.take_pick("rxc:") {
        if let Ok(i) = id[4..].parse::<usize>() {
            let t = copy_as(&app.s.rx, i);
            app.copy(&t);
        }
    }

    let x0 = r.left() + 16.0;
    let wd = r.width() - 32.0;
    let mut y = r.top() + 62.0;

    // presets + copy, top right
    let cb = Rect::from_min_size(pos2(r.right() - 16.0 - 120.0, r.top() + 14.0), vec2(120.0, 32.0));
    if w::combo_box(ui, &p, cb, Id::new("rx-copy"), "Copy as", true).clicked() {
        let items = ["Plain", "JavaScript", "Python", "C#", "Rust"].iter().enumerate().map(|(i, l)| MenuItem::act(w::sid(format!("rxc:{i}")), *l, "")).collect();
        app.open_menu(ui.ctx(), cb.left_bottom() + vec2(0.0, 4.0), items);
    }
    let pb = Rect::from_min_size(pos2(cb.left() - 8.0 - 170.0, cb.top()), vec2(170.0, 32.0));
    if r.width() > 640.0 && w::combo_box(ui, &p, pb, Id::new("rx-pre"), "Ready-made patterns", true).clicked() {
        let items = PRESETS.iter().enumerate().map(|(i, pr)| MenuItem::act(w::sid(format!("rxp:{i}")), pr.0, "")).collect();
        app.open_menu(ui.ctx(), pb.left_bottom() + vec2(0.0, 4.0), items);
    }

    // ---- the pattern + flags
    let flags_w = 3.0 * 44.0 + 2.0 * 6.0;
    let pr = Rect::from_min_size(pos2(x0, y), vec2(wd - flags_w - 10.0, 40.0));
    mono_box(ui, &p, pr, Id::new("rx-pat"), &mut app.s.rx.pattern, "Type a pattern, or add pieces below", 16.0);
    let flags: [(&str, &str, bool); 3] = [("Aa", "Ignore upper/lower case", app.s.rx.icase), ("^$", "Multiline: ^ and $ match at every line", app.s.rx.multi), (".\u{21B5}", "Dot matches new lines too", app.s.rx.dotall)];
    for (i, (l, tip, on)) in flags.iter().enumerate() {
        let fr = Rect::from_min_size(pos2(pr.right() + 10.0 + i as f32 * 50.0, y), vec2(44.0, 40.0));
        let resp = ui.interact(fr, Id::new(("rx-flag", i)), Sense::click());
        ui.painter().rect_filled(fr, w::r(6), if *on { hue.gamma_multiply(0.25) } else if resp.hovered() { p.control_hover } else { p.control });
        ui.painter().rect_stroke(fr, w::r(6), Stroke::new(1.0, if *on { hue } else { p.control_border }), StrokeKind::Inside);
        ui.painter().text(fr.center(), Align2::CENTER_CENTER, *l, FontId::monospace(14.0), if *on { hue } else { p.text2 });
        if resp.clicked() {
            let s = &mut app.s.rx;
            match i {
                0 => s.icase = !s.icase,
                1 => s.multi = !s.multi,
                _ => s.dotall = !s.dotall,
            }
        }
        resp.on_hover_text(*tip);
    }
    y += 50.0;

    // ---- pieces
    let mut add: Option<String> = None;
    let mut x = x0;
    let label = |ui: &Ui, x: &mut f32, y: f32, t: &str| {
        let g = ui.painter().layout_no_wrap(t.to_string(), semi(12.0), p.text3);
        let wdt = g.size().x;
        ui.painter().galley(pos2(*x, y + 15.0 - g.size().y / 2.0), g, p.text3);
        *x += wdt + 10.0;
    };
    label(ui, &mut x, y, "Add");
    for (i, (l, rx, tip)) in PIECES.iter().enumerate() {
        let wdt = chip_w(ui, l);
        if x + wdt > x0 + wd {
            x = x0 + 34.0;
            y += 36.0;
        }
        if chip(ui, &p, Rect::from_min_size(pos2(x, y), vec2(wdt, 30.0)), Id::new(("rx-piece", i)), l, hue).on_hover_text(format!("{rx}   {tip}")).clicked() {
            add = Some(rx.to_string());
        }
        x += wdt + 6.0;
    }
    y += 40.0;
    // text piece + counts
    x = x0;
    label(ui, &mut x, y, "Text");
    let tr = Rect::from_min_size(pos2(x, y), vec2(170.0, 30.0));
    w::text_box_at(ui, &p, tr, Id::new("rx-text"), &mut app.rx.piece, "e.g. @ or .com");
    x = tr.right() + 8.0;
    let has_piece = !app.rx.piece.is_empty();
    for (k, l) in ["Exactly this", "Any one of these"].iter().enumerate() {
        let wdt = chip_w(ui, l);
        if chip(ui, &p, Rect::from_min_size(pos2(x, y), vec2(wdt, 30.0)), Id::new(("rx-tp", k)), l, hue).clicked() && has_piece {
            let t = std::mem::take(&mut app.rx.piece);
            add = Some(if k == 0 {
                escape(&t)
            } else {
                let inner: String = t.chars().map(|c| if "\\]^-[".contains(c) { format!("\\{c}") } else { c.to_string() }).collect();
                format!("[{inner}]")
            });
        }
        x += wdt + 6.0;
    }
    x += 14.0;
    if x + 380.0 > x0 + wd {
        x = x0;
        y += 36.0;
    }
    label(ui, &mut x, y, "How many");
    for (k, (l, suf, tip)) in COUNTS.iter().enumerate() {
        let wdt = chip_w(ui, l);
        if chip(ui, &p, Rect::from_min_size(pos2(x, y), vec2(wdt, 30.0)), Id::new(("rx-n", k)), l, hue).on_hover_text(format!("{suf}   {tip}, for the piece before it")).clicked() {
            add = Some(suf.to_string());
        }
        x += wdt + 6.0;
    }
    if app.rx.count < 1.0 {
        app.rx.count = 3.0;
    }
    let sr = Rect::from_min_size(pos2(x, y), vec2(96.0, 30.0));
    w::stepper(ui, &p, sr, Id::new("rx-count"), &mut app.rx.count, 1.0, 1.0, 99.0, "");
    x = sr.right() + 6.0;
    let ex = format!("{} times", app.rx.count as u32);
    let wdt = chip_w(ui, &ex);
    if chip(ui, &p, Rect::from_min_size(pos2(x, y), vec2(wdt, 30.0)), Id::new("rx-exact"), &ex, hue).clicked() {
        add = Some(format!("{{{}}}", app.rx.count as u32));
    }
    x += wdt + 6.0;
    let wdt = chip_w(ui, "Remember it");
    if x + wdt <= x0 + wd && chip(ui, &p, Rect::from_min_size(pos2(x, y), vec2(wdt, 30.0)), Id::new("rx-group"), "Remember it", hue).on_hover_text("Puts the last piece in a group: ( )   use $1 in Replace").clicked() {
        let pat = app.s.rx.pattern.clone();
        if let Some(at) = last_piece(&pat) {
            app.s.rx.pattern = format!("{}({})", &pat[..at], &pat[at..]);
        }
    }
    if let Some(a) = add {
        app.s.rx.pattern.push_str(&a);
    }
    y += 44.0;

    // ---- results (cached until something changes)
    let k = key(&app.s.rx);
    if app.rx.cache.as_ref().is_none_or(|(ck, _)| *ck != k) {
        let res = run(&app.s.rx);
        app.rx.cache = Some((k, res));
    }
    let res = app.rx.cache.as_ref().map(|(_, r)| r.clone()).unwrap_or(Err(String::new()));

    // ---- two columns: meaning | test
    let lw = (wd * 0.42).max(260.0).min(wd);
    let left = Rect::from_min_max(pos2(x0, y), pos2(x0 + lw, r.bottom() - 16.0));
    let right = Rect::from_min_max(pos2(left.right() + 16.0, y), pos2(x0 + wd, r.bottom() - 16.0));
    meaning(app, ui, &p, left);
    if right.width() > 200.0 {
        tester(app, ui, &p, right, &res);
    }
}

fn chip_w(ui: &Ui, t: &str) -> f32 {
    ui.painter().layout_no_wrap(t.to_string(), font(13.0), Color32::WHITE).size().x + 24.0
}

fn chip(ui: &mut Ui, p: &Palette, r: Rect, id: Id, t: &str, hue: Color32) -> egui::Response {
    let resp = ui.interact(r, id, Sense::click());
    ui.painter().rect_filled(r, w::r(15), if resp.hovered() { hue.gamma_multiply(0.22) } else { p.control });
    ui.painter().rect_stroke(r, w::r(15), Stroke::new(1.0, if resp.hovered() { hue.gamma_multiply(0.7) } else { p.control_border }), StrokeKind::Inside);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, t, font(13.0), p.text);
    resp
}

/// A monospace single-line box.
fn mono_box(ui: &mut Ui, p: &Palette, r: Rect, id: Id, text: &mut String, hint: &str, size: f32) -> egui::Response {
    let focused = ui.memory(|m| m.has_focus(id));
    ui.painter().rect_filled(r, w::r(6), if focused { if p.dark { p.g(0x1F) } else { Color32::WHITE } } else if ui.rect_contains_pointer(r) { p.control_hover } else { p.control });
    ui.painter().rect_stroke(r, w::r(6), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
    let line = Rect::from_min_max(pos2(r.left() + 2.0, r.bottom() - if focused { 2.0 } else { 1.0 }), pos2(r.right() - 2.0, r.bottom()));
    ui.painter().rect_filled(line, 0.0, if focused { p.accent } else { p.control_border_bottom });
    let te = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(FontId::monospace(size))
        .text_color(p.text)
        .hint_text(egui::RichText::new(hint).color(p.text3).font(font(size - 2.0)))
        .vertical_align(egui::Align::Center)
        .desired_width(r.width() - 24.0);
    let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 0.0))));
    cu.put(r.shrink2(vec2(12.0, 0.0)), te)
}

fn kind_col(p: &Palette, k: u8) -> Color32 {
    match k {
        K_TEXT => p.text,
        K_CLASS => Color32::from_rgb(0x4C, 0xC2, 0xFF),
        K_COUNT => Color32::from_rgb(0xF2, 0xA3, 0x3A),
        K_GROUP => Color32::from_rgb(0xB1, 0x8C, 0xF2),
        _ => Color32::from_rgb(0x6C, 0xCB, 0x5F),
    }
}

fn meaning(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect) {
    let inner = if p.dark { p.g(0x1F) } else { p.g(0xF7) };
    ui.painter().rect_filled(r, w::r(6), inner);
    ui.painter().rect_stroke(r, w::r(6), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
    ui.painter().text(pos2(r.left() + 14.0, r.top() + 18.0), Align2::LEFT_CENTER, "What it means", semi(13.0), p.text);
    let body = Rect::from_min_max(pos2(r.left() + 6.0, r.top() + 34.0), r.max - vec2(4.0, 6.0));
    let pat = app.s.rx.pattern.clone();
    if pat.is_empty() {
        ui.painter().text(pos2(r.left() + 14.0, r.top() + 52.0), Align2::LEFT_CENTER, "Add pieces above, or pick a ready-made pattern", font(13.0), p.text3);
        return;
    }
    let lines = match explain(&pat) {
        Ok(l) => l,
        Err(e) => {
            let mut job = egui::text::LayoutJob::simple(e, font(13.0), Color32::from_rgb(0xFF, 0x99, 0xA4), body.width() - 16.0);
            job.wrap.max_rows = 4;
            let g = ui.painter().layout_job(job);
            ui.painter().galley(pos2(r.left() + 14.0, r.top() + 44.0), g, p.text);
            return;
        }
    };
    let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("rx-mean"));
    cu.set_clip_rect(body.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical().id_salt("rx-mean-s").auto_shrink([false, false]).show(&mut cu, |ui| {
        // lay every row out first: token chip + wrapped English (max 3 lines), row height follows the text
        let width = body.width() - 14.0;
        let left = ui.cursor().left();
        let rows: Vec<_> = lines.iter().map(|l| {
            let col = kind_col(p, l.kind);
            let x = left + 8.0 + l.depth as f32 * 18.0;
            let tok = (!l.token.is_empty()).then(|| {
                let t: String = if l.token.chars().count() > 18 { l.token.chars().take(17).collect::<String>() + "\u{2026}" } else { l.token.clone() };
                ui.painter().layout_no_wrap(t, FontId::monospace(13.0), col)
            });
            let tx = x + tok.as_ref().map_or(0.0, |g| g.size().x + 22.0);
            let mut job = egui::text::LayoutJob::simple(l.text.clone(), font(13.0), p.text, (left + width - tx).max(60.0));
            job.wrap.max_rows = 3;
            let txt = ui.painter().layout_job(job);
            let h = (txt.size().y + 13.0).max(30.0);
            (x, tx, col, tok, txt, h)
        }).collect();
        let total: f32 = rows.iter().map(|r| r.5).sum::<f32>() + 6.0;
        let (rr, _) = ui.allocate_exact_size(vec2(width, total), Sense::hover());
        let mut y = rr.top();
        for ((x, tx, col, tok, txt, h), l) in rows.into_iter().zip(lines.iter()) {
            if l.depth > 0 {
                ui.painter().rect_filled(Rect::from_min_size(pos2(x - 10.0, y + 2.0), vec2(2.0, h - 4.0)), 0.0, kind_col(p, K_GROUP).gamma_multiply(0.4));
            }
            if let Some(g) = tok {
                let cr = Rect::from_min_size(pos2(x, y + 4.0), vec2(g.size().x + 12.0, 22.0));
                ui.painter().rect_filled(cr, w::r(4), col.gamma_multiply(0.14));
                ui.painter().galley(pos2(cr.left() + 6.0, cr.center().y - g.size().y / 2.0), g, col);
            }
            ui.painter().galley(pos2(tx, y + 15.0 - 8.5), txt, p.text);
            y += h;
        }
    });
}

fn tester(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, res: &Result<Run, String>) {
    let hue = Page::Toolbox.hue();
    // status
    let (status, col) = match res {
        Ok(run) if run.hits.is_empty() => ("No matches".to_string(), p.text3),
        Ok(run) => (format!("{}{} match{}", run.hits.len(), if run.more { "+" } else { "" }, if run.hits.len() == 1 { "" } else { "es" }), Color32::from_rgb(0x6C, 0xCB, 0x5F)),
        Err(e) if e.is_empty() => (String::new(), p.text3),
        Err(_) => ("Pattern has a mistake".to_string(), Color32::from_rgb(0xFF, 0x99, 0xA4)),
    };
    ui.painter().text(pos2(r.left() + 2.0, r.top() + 10.0), Align2::LEFT_CENTER, "Try it on text", semi(13.0), p.text);
    ui.painter().text(pos2(r.right() - 2.0, r.top() + 10.0), Align2::RIGHT_CENTER, status, semi(13.0), col);

    // the text with matches highlighted
    let has_rep = r.height() > 300.0;
    let text_h = if has_rep { r.height() - 26.0 - 160.0 } else { r.height() - 26.0 };
    let tr = Rect::from_min_size(pos2(r.left(), r.top() + 24.0), vec2(r.width(), text_h));
    let focused = ui.memory(|m| m.has_focus(Id::new("rx-test")));
    ui.painter().rect_filled(tr, w::r(6), if focused { if p.dark { p.g(0x1F) } else { Color32::WHITE } } else { p.control });
    ui.painter().rect_stroke(tr, w::r(6), Stroke::new(1.0, if focused { p.accent } else { p.control_border }), StrokeKind::Inside);
    let hits: Vec<(usize, usize, Vec<Option<(usize, usize)>>)> = res.as_ref().map(|r| r.hits.clone()).unwrap_or_default();
    let (hi_a, hi_b) = (hue.gamma_multiply(if p.dark { 0.38 } else { 0.30 }), Color32::from_rgb(0xB1, 0x8C, 0xF2).gamma_multiply(if p.dark { 0.38 } else { 0.30 }));
    let text_col = p.text;
    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let s = buf.as_str();
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = wrap;
        let fmt = |bg: Color32| egui::TextFormat { font_id: FontId::monospace(14.0), color: text_col, background: bg, ..Default::default() };
        let mut at = 0;
        for (i, (a, b, _)) in hits.iter().enumerate() {
            let (a, b) = ((*a).min(s.len()), (*b).min(s.len()));
            if a < at || !s.is_char_boundary(a) || !s.is_char_boundary(b) {
                continue;
            }
            job.append(&s[at..a], 0.0, fmt(Color32::TRANSPARENT));
            if b > a {
                job.append(&s[a..b], 0.0, fmt(if i % 2 == 0 { hi_a } else { hi_b }));
            }
            at = b;
        }
        job.append(&s[at.min(s.len())..], 0.0, fmt(Color32::TRANSPARENT));
        ui.ctx().fonts_mut(|f| f.layout_job(job))
    };
    let inner = tr.shrink2(vec2(10.0, 8.0));
    let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt("rx-tt"));
    cu.set_clip_rect(inner.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical().id_salt("rx-test-s").auto_shrink([false, false]).show(&mut cu, |ui| {
        let te = egui::TextEdit::multiline(&mut app.s.rx.text)
            .id(Id::new("rx-test"))
            .frame(egui::Frame::NONE)
            .font(FontId::monospace(14.0))
            .hint_text(egui::RichText::new("Paste some text to test on").color(p.text3))
            .desired_width(inner.width() - 12.0)
            .desired_rows(((inner.height()) / 19.0) as usize)
            .layouter(&mut layouter);
        ui.add(te);
    });
    if !has_rep {
        return;
    }

    // first matches with their groups, then Replace
    let mut y = tr.bottom() + 10.0;
    if let Ok(run) = res {
        let names = run.names.clone();
        let mut line = String::new();
        for (a, b, gs) in run.hits.iter().take(3) {
            let m = app.s.rx.text.get(*a..*b).unwrap_or("");
            let mut s = format!("\u{201C}{}\u{201D}", short(m));
            for (gi, g) in gs.iter().enumerate() {
                let gname = names.get(gi).cloned().flatten().unwrap_or_else(|| format!("${}", gi + 1));
                let v = g.and_then(|(x, y)| app.s.rx.text.get(x..y)).unwrap_or("-");
                s.push_str(&format!("  {gname} = \u{201C}{}\u{201D}", short(v)));
            }
            if !line.is_empty() {
                line.push_str("   \u{00B7}   ");
            }
            line.push_str(&s);
        }
        if !line.is_empty() {
            let painter = ui.painter().with_clip_rect(Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 20.0)));
            painter.text(pos2(r.left() + 2.0, y + 9.0), Align2::LEFT_CENTER, line, FontId::monospace(12.0), p.text2);
        }
    }
    y += 26.0;
    ui.painter().text(pos2(r.left() + 2.0, y + 8.0), Align2::LEFT_CENTER, "Replace with", semi(12.0), p.text3);
    ui.painter().text(pos2(r.right() - 2.0, y + 8.0), Align2::RIGHT_CENTER, "$1, $2 = groups", font(11.0), p.text3);
    let rr = Rect::from_min_size(pos2(r.left(), y + 20.0), vec2(r.width(), 34.0));
    mono_box(ui, p, rr, Id::new("rx-rep"), &mut app.s.rx.replace, "Leave empty to just find", 14.0);
    y = rr.bottom() + 8.0;
    let out_r = Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), r.bottom()));
    let out = res.as_ref().ok().and_then(|r| r.replaced.clone());
    let resp = ui.interact(out_r, Id::new("rx-out"), Sense::click());
    ui.painter().rect_filled(out_r, w::r(6), if p.dark { p.g(0x1F) } else { p.g(0xF5) });
    ui.painter().rect_stroke(out_r, w::r(6), Stroke::new(1.0, if resp.hovered() && out.is_some() { p.text3 } else { p.control_border }), StrokeKind::Inside);
    match &out {
        Some(t) => {
            let mut job = egui::text::LayoutJob::simple(t.clone(), FontId::monospace(13.0), p.text, out_r.width() - 48.0);
            job.wrap.max_rows = ((out_r.height() - 12.0) / 17.0).max(1.0) as usize;
            let g = ui.painter().layout_job(job);
            ui.painter().with_clip_rect(out_r.shrink(4.0)).galley(pos2(out_r.left() + 10.0, out_r.top() + 7.0), g, p.text);
            ui.painter().text(pos2(out_r.right() - 18.0, out_r.top() + 16.0), Align2::CENTER_CENTER, crate::theme::glyph::COPY, icon(14.0), if resp.hovered() { p.text } else { p.text3 });
            if resp.clicked() {
                app.copy(t);
            }
        }
        None => {
            ui.painter().text(pos2(out_r.left() + 10.0, out_r.center().y), Align2::LEFT_CENTER, "The replaced text shows here", font(12.0), p.text3);
        }
    }
    let _ = panel;
}

fn short(s: &str) -> String {
    let s = s.replace('\n', "\u{21B5}");
    if s.chars().count() > 24 { s.chars().take(23).collect::<String>() + "\u{2026}" } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(p: &str) -> Vec<String> {
        explain(p).unwrap().into_iter().map(|l| format!("{}{}", "  ".repeat(l.depth), l.text)).collect()
    }

    #[test]
    fn explains_plain_english() {
        assert_eq!(texts(r"\d{3}-\d{4}"), vec!["Exactly 3 digits", "\u{201C}-\u{201D}", "Exactly 4 digits"]);
        assert_eq!(texts(r"^abc$"), vec!["Start of the line", "The text \u{201C}abc\u{201D}", "End of the line"]);
        assert_eq!(texts(r"[a-z]+"), vec!["1 or more characters from a-z"]);
        assert_eq!(texts(r"(cat|dog)s?"), vec!["Group 1 (remembered, use $1 in Replace):", "  Either:", "    The text \u{201C}cat\u{201D}", "  Or:", "    The text \u{201C}dog\u{201D}", "Maybe \u{201C}s\u{201D}"]);
        assert!(explain("(").is_err());
    }

    #[test]
    fn every_preset_compiles_and_matches_its_sample() {
        for (name, pat, sample, rep) in PRESETS {
            let s = Saved { pattern: pat.into(), text: sample.into(), replace: rep.into(), ..Default::default() };
            let r = run(&s).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!r.hits.is_empty(), "{name} found nothing in its sample");
            explain(pat).unwrap_or_else(|e| panic!("{name} explain: {e}"));
        }
    }

    #[test]
    fn replace_and_copy_as() {
        let s = Saved { pattern: r"(\d{4})-(\d{2})-(\d{2})".into(), text: "on 2026-12-23".into(), replace: "$3/$2/$1".into(), icase: true, ..Default::default() };
        assert_eq!(run(&s).unwrap().replaced.as_deref(), Some("on 23/12/2026"));
        assert_eq!(copy_as(&s, 1), r"/(\d{4})-(\d{2})-(\d{2})/gi");
        assert_eq!(copy_as(&s, 2), r#"re.compile(r"(\d{4})-(\d{2})-(\d{2})", re.I)"#);
        assert_eq!(copy_as(&s, 4), r#"Regex::new(r"(?i)(\d{4})-(\d{2})-(\d{2})")"#);
        assert_eq!(last_piece(r"abc\d+"), Some(3));
    }

    #[test]
    fn friendly_errors() {
        let s = Saved { pattern: r"foo(?=bar)".into(), ..Default::default() };
        assert!(run(&s).unwrap_err().contains("Lookarounds"));
    }
}
