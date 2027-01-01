// SPDX-License-Identifier: CC0-1.0

//! The wording of the refusal a reader answers an ARN member whose value names no resource it
//! can resolve, over the wire.
//!
//! Every ARN-valued member of this service documents the ARN of a resource —
//! "The ARN that identifies the Amazon Aurora or RDS database"
//! (`GetRDSDatabaseRecommendations$resourceArns`,
//! `GetRDSDatabaseRecommendationProjectedMetrics$resourceArn`), "The ARN that identifies the
//! Amazon ECS service" (`GetECSServiceRecommendations$serviceArns`,
//! `GetECSServiceRecommendationProjectedMetrics$serviceArn`), the ARNs an idle or license
//! reader narrows its answer by, and the ARN the preference API resolves a resource from — and
//! a value that is not such an ARN is refused with the service's OWN constant sentence for the
//! condition (`crate::state::INVALID_RESOURCE_ARN_MESSAGE`): one text for every value in the
//! class, naming neither the input member the value arrived on nor the value the request
//! carried, so no caller-supplied input is reflected back into the error body.
//!
//! So the reader of a resource's recommendation and the reader of its projected metrics answer
//! that one sentence byte for byte, as the two readers of an Amazon EC2 instance's analysis
//! answer the instance-ARN sentence of their own class
//! (`tests/all/instance_arn_refusal_wording.rs`).
//!
//! The suites below drive the class over a TABLE spanning what it generalises over — every form
//! a string that is no ARN takes, every form an ARN that is not of the member's kind takes, the
//! member it arrives on, whether that member is a list or a single value, and the reader it
//! arrives at — and assert the SAME sentence every time; the reported case is one row.
//!
//! Every call goes through the shared wire harness (`tests/all/harness.rs`), i.e. the same
//! `MultiServiceRouter::dispatch` the emulator's front door uses, so what is asserted is what a
//! client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::INVALID_RESOURCE_ARN_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, emulator_with_analysed_services_and_engine, error_code, make_analysis_due, opt_in,
    ACCOUNT, REGION,
};

/// The generic wording this service must never answer: a refusal built from a member name and
/// the value the request carried. Asserted absent on every row below, so a refusal that falls
/// back to a parameter template fails whatever its remaining text says.
const GENERIC_PARAMETER_PREFIX: &str = "The value supplied for parameter";

/// The window a projected-metrics reader requires beside its ARN: `stat`, `period`, `startTime`
/// and `endTime` are all required of each of them, and the values below are a valid window — a
/// fixed hour, so what a row is refused for is the ARN and nothing here depends on the clock.
fn projection_window() -> Value {
    json!({
        "stat": "Maximum",
        "period": 300,
        "startTime": 1_700_000_000,
        "endTime": 1_700_003_600,
    })
}

/// The members a row carries beside its ARN, for a reader whose model requires none.
fn no_other_members() -> Value {
    json!({})
}

/// One ARN-valued member of one reader: the operation, the member, whether the member is a LIST
/// of ARNs or a single one, the other members the operation's model requires, and an ARN of the
/// kind the member documents — the positive control, so each suite pins the WORDING of a
/// refusal rather than a reader that refuses every request.
struct ArnMember {
    operation: &'static str,
    member: &'static str,
    list: bool,
    other_members: fn() -> Value,
    accepted_arn: fn() -> String,
}

impl ArnMember {
    /// This reader's request carrying `value` in its ARN member, beside whatever else the
    /// operation requires.
    fn request(&self, value: &str) -> Value {
        let mut request = (self.other_members)();
        request[self.member] = if self.list {
            json!([value])
        } else {
            json!(value)
        };
        request
    }

    /// How a case names this row.
    fn case(&self, value: &str) -> String {
        format!("{}${} with {value:?}", self.operation, self.member)
    }
}

/// An Amazon RDS DB instance ARN, `arn:aws:rds:{region}:{accountId}:db:{resourceName}` — the
/// form `GetRDSDatabaseRecommendations$resourceArns` and
/// `GetRDSDatabaseRecommendationProjectedMetrics$resourceArn` document.
fn database_arn() -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:ledger")
}

/// An Amazon ECS service ARN,
/// `arn:aws:ecs:region:aws_account_id:service/cluster-name/service-name` — the form
/// `GetECSServiceRecommendations$serviceArns` and
/// `GetECSServiceRecommendationProjectedMetrics$serviceArn` document.
fn ecs_service_arn() -> String {
    format!("arn:aws:ecs:{REGION}:{ACCOUNT}:service/web/checkout")
}

/// An Amazon EBS volume ARN: one of the resource types `GetIdleRecommendations$resourceArns`
/// narrows its answer by.
fn volume_arn() -> String {
    format!("arn:aws:ec2:{REGION}:{ACCOUNT}:volume/vol-0123456789abcdef0")
}

/// An Amazon EC2 instance ARN: the resource `GetLicenseRecommendations$resourceArns` names, and
/// one of the two forms `GetEffectiveRecommendationPreferences$resourceArn` accepts.
fn instance_arn() -> String {
    format!("arn:aws:ec2:{REGION}:{ACCOUNT}:instance/i-0123456789abcdef0")
}

/// Every reader of this service whose ARN member has no refusal sentence of its own kind: both
/// readers of a database's analysis, both readers of an Amazon ECS service's, the two readers
/// that narrow by the ARNs of resources of any tracked type, and the preference reader that
/// resolves a resource from one. (The readers of an instance's, a volume's and a function's
/// analysis answer their own class sentences, pinned in
/// `tests/all/instance_arn_refusal_wording.rs` and `tests/all/requested_identifier_lists.rs`.)
const ARN_MEMBERS: [ArnMember; 7] = [
    ArnMember {
        operation: "GetRDSDatabaseRecommendations",
        member: "resourceArns",
        list: true,
        other_members: no_other_members,
        accepted_arn: database_arn,
    },
    ArnMember {
        operation: "GetRDSDatabaseRecommendationProjectedMetrics",
        member: "resourceArn",
        list: false,
        other_members: projection_window,
        accepted_arn: database_arn,
    },
    ArnMember {
        operation: "GetECSServiceRecommendations",
        member: "serviceArns",
        list: true,
        other_members: no_other_members,
        accepted_arn: ecs_service_arn,
    },
    ArnMember {
        operation: "GetECSServiceRecommendationProjectedMetrics",
        member: "serviceArn",
        list: false,
        other_members: projection_window,
        accepted_arn: ecs_service_arn,
    },
    ArnMember {
        operation: "GetIdleRecommendations",
        member: "resourceArns",
        list: true,
        other_members: no_other_members,
        accepted_arn: volume_arn,
    },
    ArnMember {
        operation: "GetLicenseRecommendations",
        member: "resourceArns",
        list: true,
        other_members: no_other_members,
        accepted_arn: instance_arn,
    },
    ArnMember {
        operation: "GetEffectiveRecommendationPreferences",
        member: "resourceArn",
        list: false,
        other_members: no_other_members,
        accepted_arn: instance_arn,
    },
];

/// The forms a string that is no Amazon Resource Name takes: not an ARN at all, an empty value,
/// a truncated one, an ARN missing its resource part, one missing its account and resource
/// fields, one whose partition field is empty, and one whose prefix is not `arn`. None of the
/// ARN members above carries a length or pattern constraint — `ResourceArn`, `ServiceArn` and
/// the list members are plain strings
/// (`smithy_query(query="shape",shape="ResourceArn,ServiceArn")`) — so every one of them
/// reaches the same validation.
fn values_that_are_no_arn() -> Vec<String> {
    vec![
        "not-an-arn".to_string(),
        String::new(),
        "arn:aws".to_string(),
        format!("arn:aws:rds:{REGION}:{ACCOUNT}:"),
        format!("arn:aws:rds:{REGION}"),
        format!("arn::rds:{REGION}:{ACCOUNT}:db:ledger"),
        format!("ARN:aws:rds:{REGION}:{ACCOUNT}:db:ledger"),
    ]
}

/// Opt the account in and make the analysis its enrollment starts DUE — the gate every
/// recommendation reader of this service applies — so the accepted-ARN control below is
/// answered rather than refused for the enrollment. The stored instant is moved back a span
/// rather than waited out ([`make_analysis_due`]), so the condition holds however fast or
/// loaded the host is.
async fn analysed(router: &MultiServiceRouter, engine: &Arc<engine::InMemoryEngine>) {
    opt_in(router).await;
    make_analysis_due(engine);
}

/// Assert `request` is refused `400 InvalidParameterValueException` carrying exactly the
/// service's ARN sentence, with neither the generic parameter template, nor the member the
/// value arrived on, nor the value itself anywhere in the body.
async fn assert_arn_refusal(
    router: &MultiServiceRouter,
    row: &ArnMember,
    value: &str,
) -> String {
    let case = row.case(value);
    let (status, body) = call(router, row.operation, row.request(value)).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the request to be refused with 400, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidParameterValueException",
        "case {case:?}: expected InvalidParameterValueException, got {body}"
    );
    let message = body["message"].as_str().unwrap_or_default().to_string();
    assert_eq!(
        message, INVALID_RESOURCE_ARN_MESSAGE,
        "case {case:?}: expected the service's sentence {INVALID_RESOURCE_ARN_MESSAGE:?}, got \
         {message:?}"
    );
    assert!(
        !message.contains(GENERIC_PARAMETER_PREFIX),
        "case {case:?}: the refusal must not be built from a parameter template, got {message:?}"
    );
    assert!(
        !message.contains(row.member),
        "case {case:?}: the refusal must not name the member the value arrived on, got \
         {message:?}"
    );
    assert!(
        value.is_empty() || !message.contains(value),
        "case {case:?}: the refusal must not echo the rejected value {value:?}, got {message:?}"
    );
    message
}

/// Assert this reader still answers an ARN of the kind its member documents, so the refusal
/// rows pin a wording rather than a reader that refuses every request.
async fn assert_accepted_arn_is_answered(router: &MultiServiceRouter, row: &ArnMember) {
    let arn = (row.accepted_arn)();
    let case = row.case(&arn);
    let (status, body) = call(router, row.operation, row.request(&arn)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: an ARN of the kind this member documents is answered, got {status}: \
         {body}"
    );
}

/// A value that is no Amazon Resource Name is refused with the service's ONE ARN sentence by
/// every reader that takes one, whichever member it arrived on and whatever else the request
/// carried — so the reader of a resource's recommendation and the reader of its projected
/// metrics answer the same text, byte for byte.
#[tokio::test]
async fn a_value_that_is_no_arn_is_refused_with_the_services_one_arn_sentence() {
    let (router, engine) = emulator_with_analysed_services_and_engine();
    analysed(&router, &engine).await;

    let mut messages: Vec<String> = Vec::new();
    for value in &values_that_are_no_arn() {
        for row in &ARN_MEMBERS {
            messages.push(assert_arn_refusal(&router, row, value).await);
        }
    }

    // ONE sentence for every reader and every row: the refusals are byte-identical.
    assert!(
        messages.windows(2).all(|pair| pair[0] == pair[1]),
        "every reader of an ARN answers ONE sentence, got {messages:?}"
    );

    for row in &ARN_MEMBERS {
        assert_accepted_arn_is_answered(&router, row).await;
    }
}

/// An ARN that IS one but is not of the kind its member documents is refused with that same
/// sentence: both readers of an Amazon ECS service's analysis judge the documented form
/// `arn:aws:ecs:region:aws_account_id:service/cluster-name/service-name`, and answer one text
/// for every value outside it.
#[tokio::test]
async fn both_readers_of_an_ecs_services_analysis_answer_one_arn_sentence() {
    let (router, engine) = emulator_with_analysed_services_and_engine();
    analysed(&router, &engine).await;

    // The forms a well-formed ARN that is not an Amazon ECS SERVICE ARN takes: another
    // service's resource, another ECS resource kind, a service ARN with no cluster part, one
    // with an empty cluster name, one whose account field is not an account id, and one with no
    // region.
    let not_an_ecs_service: Vec<String> = vec![
        instance_arn(),
        database_arn(),
        format!("arn:aws:ecs:{REGION}:{ACCOUNT}:cluster/web"),
        format!("arn:aws:ecs:{REGION}:{ACCOUNT}:task/web/0123456789abcdef"),
        format!("arn:aws:ecs:{REGION}:{ACCOUNT}:service/checkout"),
        format!("arn:aws:ecs:{REGION}:{ACCOUNT}:service//checkout"),
        format!("arn:aws:ecs:{REGION}:not-an-account:service/web/checkout"),
        format!("arn:aws:ecs::{ACCOUNT}:service/web/checkout"),
    ];

    let ecs_readers: [&ArnMember; 2] = [
        &ARN_MEMBERS[2], // GetECSServiceRecommendations$serviceArns
        &ARN_MEMBERS[3], // GetECSServiceRecommendationProjectedMetrics$serviceArn
    ];

    let mut messages: Vec<String> = Vec::new();
    for value in &not_an_ecs_service {
        for row in ecs_readers {
            messages.push(assert_arn_refusal(&router, row, value).await);
        }
    }

    assert!(
        messages.windows(2).all(|pair| pair[0] == pair[1]),
        "both readers of an Amazon ECS service's analysis answer ONE sentence, got {messages:?}"
    );

    for row in ecs_readers {
        assert_accepted_arn_is_answered(&router, row).await;
    }
}
