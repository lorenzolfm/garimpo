pub const CRON_EXPRESSION_MAX_LEN: usize = 128;
pub const CRON_MIN_INTERVAL_MINUTES: u8 = 5;

const _: () = assert!(CRON_EXPRESSION_MAX_LEN > 0);
const _: () = assert!(CRON_MIN_INTERVAL_MINUTES >= 1 && CRON_MIN_INTERVAL_MINUTES <= 60);

const DAYS_IN_MONTH_LEAP: [u8; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
const NEXT_AFTER_YEARS_MAX: i32 = 8;

const _: () = assert!(NEXT_AFTER_YEARS_MAX >= 8);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CronDateTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

const fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn weekday_sun0(year: i32, month: u8, day: u8) -> u8 {
    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let adjusted_year = if month < 3 { year - 1 } else { year };
    let index = usize::from(month - 1);
    let raw = (adjusted_year + adjusted_year / 4 - adjusted_year / 100
        + adjusted_year / 400
        + OFFSETS[index]
        + i32::from(day))
    .rem_euclid(7);
    u8::try_from(raw).unwrap_or_else(|_| unreachable!("rem_euclid(7) is in 0..=6"))
}

fn next_set_bit_u64(mask: u64, from: u8, max: u8) -> Option<u8> {
    (from..=max).find(|&value| (mask & (1_u64 << value)) != 0)
}

fn next_set_bit_u32(mask: u32, from: u8, max: u8) -> Option<u8> {
    (from..=max).find(|&value| (mask & (1_u32 << value)) != 0)
}

fn next_set_bit_u16(mask: u16, from: u8, max: u8) -> Option<u8> {
    (from..=max).find(|&value| (mask & (1_u16 << value)) != 0)
}

fn advance_one_minute(dt: CronDateTime) -> Option<CronDateTime> {
    let mut year = dt.year;
    let mut month = dt.month;
    let mut day = dt.day;
    let mut hour = dt.hour;
    let mut minute = dt.minute + 1;
    if minute >= 60 {
        minute = 0;
        hour += 1;
        if hour >= 24 {
            hour = 0;
            day += 1;
            let max_day = days_in_month(year, month);
            if day > max_day {
                day = 1;
                month += 1;
                if month > 12 {
                    month = 1;
                    year = year.checked_add(1)?;
                }
            }
        }
    }
    Some(CronDateTime { year, month, day, hour, minute })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CronParseError {
    TooLong { bytes: usize, max: usize },
    InvalidWhitespace,
    WrongFieldCount { found: usize },
    InvalidField { field: &'static str, reason: &'static str },
    ImpossibleDate,
}

impl std::fmt::Display for CronParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLong { bytes, max } => {
                write!(formatter, "cron expression is {bytes} bytes, exceeding maximum {max}")
            },
            Self::InvalidWhitespace => formatter.write_str(
                "cron expression must not contain leading/trailing or control whitespace",
            ),
            Self::WrongFieldCount { found } => {
                write!(formatter, "expected 5 POSIX cron fields, found {found}")
            },
            Self::InvalidField { field, reason } => {
                write!(formatter, "invalid {field} field: {reason}")
            },
            Self::ImpossibleDate => {
                formatter.write_str("cron expression matches no valid calendar date")
            },
        }
    }
}

impl std::error::Error for CronParseError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CronExpression {
    minutes: u64,
    hours: u32,
    days_of_month: u32,
    months: u16,
    days_of_week: u8,
    dom_restricted: bool,
    dow_restricted: bool,
}

impl CronExpression {
    pub fn parse(input: &str) -> Result<Self, CronParseError> {
        if input.len() > CRON_EXPRESSION_MAX_LEN {
            return Err(CronParseError::TooLong {
                bytes: input.len(),
                max: CRON_EXPRESSION_MAX_LEN,
            });
        }
        if input.is_empty()
            || input.starts_with(char::is_whitespace)
            || input.ends_with(char::is_whitespace)
            || input.bytes().any(|byte| byte.is_ascii_control() || byte == b'\t')
        {
            return Err(CronParseError::InvalidWhitespace);
        }

        let mut parts = input.split(' ').filter(|part| !part.is_empty());
        let Some(minute_raw) = parts.next() else {
            return Err(CronParseError::WrongFieldCount { found: 0 });
        };
        let Some(hour_raw) = parts.next() else {
            return Err(CronParseError::WrongFieldCount { found: 1 });
        };
        let Some(day_of_month_raw) = parts.next() else {
            return Err(CronParseError::WrongFieldCount { found: 2 });
        };
        let Some(month_raw) = parts.next() else {
            return Err(CronParseError::WrongFieldCount { found: 3 });
        };
        let Some(weekday_raw) = parts.next() else {
            return Err(CronParseError::WrongFieldCount { found: 4 });
        };
        let extra = parts.count();
        if extra > 0 {
            return Err(CronParseError::WrongFieldCount { found: 5 + extra });
        }

        let minutes = parse_field_u64(minute_raw, "minute", 0, 59, parse_number)?;
        let hours_u64 = parse_field_u64(hour_raw, "hour", 0, 23, parse_number)?;
        let day_of_month_bits =
            parse_field_u64(day_of_month_raw, "day-of-month", 1, 31, parse_number)?;
        let months_u64 = parse_field_u64(month_raw, "month", 1, 12, parse_month_value)?;
        let weekday_bits = parse_field_u64(weekday_raw, "day-of-week", 0, 7, parse_weekday_value)?;

        let hours = u32::try_from(hours_u64)
            .unwrap_or_else(|_| unreachable!("hour bits 0..=23 fit in u32"));
        let days_of_month = u32::try_from(day_of_month_bits)
            .unwrap_or_else(|_| unreachable!("day-of-month bits 1..=31 fit in u32"));
        let months = u16::try_from(months_u64)
            .unwrap_or_else(|_| unreachable!("month bits 1..=12 fit in u16"));
        let mut days_of_week_bits = weekday_bits & 0b0111_1111;
        if (weekday_bits & (1_u64 << 7)) != 0 {
            days_of_week_bits |= 1_u64 << 0;
        }
        let days_of_week = u8::try_from(days_of_week_bits)
            .unwrap_or_else(|_| unreachable!("weekday bits 0..=6 fit in u8"));

        let expr = Self {
            minutes,
            hours,
            days_of_month,
            months,
            days_of_week,
            dom_restricted: day_of_month_raw != "*",
            dow_restricted: weekday_raw != "*",
        };

        if !expr.has_any_valid_calendar_date() {
            return Err(CronParseError::ImpossibleDate);
        }

        Ok(expr)
    }

    #[must_use]
    pub const fn matches(
        &self,
        minute: u8,
        hour: u8,
        day: u8,
        month: u8,
        weekday_sun0: u8,
    ) -> bool {
        if minute > 59 || hour > 23 || day < 1 || day > 31 || month < 1 || month > 12 {
            return false;
        }
        let weekday = weekday_sun0 % 7;
        if (self.minutes & (1_u64 << minute)) == 0 {
            return false;
        }
        if (self.hours & (1_u32 << hour)) == 0 {
            return false;
        }
        if (self.months & (1_u16 << month)) == 0 {
            return false;
        }
        let day_of_month_match = (self.days_of_month & (1_u32 << day)) != 0;
        let weekday_match = (self.days_of_week & (1_u8 << weekday)) != 0;
        if self.dom_restricted && self.dow_restricted {
            day_of_month_match || weekday_match
        } else {
            day_of_month_match && weekday_match
        }
    }

    #[must_use]
    pub fn next_after(&self, after: CronDateTime) -> Option<CronDateTime> {
        if after.month < 1
            || after.month > 12
            || after.day < 1
            || after.day > days_in_month(after.year, after.month)
            || after.hour > 23
            || after.minute > 59
        {
            return None;
        }
        let max_year = after.year.checked_add(NEXT_AFTER_YEARS_MAX)?;
        let mut cur = advance_one_minute(after)?;
        while cur.year <= max_year {
            if (self.months & (1_u16 << cur.month)) == 0 {
                if let Some(next_month) = next_set_bit_u16(self.months, cur.month + 1, 12) {
                    cur.month = next_month;
                } else {
                    cur.year = cur.year.checked_add(1)?;
                    cur.month = next_set_bit_u16(self.months, 1, 12)?;
                }
                cur.day = 1;
                cur.hour = 0;
                cur.minute = 0;
                continue;
            }
            let max_day = days_in_month(cur.year, cur.month);
            if cur.day > max_day {
                cur.day = 1;
                cur.hour = 0;
                cur.minute = 0;
                cur.month += 1;
                if cur.month > 12 {
                    cur.month = 1;
                    cur.year = cur.year.checked_add(1)?;
                }
                continue;
            }
            if !self.matches_date(cur.year, cur.month, cur.day) {
                cur.day += 1;
                cur.hour = 0;
                cur.minute = 0;
                continue;
            }
            if let Some(next_hour) = next_set_bit_u32(self.hours, cur.hour, 23) {
                if next_hour != cur.hour {
                    cur.hour = next_hour;
                    cur.minute = 0;
                }
            } else {
                cur.day += 1;
                cur.hour = 0;
                cur.minute = 0;
                continue;
            }
            if let Some(next_minute) = next_set_bit_u64(self.minutes, cur.minute, 59) {
                cur.minute = next_minute;
                return Some(cur);
            }
            cur.hour += 1;
            cur.minute = 0;
            if cur.hour >= 24 {
                cur.hour = 0;
                cur.day += 1;
            }
        }
        None
    }

    fn matches_date(&self, year: i32, month: u8, day: u8) -> bool {
        let day_of_month_match = (self.days_of_month & (1_u32 << day)) != 0;
        let weekday = weekday_sun0(year, month, day);
        let weekday_match = (self.days_of_week & (1_u8 << weekday)) != 0;
        if self.dom_restricted && self.dow_restricted {
            day_of_month_match || weekday_match
        } else {
            day_of_month_match && weekday_match
        }
    }

    #[must_use]
    pub fn has_min_interval(&self, min_minutes: u8) -> bool {
        assert!((1..=60).contains(&min_minutes));
        let mut first_min: Option<u8> = None;
        let mut prev_min: Option<u8> = None;
        for minute in 0_u8..60_u8 {
            if (self.minutes & (1_u64 << minute)) != 0 {
                if first_min.is_none() {
                    first_min = Some(minute);
                }
                if let Some(previous) = prev_min
                    && minute - previous < min_minutes
                {
                    return false;
                }
                prev_min = Some(minute);
            }
        }
        let (Some(first), Some(last)) = (first_min, prev_min) else {
            return false;
        };
        let wrap_gap = (60_u8 - last) + first;
        if wrap_gap >= min_minutes {
            return true;
        }
        for hour in 0_u8..23_u8 {
            if (self.hours & (1_u32 << hour)) != 0 && (self.hours & (1_u32 << (hour + 1))) != 0 {
                return false;
            }
        }
        let midnight_adjacent = (self.hours & (1_u32 << 23)) != 0 && (self.hours & 1_u32) != 0;
        !(midnight_adjacent && self.can_match_consecutive_days())
    }

    fn has_any_valid_calendar_date(&self) -> bool {
        if self.dow_restricted {
            return self.months != 0 && self.days_of_week != 0;
        }
        self.has_any_valid_day_of_month()
    }

    fn has_any_valid_day_of_month(&self) -> bool {
        for (index, &max_day) in DAYS_IN_MONTH_LEAP.iter().enumerate() {
            let month =
                u8::try_from(index + 1).unwrap_or_else(|_| unreachable!("1..=12 fits in u8"));
            if (self.months & (1_u16 << month)) == 0 {
                continue;
            }
            for day in 1_u8..=max_day {
                if (self.days_of_month & (1_u32 << day)) != 0 {
                    return true;
                }
            }
        }
        false
    }

    fn can_match_consecutive_days(&self) -> bool {
        if !self.dom_restricted && !self.dow_restricted {
            return true;
        }
        if self.dom_restricted && self.dow_restricted && self.has_any_valid_day_of_month() {
            return true;
        }
        if self.dow_restricted {
            for day in 0_u8..7_u8 {
                let next = (day + 1) % 7;
                if (self.days_of_week & (1_u8 << day)) != 0
                    && (self.days_of_week & (1_u8 << next)) != 0
                {
                    return true;
                }
            }
        }
        if self.dom_restricted {
            let mut prev_matched = false;
            for (index, &max_day) in DAYS_IN_MONTH_LEAP.iter().enumerate() {
                let month =
                    u8::try_from(index + 1).unwrap_or_else(|_| unreachable!("1..=12 fits in u8"));
                let month_active = (self.months & (1_u16 << month)) != 0;
                for day in 1_u8..=max_day {
                    let matched = month_active && (self.days_of_month & (1_u32 << day)) != 0;
                    if matched && prev_matched {
                        return true;
                    }
                    prev_matched = matched;
                }
            }
            let dec31 =
                (self.months & (1_u16 << 12)) != 0 && (self.days_of_month & (1_u32 << 31)) != 0;
            let jan1 =
                (self.months & (1_u16 << 1)) != 0 && (self.days_of_month & (1_u32 << 1)) != 0;
            if dec31 && jan1 {
                return true;
            }
            let feb28 =
                (self.months & (1_u16 << 2)) != 0 && (self.days_of_month & (1_u32 << 28)) != 0;
            let mar1 =
                (self.months & (1_u16 << 3)) != 0 && (self.days_of_month & (1_u32 << 1)) != 0;
            if feb28 && mar1 {
                return true;
            }
        }
        false
    }
}

fn parse_field_u64(
    raw: &str,
    field: &'static str,
    min: u8,
    max: u8,
    parse_atom: fn(&str) -> Option<u8>,
) -> Result<u64, CronParseError> {
    if raw.is_empty() {
        return Err(CronParseError::InvalidField { field, reason: "field is empty" });
    }
    let mut mask = 0_u64;
    for segment in raw.split(',') {
        if segment.is_empty() {
            return Err(CronParseError::InvalidField { field, reason: "empty list item" });
        }
        let (base, step) = match segment.split_once('/') {
            Some((left, step_raw)) => {
                if step_raw.contains('/') {
                    return Err(CronParseError::InvalidField {
                        field,
                        reason: "multiple step separators",
                    });
                }
                let step = parse_number(step_raw)
                    .ok_or(CronParseError::InvalidField { field, reason: "invalid step value" })?;
                if step == 0 {
                    return Err(CronParseError::InvalidField {
                        field,
                        reason: "step must be at least 1",
                    });
                }
                (left, step)
            },
            None => (segment, 1_u8),
        };

        let (start, end) = if base == "*" {
            (min, max)
        } else if let Some((left, right)) = base.split_once('-') {
            if right.contains('-') {
                return Err(CronParseError::InvalidField { field, reason: "invalid range syntax" });
            }
            let start = parse_atom(left)
                .ok_or(CronParseError::InvalidField { field, reason: "invalid range start" })?;
            let end = parse_atom(right)
                .ok_or(CronParseError::InvalidField { field, reason: "invalid range end" })?;
            if start < min || start > max || end < min || end > max || start > end {
                return Err(CronParseError::InvalidField { field, reason: "range out of bounds" });
            }
            (start, end)
        } else {
            let value = parse_atom(base)
                .ok_or(CronParseError::InvalidField { field, reason: "invalid value" })?;
            if value < min || value > max {
                return Err(CronParseError::InvalidField { field, reason: "value out of bounds" });
            }
            if segment.contains('/') { (value, max) } else { (value, value) }
        };

        let mut current = start;
        loop {
            mask |= 1_u64 << current;
            let Some(next) = current.checked_add(step) else {
                break;
            };
            if next > end {
                break;
            }
            current = next;
        }
    }
    if mask == 0 {
        return Err(CronParseError::InvalidField { field, reason: "matches no values" });
    }
    Ok(mask)
}

fn parse_number(raw: &str) -> Option<u8> {
    if raw.is_empty() || raw.len() > 2 || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u8>().ok()
}

fn parse_month_value(raw: &str) -> Option<u8> {
    if let Some(number) = parse_number(raw) {
        return Some(number);
    }
    match raw.to_ascii_uppercase().as_str() {
        "JAN" => Some(1),
        "FEB" => Some(2),
        "MAR" => Some(3),
        "APR" => Some(4),
        "MAY" => Some(5),
        "JUN" => Some(6),
        "JUL" => Some(7),
        "AUG" => Some(8),
        "SEP" => Some(9),
        "OCT" => Some(10),
        "NOV" => Some(11),
        "DEC" => Some(12),
        _ => None,
    }
}

fn parse_weekday_value(raw: &str) -> Option<u8> {
    if let Some(number) = parse_number(raw) {
        return Some(number);
    }
    match raw.to_ascii_uppercase().as_str() {
        "SUN" => Some(0),
        "MON" => Some(1),
        "TUE" => Some(2),
        "WED" => Some(3),
        "THU" => Some(4),
        "FRI" => Some(5),
        "SAT" => Some(6),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_weekly_cron_and_matches_monday_morning() {
        let expr = crate::cron::CronExpression::parse("0 6 * * 1").unwrap();
        assert!(expr.has_min_interval(crate::cron::CRON_MIN_INTERVAL_MINUTES));
        assert!(expr.matches(0, 6, 19, 12, 1));
        assert!(!expr.matches(1, 6, 19, 12, 1));
        assert!(!expr.matches(0, 7, 19, 12, 1));
        assert!(!expr.matches(0, 6, 20, 12, 2));
    }

    #[test]
    fn supports_named_months_weekdays_and_sunday_as_zero_or_seven() {
        let sunday_seven = crate::cron::CronExpression::parse("15 2 * JAN,DEC 7").unwrap();
        assert!(sunday_seven.matches(15, 2, 1, 1, 0));
        assert!(sunday_seven.matches(15, 2, 25, 12, 0));
        assert!(!sunday_seven.matches(15, 2, 1, 2, 0));

        let named = crate::cron::CronExpression::parse("30 4 * feb mon-fri").unwrap();
        assert!(named.matches(30, 4, 10, 2, 1));
        assert!(named.matches(30, 4, 14, 2, 5));
        assert!(!named.matches(30, 4, 15, 2, 6));
    }

    #[test]
    fn enforces_posix_or_semantics_when_both_dom_and_dow_are_restricted() {
        let expr = crate::cron::CronExpression::parse("0 0 15 * 1").unwrap();
        assert!(expr.matches(0, 0, 15, 6, 4));
        assert!(expr.matches(0, 0, 10, 6, 1));
        assert!(!expr.matches(0, 0, 10, 6, 4));
    }

    #[test]
    fn enforces_minimum_five_minute_interval() {
        assert!(!crate::cron::CronExpression::parse("* * * * *").unwrap().has_min_interval(5));
        assert!(!crate::cron::CronExpression::parse("*/2 * * * *").unwrap().has_min_interval(5));
        assert!(!crate::cron::CronExpression::parse("*/4 * * * *").unwrap().has_min_interval(5));
        assert!(crate::cron::CronExpression::parse("*/5 * * * *").unwrap().has_min_interval(5));
        assert!(!crate::cron::CronExpression::parse("0,3 * * * *").unwrap().has_min_interval(5));
        assert!(crate::cron::CronExpression::parse("0,5 * * * *").unwrap().has_min_interval(5));
        assert!(!crate::cron::CronExpression::parse("1,58 * * * *").unwrap().has_min_interval(5));
        assert!(crate::cron::CronExpression::parse("1,58 0 * * *").unwrap().has_min_interval(5));
        assert!(
            !crate::cron::CronExpression::parse("1,58 0,23 * * *").unwrap().has_min_interval(5)
        );
        assert!(crate::cron::CronExpression::parse("1,58 0,23 * * 1").unwrap().has_min_interval(5));
    }

    #[test]
    fn enforces_the_minimum_interval_across_midnight_on_adjacent_dates() {
        for adjacent in [
            "1,58 0,23 15 * 1",
            "1,58 0,23 29 2 1",
            "1,58 0,23 1,28 2,3 *",
            "1,58 0,23 1,31 1,12 *",
            "1,58 0,23 * * 0,6",
        ] {
            let expr = crate::cron::CronExpression::parse(adjacent).unwrap();
            assert!(!expr.has_min_interval(5), "{adjacent}");
        }
        for apart in ["1,58 0,23 15 * *", "1,58 0,23 1,28 3 *", "1,58 0,23 31 2 1"] {
            let expr = crate::cron::CronExpression::parse(apart).unwrap();
            assert!(expr.has_min_interval(5), "{apart}");
        }
    }

    #[test]
    fn rejects_malformed_and_impossible_expressions() {
        assert!(crate::cron::CronExpression::parse("").is_err());
        assert!(crate::cron::CronExpression::parse("0 6 * *").is_err());
        assert!(crate::cron::CronExpression::parse("0 6 * * * *").is_err());
        assert!(crate::cron::CronExpression::parse("60 6 * * *").is_err());
        assert!(crate::cron::CronExpression::parse("0 24 * * *").is_err());
        assert!(crate::cron::CronExpression::parse("0 0 0 * *").is_err());
        assert!(crate::cron::CronExpression::parse("0 0 * 13 *").is_err());
        assert!(crate::cron::CronExpression::parse("0 0 * * 8").is_err());
        assert!(crate::cron::CronExpression::parse("*/0 * * * *").is_err());
        assert!(crate::cron::CronExpression::parse("10-5 * * * *").is_err());
        assert!(crate::cron::CronExpression::parse("0 0 31 2 *").is_err());
        assert!(crate::cron::CronExpression::parse(" 0 6 * * 1").is_err());
        assert!(crate::cron::CronExpression::parse("0\t6 * * 1").is_err());
    }

    #[test]
    fn computes_next_after_for_weekly_daily_leap_day_and_posix_or_rules() {
        let weekly = crate::cron::CronExpression::parse("0 6 * * 1").unwrap();
        let sunday =
            crate::cron::CronDateTime { year: 2026, month: 12, day: 20, hour: 16, minute: 0 };
        assert_eq!(
            weekly.next_after(sunday),
            Some(crate::cron::CronDateTime { year: 2026, month: 12, day: 21, hour: 6, minute: 0 })
        );
        let exact_monday =
            crate::cron::CronDateTime { year: 2026, month: 12, day: 21, hour: 6, minute: 0 };
        assert_eq!(
            weekly.next_after(exact_monday),
            Some(crate::cron::CronDateTime { year: 2026, month: 12, day: 28, hour: 6, minute: 0 })
        );

        let year_rollover = crate::cron::CronExpression::parse("15 0 1 1 *").unwrap();
        let nye =
            crate::cron::CronDateTime { year: 2026, month: 12, day: 31, hour: 23, minute: 59 };
        assert_eq!(
            year_rollover.next_after(nye),
            Some(crate::cron::CronDateTime { year: 2027, month: 1, day: 1, hour: 0, minute: 15 })
        );

        let leap_day = crate::cron::CronExpression::parse("30 4 29 2 *").unwrap();
        assert_eq!(
            leap_day.next_after(sunday),
            Some(crate::cron::CronDateTime { year: 2028, month: 2, day: 29, hour: 4, minute: 30 })
        );

        let dom_or_dow = crate::cron::CronExpression::parse("0 0 15 * 1").unwrap();
        let dec13 =
            crate::cron::CronDateTime { year: 2026, month: 12, day: 13, hour: 12, minute: 0 };
        assert_eq!(
            dom_or_dow.next_after(dec13),
            Some(crate::cron::CronDateTime { year: 2026, month: 12, day: 14, hour: 0, minute: 0 })
        );
        assert_eq!(
            dom_or_dow.next_after(crate::cron::CronDateTime {
                year: 2026,
                month: 12,
                day: 14,
                hour: 0,
                minute: 0
            }),
            Some(crate::cron::CronDateTime { year: 2026, month: 12, day: 15, hour: 0, minute: 0 })
        );
    }
}
