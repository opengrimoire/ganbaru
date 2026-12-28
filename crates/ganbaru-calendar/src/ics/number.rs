//! Lenient number reading, and number text as jCal (RFC 7265) stores it.

use serde_json::{Number, Value};

/// Largest magnitude below which every integer has an exact double.
pub(super) const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// Reads the leading integer of `text`, ignoring what follows it.
pub(super) fn leading_integer(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let end = digits
        .bytes()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(digits.len());
    if end == 0 {
        return None;
    }
    let value = finite(digits[..end].parse::<f64>().ok()?);
    Some(if negative { -value } else { value })
}

/// Reads the leading decimal number of `text`, ignoring what follows it.
pub(super) fn leading_decimal(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let bytes = text.as_bytes();
    let digits_from = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        at
    };
    let start = usize::from(matches!(bytes.first(), Some(b'-' | b'+')));
    let whole = digits_from(start);
    let mut end = whole;
    let mut digits = whole - start;
    if bytes.get(whole) == Some(&b'.') {
        let fraction = digits_from(whole + 1);
        digits += fraction - whole - 1;
        end = fraction;
    }
    if digits == 0 {
        return None;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'-' | b'+')));
        let exponent = digits_from(end + 1 + sign);
        if exponent > end + 1 + sign {
            end = exponent;
        }
    }
    text[..end].parse::<f64>().ok().map(finite)
}

/// Reads `text` when all of it is one number; blank text is zero.
pub(super) fn whole_number(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        return Some(0.0);
    }
    if !text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'+' | b'-' | b'.' | b'e' | b'E'))
    {
        return None;
    }
    text.parse::<f64>().ok().filter(|value| value.is_finite())
}

fn finite(value: f64) -> f64 {
    value.clamp(f64::MIN, f64::MAX)
}

/// A JSON number that prints whole values without a fraction.
pub(super) fn json_number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() <= MAX_SAFE_INTEGER {
        return Value::from(value as i64);
    }
    Number::from_f64(value).map_or(Value::Null, Value::Number)
}

/// The shortest text of a finite number, with an exponent only for very large or small values.
pub(super) fn number_text(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let magnitude = value.abs();
    if (1e-6..1e21).contains(&magnitude) {
        return format!("{value}");
    }
    let text = format!("{value:e}");
    match text.split_once('e') {
        Some((digits, exponent)) if !exponent.starts_with('-') => format!("{digits}e+{exponent}"),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leading_numbers_ignore_trailing_text() {
        assert_eq!(leading_integer(" 12abc"), Some(12.0));
        assert_eq!(leading_integer("-3.9"), Some(-3.0));
        assert_eq!(leading_integer("+4"), Some(4.0));
        assert_eq!(leading_integer("abc"), None);
        assert_eq!(leading_integer(""), None);
        assert_eq!(leading_decimal("19.4326;x"), Some(19.4326));
        assert_eq!(leading_decimal("-.5"), Some(-0.5));
        assert_eq!(leading_decimal("1e3z"), Some(1000.0));
        assert_eq!(leading_decimal("1e"), Some(1.0));
        assert_eq!(leading_decimal("."), None);
        assert_eq!(leading_decimal("inf"), None);
    }

    #[test]
    fn an_integer_beyond_the_double_range_stays_finite() {
        let digits = "9".repeat(400);
        assert_eq!(leading_integer(&digits), Some(f64::MAX));
        assert_eq!(leading_integer(&format!("-{digits}")), Some(f64::MIN));
    }

    #[test]
    fn whole_numbers_refuse_words() {
        assert_eq!(whole_number(""), Some(0.0));
        assert_eq!(whole_number(" 7 "), Some(7.0));
        assert_eq!(whole_number("1e2"), Some(100.0));
        assert_eq!(whole_number("inf"), None);
        assert_eq!(whole_number("NaN"), None);
        assert_eq!(whole_number("7x"), None);
    }

    #[test]
    fn number_text_matches_json_numbers() {
        assert_eq!(number_text(5.0), "5");
        assert_eq!(number_text(-99.1332), "-99.1332");
        assert_eq!(number_text(1e21), "1e+21");
        assert_eq!(number_text(1.5e-7), "1.5e-7");
        assert_eq!(json_number(5.0).to_string(), "5");
        assert_eq!(json_number(0.5).to_string(), "0.5");
    }
}
