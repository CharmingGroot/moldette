//! Timestamps written in RFC 3339, such as `2024-01-01T09:00:00+09:00`.

use moldette_core::Timestamp;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Reads an RFC 3339 timestamp with the offset it is written in, or `None`
/// for any other text.
pub fn parse(text: &str) -> Option<Timestamp> {
    let time = OffsetDateTime::parse(text, &Rfc3339).ok()?;
    Timestamp::new(
        time.unix_timestamp(),
        time.nanosecond(),
        time.offset().whole_seconds(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rfc3339_with_its_offset() {
        assert_eq!(
            parse("2024-01-01T09:00:00.5+09:00"),
            Timestamp::new(1_704_067_200, 500_000_000, 9 * 60 * 60)
        );
        assert_eq!(
            parse("2024-01-01T00:00:00Z"),
            Timestamp::new(1_704_067_200, 0, 0)
        );
        for text in ["2024-01-01", "2024-01-01T00:00:00", "1704067200", ""] {
            assert_eq!(parse(text), None, "{text:?}");
        }
    }
}
