// SPDX-License-Identifier: CC0-1.0

//! What a deployment does with the READ-ONLY property an `AWS::SSM::Parameter` declaration
//! carries, end to end over the awsQuery wire and read back in AWS Systems Manager itself.
//!
//! RULE: a property a resource type's schema marks read-only is still a property of that type —
//! a declaration carrying one passes validation — and it is a value the OWNING service computes,
//! so it is no input to any call of the type: the declaration is deployed as though it had not
//! carried the member, and what every reader reports for it is that service's own value. This
//! type's handler IGNORES the member rather than refusing the declaration for it
//! (`state::template::REFUSED_READ_ONLY_PROPERTIES` records which handlers refuse), so the
//! stack reaches `CREATE_COMPLETE` with the parameter really created, and the `Arn` its
//! `Fn::GetAtt` publishes is the one Parameter Store minted — built from the account, the Region
//! and the parameter's own name — never the one the template stated.
//!
//! `AWS::SSM::Parameter`'s only read-only property is that `Arn`
//! (`state::template::READ_ONLY_PROPERTIES`). The rows differ along what the rule generalises
//! over: the FORM of the value the declaration states for it (an ARN naming another parameter in
//! another account, a value that is no ARN at all, and the very ARN Systems Manager really
//! mints), the form of the parameter's NAME (flat and hierarchical, since the name decides the
//! ARN), the parameter's `Type` (`String` and `StringList`), and — as the control — a
//! declaration carrying no read-only member at all.
//!
//! Why it matters: every tool that round-trips a resource's description back into a template
//! (`get-template`, generated templates, drift workflows, "describe then redeploy" scripts)
//! emits read-only attributes beside the writable ones. A deployment that fails the resource for
//! one reports a total deployment failure for a property AWS ignores.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack, settled_stack_status, stack_event_reasons,
    xml_blocks, xml_text, REGION,
};
// The Systems Manager caller this target already writes ONCE, in the suite that first needed it.
use crate::update_rollback_recovery::ssm;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical id every template below declares its parameter under.
const LOGICAL_ID: &str = "Param";

/// The account every ARN this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// The tag key and value every declaration below states, so a deployed row proves the members
/// that are NOT read-only reached the parameter.
const TAG_KEY: &str = "sim2real";
const TAG_VALUE: &str = "read-only-arn";

/// What a row's declaration states for the read-only `Arn`.
#[derive(Debug, Clone, Copy)]
enum Stated {
    /// Nothing: the member is left out.
    Nothing,
    /// A value the template spells, which Systems Manager never minted.
    Spelled(&'static str),
    /// The ARN Systems Manager really does mint for this row's parameter.
    TheMintedArn,
}

/// One row: the parameter a template declares, and what it states for the read-only `Arn`.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `Name` the declaration states, which is also this resource's physical id.
    parameter: &'static str,
    /// The `Type` and `Value` the declaration states.
    parameter_type: &'static str,
    value: &'static str,
    arn: Stated,
}

const ROWS: &[Row] = &[
    Row {
        case: "a parameter carrying an Arn naming another parameter in another account",
        stack: "parameter-read-only-arn-ignored",
        parameter: "read-only-arn-ignored",
        parameter_type: "String",
        value: "on",
        arn: Stated::Spelled("arn:aws:ssm:us-west-2:111122223333:parameter/not-the-real-one"),
    },
    Row {
        case: "a hierarchical parameter carrying an Arn that is no ARN at all",
        stack: "parameter-read-only-arn-nonsense",
        parameter: "/sim2real/read-only/nonsense",
        parameter_type: "String",
        value: "off",
        arn: Stated::Spelled("not-an-arn"),
    },
    Row {
        case: "a list parameter carrying the very ARN Parameter Store mints for it",
        stack: "parameter-read-only-arn-restated",
        parameter: "/sim2real/read-only/restated",
        parameter_type: "StringList",
        value: "alpha,beta",
        arn: Stated::TheMintedArn,
    },
    Row {
        case: "a parameter carrying no read-only member at all",
        stack: "parameter-read-only-arn-absent",
        parameter: "read-only-arn-absent",
        parameter_type: "StringList",
        value: "only,writable,members",
        arn: Stated::Nothing,
    },
];

/// The ARN Parameter Store itself builds for the parameter `name`: the account and Region this
/// emulator mints under, and the name after the `parameter/` path, which a hierarchical name
/// keeps in full without the leading separator it is written with. Source: that service's own
/// `state::parameter_arn`.
fn minted_arn(name: &str) -> String {
    format!(
        "arn:aws:ssm:{REGION}:{ACCOUNT_ID}:parameter/{}",
        name.strip_prefix('/').unwrap_or(name)
    )
}

/// The template one row deploys: one parameter under the row's own name, carrying whatever the
/// row states for the read-only `Arn`, plus the outputs that publish what the stack resolved.
fn template(row: &Row) -> String {
    let mut properties = json!({
        "Name": row.parameter,
        "Type": row.parameter_type,
        "Value": row.value,
        "Tags": {TAG_KEY: TAG_VALUE},
    });
    match row.arn {
        Stated::Nothing => {}
        Stated::Spelled(spelled) => properties["Arn"] = Value::String(spelled.to_string()),
        Stated::TheMintedArn => properties["Arn"] = Value::String(minted_arn(row.parameter)),
    }
    json!({
        "Resources": {LOGICAL_ID: {"Type": "AWS::SSM::Parameter", "Properties": properties}},
        "Outputs": {
            "ParamRef": {"Value": {"Ref": LOGICAL_ID}},
            "ParamArn": {"Value": {"Fn::GetAtt": [LOGICAL_ID, "Arn"]}},
            "ParamType": {"Value": {"Fn::GetAtt": [LOGICAL_ID, "Type"]}},
            "ParamValue": {"Value": {"Fn::GetAtt": [LOGICAL_ID, "Value"]}},
        },
    })
    .to_string()
}

/// One output's value, read off the settled stack's `DescribeStacks` body.
fn output(case: &str, described: &str, key: &str) -> String {
    let outputs = crate::stack_outputs::wire_outputs(described);
    let output = crate::stack_outputs::output_for(&outputs, key)
        .unwrap_or_else(|| panic!("case {case:?}: expected a declared output {key:?} in {described}"));
    output.value.clone().unwrap_or_else(|| {
        panic!("case {case:?}: expected the output {key:?} to carry a value, got {described}")
    })
}

/// The `ResourceStatusReason` of every `CREATE_FAILED` event about the declared parameter.
async fn resource_failures(router: &MultiServiceRouter, case: &str, stack: &str) -> Vec<String> {
    let (code, body) = call(
        router,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| {
            xml_text(event, "LogicalResourceId").as_deref() == Some(LOGICAL_ID)
                && xml_text(event, "ResourceStatus").as_deref()
                    == Some(resource_status::CREATE_FAILED)
        })
        .map(|event| xml_text(event, "ResourceStatusReason").unwrap_or_default())
        .collect()
}

/// The `Parameter` Systems Manager holds under `name`, as `(ARN, Type, Value)` — or `None` when
/// that service holds no parameter under it.
async fn held_parameter(
    router: &MultiServiceRouter,
    name: &str,
) -> Option<(String, String, String)> {
    let (code, body) = ssm(router, "GetParameter", &json!({"Name": name})).await;
    if code != 200 {
        return None;
    }
    let member_text = |member: &str| {
        body.pointer(&format!("/Parameter/{member}"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    Some((
        member_text("ARN"),
        member_text("Type"),
        member_text("Value"),
    ))
}

/// The tags Systems Manager holds on the parameter `name`, as `(Key, Value)` pairs.
async fn held_tags(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<(String, String)> {
    let (code, body) = ssm(
        router,
        "ListTagsForResource",
        &json!({"ResourceType": "Parameter", "ResourceId": name}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListTagsForResource must answer 200, got {code} {body}"
    );
    body.get("TagList")
        .and_then(Value::as_array)
        .map(|listed| {
            listed
                .iter()
                .map(|tag| {
                    (
                        tag.get("Key")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        tag.get("Value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every row: the read-only `Arn` blocks nothing — the stack deploys and the parameter really
/// exists in Systems Manager — and the identifiers the stack publishes are that service's own,
/// never the value the template stated.
#[tokio::test]
async fn a_read_only_arn_is_ignored_and_the_minted_arn_is_published() {
    for row in ROWS {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration.
        let router = router();

        let (code, created) = create_stack(&router, row.stack, &template(row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} {created}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: a read-only property must not block the create; expected {}, got \
             {settled:?} with the stack's own account {:?}",
            status::CREATE_COMPLETE,
            stack_event_reasons(&router, REGION, row.stack).await
        );
        let failures = resource_failures(&router, case, row.stack).await;
        assert!(
            failures.is_empty(),
            "case {case:?}: expected no resource failure, got {failures:?}"
        );

        // The parameter exists in the service that owns it, carrying the declaration's own
        // writable members and the ARN that service minted from its name.
        let expected_arn = minted_arn(row.parameter);
        let held = held_parameter(&router, row.parameter).await;
        assert_eq!(
            held,
            Some((
                expected_arn.clone(),
                row.parameter_type.to_string(),
                row.value.to_string()
            )),
            "case {case:?}: expected Systems Manager to hold the declared parameter under the \
             ARN it mints ({expected_arn:?})"
        );
        assert!(
            held_tags(&router, case, row.parameter)
                .await
                .contains(&(TAG_KEY.to_string(), TAG_VALUE.to_string())),
            "case {case:?}: expected the declared tag on the parameter, got {:?}",
            held_tags(&router, case, row.parameter).await
        );

        // ...and what the stack publishes is that service's own value: `Ref` the name, the
        // `Arn` attribute the minted ARN, and `Type`/`Value` the declaration's.
        let published = [
            ("ParamRef", row.parameter.to_string()),
            ("ParamArn", expected_arn.clone()),
            ("ParamType", row.parameter_type.to_string()),
            ("ParamValue", row.value.to_string()),
        ];
        for (key, wanted) in published {
            let actual = output(case, &described, key);
            assert_eq!(
                actual, wanted,
                "case {case:?}: expected the output {key:?} to answer {wanted:?}, got {actual:?}"
            );
        }

        // The value the template stated for the read-only member reached nobody.
        if let Stated::Spelled(spelled) = row.arn {
            assert_ne!(
                expected_arn, spelled,
                "case {case:?}: expected the parameter's ARN to be Parameter Store's own, got \
                 the declared {spelled:?}"
            );
        }
    }
}

/// Tearing the stack down takes the parameter with it, so Systems Manager answers no parameter
/// under that name — the resource a read-only member did not block was a real one.
#[tokio::test]
async fn tearing_down_a_stack_whose_declaration_stated_the_arn_removes_the_parameter() {
    let case = "the teardown of a declaration that stated the read-only ARN";
    let row = &ROWS[0];
    let router = router();

    let (code, created) = create_stack(&router, row.stack, &template(row), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let settled = settled_stack_status(case, &router, REGION, row.stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the stack to deploy, got {settled:?} with the stack's own \
         account {:?}",
        stack_event_reasons(&router, REGION, row.stack).await
    );
    assert!(
        held_parameter(&router, row.parameter).await.is_some(),
        "case {case:?}: the deployed parameter must be readable before the teardown"
    );

    let (code, body) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DeleteStack must answer 200, got {code} {body}"
    );
    let torn_down = settled_stack(case, &router, REGION, row.stack).await;
    let reported = xml_text(&torn_down, "StackStatus").unwrap_or_default();
    assert!(
        reported.is_empty() || reported == status::DELETE_COMPLETE,
        "case {case:?}: expected the teardown to reach {}, got {reported:?}",
        status::DELETE_COMPLETE
    );

    let (code, answered) = ssm(&router, "GetParameter", &json!({"Name": row.parameter})).await;
    assert_ne!(
        code, 200,
        "case {case:?}: the torn-down parameter must no longer be readable, got {answered}"
    );
    assert!(
        answered.to_string().contains("ParameterNotFound"),
        "case {case:?}: expected Systems Manager's own ParameterNotFound, got {code} {answered}"
    );
}
