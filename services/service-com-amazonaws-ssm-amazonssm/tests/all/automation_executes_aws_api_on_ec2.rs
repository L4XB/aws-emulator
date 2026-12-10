// SPDX-License-Identifier: CC0-1.0

//! An Automation runbook's `aws:executeAwsApi` step against a service the emulator serves on
//! its OWN protocol rather than an AWS JSON one: Amazon EC2, whose model declares `ec2Query`.
//!
//! RULE: `aws:executeAwsApi` "calls and runs a single Amazon Web Services API action", so the
//! `Service`/`Api` pair a step names is dispatched by binding the request the NAMED SERVICE's
//! own model declares — every operation that model declares is callable, and the only name a
//! step is told is not callable is one the model declares no operation of. Nothing about the
//! protocol a service speaks narrows WHICH of its operations a runbook may call.
//!
//! Every row here calls a different operation of Amazon EC2 — reads selected by a filter, by
//! ids and by nothing at all, and a write — against resources that service itself minted
//! through its own front door, and reads what the step did back through that same front door.
//! So a step that selected an output the service did not answer, or that reported a write
//! nothing performed, fails here.
//!
//! The two services run on ONE shared engine, the way the assembled router mounts them, and
//! each step's call travels over the emulator's own in-process callback back into this same
//! router. The runbooks, the start and the reads go through the front door a client uses,
//! reusing this crate's own Automation harness ([`super::automation_step_actions`]): an
//! automation is `Pending` until the service picks it up, so each case moves the clock to that
//! instant through the store rather than sleeping for it, and then reads the execution until it
//! has come to rest.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::automation_step_actions::{
    at_rest, one_step_runbook, pick_up, runbook, started, step, text,
};

/// The Region every call here is signed for, which is the one the Automation harness starts an
/// execution in — so the step's own API call is made in it too.
const REGION: &str = "us-west-2";

/// The EC2 API version a client sends in an `ec2Query` body
/// (`smithy_query(query="service_info")` reports `version: 2016-11-15`).
const API_VERSION: &str = "2016-11-15";

/// The VPC this suite's resources live in, and the subnet of it, as the CIDR blocks the creates
/// below name. Deliberately not a default-network range, so a read filtered by this CIDR can
/// only report the VPC these cases minted.
const VPC_CIDR: &str = "10.9.0.0/16";
const SUBNET_CIDR: &str = "10.9.1.0/24";

/// A router with Systems Manager and Amazon EC2 mounted on one engine, and that engine — the
/// handle a case moves the automation's pickup with.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not what this suite is about; the router still reads the SigV4 credential
    // scope below, which is where each service's Region comes from.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// Percent-encode the characters that are significant in an `application/x-www-form-urlencoded`
/// body, which is what a client's own encoder does to a value carrying one.
fn form_value(value: &str) -> String {
    value
        .chars()
        .map(|letter| match letter {
            '&' => "%26".to_string(),
            '=' => "%3D".to_string(),
            '+' => "%2B".to_string(),
            '%' => "%25".to_string(),
            ' ' => "%20".to_string(),
            ';' => "%3B".to_string(),
            other => other.to_string(),
        })
        .collect()
}

/// One Amazon EC2 call through that service's OWN front door: an `ec2Query` POST whose body
/// carries `Action=<Operation>`, answered with XML. Answers the status and the body.
///
/// This is how every resource a step reads is minted and how every effect a step had is read
/// back, so nothing here is asserted against state this suite wrote itself.
async fn ec2(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_value(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://ec2.{REGION}.amazonaws.com/"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/ec2/\
                 aws4_request, SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed ec2Query request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = String::from_utf8_lossy(&response.into_body()).into_owned();
    (status, answered)
}

/// The text of the first `name` element of an XML answer, or `None` when it carries none.
fn element(body: &str, name: &str) -> Option<String> {
    let document = roxmltree::Document::parse(body).ok()?;
    document
        .descendants()
        .find(|node| node.has_tag_name(name))
        .and_then(|node| node.text().map(ToString::to_string))
}

/// Every text of every `name` element of an XML answer, in document order.
fn elements(body: &str, name: &str) -> Vec<String> {
    let Ok(document) = roxmltree::Document::parse(body) else {
        return Vec::new();
    };
    document
        .descendants()
        .filter(|node| node.has_tag_name(name))
        .filter_map(|node| node.text().map(ToString::to_string))
        .collect()
}

/// The VPC and the subnet of it Amazon EC2 mints for this suite, as their ids.
async fn given_network(router: &MultiServiceRouter) -> (String, String) {
    let (status, created) = ec2(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await;
    assert_eq!(
        status, 200,
        "setup: Amazon EC2 must create the VPC, got {status} with {created}"
    );
    let vpc_id = element(&created, "vpcId")
        .unwrap_or_else(|| panic!("setup: CreateVpc must report the VPC it minted: {created}"));
    let (status, created) = ec2(
        router,
        "CreateSubnet",
        &[("VpcId", &vpc_id), ("CidrBlock", SUBNET_CIDR)],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: Amazon EC2 must create the subnet, got {status} with {created}"
    );
    let subnet_id = element(&created, "subnetId").unwrap_or_else(|| {
        panic!("setup: CreateSubnet must report the subnet it minted: {created}")
    });
    (vpc_id, subnet_id)
}

/// Run a one-step `aws:executeAwsApi` runbook and answer the execution it came to rest as.
///
/// `inputs` carries the step's `Service`/`Api` pair and the called API's own parameters beside
/// them; `outputs` the step's declared outputs, left off entirely when the case declares none.
async fn ran(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    inputs: Value,
    outputs: Value,
) -> Value {
    let name: String = format!(
        "Ec2-{}",
        case.chars()
            .map(|letter| if letter.is_ascii_alphanumeric() { letter } else { '-' })
            .collect::<String>()
    );
    let mut declared = json!({"name": "call", "action": "aws:executeAwsApi", "inputs": inputs});
    let projected = if outputs.as_array().is_some_and(|declared| !declared.is_empty()) {
        declared["outputs"] = outputs;
        vec!["call.Reported"]
    } else {
        Vec::new()
    };
    runbook(
        router,
        &name,
        &one_step_runbook(declared, projected, json!({})),
    )
    .await;
    let id = started(router, case, &json!({"DocumentName": name})).await;
    pick_up(engine);
    at_rest(router, case, &id).await
}

/// One row of the read table: the operation the step calls, the parameters it carries, the
/// selector it reads out of that operation's own answer, and what the service's own state makes
/// that selection come to.
struct ReadRow {
    case: &'static str,
    api: &'static str,
    /// Built from the ids Amazon EC2 minted, which is what a request naming one carries.
    parameters: fn(&str, &str) -> Value,
    selector: &'static str,
    expected: fn(&str, &str) -> String,
}

/// Every operation of the named service is callable: one row per class of Amazon EC2 operation
/// an `aws:executeAwsApi` step reaches — a read selected by a filter, a read naming ids, a read
/// carrying no input at all, a read of a resource another operation created as a side effect —
/// each selecting an output out of that operation's own answer.
///
/// None of these operations is bound anywhere by name: the request is laid out from the
/// service's own model, so the rows differ only in what they ask for.
#[tokio::test]
async fn an_execute_aws_api_step_reaches_any_operation_of_the_service_it_names() {
    let (router, engine) = emulator();
    let (vpc_id, subnet_id) = given_network(&router).await;

    let rows = vec![
        ReadRow {
            case: "a VPC read selected by a filter the step carries",
            api: "DescribeVpcs",
            parameters: |_vpc, _subnet| {
                json!({"Filters": [{"Name": "cidr", "Values": [VPC_CIDR]}]})
            },
            selector: "$.Vpcs[0].VpcId",
            expected: |vpc, _subnet| vpc.to_string(),
        },
        ReadRow {
            case: "the same read naming the resource by id instead",
            api: "DescribeVpcs",
            parameters: |vpc, _subnet| json!({"VpcIds": [vpc]}),
            selector: "$.Vpcs[0].CidrBlock",
            expected: |_vpc, _subnet| VPC_CIDR.to_string(),
        },
        ReadRow {
            case: "a subnet read, another resource kind of the same service",
            api: "DescribeSubnets",
            parameters: |vpc, _subnet| json!({"Filters": [{"Name": "vpc-id", "Values": [vpc]}]}),
            selector: "$.Subnets[0].SubnetId",
            expected: |_vpc, subnet| subnet.to_string(),
        },
        ReadRow {
            case: "a read whose request carries no parameter at all",
            api: "DescribeAvailabilityZones",
            parameters: |_vpc, _subnet| json!({}),
            selector: "$.AvailabilityZones[0].RegionName",
            expected: |_vpc, _subnet| REGION.to_string(),
        },
        ReadRow {
            case: "a security group read, of the group the VPC create made",
            api: "DescribeSecurityGroups",
            parameters: |vpc, _subnet| json!({"Filters": [{"Name": "vpc-id", "Values": [vpc]}]}),
            selector: "$.SecurityGroups[0].VpcId",
            expected: |vpc, _subnet| vpc.to_string(),
        },
    ];

    for row in rows {
        let ReadRow {
            case,
            api,
            parameters,
            selector,
            expected,
        } = row;
        let mut inputs = json!({"Service": "ec2", "Api": api});
        for (member, value) in parameters(&vpc_id, &subnet_id)
            .as_object()
            .cloned()
            .unwrap_or_default()
        {
            inputs[member] = value;
        }
        let execution = ran(
            &router,
            &engine,
            case,
            inputs,
            json!([{"Name": "Reported", "Selector": selector, "Type": "String"}]),
        )
        .await;

        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected the automation to reach Success, got {execution}"
        );
        let called = step(&execution, "call");
        assert_eq!(
            text(&called, "StepStatus"),
            "Success",
            "case {case:?}: expected the step to reach Success, got {called}"
        );
        let wanted = json!({"Reported": [expected(&vpc_id, &subnet_id)]});
        assert_eq!(
            called["Outputs"], wanted,
            "case {case:?}: expected the step to select {wanted}, got {called}"
        );
    }
}

/// One row of the write table: the resources the step tags and the tags it puts on each.
struct WriteRow<'a> {
    case: &'static str,
    resources: Vec<&'a str>,
    tags: Vec<(&'static str, &'static str)>,
}

/// A WRITE through the same step action really changes the called service's state: the tags the
/// step puts on each resource are the tags Amazon EC2 itself then reports, and a step whose
/// operation answers no output member at all still reaches `Success`.
#[tokio::test]
async fn an_execute_aws_api_write_is_an_effect_the_called_service_reports() {
    let (router, engine) = emulator();
    let (vpc_id, subnet_id) = given_network(&router).await;

    // One row per shape the write takes: one resource and one tag, and two resources with two
    // tags each — the lists an `ec2Query` request carries flattened.
    let rows = vec![
        WriteRow {
            case: "one resource, one tag",
            resources: vec![&vpc_id],
            tags: vec![("Owner", "discovery")],
        },
        WriteRow {
            case: "two resources, two tags each",
            resources: vec![&vpc_id, &subnet_id],
            tags: vec![("Stage", "probe"), ("Managed", "automation")],
        },
    ];

    for row in rows {
        let WriteRow {
            case,
            resources,
            tags,
        } = row;
        let mut inputs = json!({"Service": "ec2", "Api": "CreateTags"});
        inputs["Resources"] = json!(resources);
        inputs["Tags"] = Value::Array(
            tags.iter()
                .map(|(key, value)| json!({"Key": key, "Value": value}))
                .collect(),
        );
        // `CreateTags` answers no output member at all, so the step declares no output.
        let execution = ran(&router, &engine, case, inputs, json!([])).await;
        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected the automation to reach Success, got {execution}"
        );
        assert_eq!(
            step(&execution, "call")["Outputs"],
            json!({}),
            "case {case:?}: expected no outputs for an operation that answers none, got \
             {execution}"
        );

        // What Amazon EC2 holds now, read through its own `DescribeTags`: the step's write is
        // that service's own state, resource by resource.
        for resource in &resources {
            let (status, described) = ec2(
                &router,
                "DescribeTags",
                &[
                    ("Filter.1.Name", "resource-id"),
                    ("Filter.1.Value.1", resource),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DescribeTags must succeed for {resource}, got {status} with \
                 {described}"
            );
            let held: Vec<(String, String)> = elements(&described, "key")
                .into_iter()
                .zip(elements(&described, "value"))
                .collect();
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

/// The called service's own REFUSAL is what fails the step, worded as the AWS SDK words one —
/// which for a service whose model declares `ec2Query` means the code and the sentence of its
/// own error envelope, not an answer this runtime authored.
#[tokio::test]
async fn an_ec2_refusal_fails_the_step_with_that_services_own_code() {
    let (router, engine) = emulator();

    // (case, the operation, its parameters, the code Amazon EC2 answers)
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a read naming a VPC the account does not have",
            "DescribeVpcs",
            json!({"VpcIds": ["vpc-00000000000000000"]}),
            "InvalidVpcID.NotFound",
        ),
        (
            "a read carrying a filter the operation does not document",
            "DescribeSubnets",
            json!({"Filters": [{"Name": "not-a-filter", "Values": ["x"]}]}),
            "InvalidParameterValue",
        ),
    ];

    for (case, api, parameters, expected_code) in rows {
        let mut inputs = json!({"Service": "ec2", "Api": api});
        for (member, value) in parameters.as_object().cloned().unwrap_or_default() {
            inputs[member] = value;
        }
        let execution = ran(
            &router,
            &engine,
            case,
            inputs,
            json!([{"Name": "Reported", "Selector": "$.Vpcs[0].VpcId", "Type": "String"}]),
        )
        .await;

        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            "Failed",
            "case {case:?}: expected the automation to fail with the service's refusal, got \
             {execution}"
        );
        let failure = text(&execution, "FailureMessage");
        assert!(
            failure.contains(expected_code) && failure.contains(api),
            "case {case:?}: expected the failure to carry the {expected_code} refusal of {api}, \
             got {failure:?}"
        );
        assert_eq!(
            step(&execution, "call")["Outputs"],
            json!({}),
            "case {case:?}: expected no outputs for a call that was refused, got {execution}"
        );
    }
}
