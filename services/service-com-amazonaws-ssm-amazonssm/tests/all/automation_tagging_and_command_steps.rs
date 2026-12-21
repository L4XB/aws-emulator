// SPDX-License-Identifier: CC0-1.0

//! The two Automation step actions that act on ANOTHER surface's resources, end to end: the
//! resources an `aws:createTags` step tags, and the Run Command command an `aws:runCommand`
//! step sends and waits for.
//!
//! RULES under test:
//!
//! * an `aws:createTags` step TAGS the resources its `ResourceIds` names, in the service that
//!   owns each of them, and the step and its execution reach `Success` — which `ResourceType`
//!   the step means decides which API is called, and a step that declares none means the
//!   action's documented default (`EC2`), so a runbook tagging an Amazon EC2 resource needs no
//!   `ResourceType` at all. The tag a later read reports is the OWNING service's own;
//! * an `aws:runCommand` step SENDS the document it names to the managed nodes it names and
//!   the step is complete when that command is — so the execution reaches `Success` carrying
//!   the action's own outputs (`CommandId`, `Status`, `ResponseCode`, `Output`), and the
//!   command those outputs name is one Run Command itself reports;
//! * a runbook whose step declares an input its action does not define is refused at
//!   `CreateDocument` with `InvalidDocumentContent` and no document is stored.
//!
//! Every call goes through the front door a client uses — `awsJson1_1` for Systems Manager,
//! `ec2Query` for Amazon EC2, `awsQuery` for IAM — and the calls the steps make travel over
//! the emulator's own in-process callback back into this same router, so a step's effect is
//! state a client reads back through the owning service's own operations. Nothing reaches into
//! a state struct: an automation is `Pending` until the service picks it up and a command
//! settles on the service's own clock, so the cases LOOK AGAIN until the condition holds
//! rather than waiting a fixed time.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ec2_managed_node_registration::{
    create_profile, ec2, element, image_id, launch, node_when_registered, Grant, Profile,
    AL2023_PARAMETER, DEADLINE, EC2_PRINCIPAL, POLL_PAUSE,
};
use crate::parameter_store::{call_in_region, error_code, error_message, REGION};

/// A router with Systems Manager, Amazon EC2 and IAM mounted on ONE shared engine, the way the
/// assembled router mounts them: the resources a step tags are Amazon EC2's, the node a command
/// runs on is a managed node derived from all three, and the automation is this service's.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not what this suite is about; the router still reads the SigV4 credential
    // scope, which is where each call's Region comes from.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// The `AutomationExecutionStatus` values an execution never leaves again
/// (`smithy_query(query="shape",shape="AutomationExecutionStatus")`).
const TERMINAL_STATUSES: &[&str] = &["Success", "TimedOut", "Failed", "Cancelled", "Exited"];

/// A string member of a body.
fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or("<unset>").to_string()
}

/// Create the Automation runbook `name` with `content`, as the status and body the create
/// answered — asserted by the caller, because one case here is about a create being REFUSED.
async fn create_runbook(
    router: &MultiServiceRouter,
    name: &str,
    content: &Value,
) -> (u16, Value) {
    call_in_region(
        router,
        REGION,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": content.to_string(),
        }),
    )
    .await
}

/// Start the runbook `name` and answer the execution id it minted.
async fn start(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, started) = call_in_region(
        router,
        REGION,
        "StartAutomationExecution",
        &json!({"DocumentName": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the automation must start, got {status} with {started}"
    );
    text(&started, "AutomationExecutionId")
}

/// Read the execution until it has come to rest on the SERVICE's own clock, and answer what it
/// came to rest as.
///
/// Nothing here moves a stored instant: the pickup the start owes and the span a command's
/// invocation settles in are the service's own, so the loop looks again for the CONDITION — a
/// terminal status — until [`DEADLINE`] passes.
async fn at_rest(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Value {
    let until = Instant::now() + DEADLINE;
    loop {
        let (status, answered) = call_in_region(
            router,
            REGION,
            "GetAutomationExecution",
            &json!({"AutomationExecutionId": execution_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetAutomationExecution must answer, got {status} with {answered}"
        );
        let execution = answered["AutomationExecution"].clone();
        let reported = text(&execution, "AutomationExecutionStatus");
        if TERMINAL_STATUSES.contains(&reported.as_str()) {
            return execution;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected the automation to come to rest, and it is still \
             {reported:?}: {execution}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// One step of an execution, by name.
fn step(execution: &Value, name: &str) -> Value {
    execution["StepExecutions"]
        .as_array()
        .and_then(|steps| {
            steps
                .iter()
                .find(|step| step["StepName"].as_str() == Some(name))
                .cloned()
        })
        .unwrap_or(Value::Null)
}

/// A one-step runbook declaring `action` with `inputs`.
fn one_step(action: &str, inputs: Value) -> Value {
    json!({
        "schemaVersion": "0.3",
        "description": "one step",
        "mainSteps": [{"name": "theStep", "action": action, "inputs": inputs}],
    })
}

/// The VPC and the security group of it this suite tags, as their ids.
async fn network(router: &MultiServiceRouter, case: &str, cidr: &str) -> (String, String) {
    let (status, created) = ec2(router, REGION, "CreateVpc", &[("CidrBlock", cidr)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the VPC must be created, got {status} with {created}"
    );
    let vpc_id = element(&created, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc reports a vpcId: {created}"));
    let (status, group) = ec2(
        router,
        REGION,
        "CreateSecurityGroup",
        &[
            ("VpcId", &vpc_id),
            ("GroupName", "tagged-by-automation"),
            ("GroupDescription", "tagged by an automation"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the security group must be created, got {status} with {group}"
    );
    let group_id = element(&group, "groupId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup reports a groupId: {group}"));
    (vpc_id, group_id)
}

/// The tags Amazon EC2 itself reports on `resource`, as `(key, value)` pairs.
async fn ec2_tags(router: &MultiServiceRouter, case: &str, resource: &str) -> Vec<(String, String)> {
    let (status, described) = ec2(
        router,
        REGION,
        "DescribeTags",
        &[("Filter.1.Name", "resource-id"), ("Filter.1.Value.1", resource)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeTags must answer for {resource}, got {status} with {described}"
    );
    let Ok(document) = roxmltree::Document::parse(&described) else {
        return Vec::new();
    };
    document
        .descendants()
        .filter(|node| node.has_tag_name("item"))
        .filter_map(|item| {
            let key = item
                .children()
                .find(|child| child.has_tag_name("key"))
                .and_then(|child| child.text())?;
            let value = item
                .children()
                .find(|child| child.has_tag_name("value"))
                .and_then(|child| child.text())
                .unwrap_or_default();
            Some((key.to_string(), value.to_string()))
        })
        .collect()
}

/// One row of the tagging table: the resources a step names and the tags it puts on each,
/// beside the `ResourceType` it declares — `None` for a step that declares none, which means
/// the action's documented default.
struct TagRow {
    case: &'static str,
    resource_type: Option<&'static str>,
    resources: Vec<String>,
    tags: Vec<(&'static str, &'static str)>,
}

/// RULE: an `aws:createTags` step tags the resources it names in the service that owns them,
/// with the resource type the step declares or the action's documented default when it
/// declares none — and the execution reaches `Success`.
///
/// The rows differ along what the rule generalises over: whether the step declares a
/// `ResourceType` at all, how many resources it names, how many tags it puts on each, and
/// which kind of resource those ids name.
#[tokio::test]
async fn a_create_tags_step_tags_the_resources_it_names_in_the_owning_service() {
    let router = emulator();
    let (vpc_id, group_id) = network(&router, "the network a step tags", "10.31.0.0/16").await;

    let rows: Vec<TagRow> = vec![
        TagRow {
            case: "a VPC and its security group, with no ResourceType at all",
            resource_type: None,
            resources: vec![vpc_id.clone(), group_id.clone()],
            tags: vec![("Network", "shared"), ("Managed", "automation")],
        },
        TagRow {
            case: "one resource with one tag, naming the default type explicitly",
            resource_type: Some("EC2"),
            resources: vec![vpc_id.clone()],
            tags: vec![("Stage", "probe")],
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let TagRow {
            case,
            resource_type,
            resources,
            tags,
        } = row;
        let mut inputs = json!({
            "ResourceIds": resources,
            "Tags": tags
                .iter()
                .map(|(key, value)| json!({"Key": key, "Value": value}))
                .collect::<Vec<Value>>(),
        });
        if let Some(resource_type) = resource_type {
            inputs["ResourceType"] = Value::String(resource_type.to_string());
        }
        let name = format!("CreateTagsStep-{index}");
        let (status, created) =
            create_runbook(&router, &name, &one_step("aws:createTags", inputs)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the runbook must be created, got {status} with {created}"
        );
        let execution_id = start(&router, case, &name).await;
        let execution = at_rest(&router, case, &execution_id).await;
        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected the automation to reach Success, got {execution}"
        );
        assert_eq!(
            text(&step(&execution, "theStep"), "StepStatus"),
            "Success",
            "case {case:?}: expected the step to reach Success, got {execution}"
        );
        // ... and the tags are the OWNING service's own state, read back through its own
        // reader.
        for resource in &resources {
            let held = ec2_tags(&router, case, resource).await;
            for (key, value) in &tags {
                assert!(
                    held.iter()
                        .any(|(held_key, held_value)| held_key == key && held_value == value),
                    "case {case:?}: expected Amazon EC2 to report the tag {key}={value} on \
                     {resource}, got {held:?}"
                );
            }
        }
    }
}

/// RULE: an `aws:createTags` step whose `ResourceType` names a resource of SYSTEMS MANAGER
/// itself tags it through this service's own tagging operation, and the tag is reported by
/// this service's own reader.
#[tokio::test]
async fn a_create_tags_step_tags_a_parameter_through_this_services_own_tagging() {
    let case = "a parameter tagged by a runbook";
    let router = emulator();
    let parameter = "/automation/tagged-parameter";
    let (status, put) = call_in_region(
        &router,
        REGION,
        "PutParameter",
        &json!({"Name": parameter, "Type": "String", "Value": "held"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the parameter must be put first, got {status} with {put}"
    );

    let name = "CreateTagsStep-Parameter";
    let (status, created) = create_runbook(
        &router,
        name,
        &one_step(
            "aws:createTags",
            json!({
                "ResourceType": "Parameter",
                "ResourceIds": [parameter],
                "Tags": [{"Key": "Owner", "Value": "discovery"}],
            }),
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the runbook must be created, got {status} with {created}"
    );
    let execution_id = start(&router, case, name).await;
    let execution = at_rest(&router, case, &execution_id).await;
    assert_eq!(
        text(&execution, "AutomationExecutionStatus"),
        "Success",
        "case {case:?}: expected the automation to reach Success, got {execution}"
    );
    let (status, listed) = call_in_region(
        &router,
        REGION,
        "ListTagsForResource",
        &json!({"ResourceType": "Parameter", "ResourceId": parameter}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTagsForResource must answer, got {status} with {listed}"
    );
    assert_eq!(
        listed["TagList"],
        json!([{"Key": "Owner", "Value": "discovery"}]),
        "case {case:?}: expected the tag the step put, got {listed}"
    );
}

/// RULE: an `aws:runCommand` step sends the document it names to the nodes it names and is
/// complete when that command is — so the execution reaches `Success` carrying the action's
/// own outputs, and the command they name is one Run Command itself reports.
#[tokio::test]
async fn a_run_command_step_sends_a_command_and_waits_for_it() {
    let case = "a command step against a managed node";
    let router = emulator();
    // A role Amazon EC2 may act as carrying the AWS-managed policy a client attaches to make
    // an instance a managed node, and an instance launched with it.
    let profile = Profile {
        name: "automation-run-command",
        trusts: EC2_PRINCIPAL,
        grant: Grant::AwsManaged,
    };
    create_profile(&router, &profile).await;
    let image = image_id(&router, AL2023_PARAMETER).await;
    let instance = launch(&router, case, REGION, &image, Some(profile.name)).await;
    let node = node_when_registered(&router, case, REGION, &instance).await;
    assert_eq!(
        node["InstanceId"].as_str(),
        Some(instance.as_str()),
        "case {case:?}: the launched instance must be the managed node, got {node}"
    );

    let name = "RunCommandStep";
    let (status, created) = create_runbook(
        &router,
        name,
        &one_step(
            "aws:runCommand",
            json!({
                "DocumentName": "AWS-RunShellScript",
                "InstanceIds": [instance],
                "Parameters": {"commands": ["echo run-command-step"]},
            }),
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the runbook must be created, got {status} with {created}"
    );
    let execution_id = start(&router, case, name).await;
    let execution = at_rest(&router, case, &execution_id).await;
    assert_eq!(
        text(&execution, "AutomationExecutionStatus"),
        "Success",
        "case {case:?}: expected the automation to reach Success, got {execution}"
    );
    let ran = step(&execution, "theStep");
    assert_eq!(
        text(&ran, "StepStatus"),
        "Success",
        "case {case:?}: expected the step to reach Success, got {ran}"
    );
    // The action's own outputs: the command it sent, the status that command ended at, and the
    // exit code and output of the node's own run of it.
    let outputs = ran["Outputs"].clone();
    let command_id = outputs["CommandId"][0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the step reports a CommandId, got {ran}"))
        .to_string();
    assert_eq!(
        outputs["Status"],
        json!(["Success"]),
        "case {case:?}: expected the command's own status among the step's outputs, got {ran}"
    );
    assert_eq!(
        outputs["ResponseCode"],
        json!(["0"]),
        "case {case:?}: expected the node's own exit code among the step's outputs, got {ran}"
    );
    assert_eq!(
        outputs["Output"],
        json!(["run-command-step\n"]),
        "case {case:?}: expected what the node printed among the step's outputs, got {ran}"
    );

    // ... and the command those outputs name is one Run Command itself holds, with one
    // invocation on the node the step named.
    let (status, listed) = call_in_region(
        &router,
        REGION,
        "ListCommands",
        &json!({"CommandId": command_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListCommands must answer, got {status} with {listed}"
    );
    assert_eq!(
        listed["Commands"][0]["DocumentName"],
        json!("AWS-RunShellScript"),
        "case {case:?}: expected the command the step sent, got {listed}"
    );
    let (status, invocation) = call_in_region(
        &router,
        REGION,
        "GetCommandInvocation",
        &json!({"CommandId": command_id, "InstanceId": instance}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCommandInvocation must answer, got {status} with {invocation}"
    );
    assert_eq!(
        text(&invocation, "Status"),
        "Success",
        "case {case:?}: expected the node's invocation to have succeeded, got {invocation}"
    );
    assert_eq!(
        text(&invocation, "StandardOutputContent"),
        "run-command-step\n",
        "case {case:?}: expected what the node printed, got {invocation}"
    );
}

/// RULE: a runbook whose step declares an input its action does not define is refused at the
/// create, with the action's own input set and the inputs the step supplied in the refusal,
/// and no document is stored.
#[tokio::test]
async fn a_runbook_whose_step_carries_an_unknown_input_is_refused_and_stored_nowhere() {
    let case = "a tagging step carrying another API's member";
    let router = emulator();
    let name = "CreateTagsStep-DryRun";
    let content = json!({
        "schemaVersion": "0.3",
        "description": "a step carrying an input the action does not take",
        "mainSteps": [{
            "name": "theStep",
            "action": "aws:createTags",
            "inputs": {
                "ResourceIds": ["vpc-00000000000000001"],
                "Tags": [{"Key": "Owner", "Value": "discovery"}],
                "DryRun": false,
            },
        }],
    });
    let (status, refused) = create_runbook(&router, name, &content).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the create to be refused, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "InvalidDocumentContent",
        "case {case:?}: expected the content class, got {refused}"
    );
    let stated = error_message(&refused);
    assert!(
        stated.starts_with("Unknown input names provided. Known=[ [")
            && stated.contains("ResourceIds, ResourceType, Tags")
            && stated.contains("Provided=[ ["),
        "case {case:?}: expected the unknown-input sentence, got {stated:?}"
    );
    // ... and nothing was stored: the document the refused create named is one this endpoint
    // holds nothing for.
    let (status, read) =
        call_in_region(&router, REGION, "DescribeDocument", &json!({"Name": name})).await;
    assert_ne!(
        status, 200,
        "case {case:?}: expected the refused document to be stored nowhere, got {read}"
    );

    // The counter-case: the same runbook without that input is created and started.
    let (status, created) = create_runbook(
        &router,
        "CreateTagsStep-Accepted",
        &one_step(
            "aws:createTags",
            json!({
                "ResourceIds": ["vpc-00000000000000001"],
                "Tags": [{"Key": "Owner", "Value": "discovery"}],
            }),
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the same runbook without that input must be created, got {status} with \
         {created}"
    );
}
