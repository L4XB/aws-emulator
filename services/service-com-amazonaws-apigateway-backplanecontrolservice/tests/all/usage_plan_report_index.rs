// SPDX-License-Identifier: CC0-1.0

//! What a read of a usage plan's usage data is INDEXED by: the API keys that HOLD usage data
//! over the interval asked about.
//!
//! The RULE under test: **the usage data a plan reports is "the usage data, as daily logs of
//! used and remaining quotas, over the specified time interval indexed over the API keys in a
//! usage plan" (`Usage$items`), so a key is indexed once a record of its usage exists over
//! those days — a request the data plane counted for it, or a grant of a remaining quota made
//! to it — and a key the plan merely METERS, with neither, is indexed by nothing.** The index
//! is therefore how a caller learns which keys have usage data in the interval, and a plan
//! none of whose keys holds any reports the empty index.
//!
//! Why it matters: a client that iterates the map, or tests membership of a key id, is
//! answering "which of my keys has usage data over these days". A report that indexes every
//! association hands such a client a daily log for a key that has sent nothing and been
//! granted nothing, so metering dashboards and quota-governance tooling cannot tell a key
//! with no record apart from one recorded as having used none of its quota — and the grant
//! that is supposed to CREATE the day's entry appears to change one that already existed.
//!
//! The rows differ along what the rule generalises over: how the record came into being (a
//! counted request, a grant, a request the quota refused, nothing at all), the quota's period
//! (`DAY`, `WEEK`, `MONTH`, and a plan that declares no quota at all), its limit and `offset`,
//! how many keys the plan meters, how many of them hold a record, and how wide the interval
//! is. The controls beside the table are the other half of the rule: the index follows the
//! INTERVAL (days no record falls in index nothing), a `keyId` naming a metered key with no
//! record narrows the report to nothing, the grant is what first creates the day's entry and a
//! second same-day grant updates that one entry, and paging walks only the keys the report
//! carries.
//!
//! The harness — the emulator, the metered api, the keys, the plan, the grant and the report
//! reader — is the `usage_plan_usage_report` and `usage_plan_quota_extension` suites', reused
//! rather than stood up a second time.

use serde_json::{json, Value};

use crate::rest_api_lifecycle::{assert_failure, Gateway};
use crate::usage_plan_quota_extension::{remaining_patch, update_usage};
use crate::usage_plan_usage_report::{
    api_key, date, get_usage, indexed_keys, invoke, log_of, logs, metered_api, metering_plan,
    plus, send_one, today,
};

/// What happens to one key the plan meters before the report is read — the ways a record of a
/// key's usage does and does not come into being.
#[derive(Debug, Clone, Copy)]
enum Touch {
    /// Associated with the plan and nothing else: no usage of it was ever recorded.
    Nothing,
    /// `n` requests the plan's quota admitted and the data plane counted.
    Sent(i64),
    /// One request the plan's quota refused, which is counted for nothing.
    Refused,
    /// A grant of `remaining` through `UpdateUsage`, the administrative write that records a
    /// remaining quota for the day it is made on.
    Granted(i64),
}

impl Touch {
    /// The daily entry the key must carry on the day the touch happened, or `None` for a touch
    /// that records nothing at all — in which case the key is indexed by nothing.
    fn recorded_entry(self, budget: i64) -> Option<Vec<i64>> {
        match self {
            Touch::Nothing | Touch::Refused => None,
            Touch::Sent(sent) if sent <= 0 => None,
            Touch::Sent(sent) => Some(vec![sent, (budget - sent).max(0)]),
            Touch::Granted(remaining) => Some(vec![0, remaining]),
        }
    }
}

/// One row: the plan's quota, what happens to each key it meters, how wide the interval is,
/// and the budget the metering period opens with.
struct Row {
    case: &'static str,
    /// The plan's `quota` member, `None` for a plan created without one.
    quota: Option<Value>,
    /// One entry per key the plan meters.
    touches: &'static [Touch],
    /// How many days the interval covers, counted from the day usage is counted on.
    days: u64,
    /// What the metering period admits of the plan's quota: its `limit` less the `offset`
    /// subtracted in the initial period, and zero for a plan metering no quota — which has no
    /// budget to count down, so its remaining is reported as `QuotaSettings$limit`'s own
    /// default of zero.
    budget: i64,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a daily quota: one key that sent, one that was granted, one untouched",
            quota: Some(json!({ "limit": 10, "offset": 0, "period": "DAY" })),
            touches: &[Touch::Sent(2), Touch::Granted(4), Touch::Nothing],
            days: 1,
            budget: 10,
        },
        Row {
            case: "a weekly quota with an offset and one key that was only ever associated",
            quota: Some(json!({ "limit": 500, "offset": 6, "period": "WEEK" })),
            touches: &[Touch::Nothing],
            days: 1,
            budget: 494,
        },
        Row {
            case: "a monthly quota, two untouched keys beside one that sent, over three days",
            quota: Some(json!({ "limit": 1_000, "offset": 0, "period": "MONTH" })),
            touches: &[Touch::Nothing, Touch::Sent(1), Touch::Nothing],
            days: 3,
            budget: 1_000,
        },
        Row {
            case: "a plan that declares no quota at all, one key that sent and two that did \
                   not",
            quota: None,
            touches: &[Touch::Sent(3), Touch::Nothing, Touch::Nothing],
            days: 1,
            budget: 0,
        },
        Row {
            case: "a daily quota of no requests at all, whose refused request records nothing",
            quota: Some(json!({ "limit": 0, "offset": 0, "period": "DAY" })),
            touches: &[Touch::Refused],
            days: 1,
            budget: 0,
        },
        Row {
            case: "a daily quota granted nothing at all, which still records the day",
            quota: Some(json!({ "limit": 5, "offset": 0, "period": "DAY" })),
            touches: &[Touch::Granted(0), Touch::Nothing],
            days: 1,
            budget: 5,
        },
    ]
}

#[tokio::test]
async fn only_the_keys_that_hold_usage_data_over_the_interval_are_indexed() {
    let gateway = Gateway::new();
    let api = metered_api(&gateway, "usage-index-table").await;
    let from = today();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let mut keys = Vec::new();
        for (n, _) in row.touches.iter().enumerate() {
            keys.push(api_key(&gateway, case, index * 10 + n).await);
        }
        let key_ids: Vec<String> = keys.iter().map(|(id, _)| id.clone()).collect();
        let plan = metering_plan(&gateway, case, row.quota.clone(), &api, &key_ids).await;

        // Before anything is recorded, the plan's associations alone index nothing.
        let idle = get_usage(&gateway, &plan, &date(from), &date(from), "").await;
        assert_eq!(
            idle.status, 200,
            "case {case:?}: expected 200 from the report, got {} with {:?}",
            idle.status, idle.body
        );
        assert_eq!(
            indexed_keys(&idle.body, case),
            Vec::<String>::new(),
            "case {case:?}: expected no key indexed before any usage was recorded, got {:?}",
            idle.body["values"]
        );

        // Then what happens to each key, which records usage of that key and of no other.
        for ((key_id, key_value), touch) in keys.iter().zip(row.touches) {
            match *touch {
                Touch::Nothing => {}
                Touch::Sent(sent) => {
                    for _ in 0..sent {
                        send_one(&gateway, &api, key_value, case).await;
                    }
                }
                Touch::Refused => {
                    let refused = invoke(&gateway, &api, key_value).await;
                    assert_eq!(
                        refused.status, 429,
                        "case {case:?}: expected the quota to refuse the request, got {} with \
                         {:?}",
                        refused.status, refused.body
                    );
                }
                Touch::Granted(remaining) => {
                    let granted =
                        update_usage(&gateway, &plan, key_id, remaining_patch("replace", remaining))
                            .await;
                    assert_eq!(
                        granted.status, 200,
                        "case {case:?}: expected the grant to be served, got {} with {:?}",
                        granted.status, granted.body
                    );
                }
            }
        }

        let through = plus(from, row.days - 1);
        let answer = get_usage(&gateway, &plan, &date(from), &date(through), "").await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from the report, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["usagePlanId"].as_str(),
            Some(plan.as_str()),
            "case {case:?}: expected the plan the report is of, got {:?}",
            answer.body["usagePlanId"]
        );
        assert_eq!(
            answer.body["startDate"].as_str(),
            Some(date(from).as_str()),
            "case {case:?}: expected the interval's own start, got {:?}",
            answer.body["startDate"]
        );
        assert_eq!(
            answer.body["endDate"].as_str(),
            Some(date(through).as_str()),
            "case {case:?}: expected the interval's own end, got {:?}",
            answer.body["endDate"]
        );

        let mut expected: Vec<String> = keys
            .iter()
            .zip(row.touches)
            .filter(|((_, _), touch)| touch.recorded_entry(row.budget).is_some())
            .map(|((key_id, _), _)| key_id.clone())
            .collect();
        expected.sort();
        assert_eq!(
            indexed_keys(&answer.body, case),
            expected,
            "case {case:?}: expected only the keys holding usage data, got {:?}",
            answer.body["values"]
        );

        // And each key the index carries reports its own record, one entry per day covered.
        let covered = usize::try_from(row.days).expect("the interval fits a usize");
        for ((key_id, _), touch) in keys.iter().zip(row.touches) {
            let Some(entry) = touch.recorded_entry(row.budget) else {
                continue;
            };
            let entries = log_of(&answer.body, key_id, case);
            assert_eq!(
                entries.len(),
                covered,
                "case {case:?}: expected {covered} daily entries for {key_id}, got {entries:?}"
            );
            assert_eq!(
                entries.first(),
                Some(&entry),
                "case {case:?}: expected {key_id} to report {entry:?} for the day it was \
                 recorded on, got {:?}",
                entries.first()
            );
        }
    }
}

#[tokio::test]
async fn the_index_follows_the_record_the_interval_the_named_key_and_the_page() {
    let case = "three metered keys, one that sent, one granted and one untouched";
    let gateway = Gateway::new();
    let api = metered_api(&gateway, "usage-index-records").await;
    let day = date(today());
    let budget = 7;

    let (sender, sender_value) = api_key(&gateway, case, 400).await;
    let (granted, _) = api_key(&gateway, case, 401).await;
    let (untouched, _) = api_key(&gateway, case, 402).await;
    let (unmetered, _) = api_key(&gateway, case, 403).await;
    let plan = metering_plan(
        &gateway,
        case,
        Some(json!({ "limit": budget, "offset": 0, "period": "DAY" })),
        &api,
        &[sender.clone(), granted.clone(), untouched.clone()],
    )
    .await;

    send_one(&gateway, &api, &sender_value, case).await;
    let grant = update_usage(&gateway, &plan, &granted, remaining_patch("replace", 3)).await;
    assert_eq!(
        grant.status, 200,
        "case {case:?}: expected the grant to be served, got {} with {:?}",
        grant.status, grant.body
    );

    // The two keys that hold a record are the index; the key the plan merely meters is not in
    // it, and neither is a key of the account the plan does not meter.
    let report = get_usage(&gateway, &plan, &day, &day, "").await;
    let mut expected = vec![sender.clone(), granted.clone()];
    expected.sort();
    assert_eq!(
        indexed_keys(&report.body, case),
        expected,
        "case {case:?}: expected the two keys with a record, got {:?}",
        report.body["values"]
    );
    assert_eq!(
        log_of(&report.body, &sender, case),
        vec![vec![1, budget - 1]],
        "case {case:?}: expected the counted request, got {:?}",
        report.body["values"]
    );
    assert_eq!(
        log_of(&report.body, &granted, case),
        vec![vec![0, 3]],
        "case {case:?}: expected the granted remaining, got {:?}",
        report.body["values"]
    );

    // The index is the INTERVAL's: days no record of this plan falls in index nothing, even
    // though both keys hold a record of another day.
    let tomorrow = plus(today(), 1);
    let elsewhere = get_usage(
        &gateway,
        &plan,
        &date(tomorrow),
        &date(plus(tomorrow, 2)),
        "",
    )
    .await;
    assert_eq!(
        elsewhere.status, 200,
        "case {case:?}: expected 200 over days with no record, got {} with {:?}",
        elsewhere.status, elsewhere.body
    );
    assert_eq!(
        indexed_keys(&elsewhere.body, case),
        Vec::<String>::new(),
        "case {case:?}: expected no key indexed over days no record falls in, got {:?}",
        elsewhere.body["values"]
    );

    // A `keyId` the plan meters that holds no record narrows the report to NOTHING, while one
    // that holds a record is the report of that key alone; a key the plan does not meter is
    // refused rather than answered an empty report.
    let narrowed = get_usage(&gateway, &plan, &day, &day, &format!("&keyId={untouched}")).await;
    assert_eq!(
        narrowed.status, 200,
        "case {case:?}: expected 200 for a metered key with no record, got {} with {:?}",
        narrowed.status, narrowed.body
    );
    assert_eq!(
        indexed_keys(&narrowed.body, case),
        Vec::<String>::new(),
        "case {case:?}: expected no entry for a key with no record, got {:?}",
        narrowed.body["values"]
    );
    let alone = get_usage(&gateway, &plan, &day, &day, &format!("&keyId={sender}")).await;
    assert_eq!(
        indexed_keys(&alone.body, case),
        vec![sender.clone()],
        "case {case:?}: expected the named key alone, got {:?}",
        alone.body["values"]
    );
    let refused = get_usage(&gateway, &plan, &day, &day, &format!("&keyId={unmetered}")).await;
    assert_failure(&refused, 404, "NotFoundException", case);

    // A grant that grants NOTHING — an empty list of patch operations — records nothing, so it
    // reports the usage data of a key that has none as the empty index, and leaves the report
    // indexed by the same keys it was.
    let nothing = update_usage(&gateway, &plan, &untouched, json!([])).await;
    assert_eq!(
        nothing.status, 200,
        "case {case:?}: expected a grant of nothing to be served, got {} with {:?}",
        nothing.status, nothing.body
    );
    assert_eq!(
        indexed_keys(&nothing.body, case),
        Vec::<String>::new(),
        "case {case:?}: expected no entry from a grant that recorded nothing, got {:?}",
        nothing.body["values"]
    );
    assert_eq!(
        indexed_keys(&get_usage(&gateway, &plan, &day, &day, "").await.body, case),
        expected,
        "case {case:?}: expected the index to be the same after a grant of nothing, got {:?}",
        nothing.body["values"]
    );

    // The grant is what CREATES the day's entry for a key that had none, and a second grant
    // the same day updates that one entry rather than appending another.
    for remaining in [25_i64, 9] {
        let answer =
            update_usage(&gateway, &plan, &untouched, remaining_patch("replace", remaining)).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the grant of {remaining} to be served, got {} with {:?}",
            answer.status, answer.body
        );
        let reported = get_usage(&gateway, &plan, &day, &day, "").await;
        assert_eq!(
            log_of(&reported.body, &untouched, case),
            vec![vec![0, remaining]],
            "case {case:?}: expected the one entry the grant of {remaining} wrote, got {:?}",
            reported.body["values"]
        );
    }

    // A key the plan stops metering leaves the report with its record: the association is what
    // the pair's usage data hangs off, so dropping it drops the log the report read.
    let removed = gateway
        .call("DELETE", &format!("/usageplans/{plan}/keys/{sender}"), None)
        .await;
    assert_eq!(
        removed.status, 202,
        "case {case:?}: expected the association to be removed, got {} with {:?}",
        removed.status, removed.body
    );
    let after = get_usage(&gateway, &plan, &day, &day, "").await;
    let mut still_reported = vec![granted.clone(), untouched.clone()];
    still_reported.sort();
    assert_eq!(
        indexed_keys(&after.body, case),
        still_reported,
        "case {case:?}: expected the keys the plan still meters and holds records for, got {:?}",
        after.body["values"]
    );

    // And the report is paged over the keys it INDEXES: the page carries the reported key, the
    // walk ends there, and the key with no record is on no page of it.
    let paged_case = "a page of one over a plan whose second key holds no record";
    let (recorded, _) = api_key(&gateway, paged_case, 404).await;
    let (bare, _) = api_key(&gateway, paged_case, 405).await;
    let plan_of_two = metering_plan(
        &gateway,
        paged_case,
        Some(json!({ "limit": budget, "offset": 0, "period": "DAY" })),
        &api,
        &[recorded.clone(), bare.clone()],
    )
    .await;
    let seeded = update_usage(
        &gateway,
        &plan_of_two,
        &recorded,
        remaining_patch("replace", 2),
    )
    .await;
    assert_eq!(
        seeded.status, 200,
        "case {paged_case:?}: expected the grant to be served, got {} with {:?}",
        seeded.status, seeded.body
    );
    let page = get_usage(&gateway, &plan_of_two, &day, &day, "&limit=1").await;
    let reported = logs(&page.body, paged_case);
    assert_eq!(
        reported.len(),
        1,
        "case {paged_case:?}: expected one key on the page, got {reported:?}"
    );
    assert_eq!(
        reported[0].0, recorded,
        "case {paged_case:?}: expected the recorded key on the page, got {:?}",
        reported[0].0
    );
    assert_eq!(
        page.body["position"].as_str(),
        None,
        "case {paged_case:?}: expected no cursor past the last reported key, got {:?}",
        page.body["position"]
    );
}
