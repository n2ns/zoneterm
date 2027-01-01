//! The timestamps of clients, such as `2027-01-07T10:00:00.5+00:00`.

/// Unix seconds, or `None` for anything else than a date, a time and a zone.
pub(super) fn parse(text: &str) -> Option<u64> {
    let number = |range| {
        text.get::<std::ops::Range<usize>>(range)?
            .parse::<i64>()
            .ok()
    };
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    let zone = text
        .get(19..)?
        .trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match zone {
        "Z" => 0,
        _ => {
            let sign = match zone.get(..1)? {
                "+" => 1,
                "-" => -1,
                _ => return None,
            };
            let hours: i64 = zone.get(1..3)?.parse().ok()?;
            let minutes: i64 = zone.get(4..6)?.parse().ok()?;
            sign * (hours * 3600 + minutes * 60)
        }
    };
    // Days since 1970-01-01, counting years from March so that a leap day ends them.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719468;
    u64::try_from(days * 86400 + hour * 3600 + minute * 60 + second - offset).ok()
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn parses_client_timestamps() {
        assert_eq!(parse("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse("2027-01-07T10:00:00+00:00"), Some(1_799_316_000));
        assert_eq!(
            parse("2027-01-07T18:00:00.123456+08:00"),
            Some(1_799_316_000)
        );
        assert_eq!(parse("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        assert_eq!(parse("2027-01-07"), None);
        assert_eq!(parse("soon"), None);
    }
}
