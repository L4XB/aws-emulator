// SPDX-License-Identifier: CC0-1.0

//! Two counted bounds this service states past the ones its model declares, end to end over
//! the awsJson1_1 wire.
//!
//! RULE 1 under test: **a tag WRITE carries the tags it is asked to add as a map, and a request
//! carrying more of them than that map admits is refused `ValidationException` naming the
//! member the tags reached the write as and the bound it broke, with the tags quoted as that
//! map — before the addressed resource is resolved, so nothing is attached.** It is a THIRD
//! bound beside two the model and the documentation state, and each of the three is answered
//! differently: a `Tags` list past the length `TagList` admits
//! (`smithy_query(query="shape",shape="TagList")`: `length 0..1000`) is the boundary walk's own
//! clause at the wire member, a merge that would take one resource past the number of tags its
//! type holds ("Most resources can have a maximum of 50 tags", `AddTagsToResource`'s own doc)
//! is the modelled `TooManyTagsError`, and this one sits between them.
//!
//! RULE 2 under test: **the values of ONE deprecated `Filters` entry of a parameter describe
//! are the query conditions the read is planned from, so an entry stating more of them than a
//! plan takes is refused `ValidationException` with the fixed sentence for an unplannable
//! query, while an entry inside that count is served and matches normally.** The modelled list
//! admits up to fifty (`smithy_query(query="shape",shape="ParametersFilterValueList")`:
//! `length 1..50`), so this bound is the service's own and is stated inside the modelled one;
//! past the modelled bound it is the boundary walk's clause that answers.
//!
//! Why both matter: a client that cannot tell a malformed request from a resource at its
//! ceiling retries the wrong one, and a client that reads a 200 for a batch query AWS never
//! serves breaks on its first real call.
//!
//! The rows differ along what each rule generalises over: for the tag write, how far past the
//! bound the request is, which resource TYPE and id it addresses, and whether the resource
//! exists at all; for the describe, how many conditions one entry states, WHICH legacy key
//! states them, and whether a second entry is carried beside it. Every case goes through the
//! front door a client uses — the shared harness in `all/parameter_store.rs` dispatches
//! `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` through the multi-service router.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{add, call, error_code, error_message, list, router};

/// The wire error code every boundary refusal of this service travels with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// How many tags one tag write may be asked to add, written out here rather than read from the
/// crate so the bound itself is what the assertions check.
const MAX_ADDED_TAGS: usize = 200;

/// The member the write carries those tags as, which the clause names — not a member of the
/// wire request, which spells the list `Tags`.
const ADDED_TAGS_MEMBER: &str = "addedTags";

/// How many tags one resource holds ("Most resources can have a maximum of 50 tags").
const MAX_TAGS_PER_RESOURCE: usize = 50;

/// How many conditions one deprecated `Filters` entry may state, written out here for the same
/// reason as [`MAX_ADDED_TAGS`].
const MAX_LEGACY_FILTER_VALUES: usize = 10;

/// The sentence a describe whose legacy entry states more conditions than a plan takes is
/// refused with: entirely fixed text, naming no member and no value.
const INVALID_QUERY_CONDITIONS: &str = "The input query conditions are invalid.";

/// `count` tags whose keys and values break nothing but the count, under a key prefix of the
/// caller's choosing so one case's keys are not another's.
///
/// The values are one character each, which is what keeps the MAP a clause quotes inside the
/// largest value one clause carries even for the longest list the model admits.
fn tags(prefix: &str, count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|at| json!({ "Key": format!("{prefix}-{at:05}"), "Value": "x" }))
            .collect(),
    )
}

/// The same tags as the clause quotes them: `{<key>=<value>, …}` in ascending key order, which
/// is the order the map holds them in.
fn quoted_tags(prefix: &str, count: usize) -> String {
    let mut entries: Vec<String> = (0..count).map(|at| format!("{prefix}-{at:05}=x")).collect();
    entries.sort();
    format!("{{{}}}", entries.join(", "))
}

/// The whole message the tag write refuses such a request with.
fn added_tags_refusal(quoted: &str) -> String {
    format!(
        "1 validation error detected: Value '{quoted}' at '{ADDED_TAGS_MEMBER}' failed to \
         satisfy constraint: Member must have length less than or equal to {MAX_ADDED_TAGS}"
    )
}

/// `PutParameter` of `name`, which must be served — the resource a tag row addresses where it
/// addresses one that exists.
async fn put_parameter(router: &MultiServiceRouter, name: &str) {
    let (status, response) = call(
        router,
        "PutParameter",
        &json!({ "Name": name, "Type": "String", "Value": "v" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "seeding {name}: PutParameter must succeed, got {status} {response}"
    );
}

/// RULE 1: more tags than one write may be asked to add is refused for the member that carries
/// them, whatever resource the request addresses, and attaches nothing.
#[tokio::test]
async fn more_tags_than_one_write_adds_is_refused_for_the_member_carrying_them() {
    let router = router();
    put_parameter(&router, "/Added/Held").await;

    // (case, resource type, resource id, how many tags the request carries)
    let rows: Vec<(&str, &str, &str, usize)> = vec![
        (
            "one past the bound, on a parameter that exists",
            "Parameter",
            "/Added/Held",
            MAX_ADDED_TAGS + 1,
        ),
        (
            "far past it, on the same parameter",
            "Parameter",
            "/Added/Held",
            MAX_ADDED_TAGS + 37,
        ),
        (
            // Inside the length the modelled `TagList` admits, which is the recorded case.
            "at the length the model admits, on the same parameter",
            "Parameter",
            "/Added/Held",
            1000,
        ),
        (
            // Refused before the resource is resolved, so an id naming nothing is refused for
            // the member rather than reported as an invalid resource id.
            "one past the bound, on a parameter nobody created",
            "Parameter",
            "/Added/Absent",
            MAX_ADDED_TAGS + 1,
        ),
        (
            "one past the bound, on a document nobody created",
            "Document",
            "ADocumentNobodyCreated",
            MAX_ADDED_TAGS + 1,
        ),
        (
            "one past the bound, on an automation",
            "Automation",
            "example-c160-4567-8519-012345abcde",
            MAX_ADDED_TAGS + 1,
        ),
    ];

    for (case, resource_type, resource_id, carried) in rows {
        let prefix = "over";
        let (status, response) = add(&router, resource_type, resource_id, &tags(prefix, carried)).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected the member's own refusal, got {status} with {response}"
        );
        let stated = error_message(&response);
        let wanted = added_tags_refusal(&quoted_tags(prefix, carried));
        // Compared without printing either message, which quotes every tag the request
        // carried: the lengths, the head and the tail say which half differs.
        assert!(
            stated == wanted,
            "case {case:?}: expected {} characters, got {}, head {:?}, tail {:?}",
            wanted.len(),
            stated.len(),
            stated.chars().take(96).collect::<String>(),
            stated.chars().rev().take(96).collect::<String>(),
        );
    }

    // Nothing of any refused request was attached: the parameter that exists carries no tag.
    let (status, listed) = list(&router, "Parameter", "/Added/Held").await;
    assert_eq!(
        (status, listed["TagList"].as_array().map(Vec::len)),
        (200, Some(0)),
        "a refused write attaches none of its tags, got {listed}"
    );
}

/// RULE 1, the other side: a request INSIDE that bound is judged by the resource instead — the
/// documented number of tags the resource's own type holds, which is the modelled
/// `TooManyTagsError` — so the two bounds are two refusals and not one.
#[tokio::test]
async fn a_request_inside_that_bound_is_judged_by_the_resource_it_addresses() {
    let router = router();
    put_parameter(&router, "/Added/Ceiling").await;

    // (case, how many tags the request carries, whether the resource can hold them)
    let rows: Vec<(&str, usize, bool)> = vec![
        ("at the bound the write admits", MAX_ADDED_TAGS, false),
        ("one past what the resource holds", MAX_TAGS_PER_RESOURCE + 1, false),
        ("exactly what the resource holds", MAX_TAGS_PER_RESOURCE, true),
    ];

    for (case, carried, held) in &rows {
        let (status, response) = add(
            &router,
            "Parameter",
            "/Added/Ceiling",
            &tags("within", *carried),
        )
        .await;
        if *held {
            assert_eq!(
                status, 200,
                "case {case:?}: must be served, got {status} with {response}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "TooManyTagsError"),
            "case {case:?}: expected the resource's own refusal, got {status} with {response}"
        );
        assert_eq!(
            error_message(&response),
            "",
            "case {case:?}: the resource's refusal carries no message, got {response}"
        );
    }

    // The served request is the only one that attached anything.
    let (status, listed) = list(&router, "Parameter", "/Added/Ceiling").await;
    assert_eq!(
        (status, listed["TagList"].as_array().map(Vec::len)),
        (200, Some(MAX_TAGS_PER_RESOURCE)),
        "only the served write attached its tags, got {listed}"
    );
}

/// One deprecated `Filters` entry on `key` carrying `values`.
fn legacy_filter(key: &str, values: Vec<String>) -> Value {
    json!([{ "Key": key, "Values": values }])
}

/// `count` values for a legacy entry on `Name`, the first of them the name of the one parameter
/// the describe below holds.
fn name_values(present: &str, count: usize) -> Vec<String> {
    let mut values = vec![present.to_string()];
    values.extend((1..count).map(|at| format!("/Legacy/ghost-{at:03}")));
    values
}

/// RULE 2: a legacy entry stating more conditions than a plan takes is refused with the fixed
/// sentence, whichever key states them and whatever else the request carries.
#[tokio::test]
async fn a_legacy_filter_past_the_conditions_a_plan_takes_is_refused() {
    let router = router();
    put_parameter(&router, "/Legacy/present").await;
    let present = "/Legacy/present";

    // (case, the legacy filters the describe carries)
    let rows: Vec<(&str, Value)> = vec![
        (
            "one condition past the count a plan takes",
            legacy_filter("Name", name_values(present, MAX_LEGACY_FILTER_VALUES + 1)),
        ),
        (
            // The recorded case: the modelled maximum, which the plan still refuses.
            "the modelled maximum number of conditions",
            legacy_filter("Name", name_values(present, 50)),
        ),
        (
            "the same count on the type key",
            legacy_filter(
                "Type",
                (0..MAX_LEGACY_FILTER_VALUES + 1)
                    .map(|_| "String".to_string())
                    .collect(),
            ),
        ),
        (
            "the same count on the key-id key",
            legacy_filter(
                "KeyId",
                (0..MAX_LEGACY_FILTER_VALUES + 1)
                    .map(|at| format!("alias/k-{at:03}"))
                    .collect(),
            ),
        ),
        (
            "a second entry inside the count beside one past it",
            json!([
                { "Key": "Name", "Values": name_values(present, MAX_LEGACY_FILTER_VALUES + 1) },
                { "Key": "Type", "Values": ["String"] },
            ]),
        ),
    ];

    for (case, filters) in rows {
        let (status, response) =
            call(&router, "DescribeParameters", &json!({ "Filters": filters })).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected the query to be refused, got {status} with {response}"
        );
        assert_eq!(
            error_message(&response),
            INVALID_QUERY_CONDITIONS,
            "case {case:?}: expected the fixed sentence for an unplannable query, got {response}"
        );
    }
}

/// RULE 2, the other side: a legacy entry INSIDE that count is served and matches as it always
/// did, so the bound is the count of conditions rather than a refusal of the member itself.
#[tokio::test]
async fn a_legacy_filter_inside_that_count_is_served_and_matches() {
    let router = router();
    let present = "/Legacy/served";
    put_parameter(&router, present).await;

    // (case, how many conditions the entry states)
    let rows: Vec<(&str, usize)> = vec![
        ("one condition", 1),
        ("two conditions", 2),
        ("the most conditions a plan takes", MAX_LEGACY_FILTER_VALUES),
    ];

    for (case, stated) in rows {
        let (status, response) = call(
            &router,
            "DescribeParameters",
            &json!({ "Filters": legacy_filter("Name", name_values(present, stated)) }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the query to be served, got {status} with {response}"
        );
        let names: Vec<&str> = response["Parameters"]
            .as_array()
            .map(|parameters| {
                parameters
                    .iter()
                    .filter_map(|parameter| parameter["Name"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            names,
            vec![present],
            "case {case:?}: expected the matching parameter alone, got {response}"
        );
    }
}
