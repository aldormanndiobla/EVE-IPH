//! Number formatting and rounding that mirrors the .NET behaviour the
//! original calculations rely on.

/// Rounds half to even, like VB's `CLng`.
pub fn round_even(value: f64) -> i64 {
    value.round_ties_even() as i64
}

/// `Math.Round(value, 2)`: two decimals, half to even.
pub fn round2(value: f64) -> f64 {
    (value * 100.0).round_ties_even() / 100.0
}

/// Ceiling division for positive quantities.
pub fn div_ceil(value: i64, divisor: i64) -> i64 {
    let divisor = divisor.max(1);
    value / divisor + i64::from(value % divisor > 0)
}

pub fn integer(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if value < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Two decimals with thousands separators.
pub fn isk(value: f64) -> String {
    if !value.is_finite() {
        return "-".into();
    }
    let cents = (value.abs() * 100.0).round();
    let whole = (cents / 100.0).trunc();
    let sign = if value < 0.0 && cents > 0.0 { "-" } else { "" };
    format!("{sign}{}.{:02}", integer(whole as i64), (cents - whole * 100.0) as i64)
}

pub fn duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "-".into();
    }
    let s = seconds.ceil() as i64;
    let (d, h, m, s) = (s / 86400, s % 86400 / 3600, s % 3600 / 60, s % 60);
    if d > 0 { format!("{d}d {h:02}:{m:02}:{s:02}") } else { format!("{h:02}:{m:02}:{s:02}") }
}

/// Appends the run count to an item name, replacing one already there.
pub fn with_runs(name: &str, runs: i64) -> String {
    let base = match name.find('(') {
        Some(i) => name[..i].trim(),
        None => name,
    };
    format!("{base} (Runs: {})", integer(runs))
}

pub fn without_runs(name: &str) -> &str {
    match name.find("(Runs:") {
        Some(i) => name[..i].trim(),
        None => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_matches_dotnet() {
        assert_eq!(round_even(2.5), 2);
        assert_eq!(round_even(3.5), 4);
        assert_eq!(round2(1.005), 1.0);
        assert_eq!(div_ceil(101, 100), 2);
        assert_eq!(div_ceil(100, 100), 1);
        assert_eq!(div_ceil(0, 100), 0);
    }

    #[test]
    fn formats_numbers() {
        assert_eq!(integer(1234567), "1,234,567");
        assert_eq!(integer(-1000), "-1,000");
        assert_eq!(isk(1234.999), "1,235.00");
        assert_eq!(isk(-0.001), "0.00");
        assert_eq!(isk(-1234.5), "-1,234.50");
        assert_eq!(duration(90061.0), "1d 01:01:01");
    }

    #[test]
    fn run_suffix_round_trips() {
        let name = with_runs("Morphite Thing", 1200);
        assert_eq!(name, "Morphite Thing (Runs: 1,200)");
        assert_eq!(with_runs(&name, 3), "Morphite Thing (Runs: 3)");
        assert_eq!(without_runs(&name), "Morphite Thing");
    }
}
