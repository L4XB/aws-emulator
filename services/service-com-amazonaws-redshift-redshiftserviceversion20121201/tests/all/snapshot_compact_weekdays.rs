// SPDX-License-Identifier: CC0-1.0

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state::parse_schedule_definition;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// 2024-01-07 was a Sunday. The independent oracle uses only day and minute offsets.
fn sunday() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1704585600)
}

fn check_week(expression: &str, days: &[u64], hour: u64, minute: u64) {
    let origin = sunday();
    let wanted: Vec<_> = (0..6)
        .flat_map(|week| {
            days.iter().map(move |d| {
                origin + Duration::from_secs(((week * 7 + d) * 24 + hour) * 3600 + minute * 60)
            })
        })
        .collect();
    let schedule = parse_schedule_definition(expression).expect("documented compact syntax");
    assert_eq!(
        schedule.upcoming(origin, wanted.len()),
        wanted,
        "{expression}"
    );
}

#[test]
fn compact_weekday_sets_repeat_through_month_boundaries() {
    let names = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
    for mask in 1..128 {
        let days: Vec<u64> = (0..7).filter(|&n| mask & (1 << n) != 0).collect();
        let fields = days
            .iter()
            .map(|&n| names[n as usize])
            .collect::<Vec<_>>()
            .join(",");
        let numbers = days
            .iter()
            .map(|&n| (n + 1).to_string())
            .collect::<Vec<_>>()
            .join(",");
        for list in [fields, numbers] {
            check_week(&format!("cron(15 9 {list})"), &days, 9, 15);
        }
    }
}

#[test]
fn named_ranges_and_rejected_fields_distinguish_weekdays_from_month_dates() {
    check_week("cron(45 22 MON-FRI)", &[1, 2, 3, 4, 5], 22, 45);
    check_week("cron(0 17 SAT,SUN)", &[0, 6], 17, 0);
    check_week("cron(30 12 *)", &[0, 1, 2, 3, 4, 5, 6], 12, 30);
    for invalid in [
        "cron(45 22 17)",
        "cron(45 22 0)",
        "cron(45 22 8)",
        "cron(45 22)",
        "cron(45 22 ? * MON-FRI *)",
        "cron(60 9 MON)",
        "cron(0 24 MON)",
    ] {
        assert!(parse_schedule_definition(invalid).is_err(), "{invalid}");
    }
}
