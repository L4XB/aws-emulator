// SPDX-License-Identifier: CC0-1.0

//! How a StackSet deployment fans out over its TARGET REGIONS when one of them cannot be
//! deployed, end to end over the awsQuery wire.
//!
//! RULE under test: **deploying a stack instance is deploying that instance's own stack, so the
//! PRE-DEPLOYMENT existence check every operation that deploys a template runs runs for it too:
//! a resource the instance would create under a physical name the service that owns the type
//! already holds in that Region cannot be created, so CloudFormation refuses that instance's
//! deployment itself — nothing is asked of any owning service, the failure is recorded as the
//! validation result it is (`DescribeEvents` reports an `OperationEvent` whose `EventType` is
//! `VALIDATION_ERROR`, naming the validation and the collision), and the instance reports the
//! summary over the stage's errors. What that failure then does to the OPERATION is the
//! tolerance's to say: `FailureToleranceCount` is "the number of accounts per Region this
//! operation can fail in before CloudFormation stops the operation in that Region. If the
//! operation is stopped in a Region, CloudFormation doesn't attempt the operation in any
//! subsequent Regions" — so a Region whose failures stay WITHIN the tolerance leaves the
//! operation `SUCCEEDED` and the Regions after it deployed, and one that EXCEEDS it fails the
//! operation and leaves the deployments of the subsequent Regions `CANCELLED`, with nothing
//! created there.**
//!
//! Why it matters: the tolerance is the whole mechanism by which an operator fans a stack set
//! out and absorbs expected per-target failures, and the `VALIDATION_ERROR` event is the only
//! place the cause of a target's failure is named — the instance's own `StatusReason` is just a
//! pointer to it.
//!
//! The rows span what the rule generalises over: the tolerance the request asks for against
//! the failures a Region really has (one failure within a tolerance of one, one failure past a
//! tolerance of zero), HOW the target Regions are performed — one at a time, all at once
//! (`PARALLEL`, where no Region is subsequent to another), and a request that states no
//! `OperationPreferences` at all and is held to the documented defaults — and the control
//! where the name is free in every Region, so nothing fails at all.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::early_validation::{
    already_exists, resource_path, validation_failure_summary, NAME_CONFLICT_VALIDATION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::stack_sets::{
    detailed_status, operation_status,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, member, router, xml_blocks, xml_text, REGION};

/// The Region this deployment reaches FIRST, and the one whose name is already taken.
const FIRST_REGION: &str = REGION;

/// The Region after it, which is deployed or left unattempted depending on the tolerance.
const SECOND_REGION: &str = "us-west-2";

/// A target account beside the emulator's own (`Account` is `@pattern("^[0-9]{12}$")`).
const ACCOUNT: &str = "111111111111";

/// The logical id the template declares its named resource under.
const LOGICAL_ID: &str = "Param";

/// The CloudFormation type of that resource, which the validation's own reason names.
const RESOURCE_TYPE: &str = "AWS::SSM::Parameter";

/// The `EventType` an operation event about a failed validation carries, from the model's
/// `EventType` enum (`[STACK_EVENT, PROGRESS_EVENT, VALIDATION_ERROR, PROVISIONING_ERROR,
/// HOOK_INVOCATION_ERROR]`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// `OperationEvent$ValidationStatus` for a validation that failed, from the model's
/// `ValidationStatus` enum (`[FAILED, SKIPPED]`).
const VALIDATION_FAILED: &str = "FAILED";

/// The physical name every instance's template asks for, which is what collides.
fn parameter_name(stack_set: &str) -> String {
    format!("/{stack_set}/held")
}

/// The template every instance deploys: one resource whose physical name the template SPELLS,
/// so the existence check has a name to ask about.
fn named_parameter(stack_set: &str) -> String {
    json!({
        "Resources": {
            LOGICAL_ID: {
                "Type": RESOURCE_TYPE,
                "Properties": {
                    "Name": parameter_name(stack_set),
                    "Type": "String",
                    "Value": "the value the stack set deploys",
                },
            },
        },
    })
    .to_string()
}

/// AWS Systems Manager's `X-Amz-Target` prefix, from its model's service shape
/// (`com.amazonaws.ssm#AmazonSSM`), which speaks awsJson1_1.
const SSM_TARGET_PREFIX: &str = "AmazonSSM";

/// One Systems Manager call in `region`, over the awsJson1_1 wire its model declares: a
/// physical name is held PER REGION, so a case plants and reads the name in the Region it is
/// about.
async fn ssm_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/ssm/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://ssm.{region}.amazonaws.com/"))
        .header("host", format!("ssm.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{SSM_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization)
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Systems Manager request");
    let response = router.dispatch(request).await;
    let status_code = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status_code, parsed)
}

/// Whether Systems Manager holds a parameter under `name` in `region` — what says whether a
/// Region was really deployed, read from the service that OWNS the resource.
async fn holds_parameter(router: &MultiServiceRouter, region: &str, name: &str) -> bool {
    let (code, _) = ssm_in(router, region, "GetParameter", &json!({"Name": name})).await;
    code == 200
}

/// Plant the name a later deployment asks for, as a client that created it out of band would.
async fn plant_parameter(router: &MultiServiceRouter, region: &str, name: &str) {
    let (code, body) = ssm_in(
        router,
        region,
        "PutParameter",
        &json!({"Name": name, "Type": "String", "Value": "planted", "Overwrite": true}),
    )
    .await;
    assert_eq!(
        code, 200,
        "planting {name} in {region} must succeed, got {code} {body}"
    );
}

/// How long a case gives a deployment to reach its terminal status: far longer than anything
/// this service's own transitions take, so a loaded host cannot fail a row — the condition,
/// not the clock, ends the wait.
const SETTLED_DEADLINE: Duration = Duration::from_secs(120);

/// How often the loop below looks again.
const POLL_EVERY: Duration = Duration::from_millis(50);

/// The `DescribeStackSetOperation` body of `operation_id` once its `Status` is terminal.
async fn settled_operation(
    case: &str,
    router: &MultiServiceRouter,
    stack_set: &str,
    operation_id: &str,
) -> String {
    let deadline = Instant::now() + SETTLED_DEADLINE;
    let mut last = String::new();
    while Instant::now() < deadline {
        let (code, body) = call_in(
            router,
            FIRST_REGION,
            "DescribeStackSetOperation",
            &[
                member("StackSetName", stack_set),
                member("OperationId", operation_id),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStackSetOperation must answer 200, got {code} {body}"
        );
        if !operation_status::is_in_flight(&xml_text(&body, "Status").unwrap_or_default()) {
            return body;
        }
        last = body;
        tokio::time::sleep(POLL_EVERY).await;
    }
    panic!("case {case:?}: the deployment never left its in-flight status: {last}")
}

/// The `(DetailedStatus, StatusReason, StackId)` of one instance of `stack_set`.
async fn instance(
    case: &str,
    router: &MultiServiceRouter,
    stack_set: &str,
    region: &str,
) -> (String, String, String) {
    let (code, body) = call_in(
        router,
        FIRST_REGION,
        "ListStackInstances",
        &[
            member("StackSetName", stack_set),
            member("StackInstanceAccount", ACCOUNT),
            member("StackInstanceRegion", region),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListStackInstances must answer 200, got {code} {body}"
    );
    (
        xml_text(&body, "DetailedStatus").unwrap_or_default(),
        xml_text(&body, "StatusReason").unwrap_or_default(),
        xml_text(&body, "StackId").unwrap_or_default(),
    )
}

/// Every `(ValidationName, ValidationStatus, ValidationStatusReason, ValidationPath)` the
/// FAILED events of one stack report, as `DescribeEvents` carries them.
///
/// `EventFilter$FailedEvents` is documented to "only return failed events within the
/// operation … This helps quickly identify root causes for a failed operation", so this is
/// exactly the read a client drilling into a failed target makes.
async fn validation_errors(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    stack_id: &str,
) -> Vec<(String, String, String, String)> {
    let (code, body) = call_in(
        router,
        region,
        "DescribeEvents",
        &[
            member("StackName", stack_id),
            member("Filters.FailedEvents", "true"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeEvents must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "EventType").as_deref() == Some(VALIDATION_ERROR))
        .map(|event| {
            (
                xml_text(event, "ValidationName").unwrap_or_default(),
                xml_text(event, "ValidationStatus").unwrap_or_default(),
                xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                xml_text(event, "ValidationPath").unwrap_or_default(),
            )
        })
        .collect()
}

/// One row: the preferences the request states — the tolerance, and how the target Regions
/// are performed — whether the first Region's name is already taken, and what the operation
/// and the second Region's deployment must then report.
struct Row {
    case: &'static str,
    stack_set: &'static str,
    /// The `FailureToleranceCount` the request states, or `None` for a request that states no
    /// `OperationPreferences` at all and is held to the documented default of 0.
    tolerance: Option<i32>,
    /// The `RegionConcurrencyType` the request states, where it states the preferences.
    concurrency: Option<&'static str>,
    planted: bool,
    /// The `Status` the operation settles in.
    operation: &'static str,
    /// Whether the SECOND Region's deployment is reported CANCELLED — left unattempted
    /// because the first Region's failures stopped the operation.
    cancels_the_second_region: bool,
    /// Whether the second Region was really deployed, read from the owning service.
    deploys_the_second_region: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one failure, within a tolerance of one",
            stack_set: "tolerance-absorbs",
            tolerance: Some(1),
            concurrency: Some("SEQUENTIAL"),
            planted: true,
            operation: operation_status::SUCCEEDED,
            cancels_the_second_region: false,
            deploys_the_second_region: true,
        },
        Row {
            case: "one failure, past a tolerance of zero",
            stack_set: "tolerance-exceeded",
            tolerance: Some(0),
            concurrency: Some("SEQUENTIAL"),
            planted: true,
            operation: operation_status::FAILED,
            cancels_the_second_region: true,
            deploys_the_second_region: false,
        },
        Row {
            // No preferences at all: the tolerance is the documented default of 0 and the
            // Regions are performed one at a time, so the failure stops the operation exactly
            // as the row above it does.
            case: "one failure, with no OperationPreferences stated at all",
            stack_set: "tolerance-defaulted",
            tolerance: None,
            concurrency: None,
            planted: true,
            operation: operation_status::FAILED,
            cancels_the_second_region: true,
            deploys_the_second_region: false,
        },
        Row {
            // PARALLEL: every Region was started before any of them could fail, so none is
            // SUBSEQUENT to the failing one and the second Region is attempted — and really
            // deployed — even though the operation as a whole failed.
            case: "one failure, past a tolerance of zero, with the Regions in parallel",
            stack_set: "tolerance-parallel",
            tolerance: Some(0),
            concurrency: Some("PARALLEL"),
            planted: true,
            operation: operation_status::FAILED,
            cancels_the_second_region: false,
            deploys_the_second_region: true,
        },
        Row {
            case: "the control: the name is free in every Region",
            stack_set: "tolerance-unplanted",
            tolerance: Some(0),
            concurrency: Some("SEQUENTIAL"),
            planted: false,
            operation: operation_status::SUCCEEDED,
            cancels_the_second_region: false,
            deploys_the_second_region: true,
        },
    ]
}

#[tokio::test]
async fn a_regions_failures_are_held_to_the_tolerance_before_the_next_region_is_deployed() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let name = parameter_name(row.stack_set);
        if row.planted {
            // Held in the FIRST Region only: a physical name is a Region's, so the same
            // declaration is deployable in the Region after it.
            plant_parameter(&router, FIRST_REGION, &name).await;
        }
        let (code, body) = call_in(
            &router,
            FIRST_REGION,
            "CreateStackSet",
            &[
                member("StackSetName", row.stack_set),
                member("TemplateBody", &named_parameter(row.stack_set)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStackSet must answer 200, got {code} {body}"
        );

        let mut members = vec![
            member("StackSetName", row.stack_set),
            member("Accounts.member.1", ACCOUNT),
            member("Regions.member.1", FIRST_REGION),
            member("Regions.member.2", SECOND_REGION),
        ];
        if let Some(concurrency) = row.concurrency {
            members.push(member(
                "OperationPreferences.RegionConcurrencyType",
                concurrency,
            ));
            members.push(member(
                "OperationPreferences.RegionOrder.member.1",
                FIRST_REGION,
            ));
            members.push(member(
                "OperationPreferences.RegionOrder.member.2",
                SECOND_REGION,
            ));
            members.push(member("OperationPreferences.MaxConcurrentCount", "1"));
        }
        if let Some(tolerance) = row.tolerance {
            members.push(member(
                "OperationPreferences.FailureToleranceCount",
                &tolerance.to_string(),
            ));
        }
        let (code, body) = call_in(&router, FIRST_REGION, "CreateStackInstances", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStackInstances must answer 200, got {code} {body}"
        );
        let operation_id = xml_text(&body, "OperationId")
            .unwrap_or_else(|| panic!("case {case:?}: no OperationId in {body}"));

        let settled = settled_operation(case, &router, row.stack_set, &operation_id).await;
        let reported = xml_text(&settled, "Status").unwrap_or_default();
        assert_eq!(
            reported, row.operation,
            "case {case:?}: expected the operation to end {:?}, got {reported:?} in {settled}",
            row.operation
        );

        // The SECOND Region: left unattempted — reporting the CANCELLATION, with nothing
        // created in the service that owns the resource — where the first Region's failures
        // stopped the operation, and attempted (so not cancelled, and the resource really
        // created) where they did not.
        let (second, _, _) = instance(case, &router, row.stack_set, SECOND_REGION).await;
        assert_eq!(
            second == detailed_status::CANCELLED,
            row.cancels_the_second_region,
            "case {case:?}: expected the second Region's deployment to be cancelled={}, got \
             {second:?}",
            row.cancels_the_second_region
        );
        let held = holds_parameter(&router, SECOND_REGION, &name).await;
        assert_eq!(
            held, row.deploys_the_second_region,
            "case {case:?}: expected the second Region to be deployed={}, got held={held}",
            row.deploys_the_second_region
        );

        // The FIRST Region: failed where the name was taken, reporting the summary over the
        // stage's one error — the pointer the detail below is read through — and deployed
        // where it was free.
        let (first, reason, stack_id) =
            instance(case, &router, row.stack_set, FIRST_REGION).await;
        let errors = validation_errors(case, &router, FIRST_REGION, &stack_id).await;
        if row.planted {
            assert_eq!(
                (first.as_str(), reason.as_str()),
                (detailed_status::FAILED, validation_failure_summary(1).as_str()),
                "case {case:?}: expected the taken name to fail that Region's deployment"
            );
            // ...and the ROOT CAUSE is the validation result, which is the only place the
            // collision itself is named.
            assert_eq!(
                errors,
                vec![(
                    NAME_CONFLICT_VALIDATION.to_string(),
                    VALIDATION_FAILED.to_string(),
                    already_exists(RESOURCE_TYPE, &name),
                    resource_path(LOGICAL_ID),
                )],
                "case {case:?}: expected exactly the planted name conflict"
            );
            // Nothing was asked of the owning service for it: the name still holds the value
            // the client planted.
            let (code, held) =
                ssm_in(&router, FIRST_REGION, "GetParameter", &json!({"Name": name})).await;
            assert_eq!(
                (code, held.pointer("/Parameter/Value").cloned()),
                (200, Some(json!("planted"))),
                "case {case:?}: expected the planted value to be untouched, got {held}"
            );
        } else {
            assert_eq!(
                first, detailed_status::SUCCEEDED,
                "case {case:?}: expected a free name to deploy, got {first:?} ({reason:?})"
            );
            assert!(
                errors.is_empty(),
                "case {case:?}: expected no failed validation at all, got {errors:?}"
            );
        }
    }
}
