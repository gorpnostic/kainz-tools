//! Expression parser + evaluator shared by the calculator and the graphing calculator. Parse once to a tree,
//! evaluate it many times (the graph evaluates every function once per pixel column).
//!
//! Supports + - * / ^ (right-assoc), mod, postfix ! and %, implicit multiplication (2x, 3(4), 2pi, x sin x),
//! 0x / 0b literals, constants pi tau e phi, `ans`, the variable x, the usual functions and the infix
//! combinatorics `n nCr r` / `n nPr r`.

#[derive(Clone, Debug)]
pub enum Node {
    Num(f64),
    X,
    Ans,
    Neg(Box<Node>),
    Bin(char, Box<Node>, Box<Node>),
    Fact(Box<Node>),
    Pct(Box<Node>),
    Call(&'static str, Vec<Node>),
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Id(String),
    Op(char),
}

pub const FUNCS: [&str; 27] = [
    "sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh", "sqrt", "cbrt", "abs", "ln", "log", "log2", "exp", "floor", "ceil", "round", "sign", "min", "max", "pow", "atan2",
];

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let s = s.replace('\u{00D7}', "*").replace('\u{00F7}', "/").replace('\u{2212}', "-").replace('\u{03C0}', "pi").replace('\u{221A}', "sqrt").replace("**", "^");
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch == '0' && i + 1 < c.len() && (c[i + 1] == 'x' || c[i + 1] == 'b') {
            let radix = if c[i + 1] == 'x' { 16 } else { 2 };
            let mut j = i + 2;
            while j < c.len() && (c[j].is_ascii_hexdigit() || c[j] == '_') {
                j += 1;
            }
            let digits: String = c[i + 2..j].iter().filter(|c| **c != '_').collect();
            if !digits.is_empty() {
                let v = u64::from_str_radix(&digits, radix).map_err(|_| "bad number".to_string())?;
                out.push(Tok::Num(v as f64));
                i = j;
                continue;
            }
        }
        if ch.is_ascii_digit() || ch == '.' {
            let mut j = i;
            while j < c.len() && (c[j].is_ascii_digit() || c[j] == '.' || c[j] == '_') {
                j += 1;
            }
            // exponent: 1e5, 2.5E-3 (but not "2e" = 2*e)
            if j < c.len() && (c[j] == 'e' || c[j] == 'E') {
                let mut k = j + 1;
                if k < c.len() && (c[k] == '+' || c[k] == '-') {
                    k += 1;
                }
                if k < c.len() && c[k].is_ascii_digit() {
                    while k < c.len() && c[k].is_ascii_digit() {
                        k += 1;
                    }
                    j = k;
                }
            }
            let t: String = c[i..j].iter().filter(|c| **c != '_').collect();
            out.push(Tok::Num(t.parse::<f64>().map_err(|_| format!("bad number \"{t}\""))?));
            i = j;
            continue;
        }
        if ch.is_alphabetic() || ch == '_' {
            let mut j = i;
            while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_') {
                j += 1;
            }
            let id = c[i..j].iter().collect::<String>().to_lowercase();
            // "5ncr2" / "7mod3" typed without spaces: the operator, then the number
            if let Some(op) = ["ncr", "npr", "mod"].iter().find(|op| id.len() > 3 && id.starts_with(**op) && id[3..].chars().all(|ch| ch.is_ascii_digit())) {
                out.push(Tok::Id(op.to_string()));
                i += 3;
                continue;
            }
            out.push(Tok::Id(id));
            i = j;
            continue;
        }
        if "+-*/^()!%,".contains(ch) {
            out.push(Tok::Op(ch));
            i += 1;
            continue;
        }
        return Err(format!("unexpected \"{ch}\""));
    }
    Ok(out)
}

struct P {
    t: Vec<Tok>,
    i: usize,
}

impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn eat(&mut self, op: char) -> bool {
        if self.peek() == Some(&Tok::Op(op)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn sum(&mut self) -> Result<Node, String> {
        let mut l = self.product()?;
        loop {
            if self.eat('+') {
                l = Node::Bin('+', Box::new(l), Box::new(self.product()?));
            } else if self.eat('-') {
                l = Node::Bin('-', Box::new(l), Box::new(self.product()?));
            } else {
                return Ok(l);
            }
        }
    }
    fn starts_operand(&self) -> bool {
        match self.peek() {
            Some(Tok::Num(_)) => true,
            Some(Tok::Op('(')) => true,
            Some(Tok::Id(s)) => !matches!(s.as_str(), "mod" | "ncr" | "npr"),
            _ => false,
        }
    }
    fn product(&mut self) -> Result<Node, String> {
        let mut l = self.unary()?;
        loop {
            if self.eat('*') {
                l = Node::Bin('*', Box::new(l), Box::new(self.unary()?));
            } else if self.eat('/') {
                l = Node::Bin('/', Box::new(l), Box::new(self.unary()?));
            } else if let Some(op) = match self.peek() {
                Some(Tok::Id(s)) if s == "mod" => Some('m'),
                Some(Tok::Id(s)) if s == "ncr" => Some('C'),
                Some(Tok::Id(s)) if s == "npr" => Some('P'),
                _ => None,
            } {
                self.i += 1;
                l = Node::Bin(op, Box::new(l), Box::new(self.unary()?));
            } else if self.starts_operand() {
                // implicit multiplication
                l = Node::Bin('*', Box::new(l), Box::new(self.power()?));
            } else {
                return Ok(l);
            }
        }
    }
    fn unary(&mut self) -> Result<Node, String> {
        if self.eat('-') {
            return Ok(Node::Neg(Box::new(self.unary()?)));
        }
        if self.eat('+') {
            return self.unary();
        }
        self.power()
    }
    fn power(&mut self) -> Result<Node, String> {
        let base = self.postfix()?;
        if self.eat('^') {
            let e = self.unary()?;
            return Ok(Node::Bin('^', Box::new(base), Box::new(e)));
        }
        Ok(base)
    }
    fn postfix(&mut self) -> Result<Node, String> {
        let mut n = self.primary()?;
        loop {
            if self.eat('!') {
                n = Node::Fact(Box::new(n));
            } else if self.peek() == Some(&Tok::Op('%')) {
                self.i += 1;
                n = Node::Pct(Box::new(n));
            } else {
                return Ok(n);
            }
        }
    }
    fn primary(&mut self) -> Result<Node, String> {
        match self.peek().cloned() {
            Some(Tok::Num(v)) => {
                self.i += 1;
                Ok(Node::Num(v))
            }
            Some(Tok::Op('(')) => {
                self.i += 1;
                let e = self.sum()?;
                // a missing ")" at the very end is forgiven: "sqrt(2" works
                if !self.eat(')') && self.peek().is_some() {
                    return Err("missing )".into());
                }
                Ok(e)
            }
            Some(Tok::Id(s)) => {
                self.i += 1;
                match s.as_str() {
                    "x" => return Ok(Node::X),
                    "pi" => return Ok(Node::Num(std::f64::consts::PI)),
                    "tau" => return Ok(Node::Num(std::f64::consts::TAU)),
                    "e" => return Ok(Node::Num(std::f64::consts::E)),
                    "phi" => return Ok(Node::Num(1.618_033_988_749_895)),
                    "ans" => return Ok(Node::Ans),
                    _ => {}
                }
                let f = FUNCS.iter().find(|f| **f == s).ok_or_else(|| format!("unknown \"{s}\""))?;
                let mut args = Vec::new();
                if self.eat('(') {
                    if !self.eat(')') {
                        loop {
                            args.push(self.sum()?);
                            if self.eat(',') {
                                continue;
                            }
                            if !self.eat(')') && self.peek().is_some() {
                                return Err("missing )".into());
                            }
                            break;
                        }
                    }
                } else {
                    // "sin x", "sqrt 2": takes the next power term
                    args.push(self.power()?);
                }
                let want = if matches!(*f, "min" | "max" | "pow" | "atan2") { 2 } else { 1 };
                if args.len() != want && !(matches!(*f, "min" | "max") && args.len() >= 2) && !(*f == "log" && args.len() == 2) {
                    return Err(format!("{f} takes {want} value{}", if want == 1 { "" } else { "s" }));
                }
                Ok(Node::Call(f, args))
            }
            Some(Tok::Op(c)) => Err(format!("unexpected \"{c}\"")),
            None => Err("incomplete".into()),
        }
    }
}

pub fn parse(s: &str) -> Result<Node, String> {
    let t = lex(s)?;
    if t.is_empty() {
        return Err("empty".into());
    }
    let mut p = P { t, i: 0 };
    let n = p.sum()?;
    if p.i < p.t.len() {
        return Err(match &p.t[p.i] {
            Tok::Op(')') => "extra )".into(),
            t => format!("unexpected {t:?}"),
        });
    }
    Ok(n)
}

/// Graph input: accepts "sin(x)", "y = sin(x)" and "f(x) = sin(x)".
pub fn parse_fn(s: &str) -> Result<Node, String> {
    let body = match s.split_once('=') {
        Some((l, r)) if l.trim().eq_ignore_ascii_case("y") || l.trim().to_lowercase().ends_with("(x)") => r,
        Some(_) => return Err("only y = ... is supported".into()),
        None => s,
    };
    parse(body)
}

fn gamma(x: f64) -> f64 {
    // Lanczos approximation
    if x < 0.5 {
        return std::f64::consts::PI / ((std::f64::consts::PI * x).sin() * gamma(1.0 - x));
    }
    let g = 7.0;
    let c = [0.999_999_999_999_809_9, 676.520_368_121_885_1, -1_259.139_216_722_402_8, 771.323_428_777_653_1, -176.615_029_162_140_6, 12.507_343_278_686_905, -0.138_571_095_265_720_12, 9.984_369_578_019_572e-6, 1.505_632_735_149_311_6e-7];
    let x = x - 1.0;
    let mut a = c[0];
    let t = x + g + 0.5;
    for (i, ci) in c.iter().enumerate().skip(1) {
        a += ci / (x + i as f64);
    }
    (2.0 * std::f64::consts::PI).sqrt() * t.powf(x + 0.5) * (-t).exp() * a
}

/// n choose r (or n permute r) for whole numbers 0 <= r <= n, multiplied out so 100 nCr 50 doesn't overflow.
fn choose(n: f64, r: f64, perm: bool) -> f64 {
    if n.fract() != 0.0 || r.fract() != 0.0 || n < 0.0 || r < 0.0 || r > n {
        return f64::NAN;
    }
    let k = if perm { r } else { r.min(n - r) };
    let mut v = 1.0;
    for i in 1..=k as u64 {
        let i = i as f64;
        v *= if perm { n - k + i } else { (n - k + i) / i };
    }
    v.round()
}

pub fn eval(n: &Node, x: f64, ans: f64, deg: bool) -> f64 {
    let ang = |v: f64| if deg { v.to_radians() } else { v };
    let inv = |v: f64| if deg { v.to_degrees() } else { v };
    match n {
        Node::Num(v) => *v,
        Node::X => x,
        Node::Ans => ans,
        Node::Neg(a) => -eval(a, x, ans, deg),
        Node::Pct(a) => eval(a, x, ans, deg) / 100.0,
        Node::Fact(a) => {
            let v = eval(a, x, ans, deg);
            if v >= 0.0 && v.fract() == 0.0 && v <= 170.0 {
                (1..=v as u64).fold(1.0, |acc, k| acc * k as f64)
            } else {
                gamma(v + 1.0)
            }
        }
        Node::Bin(op, a, b) => {
            let (l, r) = (eval(a, x, ans, deg), eval(b, x, ans, deg));
            match op {
                '+' => l + r,
                '-' => l - r,
                '*' => l * r,
                '/' => l / r,
                '^' => l.powf(r),
                'm' => l.rem_euclid(r),
                'C' | 'P' => choose(l, r, *op == 'P'),
                _ => f64::NAN,
            }
        }
        Node::Call(f, args) => {
            let a = eval(&args[0], x, ans, deg);
            let b = || eval(&args[1], x, ans, deg);
            match *f {
                "sin" => ang(a).sin(),
                "cos" => ang(a).cos(),
                "tan" => ang(a).tan(),
                "asin" => inv(a.asin()),
                "acos" => inv(a.acos()),
                "atan" => inv(a.atan()),
                "sinh" => a.sinh(),
                "cosh" => a.cosh(),
                "tanh" => a.tanh(),
                "asinh" => a.asinh(),
                "acosh" => a.acosh(),
                "atanh" => a.atanh(),
                "sqrt" => a.sqrt(),
                "cbrt" => a.cbrt(),
                "abs" => a.abs(),
                "ln" => a.ln(),
                "log" => {
                    if args.len() == 2 {
                        b().ln() / a.ln()
                    } else {
                        a.log10()
                    }
                }
                "log2" => a.log2(),
                "exp" => a.exp(),
                "floor" => a.floor(),
                "ceil" => a.ceil(),
                "round" => a.round(),
                "sign" => {
                    if a == 0.0 {
                        0.0
                    } else {
                        a.signum()
                    }
                }
                "min" => args.iter().map(|n| eval(n, x, ans, deg)).fold(f64::INFINITY, f64::min),
                "max" => args.iter().map(|n| eval(n, x, ans, deg)).fold(f64::NEG_INFINITY, f64::max),
                "pow" => a.powf(b()),
                "atan2" => inv(a.atan2(b())),
                _ => f64::NAN,
            }
        }
    }
}

/// Does the tree use x? (the calculator rejects x; the graph wants it)
pub fn uses_x(n: &Node) -> bool {
    match n {
        Node::X => true,
        Node::Num(_) | Node::Ans => false,
        Node::Neg(a) | Node::Fact(a) | Node::Pct(a) => uses_x(a),
        Node::Bin(_, a, b) => uses_x(a) || uses_x(b),
        Node::Call(_, args) => args.iter().any(uses_x),
    }
}

/// Display format: up to 12 significant digits, thousands separators, scientific when huge/tiny.
pub fn fmt(v: f64) -> String {
    if v.is_nan() {
        return "Not a number".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "\u{221E}".into() } else { "-\u{221E}".into() };
    }
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    if !(1e-7..1e15).contains(&a) {
        let s = format!("{:.10e}", v);
        let (m, e) = s.split_once('e').unwrap();
        let m = m.trim_end_matches('0').trim_end_matches('.');
        return format!("{m}e{e}");
    }
    let digits = 12 - (a.log10().floor() as i32 + 1).max(1);
    let s = format!("{:.*}", digits.max(0) as usize, v);
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    group(&s)
}

/// Plain number for copying (no separators).
pub fn plain(v: f64) -> String {
    fmt(v).replace(',', "")
}

fn group(s: &str) -> String {
    let (neg, s) = s.strip_prefix('-').map_or((false, s), |r| (true, r));
    let (int, frac) = s.split_once('.').map_or((s, None), |(a, b)| (a, Some(b)));
    let mut out = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    if neg {
        format!("-{out}")
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ev(s: &str) -> f64 {
        eval(&parse(s).unwrap(), 2.0, 0.0, false)
    }
    #[test]
    fn basics() {
        assert_eq!(ev("1+2*3"), 7.0);
        assert_eq!(ev("-2^2"), -4.0);
        assert_eq!(ev("2^3^2"), 512.0);
        assert_eq!(ev("2x"), 4.0);
        assert_eq!(ev("3(4)"), 12.0);
        assert_eq!(ev("5!"), 120.0);
        assert_eq!(ev("50%"), 0.5);
        assert_eq!(ev("0xff"), 255.0);
        assert_eq!(ev("7 mod 3"), 1.0);
        assert!((ev("sin(pi/2)") - 1.0).abs() < 1e-12);
        assert!((ev("2pi") - std::f64::consts::TAU).abs() < 1e-12);
        assert_eq!(ev("sqrt(16"), 4.0);
        assert_eq!(ev("max(1,5,3)"), 5.0);
        assert_eq!(fmt(1234567.5), "1,234,567.5");
        assert_eq!(fmt(0.1 + 0.2), "0.3");
    }
    #[test]
    fn scientific() {
        assert_eq!(ev("5 nCr 2"), 10.0);
        assert_eq!(ev("5ncr2"), 10.0);
        assert_eq!(ev("5 nPr 2"), 20.0);
        assert_eq!(ev("52 nCr 5"), 2_598_960.0);
        assert_eq!(ev("2 nCr 2 + 1"), 2.0);
        assert!(ev("3 nCr 5").is_nan());
        assert_eq!(ev("7mod3"), 1.0);
        assert!((ev("asinh(sinh(1.5))") - 1.5).abs() < 1e-12);
        assert_eq!(ev("8^(1/3"), 2.0);
        assert_eq!(ev("4^(-1)"), 0.25);
        assert_eq!(ev("3*10^-2"), 0.03);
        assert_eq!(ev("5--3"), 8.0);
        assert!((ev("e^(1)") - std::f64::consts::E).abs() < 1e-12);
        assert!((eval(&parse("asin(1)").unwrap(), 0.0, 0.0, true) - 90.0).abs() < 1e-9);
    }
}
