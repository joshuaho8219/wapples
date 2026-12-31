//! Inline calculator and unit conversion for Search. Returns `None` for anything that is not
//! clearly arithmetic, so ordinary queries never turn into surprise maths.

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub value: f64,
    pub text: String,
    /// What was computed, e.g. "10 km in miles".
    pub label: String,
}

pub fn evaluate(q: &str) -> Option<Answer> {
    let q = q.trim().trim_start_matches('=').trim();
    if q.is_empty() || q.len() > 200 {
        return None;
    }
    if let Some(a) = convert(q) {
        return Some(a);
    }
    if !q.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let toks = lex(q)?;
    // A bare number, or a number with a sign, is not a calculation worth showing.
    if toks.len() < 2 || (toks.len() == 2 && matches!(toks[0], Tok::Op('-' | '+'))) {
        return None;
    }
    let mut p = Parser { t: &toks, i: 0 };
    let v = p.expr()?;
    if p.i != toks.len() || !v.is_finite() {
        return None;
    }
    Some(Answer { value: v, text: format_number(v), label: q.to_string() })
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Op(char),
    Func(Func),
    Of,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Func {
    Sqrt,
    Sin,
    Cos,
    Tan,
    Ln,
    Log,
    Abs,
    Round,
}

fn lex(s: &str) -> Option<Vec<Tok>> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        match ch {
            ' ' => i += 1,
            '0'..='9' | '.' => {
                let st = i;
                while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.' || is_thousands_comma(&c, i)) {
                    i += 1;
                }
                if i + 1 < c.len()
                    && (c[i] == 'e' || c[i] == 'E')
                    && (c[i + 1].is_ascii_digit() || (c[i + 1] == '-' && c.get(i + 2).is_some_and(|d| d.is_ascii_digit())))
                {
                    i += 2;
                    while i < c.len() && c[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let t: String = c[st..i].iter().filter(|x| **x != ',').collect();
                out.push(Tok::Num(t.parse().ok()?));
            }
            '+' | '-' | '/' | '^' | '%' | '(' | ')' => {
                out.push(Tok::Op(ch));
                i += 1;
            }
            '*' if c.get(i + 1) == Some(&'*') => {
                out.push(Tok::Op('^'));
                i += 2;
            }
            '*' | '×' | '·' => {
                out.push(Tok::Op('*'));
                i += 1;
            }
            '÷' => {
                out.push(Tok::Op('/'));
                i += 1;
            }
            '−' => {
                out.push(Tok::Op('-'));
                i += 1;
            }
            'a'..='z' | 'A'..='Z' | 'π' | '√' => {
                let st = i;
                i += 1;
                while i < c.len() && c[i].is_ascii_alphabetic() && c[st].is_ascii_alphabetic() {
                    i += 1;
                }
                let w: String = c[st..i].iter().collect::<String>().to_ascii_lowercase();
                out.push(match w.as_str() {
                    "pi" | "π" => Tok::Num(std::f64::consts::PI),
                    "e" => Tok::Num(std::f64::consts::E),
                    "sqrt" | "√" => Tok::Func(Func::Sqrt),
                    "sin" => Tok::Func(Func::Sin),
                    "cos" => Tok::Func(Func::Cos),
                    "tan" => Tok::Func(Func::Tan),
                    "ln" => Tok::Func(Func::Ln),
                    "log" => Tok::Func(Func::Log),
                    "abs" => Tok::Func(Func::Abs),
                    "round" => Tok::Func(Func::Round),
                    "of" => Tok::Of,
                    "x" => Tok::Op('*'),
                    _ => return None,
                });
            }
            _ => return None,
        }
    }
    Some(out)
}

fn is_thousands_comma(c: &[char], i: usize) -> bool {
    c[i] == ',' && i > 0 && c[i - 1].is_ascii_digit() && (1..=3).all(|k| c.get(i + k).is_some_and(|d| d.is_ascii_digit()))
}

struct Parser<'a> {
    t: &'a [Tok],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(&Tok::Op(c)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        loop {
            let sign = if self.eat('+') {
                1.0
            } else if self.eat('-') {
                -1.0
            } else {
                return Some(v);
            };
            let start = self.i;
            let r = self.term()?;
            // "200 + 10%" means ten percent of 200.
            let pct = self.i - start == 2 && self.t[self.i - 1] == Tok::Op('%');
            v += sign * if pct { v * r } else { r };
        }
    }
    fn term(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        loop {
            if self.eat('*') {
                v *= self.power()?;
            } else if self.eat('/') {
                v /= self.power()?;
            } else if self.peek() == Some(&Tok::Of) {
                self.i += 1;
                v *= self.power()?;
            } else if matches!(self.peek(), Some(Tok::Op('(') | Tok::Func(_) | Tok::Num(_)))
                && matches!(self.t[self.i - 1], Tok::Op(')') | Tok::Num(_))
            {
                v *= self.power()?;
            } else {
                return Some(v);
            }
        }
    }
    fn power(&mut self) -> Option<f64> {
        if self.eat('-') {
            return Some(-self.power()?);
        }
        if self.eat('+') {
            return self.power();
        }
        let b = self.postfix()?;
        if self.eat('^') {
            return Some(b.powf(self.power()?));
        }
        Some(b)
    }
    fn postfix(&mut self) -> Option<f64> {
        let mut v = self.atom()?;
        while self.eat('%') {
            v /= 100.0;
        }
        Some(v)
    }
    fn atom(&mut self) -> Option<f64> {
        match self.peek()?.clone() {
            Tok::Num(n) => {
                self.i += 1;
                Some(n)
            }
            Tok::Op('(') => {
                self.i += 1;
                let v = self.expr()?;
                // An unclosed bracket at the end is fine while someone is still typing.
                if !self.eat(')') && self.i != self.t.len() {
                    return None;
                }
                Some(v)
            }
            Tok::Func(f) => {
                self.i += 1;
                let a = self.postfix()?;
                Some(match f {
                    Func::Sqrt => a.sqrt(),
                    Func::Sin => a.sin(),
                    Func::Cos => a.cos(),
                    Func::Tan => a.tan(),
                    Func::Ln => a.ln(),
                    Func::Log => a.log10(),
                    Func::Abs => a.abs(),
                    Func::Round => a.round(),
                })
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Dim {
    Length,
    Mass,
    Temp,
    Data,
    Time,
    Volume,
    Speed,
    Area,
}

/// (names, dimension, factor to base unit, offset to base unit)
const UNITS: &[(&[&str], Dim, f64, f64)] = &[
    (&["mm", "millimeter", "millimeters", "millimetre", "millimetres"], Dim::Length, 0.001, 0.0),
    (&["cm", "centimeter", "centimeters", "centimetre", "centimetres"], Dim::Length, 0.01, 0.0),
    (&["m", "meter", "meters", "metre", "metres"], Dim::Length, 1.0, 0.0),
    (&["km", "kilometer", "kilometers", "kilometre", "kilometres"], Dim::Length, 1000.0, 0.0),
    (&["in", "inch", "inches"], Dim::Length, 0.0254, 0.0),
    (&["ft", "foot", "feet"], Dim::Length, 0.3048, 0.0),
    (&["yd", "yard", "yards"], Dim::Length, 0.9144, 0.0),
    (&["mi", "mile", "miles"], Dim::Length, 1609.344, 0.0),
    (&["mg", "milligram", "milligrams"], Dim::Mass, 1e-6, 0.0),
    (&["g", "gram", "grams"], Dim::Mass, 0.001, 0.0),
    (&["kg", "kilogram", "kilograms", "kilo", "kilos"], Dim::Mass, 1.0, 0.0),
    (&["oz", "ounce", "ounces"], Dim::Mass, 0.028349523125, 0.0),
    (&["lb", "lbs", "pound", "pounds"], Dim::Mass, 0.45359237, 0.0),
    (&["st", "stone"], Dim::Mass, 6.35029318, 0.0),
    (&["c", "°c", "celsius"], Dim::Temp, 1.0, 273.15),
    (&["f", "°f", "fahrenheit"], Dim::Temp, 5.0 / 9.0, 459.67 * 5.0 / 9.0),
    (&["k", "kelvin"], Dim::Temp, 1.0, 0.0),
    (&["b", "byte", "bytes"], Dim::Data, 1.0, 0.0),
    (&["kb", "kilobyte", "kilobytes"], Dim::Data, 1e3, 0.0),
    (&["mb", "megabyte", "megabytes"], Dim::Data, 1e6, 0.0),
    (&["gb", "gigabyte", "gigabytes"], Dim::Data, 1e9, 0.0),
    (&["tb", "terabyte", "terabytes"], Dim::Data, 1e12, 0.0),
    (&["kib"], Dim::Data, 1024.0, 0.0),
    (&["mib"], Dim::Data, 1048576.0, 0.0),
    (&["gib"], Dim::Data, 1073741824.0, 0.0),
    (&["tib"], Dim::Data, 1099511627776.0, 0.0),
    (&["ms", "millisecond", "milliseconds"], Dim::Time, 0.001, 0.0),
    (&["s", "sec", "secs", "second", "seconds"], Dim::Time, 1.0, 0.0),
    (&["min", "mins", "minute", "minutes"], Dim::Time, 60.0, 0.0),
    (&["h", "hr", "hrs", "hour", "hours"], Dim::Time, 3600.0, 0.0),
    (&["day", "days"], Dim::Time, 86400.0, 0.0),
    (&["week", "weeks"], Dim::Time, 604800.0, 0.0),
    (&["ml", "milliliter", "milliliters", "millilitre", "millilitres"], Dim::Volume, 0.001, 0.0),
    (&["l", "liter", "liters", "litre", "litres"], Dim::Volume, 1.0, 0.0),
    (&["cup", "cups"], Dim::Volume, 0.2365882365, 0.0),
    (&["tbsp"], Dim::Volume, 0.01478676478125, 0.0),
    (&["tsp"], Dim::Volume, 0.00492892159375, 0.0),
    (&["pt", "pint", "pints"], Dim::Volume, 0.473176473, 0.0),
    (&["gal", "gallon", "gallons"], Dim::Volume, 3.785411784, 0.0),
    (&["floz"], Dim::Volume, 0.0295735295625, 0.0),
    (&["mph"], Dim::Speed, 0.44704, 0.0),
    (&["kmh", "kph", "km/h"], Dim::Speed, 1.0 / 3.6, 0.0),
    (&["m/s", "mps"], Dim::Speed, 1.0, 0.0),
    (&["knot", "knots"], Dim::Speed, 0.514444, 0.0),
    (&["sqm", "m2"], Dim::Area, 1.0, 0.0),
    (&["sqft", "ft2"], Dim::Area, 0.09290304, 0.0),
    (&["acre", "acres"], Dim::Area, 4046.8564224, 0.0),
    (&["hectare", "hectares", "ha"], Dim::Area, 10000.0, 0.0),
];

fn unit(name: &str) -> Option<&'static (&'static [&'static str], Dim, f64, f64)> {
    let n = name.trim().to_lowercase();
    UNITS.iter().find(|u| u.0.contains(&n.as_str()))
}

fn convert(q: &str) -> Option<Answer> {
    let low = q.to_lowercase();
    // Split on the last separator, so "5 in to cm" reads the first "in" as inches.
    let (left, right) = [" to ", " in ", " as ", " = "]
        .iter()
        .filter_map(|s| low.rfind(s).map(|i| (i, s.len())))
        .max_by_key(|(i, _)| *i)
        .map(|(i, n)| (&low[..i], &low[i + n..]))?;
    let left = left.trim();
    let split = left.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | ' ')))?;
    let n: f64 = left[..split].trim().replace([',', ' '], "").parse().ok()?;
    let (from, to) = (unit(&left[split..])?, unit(right)?);
    if from.1 != to.1 {
        return None;
    }
    let v = (n * from.2 + from.3 - to.3) / to.2;
    let v = if (v - v.round()).abs() < 1e-9 { v.round() } else { v };
    Some(Answer { value: v, text: format!("{} {}", format_number(round_sig(v, 7)), pretty_unit(to)), label: q.to_string() })
}

fn pretty_unit(u: &(&[&str], Dim, f64, f64)) -> String {
    match u.0[0] {
        "c" => "°C".into(),
        "f" => "°F".into(),
        "k" => "K".into(),
        s if u.1 == Dim::Data => {
            if s == "b" {
                "bytes".into()
            } else if s.ends_with("ib") {
                format!("{}iB", s[..1].to_uppercase())
            } else {
                s.to_uppercase()
            }
        }
        s => s.into(),
    }
}

fn round_sig(v: f64, sig: i32) -> f64 {
    if v == 0.0 {
        return 0.0;
    }
    let m = 10f64.powi(sig - 1 - v.abs().log10().floor() as i32);
    (v * m).round() / m
}

/// Up to ten significant digits, thousands separators, no trailing zeros.
pub fn format_number(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.abs() >= 1e15 || v.abs() < 1e-6 {
        let s = format!("{:.6e}", v);
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        return format!("{}e{}", m.trim_end_matches('0').trim_end_matches('.'), e);
    }
    let r = round_sig(v, 12);
    let digits = (12 - 1 - r.abs().log10().floor() as i32).clamp(0, 10) as usize;
    let s = format!("{:.*}", digits, r.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let frac = frac.trim_end_matches('0');
    let sign = if v < 0.0 { "-" } else { "" };
    if frac.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped}.{frac}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(q: &str) -> String {
        evaluate(q).map(|a| a.text).unwrap_or_else(|| "-".into())
    }

    #[test]
    fn arithmetic() {
        assert_eq!(t("2+2*3"), "8");
        assert_eq!(t("(1+2)^3"), "27");
        assert_eq!(t("2^3^2"), "512");
        assert_eq!(t("-2^2"), "-4");
        assert_eq!(t("0.1+0.2"), "0.3");
        assert_eq!(t("1,234,567*2"), "2,469,134");
        assert_eq!(t("sqrt(16)+pi*0"), "4");
        assert_eq!(t("2(3+4)"), "14");
        assert_eq!(t("12 x 12"), "144");
        assert_eq!(t("7 ÷ 2"), "3.5");
        assert_eq!(t("5*(2+3"), "25");
        assert_eq!(t("1.5e3+1"), "1,501");
    }

    #[test]
    fn percentages() {
        assert_eq!(t("15% of 80"), "12");
        assert_eq!(t("200+10%"), "220");
        assert_eq!(t("200-10%"), "180");
        assert_eq!(t("50*10%"), "5");
    }

    #[test]
    fn conversions() {
        assert_eq!(t("10 km in miles"), "6.213712 mi");
        assert_eq!(t("72f to c"), "22.22222 °C");
        assert_eq!(t("100 c in f"), "212 °F");
        assert_eq!(t("5 in to cm"), "12.7 cm");
        assert_eq!(t("5 gb in mb"), "5,000 MB");
        assert_eq!(t("1 gib to mib"), "1,024 MiB");
        assert_eq!(t("90 min to hours"), "1.5 h");
        assert_eq!(t("5 kg to miles"), "-");
    }

    #[test]
    fn leaves_ordinary_searches_alone() {
        for q in ["notepad", "photoshop 2024", "42", "-5", "7-zip", "", "e", "pi", "1/0", "readme.md", "3d viewer", "log"] {
            assert_eq!(evaluate(q), None, "{q}");
        }
    }
}
