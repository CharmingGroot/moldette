#![no_main]

use libfuzzer_sys::fuzz_target;
use moldette::framing::{FramerBuilder, InvalidBytes};

fuzz_target!(|data: &[u8]| {
    let Some((&split, input)) = data.split_first() else {
        return;
    };
    let chunk = usize::from(split % 16) + 1;
    let invalid_bytes = if split & 0x10 == 0 {
        InvalidBytes::Error
    } else {
        InvalidBytes::Replace
    };
    let encoding = [
        "utf-8",
        "utf-16le",
        "windows-1253",
        "gb18030",
        "big5",
        "iso-2022-jp",
        "shift_jis",
        "euc-kr",
    ][usize::from(split >> 5)];
    let builders = [
        FramerBuilder::lines(),
        FramerBuilder::multiline(r"^\S").expect("valid pattern"),
        FramerBuilder::json(),
    ];
    for builder in builders {
        let mut framer = builder
            .max_record_len(4096)
            .invalid_bytes(invalid_bytes)
            .encoding(encoding)
            .expect("supported label")
            .build();
        let mut emit = |record: &str| {
            let _ = record.len();
        };
        let pushed = input
            .chunks(chunk)
            .all(|part| framer.push(part, &mut emit).is_ok());
        if pushed {
            let _ = framer.finish(&mut emit);
        }
    }
});
