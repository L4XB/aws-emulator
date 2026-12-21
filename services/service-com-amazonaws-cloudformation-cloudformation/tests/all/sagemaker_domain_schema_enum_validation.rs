// SPDX-License-Identifier: CC0-1.0

//! The members of a SageMaker AI Studio domain whose value sets its resource type's registry
//! schema states, held to those sets BEFORE anything is provisioned — and the refusal readable
//! as the operation's own validation event.
//!
//! The rule under test: **a declared property value outside the `enum` its resource type's
//! registry schema states for that property fails the stage that runs before any provider is
//! invoked, which records one `VALIDATION_ERROR` operation event for the resource that declared
//! it — `PROPERTY_VALIDATION`, `FAILED`, handled by `FAIL`, the reason `<value> is not a valid
//! enum value. Supported values: [<the set>]` and the JSON pointer of the judged member in the
//! submitted template — and the stack rolls back having created nothing; a value the set admits
//! passes the stage and the declaration goes on to the service that owns the resource.**
//!
//! The rows differ along what the rule generalises over: WHICH member of the domain's property
//! document is judged (how its apps reach the network, the mode its members authenticate with,
//! whether its custom tags propagate, and — one level down inside its settings structure —
//! whether a user profile name is attached to the execution role), HOW the stated value differs
//! from one the schema states (a value the set does not carry at all, a spelling differing only
//! in case, another service's spelling of the same idea, the empty value), and which value of
//! the set is stated (each of the two the network-access set carries, including the one the
//! report leading here did not cite), beside a declaration stating the judged member not at all.
//!
//! Amazon SageMaker itself is not mounted beside CloudFormation in this crate's harness, so what
//! an ADMITTED row shows is that the stage let the declaration through to provisioning: the
//! resource reports events of its own and no property-validation result at all.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::enum_properties::{
    enum_failure_reason, ENUM_PROPERTIES, SAGEMAKER_APP_NETWORK_ACCESS_TYPE_VALUES,
    SAGEMAKER_AUTH_MODE_VALUES, SAGEMAKER_EXECUTION_ROLE_IDENTITY_CONFIG_VALUES,
    SAGEMAKER_TAG_PROPAGATION_VALUES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::PROPERTY_VALIDATION;
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack_status, xml_blocks, xml_text, REGION,
};

/// The resource type every body below declares, and the logical id it declares it under.
const DOMAIN: &str = "AWS::SageMaker::Domain";
const DECLARED: &str = "Domain";

/// The `EventType` a validation result is reported under, from the model's own `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// `OperationEvent$ValidationStatus` for a validation the declaration did not pass, and
/// `OperationEvent$ValidationFailureMode` for one whose failure was handled by FAILING the
/// operation.
const FAILED: &str = "FAILED";
const FAIL: &str = "FAIL";

/// The network a domain's traffic goes through and the role its user profiles run as, for the
/// declarations below to name: a domain's type publishes the VPC, the subnets, the
/// authentication mode and the default user settings "Required: Yes", so every row states them
/// and differs only in the member this suite judges.
const VPC_ID: &str = "vpc-00000000000000042";
const SUBNET_ID: &str = "subnet-00000000000000042";
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/studio-execution";

/// The member of the property document one row judges: the chain the catalogue holds the set
/// under, the pointer that chain sits at under the resource's properties, and the value the
/// stage must refuse.
struct Judged {
    property: &'static [&'static str],
    at: &'static str,
    value: &'static str,
}

/// One row: the property document a template declares for the domain, and the member whose
/// stated value the stage must refuse — `None` for a document whose every judged value the sets
/// admit.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    properties: Value,
    refused: Option<Judged>,
}

/// The property document a domain is declared with, with `extra` merged over the members its
/// type requires of every declaration.
fn domain_properties(name: &str, extra: Value) -> Value {
    let mut properties = json!({
        "DomainName": name,
        "AuthMode": "IAM",
        "VpcId": VPC_ID,
        "SubnetIds": [SUBNET_ID],
        "DefaultUserSettings": { "ExecutionRole": EXECUTION_ROLE },
    });
    let (Some(document), Some(extra)) = (properties.as_object_mut(), extra.as_object()) else {
        panic!("a domain's property document and the members merged into it are both objects");
    };
    for (key, value) in extra {
        document.insert(key.clone(), value.clone());
    }
    properties
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: a way of reaching the network the schema's set does not carry at
        // all.
        Row {
            case: "a domain whose network access the schema does not state",
            stack_name: "domain-network-access-unknown",
            properties: domain_properties(
                "studio-unknown-access",
                json!({ "AppNetworkAccessType": "BadAccessType" }),
            ),
            refused: Some(Judged {
                property: &["AppNetworkAccessType"],
                at: "AppNetworkAccessType",
                value: "BadAccessType",
            }),
        },
        // ...a value differing from one the schema states only in CASE: the set is the schema's
        // spelling, so this is as much outside it as a value it does not carry at all.
        Row {
            case: "a network access differing from one the schema states only in case",
            stack_name: "domain-network-access-cased",
            properties: domain_properties(
                "studio-cased-access",
                json!({ "AppNetworkAccessType": "vpconly" }),
            ),
            refused: Some(Judged {
                property: &["AppNetworkAccessType"],
                at: "AppNetworkAccessType",
                value: "vpconly",
            }),
        },
        // ...and the empty value, which is no value of the set either.
        Row {
            case: "a network access stated as the empty value",
            stack_name: "domain-network-access-empty",
            properties: domain_properties(
                "studio-empty-access",
                json!({ "AppNetworkAccessType": "" }),
            ),
            refused: Some(Judged {
                property: &["AppNetworkAccessType"],
                at: "AppNetworkAccessType",
                value: "",
            }),
        },
        // Another MEMBER of the same document, judged the same way: the mode a domain's members
        // authenticate with, stated as the identity service's own name for the mode its set
        // spells `SSO`.
        Row {
            case: "a domain whose authentication mode the schema does not state",
            stack_name: "domain-auth-mode-unknown",
            properties: domain_properties(
                "studio-unknown-auth",
                json!({ "AuthMode": "IAM_IDENTITY_CENTER" }),
            ),
            refused: Some(Judged {
                property: &["AuthMode"],
                at: "AuthMode",
                value: "IAM_IDENTITY_CENTER",
            }),
        },
        // ...whether its custom tags propagate, whose set the schema states in upper case.
        Row {
            case: "a domain whose tag propagation the schema does not state",
            stack_name: "domain-tag-propagation-unknown",
            properties: domain_properties(
                "studio-unknown-propagation",
                json!({ "TagPropagation": "Enabled" }),
            ),
            refused: Some(Judged {
                property: &["TagPropagation"],
                at: "TagPropagation",
                value: "Enabled",
            }),
        },
        // ...and a member one level DOWN inside the settings structure, reported at the pointer
        // of the member chain rather than of the property it sits in.
        Row {
            case: "a domain whose settings carry an identity configuration the schema does not \
                   state",
            stack_name: "domain-identity-config-unknown",
            properties: domain_properties(
                "studio-unknown-identity",
                json!({
                    "DomainSettings": {
                        "SecurityGroupIds": ["sg-00000000000000042"],
                        "ExecutionRoleIdentityConfig": "USER_PROFILE_ARN",
                    }
                }),
            ),
            refused: Some(Judged {
                property: &["DomainSettings", "ExecutionRoleIdentityConfig"],
                at: "DomainSettings/ExecutionRoleIdentityConfig",
                value: "USER_PROFILE_ARN",
            }),
        },
        // Each value the network-access set carries: the first, which the report leading here
        // cited as the set's own spelling, and the second, which it did not.
        Row {
            case: "a domain whose apps reach the internet directly",
            stack_name: "domain-network-access-public",
            properties: domain_properties(
                "studio-public-access",
                json!({ "AppNetworkAccessType": "PublicInternetOnly" }),
            ),
            refused: None,
        },
        Row {
            case: "a domain whose apps are confined to its VPC",
            stack_name: "domain-network-access-vpc",
            properties: domain_properties(
                "studio-vpc-access",
                json!({
                    "AppNetworkAccessType": "VpcOnly",
                    "AppSecurityGroupManagement": "Customer",
                    "DomainSettings": { "ExecutionRoleIdentityConfig": "USER_PROFILE_NAME" },
                }),
            ),
            refused: None,
        },
        // A declaration stating no network access at all carries no value for this question to
        // judge, so the stage reports nothing about it.
        Row {
            case: "a domain stating no network access at all",
            stack_name: "domain-network-access-absent",
            properties: domain_properties("studio-no-access", json!({})),
            refused: None,
        },
    ]
}

/// The set the catalogue the stage judges against holds for one member chain, read from that
/// catalogue rather than restated here, so the suite and the rule cannot drift apart.
fn stated_values(property: &[&str]) -> &'static [&'static str] {
    ENUM_PROPERTIES
        .iter()
        .find(|row| row.resource_type == DOMAIN && row.property == property)
        .map(|row| row.values)
        .unwrap_or_else(|| panic!("the value set of {DOMAIN} {property:?} is catalogued"))
}

/// The validation RESULTS the operation's own events report for `stack`: one tuple per event
/// carrying a validation, in the order they are reported, read across every page.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String, String, String)> {
    let mut found = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut members = vec![member("StackName", stack)];
        if let Some(token) = &next {
            members.push(member("NextToken", token));
        }
        let (code, body) = call(router, "DescribeEvents", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the operation's events must be readable, got {code} {body}"
        );
        found.extend(
            xml_blocks(&body, "member")
                .iter()
                .filter(|event| xml_text(event, "EventType").as_deref() == Some(VALIDATION_ERROR))
                .map(|event| {
                    (
                        xml_text(event, "LogicalResourceId").unwrap_or_default(),
                        xml_text(event, "ValidationName").unwrap_or_default(),
                        xml_text(event, "ValidationStatus").unwrap_or_default(),
                        xml_text(event, "ValidationFailureMode").unwrap_or_default(),
                        xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                        xml_text(event, "ValidationPath").unwrap_or_default(),
                    )
                }),
        );
        next = xml_text(&body, "NextToken");
        if next.is_none() {
            return found;
        }
    }
}

/// How many events `stack` recorded about the resource it declared, which is how a declaration
/// refused before provisioning is told from one that went on to it: the refused operation asks
/// nothing of the service that owns the resource, so that resource reports no event at all.
async fn resource_events(router: &MultiServiceRouter, case: &str, stack: &str) -> usize {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "LogicalResourceId").as_deref() == Some(DECLARED))
        .count()
}

/// Every row: a value outside the set its member's schema states fails the stack before anything
/// is provisioned — the one validation result naming the resource, the rejected value, the set
/// and the member's own pointer, and no event about the resource at all — while a value the sets
/// admit passes the stage and reaches provisioning.
#[tokio::test]
async fn a_domain_member_outside_its_schemas_enum_fails_property_validation() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let template = json!({
            "Resources": {
                DECLARED: { "Type": DOMAIN, "Properties": row.properties }
            }
        })
        .to_string();

        let (code, created) = create_stack(&router, row.stack_name, &template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the body declares a type AWS publishes \
             — got {code} {created}"
        );

        let settled = settled_stack_status(case, &router, REGION, row.stack_name).await;
        let results = validation_results(&router, case, row.stack_name).await;
        let events = resource_events(&router, case, row.stack_name).await;
        let Some(judged) = row.refused else {
            assert!(
                results.is_empty(),
                "case {case:?}: expected a value the sets admit to pass the stage, got {results:?}"
            );
            assert!(
                events > 0,
                "case {case:?}: expected the admitted declaration to reach provisioning, got no \
                 event about the resource"
            );
            continue;
        };
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected a value outside the set to roll the stack back, got \
             {settled:?}"
        );
        assert_eq!(
            results,
            vec![(
                DECLARED.to_string(),
                PROPERTY_VALIDATION.to_string(),
                FAILED.to_string(),
                FAIL.to_string(),
                enum_failure_reason(judged.value, stated_values(judged.property)),
                format!("/Resources/{DECLARED}/Properties/{}", judged.at),
            )],
            "case {case:?}: expected the one validation result the refused value owes, got \
             {results:?}"
        );
        assert_eq!(
            events, 0,
            "case {case:?}: a refusal before provisioning must record no event about the \
             resource, got {events} of them"
        );
    }
}

/// The sets the stage holds the domain's members to are the ones the owning service's own API
/// states for them, in those enums' declaration order — which is the order a refusal lists each
/// back in.
#[test]
fn the_stated_sets_are_the_owning_apis_own_enums() {
    // Each pair: the member chain the catalogue holds the set under, and that set as Amazon
    // SageMaker's own model declares it (`smithy_query(query="shape",
    // shape="AppNetworkAccessType,AuthMode,TagPropagation,ExecutionRoleIdentityConfig")` of the
    // `sagemaker` model).
    let rows: &[(&[&str], &[&str], &[&str])] = &[
        (
            &["AppNetworkAccessType"],
            SAGEMAKER_APP_NETWORK_ACCESS_TYPE_VALUES,
            &["PublicInternetOnly", "VpcOnly"],
        ),
        (&["AuthMode"], SAGEMAKER_AUTH_MODE_VALUES, &["SSO", "IAM"]),
        (
            &["TagPropagation"],
            SAGEMAKER_TAG_PROPAGATION_VALUES,
            &["ENABLED", "DISABLED"],
        ),
        (
            &["DomainSettings", "ExecutionRoleIdentityConfig"],
            SAGEMAKER_EXECUTION_ROLE_IDENTITY_CONFIG_VALUES,
            &["USER_PROFILE_NAME", "DISABLED"],
        ),
    ];
    for (property, catalogued, published) in rows {
        let held_to = stated_values(property);
        assert_eq!(
            held_to, *catalogued,
            "case {property:?}: expected the catalogue to hold the schema's set, got {held_to:?}"
        );
        assert_eq!(
            held_to, *published,
            "case {property:?}: expected the owning API's own enum, got {held_to:?}"
        );
        // The sentence lists the set in that order, which is what a template author acts on.
        let reason = enum_failure_reason("BadValue", held_to);
        assert_eq!(
            reason,
            format!(
                "BadValue is not a valid enum value. Supported values: [{}]",
                held_to.join(", ")
            ),
            "case {property:?}: expected the schema validator's sentence, got {reason:?}"
        );
    }
}
