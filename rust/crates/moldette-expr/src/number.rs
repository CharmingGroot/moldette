use moldette_core::Timestamp;

use crate::node::Rounding;

/// The first double from which every double is an integer.
const INTEGERS_FROM: f64 = 9_007_199_254_740_992.0;

/// Two to the 63rd power, the first double above the range of an `int`.
const INT_END: f64 = 9_223_372_036_854_775_808.0;

/// The nanoseconds of a second.
const NANOS: i128 = 1_000_000_000;

/// The integer equal to `value`, when it is in the range of an `int`.
pub(crate) fn to_int(value: f64) -> Option<i64> {
    (value.fract() == 0.0 && (-INT_END..INT_END).contains(&value)).then_some(value as i64)
}

/// `value` without a fraction, when it is in the range of an `int`.
pub(crate) fn to_integer(value: f64, rounding: Rounding) -> Option<i64> {
    to_int(match rounding {
        Rounding::Nearest => value.round(),
        Rounding::Down => value.floor(),
        Rounding::Up => value.ceil(),
    })
}

/// The double closest to the seconds from `from` to `to`.
pub(crate) fn seconds_between(from: Timestamp, to: Timestamp) -> f64 {
    let nanos = |time: Timestamp| i128::from(time.seconds()) * NANOS + i128::from(time.nanos());
    let difference = nanos(to) - nanos(from);
    if difference % NANOS == 0 {
        return (difference / NANOS) as f64;
    }
    let closest = difference as f64 / NANOS as f64;
    if closest.abs() < INTEGERS_FROM / NANOS as f64 {
        return closest;
    }
    let sign = if difference < 0 { "-" } else { "" };
    let (seconds, nanos) = (difference / NANOS, (difference % NANOS).abs());
    let text = format!("{sign}{}.{nanos:09}", seconds.abs());
    text.parse().unwrap_or(closest)
}

/// `base` raised to `exponent`, when the result is a number. The algorithm
/// is the same on every platform, which that of the standard library is not.
pub(crate) fn power(base: f64, exponent: f64) -> Option<f64> {
    let value = libm::pow(base, exponent);
    value.is_finite().then_some(value)
}

/// The text of a float in a response (`syntax/values.md`).
pub(crate) fn float_text(value: f64) -> String {
    let scientific = shortest(value);
    let Some((mantissa, exponent)) = scientific.split_once('e') else {
        return scientific;
    };
    let exponent: i32 = exponent.parse().unwrap_or_default();
    if !(-5..=15).contains(&exponent) {
        return format!("{mantissa}e{exponent:+}");
    }
    let digits = mantissa.trim_start_matches('-').replace('.', "");
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let leading = usize::try_from(-exponent).unwrap_or_default();
    let padded = "0".repeat(leading) + &digits;
    let whole = usize::try_from(exponent).unwrap_or_default() + 1;
    let (whole, fraction) = match padded.split_at_checked(whole) {
        Some((whole, fraction)) if !fraction.is_empty() => (whole.to_owned(), fraction),
        _ => (format!("{padded:0<whole$}"), "0"),
    };
    format!("{sign}{whole}.{fraction}")
}

/// The fewest digits that read back as `value`, the closest ones, with an even
/// last digit at a tie, such as `-1.25e-7`.
fn shortest(value: f64) -> String {
    let shortest = format!("{value:e}");
    let digits = shortest.bytes().take_while(|byte| *byte != b'e');
    let places = digits.skip_while(|byte| *byte != b'.').skip(1).count();
    let closest = format!("{value:.places$e}");
    if closest.parse() == Ok(value) {
        closest
    } else {
        shortest
    }
}

/// The exact value of `value` rounded to `digits` decimal places, a tie away
/// from zero. Zero is positive.
pub(crate) fn round(value: f64, digits: usize) -> f64 {
    let magnitude = value.abs();
    if magnitude >= INTEGERS_FROM {
        return value;
    }
    let text = match tie(magnitude, digits) {
        Some(tie) => up_from_tie(tie),
        None => format!("{magnitude:.digits$}"),
    };
    let rounded = text.parse().unwrap_or(magnitude);
    if value < 0.0 && rounded != 0.0 {
        -rounded
    } else {
        rounded
    }
}

/// The exact decimal text of `value` when it ends in a 5 one place after
/// `digits`. Such a value has at most `digits + 1` binary places.
fn tie(value: f64, digits: usize) -> Option<String> {
    let places = i32::try_from(digits + 1).ok()?;
    if (value * 2f64.powi(places)).fract() != 0.0 {
        return None;
    }
    let exact = format!("{value:.*}", digits + 1);
    exact.ends_with('5').then_some(exact)
}

fn up_from_tie(mut text: String) -> String {
    text.pop();
    let mut digits: Vec<char> = text.chars().collect();
    for digit in digits.iter_mut().rev() {
        match digit {
            '.' => {}
            '9' => *digit = '0',
            _ => {
                *digit =
                    char::from_digit(digit.to_digit(10).unwrap_or_default() + 1, 10).unwrap_or('0');
                return digits.into_iter().collect();
            }
        }
    }
    digits.insert(0, '1');
    digits.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A xorshift generator, so that the numbers are the same in every run.
    fn numbers(count: usize) -> impl Iterator<Item = u64> {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        std::iter::repeat_with(move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        })
        .take(count)
    }

    /// Rounds the whole decimal expansion, which has at most 1,074 places.
    fn round_exactly(value: f64, digits: usize) -> f64 {
        let mut text = format!("{:.1080}", value.abs());
        let end = text.find('.').map_or(text.len(), |dot| dot + 1 + digits);
        let is_up = text.as_bytes()[end] >= b'5';
        text.truncate(end);
        let text = if is_up { up_from_tie(text + "5") } else { text };
        let rounded: f64 = text.parse().expect("a number");
        if value < 0.0 && rounded != 0.0 {
            -rounded
        } else {
            rounded
        }
    }

    #[test]
    fn rounds_like_the_exact_decimal_expansion() {
        for (i, bits) in numbers(20_000).enumerate() {
            let digits = i % 16;
            let cents = (bits % 10_000_000) as f64 / 1000.0;
            let eighths = (bits % 100_000) as f64 / 2f64.powi((i % 20) as i32);
            for value in [cents, -cents, eighths, -eighths, f64::from_bits(bits)] {
                if value.is_finite() {
                    assert_eq!(
                        round(value, digits).to_bits(),
                        round_exactly(value, digits).to_bits(),
                        "round({value:?}, {digits})"
                    );
                }
            }
        }
    }

    #[test]
    fn rounds_to_an_integer_like_to_no_decimal_places() {
        for (i, bits) in numbers(20_000).enumerate() {
            let halves = (bits % 1_000_000) as f64 / 2.0;
            let near = f64::from_bits(halves.to_bits() - (i % 2) as u64);
            for value in [halves, -halves, near, -near, f64::from_bits(bits)] {
                let expected = to_int(round(value, 0));
                assert_eq!(to_integer(value, Rounding::Nearest), expected, "{value:?}");
            }
        }
    }

    #[test]
    fn gives_the_closest_double_to_a_time() {
        let mut state = numbers(60_000);
        let mut next = || state.next().expect("enough numbers");
        for i in 0..20_000 {
            let range = [100, 10_000_000, 400_000_000_000][i % 3];
            let (seconds, nanos) = (next() % range, next() % 1_000_000_000);
            let time = |seconds: u64, nanos: u64| {
                Timestamp::new(seconds as i64, nanos as u32, 0).expect("a time")
            };
            let (from, to) = (time(0, 0), time(seconds, nanos));
            let expected: f64 = format!("{seconds}.{nanos:09}").parse().expect("a number");
            assert_eq!(seconds_between(from, to), expected);
            assert_eq!(seconds_between(to, from), -expected);
        }
    }

    #[test]
    fn raises_to_a_power() {
        assert_eq!(power(2.0, 10.0), Some(1024.0));
        assert_eq!(power(0.0, 0.0), Some(1.0));
        assert_eq!(power(1.1, 10.0), Some(2.593_742_460_100_002_3));
        assert_eq!(power(-8.0, 0.5), None);
        assert_eq!(power(0.0, -1.0), None);
        assert_eq!(power(10.0, 400.0), None);
        for bits in numbers(20_000) {
            let value = (bits % 1_000_000_007) as f64 / 7.0;
            assert_eq!(power(value, 1.0), Some(value));
            assert_eq!(power(value, 2.0), Some(value * value));
            assert_eq!(power(value, 0.5), Some(value.sqrt()));
        }
    }

    #[test]
    fn writes_floats_as_responses_do() {
        let fixed = [
            0.0,
            -0.0,
            1.0,
            1e15,
            1e16,
            1e-5,
            1e-6,
            123_456.789,
            1.5e300,
            f64::MIN_POSITIVE,
            5e-324,
        ];
        let random = numbers(100_000).flat_map(|bits| {
            let near = (bits % 1_000_000_007) as f64 * 10f64.powi((bits % 37) as i32 - 18);
            let tie = (bits >> 11) as f64 / 8.0;
            [f64::from_bits(bits), near, tie, -tie]
        });
        for value in fixed.into_iter().chain(random) {
            if value.is_finite() {
                let response = serde_json::to_string(&value).expect("a finite float");
                assert_eq!(float_text(value), response);
            }
        }
    }

    #[test]
    fn converts_integral_floats_in_range() {
        assert_eq!(to_int(-0.0), Some(0));
        assert_eq!(to_int(-INT_END), Some(i64::MIN));
        assert_eq!(to_int(INT_END), None);
        assert_eq!(to_int(0.5), None);
        assert_eq!(to_int(f64::NAN), None);
    }
}
