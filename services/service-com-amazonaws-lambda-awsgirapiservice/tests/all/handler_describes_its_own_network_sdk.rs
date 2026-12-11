// SPDX-License-Identifier: CC0-1.0

//! A VPC-attached handler that READS the Amazon EC2 inventory through the AWS SDK its managed
//! runtime supplies.
//!
//! RULE: the AWS SDK a managed runtime puts on a handler's import path is generated from the
//! called service's own model, so a call it makes is dispatched to that service whichever
//! operation of it the handler names — the operations are the service's model's, not a list the
//! runtime keeps — and what the handler reads back is that service's own answer: its output
//! members for a served call, and its own error code for a refused one.
//!
//! That is the ordinary shape of a VPC-aware function, of a custom resource's provider and of a
//! remediation handler: each reads the network it runs in (`DescribeVpcs`,
//! `DescribeSubnets`, `DescribeSecurityGroups`) before it reports or changes anything. A runtime
//! whose SDK bound only a hand-picked few of those operations cannot serve one at all.
//!
//! Every VPC, subnet and security group below was MINTED by Amazon EC2 itself through its own
//! `CreateVpc`/`CreateSubnet`/`CreateSecurityGroup` over the in-process callback, and the zones
//! one probe reports are read back through that service's own `DescribeAvailabilityZones` — so a
//! handler that answered without making the call fails here. The two services run on ONE shared
//! engine, exactly as the router mounts them.
//!
//! The probes differ along what the rule generalises over: WHICH operation is named (four of
//! them, none of which the runtime's SDK reached before), how the input selects what to report
//! (by a list of ids, by a list of filter structures nesting a list of values, by nothing at
//! all), which shape of answer comes back (a list of structures, a list of enums and scalars),
//! and whether the call is SERVED or REFUSED. All of them are made in ONE invocation, because
//! an invocation is the dearest thing this target does.

use serde_json::{json, Value};

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, zip_file, REGION, ROLE,
};
use crate::node_invoke_run::package;
use crate::vpc_attachment_interfaces::{emulator, network, Emulator, GROUP_DESCRIPTION};

/// How long one invocation of this handler is given, as the function's own `Timeout`: well past
/// what the run needs, because what is under test is the calls it makes.
const TIMEOUT: u64 = 60;

/// How long this suite waits for the function to report `Active`, and how often it looks again.
/// The transition is the CLOCK's and this suite makes it due rather than waiting for it, so the
/// deadline is only the guard against a host that never got there.
const ACTIVE_BUDGET: std::time::Duration = std::time::Duration::from_secs(60);
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_millis(25);

/// The second label of the CIDR blocks the seeded network is built from.
const CIDR_PREFIX: u8 = 42;

/// A well-formed VPC id, in the long (17 hexadecimal digit) form, that the account holds no VPC
/// for — what the refused probe names.
const UNKNOWN_VPC_ID: &str = "vpc-0ffffffffffffffff";

/// The error code Amazon EC2 refuses a read naming a VPC id it cannot resolve with.
const UNKNOWN_VPC_CODE: &str = "InvalidVpcID.NotFound";

/// The handler: for every probe the event carries it builds the command class of the operation
/// the probe names out of the runtime's own `@aws-sdk/client-ec2` and sends it, reporting what
/// the service answered or the error it threw.
///
/// The command class is looked up BY NAME on the package, so a probe naming an operation the
/// package exports no class for is reported as one the SDK does not bind at all — which is the
/// defect this suite covers, visible from inside the handler.
const HANDLER_SOURCE: &str = r#"
'use strict';

const ec2 = require('@aws-sdk/client-ec2');

exports.handler = async (event) => {
    const client = new ec2.EC2Client({ region: event.region });
    const answered = {};
    for (const probe of event.probes) {
        const Command = ec2[probe.operation + 'Command'];
        if (typeof Command !== 'function') {
            answered[probe.label] = { bound: false };
            continue;
        }
        try {
            const data = await client.send(new Command(probe.input));
            answered[probe.label] = { bound: true, served: true, data: data };
        } catch (error) {
            answered[probe.label] = {
                bound: true,
                served: false,
                name: error.name,
                message: error.message,
            };
        }
    }
    return answered;
};
"#;

/// Create the VPC-attached function the probes run in, and bring its activation forward: the
/// CLOCK owes that window, so nothing waits for it to pass.
async fn given_function(emulator: &Emulator, name: &str, subnet_id: &str, group_id: &str) {
    let created = create_function(
        &emulator.router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "nodejs22.x",
            "Handler": "index.handler",
            "Timeout": TIMEOUT,
            "Code": {"ZipFile": zip_file(&package(&[("index.js", HANDLER_SOURCE)]))},
            "VpcConfig": {
                "SubnetIds": [subnet_id],
                "SecurityGroupIds": [group_id],
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "expected HTTP 201 from CreateFunction, got {} ({})",
        created.status,
        created.json()
    );
    make_activation_due(&emulator.engine);
    let deadline = std::time::Instant::now() + ACTIVE_BUDGET;
    loop {
        let read = json_call(
            &emulator.router,
            "GET",
            &format!("/2015-03-31/functions/{name}/configuration"),
            &Value::Null,
        )
        .await;
        let reported = read.json();
        if reported["State"].as_str() == Some("Active") {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the function {name} never became Active, got {reported}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One probe: the label it is reported under, the operation it names and the input it carries.
fn probe(label: &str, operation: &str, input: Value) -> Value {
    json!({ "label": label, "operation": operation, "input": input })
}

/// What one probe answered, taken out of the handler's own report.
fn answered<'a>(report: &'a Value, label: &str) -> &'a Value {
    let one = &report[label];
    assert!(
        one.is_object(),
        "case {label}: expected the handler to report the probe, got {report}"
    );
    assert_eq!(
        one["bound"],
        json!(true),
        "case {label}: the SDK this runtime supplies must bind the operation, got {one}"
    );
    one
}

/// The data one SERVED probe read back, asserting the call was served at all.
fn served<'a>(report: &'a Value, label: &str) -> &'a Value {
    let one = answered(report, label);
    assert_eq!(
        one["served"],
        json!(true),
        "case {label}: expected Amazon EC2 to serve the call, got {one}"
    );
    &one["data"]
}

/// The string `member` holds in `document`, for an assertion that names the case.
fn text(document: &Value, member: &str, case: &str) -> String {
    document[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a {member} in {document}"))
        .to_string()
}

#[tokio::test]
async fn a_handlers_own_sdk_reads_every_ec2_operation_the_service_serves() {
    let emulator = emulator();
    let case = "a node handler describing its own network";
    let seeded = network(&emulator.ec2, case, CIDR_PREFIX, 1).await;
    let subnet_id = seeded
        .subnet_ids
        .first()
        .expect("the seeded network holds its subnet")
        .clone();

    // The zones EC2 itself reports for this Region, which is what the probe that carries NO
    // input at all must come back with.
    let zones = emulator
        .ec2
        .describe_availability_zones()
        .send()
        .await
        .expect("EC2 must report the Region's availability zones");
    let mut expected_zones: Vec<String> = zones
        .availability_zones()
        .iter()
        .filter_map(|zone| zone.zone_name().map(str::to_string))
        .collect();
    expected_zones.sort();
    assert!(
        !expected_zones.is_empty(),
        "case {case}: EC2 must report at least one availability zone to compare against"
    );

    let name = "network-reader";
    given_function(&emulator, name, &subnet_id, &seeded.group_id).await;

    let probes = vec![
        // The call the issue's handler makes first: its own VPC, named by id.
        probe(
            "vpc-by-id",
            "DescribeVpcs",
            json!({ "VpcIds": [seeded.vpc_id] }),
        ),
        // The same VPC selected by a FILTER instead — a list of structures each nesting a list
        // of values, which is the deepest input shape this wire lays out.
        probe(
            "vpc-by-filter",
            "DescribeVpcs",
            json!({ "Filters": [{ "Name": "vpc-id", "Values": [seeded.vpc_id] }] }),
        ),
        probe(
            "subnet-by-id",
            "DescribeSubnets",
            json!({ "SubnetIds": [subnet_id] }),
        ),
        // The handler's own security group, the other half of what it reports about itself.
        probe(
            "group-by-id",
            "DescribeSecurityGroups",
            json!({ "GroupIds": [seeded.group_id] }),
        ),
        // An operation whose input the handler leaves empty altogether.
        probe("zones", "DescribeAvailabilityZones", json!({})),
        // And a call the service REFUSES: the handler reads EC2's own error code for it.
        probe(
            "unknown-vpc",
            "DescribeVpcs",
            json!({ "VpcIds": [UNKNOWN_VPC_ID] }),
        ),
    ];

    let invoked = json_call(
        &emulator.router,
        "POST",
        &format!("/2015-03-31/functions/{name}/invocations"),
        &json!({ "region": REGION, "probes": probes }),
    )
    .await;
    assert_eq!(
        invoked.status,
        200,
        "case {case}: expected HTTP 200 from Invoke, got {} ({})",
        invoked.status,
        invoked.json()
    );
    assert_eq!(
        invoked.header("x-amz-function-error"),
        None,
        "case {case}: the handler must run to completion, got {}",
        invoked.json()
    );
    let report = invoked.json();

    for label in ["vpc-by-id", "vpc-by-filter"] {
        let data = served(&report, label);
        let vpcs = data["Vpcs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {label}: expected the VPCs in {data}"));
        let reported: Vec<String> = vpcs
            .iter()
            .filter_map(|vpc| vpc["VpcId"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            reported,
            vec![seeded.vpc_id.clone()],
            "case {label}: expected the handler's own VPC, got {data}"
        );
        assert_eq!(
            text(&vpcs[0], "CidrBlock", label),
            format!("10.{CIDR_PREFIX}.0.0/16"),
            "case {label}: expected the CIDR block EC2 minted the VPC with, got {data}"
        );
    }

    let data = served(&report, "subnet-by-id");
    let subnets = data["Subnets"]
        .as_array()
        .unwrap_or_else(|| panic!("case subnet-by-id: expected the subnets in {data}"));
    assert_eq!(
        subnets.len(),
        1,
        "case subnet-by-id: expected the one subnet named, got {data}"
    );
    assert_eq!(
        (
            text(&subnets[0], "SubnetId", "subnet-by-id"),
            text(&subnets[0], "VpcId", "subnet-by-id")
        ),
        (subnet_id.clone(), seeded.vpc_id.clone()),
        "case subnet-by-id: expected the seeded subnet and its VPC, got {data}"
    );

    let data = served(&report, "group-by-id");
    let groups = data["SecurityGroups"]
        .as_array()
        .unwrap_or_else(|| panic!("case group-by-id: expected the groups in {data}"));
    assert_eq!(
        groups.len(),
        1,
        "case group-by-id: expected the one group named, got {data}"
    );
    assert_eq!(
        (
            text(&groups[0], "GroupId", "group-by-id"),
            text(&groups[0], "VpcId", "group-by-id"),
            text(&groups[0], "Description", "group-by-id")
        ),
        (
            seeded.group_id.clone(),
            seeded.vpc_id.clone(),
            GROUP_DESCRIPTION.to_string()
        ),
        "case group-by-id: expected the group EC2 minted, got {data}"
    );

    let data = served(&report, "zones");
    let mut reported: Vec<String> = data["AvailabilityZones"]
        .as_array()
        .unwrap_or_else(|| panic!("case zones: expected the zones in {data}"))
        .iter()
        .filter_map(|zone| zone["ZoneName"].as_str().map(str::to_string))
        .collect();
    reported.sort();
    assert_eq!(
        reported, expected_zones,
        "case zones: expected the zones EC2 reports for this Region, got {data}"
    );

    let refused = answered(&report, "unknown-vpc");
    assert_eq!(
        refused["served"],
        json!(false),
        "case unknown-vpc: expected Amazon EC2 to refuse the call, got {refused}"
    );
    assert_eq!(
        refused["name"].as_str(),
        Some(UNKNOWN_VPC_CODE),
        "case unknown-vpc: expected the error code EC2 answered, got {refused}"
    );
    assert!(
        refused["message"]
            .as_str()
            .is_some_and(|message| message.contains(UNKNOWN_VPC_ID)),
        "case unknown-vpc: expected EC2's own sentence, naming the id, got {refused}"
    );
}
