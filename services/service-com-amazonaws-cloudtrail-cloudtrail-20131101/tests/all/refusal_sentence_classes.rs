// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE CloudTrail words a refusal class with, held over the whole class rather
//! than over one request of it.
//!
//! A refusal is three facts a client acts on: the HTTP status, the error code, and the
//! message. The first two are the model's; the third is the service's, and it is FIXED text
//! per error class — a client that matches on it, or surfaces it to a user, sees the same
//! words for every request that broke the same rule, with only the parts AWS itself
//! interpolates (a limit the model states) varying. Each rule below is therefore asserted
//! over a table spanning what the class generalises over — the count that broke a bound, the
//! operation that carries the member, which bound a window crossed, how a value reached a
//! length — and never over the one request that exposed it.
//!
//! The rules under test:
//!
//! * a set of advanced event selectors carrying more condition values than a trail admits is
//!   refused with the bound stated as a number of FILTERS, whatever the count and however it
//!   is spread over the selectors;
//! * a tag list that assigns one key twice is refused in ONE sentence, the same for every
//!   operation whose input carries a tag list;
//! * `ListPublicKeys` names the bound the window actually crossed: the END TIME when the
//!   request stated one, the CURRENT TIME when it did not, since "if not specified, the
//!   current time is used";
//! * a lookup attribute's value is a filter like any other whatever its length, so a value
//!   at the bound the member publishes, or under it, is served (a value PAST that bound is
//!   served too — `tests/all/lookup_attribute_value_measure.rs`);
//! * a pagination token sealed for another request is refused in CloudTrail's documented
//!   sentence for that class;
//! * a value outside its modelled `@length` is refused with the value slot left EMPTY,
//!   whether that value is a LIST, a MAP or a SCALAR — one rendering, which the rows assert
//!   over all three.

use serde_json::{json, Value};

use super::emulator::{Emulator, HOME_REGION};

/// The HTTP status every client refusal of this service carries.
const REFUSED_STATUS: u16 = 400;

/// The error code the generic input-constraint envelope carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

// ---------------------------------------------------------------------------
// Advanced event selectors past the condition-value bound
// ---------------------------------------------------------------------------

/// The documented maximum number of condition values across all of a trail's advanced event
/// selectors: "up to a maximum of 500 values for all conditions in all advanced event
/// selectors for a trail" (`AdvancedEventSelector` doc).
const CONDITION_VALUES_PER_TRAIL: usize = 500;

/// A set of `selectors` advanced event selectors carrying `values` condition values in total.
///
/// Every advanced event selector states the category of events it selects, so each one's
/// `eventCategory` condition is one of the values; the rest are spread over a
/// `resources.ARN` condition on the first selector that has room for them. Varying the number
/// of SELECTORS the values are spread over is what makes the bound a trail's rather than a
/// selector's.
fn advanced_selectors(selectors: usize, values: usize) -> Value {
    let spread = values.saturating_sub(selectors);
    let arns: Vec<String> = (0..spread)
        .map(|index| format!("arn:aws:s3:::bucket-{index}/"))
        .collect();
    let built: Vec<Value> = (0..selectors)
        .map(|index| {
            let mut field_selectors =
                vec![json!({"Field": "eventCategory", "Equals": ["Data"]})];
            if index == 0 && !arns.is_empty() {
                field_selectors.push(json!({"Field": "resources.ARN", "StartsWith": arns}));
            }
            json!({ "Name": format!("selector-{index}"), "FieldSelectors": field_selectors })
        })
        .collect();
    Value::Array(built)
}

/// RULE: a set of advanced event selectors carrying more condition values than a trail
/// admits is refused with `InvalidEventSelectorsException` and the fixed two-sentence
/// refusal naming the bound as a number of filters — the same words whatever the count and
/// however the values are spread over the selectors.
///
/// The rows differ in the count past the bound (one, two, a hundred, double) and in how many
/// selectors carry it; the bound itself is exercised too, where the call is SERVED, so the
/// rows refuse a bound and not a whole class.
#[tokio::test]
async fn an_over_limit_condition_value_count_states_the_filter_bound() {
    let emulator = Emulator::new();
    emulator
        .call(
            "CreateTrail",
            &json!({"Name": "filter-bound", "S3BucketName": "filter-bound-bucket"}),
        )
        .await
        .expect_ok("CreateTrail");

    let expected = format!(
        "There are too many filters applied. The maximum allowed number of filters is \
         {CONDITION_VALUES_PER_TRAIL}."
    );

    // (how many selectors carry the values, how many condition values in total)
    let over: [(usize, usize); 6] = [
        (1, CONDITION_VALUES_PER_TRAIL + 1),
        (1, CONDITION_VALUES_PER_TRAIL + 2),
        (1, CONDITION_VALUES_PER_TRAIL + 100),
        (1, CONDITION_VALUES_PER_TRAIL * 2),
        (3, CONDITION_VALUES_PER_TRAIL + 1),
        (5, CONDITION_VALUES_PER_TRAIL + 7),
    ];
    for (selectors, values) in over {
        let case = format!("{values} condition values over {selectors} selector(s)");
        let reply = emulator
            .call(
                "PutEventSelectors",
                &json!({
                    "TrailName": "filter-bound",
                    "AdvancedEventSelectors": advanced_selectors(selectors, values),
                }),
            )
            .await;
        reply.expect_error(&case, REFUSED_STATUS, "InvalidEventSelectorsException");
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }

    // The published bound itself is accepted, spread either way.
    for (selectors, values) in [(1, CONDITION_VALUES_PER_TRAIL), (4, CONDITION_VALUES_PER_TRAIL)]
    {
        let case = format!("{values} condition values over {selectors} selector(s), the bound");
        emulator
            .call(
                "PutEventSelectors",
                &json!({
                    "TrailName": "filter-bound",
                    "AdvancedEventSelectors": advanced_selectors(selectors, values),
                }),
            )
            .await
            .expect_ok(&case);
    }
}

// ---------------------------------------------------------------------------
// A tag list that assigns one key twice
// ---------------------------------------------------------------------------

/// CloudTrail's fixed sentence for a tag list that assigns one key twice.
const DUPLICATE_TAG_KEY: &str = "Multiple tags cannot have the same key.";

/// A tag list on the wire, `None` meaning the key carries no value.
fn tags(pairs: &[(&str, Option<&str>)]) -> Value {
    let entries: Vec<Value> = pairs
        .iter()
        .map(|(key, value)| match value {
            Some(value) => json!({"Key": key, "Value": value}),
            None => json!({"Key": key}),
        })
        .collect();
    Value::Array(entries)
}

/// RULE: a tag list that assigns one key twice is refused with
/// `InvalidTagParameterException` and ONE sentence for the whole service — "Tag key names
/// must be unique; you cannot have two keys with the same name but different values" is a
/// rule of the tag SET, so it reads the same whichever operation carried the list and
/// whichever key was repeated.
///
/// The rows are every operation of this service whose input carries a tag list — the four
/// creates that seed tags (`TagsList`, and `CreateChannel`'s own `Tags`) and the tagging
/// pair — crossed with the forms a repeat takes: the same value twice, two values for one
/// key, a key repeated behind unrelated ones, and a key repeated three times.
#[tokio::test]
async fn a_repeated_tag_key_is_refused_in_one_sentence() {
    let emulator = Emulator::new();
    let created = emulator
        .call(
            "CreateTrail",
            &json!({"Name": "tag-dup-trail", "S3BucketName": "tag-dup-bucket"}),
        )
        .await;
    let trail_arn = created
        .expect_ok("CreateTrail")
        .get("TrailARN")
        .and_then(Value::as_str)
        .expect("CreateTrail reports the trail's ARN")
        .to_string();

    // (case, the repeated tag list)
    let lists: Vec<(&str, Value)> = vec![
        (
            "one key, the same value twice",
            tags(&[("owner", Some("audit")), ("owner", Some("audit"))]),
        ),
        (
            "one key, two values",
            tags(&[("owner", Some("audit")), ("owner", Some("security"))]),
        ),
        (
            "a repeat behind unrelated keys",
            tags(&[
                ("stage", Some("prod")),
                ("team", Some("audit")),
                ("stage", None),
            ]),
        ),
        (
            "one key three times",
            tags(&[("team", None), ("team", Some("a")), ("team", Some("b"))]),
        ),
    ];

    // (the operation, the member its tag list arrives in, the rest of a request that reaches
    // the tag rules)
    let operations: Vec<(&str, &str, Value)> = vec![
        (
            "CreateTrail",
            "TagsList",
            json!({"Name": "tagged-trail", "S3BucketName": "tagged-trail-bucket"}),
        ),
        (
            "CreateEventDataStore",
            "TagsList",
            json!({"Name": "tagged-store"}),
        ),
        (
            "CreateDashboard",
            "TagsList",
            json!({"Name": "tagged-dashboard"}),
        ),
        (
            "CreateChannel",
            "Tags",
            json!({
                "Name": "tagged-channel",
                "Source": "Custom",
                "Destinations": [{
                    "Type": "EVENT_DATA_STORE",
                    "Location": "arn:aws:cloudtrail:us-east-1:000000000000:eventdatastore/\
                                 00000000-0000-0000-0000-000000000000",
                }],
            }),
        ),
        ("AddTags", "TagsList", json!({"ResourceId": trail_arn})),
        ("RemoveTags", "TagsList", json!({"ResourceId": trail_arn})),
    ];

    for (operation, member, request) in &operations {
        for (case, list) in &lists {
            let case = format!("{operation} with {case}");
            let mut body = request.clone();
            body[*member] = list.clone();
            let reply = emulator.call(operation, &body).await;
            reply.expect_error(&case, REFUSED_STATUS, "InvalidTagParameterException");
            assert_eq!(
                reply.message(),
                DUPLICATE_TAG_KEY,
                "case {case:?}: expected {DUPLICATE_TAG_KEY:?}, got {:?}",
                reply.message()
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The bound a ListPublicKeys window crossed
// ---------------------------------------------------------------------------

/// A wire timestamp (epoch seconds, as `awsJson1_1` writes one) for `millis`.
fn wire_time(millis: i64) -> Value {
    json!(millis as f64 / 1_000.0)
}

/// The caller's reading of the clock, in whole milliseconds since the epoch.
fn now_millis() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_millis(),
    )
    .expect("an instant in this era fits an i64 of milliseconds")
}

/// RULE: `ListPublicKeys` refuses a window whose start is after its upper bound with
/// `InvalidTimeRangeException`, naming the bound the request actually crossed — the END TIME
/// when the request stated one, and the CURRENT TIME when it did not, because an absent
/// `EndTime` means "the current time is used".
///
/// The rows differ in whether `EndTime` was stated and in how far the start lies past the
/// bound (a second, an hour, a year), plus a window entirely in the future with both bounds —
/// which still names the end time, since that is the bound it crossed.
#[tokio::test]
async fn a_window_refusal_names_the_bound_the_start_passed() {
    let emulator = Emulator::new();
    let now = now_millis();
    let hour = 3_600_000i64;
    let day = 86_400_000i64;

    let after_end = "Invalid input parameter! Start time is after end time";
    let after_now = "Invalid input parameter! Start time is after current time";

    // (case, StartTime, EndTime, the sentence the refusal must carry)
    let rows: Vec<(&str, i64, Option<i64>, &str)> = vec![
        ("a second into the future, no end time", now + 1_000, None, after_now),
        ("an hour into the future, no end time", now + hour, None, after_now),
        ("a day into the future, no end time", now + day, None, after_now),
        (
            "a year into the future, no end time",
            now + 365 * day,
            None,
            after_now,
        ),
        (
            "a second inverted, both bounds stated",
            now,
            Some(now - 1_000),
            after_end,
        ),
        (
            "an hour inverted, both bounds in the past",
            now - hour,
            Some(now - 2 * hour),
            after_end,
        ),
        (
            "inverted with both bounds in the future",
            now + 2 * hour,
            Some(now + hour),
            after_end,
        ),
    ];

    for (case, start, end, expected) in rows {
        let mut body = serde_json::Map::new();
        body.insert("StartTime".to_string(), wire_time(start));
        if let Some(end) = end {
            body.insert("EndTime".to_string(), wire_time(end));
        }
        let reply = emulator
            .call_in("ListPublicKeys", HOME_REGION, &Value::Object(body))
            .await;
        reply.expect_error(case, REFUSED_STATUS, "InvalidTimeRangeException");
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }

    // The control: a start at or before the current time with no end time states a window
    // the service answers, so the rows above refuse a crossed bound and not the absent
    // member.
    for (case, start) in [
        ("an hour back, no end time", now - hour),
        ("a day back, no end time", now - day),
    ] {
        emulator
            .call_in(
                "ListPublicKeys",
                HOME_REGION,
                &json!({"StartTime": wire_time(start)}),
            )
            .await
            .expect_ok(case);
    }
}

// ---------------------------------------------------------------------------
// How long a lookup attribute's value is allowed to be
// ---------------------------------------------------------------------------

/// The longest `AttributeValue` the member PUBLISHES, as `LookupAttributeValue`'s modelled
/// `@length` maximum states it and the member's own doc repeats ("the maximum length for the
/// AttributeValue is 2000 characters").
const ATTRIBUTE_VALUE_LIMIT: usize = 2_000;

/// RULE: a lookup whose attribute value is AT the published maximum or under it is served,
/// answering HTTP 200 whose `Events` list is present and empty when nothing satisfies it.
/// What a value PAST that maximum is refused with is asserted in
/// `tests/all/lookup_attribute_value_measure.rs`.
///
/// The rows span how a value reaches that length: plain characters alone, each of the
/// characters the member documents as weighing two on its own, and a value of plain
/// characters ending in a weighed one.
#[tokio::test]
async fn a_lookup_attribute_value_at_the_published_measure_is_served() {
    let emulator = Emulator::new();
    let plain = 'q';

    // (case, the value the attribute carries)
    let mut served: Vec<(String, String)> = vec![
        (
            "the published limit in plain characters".to_string(),
            plain.to_string().repeat(ATTRIBUTE_VALUE_LIMIT),
        ),
        (
            "one plain character".to_string(),
            plain.to_string(),
        ),
    ];
    for weighed in ['_', ' ', ',', '\n'] {
        // Half the published bound in a character the member documents as weighing two:
        // exactly the weighed measure.
        served.push((
            format!("{} weighed {weighed:?} characters", ATTRIBUTE_VALUE_LIMIT / 2),
            weighed.to_string().repeat(ATTRIBUTE_VALUE_LIMIT / 2),
        ));
        // Two short of the raw bound, one character of which weighs two: the measure is the
        // bound exactly.
        served.push((
            format!("the weighed bound ending in {weighed:?}"),
            format!(
                "{}{weighed}",
                plain.to_string().repeat(ATTRIBUTE_VALUE_LIMIT - 2)
            ),
        ));
    }

    for (case, value) in &served {
        let reply = emulator
            .call(
                "LookupEvents",
                &json!({"LookupAttributes": [
                    {"AttributeKey": "ResourceName", "AttributeValue": value},
                ]}),
            )
            .await;
        let answered = reply.expect_ok(case);
        let events = answered
            .get("Events")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?} ({} raw characters): expected an Events list in the answer, \
                     got {answered:?}",
                    value.chars().count()
                )
            });
        assert!(
            events.is_empty(),
            "case {case:?} ({} raw characters): expected an empty page for a value nothing \
             carries, got {events:?}",
            value.chars().count()
        );
    }

    // The control: the same lookup with a value a recorded call DOES carry selects it, so the
    // rows above report an empty page because nothing matched and not because every lookup
    // answers empty.
    emulator
        .call(
            "CreateTrail",
            &json!({"Name": "attribute-value-length-trail",
                    "S3BucketName": "attribute-value-length-bucket"}),
        )
        .await
        .expect_ok("CreateTrail");
    let matched = emulator
        .call(
            "LookupEvents",
            &json!({"LookupAttributes": [
                {"AttributeKey": "EventName", "AttributeValue": "CreateTrail"},
            ]}),
        )
        .await
        .expect_ok("the recorded call")
        .get("Events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !matched.is_empty(),
        "case \"the recorded call\": expected the served CreateTrail to be reported, got \
         {matched:?}"
    );
}

// ---------------------------------------------------------------------------
// A pagination token sealed for another request
// ---------------------------------------------------------------------------

/// RULE: a `NextToken` CloudTrail can read that was sealed for a DIFFERENT request is
/// refused with `InvalidNextTokenException` and its documented sentence for that class —
/// the token/request-mismatch sentence while the replay stays inside the event set the
/// marker was sealed over, whichever parameter it changed.
#[tokio::test]
async fn a_token_replayed_against_another_filter_states_the_documented_remedy() {
    let emulator = Emulator::new();
    for name in ["token-one", "token-two", "token-three"] {
        emulator
            .call(
                "CreateTrail",
                &json!({"Name": name, "S3BucketName": format!("{name}-bucket")}),
            )
            .await
            .expect_ok("CreateTrail");
    }

    let expected = "Your pagination token does not match your request";

    let issued = emulator
        .call(
            "LookupEvents",
            &json!({
                "MaxResults": 1,
                "LookupAttributes": [
                    {"AttributeKey": "EventName", "AttributeValue": "CreateTrail"},
                ],
            }),
        )
        .await
        .expect_ok("the first page")
        .get("NextToken")
        .and_then(Value::as_str)
        .expect("a page boundary issues a marker")
        .to_string();

    // (case, the parameters the replay sends the marker with)
    let replays: Vec<(&str, Value)> = vec![
        (
            "another value for the same attribute",
            json!({
                "LookupAttributes": [
                    {"AttributeKey": "EventName", "AttributeValue": "DeleteTrail"},
                ],
            }),
        ),
        ("every attribute dropped", json!({})),
    ];

    for (case, mut request) in replays {
        request["NextToken"] = json!(issued);
        let reply = emulator.call("LookupEvents", &request).await;
        reply.expect_error(case, REFUSED_STATUS, "InvalidNextTokenException");
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}

// ---------------------------------------------------------------------------
// How a length violation renders
// ---------------------------------------------------------------------------

/// One aggregation configuration, as the wire carries it. The template and the category
/// come from the model's own enums (`Template` -> API_ACTIVITY / RESOURCE_ACCESS /
/// USER_ACTIONS, `EventCategoryAggregation` -> Data).
fn aggregation(template: &str) -> Value {
    json!({ "Templates": [template], "EventCategory": "Data" })
}

/// One context key selector, as the wire carries it.
fn context_key_selector(key: &str) -> Value {
    json!({ "Type": "RequestContext", "Equals": [key] })
}

/// RULE: a value outside its modelled `@length` is stated in the AWS validation envelope with
/// the value slot left EMPTY — `Value at '<member>' failed to satisfy constraint: Member must
/// have length less than or equal to <max>` — whether the value is a LIST or a SCALAR.
///
/// The rows span the two list members `PutEventConfiguration` carries, each with several
/// counts past its own bound, and close with a scalar on another operation, so what is
/// asserted is the one rendering over both kinds of value and not one member's wording.
#[tokio::test]
async fn a_length_violation_echoes_no_value() {
    let emulator = Emulator::new();
    emulator
        .call(
            "CreateTrail",
            &json!({"Name": "length-trail", "S3BucketName": "length-trail-bucket"}),
        )
        .await
        .expect_ok("CreateTrail");

    // (case, the member, its modelled maximum, the entries the request carries)
    let mut rows: Vec<(String, &str, usize, Value)> = Vec::new();
    for count in [2usize, 3, 7] {
        let entries: Vec<Value> = (0..count)
            .map(|index| {
                aggregation(if index % 2 == 0 {
                    "API_ACTIVITY"
                } else {
                    "RESOURCE_ACCESS"
                })
            })
            .collect();
        rows.push((
            format!("{count} aggregation configurations"),
            "aggregationConfigurations",
            1,
            Value::Array(entries),
        ));
    }
    for count in [3usize, 5] {
        let entries: Vec<Value> = (0..count)
            .map(|index| context_key_selector(&format!("ctx:Key{index}")))
            .collect();
        rows.push((
            format!("{count} context key selectors"),
            "contextKeySelectors",
            2,
            Value::Array(entries),
        ));
    }

    for (case, member, maximum, entries) in &rows {
        // The walk spells a member in lowerCamel; the request spells it as the model does.
        let mut modelled = member.chars();
        let wire_member = match modelled.next() {
            Some(first) => first.to_uppercase().collect::<String>() + modelled.as_str(),
            None => String::new(),
        };
        let mut body = json!({"TrailName": "length-trail"});
        body[wire_member] = entries.clone();
        let expected = format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
             Member must have length less than or equal to {maximum}"
        );
        let reply = emulator.call("PutEventConfiguration", &body).await;
        reply.expect_error(case, REFUSED_STATUS, VALIDATION_EXCEPTION);
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }

    // The same rendering holds for a SCALAR outside its own `@length`: every CloudTrail
    // refusal the corpus records states the member and the bound and quotes nothing of the
    // value, so the rule above is about `@length` and not about collections alone.
    let reply = emulator
        .call(
            "ListInsightsData",
            &json!({"InsightSource": "ab", "DataType": "InsightsEvents"}),
        )
        .await;
    reply.expect_error(
        "a scalar below its modelled minimum length",
        REFUSED_STATUS,
        VALIDATION_EXCEPTION,
    );
    assert_eq!(
        reply.message(),
        "1 validation error detected: Value at 'insightSource' failed to satisfy \
         constraint: Member must have length greater than or equal to 3",
        "case a scalar below its modelled minimum length: expected an empty value slot, \
         got {:?}",
        reply.message()
    );
}
