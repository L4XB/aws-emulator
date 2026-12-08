// SPDX-License-Identifier: CC0-1.0

//! The pre-deployment property validation reaching the members of an origin access control's
//! CONFIGURATION, end to end over each service's own wire.
//!
//! RULE: CloudFormation holds a declared property value to the `pattern` its resource type's
//! schema states for that property, and for a member whose owning API publishes its value set
//! as an enum that pattern is the anchored alternation of those values — so a value outside it
//! fails the operation before anything is provisioned: the STACK records its own `CREATE_FAILED`
//! carrying the stage's summary over its errors, the detail is the `VALIDATION_ERROR` operation
//! event quoting the rejected value and the alternation at the JSON pointer of the member that
//! carried it, and no resource of the stack is created in the service that owns it.
//!
//! Why it matters: a client that deploys a template and, on failure, reads the stack's
//! validation results to learn WHICH property failed and WHY gets the member's own pointer and
//! the form it is held to. A deployment refused with no validation result at all is
//! indistinguishable from a valid template at that stage, and the caller has no path to the
//! defect it must fix before retrying.
//!
//! The rows differ along what the rule generalises over rather than repeating one recorded
//! case: WHICH member of the configuration carries the rejected value (the signing protocol,
//! the signing behaviour — two members held to two different alternations), HOW the value
//! breaks the form (a value of neither alternative, the right value in the wrong case, a value
//! the alternation only prefixes, so the anchors are what refuse it), the values the published
//! set does admit beyond the one every other suite declares (`sigv4a`, `no-override`), and a
//! member whose published enum this stage states NO pattern for, because the owning service
//! admits an origin type beyond it — which deploys and is read back where it really lives.
//!
//! `nested_property_pattern_validation.rs` owns this stage's nested-member reading for another
//! service's types; what this suite adds is the configuration document a CloudFront resource
//! type publishes as its one property, whose members are the enum-valued ones.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};

use crate::harness::{
    cloudfront, create_stack, physical_resource_id, settled_stack_status, stack_own_events,
    xml_text, xml_texts, CLOUDFRONT_API_VERSION, REGION,
};
use crate::validation_failure_reported_at_two_levels::validation_results;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The type every template below declares. Source:
/// `state::template::CLOUDFRONT_ORIGIN_ACCESS_CONTROL`.
const ORIGIN_ACCESS_CONTROL: &str = "AWS::CloudFront::OriginAccessControl";

/// The logical id it is declared under.
const LOGICAL_ID: &str = "OAC";

/// The one property that type publishes, which is also the document `CreateOriginAccessControl`
/// is given whole.
const CONFIG: &str = "OriginAccessControlConfig";

/// The collection CloudFront holds its origin access controls under, from the HTTP bindings its
/// model declares for them (`GET /2020-05-31/origin-access-control/{Id}`).
const COLLECTION: &str = "origin-access-control";

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's schema. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// `StackEvent$DetailedStatus` for an operation a pre-deployment validation failed, from the
/// model's `DetailedStatus` enum (`[CONFIGURATION_COMPLETE, VALIDATION_FAILED]`).
const VALIDATION_FAILED: &str = "VALIDATION_FAILED";

/// The form the configuration's signing protocol is held to: the alternation of the values
/// `OriginAccessControlSigningProtocols` publishes (source:
/// `smithy_query(query="shape", shape="OriginAccessControlSigningProtocols")` of the
/// `com-amazonaws-cloudfront-cloudfront2020-05-31` model, `[sigv4, sigv4a]`), which the
/// `AWS::CloudFront::OriginAccessControl` schema states for that member.
const SIGNING_PROTOCOL_PATTERN: &str = r"^(sigv4|sigv4a)$";

/// ...and the form its signing behaviour is held to: the alternation of the values
/// `OriginAccessControlSigningBehaviors` publishes (same query,
/// `[never, always, no-override, always-amz-auth]`).
const SIGNING_BEHAVIOR_PATTERN: &str = r"^(never|always|no-override|always-amz-auth)$";

/// What a stack reports for a failure of ANY of CloudFormation's pre-deployment validations:
/// the count of errors the stage found and where their detail is read. The sentence AWS words
/// it in; the crate's own spelling of it is
/// `state::early_validation::validation_failure_summary`.
fn summary(errors: usize) -> String {
    format!(
        "Validation failed with {errors} error(s). Call DescribeEvents to retrieve the full \
         list of issues with resource and property details, resolve each error, then retry \
         the operation."
    )
}

/// How the stage words one error of this class: the value the declaration carried and the
/// pattern it does not match. Source:
/// `state::property_validation::patterned_properties::pattern_failure_reason`.
fn pattern_failure(value: &str, pattern: &str) -> String {
    format!("Property value [{value}] does not match pattern: {pattern}")
}

/// What the validation must report about the refused declaration: the value it rejected, the
/// published form that value is held to, and the member of the configuration it was carried at.
struct Refusal {
    rejected: &'static str,
    pattern: &'static str,
    /// The member of the configuration the rejected value sits under.
    member: &'static str,
}

/// One row: the configuration a stack declares, and the refusal the validation must report — or
/// `None` for a declaration every judged value of which its form admits, which deploys.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The control's own `Name`, which the deployed control is read back by.
    name: &'static str,
    config: Value,
    refusal: Option<Refusal>,
}

/// The configuration a row declares: the four members `OriginAccessControlConfig` requires.
fn config(name: &str, protocol: &str, behavior: &str, origin_type: &str) -> Value {
    json!({
        "Name": name,
        "SigningProtocol": protocol,
        "SigningBehavior": behavior,
        "OriginAccessControlOriginType": origin_type,
    })
}

/// The rows, in the order the test drives them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a signing protocol of neither value the published set states",
            stack: "oac-pattern-unknown-protocol",
            name: "oac-unknown-protocol",
            config: config("oac-unknown-protocol", "sigv2", "always", "s3"),
            refusal: Some(Refusal {
                rejected: "sigv2",
                pattern: SIGNING_PROTOCOL_PATTERN,
                member: "SigningProtocol",
            }),
        },
        Row {
            // The right value in the WRONG CASE: the alternation is over the spellings the
            // set publishes, so an upper-case one is outside it.
            case: "a signing protocol spelled in upper case",
            stack: "oac-pattern-upper-case-protocol",
            name: "oac-upper-case-protocol",
            config: config("oac-upper-case-protocol", "SIGV4", "always", "s3"),
            refusal: Some(Refusal {
                rejected: "SIGV4",
                pattern: SIGNING_PROTOCOL_PATTERN,
                member: "SigningProtocol",
            }),
        },
        Row {
            // A value the alternation only PREFIXES, so what refuses it is the anchoring.
            case: "a signing protocol the published value is only the start of",
            stack: "oac-pattern-suffixed-protocol",
            name: "oac-suffixed-protocol",
            config: config("oac-suffixed-protocol", "sigv4a-beta", "always", "s3"),
            refusal: Some(Refusal {
                rejected: "sigv4a-beta",
                pattern: SIGNING_PROTOCOL_PATTERN,
                member: "SigningProtocol",
            }),
        },
        Row {
            // The OTHER enum-valued member of the same configuration: the same rule, one
            // member along and a different published alternation.
            case: "a signing behaviour of no value the published set states",
            stack: "oac-pattern-unknown-behaviour",
            name: "oac-unknown-behaviour",
            config: config("oac-unknown-behaviour", "sigv4", "sometimes", "s3"),
            refusal: Some(Refusal {
                rejected: "sometimes",
                pattern: SIGNING_BEHAVIOR_PATTERN,
                member: "SigningBehavior",
            }),
        },
        Row {
            // The control: the values the published sets admit BEYOND the ones a template
            // usually carries, which deploy and are read back where they really live.
            case: "the other protocol and behaviour the published sets admit",
            stack: "oac-pattern-admitted-values",
            name: "oac-admitted-values",
            config: config("oac-admitted-values", "sigv4a", "no-override", "lambda"),
            refusal: None,
        },
        Row {
            // The BOUNDARY of the catalogue: the origin type this stage states no pattern for,
            // because the owning service admits one its published enum does not state — so the
            // declaration is deployed and that service is what judges the value.
            case: "an origin type beyond the published enum, which the owning service admits",
            stack: "oac-pattern-unlisted-origin-type",
            name: "oac-unlisted-origin-type",
            config: config("oac-unlisted-origin-type", "sigv4", "always", "execute-api"),
            refusal: None,
        },
    ]
}

/// The template one row deploys: its origin access control, alone under [`LOGICAL_ID`].
fn template(config: &Value) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            LOGICAL_ID: {"Type": ORIGIN_ACCESS_CONTROL, "Properties": {CONFIG: config}},
        },
    })
    .to_string()
}

/// Every `Name` CloudFront holds an origin access control under, which is what says whether a
/// refused deployment created one at all.
async fn held_names(router: &smithy_server_runtime::MultiServiceRouter, case: &str) -> Vec<String> {
    let (code, body) = cloudfront(
        router,
        "GET",
        &format!("/{CLOUDFRONT_API_VERSION}/{COLLECTION}"),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the origin access control listing must answer 200, got {code} {body}"
    );
    xml_texts(&body, "Name")
}

/// Every row: a configuration member outside its published form fails the create at the
/// pre-deployment stage — the stack's own `CREATE_FAILED` carries the stage's summary, the
/// operation event carries the value, the alternation and the member's own path, and CloudFront
/// holds no control — while a declaration whose values that stage admits is deployed and read
/// back there.
#[tokio::test]
async fn a_configuration_member_outside_its_published_form_fails_the_stack() {
    for row in rows() {
        // A router of its own per row: what each case is about is its own operation, not what
        // another row left behind.
        let router = crate::harness::router();
        let case = row.case;
        let stack = row.stack;

        let (code, created) = create_stack(&router, stack, &template(&row.config), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the submission is well formed and the \
             type is one a template may declare — got {code} {created}"
        );
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        let expected_status = match row.refusal {
            Some(_) => status::ROLLBACK_COMPLETE,
            None => status::CREATE_COMPLETE,
        };
        assert_eq!(
            settled, expected_status,
            "case {case:?}: expected the stack to settle {expected_status}, got {settled:?}"
        );

        // The STACK's own failure: one `CREATE_FAILED` row carrying the stage's summary over
        // its errors, which is what a client polling the stack acts on.
        let own_events = stack_own_events(&router, case, stack).await;
        let failures: Vec<(String, String)> = own_events
            .iter()
            .filter(|event| event.resource_status == resource_status::CREATE_FAILED)
            .map(|event| (event.detailed_status.clone(), event.reason.clone()))
            .collect();
        let expected_failures: Vec<(String, String)> = row
            .refusal
            .as_ref()
            .map(|_| vec![(VALIDATION_FAILED.to_string(), summary(1))])
            .unwrap_or_default();
        assert_eq!(
            failures, expected_failures,
            "case {case:?}: expected the stack's own failure event(s) {expected_failures:?}, got \
             {own_events:?}"
        );

        // ...and the DETAIL: the validation result naming the resource, the validation, its
        // status, how its failure was handled, the value it rejected beside the form that value
        // is held to, and the member of the template it was carried at.
        let results = validation_results(&router, case, stack).await;
        let expected_results: Vec<Vec<String>> = row
            .refusal
            .as_ref()
            .map(|refusal| {
                vec![vec![
                    LOGICAL_ID.to_string(),
                    ORIGIN_ACCESS_CONTROL.to_string(),
                    VALIDATION_ERROR.to_string(),
                    PROPERTY_VALIDATION.to_string(),
                    "FAILED".to_string(),
                    "FAIL".to_string(),
                    pattern_failure(refusal.rejected, refusal.pattern),
                    format!(
                        "/Resources/{LOGICAL_ID}/Properties/{CONFIG}/{}",
                        refusal.member
                    ),
                ]]
            })
            .unwrap_or_default();
        assert_eq!(
            results, expected_results,
            "case {case:?}: expected the validation results {expected_results:?}, got {results:?}"
        );

        // CloudFront, the service that OWNS the type, is the proof: a refused deployment asked
        // it for nothing.
        let held = held_names(&router, case).await;
        if row.refusal.is_some() {
            assert!(
                held.is_empty(),
                "case {case:?}: expected the refused create to leave no origin access control, \
                 got {held:?}"
            );
            continue;
        }

        // ...and an admitted declaration really is there, under the handle the stack published,
        // carrying the configuration the template declared.
        assert_eq!(
            held,
            vec![row.name.to_string()],
            "case {case:?}: expected the deployed stack's one origin access control, got {held:?}"
        );
        let id = physical_resource_id(&router, case, stack, LOGICAL_ID).await;
        let (code, body) = cloudfront(
            &router,
            "GET",
            &format!("/{CLOUDFRONT_API_VERSION}/{COLLECTION}/{id}"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the read of {id} must answer 200, got {code} {body}"
        );
        let read: Vec<Option<String>> = [
            "Name",
            "SigningProtocol",
            "SigningBehavior",
            "OriginAccessControlOriginType",
        ]
        .iter()
        .map(|member| xml_text(&body, member))
        .collect();
        let declared: Vec<Option<String>> = [
            "Name",
            "SigningProtocol",
            "SigningBehavior",
            "OriginAccessControlOriginType",
        ]
        .iter()
        .map(|member| {
            row.config
                .get(*member)
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
        assert_eq!(
            read, declared,
            "case {case:?}: expected CloudFront to hold the declared configuration {declared:?}, \
             got {read:?} ({body})"
        );
    }
}
