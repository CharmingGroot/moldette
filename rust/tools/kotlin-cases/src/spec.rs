//! How `moldette-spec` writes values as JSON. Each line is a kind, the value
//! and its JSON text: `float` with the bits in hexadecimal, `ts` with seconds,
//! nanoseconds and offset, `ip` with `v4` or `v6` and the octets in
//! hexadecimal, and `str` with the UTF-8 bytes in hexadecimal.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use moldette_core::{Timestamp, Value};
use moldette_spec::json::JsonValue;

pub(crate) fn write() {
    for bits in floats() {
        let value = Value::Float(f64::from_bits(bits));
        println!("float\t{bits:016x}\t{}", text(&value));
    }
    for (seconds, nanos, offset) in timestamps() {
        let timestamp = Timestamp::new(seconds, nanos, offset).expect("valid timestamp");
        let value = Value::Timestamp(timestamp);
        println!("ts\t{seconds},{nanos},{offset}\t{}", text(&value));
    }
    for address in addresses() {
        let (version, octets) = match address {
            IpAddr::V4(v4) => ("v4", v4.octets().to_vec()),
            IpAddr::V6(v6) => ("v6", v6.octets().to_vec()),
        };
        println!(
            "ip\t{version}:{}\t{}",
            hex(&octets),
            text(&Value::Ip(address))
        );
    }
    for string in strings() {
        let value = Value::Str(string.as_str().into());
        println!("str\t{}\t{}", hex(string.as_bytes()), text(&value));
    }
}

fn text(value: &Value<'_>) -> String {
    serde_json::to_string(&JsonValue::new(value)).expect("JSON")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A fixed sequence of pseudo-random numbers (SplitMix64).
pub(crate) struct Numbers(pub(crate) u64);

impl Iterator for Numbers {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        Some(z ^ (z >> 31))
    }
}

fn floats() -> Vec<u64> {
    let mut numbers: Vec<f64> = vec![
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.1,
        0.2,
        0.3,
        0.1 + 0.2,
        2.5,
        12.5,
        1.5e300,
        f64::MAX,
        f64::MIN,
        f64::MIN_POSITIVE,
        f64::EPSILON,
        f64::NAN,
        -f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        9_007_199_254_740_991.0,
        9_007_199_254_740_992.0,
        9_007_199_254_740_993.0,
        123_456_789_012_345_680.0,
        1e15,
        1e16,
        1e17,
        1e21,
        1e22,
        1e23,
        2e23,
        1e-4,
        1e-5,
        1e-6,
        1e-7,
        0.000_123_456,
        5e-324,
        1e-323,
        2.225_073_858_507_201e-308,
    ];
    for exponent in -325..=309 {
        numbers.push(format!("1e{exponent}").parse().expect("number"));
        numbers.push(format!("-7e{exponent}").parse().expect("number"));
        numbers.push(format!("1.5e{exponent}").parse().expect("number"));
    }
    for power in -1074..=1023 {
        numbers.push(2f64.powi(power));
    }
    let mut bits: Vec<u64> = numbers.into_iter().map(f64::to_bits).collect();
    let mut random = Numbers(0x6d6f_6c64_6574_7465);
    bits.extend(random.by_ref().take(4000));
    // Subnormals and numbers with few significant digits.
    bits.extend(
        random
            .by_ref()
            .take(500)
            .map(|bits| bits & 0x800f_ffff_ffff_ffff),
    );
    bits.extend(
        random
            .by_ref()
            .take(1000)
            .map(|n| ((n % 100_000) as f64 / 10f64.powi((n >> 32) as i32 % 12)).to_bits()),
    );
    bits
}

fn timestamps() -> Vec<(i64, u32, i32)> {
    const DAY: i64 = 86_400;
    // 0000-01-01T00:00:00Z and 9999-12-31T23:59:59Z.
    const FIRST: i64 = -62_167_219_200;
    const LAST: i64 = 253_402_300_799;
    let mut cases = vec![
        (0, 0, 0),
        (1_794_994_200, 250_000_000, 9 * 3600),
        (1_704_067_200, 1, 0),
        (1_704_067_200, 999_999_999, -5 * 3600 - 30 * 60),
        (1_704_067_200, 100_000_000, 23 * 3600 + 59 * 60),
        (1_704_067_200, 0, -(23 * 3600 + 59 * 60)),
        (1_704_067_200, 0, 23 * 3600 + 59 * 60 + 59),
        (1_704_067_200, 0, 30),
        (1_704_067_200, 0, -60),
        (-1, 999_999_999, 0),
        (-DAY, 0, 3600),
        (FIRST, 0, 0),
        (FIRST, 0, 60),
        (FIRST, 0, -60),
        (FIRST - 1, 0, 0),
        (FIRST - 1, 0, 3600),
        (LAST, 999_999_999, 0),
        (LAST, 0, -3600),
        (LAST + 1, 0, 0),
        (LAST + 1, 0, -60),
        (LAST + 3600, 0, -3600),
        (LAST + 3601, 0, -3600),
        (-377_705_116_800, 0, 0),
        (-377_705_116_801, 0, 0),
        (253_402_387_199, 0, 0),
        (i64::MAX, 0, 0),
        (i64::MIN, 0, 0),
        (i64::MAX, 0, -60),
        (i64::MIN, 0, 60),
    ];
    let mut random = Numbers(0x7469_6d65);
    for _ in 0..300 {
        let seconds = FIRST - 2 * DAY
            + (random.next().expect("number") % (LAST - FIRST + 4 * DAY) as u64) as i64;
        let nanos = match random.next().expect("number") % 3 {
            0 => 0,
            1 => (random.next().expect("number") % 1000) as u32 * 1_000_000,
            _ => (random.next().expect("number") % 1_000_000_000) as u32,
        };
        let offset = (random.next().expect("number") % (2 * 86_399 + 1)) as i32 - 86_399;
        let offset = if offset % 2 == 0 {
            offset / 60 * 60
        } else {
            offset
        };
        cases.push((seconds, nanos, offset));
    }
    cases
}

fn addresses() -> Vec<IpAddr> {
    let mut addresses: Vec<IpAddr> = [
        "0.0.0.0",
        "127.0.0.1",
        "255.255.255.255",
        "10.0.20.3",
        "::",
        "::1",
        "1::",
        "2001:db8::1",
        "2001:db8:0:0:1:0:0:1",
        "2001:0:0:1:0:0:0:1",
        "2001:db8:0:1:1:1:1:1",
        "1:0:1:0:1:0:1:0",
        "0:1:0:1:0:1:0:1",
        "fe80::1:2",
        "ffff::",
        "::ffff:1.2.3.4",
        "::ffff:0.0.0.0",
        "::ffff:ffff:ffff",
        "::1.2.3.4",
        "::fffe:1.2.3.4",
        "0:0:0:0:0:ffff:0:0",
        "64:ff9b::1.2.3.4",
        "1:2:3:4:5:6:7:8",
        "abcd:ef01:2345:6789:abcd:ef01:2345:6789",
        "1:2:3:4:5:6:0:0",
        "0:0:3:4:5:6:7:8",
    ]
    .iter()
    .map(|text| text.parse().expect("address"))
    .collect();
    let mut random = Numbers(0x6970);
    for _ in 0..200 {
        let n = random.next().expect("number");
        let m = random.next().expect("number");
        // Zero some groups so that runs of zeros of every length appear.
        let mut segments = [0u16; 8];
        for (i, segment) in segments.iter_mut().enumerate() {
            if (m >> (i * 3)) & 3 != 0 {
                *segment = (n >> (i * 8)) as u16;
            }
        }
        addresses.push(IpAddr::V6(Ipv6Addr::from(segments)));
        addresses.push(IpAddr::V4(Ipv4Addr::from((n >> 32) as u32)));
    }
    addresses
}

fn strings() -> Vec<String> {
    let mut strings: Vec<String> = (0u32..0x80)
        .map(|code| char::from_u32(code).expect("char").to_string())
        .collect();
    strings.extend(
        [
            "",
            "plain",
            "A-1",
            "quote \" and backslash \\",
            "tab\there",
            "line\nbreak\r\n",
            "\u{7f}\u{80}\u{9f}\u{a0}",
            "é 한글 日本",
            "\u{2028}\u{2029}",
            "\u{feff}bom",
            "😀 \u{10ffff}",
            "</script>",
            "\u{1}\u{1f}",
        ]
        .iter()
        .map(|text| text.to_string()),
    );
    strings
}
