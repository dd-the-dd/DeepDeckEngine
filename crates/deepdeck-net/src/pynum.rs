//! Python's numbers and text: `repr(float)`, `round`, `:g`, `max`/`min`, `crc32`.

/// Python's `max(a, b)`: the first unless the second is larger.
#[inline]
pub fn pymax(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

/// Python's `min(a, b)`: the first unless the second is smaller.
#[inline]
pub fn pymin(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// Python's `max(iterable, key=...)`: the *first* of the largest (`Iterator::max_by` keeps the last).
pub fn first_max<T, K: PartialOrd>(
    items: impl IntoIterator<Item = T>,
    key: impl Fn(&T) -> K,
) -> Option<T> {
    let mut best: Option<(T, K)> = None;
    for item in items {
        let k = key(&item);
        if best.as_ref().is_none_or(|(_, held)| k > *held) {
            best = Some((item, k));
        }
    }
    best.map(|(item, _)| item)
}

/// Python's `min(iterable, key=...)`: the first of the smallest.
pub fn first_min<T, K: PartialOrd>(
    items: impl IntoIterator<Item = T>,
    key: impl Fn(&T) -> K,
) -> Option<T> {
    let mut best: Option<(T, K)> = None;
    for item in items {
        let k = key(&item);
        if best.as_ref().is_none_or(|(_, held)| k < *held) {
            best = Some((item, k));
        }
    }
    best.map(|(item, _)| item)
}

/// Digits and exponent of the shortest text that reads back as `x` (finite, not 0): `d.ddd` × 10^exp.
///
/// Two texts of that length may read back as `x`, as near one as the other: Python takes the even one.
fn shortest(x: f64) -> (String, i32) {
    let x = x.abs();
    let (digits, exp) = split_exponent(&format!("{x:e}"));
    let even = format!("{x:.*e}", digits.len() - 1);
    if even.parse() == Ok(x) {
        split_exponent(&even)
    } else {
        (digits, exp)
    }
}

fn split_exponent(text: &str) -> (String, i32) {
    let (digits, exp) = text.split_once('e').expect("exponent form");
    (digits.replace('.', ""), exp.parse().expect("exponent"))
}

fn laid_out(negative: bool, digits: &str, exp: i32, low: i32, high: i32, point: bool) -> String {
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if exp < low || exp >= high {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if exp < 0 { '-' } else { '+' });
        out.push_str(&format!("{:02}", exp.abs()));
    } else if exp < 0 {
        out.push_str("0.");
        out.push_str(&"0".repeat((-exp - 1) as usize));
        out.push_str(digits);
    } else {
        let whole = exp as usize + 1;
        if digits.len() <= whole {
            out.push_str(digits);
            out.push_str(&"0".repeat(whole - digits.len()));
            if point {
                out.push_str(".0");
            }
        } else {
            out.push_str(&digits[..whole]);
            out.push('.');
            out.push_str(&digits[whole..]);
        }
    }
    out
}

fn special(x: f64) -> Option<&'static str> {
    if x.is_nan() {
        Some("nan")
    } else if x.is_infinite() {
        Some(if x > 0.0 { "inf" } else { "-inf" })
    } else {
        None
    }
}

/// `repr(x)` of a Python float.
pub fn float_repr(x: f64) -> String {
    if let Some(text) = special(x) {
        return text.to_owned();
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0.0" } else { "0.0" }.to_owned();
    }
    let (digits, exp) = shortest(x);
    laid_out(x < 0.0, &digits, exp, -4, 16, true)
}

/// `f"{x:g}"`.
pub fn fmt_g(x: f64) -> String {
    if let Some(text) = special(x) {
        return text.to_owned();
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let (digits, exp) = split_exponent(&format!("{:.5e}", x.abs()));
    let digits = digits.trim_end_matches('0');
    laid_out(
        x < 0.0,
        if digits.is_empty() { "0" } else { digits },
        exp,
        -4,
        6,
        false,
    )
}

/// `f"{x:+g}"`.
pub fn fmt_plus_g(x: f64) -> String {
    let text = fmt_g(x);
    if text.starts_with('-') {
        text
    } else {
        format!("+{text}")
    }
}

/// `round(x, n)` of a Python float: the nearest decimal of the exact binary value, half to even.
pub fn round_to(x: f64, places: usize) -> f64 {
    if !x.is_finite() || (x == x.floor() && x.abs() < 4_503_599_627_370_496.0) {
        return x;
    }
    format!("{x:.places$}").parse().expect("a decimal")
}

/// `round(x)`: an int, half to even.
pub fn round_int(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// `a // b` on ints.
pub fn floor_div(a: i64, b: i64) -> i64 {
    let q = a / b;
    if a % b != 0 && (a < 0) != (b < 0) {
        q - 1
    } else {
        q
    }
}

/// `a % b` on ints (the sign of `b`).
pub fn modulo(a: i64, b: i64) -> i64 {
    a - floor_div(a, b) * b
}

/// `a // b` on floats.
pub fn floor_div_f(a: f64, b: f64) -> f64 {
    let rest = a % b;
    let mut div = (a - rest) / b;
    if rest != 0.0 && (b < 0.0) != (rest < 0.0) {
        div -= 1.0;
    }
    if div == 0.0 {
        return 0.0_f64.copysign(a / b);
    }
    let floor = div.floor();
    if div - floor > 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// `zlib.crc32(data)`.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// `repr(text)` of a Python str.
pub fn str_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (0x7f..=0xa0).contains(&(c as u32)) || c as u32 == 0xad => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// A str as `json.dumps` writes it (`ensure_ascii`, the default).
pub fn json_str(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
    out
}
