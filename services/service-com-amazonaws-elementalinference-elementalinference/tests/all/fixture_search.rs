// SPDX-License-Identifier: CC0-1.0

//! The `SearchFixtures` DATE WINDOW, end to end over the wire.
//!
//! Cause 5 of
//! `20261022T000233Z-elementalinference-error-contract-and-control-plane-gaps-wrong`
//! is the window rule, so it is pinned here over a table of windows; the catalog a
//! search reports from, its filters and its paging are `fixture_catalog.rs`.
//!
//! The rule: the window runs from `startDate` THROUGH `endDate`, both ends included,
//! and must not cover more than seven days
//! (`SearchFixturesRequest$endDate`: "The window from startDate through endDate must
//! not exceed seven days"); `endDate` omitted searches the `startDate` alone. A window
//! that covers more than seven days, one that ends before it starts, and a date that
//! is not a day in the calendar are each refused with the modelled
//! `ValidationException` (HTTP 400) — the model's `@pattern` `^\d{4}-\d{2}-\d{2}$`
//! admits text that names no day, so the calendar check is the service's.
//!
//! The SPORT rows of every table here are the value set the model declares for
//! `sport`, as this crate renders it from the model snapshot, so a sport the model adds
//! is searched here before a client can be refused one the model admits.

use crate::harness::{call, router};
use serde_json::{json, Value};
use service_com_amazonaws_elementalinference_elementalinference::ops::types::DATA_SOURCE_SPORT_VALUES;
use service_com_amazonaws_elementalinference_elementalinference::state::{
    current_epoch_secs, fixture_date_string, DataSourceSport, MAX_SEARCH_WINDOW_DAYS,
};

/// One row of the window table: the window, and whether the service accepts it.
struct WindowCase {
    label: &'static str,
    start: &'static str,
    end: Option<&'static str>,
    accepted: bool,
}

/// Windows that differ along what the rule generalises over: the number of days the
/// window covers (one, up to the documented bound, one past it and far beyond it), the
/// direction, whether `endDate` is supplied at all, and whether the dates are days
/// that exist — across month ends, a year end and a leap day, so the bound is checked
/// against the calendar rather than against the digits.
fn window_cases() -> Vec<WindowCase> {
    vec![
        WindowCase {
            label: "endDate omitted: the startDate alone",
            start: "2026-03-14",
            end: None,
            accepted: true,
        },
        WindowCase {
            label: "a window of one day",
            start: "2026-03-14",
            end: Some("2026-03-14"),
            accepted: true,
        },
        WindowCase {
            label: "a window of two days",
            start: "2026-03-14",
            end: Some("2026-03-15"),
            accepted: true,
        },
        WindowCase {
            label: "a window of six days",
            start: "2026-03-14",
            end: Some("2026-03-19"),
            accepted: true,
        },
        WindowCase {
            label: "a window of seven days: the documented bound",
            start: "2026-03-14",
            end: Some("2026-03-20"),
            accepted: true,
        },
        WindowCase {
            label: "a window of eight days: one past the bound",
            start: "2026-03-14",
            end: Some("2026-03-21"),
            accepted: false,
        },
        WindowCase {
            label: "a window of twelve days",
            start: "2026-03-14",
            end: Some("2026-03-25"),
            accepted: false,
        },
        WindowCase {
            label: "a month-long window",
            start: "2026-03-14",
            end: Some("2026-04-14"),
            accepted: false,
        },
        WindowCase {
            label: "a window that ends before it starts",
            start: "2026-03-14",
            end: Some("2026-03-13"),
            accepted: false,
        },
        WindowCase {
            label: "six days across a year boundary",
            start: "2025-12-28",
            end: Some("2026-01-02"),
            accepted: true,
        },
        WindowCase {
            label: "seven days across a month boundary: the bound",
            start: "2026-02-26",
            end: Some("2026-03-04"),
            accepted: true,
        },
        WindowCase {
            label: "nine days across a month boundary",
            start: "2026-02-26",
            end: Some("2026-03-06"),
            accepted: false,
        },
        WindowCase {
            label: "a leap day that exists",
            start: "2024-02-29",
            end: Some("2024-03-01"),
            accepted: true,
        },
        WindowCase {
            label: "a leap day that does not exist",
            start: "2026-02-29",
            end: None,
            accepted: false,
        },
        WindowCase {
            label: "a day that no month has",
            start: "2026-02-30",
            end: None,
            accepted: false,
        },
        WindowCase {
            label: "a month that no year has",
            start: "2026-13-01",
            end: None,
            accepted: false,
        },
        WindowCase {
            label: "a day no month has, as the endDate",
            start: "2026-03-14",
            end: Some("2026-03-32"),
            accepted: false,
        },
    ]
}

/// The window rule, over every sport the model declares.
#[tokio::test]
async fn the_search_window_must_not_cover_more_than_seven_days() {
    let router = router();
    assert_eq!(
        MAX_SEARCH_WINDOW_DAYS, 7,
        "the table below is written against the documented seven-day bound, got \
         {MAX_SEARCH_WINDOW_DAYS}"
    );

    // Every value the modelled `DataSourceSport` enum declares, as this crate renders
    // that enum's value set from the model snapshot
    // (`smithy_query(query="shape",shape="DataSourceSport")`).
    for &sport in DATA_SOURCE_SPORT_VALUES {
        for case in window_cases() {
            let label = format!("{} ({sport})", case.label);
            let mut body = json!({"sport": sport, "startDate": case.start});
            if let Some(end) = case.end {
                body["endDate"] = json!(end);
            }
            let (status, answer) = call(&router, "POST", "/v1/fixtures", Some(body)).await;
            if case.accepted {
                assert_eq!(
                    status, 200,
                    "case {label:?}: this window is accepted, got {status} with {answer}"
                );
                assert!(
                    answer["fixtures"].is_array(),
                    "case {label:?}: an accepted search answers with a fixtures list, \
                     got {answer}"
                );
            } else {
                assert_eq!(
                    status, 400,
                    "case {label:?}: this window is refused, got {status} with {answer}"
                );
                assert_eq!(
                    answer["__type"],
                    json!("ValidationException"),
                    "case {label:?}: that refusal is a ValidationException, got {answer}"
                );
                assert_eq!(
                    answer["nextToken"],
                    Value::Null,
                    "case {label:?}: a refused search pages nothing, got {answer}"
                );
            }
        }
    }
}

/// Every value the model declares for `sport` is a sport this service SEARCHES: the
/// request is served and the data source holds that sport's events to report, and the
/// sport the response is about is the one the request asked for.
///
/// The rows are the model's own value set rather than a list written out here, so a
/// value the model declares that the service has no catalog for fails this test instead
/// of reaching a client as a refusal of a value the model admits.
#[tokio::test]
async fn every_sport_the_model_declares_is_searched() {
    let router = router();
    // The day the data source's schedule is built around, so every declared sport has
    // events on it.
    let today = fixture_date_string(current_epoch_secs().div_euclid(86_400))
        .unwrap_or_else(|| panic!("the present day is a real UTC day"));

    for &sport in DATA_SOURCE_SPORT_VALUES {
        assert!(
            DataSourceSport::from_wire(sport).is_some(),
            "case {sport:?}: a value the model declares is a sport of the data source"
        );

        let body = json!({"sport": sport, "startDate": today, "maxResults": 100});
        let (status, answer) = call(&router, "POST", "/v1/fixtures", Some(body)).await;
        assert_eq!(
            status, 200,
            "case {sport:?}: a declared sport is searched, got {status} with {answer}"
        );
        let fixtures = answer["fixtures"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case {sport:?}: fixtures is a list, got {answer}"));
        assert!(
            !fixtures.is_empty(),
            "case {sport:?}: the data source holds this sport's events on {today}, got {answer}"
        );

        // Every reported fixture is one `GetFixture` serves, so a client that searched a
        // declared sport can retrieve what it was handed.
        for fixture in &fixtures {
            let id = fixture["fixtureId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {sport:?}: fixtureId is a string, got {fixture}"));
            let (status, record) =
                call(&router, "GET", &format!("/v1/fixtures/{id}"), None).await;
            assert_eq!(
                status, 200,
                "case {sport:?}: GetFixture serves the reported id {id:?}, got {status} with \
                 {record}"
            );
            assert_eq!(
                record["name"], fixture["name"],
                "case {sport:?}: the retrieved record is the reported fixture, got {record}"
            );
        }
    }
}

/// A value the model does NOT declare is refused at the boundary, and the refusal states
/// the value set the model declares — every value of it, so the stated set cannot fall
/// behind the model.
#[tokio::test]
async fn a_sport_outside_the_modelled_enum_is_refused() {
    let router = router();

    for value in ["cricket", "BASKETBALL", "american football", ""] {
        let body = json!({"sport": value, "startDate": "2026-03-14"});
        let (status, answer) = call(&router, "POST", "/v1/fixtures", Some(body)).await;
        assert_eq!(
            status, 400,
            "case {value:?}: a value outside the enum is refused, got {status} with {answer}"
        );
        assert_eq!(
            answer["__type"],
            json!("ValidationException"),
            "case {value:?}: that refusal is a ValidationException, got {answer}"
        );
        let message = answer["message"]
            .as_str()
            .unwrap_or_else(|| panic!("case {value:?}: the refusal carries a message, got {answer}"));
        for &declared in DATA_SOURCE_SPORT_VALUES {
            assert!(
                message.contains(declared),
                "case {value:?}: the stated value set names the declared sport {declared:?}, \
                 got {message:?}"
            );
        }
    }
}
