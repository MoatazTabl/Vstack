//! Days as people name them, in local time.

use std::ops::Range;

use rusqlite::{Connection, params};

use crate::Result;

/// From Sunday on, as `fold` leaves them.
const WEEKDAYS: [&[&str]; 7] = [
    &["sunday", "الاحد"],
    &["monday", "الاثنين", "الاتنين"],
    &["tuesday", "الثلاثاء", "الثلاثا", "التلات"],
    &["wednesday", "الاربعاء", "الاربعا", "الاربع"],
    &["thursday", "الخميس"],
    &["friday", "الجمعه"],
    &["saturday", "السبت"],
];

/// The seconds of the day that a folded word stands for, or none if it doesn't. A weekday is the last one that
/// is over.
pub(crate) fn day(db: &Connection, word: &str, now: i64) -> Result<Option<Range<i64>>> {
    let days_ago = match word {
        "today" | "اليوم" | "النهارده" => 0,
        "yesterday" | "امبارح" | "امس" => 1,
        _ => match WEEKDAYS.iter().position(|names| names.contains(&word)) {
            Some(weekday) => {
                let today: i64 = db
                    .prepare_cached("SELECT strftime('%w', ?, 'unixepoch', 'localtime') + 0")?
                    .query_row([now], |row| row.get(0))?;
                (today - weekday as i64 + 6) % 7 + 1
            }
            None => return Ok(None),
        },
    };
    Ok(Some(start(db, now, days_ago)?..start(db, now, days_ago - 1)?))
}

/// The first second of a day. Not every day has a midnight: in Egypt, summer time starts at that moment. So
/// this looks for the first second with that date.
fn start(db: &Connection, now: i64, days_ago: i64) -> Result<i64> {
    let (date, near): (String, i64) = db
        .prepare_cached(
            "SELECT day, strftime('%s', day) + 0
             FROM (SELECT date(?, 'unixepoch', 'localtime', -?2 || ' days') AS day)",
        )?
        .query_row(params![now, days_ago], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let mut is_later = db.prepare_cached("SELECT date(?, 'unixepoch', 'localtime') >= ?")?;
    // Nowhere is the local time more than 14 hours away.
    let (mut before, mut after) = (near - 86_400, near + 86_400);
    while after - before > 1 {
        let middle = (before + after) / 2;
        if is_later.query_row(params![middle, date], |row| row.get(0))? {
            after = middle;
        } else {
            before = middle;
        }
    }
    Ok(after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    const ZONE: &str = "VSTACK_TEST_ZONE";

    /// The time zone belongs to the whole process, so each has one of its own.
    #[cfg(unix)]
    #[test]
    fn knows_the_days_of_a_time_zone() {
        let zones = ["Africa/Cairo", "America/New_York", "Pacific/Kiritimati", "UTC"];
        let tests = zones.map(|zone| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "days::tests::in_a_time_zone", "--nocapture"])
                .envs([("TZ", zone), (ZONE, zone)])
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        });
        for test in tests {
            let test = test.wait_with_output().unwrap();
            let told = String::from_utf8_lossy(&test.stdout);
            assert!(test.status.success() && told.contains("1 passed"), "{told}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn in_a_time_zone() {
        let Ok(zone) = std::env::var(ZONE) else { return };
        let db = Connection::open_in_memory().unwrap();
        let day = |word: &str, now: i64| super::day(&db, word, now).unwrap().unwrap();
        let date = |time: i64| -> String {
            db.query_row("SELECT date(?, 'unixepoch', 'localtime')", [time], |row| row.get(0)).unwrap()
        };
        let hours = |range: &Range<i64>| (range.end - range.start) / 3600;
        // Every few hours of a year.
        let mut lengths = std::collections::BTreeSet::new();
        for now in (1_767_225_600..1_798_761_600).step_by(5 * 3600 + 7) {
            let (today, yesterday) = (day("today", now), day("yesterday", now));
            assert!(today.contains(&now), "{now}");
            assert_eq!(yesterday.end, today.start);
            assert_ne!(date(today.start - 1), date(today.start));
            assert_eq!(date(today.start), date(today.end - 1));
            assert_eq!(date(yesterday.start), date(yesterday.end - 1));
            lengths.insert(hours(&today));
        }
        match zone.as_str() {
            "Africa/Cairo" => {
                assert_eq!(lengths.into_iter().collect::<Vec<_>>(), [23, 24, 25]);
                // Friday, 24 April 2026 starts at 1:00.
                let friday = day("friday", 1_777_129_200);
                assert_eq!((date(friday.start), hours(&friday)), ("2026-04-24".into(), 23));
            }
            "America/New_York" => assert_eq!(lengths.into_iter().collect::<Vec<_>>(), [23, 24, 25]),
            _ => assert_eq!(lengths.into_iter().collect::<Vec<_>>(), [24]),
        }
    }

    #[test]
    fn a_weekday_is_the_last_one_that_is_over() {
        let db = Connection::open_in_memory().unwrap();
        let day = |word: &str, now: i64| super::day(&db, word, now).unwrap();
        let now = 1_782_000_000;
        let yesterday = day("yesterday", now).unwrap();
        let mut starts = Vec::new();
        for names in WEEKDAYS {
            let found: Vec<_> = names.iter().map(|name| day(name, now).unwrap()).collect();
            assert!(found.iter().all(|range| *range == found[0]), "{names:?}");
            starts.push(found[0].start);
        }
        starts.sort_unstable();
        assert_eq!(starts[6], yesterday.start);
        assert!(starts.is_sorted_by(|a, b| a < b), "seven different days");
        assert!((6 * 86_400..8 * 86_400).contains(&(yesterday.start - starts[0] + 7200)));
        assert_eq!(day("sun", now), None);
        assert_eq!(day("", now), None);
    }
}
