// SPDX-License-Identifier: CC0-1.0

//! A rule of the account's DEFAULT event bus whose `EventPattern` filters on a member of
//! `detail`, driven against the emulator a customer STARTS — the built binary on its own TLS
//! port, with request authentication on and every call signed as an SDK signs it — and read
//! where a consumer reads it: on the Amazon SQS queue the rule targets.
//!
//! The RULE pinned here: **an ENABLED rule of the `default` bus matches a published event when
//! EVERY member of its `EventPattern` matches — the event's `source` is ANY value of the
//! pattern's `source` list (a source reserved to an AWS service may be listed beside a custom
//! one, and only a pattern may name it), its `detail-type` is a value of that list, and the
//! content filter nested under `detail` admits the value the event's `detail` carries at that
//! path — and a matched event is handed to every target the rule carries, so a queue target
//! whose own `Policy` grants `events.amazonaws.com` `sqs:SendMessage` receives one message whose
//! body is the whole envelope (`version`, `id`, `detail-type`, `source`, `account`, `time`,
//! `region`, `resources`, `detail`). An event the pattern does not admit, one published while
//! the rule is `DISABLED`, and one whose target queue scopes its grant by `aws:SourceArn` to
//! ANOTHER rule reach that queue not at all — while `PutEvents` accepts the entry either way
//! (`FailedEntryCount` 0), because an entry no rule delivered is not a failed entry.**
//!
//! Sources: `PutEvents` for the batch and its per-entry `EventId`; `PutRule` for the pattern
//! (the model constrains `EventPattern` by `@length` alone, so the matcher's semantics are
//! documented behaviour) and for the two rule states; `PutTargets` for "for Lambda functions,
//! Amazon SNS topics and Amazon SQS queues, EventBridge relies on resource-based policies",
//! which is why the queue's own document decides each hand-over; and the EventBridge
//! event-structure reference for the envelope members.
//!
//! What this adds to the suites that already pin the matcher in process
//! (`services/service-com-amazonaws-eventbridge-awsevents/tests/all/\
//! nested_content_matcher_queue_delivery.rs`) and to the started-emulator suites of
//! the same arm (`crate::events_custom_bus_delivery_for_a_long_polling_consumer` and
//! `crate::events_rule_state_arm_on_a_started_emulator`, which drive a CUSTOM bus) is the bus
//! none of them uses: the account's DEFAULT one, whose rules carry no bus segment in their ARN
//! (`arn:aws:events:<region>:<account>:rule/<name>`) — which is what a client writing its target
//! queue's `aws:SourceArn` condition BEFORE the rule exists has to be able to construct.
//!
//! The rows span the class rather than one case: which MEMBER of the pattern decides the verdict
//! (the source list, the detail-type list, the filtered member of `detail`, or no `detail`
//! clause at all), which MATCH TYPE the filter uses (`prefix`, `suffix`, `anything-but`), the
//! rule's STATE, how the target queue SCOPES its grant, and whether that grant was written
//! before or after the rule existed.
//!
//! Starting the binary costs what starting the emulator costs, so ONE start serves every row,
//! and the harness it is started and called through is the shared one
//! ([`crate::cfn_deployed_pipeline_on_a_started_emulator::Started`]) with the events/SQS helpers
//! of [`crate::events_custom_bus_delivery_for_a_long_polling_consumer`]. Every absence is read
//! only after a CONTROL rule of the same bus has already received the same publication, so a row
//! that expects no delivery is decided by what the routing pass did rather than by how fast the
//! host is.

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;
use crate::events_custom_bus_delivery_for_a_long_polling_consumer::{
    collected, document, markers, queue, served, sqs, watched,
};

/// The two sources every row's pattern lists: one RESERVED to an AWS service — which a pattern
/// may name and no caller may publish under — beside the caller's own.
const RESERVED_SOURCE: &str = "aws.codecommit";
const SOURCE: &str = "com.example.review-gates";

/// A second custom source, listed by no row's rule and matched by the control alone: the row
/// that publishes under it is the one testing the `source` list itself.
const OTHER_SOURCE: &str = "com.example.other-gates";

/// The detail type every row's pattern lists, and one no row's pattern lists.
const DETAIL_TYPE: &str = "CodeCommit Approval Rule Template Change";
const OTHER_DETAIL_TYPE: &str = "CodeCommit Repository State Change";

/// The member of `detail` the rows filter on, and the member every publication carries so a
/// drained envelope says which row published it (the one
/// [`crate::events_custom_bus_delivery_for_a_long_polling_consumer::markers`] reads).
const FILTERED_MEMBER: &str = "approvalRuleTemplateName";
const MARKER_MEMBER: &str = "marker";

/// The prefix the filtering rows compare against: a name, which the matching publications
/// extend and the non-matching one only contains.
const STEM: &str = "review-gate-6dfe220e727f";

/// The control rule of the same bus, and the queue it targets: it carries no `detail` clause at
/// all, so it receives every publication below, and its arrival is what says the routing pass
/// for that publication is over.
const CONTROL_RULE: &str = "art-liveness-control";

/// The wait every look names, which is what paces the loops: a queue holding a message answers
/// sooner ("if a message is available, the call returns sooner than `WaitTimeSeconds`").
const WAIT: Option<u32> = Some(1);

/// The target id every rule here carries.
const TARGET_ID: &str = "art-queue";

/// How the row's target queue scopes the grant in its own `Policy`.
#[derive(Clone, Copy)]
enum Grant {
    /// `ArnEquals` on the ARN of the rule that invokes it, written once the rule exists.
    TheInvokingRule,
    /// The same grant, written BEFORE the rule exists from the ARN form a client constructs
    /// for a rule of the `default` bus.
    TheInvokingRuleUpFront,
    /// The same grant naming ANOTHER rule of the bus, which authorizes that rule's deliveries
    /// and no others.
    AnotherRule,
}

/// One row: what varies, and what it expects on the row's own queue.
struct Row {
    case: &'static str,
    /// The `detail` half of the rule's pattern, or `Value::Null` for a pattern with none.
    detail_pattern: fn() -> Value,
    /// The rule's state.
    state: &'static str,
    /// How the target queue scopes its grant.
    grant: Grant,
    /// The source and detail type the publication carries.
    source: &'static str,
    detail_type: &'static str,
    /// The `detail` document the publication carries, beside its marker.
    detail: fn() -> Value,
    /// Whether the event reaches this row's queue.
    delivered: bool,
}

/// The filtered member compared against [`STEM`] by one END of its value.
fn prefix_filter() -> Value {
    json!({ FILTERED_MEMBER: [{ "prefix": STEM }] })
}

fn suffix_filter() -> Value {
    json!({ FILTERED_MEMBER: [{ "suffix": "-liveness" }] })
}

/// A filter on another member of the same document, excluding one value of it.
fn anything_but_filter() -> Value {
    json!({ "event": [{ "anything-but": ["approvalRuleTemplateDeleted"] }] })
}

/// No `detail` clause at all: the source list and the detail type decide the match alone.
fn no_filter() -> Value {
    Value::Null
}

/// The detail a matching publication carries: a name the prefix admits and the suffix ends in.
fn liveness_detail() -> Value {
    json!({ FILTERED_MEMBER: format!("{STEM}-liveness") })
}

/// The detail of a publication the prefix filter does NOT admit: the stem is there, and not at
/// the start.
fn trailing_stem_detail() -> Value {
    json!({ FILTERED_MEMBER: format!("other-{STEM}") })
}

/// The detail of the publication the `anything-but` row admits.
fn updated_detail() -> Value {
    json!({
        FILTERED_MEMBER: format!("{STEM}-updated"),
        "event": "approvalRuleTemplateUpdated",
    })
}

/// The rows.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a prefix matcher under detail the publication satisfies",
            detail_pattern: prefix_filter,
            state: "ENABLED",
            grant: Grant::TheInvokingRule,
            source: SOURCE,
            detail_type: DETAIL_TYPE,
            detail: liveness_detail,
            delivered: true,
        },
        Row {
            case: "a prefix matcher the publication's own value does not start with",
            detail_pattern: prefix_filter,
            state: "ENABLED",
            grant: Grant::TheInvokingRule,
            source: SOURCE,
            detail_type: DETAIL_TYPE,
            detail: trailing_stem_detail,
            delivered: false,
        },
        Row {
            case: "a source the pattern's source list does not name",
            detail_pattern: prefix_filter,
            state: "ENABLED",
            grant: Grant::TheInvokingRule,
            source: OTHER_SOURCE,
            detail_type: DETAIL_TYPE,
            detail: liveness_detail,
            delivered: false,
        },
        Row {
            case: "a detail type the pattern's detail-type list does not name",
            detail_pattern: prefix_filter,
            state: "ENABLED",
            grant: Grant::TheInvokingRule,
            source: SOURCE,
            detail_type: OTHER_DETAIL_TYPE,
            detail: liveness_detail,
            delivered: false,
        },
        Row {
            case: "a pattern with no detail clause at all",
            detail_pattern: no_filter,
            state: "ENABLED",
            grant: Grant::TheInvokingRule,
            source: SOURCE,
            detail_type: DETAIL_TYPE,
            detail: trailing_stem_detail,
            delivered: true,
        },
        Row {
            case: "a suffix matcher under detail the publication ends with",
            detail_pattern: suffix_filter,
            state: "ENABLED",
            grant: Grant::TheInvokingRule,
            source: SOURCE,
            detail_type: DETAIL_TYPE,
            detail: liveness_detail,
            delivered: true,
        },
        Row {
            case: "an anything-but matcher the publication's value falls outside",
            detail_pattern: anything_but_filter,
            state: "ENABLED",
            grant: Grant::TheInvokingRule,
            source: SOURCE,
            detail_type: DETAIL_TYPE,
            detail: updated_detail,
            delivered: true,
        },
        Row {
            case: "the same pattern on a rule that is DISABLED",
            detail_pattern: prefix_filter,
            state: "DISABLED",
            grant: Grant::TheInvokingRule,
            source: SOURCE,
            detail_type: DETAIL_TYPE,
            detail: liveness_detail,
            delivered: false,
        },
        Row {
            case: "a queue whose grant is scoped by aws:SourceArn to another rule",
            detail_pattern: prefix_filter,
            state: "ENABLED",
            grant: Grant::AnotherRule,
            source: SOURCE,
            detail_type: DETAIL_TYPE,
            detail: liveness_detail,
            delivered: false,
        },
        Row {
            case: "a grant written from the constructed rule ARN before the rule existed",
            detail_pattern: prefix_filter,
            state: "ENABLED",
            grant: Grant::TheInvokingRuleUpFront,
            source: SOURCE,
            detail_type: DETAIL_TYPE,
            detail: liveness_detail,
            delivered: true,
        },
    ]
}

/// The whole pattern a row's rule carries: the two sources, the detail type, and the row's own
/// `detail` clause where it has one.
fn pattern(detail_pattern: &Value) -> Value {
    let mut pattern = json!({
        "source": [RESERVED_SOURCE, SOURCE],
        "detail-type": [DETAIL_TYPE],
    });
    if !detail_pattern.is_null() {
        pattern["detail"] = detail_pattern.clone();
    }
    pattern
}

/// The Region the harness signs its calls for, read off an ARN this service minted rather than
/// restated here, so this suite and that harness cannot disagree about it.
fn region_of(arn: &str) -> String {
    arn.split(':')
        .nth(3)
        .unwrap_or_else(|| panic!("the minted ARN {arn:?} names a Region"))
        .to_string()
}

/// The ARN a client addresses the rule `rule` of the account's `default` bus by, built from the
/// documented form — a rule of that bus carries no bus segment — which is what a client writing
/// its target queue's policy FIRST has to be able to construct.
fn constructed_rule_arn(region: &str, rule: &str) -> String {
    format!(
        "arn:aws:events:{region}:{}:rule/{rule}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// A rule of the `default` bus called `name`, carrying `pattern` and `state` and targeting the
/// queue `queue_arn`; answers the ARN this service minted for it.
fn given_rule(
    started: &Started,
    case: &str,
    name: &str,
    pattern: &Value,
    state: &str,
    queue_arn: &str,
) -> String {
    let ruled = served(
        started,
        case,
        "PutRule",
        &json!({ "Name": name, "EventPattern": pattern.to_string(), "State": state }),
    );
    let rule_arn = ruled["RuleArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no RuleArn in {ruled}"))
        .to_string();
    let targeted = served(
        started,
        case,
        "PutTargets",
        &json!({ "Rule": name, "Targets": [{ "Id": TARGET_ID, "Arn": queue_arn }] }),
    );
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "case {case:?}: the queue target must be accepted, got {targeted}"
    );
    rule_arn
}

/// Write `document` as the queue's `Policy`, which is what a client does once it knows the ARN
/// of the rule whose deliveries that queue admits.
fn write_policy(started: &Started, case: &str, url: &str, document: &str) {
    sqs(
        started,
        case,
        "SetQueueAttributes",
        &json!({ "QueueUrl": url, "Attributes": { "Policy": document } }),
    );
}

/// Publish one entry carrying `marker` in its detail, and answer the `EventId` it was accepted
/// under.
fn publish(
    started: &Started,
    case: &str,
    source: &str,
    detail_type: &str,
    detail: &Value,
) -> String {
    let answered = served(
        started,
        case,
        "PutEvents",
        &json!({ "Entries": [{
            "Source": source,
            "DetailType": detail_type,
            "Detail": detail.to_string(),
        }]}),
    );
    // Accepted whether or not any rule matched it: an entry no rule delivered is not a failed
    // entry.
    assert_eq!(
        answered["FailedEntryCount"],
        json!(0),
        "case {case:?}: the entry must be accepted, got {answered}"
    );
    answered["Entries"][0]["EventId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no EventId in {answered}"))
        .to_string()
}

/// The envelope `messages` carries for `marker`, when one of them carries it.
fn envelope_for(messages: &[Value], marker: &str) -> Option<Value> {
    messages.iter().find_map(|message| {
        let body = message["Body"].as_str()?;
        let envelope: Value = serde_json::from_str(body).ok()?;
        let carried = envelope.pointer(&format!("/detail/{MARKER_MEMBER}"))?.as_str()?;
        (carried == marker).then_some(envelope)
    })
}

/// The envelope members a delivered event carries, with the values this publication fixes.
/// Source: the EventBridge event-structure reference, and the `PutEvents` entry the event was
/// built from.
fn assert_envelope(
    case: &str,
    envelope: &Value,
    region: &str,
    event_id: &str,
    source: &str,
    detail_type: &str,
    detail: &Value,
) {
    for (member, expected) in [
        ("version", json!("0")),
        ("id", json!(event_id)),
        ("detail-type", json!(detail_type)),
        ("source", json!(source)),
        ("account", json!(engine::EMULATOR_ACCOUNT_ID)),
        ("region", json!(region)),
        ("resources", json!([])),
        ("detail", detail.clone()),
    ] {
        assert_eq!(
            envelope[member], expected,
            "case {case:?}: expected the delivered envelope's {member} to be {expected}, got \
             {envelope}"
        );
    }
    assert!(
        envelope["time"].as_str().is_some_and(|time| !time.is_empty()),
        "case {case:?}: the delivered envelope carries the event's time, got {envelope}"
    );
}

/// RULE: every member of a default-bus rule's pattern decides the match, a matched event reaches
/// each target the rule carries under that target's own grant, and an event the pattern, the
/// rule's state or the target's grant withholds reaches it not at all.
#[test]
fn a_default_bus_rule_filtering_on_detail_delivers_exactly_what_it_admits() {
    let started = Started::start();

    // The control: a rule of the same bus scoped to the two sources published below and nothing
    // else, so every publication reaches its queue. Its arrival is what says the routing pass
    // for that publication is over, which is what makes an ABSENCE on a row's own queue a
    // decision rather than a race.
    let (control_url, control_queue_arn) =
        queue(&started, CONTROL_RULE, "art-liveness-control-queue", None);
    let control_rule_arn = given_rule(
        &started,
        CONTROL_RULE,
        CONTROL_RULE,
        &json!({ "source": [SOURCE, OTHER_SOURCE] }),
        "ENABLED",
        &control_queue_arn,
    );
    let region = region_of(&control_rule_arn);
    assert_eq!(
        control_rule_arn,
        constructed_rule_arn(&region, CONTROL_RULE),
        "a rule of the default bus is minted at the ARN a client constructs for it, got \
         {control_rule_arn:?}"
    );
    write_policy(
        &started,
        CONTROL_RULE,
        &control_url,
        &document(&control_queue_arn, Some(&control_rule_arn)),
    );

    // One rule and one queue per row, each admitting only what that row scopes it to.
    let mut sinks: Vec<String> = Vec::new();
    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let rule = format!("art-rule-{index}");
        let constructed = constructed_rule_arn(&region, &rule);
        let up_front = |queue_arn: &str| document(queue_arn, Some(&constructed));
        let (url, queue_arn) = match row.grant {
            Grant::TheInvokingRuleUpFront => queue(
                &started,
                case,
                &format!("art-queue-{index}"),
                Some(&up_front),
            ),
            _ => queue(&started, case, &format!("art-queue-{index}"), None),
        };
        let rule_arn = given_rule(
            &started,
            case,
            &rule,
            &pattern(&(row.detail_pattern)()),
            row.state,
            &queue_arn,
        );
        assert_eq!(
            rule_arn, constructed,
            "case {case:?}: a rule of the default bus is minted at the ARN a client constructs, \
             got {rule_arn:?}"
        );
        match row.grant {
            // Already written, from the ARN the client constructed before the rule existed.
            Grant::TheInvokingRuleUpFront => {}
            Grant::TheInvokingRule => write_policy(
                &started,
                case,
                &url,
                &document(&queue_arn, Some(&rule_arn)),
            ),
            Grant::AnotherRule => write_policy(
                &started,
                case,
                &url,
                &document(
                    &queue_arn,
                    Some(&constructed_rule_arn(&region, "art-some-other-rule")),
                ),
            ),
        }
        sinks.push(url);
    }

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let marker = format!("row-{index}");
        let mut detail = (row.detail)();
        detail[MARKER_MEMBER] = json!(&marker);
        let event_id = publish(&started, case, row.source, row.detail_type, &detail);

        // The control received this publication, so its routing pass is over and what the row's
        // own queue holds now is this row's verdict.
        let on_control = collected(&started, case, &control_url, WAIT, 1);
        assert!(
            envelope_for(&on_control, &marker).is_some(),
            "case {case:?}: the control rule of the same bus must receive every publication, so \
             an absence on the row's queue is a decision; it received {:?}",
            markers(&on_control)
        );

        let url = &sinks[index];
        if row.delivered {
            let held = collected(&started, case, url, WAIT, 1);
            let delivered = envelope_for(&held, &marker).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the matched event must reach the rule's queue target; it \
                     held {:?}",
                    markers(&held)
                )
            });
            assert_envelope(
                case,
                &delivered,
                &region,
                &event_id,
                row.source,
                row.detail_type,
                &detail,
            );
        } else {
            let seen = watched(&started, case, url, WAIT);
            assert!(
                envelope_for(&seen, &marker).is_none(),
                "case {case:?}: this event reaches the rule's queue not at all, yet it held {:?}",
                markers(&seen)
            );
        }
    }
}
