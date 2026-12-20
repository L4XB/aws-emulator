// SPDX-License-Identifier: CC0-1.0

//! The REQUIRED keys of a resource type's registry schema, at this service's front door.
//!
//! The rule under test: **a resource model that omits a property the type's registry schema
//! declares `required` is a fault in the CALL — Cloud Control API refuses it synchronously
//! with the model validator's own diagnostic naming the key it looked for — and the list it is
//! held to is the one the registry publishes as that type's `required`, for every type the
//! workspace records that list for.** A client reads the required list off `DescribeType`
//! before it writes a model, so a model that omits one of those keys must be refused by the
//! call rather than accepted and failed asynchronously, and the two must never state different
//! requirements.
//!
//! The rows differ along what the rule generalises over: how many properties the type's schema
//! requires (one, several), which of them the model omits (the first the list states, a later
//! one, all of them), whether anything else about the type's model this stage judges, and the
//! ADMITTED side — a model carrying every required key, which the front door refuses nothing
//! for.

use serde_json::{json, Value};

use super::emulator::{code, message, progress, Emulator};

/// The error code a front-door refusal carries, which is NOT the modelled
/// `InvalidRequestException` a handler verdict carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The location a failure about a property of the type itself is reported at: the root of the
/// document that was validated.
const ROOT: &str = "#";

/// The diagnostic the model validator states a property the model must carry and does not
/// with: the key it looked for, at the root of the document it looked in.
fn required_failure(property: &str) -> String {
    format!("Model validation failed ({ROOT}: required key [{property}] not found)")
}

/// A nested stack, whose registry schema requires the name the stack is created under.
const STACK: &str = "AWS::CloudFormation::Stack";

/// A stack set, whose registry schema requires both the permission model it is operated
/// through and the name it is created under.
const STACK_SET: &str = "AWS::CloudFormation::StackSet";

/// A parameter, a type this stage judges the VALUES of properties for as well.
const PARAMETER: &str = "AWS::SSM::Parameter";

#[tokio::test]
async fn a_model_omitting_a_required_key_of_its_type_is_refused_by_the_call_itself() {
    let emulator = Emulator::new();
    // (case, type, the model the call carries, the key the refusal must name)
    let rows: &[(&str, &str, Value, &str)] = &[
        (
            "a nested stack carrying a template and no name",
            STACK,
            json!({ "TemplateURL": "https://assets.s3.us-east-1.amazonaws.com/child.json" }),
            "StackName",
        ),
        (
            "a nested stack carrying nothing at all",
            STACK,
            json!({}),
            "StackName",
        ),
        (
            "a stack set naming no permission model: the first key its schema requires",
            STACK_SET,
            json!({ "StackSetName": "fleet", "TemplateBody": "{}" }),
            "PermissionModel",
        ),
        (
            "a stack set naming a permission model and no name: the later key",
            STACK_SET,
            json!({ "PermissionModel": "SELF_MANAGED", "TemplateBody": "{}" }),
            "StackSetName",
        ),
        (
            "a stack set naming neither, reported for the first the list states",
            STACK_SET,
            json!({ "TemplateBody": "{}" }),
            "PermissionModel",
        ),
        (
            "a parameter holding no value, a type whose property values this stage judges too",
            PARAMETER,
            json!({ "Name": "/orders/region", "Type": "String" }),
            "Value",
        ),
    ];

    for (case, type_name, desired, expected) in rows {
        let (status, body) = emulator.create(type_name, desired, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body:?}"
        );
        assert!(
            code(&body).contains(VALIDATION_EXCEPTION),
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?} in {body:?}",
            code(&body)
        );
        assert_eq!(
            message(&body),
            required_failure(expected),
            "case {case:?}: expected the model validator's diagnostic for {expected:?}, got \
             {:?}",
            message(&body)
        );
        assert!(
            progress(&body).is_null(),
            "case {case:?}: a refused call mints no resource operation, got {body:?}"
        );
    }

    // And nothing was minted for any of them: a refusal reached before a handler runs leaves
    // nothing for a caller to poll.
    let listed = emulator.cc_ok("ListResourceRequests", json!({})).await;
    let summaries = listed
        .get("ResourceRequestStatusSummaries")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    assert_eq!(
        summaries, 0,
        "a refusal reached before any handler must mint no request, got {listed:?}"
    );
}

/// The ADMITTED side: a model carrying every key its type's schema requires is not refused by
/// the front door — whatever the type's own handler then makes of it, which is reported on the
/// request the call accepted rather than by the call.
#[tokio::test]
async fn a_model_carrying_every_required_key_is_admitted_by_the_front_door() {
    let emulator = Emulator::new();
    let rows: &[(&str, &str, Value)] = &[
        (
            "a stack set naming both the keys its schema requires",
            STACK_SET,
            json!({
                "StackSetName": "fleet",
                "PermissionModel": "SELF_MANAGED",
                "TemplateBody": "{}",
            }),
        ),
        (
            "a parameter holding a value of a declared type",
            PARAMETER,
            json!({ "Name": "/orders/region", "Type": "String", "Value": "us-east-1" }),
        ),
    ];

    for (case, type_name, desired) in rows {
        let (status, body) = emulator.create(type_name, desired, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the call to be admitted, got {status} with {body:?}"
        );
        assert!(
            !progress(&body).is_null(),
            "case {case:?}: an admitted call mints a resource operation, got {body:?}"
        );
    }
}
