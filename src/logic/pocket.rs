//! A pocket calculator: what it shows after each key. Sums follow the usual order, so 2 + 3 × 4 is 14.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Digit(u8),
    Dot,
    Sign,
    Percent,
    Op(Op),
    Equals,
    /// Everything, or only what is being typed.
    Clear,
    Back,
    Open,
    Close,
    Do(Do),
    Pi,
    E,
    Random,
    /// Times ten to the power of what follows.
    Exp,
    Store(Mem),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    /// To the power of, and the root of.
    Pow,
    Root,
}

impl Op {
    fn rank(self) -> u8 {
        match self {
            Op::Add | Op::Sub => 1,
            Op::Mul | Op::Div => 2,
            Op::Pow | Op::Root => 3,
        }
    }
    pub fn sign(self) -> &'static str {
        match self {
            Op::Add => "+",
            Op::Sub => "−",
            Op::Mul => "×",
            Op::Div => "÷",
            Op::Pow => "^",
            Op::Root => "√",
        }
    }
    fn run(self, a: f64, b: f64) -> f64 {
        match self {
            Op::Add => a + b,
            Op::Sub => a - b,
            Op::Mul => a * b,
            Op::Div => a / b,
            Op::Pow => a.powf(b),
            // An odd root of a negative number is a negative number.
            Op::Root if a < 0.0 && b % 2.0 != 0.0 && b.fract() == 0.0 => -(-a).powf(1.0 / b),
            Op::Root => a.powf(1.0 / b),
        }
    }
}

/// Something done to the number on show, at once.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    Square,
    Cube,
    ExpE,
    Exp10,
    Inverse,
    Sqrt,
    Cbrt,
    Ln,
    Log,
    Factorial,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mem {
    Clear,
    Add,
    Sub,
    Recall,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Num(f64),
    Op(Op),
    Open,
    Close,
}

/// A sum in words.
fn say(v: &[Part]) -> String {
    v.iter()
        .map(|p| match p {
            Part::Num(n) => show(*n),
            Part::Op(o) => format!(" {} ", o.sign()),
            Part::Open => "(".into(),
            Part::Close => ")".into(),
        })
        .collect()
}

#[derive(Clone, Debug, Default)]
pub struct Pocket {
    /// What is being typed, digit by digit, if anything is.
    typed: Option<String>,
    value: f64,
    stack: Vec<Part>,
    /// The last thing was an operation, so that another one takes its place.
    after_op: bool,
    /// What pressing = again does.
    repeat: Option<(Op, f64)>,
    memory: f64,
    pub radians: bool,
    /// The sum so far, and those done before in words.
    tape: Vec<Part>,
    pub past: Vec<(String, f64)>,
    done: bool,
    /// Source of random numbers.
    pub seed: u64,
}

const DIGITS: usize = 15;

impl Pocket {
    pub fn new(seed: u64) -> Pocket {
        Pocket { seed, ..Default::default() }
    }

    pub fn value(&self) -> f64 {
        match &self.typed {
            Some(s) => s.trim_end_matches(['e', '-', '.']).parse().unwrap_or(0.0),
            None => self.value,
        }
    }

    /// Whether the clear key would only take back what is being typed.
    pub fn clears_entry(&self) -> bool {
        self.typed.is_some() || (!self.done && self.value != 0.0 && !self.after_op)
    }

    pub fn remembers(&self) -> bool {
        self.memory != 0.0
    }

    /// An operation that waits for its second number.
    pub fn waiting(&self) -> Option<Op> {
        match self.stack.last() {
            Some(Part::Op(o)) if self.after_op => Some(*o),
            _ => None,
        }
    }

    pub fn tape(&self) -> String {
        say(&self.tape)
    }

    /// Write down the number on show, unless a bracket that was just closed stands for it.
    fn note(&mut self, v: f64) {
        if self.tape.last() != Some(&Part::Close) {
            self.tape.push(Part::Num(v));
        }
    }

    pub fn shown(&self) -> String {
        match &self.typed {
            Some(s) => group(s),
            None => show(self.value),
        }
    }

    /// Put a number on show, such as one that was pasted.
    pub fn set(&mut self, v: f64) {
        self.fresh();
        (self.typed, self.value, self.after_op) = (None, v, false);
    }

    /// A new sum begins with whatever comes after a result.
    fn fresh(&mut self) {
        if std::mem::take(&mut self.done) {
            self.tape.clear();
        }
    }

    fn edit(&mut self, f: impl FnOnce(&mut String)) {
        self.fresh();
        let s = self.typed.get_or_insert_with(|| "0".into());
        f(s);
        self.after_op = false;
    }

    pub fn press(&mut self, k: Key) {
        match k {
            Key::Digit(d) => self.edit(|s| {
                let digits = s.split('e').next().unwrap_or("").chars().filter(char::is_ascii_digit).count();
                if let Some(at) = s.find('e') {
                    if s.len() - at < 5 {
                        s.push((b'0' + d) as char);
                    }
                } else if digits < DIGITS {
                    if s == "0" || s == "-0" {
                        s.pop();
                    }
                    s.push((b'0' + d) as char);
                }
            }),
            Key::Dot => self.edit(|s| {
                if !s.contains(['.', 'e']) {
                    s.push('.');
                }
            }),
            Key::Exp => {
                if self.typed.is_none() {
                    let v = if self.done || self.after_op { 1.0 } else { self.value };
                    self.fresh();
                    self.typed = Some(format!("{v}"));
                }
                self.edit(|s| {
                    if !s.contains('e') {
                        s.push('e');
                    }
                });
            }
            Key::Sign => match &mut self.typed {
                Some(s) => {
                    // The sign belongs to the exponent once there is one.
                    let at = s.find('e').map_or(0, |i| i + 1);
                    if s[at..].starts_with('-') {
                        s.remove(at);
                    } else {
                        s.insert(at, '-');
                    }
                }
                None => self.value = -self.value,
            },
            Key::Back => {
                if let Some(s) = &mut self.typed {
                    s.pop();
                    if s.is_empty() || s == "-" {
                        *s = "0".into();
                    }
                }
            }
            Key::Clear => {
                if self.clears_entry() && !self.stack.is_empty() {
                    (self.typed, self.value) = (None, 0.0);
                } else {
                    let keep = (self.memory, self.radians, std::mem::take(&mut self.past), self.seed);
                    *self = Pocket { memory: keep.0, radians: keep.1, past: keep.2, seed: keep.3, ..Default::default() };
                }
            }
            Key::Percent => {
                let v = self.take();
                // 200 + 10 % is 10 per cent of 200 more.
                let of = match self.stack[..] {
                    [.., Part::Num(a), Part::Op(Op::Add | Op::Sub)] => a,
                    _ => 1.0,
                };
                self.value = of * v / 100.0;
            }
            Key::Op(o) => self.op(o),
            Key::Equals => self.equals(),
            Key::Open => {
                self.fresh();
                if !self.after_op && !matches!(self.stack.last(), None | Some(Part::Open)) || self.typed.is_some() {
                    // 2 ( 3 is 2 × ( 3.
                    self.op(Op::Mul);
                }
                self.stack.push(Part::Open);
                self.tape.push(Part::Open);
                (self.value, self.after_op) = (0.0, false);
            }
            Key::Close => {
                if self.stack.contains(&Part::Open) {
                    let v = self.take();
                    self.note(v);
                    self.tape.push(Part::Close);
                    self.value = self.reduce(v, 0);
                    self.stack.pop();
                }
            }
            Key::Do(f) => {
                let v = self.take();
                self.fresh();
                self.value = self.apply(f, v);
            }
            Key::Pi => self.set(std::f64::consts::PI),
            Key::E => self.set(std::f64::consts::E),
            Key::Random => {
                self.seed = self.seed.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
                let v = (self.seed >> 33) as f64 / (1u64 << 31) as f64;
                self.set(v);
            }
            Key::Store(m) => {
                let v = self.value();
                match m {
                    Mem::Clear => self.memory = 0.0,
                    Mem::Add => self.memory += v,
                    Mem::Sub => self.memory -= v,
                    Mem::Recall => return self.set(self.memory),
                }
                (self.typed, self.value) = (None, v);
            }
        }
    }

    fn take(&mut self) -> f64 {
        let v = self.value();
        (self.typed, self.value, self.after_op) = (None, v, false);
        v
    }

    /// Work out what comes before, as far as it binds at least as tightly as `rank`, and with `v` at the end.
    fn reduce(&mut self, mut v: f64, rank: u8) -> f64 {
        while let [.., Part::Num(a), Part::Op(o)] = self.stack[..] {
            // Powers bind to the right.
            if o.rank() < rank || (o.rank() == 3 && rank == 3) {
                break;
            }
            self.stack.truncate(self.stack.len() - 2);
            v = o.run(a, v);
        }
        v
    }

    fn op(&mut self, o: Op) {
        if self.after_op {
            self.stack.pop();
            let Some(Part::Num(a)) = self.stack.pop() else { return };
            self.tape.pop();
            (self.typed, self.value) = (None, a);
        } else {
            self.fresh();
            let v = self.value();
            self.note(v);
        }
        let v = self.take();
        let v = self.reduce(v, o.rank());
        self.stack.extend([Part::Num(v), Part::Op(o)]);
        self.tape.push(Part::Op(o));
        (self.value, self.after_op, self.repeat) = (v, true, None);
    }

    fn equals(&mut self) {
        if self.done || self.stack.is_empty() {
            let v = self.take();
            if let Some((o, b)) = self.repeat {
                self.tape = vec![Part::Num(v), Part::Op(o), Part::Num(b)];
                self.finish(o.run(v, b));
            }
            return;
        }
        // With nothing after the last operation, the number on show is used once more.
        let v = self.take();
        self.note(v);
        if let Some(Part::Op(o)) = self.stack.last() {
            self.repeat = Some((*o, v));
        }
        let mut r = v;
        while !self.stack.is_empty() {
            r = self.reduce(r, 0);
            if let Some(Part::Open) = self.stack.pop() {
                self.tape.push(Part::Close);
            }
        }
        self.finish(r);
    }

    fn finish(&mut self, r: f64) {
        if r.is_finite() {
            self.past.push((self.tape(), r));
            if self.past.len() > 200 {
                self.past.remove(0);
            }
        }
        (self.value, self.done) = (r, true);
    }

    fn apply(&self, f: Do, v: f64) -> f64 {
        let (to, from) = if self.radians { (1.0, 1.0) } else { (std::f64::consts::PI / 180.0, 180.0 / std::f64::consts::PI) };
        // The sine of 180° is nothing at all, whatever the last digits of π say.
        let tidy = |x: f64| if x.abs() < 1e-15 { 0.0 } else { x };
        match f {
            Do::Square => v * v,
            Do::Cube => v * v * v,
            Do::ExpE => v.exp(),
            Do::Exp10 => 10f64.powf(v),
            Do::Inverse => 1.0 / v,
            Do::Sqrt => v.sqrt(),
            Do::Cbrt => v.cbrt(),
            Do::Ln => v.ln(),
            Do::Log => v.log10(),
            Do::Factorial => factorial(v),
            Do::Sin => tidy((v * to).sin()),
            Do::Cos => tidy((v * to).cos()),
            Do::Tan => {
                let c = tidy((v * to).cos());
                if c == 0.0 {
                    f64::NAN
                } else {
                    tidy((v * to).sin()) / c
                }
            }
            Do::Asin => v.asin() * from,
            Do::Acos => v.acos() * from,
            Do::Atan => v.atan() * from,
            Do::Sinh => v.sinh(),
            Do::Cosh => v.cosh(),
            Do::Tanh => v.tanh(),
        }
    }
}

fn factorial(v: f64) -> f64 {
    if v < 0.0 || v.fract() != 0.0 {
        return f64::NAN;
    }
    (1..=v.min(200.0) as u32).fold(1.0, |a, n| a * n as f64)
}

/// A result, as short as it can be said without loss.
pub fn show(v: f64) -> String {
    if !v.is_finite() {
        return if v.is_nan() || v.is_infinite() { "Not a number".into() } else { String::new() };
    }
    if v == 0.0 {
        return "0".into();
    }
    let size = v.abs().log10().floor() as i32;
    // Twelve digits hide the rounding of the last few.
    let k = 10f64.powi(11 - size);
    let r = if k.is_finite() && k != 0.0 { (v * k).round() / k } else { v };
    if !(-9..15).contains(&size) {
        let s = format!("{r:e}");
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        let m: f64 = m.parse().unwrap_or(0.0);
        return format!("{}e{e}", (m * 1e9).round() / 1e9).replace('-', "−");
    }
    let decimals = (11 - size).clamp(0, 15) as usize;
    let s = format!("{r:.decimals$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    group(s)
}

/// Digits in threes, for reading. What has been typed so far is kept as it is, down to a last dot.
fn group(s: &str) -> String {
    let (minus, rest) = s.strip_prefix('-').map_or(("", s), |r| ("−", r));
    let (num, exp) = rest.find('e').map_or((rest, ""), |i| rest.split_at(i));
    let (whole, part) = num.find('.').map_or((num, ""), |i| num.split_at(i));
    let n = whole.len();
    let mut out = String::from(minus);
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out + part + &exp.replace('-', "−")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Press the keys written in `s`: digits, signs, and words for the rest.
    fn run(s: &str) -> Pocket {
        let mut p = Pocket::default();
        for w in s.split(' ') {
            let one = |p: &mut Pocket, c: char| {
                p.press(match c {
                    '0'..='9' => Key::Digit(c as u8 - b'0'),
                    '.' => Key::Dot,
                    '+' => Key::Op(Op::Add),
                    '-' => Key::Op(Op::Sub),
                    '*' => Key::Op(Op::Mul),
                    '/' => Key::Op(Op::Div),
                    '^' => Key::Op(Op::Pow),
                    '=' => Key::Equals,
                    '%' => Key::Percent,
                    '(' => Key::Open,
                    ')' => Key::Close,
                    _ => panic!("{c}"),
                })
            };
            match w {
                "neg" => p.press(Key::Sign),
                "clear" => p.press(Key::Clear),
                "back" => p.press(Key::Back),
                "sqrt" => p.press(Key::Do(Do::Sqrt)),
                "sin" => p.press(Key::Do(Do::Sin)),
                "tan" => p.press(Key::Do(Do::Tan)),
                "fact" => p.press(Key::Do(Do::Factorial)),
                "ee" => p.press(Key::Exp),
                "m+" => p.press(Key::Store(Mem::Add)),
                "mr" => p.press(Key::Store(Mem::Recall)),
                w => w.chars().for_each(|c| one(&mut p, c)),
            }
        }
        p
    }
    fn shown(s: &str) -> String {
        run(s).shown()
    }

    #[test]
    fn sums() {
        assert_eq!(shown("2+3*4="), "14");
        assert_eq!(shown("2*3+4="), "10");
        assert_eq!(shown("8/4/2="), "1");
        assert_eq!(shown("10-4-3="), "3");
        assert_eq!(shown("2^3^2="), "512");
        assert_eq!(shown("0.1+0.2="), "0.3");
        assert_eq!(shown("1/3="), "0.333333333333");
        assert_eq!(shown("1/0="), "Not a number");
        assert_eq!(shown("5+="), "10");
    }

    #[test]
    fn typing() {
        assert_eq!(shown("1234567"), "1,234,567");
        assert_eq!(shown("007"), "7");
        assert_eq!(shown("1.50"), "1.50");
        assert_eq!(shown("1..5"), "1.5");
        assert_eq!(shown("12 neg"), "−12");
        assert_eq!(shown("123 back back"), "1");
        assert_eq!(shown("1 back"), "0");
        assert_eq!(shown("3 ee 5"), "3e5");
        assert_eq!(shown("3 ee 5="), "300,000");
        assert_eq!(shown("9999999999999999999"), "999,999,999,999,999");
    }

    #[test]
    fn what_changes_ones_mind() {
        assert_eq!(shown("5+*3="), "15");
        assert_eq!(shown("2+3 clear 4="), "6");
        assert_eq!(shown("2+3 clear clear 4="), "4");
        assert_eq!(shown("2+3= 7+1="), "8");
        assert_eq!(shown("2+3=+1="), "6");
    }

    #[test]
    fn the_rest() {
        assert_eq!(shown("2+3==="), "11", "pressing = again repeats the last step");
        assert_eq!(shown("200+10%="), "220");
        assert_eq!(shown("50*10%="), "5");
        assert_eq!(shown("2*(3+4)="), "14");
        assert_eq!(shown("2(3+4)="), "14");
        assert_eq!(shown("2*(3+4="), "14", "an open bracket closes by itself");
        assert_eq!(shown("16 sqrt"), "4");
        assert_eq!(shown("30 sin"), "0.5");
        assert_eq!(shown("180 sin"), "0");
        assert_eq!(shown("90 tan"), "Not a number");
        assert_eq!(shown("5 fact"), "120");
        assert_eq!(shown("7 m+ 3 clear mr"), "7");
        assert_eq!(shown("9+16= sqrt"), "5");
    }

    #[test]
    fn very_large_and_very_small() {
        assert_eq!(shown("10^20="), "1e20");
        assert_eq!(shown("1/10^12="), "1e−12");
        assert_eq!(show(123456789012.0), "123,456,789,012");
        assert_eq!(show(-0.5), "−0.5");
    }

    #[test]
    fn what_was_done_can_be_read_back() {
        let p = run("2+3*4= 10/4=");
        assert_eq!(p.past, vec![("2 + 3 × 4".to_string(), 14.0), ("10 ÷ 4".to_string(), 2.5)]);
        assert_eq!(run("2*(3+4)=").tape(), "2 × (3 + 4)");
        assert_eq!(run("2*(3+4").tape(), "2 × (3 + ");
        assert_eq!(run("5+").tape(), "5 + ");
        assert_eq!(run("5+*").tape(), "5 × ");
        assert_eq!(run("2+3==").tape(), "5 + 3");
        assert_eq!(run("5+").waiting(), Some(Op::Add));
    }
}
