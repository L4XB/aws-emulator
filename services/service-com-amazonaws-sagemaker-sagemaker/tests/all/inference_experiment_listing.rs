// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ListInferenceExperiments`: the listing of the shadow tests
//! `CreateInferenceExperiment` stored, as its filters, its sort and its pagination select
//! out of them.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets. The harness (`Emulator`,
//! `error_code`, `str_field`) and the model body helpers are the crate's own, shared from
//! `inference_deployment_lifecycle`.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: the summary
//! each listed experiment reports against what `DescribeInferenceExperiment` reports for it;
//! every selector the operation models, over a fixture spanning three of the modelled
//! statuses and two name families; both bounds of both time ranges at every stored instant,
//! between each adjacent pair and outside the set; every `SortBy`/`SortOrder` combination;
//! and the page walk a `MaxResults` and a `NextToken` describe.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state;

use crate::inference_deployment_lifecycle::{
    epoch_seconds, error_code, message, primary_container, str_field, Emulator,
};

/// A `RoleArn` matching the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`
/// (smithy_query operation=CreateInferenceExperiment).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/SageMakerShadowRole";

/// The endpoint every experiment below runs on.
const ENDPOINT: &str = "listed-shadow-endpoint";
/// The endpoint configuration [`ENDPOINT`] is created from.
const ENDPOINT_CONFIG: &str = "listed-shadow-config";
/// The variant that keeps taking every inference request.
const SOURCE_VARIANT: &str = "primary";
/// The variant a shadow test replicates a share of the requests to.
const SHADOW_VARIANT: &str = "candidate";
/// The model [`SOURCE_VARIANT`] hosts.
const SOURCE_MODEL: &str = "listed-ranker-v1";
/// The model [`SHADOW_VARIANT`] hosts.
const SHADOW_MODEL: &str = "listed-ranker-v2";

/// Far longer than the spans the state gives an experiment's transitions, so a loaded host
/// still settles well inside it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
/// How often a poll looks again. Only the loop's condition decides when it stops.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One fixture experiment: the name it is created under, the members the create carries
/// beyond the required ones, the status its schedule settles it into, and the whole-second
/// offsets its stored instants are then fixed at.
struct Experiment {
    name: &'static str,
    /// The members this create carries beyond the required ones.
    members: fn() -> Value,
    /// The status the experiment settles into and then holds for the rest of the run.
    settled_status: &'static str,
    /// `CreationTime`, in whole seconds from the suite's base instant.
    created_at: u64,
    /// `LastModifiedTime`, likewise. Deliberately ordered the same way as `created_at` but
    /// at different instants, so a bound on one range cannot pass for a bound on the other.
    modified_at: u64,
}

/// The fixture rows.
///
/// They span the axes every rule below generalises over: two name families (`shadow-*` and
/// `probe-*`, so a `NameContains` has something to select and something to leave), three
/// members of the modelled `InferenceExperimentStatus`, a `Schedule` the request names and
/// the default window its absence fixes, a `Description` present on some rows and absent on
/// others, and four distinct stored instants. The names are deliberately NOT in creation
/// order, so a `Name` sort and a `CreationTime` sort cannot accidentally agree.
fn fixture() -> [Experiment; 4] {
    [
        Experiment {
            name: "shadow-alpha",
            // A window that has not opened yet, so the experiment waits in `Created`.
            members: || {
                json!({
                    "Schedule": { "StartTime": at_offset(3_600), "EndTime": at_offset(7_200) },
                    "Description": "the first scheduled shadow test",
                })
            },
            settled_status: "Created",
            created_at: 0,
            modified_at: 100,
        },
        Experiment {
            name: "shadow-beta",
            members: || {
                json!({
                    "Schedule": { "StartTime": at_offset(3_600), "EndTime": at_offset(7_200) },
                })
            },
            settled_status: "Created",
            created_at: 10,
            modified_at: 130,
        },
        Experiment {
            name: "probe-gamma",
            // A window that has already closed, so the experiment settles through to
            // `Completed`.
            members: || {
                json!({
                    "Schedule": { "StartTime": at_offset(-7_200), "EndTime": at_offset(-3_600) },
                    "Description": "the concluded probe",
                })
            },
            settled_status: "Completed",
            created_at: 20,
            modified_at: 160,
        },
        Experiment {
            name: "probe-delta",
            // No `Schedule` at all: the documented default starts the experiment
            // immediately and concludes it after seven days, so it settles into `Running`
            // and stays there.
            members: || json!({}),
            settled_status: "Running",
            created_at: 30,
            modified_at: 190,
        },
    ]
}

/// Every fixture name, sorted, so a case can compare an unordered selection against it.
fn fixture_names() -> Vec<String> {
    let mut names: Vec<String> = fixture()
        .iter()
        .map(|experiment| experiment.name.to_string())
        .collect();
    names.sort();
    names
}

/// An instant whose sub-second part is zero, so every timestamp these tests compare against
/// — stored, listed and sent as a filter bound — is exactly representable both as the
/// modelled `Timestamp` and as the JSON number the wire carries.
///
/// An hour in the past, so the instants the fixture is fixed at are all behind the clock and
/// no transition falls due because of them.
fn whole_second_base() -> SystemTime {
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the host clock is at or after the epoch")
        .as_secs();
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs) - Duration::from_secs(3_600)
}

/// An instant `seconds` from now, as the epoch-seconds number a wire timestamp carries.
fn at_offset(seconds: i32) -> f64 {
    epoch_seconds(SystemTime::now()).trunc() + f64::from(seconds)
}

/// One of the experiment's `ModelVariants`: a model deployed as `variant` on real-time
/// inference capacity.
fn model_variant(variant: &str, model: &str) -> Value {
    json!({
        "ModelName": model,
        "VariantName": variant,
        "InfrastructureConfig": {
            // `ModelInfrastructureType`'s one member
            // (smithy_query shape=ModelInfrastructureType).
            "InfrastructureType": "RealTimeInference",
            "RealTimeInferenceConfig": {
                "InstanceType": "ml.m5.large",
                "InstanceCount": 1,
            },
        },
    })
}

/// A create request body: the experiment's required members plus whatever the row carries.
fn create_body(name: &str, members: &Value) -> Value {
    let mut body = json!({
        "Name": name,
        // `InferenceExperimentType`'s one member
        // (smithy_query shape=InferenceExperimentType).
        "Type": "ShadowMode",
        "RoleArn": ROLE_ARN,
        "EndpointName": ENDPOINT,
        "ModelVariants": [
            model_variant(SOURCE_VARIANT, SOURCE_MODEL),
            model_variant(SHADOW_VARIANT, SHADOW_MODEL),
        ],
        "ShadowModeConfig": {
            "SourceModelVariantName": SOURCE_VARIANT,
            "ShadowModelVariants": [{
                "ShadowModelVariantName": SHADOW_VARIANT,
                "SamplingPercentage": 10,
            }],
        },
    });
    let object = body.as_object_mut().expect("the body is a JSON object");
    for (member, value) in members.as_object().expect("the row is a JSON object") {
        object.insert(member.clone(), value.clone());
    }
    body
}

/// Stand the fixture up and answer the base instant its stored instants are fixed at: the
/// endpoint the experiments run on, the experiments themselves, the wait until each holds
/// the status its schedule settles it into, and then the stored instants fixed at whole
/// seconds so a filter bound compares exactly.
async fn seed(emulator: &Emulator) -> SystemTime {
    let setup = [
        (
            "CreateModel",
            json!({
                "ModelName": SOURCE_MODEL,
                "PrimaryContainer": primary_container(
                    "000000000000.dkr.ecr.us-east-1.amazonaws.com/ranker:1",
                ),
                "ExecutionRoleArn": ROLE_ARN,
            }),
        ),
        (
            "CreateModel",
            json!({
                "ModelName": SHADOW_MODEL,
                "PrimaryContainer": primary_container(
                    "000000000000.dkr.ecr.us-east-1.amazonaws.com/ranker:2",
                ),
                "ExecutionRoleArn": ROLE_ARN,
            }),
        ),
        (
            "CreateEndpointConfig",
            json!({
                "EndpointConfigName": ENDPOINT_CONFIG,
                "ProductionVariants": [{
                    "VariantName": SOURCE_VARIANT,
                    "ModelName": SOURCE_MODEL,
                    "InitialInstanceCount": 1,
                    "InstanceType": "ml.m5.large",
                }],
            }),
        ),
        (
            "CreateEndpoint",
            json!({ "EndpointName": ENDPOINT, "EndpointConfigName": ENDPOINT_CONFIG }),
        ),
    ];
    for (operation, body) in setup {
        emulator.ok(operation, &body).await;
    }
    for experiment in fixture() {
        let body = create_body(experiment.name, &(experiment.members)());
        emulator.ok("CreateInferenceExperiment", &body).await;
    }
    poll_until_settled(emulator).await;

    // The schedules above decide the statuses; the instants a filter bound is compared
    // against are then fixed at whole seconds in the past, so each case names a bound that
    // is exactly a stored instant, exactly between two of them, or outside the set — none of
    // which a wire timestamp can round to a neighbouring value. Reached through the store
    // because that is the only way to hold an experiment at a chosen instant: the create
    // records the clock.
    let base = whole_second_base();
    {
        let store = state::service_state(&*emulator.engine)
            .expect("the service is mounted on the shared in-memory engine");
        let mut guard = store.lock();
        for experiment in fixture() {
            let held = guard
                .inference_experiments
                .get_mut(experiment.name)
                .unwrap_or_else(|| {
                    panic!("the create stored an experiment named {}", experiment.name)
                });
            held.creation_time = base + Duration::from_secs(experiment.created_at);
            held.last_modified_time = base + Duration::from_secs(experiment.modified_at);
            // A concluded experiment concluded WHEN it was last modified; one still
            // scheduled or running has no completion instant to move.
            if held.completion_time.is_some() {
                held.completion_time = Some(held.last_modified_time);
            }
        }
    }
    base
}

/// Look again until every fixture experiment reports the status its schedule settles it
/// into, or until a deadline far longer than the spans the state gives those transitions has
/// passed.
///
/// The wait is on the CONDITION rather than on a span, so the cases pass on a loaded host as
/// well as on an idle one.
async fn poll_until_settled(emulator: &Emulator) {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let listed = list(emulator, &json!({})).await;
        let settled = fixture().iter().all(|experiment| {
            entry(&listed, experiment.name)
                .is_some_and(|held| str_field(&held, "Status") == experiment.settled_status)
        });
        if settled {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case setup: expected every experiment to settle into the status its schedule \
             owes, last listing {listed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `ListInferenceExperiments` with `members`, requiring a 200 and answering the body.
async fn list(emulator: &Emulator, members: &Value) -> Value {
    let (status, listed) = emulator.call("ListInferenceExperiments", members).await;
    assert_eq!(
        status, 200,
        "case {members}: expected ListInferenceExperiments to answer 200, got {status} with \
         {listed:?}"
    );
    listed
}

/// The `InferenceExperiments` member of a listing, as a list of summaries.
fn entries(listed: &Value) -> Vec<Value> {
    listed
        .get("InferenceExperiments")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an InferenceExperiments member in {listed}"))
        .clone()
}

/// The listed names, in the order the listing reported them.
fn listed_names(listed: &Value) -> Vec<String> {
    entries(listed)
        .iter()
        .map(|entry| str_field(entry, "Name"))
        .collect()
}

/// The listed names, sorted, so a case can compare a selection that has no order of its own.
fn selected_names(listed: &Value) -> Vec<String> {
    let mut names = listed_names(listed);
    names.sort();
    names
}

/// The summary the listing reported for `name`, when it reported one.
fn entry(listed: &Value, name: &str) -> Option<Value> {
    entries(listed)
        .into_iter()
        .find(|entry| str_field(entry, "Name") == name)
}

/// `names` as the owned, sorted vector a case compares a selection against.
fn expected(names: &[&str]) -> Vec<String> {
    let mut expected: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
    expected.sort();
    expected
}

/// RULE: a listing reports, for every stored experiment it selects, the same properties the
/// reader of that one experiment reports — so a client that lists and a client that
/// describes never see one experiment two ways — and a released experiment leaves the
/// listing.
#[tokio::test]
async fn every_listed_summary_reports_what_the_reader_reports() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    let listed = list(&emulator, &json!({ "MaxResults": 50 })).await;
    assert_eq!(
        listed_names(&listed).len(),
        fixture().len(),
        "case all: expected every stored experiment, got {listed:?}"
    );

    for experiment in fixture() {
        let case = experiment.name;
        let summary = entry(&listed, case)
            .unwrap_or_else(|| panic!("case {case:?}: expected a summary in {listed:?}"));
        let described = emulator
            .ok("DescribeInferenceExperiment", &json!({ "Name": case }))
            .await;

        // Every member `InferenceExperimentSummary` declares
        // (smithy_query shape=InferenceExperimentSummary), read off the one record both
        // calls report from.
        for member in [
            "Name",
            "Type",
            "Status",
            "StatusReason",
            "Description",
            "Schedule",
            "CreationTime",
            "CompletionTime",
            "LastModifiedTime",
            "RoleArn",
        ] {
            assert_eq!(
                summary.get(member),
                described.get(member),
                "case {case:?}: expected the listed {member} to be the one the reader \
                 reports, got {:?} against {:?}",
                summary.get(member),
                described.get(member)
            );
        }
        assert_eq!(
            str_field(&summary, "Status"),
            experiment.settled_status,
            "case {case:?}: expected the status the schedule owes, got {summary:?}"
        );
        // A concluded experiment reports when it concluded; one still scheduled or running
        // reports no completion instant at all.
        assert_eq!(
            summary.get("CompletionTime").is_some(),
            experiment.settled_status == "Completed",
            "case {case:?}: expected a completion instant only once concluded, got \
             {summary:?}"
        );
    }

    // A released experiment leaves the listing, and the ones beside it are untouched.
    let released = "shadow-alpha";
    emulator
        .ok("DeleteInferenceExperiment", &json!({ "Name": released }))
        .await;
    let remaining: Vec<String> = fixture_names()
        .into_iter()
        .filter(|name| name != released)
        .collect();
    let after = selected_names(&list(&emulator, &json!({})).await);
    assert_eq!(
        after, remaining,
        "case after delete: expected the released experiment to leave the listing, got \
         {after:?}"
    );
}

/// RULE: each selector returns exactly the stored experiments that match it, and selectors
/// sent together all apply.
#[tokio::test]
async fn a_selector_returns_exactly_the_experiments_that_match_it() {
    let emulator = Emulator::new();
    seed(&emulator).await;
    let all = ["probe-delta", "probe-gamma", "shadow-alpha", "shadow-beta"];

    // Rows differ along WHICH selector is sent and what it selects: each selector the
    // operation models, a value that matches nothing, and two selectors together.
    let rows: [(&str, Value, Vec<&str>); 11] = [
        ("no selector at all", json!({}), all.to_vec()),
        (
            "NameContains one family",
            json!({ "NameContains": "shadow" }),
            vec!["shadow-alpha", "shadow-beta"],
        ),
        (
            "NameContains the other family",
            json!({ "NameContains": "probe" }),
            vec!["probe-delta", "probe-gamma"],
        ),
        (
            "NameContains one name",
            json!({ "NameContains": "alpha" }),
            vec!["shadow-alpha"],
        ),
        (
            "NameContains a substring nothing carries",
            json!({ "NameContains": "zeta" }),
            vec![],
        ),
        (
            "StatusEquals a status two experiments hold",
            json!({ "StatusEquals": "Created" }),
            vec!["shadow-alpha", "shadow-beta"],
        ),
        (
            "StatusEquals a status one experiment holds",
            json!({ "StatusEquals": "Running" }),
            vec!["probe-delta"],
        ),
        (
            "StatusEquals the concluded status",
            json!({ "StatusEquals": "Completed" }),
            vec!["probe-gamma"],
        ),
        (
            // A modelled member nothing in the store is in.
            "StatusEquals a status nothing holds",
            json!({ "StatusEquals": "Stopping" }),
            vec![],
        ),
        (
            // `InferenceExperimentType`'s one member, which every stored experiment is of.
            "Type ShadowMode",
            json!({ "Type": "ShadowMode" }),
            all.to_vec(),
        ),
        (
            "a name family and a status together",
            json!({ "NameContains": "probe", "StatusEquals": "Completed" }),
            vec!["probe-gamma"],
        ),
    ];

    for (case, members, selects) in rows {
        let names = selected_names(&list(&emulator, &members).await);
        assert_eq!(
            names,
            expected(&selects),
            "case {case:?}: expected exactly {selects:?}, got {names:?}"
        );
    }
}

/// RULE: a time bound selects the experiments on its own side of it, the bound itself
/// included — for the creation range and the last-modified range alike.
#[tokio::test]
async fn a_time_bound_selects_the_experiments_on_its_side_of_it() {
    let emulator = Emulator::new();
    let base = seed(&emulator).await;
    let base_seconds = epoch_seconds(base);

    // Both ranges, each against the instants the fixture fixed its experiments at.
    for (range, after, before, instants) in [
        (
            "CreationTime",
            "CreationTimeAfter",
            "CreationTimeBefore",
            fixture()
                .iter()
                .map(|experiment| (experiment.name, experiment.created_at))
                .collect::<Vec<_>>(),
        ),
        (
            "LastModifiedTime",
            "LastModifiedTimeAfter",
            "LastModifiedTimeBefore",
            fixture()
                .iter()
                .map(|experiment| (experiment.name, experiment.modified_at))
                .collect::<Vec<_>>(),
        ),
    ] {
        let mut held = instants.clone();
        held.sort_by_key(|(_, at)| *at);

        // Bounds: below every stored instant, above every one, exactly on each one (where
        // the inclusive bound decides the answer), and strictly between each adjacent pair.
        let mut bounds: Vec<(String, f64)> = vec![
            (
                "below every instant stored".to_string(),
                f64::from(i32::try_from(held[0].1).expect("a small offset")) - 3_600.0,
            ),
            (
                "above every instant stored".to_string(),
                f64::from(i32::try_from(held[held.len() - 1].1).expect("a small offset"))
                    + 3_600.0,
            ),
        ];
        for (index, (name, at)) in held.iter().enumerate() {
            let at = f64::from(i32::try_from(*at).expect("a small offset"));
            bounds.push((format!("exactly the instant {name} carries"), at));
            if let Some((next, next_at)) = held.get(index + 1) {
                let next_at = f64::from(i32::try_from(*next_at).expect("a small offset"));
                bounds.push((
                    format!("between {name} and {next}"),
                    at + (next_at - at) / 2.0,
                ));
            }
        }

        for (where_it_lands, offset) in bounds {
            for (selector, selects_at_or_after) in [(after, true), (before, false)] {
                let case = format!("{range}: {selector} {where_it_lands}");
                let mut selects: Vec<String> = held
                    .iter()
                    .filter(|(_, at)| {
                        let at = f64::from(i32::try_from(*at).expect("a small offset"));
                        if selects_at_or_after {
                            at >= offset
                        } else {
                            at <= offset
                        }
                    })
                    .map(|(name, _)| (*name).to_string())
                    .collect();
                selects.sort();

                let listed = list(&emulator, &json!({ selector: base_seconds + offset })).await;
                let names = selected_names(&listed);
                assert_eq!(
                    names, selects,
                    "case {case:?}: expected exactly {selects:?}, got {names:?}"
                );
            }
        }
    }
}

/// RULE: the page is ordered by the column `SortBy` names and the direction `SortOrder`
/// names — defaulting to the pair this service's listings document — with the experiment
/// name breaking a tie in both directions.
#[tokio::test]
async fn the_page_is_ordered_by_the_column_and_direction_the_request_names() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // Rows span every combination of the two members, present and absent: the absent ones
    // take `CreationTime` / `Descending`, the defaults this service's listings document.
    for sort_by in [None, Some("Name"), Some("CreationTime"), Some("Status")] {
        for sort_order in [None, Some("Ascending"), Some("Descending")] {
            let case = format!("SortBy={sort_by:?} SortOrder={sort_order:?}");
            let mut body = json!({});
            let object = body.as_object_mut().expect("a JSON object");
            if let Some(sort_by) = sort_by {
                object.insert("SortBy".to_string(), json!(sort_by));
            }
            if let Some(sort_order) = sort_order {
                object.insert("SortOrder".to_string(), json!(sort_order));
            }

            let descending = sort_order.unwrap_or("Descending") == "Descending";
            let mut ordered = fixture();
            ordered.sort_by(|left, right| {
                let by_key = match sort_by.unwrap_or("CreationTime") {
                    "Name" => left.name.cmp(right.name),
                    "Status" => left.settled_status.cmp(right.settled_status),
                    _ => left.created_at.cmp(&right.created_at),
                };
                let by_key = if descending { by_key.reverse() } else { by_key };
                // The tie-break is the name, ascending in both directions.
                by_key.then_with(|| left.name.cmp(right.name))
            });
            let wanted: Vec<String> = ordered
                .iter()
                .map(|experiment| experiment.name.to_string())
                .collect();

            let listed = listed_names(&list(&emulator, &body).await);
            assert_eq!(
                listed, wanted,
                "case {case:?}: expected the order {wanted:?}, got {listed:?}"
            );
        }
    }
}

/// RULE: paging walks the ordered result set exactly once — each page holds at most
/// `MaxResults` entries, a `NextToken` is present only while entries remain, and feeding it
/// back resumes immediately after the previous page.
#[tokio::test]
async fn paging_walks_the_ordered_result_exactly_once() {
    let emulator = Emulator::new();
    seed(&emulator).await;
    let whole = listed_names(&list(&emulator, &json!({})).await);

    // Rows differ along the page size asked for: one entry at a time, part of the set, the
    // whole set, more than the set holds, and no `MaxResults` at all.
    for max_results in [Some(1), Some(2), Some(3), Some(4), Some(100), None] {
        let case = format!("MaxResults={max_results:?}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut body = json!({});
            let object = body.as_object_mut().expect("a JSON object");
            if let Some(max_results) = max_results {
                object.insert("MaxResults".to_string(), json!(max_results));
            }
            if let Some(token) = &token {
                object.insert("NextToken".to_string(), json!(token));
            }
            let page = list(&emulator, &body).await;
            let names = listed_names(&page);
            if let Some(max_results) = max_results {
                assert!(
                    names.len() <= usize::try_from(max_results).expect("a positive page size"),
                    "case {case:?}: expected at most {max_results} entries on a page, got \
                     {names:?}"
                );
            }
            seen.extend(names);
            assert!(
                seen.len() <= whole.len(),
                "case {case:?}: expected the walk to report each entry once, got {seen:?}"
            );
            match page.get("NextToken").and_then(Value::as_str) {
                None => break,
                Some(next) => token = Some(next.to_string()),
            }
        }
        assert_eq!(
            seen, whole,
            "case {case:?}: expected the whole ordered set exactly once, got {seen:?}"
        );
    }

    // A token that names no boundary of the result set is refused rather than answered from
    // an arbitrary position.
    for (case, token) in [
        ("not a token this service minted", "not-a-token".to_string()),
        (
            "a token for a name the set does not hold",
            hex::encode("shadow-omega"),
        ),
    ] {
        let (status, refused) = emulator
            .call("ListInferenceExperiments", &json!({ "NextToken": token }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the token to be refused, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            state::STALE_PAGE_TOKEN,
            "case {case:?}: expected the sentence an unusable token is refused with, got \
             {refused:?}"
        );
    }
}

/// RULE: a selector or sort value outside its modelled enum is refused with HTTP 400, rather
/// than selecting nothing or sorting by something the model does not name.
#[tokio::test]
async fn a_value_outside_a_modelled_enum_is_refused() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // Rows differ along WHICH member carries a value its enum does not declare, including a
    // member of a DIFFERENT enum of this service (`Failed` is an endpoint status, not an
    // inference-experiment one) and a differently cased member.
    let rows: [(&str, Value); 5] = [
        ("SortBy", json!({ "SortBy": "Size" })),
        ("SortOrder", json!({ "SortOrder": "ASCENDING" })),
        ("StatusEquals", json!({ "StatusEquals": "Failed" })),
        (
            "StatusEquals cased otherwise",
            json!({ "StatusEquals": "running" }),
        ),
        ("Type", json!({ "Type": "Canary" })),
    ];
    for (case, members) in rows {
        let (status, refused) = emulator.call("ListInferenceExperiments", &members).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {refused:?}"
        );
    }

    // A refused request selected nothing out of the store: the listing still reports every
    // stored experiment.
    let names = selected_names(&list(&emulator, &json!({})).await);
    assert_eq!(
        names,
        fixture_names(),
        "case after refusals: expected every stored experiment, got {names:?}"
    );
}
