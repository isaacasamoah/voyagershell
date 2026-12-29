const MINUTE_MS: u64 = 60_000;
const DAY_MS: u64 = 86_400_000;

pub(super) fn month(at_ms: u64) -> String {
    let (year, month, _) = date(at_ms);
    format!("{year:04}-{month:02}")
}

pub(super) fn minute(at_ms: u64) -> String {
    let (year, month, day) = date(at_ms);
    let minutes = at_ms % DAY_MS / MINUTE_MS;
    let (hour, minute) = (minutes / 60, minutes % 60);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

fn date(at_ms: u64) -> (u64, u64, u64) {
    let days = at_ms / DAY_MS + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * from_march + 2) / 5 + 1;
    let month = if from_march < 10 {
        from_march + 3
    } else {
        from_march - 9
    };
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::{minute, month};

    #[test]
    fn a_time_is_told_in_utc_to_the_minute_and_filed_under_its_month() {
        for (at_ms, told) in [
            (0, "1970-01-01 00:00 UTC"),
            (1_798_761_599_999, "2026-12-31 23:59 UTC"),
            (1_798_761_600_000, "2027-01-01 00:00 UTC"),
            (1_835_481_599_999, "2028-02-29 23:59 UTC"),
            (1_835_481_600_000, "2028-03-01 00:00 UTC"),
        ] {
            assert_eq!(minute(at_ms), told);
            assert_eq!(month(at_ms), told[..7], "{at_ms}");
        }
    }
}
