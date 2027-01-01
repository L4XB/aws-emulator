// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the MONTHLY engine patch updates the service publishes.
//!
//! The rule: ElastiCache carries the engines' own patch releases onto the nodes
//! that run them on a monthly cadence, so its published service-update catalog
//! holds one patch update per calendar month of the window it publishes, each
//! named for the month it was released for, each covering every engine the
//! release behind it patched, applying to the engine releases from a version
//! floor onwards, reported as an engine update applied node by node, and each
//! carrying the availability its own dates give it.
//!
//! Every assertion goes over the wire through the same [`Emulator`] harness the
//! rest of this target uses, and the months the table spans are computed from
//! the calendar rather than written down, so no single month is what makes the
//! suite pass: the rows are the month the catalog was read in, the month before
//! it, the month a year back, the oldest month the window covers, and the month
//! just outside it, which is published by nothing.

use std::time::{SystemTime, UNIX_EPOCH};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use chrono::Datelike;
use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::create_available_cluster;
use crate::harness::{params, Emulator, Reply};

/// The first day of the calendar month an instant falls in — the calendar the
/// published months are read on, which is the one the service states them on.
fn month_of(at: SystemTime) -> chrono::NaiveDate {
    chrono::DateTime::<chrono::Utc>::from(at)
        .date_naive()
        .with_day(1)
        .expect("the first day of a month is a date")
}

/// The month `count` months before `month`.
fn months_before(month: chrono::NaiveDate, count: u32) -> chrono::NaiveDate {
    month
        .checked_sub_months(chrono::Months::new(count))
        .expect("the published window is inside the calendar")
}

/// The month `count` months after `month`.
fn months_after(month: chrono::NaiveDate, count: u32) -> chrono::NaiveDate {
    month
        .checked_add_months(chrono::Months::new(count))
        .expect("the published window is inside the calendar")
}

/// The `ServiceUpdateName` the patch update published for `month` carries.
fn patch_update_name(month: chrono::NaiveDate) -> String {
    format!(
        "elasticache-{}-patch-update-{}",
        month.format("%b").to_string().to_lowercase(),
        month.format("%Y%m")
    )
}

/// The instant `month` begins at, in seconds since the epoch.
fn month_start_secs(month: chrono::NaiveDate) -> i64 {
    month
        .and_hms_opt(0, 0, 0)
        .expect("midnight is a time of day")
        .and_utc()
        .timestamp()
}

/// Now, in seconds since the epoch.
fn now_secs() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_secs(),
    )
    .expect("the epoch seconds of now fit in an i64")
}

/// A timestamp the awsQuery serializer rendered, as seconds since the epoch.
fn epoch_secs(case: &str, member: &str, text: &str) -> i64 {
    DateTime::from_str(text, Format::DateTime)
        .or_else(|_| DateTime::from_str(text, Format::EpochSeconds))
        .unwrap_or_else(|err| panic!("case {case}: {member} {text:?} is not a timestamp: {err}"))
        .secs()
}

/// `DescribeServiceUpdates` for one name, which must answer 200.
async fn describe_named(emulator: &Emulator, case: &str, name: &str) -> Reply {
    let reply = emulator
        .call(
            "DescribeServiceUpdates",
            &params(&[("ServiceUpdateName", name)]),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case}: DescribeServiceUpdates({name}) must answer 200, got {} {}",
        reply.status, reply.body
    );
    reply
}

/// One reported member of the single update a named lookup answered with.
fn member<'a>(case: &str, reply: &'a Reply, name: &str) -> &'a str {
    reply
        .all(name)
        .first()
        .copied()
        .unwrap_or_else(|| panic!("case {case}: the reported update carries {name}: {}", reply.body))
}

#[tokio::test]
async fn the_catalog_publishes_one_engine_patch_update_per_month() {
    let emulator = Emulator::new();
    let read_at = now_secs();
    let current = month_of(SystemTime::now());

    // The axis: how many months back the update was published for. The rows
    // span the month the catalog was read in, the month before it, a month a
    // year back (so the window crosses a year end whatever month it is read
    // in), the oldest month the window covers, and the month outside it.
    let published_months = state::PATCH_CATALOG_MONTHS;
    let rows: [(u32, bool); 5] = [
        (0, true),
        (1, true),
        (12, true),
        (published_months - 1, true),
        (published_months, false),
    ];

    for (age, published) in rows {
        let month = months_before(current, age);
        let name = patch_update_name(month);
        let case = format!("{age} month(s) back");
        let reply = emulator
            .call(
                "DescribeServiceUpdates",
                &params(&[("ServiceUpdateName", &name)]),
            )
            .await;
        if !published {
            // A month the window does not cover is published by nothing, so the
            // name resolves to the modelled not-found rather than to an update.
            assert_eq!(
                reply.status, 404,
                "case {case}: {name} is outside the published window, so it must not resolve, \
                 got {} {}",
                reply.status, reply.body
            );
            continue;
        }
        assert_eq!(
            reply.status, 200,
            "case {case}: {name} must be published, got {} {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.all("ServiceUpdateName"),
            vec![name.as_str()],
            "case {case}: the lookup must report that update alone, got {}",
            reply.body
        );

        // The columns the kind of update fixes: it covers the engines one
        // release patches together, it is an engine update, it is applied node
        // by node, and it is taken when the customer asks for it.
        let engines: Vec<&str> = member(&case, &reply, "Engine")
            .split(state::ENGINE_LIST_SEPARATOR)
            .collect();
        assert!(
            engines.len() > 1 && engines.iter().all(|engine| state::ENGINES.contains(engine)),
            "case {case}: {name} must cover several of the engines {:?}, got {:?}",
            state::ENGINES,
            engines
        );
        assert_eq!(
            member(&case, &reply, "ServiceUpdateType"),
            state::SERVICE_UPDATE_TYPE_ENGINE_PATCH,
            "case {case}: {name} must be published as an engine update, got {}",
            reply.body
        );
        let version = member(&case, &reply, "EngineVersion");
        let floor = version.strip_suffix(" and onwards").unwrap_or_else(|| {
            panic!("case {case}: {name} must apply from a version floor, got {version:?}")
        });
        let (engine, major) = floor
            .split_once(' ')
            .unwrap_or_else(|| panic!("case {case}: {name} must name the engine of the floor it \
                                       applies from, got {version:?}"));
        assert!(
            engines.contains(&engine)
                && major
                    .strip_suffix(".x")
                    .is_some_and(|number| number.parse::<u32>().is_ok()),
            "case {case}: {name} must apply from a major version of an engine it covers, got \
             {version:?}"
        );
        assert_eq!(
            member(&case, &reply, "AutoUpdateAfterRecommendedApplyByDate"),
            "false",
            "case {case}: {name} must be applied when it is asked for, got {}",
            reply.body
        );
        assert!(
            member(&case, &reply, "EstimatedUpdateTime").contains("per node"),
            "case {case}: {name} must estimate the time it takes per node, got {:?}",
            member(&case, &reply, "EstimatedUpdateTime")
        );
        assert!(
            ["critical", "important", "medium", "low"]
                .contains(&member(&case, &reply, "ServiceUpdateSeverity")),
            "case {case}: {name} must carry a modelled severity, got {:?}",
            member(&case, &reply, "ServiceUpdateSeverity")
        );

        // The dates: the update is published FOR its month, so its release date
        // is that month's start and its other two dates are whole months out
        // from it — and its status follows from the end date and the clock.
        let release = epoch_secs(
            &case,
            "ServiceUpdateReleaseDate",
            member(&case, &reply, "ServiceUpdateReleaseDate"),
        );
        assert_eq!(
            release,
            month_start_secs(month),
            "case {case}: {name} must be released at the start of the month it is published for"
        );
        let apply_by = epoch_secs(
            &case,
            "ServiceUpdateRecommendedApplyByDate",
            member(&case, &reply, "ServiceUpdateRecommendedApplyByDate"),
        );
        let end = epoch_secs(
            &case,
            "ServiceUpdateEndDate",
            member(&case, &reply, "ServiceUpdateEndDate"),
        );
        assert!(
            release < apply_by && apply_by < end,
            "case {case}: {name} must run release < apply-by < end, got {release} {apply_by} \
             {end}"
        );
        assert_eq!(
            end,
            month_start_secs(months_after(month, state::PATCH_END_MONTHS)),
            "case {case}: {name} must stop being offered a fixed number of months after its \
             release"
        );
        let expected_status = if read_at >= end {
            state::SERVICE_UPDATE_EXPIRED
        } else {
            state::SERVICE_UPDATE_AVAILABLE
        };
        assert_eq!(
            member(&case, &reply, "ServiceUpdateStatus"),
            expected_status,
            "case {case}: {name} ending at {end} must report the status its own dates give it at \
             {read_at}, got {}",
            reply.body
        );
    }
}

#[tokio::test]
async fn the_patch_series_covers_every_month_of_the_window_and_both_statuses() {
    let emulator = Emulator::new();
    let current = month_of(SystemTime::now());
    let listed = emulator.call("DescribeServiceUpdates", &[]).await;
    assert_eq!(
        listed.status, 200,
        "case listed: DescribeServiceUpdates must answer 200, got {} {}",
        listed.status, listed.body
    );
    let names: Vec<&str> = listed.all("ServiceUpdateName");

    // Every month of the window is published exactly once: a cadence with a gap
    // is a month a client finds no update for.
    for age in 0..state::PATCH_CATALOG_MONTHS {
        let name = patch_update_name(months_before(current, age));
        assert_eq!(
            names.iter().filter(|listed| **listed == name).count(),
            1,
            "case {age} month(s) back: the catalog must publish {name} once, got {names:?}"
        );
    }

    // And the window is long enough to hold both availabilities, so a client
    // filtering by either status finds a patch update in it.
    for (status, expected) in [
        (state::SERVICE_UPDATE_AVAILABLE, true),
        (state::SERVICE_UPDATE_EXPIRED, true),
    ] {
        let mut pairs = params(&[("ServiceUpdateStatus.member.1", status)]);
        pairs.push(("MaxRecords".to_string(), "100".to_string()));
        let filtered = emulator.call("DescribeServiceUpdates", &pairs).await;
        assert_eq!(
            filtered.status, 200,
            "case {status}: the filtered describe must answer 200, got {} {}",
            filtered.status, filtered.body
        );
        let patches = filtered
            .all("ServiceUpdateType")
            .into_iter()
            .filter(|reported| *reported == state::SERVICE_UPDATE_TYPE_ENGINE_PATCH)
            .count();
        assert_eq!(
            patches > 0,
            expected,
            "case {status}: the catalog must publish a patch update in that status, got {}",
            filtered.body
        );
    }
}

#[tokio::test]
async fn a_patch_update_is_an_action_on_every_engine_it_covers() {
    let emulator = Emulator::new();
    let current = month_of(SystemTime::now());
    let name = patch_update_name(current);
    let covered: Vec<String> = describe_named(&emulator, "engines", &name)
        .await
        .all("Engine")
        .first()
        .copied()
        .unwrap_or_default()
        .split(state::ENGINE_LIST_SEPARATOR)
        .map(str::to_string)
        .collect();
    assert!(
        covered.len() > 1,
        "case engines: {name} must cover several engines, got {covered:?}"
    );

    // The axis: the engine the resource the update is applied to runs. Every
    // engine the update covers is a target for it; an engine it does not cover
    // is reported as unprocessed, whatever else the request names.
    let uncovered = state::ENGINES
        .into_iter()
        .find(|engine| !covered.iter().any(|named| named == engine))
        .expect("the published engines include one no patch update covers");
    let mut rows: Vec<(String, bool)> = covered
        .iter()
        .map(|engine| (engine.clone(), true))
        .collect();
    rows.push((uncovered.to_string(), false));

    for (engine, processed) in rows {
        let id = format!("patch-{engine}");
        create_available_cluster(&emulator, &id, &[("Engine", &engine)]).await;
        let applied = emulator
            .call(
                "BatchApplyUpdateAction",
                &params(&[
                    ("ServiceUpdateName", &name),
                    ("CacheClusterIds.member.1", &id),
                ]),
            )
            .await;
        assert_eq!(
            applied.status, 200,
            "case {engine}: BatchApplyUpdateAction must answer 200, got {} {}",
            applied.status, applied.body
        );
        let started = applied
            .nodes
            .iter()
            .any(|(path, text)| path.contains("ProcessedUpdateAction/") && *text == id);
        assert_eq!(
            started, processed,
            "case {engine}: applying {name} to a cluster running {engine} must be processed={processed}, \
             got {}",
            applied.body
        );
        // And the report of the actions agrees with the batch call: the pair
        // exists exactly where the update covers the engine.
        let actions = emulator
            .call(
                "DescribeUpdateActions",
                &params(&[("ServiceUpdateName", &name), ("Engine", &engine)]),
            )
            .await;
        assert_eq!(
            actions.status, 200,
            "case {engine}: DescribeUpdateActions must answer 200, got {} {}",
            actions.status, actions.body
        );
        assert_eq!(
            actions.all("CacheClusterId").contains(&id.as_str()),
            processed,
            "case {engine}: DescribeUpdateActions must report the action on {id} exactly where \
             {name} covers {engine}, got {}",
            actions.body
        );
    }
}
