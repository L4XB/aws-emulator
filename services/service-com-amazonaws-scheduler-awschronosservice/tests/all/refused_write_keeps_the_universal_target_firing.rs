// SPDX-License-Identifier: CC0-1.0

//! A write this service REFUSES leaves the schedule it names firing the universal target
//! the last ACCEPTED write stated: end to end over the wire through the real
//! `MultiServiceRouter`, with the managed message-broker service, Amazon SQS and IAM
//! mounted beside EventBridge Scheduler on ONE engine — so each row is judged where a
//! client observes it, in the state the CALLED service holds after the occurrence.
//!
//! RULE: a write EventBridge Scheduler refuses changes nothing about the schedule it
//! names, so the series the last accepted write armed keeps its occurrences, and at each
//! of them the universal target THAT write stated is invoked — the AWS SDK operation the
//! `arn:<partition>:scheduler:::aws-sdk:<service>:<operation>` ARN names, made under
//! `Target.RoleArn` with `Target.Input` as that operation's own request. A write the
//! service SERVES re-arms the series from the definition it states, so the occurrence
//! then makes the call that write named and not the one before it.
//!
//! The rows span the class rather than one recorded case: they differ along WHY the write
//! is refused (an operation of the called service that only reads; an operation that
//! service does not declare; the operation written in another case; a service named by its
//! endpoint prefix instead of its SDK service id; an `Input` missing a member the invoked
//! request requires; an expression that names no instant), along the OPERATION the refused
//! write is of (`UpdateSchedule` and `CreateSchedule`) and along the refusal's own class
//! (`ValidationException` at 400 and `ConflictException` at 409) — and the last row is a
//! write the service serves, which is what makes the rest falsifiable: a suite that
//! watched the original target fire whatever a write did would pass that row too.
//!
//! Nothing here waits for a fixed span: every row states its one occurrence [`LEAD`] seconds
//! after the write that states it, and each wait watches for the CONDITION it expects until a
//! generous deadline. The row whose write the service serves is armed on an instant far ahead
//! ([`A_DISTANT_INSTANT`]) and gets its occurrence from that served write itself, so no
//! verdict here depends on how fast the host ran a row's setup.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The scheduler request builder, the execution-role writer and the poll interval this
// crate's invocation suites share (`tests/all/schedule_invocation.rs`).
use crate::schedule_invocation::{
    at_expression_body, given_execution_role_granting, scheduler, seconds_from_now, POLL_INTERVAL,
};
// The emulator this suite needs, the configuration create and the called service's own tag
// reader, shared with the suite that asserts the universal broker target's invocation
// (`tests/all/universal_target_broker_invocation.rs`), so this one spells none again.
use crate::universal_target_broker_invocation::{emulator, given_tagged_configuration, tags_of};
use crate::wire_harness::{error_code, error_message};

/// The universal target every row's schedule is ARMED with: the message-broker service's
/// tag write, in the lowerCamelCase the AWS SDK family names an operation in.
const TARGET: &str = "arn:aws:scheduler:::aws-sdk:mq:createTags";

/// The IAM action that tag write publishes, which is the one a universal target naming it
/// is subject to ("Actions defined by Amazon MQ", IAM Service Authorization Reference).
const CREATE_TAGS: &str = "mq:CreateTags";

/// How far ahead of the write that states it a row's one occurrence falls. Pinned immediately
/// before that write, so the row's own further calls — the write and the read-back — are made
/// while the instant is still ahead however loaded the host is.
const LEAD: u64 = 8;

/// The expression a row whose write the service SERVES is ARMED with: an instant still far
/// ahead when the row ends, so that row's occurrence is the one its SERVED write states and
/// nothing can be invoked before that write lands.
const A_DISTANT_INSTANT: &str = "at(2099-01-01T00:00:00)";

/// How long a wait watches for the condition it expects: room for the invocation clock's
/// tick and the in-process call on a host running every suite at once, not a latency
/// expectation.
const PATIENCE: Duration = Duration::from_secs(90);

/// The tag key an occurrence's own request writes.
const MARKER_KEY: &str = "scheduled-marker";

/// The tag every configuration below is CREATED carrying, so the occurrence's tag write is
/// asserted beside a tag it did not write.
const PRESET_KEY: &str = "created-by";

/// See [`PRESET_KEY`].
const PRESET_VALUE: &str = "the configuration's own write";

/// The code this service models for a request it will not act on.
const VALIDATION: &str = "ValidationException";

/// The code this service models for a write that collides with a resource it already
/// holds.
const CONFLICT: &str = "ConflictException";

/// The WRITE a row makes against the schedule the occurrence was armed by.
#[derive(Debug, Clone, Copy)]
enum Write {
    /// An `UpdateSchedule` re-pointing the target at the universal ARN `arn`, stating
    /// `input` as the request that call would be made with.
    Retarget {
        arn: &'static str,
        input: &'static str,
    },
    /// An `UpdateSchedule` keeping the schedule's own target and restating its
    /// `ScheduleExpression` as `expression`.
    Reexpress { expression: &'static str },
    /// A `CreateSchedule` of the name the live schedule already holds, restating that
    /// schedule's own definition.
    Recreate,
    /// An `UpdateSchedule` keeping the universal target, restating the occurrence as an
    /// instant of its own and re-pointing the call's REQUEST at the row's SECOND
    /// configuration — the one write here the service serves.
    Repoint,
}

/// What the service answers that write, which is what the row then asserts the occurrence
/// did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// 400 `ValidationException`: the ARN names an operation no schedule invokes.
    UnsupportedApi,
    /// 400 `ValidationException`: the pair the value states names no call of a service.
    NoSuchCall,
    /// 400 `ValidationException`: the stated `Input` is not a request the named operation
    /// could be made from, naming the members it does not carry.
    MissingFields(&'static [&'static str]),
    /// 400 `ValidationException` whose WORDING belongs to the expression rule and is
    /// asserted where that rule lives (`tests/all/schedule_definition_rules.rs`), so this
    /// row holds the status, the code and the expression the message reports back.
    RefusedExpression,
    /// 409 `ConflictException` naming the schedule the create collides with.
    Conflict,
    /// 200: the write is SERVED, so the occurrence makes the call IT states.
    Served,
}

impl Answer {
    /// The HTTP status the answer carries.
    fn status(self) -> u16 {
        match self {
            Self::Conflict => 409,
            Self::Served => 200,
            _ => 400,
        }
    }

    /// The error code the answer carries, for an answer that is a refusal.
    fn code(self) -> &'static str {
        match self {
            Self::Conflict => CONFLICT,
            _ => VALIDATION,
        }
    }
}

/// One row of the table.
struct Row {
    case: &'static str,
    write: Write,
    answer: Answer,
}

const ROWS: &[Row] = &[
    Row {
        case: "an update re-pointing the schedule at a reading operation of the same service",
        write: Write::Retarget {
            arn: "arn:aws:scheduler:::aws-sdk:mq:listConfigurations",
            input: r#"{"MaxResults":5}"#,
        },
        answer: Answer::UnsupportedApi,
    },
    Row {
        case: "an update naming an operation that service does not declare",
        write: Write::Retarget {
            arn: "arn:aws:scheduler:::aws-sdk:mq:createTag",
            input: r#"{"Tags":{"one":"tag"}}"#,
        },
        answer: Answer::NoSuchCall,
    },
    Row {
        case: "an update writing the invoked operation in the capitalised form",
        write: Write::Retarget {
            arn: "arn:aws:scheduler:::aws-sdk:mq:CreateTags",
            input: r#"{"Tags":{"one":"tag"}}"#,
        },
        answer: Answer::NoSuchCall,
    },
    Row {
        // `states` is the endpoint prefix and the signing name of the service whose SDK
        // service id is `sfn`, and no AWS SDK names it so.
        case: "an update naming a service by its endpoint prefix instead of its SDK service id",
        write: Write::Retarget {
            arn: "arn:aws:scheduler:::aws-sdk:states:startExecution",
            input: r#"{"Name":"a run"}"#,
        },
        answer: Answer::NoSuchCall,
    },
    Row {
        case: "an update whose Input omits a member the invoked request requires",
        write: Write::Retarget {
            arn: "arn:aws:scheduler:::aws-sdk:sqs:sendMessage",
            input: r#"{"QueueUrl":"https://127.0.0.1/000000000000/orders"}"#,
        },
        answer: Answer::MissingFields(&["MessageBody"]),
    },
    Row {
        case: "an update restating the expression as one that names no instant",
        write: Write::Reexpress {
            expression: "at(the-first-of-never)",
        },
        answer: Answer::RefusedExpression,
    },
    Row {
        case: "a create of the name the schedule already holds",
        write: Write::Recreate,
        answer: Answer::Conflict,
    },
    Row {
        case: "an update the service serves, restating the instant and re-pointing the same \
               call at another configuration",
        write: Write::Repoint,
        answer: Answer::Served,
    },
];

/// What one prepared row carries into the assertions on its occurrence.
struct Prepared {
    case: &'static str,
    /// The configuration the ARMED schedule's own request names.
    configuration: String,
    /// The configuration the served write re-points that request at, for the row that
    /// makes one — the occurrence then tags THIS one and leaves the other alone.
    repointed: Option<String>,
    /// The tag value this row's request carries, so no two rows share a tag.
    marker: String,
}

/// The service and the operation a universal target's ARN names: the last two fields of
/// its resource, taken from the value the row's own write states.
fn call_named(arn: &str) -> (&str, &str) {
    match arn.rsplit_once(':') {
        Some((head, api)) => (head.rsplit(':').next().unwrap_or_default(), api),
        None => (arn, ""),
    }
}

/// The MESSAGE the row's refusal carries, or `None` for the one whose wording belongs to
/// another rule's own suite.
///
/// Every variable part is the request's: the operation and the service are the two fields
/// of the `Target.Arn` the write states, the members are the invoked request's own, and the
/// schedule is the one the create collides with.
fn refusal_message(answer: Answer, write: Write, name: &str) -> Option<String> {
    match (answer, write) {
        (Answer::UnsupportedApi, Write::Retarget { arn, .. }) => {
            let (_, api) = call_named(arn);
            Some(format!(
                "Invalid RequestJson provided. Reason {api} API is not supported."
            ))
        }
        (Answer::NoSuchCall, Write::Retarget { arn, .. }) => {
            let (service, api) = call_named(arn);
            Some(format!(
                "Invalid RequestJson provided. Reason The api {api} is not valid for the \
                 service aws-sdk:{service}."
            ))
        }
        (Answer::MissingFields(missing), _) => Some(format!(
            "Invalid RequestJson provided. Reason Request payload is missing the following \
             field(s): {}.",
            missing.join(", ")
        )),
        (Answer::Conflict, _) => Some(format!("Schedule {name} already exists.")),
        // The expression rule's own wording, and the rows whose answer states no refusal.
        _ => None,
    }
}

/// A configuration of the message-broker service called `name`, created carrying one tag of its
/// own through the create this crate's broker suites share: the ARN a tag write addresses it by.
async fn given_configuration(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    given_tagged_configuration(
        router,
        case,
        name,
        Some(json!({ PRESET_KEY: PRESET_VALUE })),
    )
    .await
}

/// The `Target` a schedule states for the universal call on `configuration`, tagging it
/// with `marker`.
fn tag_request(configuration: &str, marker: &str) -> String {
    json!({ "ResourceArn": configuration, "Tags": { MARKER_KEY: marker } }).to_string()
}

/// Every row: the write the service refuses leaves the schedule firing the universal
/// target the accepted write stated, and the write it serves re-points the call.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_write_leaves_the_schedule_firing_the_universal_target_it_was_armed_with() {
    let emulator = emulator();
    let mut prepared = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        prepared.push(armed_and_written(&emulator, index, row).await);
    }
    for state in &prepared {
        assert_the_occurrence_called_the_stored_target(&emulator, state).await;
    }
}

/// Arm one row's schedule on the universal target, make the row's own write against it,
/// and assert what the service answered and what it left stored.
async fn armed_and_written(
    emulator: &MultiServiceRouter,
    index: usize,
    row: &'static Row,
) -> Prepared {
    let case = row.case;
    let configuration = given_configuration(emulator, case, &format!("cfg-kept-{index}")).await;
    let repointed = match row.write {
        Write::Repoint => {
            Some(given_configuration(emulator, case, &format!("cfg-repointed-{index}")).await)
        }
        _ => None,
    };
    // The role holds the call's own action on every configuration the row names, so what
    // the occurrence acts on is decided by the STORED request and never by a permission
    // the row withheld.
    let mut grants = vec![(CREATE_TAGS, configuration.as_str())];
    if let Some(second) = &repointed {
        grants.push((CREATE_TAGS, second.as_str()));
    }
    let role =
        given_execution_role_granting(emulator, case, &format!("role-kept-{index}"), &grants).await;

    let marker = format!("row-{index}");
    let armed_input = tag_request(&configuration, &marker);
    // What the create ARMS. A row whose write is refused states its occurrence here, pinned
    // immediately before that create; the row whose write is SERVED is armed on an instant
    // still far ahead, so the occurrence it is judged on is the one its own served write
    // states and nothing is invoked before that write lands.
    let armed_expression = match row.write {
        Write::Repoint => A_DISTANT_INSTANT.to_string(),
        _ => format!("at({})", at_expression_body(seconds_from_now(LEAD))),
    };
    let name = format!("kept-{index}");
    let definition = json!({
        "ScheduleExpression": armed_expression,
        "ScheduleExpressionTimezone": "UTC",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "ENABLED",
        "Target": { "Arn": TARGET, "RoleArn": role, "Input": armed_input },
    });
    let (status, created) = scheduler(
        emulator,
        "POST",
        &format!("/schedules/{name}"),
        Some(definition.clone()),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSchedule answered {status} {created}"
    );

    // The row's own write, against the schedule that create armed. The served one states the
    // occurrence itself, pinned immediately before it goes.
    let repointed_input = repointed
        .as_ref()
        .map(|second| tag_request(second, &marker));
    let served_expression = format!("at({})", at_expression_body(seconds_from_now(LEAD)));
    let (method, uri, body) = match row.write {
        Write::Retarget { arn, input } => (
            "PUT",
            format!("/schedules/{name}"),
            json!({
                "ScheduleExpression": armed_expression,
                "ScheduleExpressionTimezone": "UTC",
                "FlexibleTimeWindow": { "Mode": "OFF" },
                "State": "ENABLED",
                "Target": { "Arn": arn, "RoleArn": role, "Input": input },
            }),
        ),
        Write::Reexpress {
            expression: restated,
        } => (
            "PUT",
            format!("/schedules/{name}"),
            json!({
                "ScheduleExpression": restated,
                "ScheduleExpressionTimezone": "UTC",
                "FlexibleTimeWindow": { "Mode": "OFF" },
                "State": "ENABLED",
                "Target": { "Arn": TARGET, "RoleArn": role, "Input": armed_input },
            }),
        ),
        Write::Recreate => ("POST", format!("/schedules/{name}"), definition),
        Write::Repoint => (
            "PUT",
            format!("/schedules/{name}"),
            json!({
                "ScheduleExpression": served_expression,
                "ScheduleExpressionTimezone": "UTC",
                "FlexibleTimeWindow": { "Mode": "OFF" },
                "State": "ENABLED",
                "Target": {
                    "Arn": TARGET,
                    "RoleArn": role,
                    "Input": repointed_input
                        .clone()
                        .expect("the served row states a second configuration"),
                },
            }),
        ),
    };
    let (status, answered) = scheduler(emulator, method, &uri, Some(body)).await;
    assert_eq!(
        status,
        row.answer.status(),
        "case {case:?}: expected the write to be answered {}, got {status} {answered}",
        row.answer.status()
    );
    if row.answer != Answer::Served {
        assert_eq!(
            error_code(&answered),
            row.answer.code(),
            "case {case:?}: expected the code {:?}, got {answered}",
            row.answer.code()
        );
        let reported = error_message(&answered);
        match refusal_message(row.answer, row.write, &name) {
            Some(expected) => assert_eq!(
                reported, expected,
                "case {case:?}: expected the message {expected:?}, got {reported:?}"
            ),
            // The one row whose wording belongs to another rule: it reports the value the
            // request carried back, which is what this suite holds it to.
            None => {
                let Write::Reexpress { expression } = row.write else {
                    panic!("case {case:?}: only the restated expression states no message");
                };
                assert!(
                    reported.contains(expression),
                    "case {case:?}: expected the refusal to report the expression \
                     {expression:?} the request carried, got {reported:?}"
                );
            }
        }
    }

    // What the service LEFT STORED: the definition the refused write did not change, or
    // the one the served write stated.
    let expected_input = match &repointed_input {
        Some(repointed) => repointed.clone(),
        None => armed_input.clone(),
    };
    let expected_expression = match row.write {
        Write::Repoint => served_expression.as_str(),
        _ => armed_expression.as_str(),
    };
    let (status, read) = scheduler(emulator, "GET", &format!("/schedules/{name}"), None).await;
    assert_eq!(
        (
            status,
            read["Target"]["Arn"].as_str(),
            read["Target"]["Input"].as_str(),
            read["ScheduleExpression"].as_str(),
        ),
        (
            200,
            Some(TARGET),
            Some(expected_input.as_str()),
            Some(expected_expression),
        ),
        "case {case:?}: expected GetSchedule to report the stored definition, got {status} \
         {read}"
    );

    Prepared {
        case,
        configuration,
        repointed,
        marker,
    }
}

/// One row's occurrence: the call the STORED request names is made, so the configuration
/// that request names carries the occurrence's tag beside the one its own create wrote —
/// and a configuration the stored request does not name carries no tag of the occurrence
/// at all.
async fn assert_the_occurrence_called_the_stored_target(
    emulator: &MultiServiceRouter,
    state: &Prepared,
) {
    let case = state.case;
    let called = match &state.repointed {
        Some(repointed) => repointed,
        None => &state.configuration,
    };
    let deadline = Instant::now() + PATIENCE;
    loop {
        let tags = tags_of(emulator, case, called).await;
        if tags[MARKER_KEY].as_str() == Some(state.marker.as_str()) {
            // The call ADDS its tags to the resource, so the one the configuration was
            // created with is still there.
            assert_eq!(
                tags[PRESET_KEY].as_str(),
                Some(PRESET_VALUE),
                "case {case:?}: expected the occurrence's tag write to leave the \
                 configuration's own tag in place, got {tags:?}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the occurrence to call the universal target {TARGET} \
             with the stored request, tagging {called} with {:?}, got {tags:?}",
            state.marker
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    if state.repointed.is_some() {
        let untouched: Value = tags_of(emulator, case, &state.configuration).await;
        assert!(
            untouched[MARKER_KEY].is_null(),
            "case {case:?}: expected the configuration the served write re-pointed the call \
             AWAY from to carry no tag of the occurrence, got {untouched:?}"
        );
    }
}
