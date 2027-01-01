// SPDX-License-Identifier: CC0-1.0

//! What AWS Batch holds a compute-environment create's `computeResources` to BEFORE it
//! resolves or provisions anything — end to end over the restJson1 wire, with the environment
//! the refused call would have left behind read back to prove nothing was written.
//!
//! # The rules under test
//!
//! 1. **A `computeResources` member of the set a create is held to on Fargate capacity is
//!    refused on a Fargate compute environment, naming that member.** Every member of that set
//!    carries the note "this parameter isn't applicable to jobs that are running on Fargate
//!    resources. Don't specify it." (`smithy_query(query="shape", shape="ComputeResource")`),
//!    and the refusal is the modelled `ClientException` (HTTP 400) stating
//!    `<member> is not applicable for Fargate.` inside Batch's frontend envelope. The same
//!    request with the member removed is accepted, and so is the AMI selection
//!    (`ec2Configuration`), which the note alone does not make a constraint.
//! 2. **An `ec2Configuration` entry's `imageIdOverride` is bounded at the maximum the model
//!    declares.** `ImageIdOverride` is `@length(min: 1, max: 256)`
//!    (`smithy_query(query="shape", shape="Ec2Configuration")`), so one character past it is
//!    refused in Batch's own sentence —
//!    `Ec2Configuration[].ImageIdOverride length must not be greater than 256` — rather than in
//!    the framework's generic constraint clause, while a value AT the maximum is accepted and
//!    read back verbatim.
//! 3. **A launch template override may target only instance types and families the resources'
//!    own `instanceTypes` covers** — "`targetInstanceTypes` can target only instance types and
//!    families that are included within the `ComputeResource.instanceTypes` set"
//!    (`smithy_query(query="doc", shape="LaunchTemplateSpecificationOverride",
//!    member="targetInstanceTypes")`) — and a create targeting anything else is refused naming
//!    the targets outside it.
//! 4. **Two overrides may not target overlapping types once families are expanded** —
//!    "`targetInstanceTypes` included within the same launch template override or across launch
//!    template overrides can't overlap for the same compute environment" (the same doc) — and
//!    such a create is refused naming the overlapping pair.
//! 5. **A launch template is named by ONE of its two keys, never by both** — "you must specify
//!    either the launch template ID or launch template name in the request, but not both"
//!    (`smithy_query(query="shape", shape="LaunchTemplateSpecification")`), which each override
//!    states of itself too — so a create (or an update) naming both is refused and nothing is
//!    written, while the same request naming one key is accepted and reads it back.
//!
//! Each rule is asserted over a TABLE whose rows vary what it generalises over: the member and
//! the compute type for rule 1, the length and where in the list it sits for rule 2, and the
//! FORM of the targets and of the instance-type set for rules 3 and 4. Every refusal row also
//! reads the environment back, and every accept row reads the member it carried back, so the
//! rules are pinned on both sides.

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::{batch_service_role, error_code, error_message, Batch};
use crate::refusal_contract::enveloped;

/// The only client error this service's model declares, so the only code a refusal of one of
/// its operations can carry (`smithy_query(query="operation", …)`).
const CLIENT_EXCEPTION: &str = "ClientException";

/// Assert the call was refused with the modelled `ClientException` (HTTP 400) whose message is
/// `detail` inside Batch's frontend envelope, and that the environment it names was not stored.
async fn assert_refused(batch: &Batch, case: &str, name: &str, answered: (u16, Value), detail: &str) {
    let (status, body) = answered;
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        CLIENT_EXCEPTION,
        "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {body}"
    );
    let (stated, _request_id) = enveloped(case, &error_message(&body));
    assert_eq!(
        stated, detail,
        "case {case}: expected the envelope to state {detail:?}, got {stated:?}"
    );
    assert_eq!(
        described(batch, name).await,
        0,
        "case {case}: a refused create must store no compute environment"
    );
}

/// How many compute environments `DescribeComputeEnvironments` reports for `name`.
async fn described(batch: &Batch, name: &str) -> usize {
    let body = batch
        .ok(
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": [name]}),
        )
        .await;
    body["computeEnvironments"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// The `computeResources` document `DescribeComputeEnvironments` reports for `name`.
async fn described_resources(batch: &Batch, case: &str, name: &str) -> Value {
    let body = batch
        .ok(
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": [name]}),
        )
        .await;
    let listed = body["computeEnvironments"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        listed.len(),
        1,
        "case {case}: expected exactly one record for {name}, got {body}"
    );
    listed[0]["computeResources"].clone()
}

/// A create of `name` over `resources`, as a MANAGED and ENABLED environment.
async fn create(batch: &Batch, name: &str, resources: Value) -> (u16, Value) {
    batch
        .call(
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": name,
                "type": "MANAGED",
                "state": "ENABLED",
                "serviceRole": batch_service_role(),
                "computeResources": resources,
            }),
        )
        .await
}

/// The members every row's compute resources carry beside the one it is about: the networking
/// resources of any compute type are launched into, so no row is refused for naming none.
fn base(compute_type: &str) -> Value {
    json!({
        "type": compute_type,
        "maxvCpus": 16,
        "subnets": ["subnet-rules"],
        "securityGroupIds": ["sg-rules"],
    })
}

/// One row of the Fargate-applicability table: the case, the compute type the environment
/// names, the `computeResources` member the create states, the value it carries, and the
/// member the refusal must name (`None` for a row the create accepts).
struct MemberRow {
    case: &'static str,
    compute_type: &'static str,
    member: &'static str,
    value: fn() -> Value,
    named: Option<&'static str>,
}

/// RULE 1: a `computeResources` member that belongs to Amazon EC2 capacity alone is refused on
/// a Fargate compute environment, naming that member, and no environment is created; the same
/// request with the member removed is accepted, and the member on a compute type it applies to
/// is accepted too.
#[tokio::test]
async fn a_member_amazon_ec2_capacity_owns_is_refused_on_fargate() {
    let batch = Batch::new();

    let rows: &[MemberRow] = &[
        MemberRow {
            case: "instance tags on FARGATE",
            compute_type: "FARGATE",
            member: "tags",
            value: || json!({"Name": "batch-instance"}),
            named: Some("tags"),
        },
        MemberRow {
            case: "instance tags on FARGATE_SPOT",
            compute_type: "FARGATE_SPOT",
            member: "tags",
            value: || json!({"Name": "batch-instance"}),
            named: Some("tags"),
        },
        MemberRow {
            case: "instanceTypes on FARGATE",
            compute_type: "FARGATE",
            member: "instanceTypes",
            value: || json!(["m5.large"]),
            named: Some("instanceTypes"),
        },
        MemberRow {
            case: "imageId on FARGATE",
            compute_type: "FARGATE",
            member: "imageId",
            value: || json!("ami-0123456789abcdef0"),
            named: Some("imageId"),
        },
        // The AMI selection is accepted on Fargate capacity too: it is no member of the set a
        // create is held to (`crate::compute_environment_ami_selection`).
        MemberRow {
            case: "an ec2Configuration on FARGATE_SPOT",
            compute_type: "FARGATE_SPOT",
            member: "ec2Configuration",
            value: || json!([{"imageType": "ECS_AL2023"}]),
            named: None,
        },
        MemberRow {
            case: "a launchTemplate on FARGATE",
            compute_type: "FARGATE",
            member: "launchTemplate",
            value: || json!({"launchTemplateName": "lt-fargate"}),
            named: Some("launchTemplate"),
        },
        // The same members on the capacity they APPLY to.
        MemberRow {
            case: "instance tags on EC2",
            compute_type: "EC2",
            member: "tags",
            value: || json!({"Name": "batch-instance"}),
            named: None,
        },
        MemberRow {
            case: "instanceTypes on SPOT",
            compute_type: "SPOT",
            member: "instanceTypes",
            value: || json!(["c5"]),
            named: None,
        },
        MemberRow {
            case: "an ec2Configuration on EC2",
            compute_type: "EC2",
            member: "ec2Configuration",
            value: || json!([{"imageType": "ECS_AL2023"}]),
            named: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let MemberRow {
            case,
            compute_type,
            member,
            value,
            named,
        } = row;
        let name = format!("ce-fargate-member-{index}");
        let mut resources = base(compute_type);
        resources[*member] = value();
        let answered = create(&batch, &name, resources).await;
        match named {
            Some(named) => {
                let detail =
                    state::inapplicable_compute_resource_message(named, state::FARGATE_CAPACITY);
                assert_refused(&batch, case, &name, answered, &detail).await;
            }
            None => {
                let (status, body) = answered;
                assert_eq!(
                    status, 200,
                    "case {case}: expected the create to be accepted, got {status} with {body}"
                );
            }
        }
    }

    // The other side of rule 1: the identical Fargate request with the member REMOVED is
    // accepted, so what is refused is the member and not the request.
    let (status, body) = create(&batch, "ce-fargate-member-removed", base("FARGATE")).await;
    assert_eq!(
        status, 200,
        "case the Fargate request with no EC2-only member: expected 200, got {status} {body}"
    );
}

/// RULE 2: an `ec2Configuration` entry's `imageIdOverride` is refused past the maximum the
/// model declares for it, in Batch's own sentence naming the member and that maximum, with
/// nothing created — and a value AT the maximum is accepted and reported back verbatim.
///
/// The bound is `ImageIdOverride`'s `@length(min: 1, max: 256)`
/// (`smithy_query(query="shape", shape="Ec2Configuration")`), so the rows walk each published
/// end of it and one past: one character, one short of the maximum, the maximum, one past it,
/// far past it, and non-ASCII text whose characters and bytes differ in number — `@length` on
/// a string counts CHARACTERS.
#[tokio::test]
async fn an_image_id_override_past_the_ceiling_is_refused() {
    let batch = Batch::new();
    let at = state::MAX_IMAGE_ID_OVERRIDE_LEN;

    // (case, the override the second entry carries, whether the ceiling is broken)
    let rows: Vec<(String, String, bool)> = vec![
        ("an AMI id".to_string(), "ami-0123456789abcdef0".to_string(), false),
        (
            "one character short of the ceiling".to_string(),
            "b".repeat(at - 1),
            false,
        ),
        ("exactly the ceiling".to_string(), "c".repeat(at), false),
        (
            "one character past the ceiling".to_string(),
            "d".repeat(at + 1),
            true,
        ),
        ("far past the ceiling".to_string(), "e".repeat(at * 4), true),
        (
            "non-ASCII text past the ceiling in characters".to_string(),
            "é".repeat(at + 1),
            true,
        ),
    ];

    for (index, (case, value, refused)) in rows.iter().enumerate() {
        let name = format!("ce-image-override-{index}");
        let mut resources = base("EC2");
        // Two entries, so the member is judged wherever in the list it arrives.
        resources["ec2Configuration"] = json!([
            {"imageType": "ECS_AL2023"},
            {"imageType": "ECS_AL2023", "imageIdOverride": value},
        ]);
        let answered = create(&batch, &name, resources).await;
        if *refused {
            let detail = state::member_length_bound_message(
                state::EC2_CONFIGURATION_IMAGE_ID_OVERRIDE_MEMBER,
                at,
            );
            assert_refused(&batch, case, &name, answered, &detail).await;
            continue;
        }
        let (status, body) = answered;
        assert_eq!(
            status, 200,
            "case {case}: an override of {} characters must be accepted, got {status} {body}",
            value.chars().count()
        );
        let stored = described_resources(&batch, case, &name).await;
        assert_eq!(
            stored["ec2Configuration"][1]["imageIdOverride"].as_str(),
            Some(value.as_str()),
            "case {case}: expected the override read back verbatim, got {stored}"
        );
    }
}

/// A launch template whose overrides target `targets`, one override per entry.
fn launch_template(targets: &[&[&str]]) -> Value {
    json!({
        "launchTemplateName": "lt-overrides",
        "overrides": targets
            .iter()
            .map(|targeted| json!({
                "launchTemplateName": "lt-override",
                "targetInstanceTypes": targeted,
            }))
            .collect::<Vec<Value>>(),
    })
}

/// One row of the override tables: the case, the `instanceTypes` the resources state and the
/// targets of each override. `outside` names the targets rule 3 must refuse and `overlapping`
/// the pair rule 4 must name; a row the create accepts carries neither.
struct OverrideRow {
    case: &'static str,
    instance_types: &'static [&'static str],
    targets: &'static [&'static [&'static str]],
    outside: &'static [&'static str],
    overlapping: Option<(&'static str, &'static str)>,
}

/// RULE 3: a launch template override targeting instance types outside the resources' own
/// `instanceTypes` is refused naming every target outside that set, and no environment is
/// created; an override targeting a type the set covers is accepted and reads its overrides
/// back.
#[tokio::test]
async fn an_override_targeting_outside_the_instance_types_is_refused() {
    let batch = Batch::new();

    let rows: &[OverrideRow] = &[
        OverrideRow {
            case: "a size outside a set naming one size",
            instance_types: &["m5.large"],
            targets: &[&["c5.large"]],
            outside: &["c5.large"],
            overlapping: None,
        },
        OverrideRow {
            case: "a family wider than the size the set names",
            instance_types: &["m5.large"],
            targets: &[&["m5"]],
            outside: &["m5"],
            overlapping: None,
        },
        OverrideRow {
            case: "two targets outside, over two overrides",
            instance_types: &["m5"],
            targets: &[&["c5.large"], &["g5.xlarge"]],
            outside: &["c5.large", "g5.xlarge"],
            overlapping: None,
        },
        // The accept side: a size inside a family the set names, and the very size it names.
        OverrideRow {
            case: "a size inside a named family",
            instance_types: &["c5", "g5"],
            targets: &[&["c5.2xlarge"]],
            outside: &[],
            overlapping: None,
        },
        OverrideRow {
            case: "the very size the set names",
            instance_types: &["m5.large"],
            targets: &[&["m5.large"]],
            outside: &[],
            overlapping: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let OverrideRow {
            case,
            instance_types,
            targets,
            outside,
            ..
        } = row;
        let name = format!("ce-override-target-{index}");
        let mut resources = base("EC2");
        resources["instanceTypes"] = json!(instance_types);
        resources["launchTemplate"] = launch_template(targets);
        let answered = create(&batch, &name, resources).await;
        if !outside.is_empty() {
            let named: Vec<String> = outside.iter().map(|target| (*target).to_string()).collect();
            let detail = state::target_instance_types_outside_message(&named);
            assert_refused(&batch, case, &name, answered, &detail).await;
            continue;
        }
        let (status, body) = answered;
        assert_eq!(
            status, 200,
            "case {case}: expected the create to be accepted, got {status} with {body}"
        );
        let stored = described_resources(&batch, case, &name).await;
        assert_eq!(
            stored["launchTemplate"]["overrides"][0]["targetInstanceTypes"],
            json!(targets[0]),
            "case {case}: expected the overrides read back, got {stored}"
        );
    }
}

/// RULE 4: two launch template overrides targeting overlapping instance types — one a family
/// and another a size inside it, or two naming the same thing — are refused naming the
/// overlapping pair, and no environment is created; disjoint targets are accepted.
#[tokio::test]
async fn two_overrides_targeting_overlapping_instance_types_are_refused() {
    let batch = Batch::new();

    let rows: &[OverrideRow] = &[
        OverrideRow {
            case: "a family and a size inside it",
            instance_types: &["c5"],
            targets: &[&["c5"], &["c5.large"]],
            outside: &[],
            overlapping: Some(("c5.large", "c5")),
        },
        OverrideRow {
            case: "the same size twice",
            instance_types: &["c5"],
            targets: &[&["c5.large"], &["c5.large"]],
            outside: &[],
            overlapping: Some(("c5.large", "c5.large")),
        },
        OverrideRow {
            case: "an overlap inside one override",
            instance_types: &["c5"],
            targets: &[&["c5", "c5.large"]],
            outside: &[],
            overlapping: Some(("c5.large", "c5")),
        },
        // The accept side: two overrides on disjoint types.
        OverrideRow {
            case: "two disjoint sizes of one family",
            instance_types: &["c5"],
            targets: &[&["c5.large"], &["c5.xlarge"]],
            outside: &[],
            overlapping: None,
        },
        OverrideRow {
            case: "two disjoint families",
            instance_types: &["c5", "m5"],
            targets: &[&["c5"], &["m5"]],
            outside: &[],
            overlapping: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let OverrideRow {
            case,
            instance_types,
            targets,
            overlapping,
            ..
        } = row;
        let name = format!("ce-override-overlap-{index}");
        let mut resources = base("EC2");
        resources["instanceTypes"] = json!(instance_types);
        resources["launchTemplate"] = launch_template(targets);
        let answered = create(&batch, &name, resources).await;
        match overlapping {
            Some((specific, wider)) => {
                let detail = state::overlapping_target_instance_types_message(specific, wider);
                assert_refused(&batch, case, &name, answered, &detail).await;
            }
            None => {
                let (status, body) = answered;
                assert_eq!(
                    status, 200,
                    "case {case}: expected the create to be accepted, got {status} with {body}"
                );
            }
        }
    }
}

/// RULE 5: a launch template reference naming the template by BOTH keys is refused, whichever
/// reference of the compute resources carries it, and no environment is created; the identical
/// request naming it by ONE of them is accepted and reads that reference back.
///
/// `LaunchTemplateSpecification` is "an object that represents a launch template that's
/// associated with a compute resource. You must specify either the launch template ID or launch
/// template name in the request, but not both" and each override states the same of itself
/// (`smithy_query(query="shape",
/// shape="LaunchTemplateSpecification,LaunchTemplateSpecificationOverride")`).
///
/// The rows vary what the rule generalises over: WHICH keys the reference states (the id alone,
/// the name alone, both, and an empty value beside one), and WHERE the reference sits (the
/// resources' own `launchTemplate` and the template an override names).
#[tokio::test]
async fn a_launch_template_named_by_both_keys_is_refused() {
    let batch = Batch::new();

    // (case, the launchTemplate the create carries, whether the reference is ambiguous)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "the id alone",
            json!({"launchTemplateId": "lt-0123456789abcdef0"}),
            false,
        ),
        ("the name alone", json!({"launchTemplateName": "lt-one"}), false),
        (
            "both keys",
            json!({
                "launchTemplateId": "lt-0123456789abcdef0",
                "launchTemplateName": "lt-one",
            }),
            true,
        ),
        (
            "both keys beside a version",
            json!({
                "launchTemplateId": "lt-0123456789abcdef0",
                "launchTemplateName": "lt-one",
                "version": "$Default",
            }),
            true,
        ),
        (
            "the id beside an EMPTY name, which names nothing",
            json!({"launchTemplateId": "lt-0123456789abcdef0", "launchTemplateName": ""}),
            false,
        ),
        (
            "an override naming both keys, beside a reference naming one",
            json!({
                "launchTemplateName": "lt-one",
                "overrides": [{
                    "launchTemplateId": "lt-0123456789abcdef0",
                    "launchTemplateName": "lt-two",
                    "targetInstanceTypes": ["c5.large"],
                }],
            }),
            true,
        ),
        (
            "an override naming one key",
            json!({
                "launchTemplateName": "lt-one",
                "overrides": [{
                    "launchTemplateName": "lt-two",
                    "targetInstanceTypes": ["c5.large"],
                }],
            }),
            false,
        ),
    ];

    for (index, (case, launch_template, ambiguous)) in rows.into_iter().enumerate() {
        let name = format!("ce-launch-template-keys-{index}");
        let mut resources = base("EC2");
        resources["instanceTypes"] = json!(["c5"]);
        resources["launchTemplate"] = launch_template.clone();
        let answered = create(&batch, &name, resources).await;
        if ambiguous {
            assert_refused(
                &batch,
                case,
                &name,
                answered,
                state::AMBIGUOUS_LAUNCH_TEMPLATE_REFERENCE,
            )
            .await;
            continue;
        }
        let (status, body) = answered;
        assert_eq!(
            status, 200,
            "case {case}: expected the create to be accepted, got {status} with {body}"
        );
        let stored = described_resources(&batch, case, &name).await;
        assert_eq!(
            stored["launchTemplate"]["launchTemplateId"],
            launch_template["launchTemplateId"],
            "case {case}: expected the reference read back, got {stored}"
        );
    }

    // The same rule on the UPDATE of an environment created over one key: an update restating
    // the reference ambiguously is refused too, and the stored reference is left as it was.
    let name = "ce-launch-template-keys-update";
    let mut resources = base("EC2");
    resources["instanceTypes"] = json!(["c5"]);
    resources["launchTemplate"] = json!({"launchTemplateName": "lt-one"});
    let (status, body) = create(&batch, name, resources).await;
    assert_eq!(
        status, 200,
        "case the update's environment: expected the create to be accepted, got {status} {body}"
    );
    let (status, body) = batch
        .call(
            "/v1/updatecomputeenvironment",
            json!({
                "computeEnvironment": name,
                "computeResources": {
                    "launchTemplate": {
                        "launchTemplateId": "lt-0123456789abcdef0",
                        "launchTemplateName": "lt-two",
                    },
                },
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case the ambiguous update: expected HTTP 400, got {status} with {body}"
    );
    let (stated, _request_id) = enveloped("the ambiguous update", &error_message(&body));
    assert_eq!(
        stated,
        state::AMBIGUOUS_LAUNCH_TEMPLATE_REFERENCE,
        "case the ambiguous update: expected the envelope to state the rule, got {stated:?}"
    );
    let stored = described_resources(&batch, "the ambiguous update", name).await;
    assert_eq!(
        stored["launchTemplate"]["launchTemplateName"],
        json!("lt-one"),
        "case the ambiguous update: the stored reference is left as it was, got {stored}"
    );
}
