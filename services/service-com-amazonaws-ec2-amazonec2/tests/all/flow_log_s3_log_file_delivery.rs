// SPDX-License-Identifier: CC0-1.0

//! The LOG FILE OBJECTS a flow log with an Amazon S3 destination delivers, read back the way a
//! client reads them: out of the destination bucket, through Amazon S3's own wire.
//!
//! RULE: an ACTIVE flow log whose `LogDestinationType` is `s3` publishes, for every aggregation
//! window the clock closes, ONE log file object under its destination — "When publishing to
//! Amazon S3, flow log records for all of the monitored network interfaces are published to a
//! single log file object that is stored in the specified bucket" (`CreateFlowLogs`) — keyed
//! `[<subfolder>/]AWSLogs/<account-id>/vpcflowlogs/<region>/<yyyy>/<mm>/<dd>/[<HH>/]` and named
//! `<account-id>_vpcflowlogs_<region>_<flow log id>_<YYYYMMDDTHHmmZ>_<unique>.log.gz` (Amazon
//! VPC User Guide, "Flow log files"), with the account, service, Region and calendar segments
//! written as partitions where the flow log asked for Hive-compatible prefixes and an hour
//! segment where it asked to be partitioned per hour. Each line of that file carries the fields
//! the flow log's own `LogFormat` names, in the order it names them, for the flows the
//! account's network carried on the interfaces the flow log's resource contains — `ACCEPT` for
//! a flow the security groups admitted and `REJECT` for one they did not — and the
//! `TrafficType` selects which of those the file holds.
//!
//! The rows differ along what the rule generalises over: the FIELD ORDER and the field SET of
//! the `LogFormat` (the documented default, and custom formats naming their fields in orders of
//! their own), the destination options (no subfolder, a subfolder, Hive-compatible prefixes,
//! per-hour partitions) and the `TrafficType` (`ALL`, `ACCEPT`, `REJECT`). No row is the
//! specification.
//!
//! The traffic is this emulator's own: two machines of the account are launched, one security
//! group admits one port of the server's interface and not the other, and a program inside the
//! client's guest opens a connection to each — which is what gives the window both an admitted
//! and a denied flow. Nothing waits a fixed time for what the clock owes: the guests' boots and
//! the delivered objects are each looked for AGAIN until they are there, under a deadline far
//! past this service's own spans.

use std::io::Read as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};
use super::wire::{Param, param};

/// The Region every call of this suite is signed for, and the Region the destination bucket is
/// created in.
const REGION: &str = "us-west-2";

/// The network the two machines sit in.
const VPC_CIDR: &str = "10.91.0.0/16";
const SUBNET_CIDR: &str = "10.91.1.0/24";

/// The destination bucket of every flow log here.
const BUCKET: &str = "vpc-flow-log-files";

/// The port the server's own security group admits from the client, and one it does not — which
/// is what makes one flow of the window an admitted one and the other a denied one.
const ADMITTED_PORT: u16 = 443;
const DENIED_PORT: u16 = 8080;

/// The `action` of a flow the groups admitted, and of one they did not (Amazon VPC User Guide,
/// "Flow log records" — the `action` field). Written out here rather than read from the crate so
/// this suite cannot drift from the implementation's own spelling.
const ACCEPT: &str = "ACCEPT";
const REJECT: &str = "REJECT";

/// The `log-status` of a record that reports traffic, and of the one a window with no traffic in
/// it is published as (same table, the `log-status` field).
const STATUS_OK: &str = "OK";
const STATUS_NODATA: &str = "NODATA";

/// What a record writes for a field it has no value for (same guide).
const NO_VALUE: &str = "-";

/// The key segment the delivery writes every log file under, and the service segment of that
/// layout (Amazon VPC User Guide, "Flow log files").
const DELIVERED_SEGMENT: &str = "AWSLogs";
const SERVICE_SEGMENT: &str = "vpcflowlogs";

/// What a delivered log file's name ends with.
const OBJECT_SUFFIX: &str = ".log.gz";

/// How long this suite waits for what the clock owes, and how often it looks again. Generous on
/// purpose: the deadline is only here so a failure is a failure rather than a hang.
fn deadline() -> Duration {
    TRANSITION_DELAY * 30
}

/// How long one look waits before the next.
fn look_again() -> Duration {
    TRANSITION_DELAY / 10
}

/// EC2 and Amazon S3 over ONE shared engine, exactly as the assembled router mounts them: a
/// flow log's destination bucket, and the objects in it, are resources of that service.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, String) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's own concern and is exercised elsewhere; these
    // cases are about these services' behaviour.
    router.set_request_authentication(false);
    router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64".to_string(),
            ..ImageSpec::default()
        })
    };
    (router, engine, image_id)
}

/// One successful EC2 call, as its body.
async fn ok_body(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One Amazon S3 request over the same router, path style — answering the status and the raw
/// bytes, because a delivered log file is a gzip stream rather than text.
async fn s3(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, Vec<u8>) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTEC2/20260101/{REGION}/s3/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=00"
    );
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization)
        .body(Bytes::copy_from_slice(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, response.into_body().to_vec())
}

/// The destination bucket, created through Amazon S3's own wire.
async fn given_bucket(router: &MultiServiceRouter) {
    let configuration = format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = s3(router, "PUT", &format!("/{BUCKET}"), configuration.as_bytes()).await;
    assert_eq!(
        status,
        200,
        "CreateBucket({BUCKET}) must succeed, got {status} with {}",
        String::from_utf8_lossy(&body)
    );
}

/// The keys the destination bucket holds right now, read through `ListObjectsV2`.
async fn listed_keys(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = s3(router, "GET", &format!("/{BUCKET}?list-type=2"), b"").await;
    let listing = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 200,
        "ListObjectsV2({BUCKET}) must answer 200, got {status} with {listing}"
    );
    let mut keys: Vec<String> = Vec::new();
    let mut rest = listing.as_str();
    while let Some((_, opened)) = rest.split_once("<Key>") {
        let Some((key, tail)) = opened.split_once("</Key>") else {
            break;
        };
        keys.push(key.to_string());
        rest = tail;
    }
    keys
}

/// The LINES of the log file object `key` holds: the object fetched through `GetObject` and
/// decompressed, which is what a reader of a bucket of flow logs does with one.
async fn object_lines(case: &str, router: &MultiServiceRouter, key: &str) -> Vec<String> {
    let (status, body) = s3(router, "GET", &format!("/{BUCKET}/{key}"), b"").await;
    assert_eq!(
        status,
        200,
        "case {case:?}: GetObject({key}) must answer 200, got {status} with {}",
        String::from_utf8_lossy(&body)
    );
    let mut decoded = String::new();
    ::flate2::read::GzDecoder::new(body.as_slice())
        .read_to_string(&mut decoded)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the object {key} must be a gzip stream: {error}")
        });
    decoded.lines().map(str::to_string).collect()
}

/// The VPC and subnet the machines sit in.
async fn given_network(case: &str, router: &MultiServiceRouter) -> (String, String) {
    let body = ok_body(case, router, "CreateVpc", &[param("CidrBlock", VPC_CIDR)]).await;
    let vpc_id = element(&body, "vpcId").unwrap_or_else(|| panic!("CreateVpc answered none: {body}"));
    let body = ok_body(
        case,
        router,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", SUBNET_CIDR),
            param("AvailabilityZone", "us-west-2a"),
        ],
    )
    .await;
    let subnet_id =
        element(&body, "subnetId").unwrap_or_else(|| panic!("CreateSubnet answered none: {body}"));
    (vpc_id, subnet_id)
}

/// One security group of `vpc_id`, named `name`.
async fn given_group(case: &str, router: &MultiServiceRouter, vpc_id: &str, name: &str) -> String {
    let body = ok_body(
        case,
        router,
        "CreateSecurityGroup",
        &[
            param("VpcId", vpc_id),
            param("GroupName", name),
            param("GroupDescription", "a group of the flow-log delivery suite"),
        ],
    )
    .await;
    element(&body, "groupId").unwrap_or_else(|| panic!("CreateSecurityGroup answered none: {body}"))
}

/// Admit TCP `port` on `group_id` from the whole VPC, which is what makes one of the two flows
/// an admitted one.
async fn admit(case: &str, router: &MultiServiceRouter, group_id: &str, port: u16) {
    ok_body(
        case,
        router,
        "AuthorizeSecurityGroupIngress",
        &[
            param("GroupId", group_id),
            param("IpPermissions.1.IpProtocol", "tcp"),
            param("IpPermissions.1.FromPort", &port.to_string()),
            param("IpPermissions.1.ToPort", &port.to_string()),
            param("IpPermissions.1.IpRanges.1.CidrIp", VPC_CIDR),
        ],
    )
    .await;
}

/// One instance launched in `subnet_id` under `group_id` — answered as its id, its private
/// address and the interface its traffic crosses.
async fn launch(
    case: &str,
    router: &MultiServiceRouter,
    image_id: &str,
    subnet_id: &str,
    group_id: &str,
) -> (String, String, String) {
    let body = ok_body(
        case,
        router,
        "RunInstances",
        &[
            param("ImageId", image_id),
            param("InstanceType", "t3.micro"),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param("SubnetId", subnet_id),
            param("SecurityGroupId.1", group_id),
        ],
    )
    .await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances answered no instance: {body}"));
    let private_ip = element(&body, "privateIpAddress")
        .unwrap_or_else(|| panic!("case {case:?}: the launch reports no address: {body}"));
    let interface_id = element(&body, "networkInterfaceId")
        .unwrap_or_else(|| panic!("case {case:?}: the launch reports no interface: {body}"));
    (instance_id, private_ip, interface_id)
}

/// Look at the instance through the API until its guest has BOOTED, so a program is run in a
/// machine that is really up.
async fn await_boot(
    case: &str,
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    instance_id: &str,
) {
    let give_up = Instant::now() + deadline();
    loop {
        ok_body(
            case,
            router,
            "DescribeInstances",
            &[param("InstanceId.1", instance_id)],
        )
        .await;
        let booted = engine
            .state::<Ec2State>()
            .lock()
            .instances
            .get(instance_id)
            .is_some_and(|instance| !instance.boots.is_empty());
        if booted {
            return;
        }
        assert!(
            Instant::now() < give_up,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(look_again()).await;
    }
}

/// Open a connection from inside the client's guest to `port` at `address`, with the program
/// every documented "is that port open" line is written with.
fn connect_from_guest(
    engine: &Arc<engine::InMemoryEngine>,
    instance_id: &str,
    address: &str,
    port: u16,
) {
    let script = vec![format!("nc -z {address} {port}")];
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    assert!(
        guard.run_in_instance_guest(instance_id, &script).is_some(),
        "the running guest of {instance_id} must perform the probe of port {port}"
    );
}

/// One row: the flow log it creates, and what its objects must carry.
struct Row {
    case: &'static str,
    /// "The fields to include in the flow log record" (`CreateFlowLogsRequest$LogFormat`), or
    /// `None` for a create that omits it and so takes the documented default.
    log_format: Option<&'static str>,
    /// The subfolder of the destination ARN, empty for the bucket alone.
    subfolder: &'static str,
    /// "Indicates whether to use Hive-compatible prefixes"
    /// (`DestinationOptionsRequest$HiveCompatiblePartitions`) and "whether to partition the flow
    /// log per hour" (`$PerHourPartition`), or `None` for a create carrying no options at all.
    options: Option<(bool, bool)>,
    /// "The type of traffic to monitor" (`CreateFlowLogsRequest$TrafficType`).
    traffic_type: &'static str,
    /// The actions the file's records must include, and the ones they must not.
    includes: &'static [&'static str],
    excludes: &'static [&'static str],
}

/// The default format a create carrying no `LogFormat` takes, spelled out here rather than read
/// from the crate so the row asserts the documented layout rather than the one in force
/// (Amazon VPC User Guide, "Flow log records" — the default format's field list).
const DEFAULT_FORMAT: &str = "${version} ${account-id} ${interface-id} ${srcaddr} ${dstaddr} \
                              ${srcport} ${dstport} ${protocol} ${packets} ${bytes} ${start} \
                              ${end} ${action} ${log-status}";

/// The rows the rule is asserted over.
const ROWS: &[Row] = &[
    Row {
        case: "the documented default format, the bucket alone",
        log_format: None,
        subfolder: "",
        options: None,
        traffic_type: "ALL",
        includes: &[ACCEPT, REJECT],
        excludes: &[],
    },
    Row {
        case: "a custom format whose fields are in an order of its own, under a subfolder",
        log_format: Some(
            "${action} ${dstport} ${srcaddr} ${dstaddr} ${interface-id} ${vpc-id} ${subnet-id} \
             ${start} ${end} ${log-status}",
        ),
        subfolder: "vpc",
        options: Some((false, false)),
        traffic_type: "ALL",
        includes: &[ACCEPT, REJECT],
        excludes: &[],
    },
    Row {
        case: "a custom format of other fields again, Hive-compatible and partitioned per hour",
        log_format: Some(
            "${region} ${az-id} ${flow-direction} ${type} ${packets} ${bytes} ${protocol} \
             ${srcport} ${dstport} ${action} ${interface-id} ${instance-id} ${log-status} \
             ${version}",
        ),
        subfolder: "edge/logs",
        options: Some((true, true)),
        traffic_type: "ALL",
        includes: &[ACCEPT, REJECT],
        excludes: &[],
    },
    Row {
        case: "a flow log capturing the rejected traffic only",
        log_format: Some("${interface-id} ${dstport} ${action} ${log-status} ${start} ${end}"),
        subfolder: "rejected",
        options: Some((false, false)),
        traffic_type: "REJECT",
        includes: &[REJECT],
        excludes: &[ACCEPT],
    },
    Row {
        case: "a flow log capturing the accepted traffic only",
        log_format: Some("${interface-id} ${dstport} ${action} ${log-status} ${start} ${end}"),
        subfolder: "accepted",
        options: Some((true, false)),
        traffic_type: "ACCEPT",
        includes: &[ACCEPT],
        excludes: &[REJECT],
    },
];

/// The `LogDestination` ARN of one row.
fn destination_arn(row: &Row) -> String {
    if row.subfolder.is_empty() {
        format!("arn:aws:s3:::{BUCKET}")
    } else {
        format!("arn:aws:s3:::{BUCKET}/{subfolder}/", subfolder = row.subfolder)
    }
}

/// The members one row's `CreateFlowLogs` carries.
fn create_params(row: &Row, vpc_id: &str) -> Vec<Param> {
    let mut params = vec![
        param("ResourceType", "VPC"),
        param("ResourceId.1", vpc_id),
        param("TrafficType", row.traffic_type),
        param("LogDestinationType", "s3"),
        param("LogDestination", &destination_arn(row)),
        // "Valid Values: 60 | 600" (`FlowLog$MaxAggregationInterval`), at the shorter of the
        // two, which is what a client watching its own flow logs asks for.
        param("MaxAggregationInterval", "60"),
    ];
    if let Some(log_format) = row.log_format {
        params.push(param("LogFormat", log_format));
    }
    if let Some((hive_compatible, per_hour)) = row.options {
        params.push(param("DestinationOptions.FileFormat", "plain-text"));
        params.push(param(
            "DestinationOptions.HiveCompatiblePartitions",
            &hive_compatible.to_string(),
        ));
        params.push(param(
            "DestinationOptions.PerHourPartition",
            &per_hour.to_string(),
        ));
    }
    params
}

/// The prefix one row's objects land under, built from the layout the guide documents rather
/// than from the implementation.
fn expected_prefix(row: &Row, account: &str) -> String {
    let subfolder = if row.subfolder.is_empty() {
        String::new()
    } else {
        format!("{subfolder}/", subfolder = row.subfolder)
    };
    let (hive_compatible, _) = row.options.unwrap_or((false, false));
    if hive_compatible {
        format!(
            "{subfolder}{DELIVERED_SEGMENT}/aws-account-id={account}/\
             aws-service={SERVICE_SEGMENT}/aws-region={REGION}/year="
        )
    } else {
        format!("{subfolder}{DELIVERED_SEGMENT}/{account}/{SERVICE_SEGMENT}/{REGION}/")
    }
}

/// The fields `log_format` names, in the order it names them.
fn format_fields(log_format: &str) -> Vec<&str> {
    let mut fields: Vec<&str> = Vec::new();
    let mut rest = log_format;
    while let Some((_, opened)) = rest.split_once("${") {
        let Some((field, tail)) = opened.split_once('}') else {
            break;
        };
        fields.push(field);
        rest = tail;
    }
    fields
}

/// Whether `value` is a value the field `field` can carry — the shape that field's own
/// documentation gives it (Amazon VPC User Guide, "Flow log records"), so a line whose fields
/// are in the configured ORDER is the only line that satisfies every position of the format.
///
/// A field a record has no value for writes [`NO_VALUE`], which every position admits.
fn field_value_fits(field: &str, value: &str, facts: &Facts) -> bool {
    if value == NO_VALUE {
        return true;
    }
    match field {
        "version" => value.parse::<u32>().is_ok_and(|version| (2..=7).contains(&version)),
        "account-id" => value == facts.account,
        "interface-id" => value.starts_with("eni-"),
        "vpc-id" => value == facts.vpc_id,
        "subnet-id" => value == facts.subnet_id,
        "instance-id" => value.starts_with("i-"),
        "region" => value == REGION,
        "az-id" => !value.is_empty(),
        "srcaddr" | "dstaddr" | "pkt-srcaddr" | "pkt-dstaddr" => {
            value.parse::<std::net::IpAddr>().is_ok()
        }
        "srcport" | "dstport" => value.parse::<u16>().is_ok(),
        // The protocol of a connection this emulator carried is TCP, whose IANA protocol
        // number is 6.
        "protocol" => value == "6",
        "packets" | "bytes" => value.parse::<u64>().is_ok_and(|counted| counted > 0),
        // The window the record reports is inside the run, which is well past the instant this
        // suite was written.
        "start" | "end" => value.parse::<i64>().is_ok_and(|at| at > 1_790_000_000),
        "action" => value == ACCEPT || value == REJECT,
        "log-status" => value == STATUS_OK || value == STATUS_NODATA,
        "type" => value == "IPv4" || value == "IPv6",
        "flow-direction" => value == "ingress" || value == "egress",
        other => panic!("the suite states no shape for the field {other:?}"),
    }
}

/// The facts of this run a record's own fields are checked against.
struct Facts {
    account: String,
    vpc_id: String,
    subnet_id: String,
}

/// The objects of the flow log `flow_log_id`, looked for AGAIN until the bucket holds at least
/// one: the keys, as the bucket reports them.
async fn await_objects(case: &str, router: &MultiServiceRouter, flow_log_id: &str) -> Vec<String> {
    let give_up = Instant::now() + deadline();
    loop {
        let keys: Vec<String> = listed_keys(router)
            .await
            .into_iter()
            .filter(|key| key.contains(flow_log_id))
            .collect();
        if !keys.is_empty() {
            return keys;
        }
        assert!(
            Instant::now() < give_up,
            "case {case:?}: the flow log {flow_log_id} delivered no object to {BUCKET}"
        );
        tokio::time::sleep(look_again()).await;
    }
}

/// Every record line the flow log `flow_log_id` has delivered so far, looked for AGAIN until
/// the actions `includes` names are all there — the records of a window are published when that
/// window closes, and two flows of one window are two lines of one file.
async fn await_records(
    case: &str,
    router: &MultiServiceRouter,
    flow_log_id: &str,
    includes: &[&str],
) -> Vec<String> {
    let give_up = Instant::now() + deadline();
    loop {
        let mut lines: Vec<String> = Vec::new();
        for key in await_objects(case, router, flow_log_id).await {
            lines.extend(object_lines(case, router, &key).await);
        }
        let carried: Vec<&str> = includes
            .iter()
            .copied()
            .filter(|action| {
                lines
                    .iter()
                    .any(|line| line.split(' ').any(|field| field == *action))
            })
            .collect();
        if carried.len() == includes.len() {
            return lines;
        }
        assert!(
            Instant::now() < give_up,
            "case {case:?}: expected records carrying {includes:?} from {flow_log_id}, got \
             {lines:?}"
        );
        tokio::time::sleep(look_again()).await;
    }
}

/// The rule, over every row.
#[tokio::test]
async fn an_s3_flow_log_delivers_its_records_as_log_file_objects() {
    let case = "an S3 flow log of a VPC carrying an admitted and a denied flow";
    let (router, engine, image_id) = emulator();
    given_bucket(&router).await;
    let (vpc_id, subnet_id) = given_network(case, &router).await;
    let client_group = given_group(case, &router, &vpc_id, "flow-log-client").await;
    let server_group = given_group(case, &router, &vpc_id, "flow-log-server").await;
    // ONE of the two ports is admitted on the server's interface, so the window carries a flow
    // the groups permitted and one they did not.
    admit(case, &router, &server_group, ADMITTED_PORT).await;

    let (server_id, server_address, server_interface) =
        launch(case, &router, &image_id, &subnet_id, &server_group).await;
    let (client_id, _client_address, client_interface) =
        launch(case, &router, &image_id, &subnet_id, &client_group).await;
    await_boot(case, &router, &engine, &server_id).await;
    await_boot(case, &router, &engine, &client_id).await;

    // The flow logs are created BEFORE the traffic: a flow log captures from the moment it
    // exists, which is what a client reading its own records relies on.
    let mut minted: Vec<(&Row, String)> = Vec::new();
    for row in ROWS {
        let body = ok_body(
            row.case,
            &router,
            "CreateFlowLogs",
            &create_params(row, &vpc_id),
        )
        .await;
        let flow_log_id = element(&body, "item").unwrap_or_else(|| {
            panic!("case {case:?}: CreateFlowLogs must mint a flow log: {body}", case = row.case)
        });
        minted.push((row, flow_log_id));
    }

    // The traffic: one connection the server's groups admit, and one they do not.
    for port in [ADMITTED_PORT, DENIED_PORT] {
        connect_from_guest(&engine, &client_id, &server_address, port);
    }

    let facts = Facts {
        account: engine::emulator_account_id().to_string(),
        vpc_id: vpc_id.clone(),
        subnet_id: subnet_id.clone(),
    };
    for (row, flow_log_id) in &minted {
        let case = row.case;
        let keys = await_objects(case, &router, flow_log_id).await;
        let prefix = expected_prefix(row, &facts.account);
        for key in &keys {
            assert!(
                key.starts_with(&prefix),
                "case {case:?}: expected the object {key:?} under {prefix:?}"
            );
            let name = key.rsplit('/').next().unwrap_or_default();
            assert!(
                name.starts_with(&format!(
                    "{account}_{SERVICE_SEGMENT}_{REGION}_{flow_log_id}_",
                    account = facts.account
                )) && name.ends_with(OBJECT_SUFFIX),
                "case {case:?}: expected the documented file name, got {name:?}"
            );
        }

        let lines = await_records(case, &router, flow_log_id, row.includes).await;
        let log_format = row.log_format.unwrap_or(DEFAULT_FORMAT);
        let fields = format_fields(log_format);
        for line in &lines {
            let values: Vec<&str> = line.split(' ').collect();
            assert_eq!(
                values.len(),
                fields.len(),
                "case {case:?}: expected {} fields of {log_format:?}, got {line:?}",
                fields.len()
            );
            for (field, value) in fields.iter().zip(&values) {
                assert!(
                    field_value_fits(field, value, &facts),
                    "case {case:?}: expected a {field} at its place in {log_format:?}, got \
                     {value:?} in {line:?}"
                );
            }
        }
        // The actions the row's `TrafficType` selects, and the ones it excludes: an action is
        // read at the POSITION the format names it, so a file whose fields were in another
        // order would not carry it there.
        let at = fields
            .iter()
            .position(|field| *field == "action")
            .unwrap_or_else(|| panic!("case {case:?}: the row's format names an action field"));
        let actions: Vec<&str> = lines
            .iter()
            .filter_map(|line| line.split(' ').nth(at))
            .collect();
        for action in row.includes {
            assert!(
                actions.contains(action),
                "case {case:?}: expected a {action} record, got {actions:?}"
            );
        }
        for action in row.excludes {
            assert!(
                !actions.contains(action),
                "case {case:?}: expected no {action} record, got {actions:?}"
            );
        }
        // The interfaces the records name are the ones the flow log's own resource contains:
        // both machines' interfaces are in that VPC, and the denied flow is observed on the
        // server's own interface.
        let interfaces: Vec<&str> = lines
            .iter()
            .flat_map(|line| line.split(' '))
            .filter(|field| field.starts_with("eni-"))
            .collect();
        for interface in [&server_interface, &client_interface] {
            assert!(
                interfaces.contains(&interface.as_str()) || row.excludes.contains(&ACCEPT),
                "case {case:?}: expected records of {interface}, got {interfaces:?}"
            );
        }
    }
}

/// RULE: the objects are delivered into a bucket carrying its OWNER's own policy — the policy
/// that grants the log delivery service the write, which is what a client puts on a destination
/// bucket before it turns a flow log on. A document granting that principal and nobody else
/// does not stop the delivery.
#[tokio::test]
async fn the_objects_land_in_a_bucket_carrying_the_delivery_grant_policy() {
    let case = "a destination bucket granting the log delivery service";
    let (router, engine, image_id) = emulator();
    given_bucket(&router).await;
    // The grant a client writes on a destination bucket: the object write under the delivered
    // path and the bucket-ACL read, to the log delivery service principal alone.
    let account = engine::emulator_account_id();
    let policy = format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[\
         {{\"Sid\":\"AWSLogDeliveryWrite\",\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"delivery.logs.amazonaws.com\"}},\
         \"Action\":\"s3:PutObject\",\
         \"Resource\":\"arn:aws:s3:::{BUCKET}/{DELIVERED_SEGMENT}/{account}/*\"}},\
         {{\"Sid\":\"AWSLogDeliveryAclCheck\",\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"delivery.logs.amazonaws.com\"}},\
         \"Action\":\"s3:GetBucketAcl\",\"Resource\":\"arn:aws:s3:::{BUCKET}\"}}]}}"
    );
    let (status, body) = s3(
        &router,
        "PUT",
        &format!("/{BUCKET}?policy"),
        policy.as_bytes(),
    )
    .await;
    assert_eq!(
        status,
        204,
        "case {case:?}: PutBucketPolicy must succeed, got {status} with {}",
        String::from_utf8_lossy(&body)
    );

    let (vpc_id, subnet_id) = given_network(case, &router).await;
    let group = given_group(case, &router, &vpc_id, "granted-bucket").await;
    let (instance_id, _, _) = launch(case, &router, &image_id, &subnet_id, &group).await;
    await_boot(case, &router, &engine, &instance_id).await;
    let body = ok_body(
        case,
        &router,
        "CreateFlowLogs",
        &[
            param("ResourceType", "VPC"),
            param("ResourceId.1", &vpc_id),
            param("TrafficType", "ALL"),
            param("LogDestinationType", "s3"),
            param("LogDestination", &format!("arn:aws:s3:::{BUCKET}")),
            param("MaxAggregationInterval", "60"),
        ],
    )
    .await;
    let flow_log_id = element(&body, "item")
        .unwrap_or_else(|| panic!("case {case:?}: CreateFlowLogs must mint a flow log: {body}"));

    // The windows close whether or not the interface carried traffic, so the objects are owed
    // on the clock alone here ([`FLOW_LOG_STATUS_NODATA`] is what such a window reports).
    let keys = await_objects(case, &router, &flow_log_id).await;
    assert!(
        !keys.is_empty(),
        "case {case:?}: expected the delivered objects, got {keys:?}"
    );
}

/// RULE: the traffic a machine's OWN program drives when it comes up is captured too — a flow
/// log created before a launch reports the connections that launch's user-data program opens,
/// which is how a client that turns logging on and then starts a workload sees the workload's
/// own traffic.
#[tokio::test]
async fn the_traffic_a_launchs_own_program_drives_is_captured() {
    let case = "a user-data program opening one admitted and one denied connection";
    let (router, engine, image_id) = emulator();
    given_bucket(&router).await;
    let (vpc_id, subnet_id) = given_network(case, &router).await;
    let client_group = given_group(case, &router, &vpc_id, "user-data-client").await;
    let server_group = given_group(case, &router, &vpc_id, "user-data-server").await;
    admit(case, &router, &server_group, ADMITTED_PORT).await;

    let log_format =
        "${interface-id} ${dstport} ${action} ${flow-direction} ${dstaddr} ${log-status}";
    let body = ok_body(
        case,
        &router,
        "CreateFlowLogs",
        &[
            param("ResourceType", "VPC"),
            param("ResourceId.1", &vpc_id),
            param("TrafficType", "ALL"),
            param("LogDestinationType", "s3"),
            param("LogDestination", &format!("arn:aws:s3:::{BUCKET}")),
            param("LogFormat", log_format),
            param("MaxAggregationInterval", "60"),
        ],
    )
    .await;
    let flow_log_id = element(&body, "item")
        .unwrap_or_else(|| panic!("case {case:?}: CreateFlowLogs must mint a flow log: {body}"));

    // The server at an address of the subnet the launch itself asks for, so the client's own
    // program can be written with that machine's name before either machine is up.
    const SERVER_ADDRESS: &str = "10.91.1.50";
    let server = ok_body(
        case,
        &router,
        "RunInstances",
        &[
            param("ImageId", &image_id),
            param("InstanceType", "t3.micro"),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param("SubnetId", &subnet_id),
            param("SecurityGroupId.1", &server_group),
            param("PrivateIpAddress", SERVER_ADDRESS),
        ],
    )
    .await;
    let server_interface = element(&server, "networkInterfaceId")
        .unwrap_or_else(|| panic!("case {case:?}: the launch reports no interface: {server}"));
    // The client's own program names the server by the private DNS NAME the account's resolver
    // answers for it, which is how a program of a VPC addresses the machine next to it — and
    // what a record then reports is that machine's ADDRESS.
    let server_name = element(&server, "privateDnsName").unwrap_or_else(|| {
        panic!("case {case:?}: the launch reports no private DNS name: {server}")
    });
    let program = format!(
        "#!/bin/bash\nnc -z {server_name} {ADMITTED_PORT}\nnc -z {server_name} {DENIED_PORT}\n",
        server_name = server_name,
    );
    let client = ok_body(
        case,
        &router,
        "RunInstances",
        &[
            param("ImageId", &image_id),
            param("InstanceType", "t3.micro"),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param("SubnetId", &subnet_id),
            param("SecurityGroupId.1", &client_group),
            param(
                "UserData",
                &::base64::Engine::encode(
                    &::base64::engine::general_purpose::STANDARD,
                    program.as_bytes(),
                ),
            ),
        ],
    )
    .await;
    let client_id = element(&client, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances answered no instance: {client}"));
    // The guest comes up on the clock, and its own program runs when it does.
    await_boot(case, &router, &engine, &client_id).await;

    let lines = await_records(case, &router, &flow_log_id, &[ACCEPT, REJECT]).await;
    assert!(
        lines.iter().any(|line| {
            let values: Vec<&str> = line.split(' ').collect();
            values.first() == Some(&server_interface.as_str())
                && values.get(1) == Some(&DENIED_PORT.to_string().as_str())
                && values.get(2) == Some(&REJECT)
                && values.get(4) == Some(&SERVER_ADDRESS)
        }),
        "case {case:?}: expected the denied connection of the launch's own program on \
         {server_interface}, got {lines:?}"
    );
    // Whatever the program typed, a record's addresses are addresses: the flow names the
    // server's own address and not the DNS name it was reached by.
    assert!(
        lines
            .iter()
            .all(|line| !line.split(' ').any(|field| field == server_name)),
        "case {case:?}: expected no record to carry the DNS name {server_name}, got {lines:?}"
    );
}

/// RULE: a connection a program inside one guest opens is OBSERVED on the interfaces its
/// packets crossed — the client's own, as a flow leaving it, and the server's, as one arriving
/// there — which is what every flow log over those resources reports.
///
/// Asserted against the capture itself, because it is the fact the records are written from:
/// the file a flow log delivers is checked end to end by the suites above.
#[tokio::test]
async fn a_guests_connection_is_observed_on_both_interfaces() {
    let case = "one admitted and one denied connection";
    let (router, engine, image_id) = emulator();
    let (vpc_id, subnet_id) = given_network(case, &router).await;
    let client_group = given_group(case, &router, &vpc_id, "observed-client").await;
    let server_group = given_group(case, &router, &vpc_id, "observed-server").await;
    admit(case, &router, &server_group, ADMITTED_PORT).await;
    let (server_id, server_address, server_interface) =
        launch(case, &router, &image_id, &subnet_id, &server_group).await;
    let (client_id, _, client_interface) =
        launch(case, &router, &image_id, &subnet_id, &client_group).await;
    await_boot(case, &router, &engine, &server_id).await;
    await_boot(case, &router, &engine, &client_id).await;

    let opened = std::time::SystemTime::now();
    for port in [ADMITTED_PORT, DENIED_PORT] {
        connect_from_guest(&engine, &client_id, &server_address, port);
    }

    // (the interface, the direction of the flows it must have observed, the actions of them)
    let expected: [(&str, &str, Vec<&str>); 2] = [
        (&client_interface, "egress", vec![ACCEPT, ACCEPT]),
        (&server_interface, "ingress", vec![ACCEPT, REJECT]),
    ];
    let store = engine.state::<Ec2State>();
    let guard = store.lock();
    for (interface, direction, actions) in expected {
        let observed = guard.observed_interface_flows(
            interface,
            opened,
            opened + Duration::from_secs(600),
        );
        let reported: Vec<(&str, &str)> = observed
            .iter()
            .map(|flow| (flow.action.as_str(), flow.direction.as_str()))
            .collect();
        let expected: Vec<(&str, &str)> = actions
            .iter()
            .map(|action| (*action, direction))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {interface} to observe {expected:?}, got {reported:?}"
        );
    }
}

/// RULE: a flow log capturing the REJECTED traffic reports the denied flow on the interface the
/// groups denied it at, with the port that flow was denied on — so a client can tell WHICH
/// interface and WHICH port a refusal happened on rather than only that one did.
#[tokio::test]
async fn the_denied_flow_is_reported_on_the_interface_its_groups_denied_it_at() {
    let case = "the denied flow of the window";
    let (router, engine, image_id) = emulator();
    given_bucket(&router).await;
    let (vpc_id, subnet_id) = given_network(case, &router).await;
    let client_group = given_group(case, &router, &vpc_id, "denied-client").await;
    let server_group = given_group(case, &router, &vpc_id, "denied-server").await;
    admit(case, &router, &server_group, ADMITTED_PORT).await;
    let (server_id, server_address, server_interface) =
        launch(case, &router, &image_id, &subnet_id, &server_group).await;
    let (client_id, _, _) = launch(case, &router, &image_id, &subnet_id, &client_group).await;
    await_boot(case, &router, &engine, &server_id).await;
    await_boot(case, &router, &engine, &client_id).await;

    let log_format = "${interface-id} ${dstport} ${action} ${flow-direction} ${log-status}";
    let body = ok_body(
        case,
        &router,
        "CreateFlowLogs",
        &[
            param("ResourceType", "VPC"),
            param("ResourceId.1", &vpc_id),
            param("TrafficType", "ALL"),
            param("LogDestinationType", "s3"),
            param("LogDestination", &format!("arn:aws:s3:::{BUCKET}")),
            param("LogFormat", log_format),
            param("MaxAggregationInterval", "60"),
        ],
    )
    .await;
    let flow_log_id = element(&body, "item")
        .unwrap_or_else(|| panic!("case {case:?}: CreateFlowLogs must mint a flow log: {body}"));

    connect_from_guest(&engine, &client_id, &server_address, DENIED_PORT);

    let lines = await_records(case, &router, &flow_log_id, &[REJECT]).await;
    let denied: Vec<&String> = lines
        .iter()
        .filter(|line| line.split(' ').nth(2) == Some(REJECT))
        .collect();
    assert!(
        denied.iter().any(|line| {
            let values: Vec<&str> = line.split(' ').collect();
            values.first() == Some(&server_interface.as_str())
                && values.get(1) == Some(&DENIED_PORT.to_string().as_str())
                && values.get(3) == Some(&"ingress")
        }),
        "case {case:?}: expected the denied flow on {server_interface} at port {DENIED_PORT} \
         arriving there, got {lines:?}"
    );
    // ... and the admitted side of the same attempt: the client's own interface let the packets
    // out, which is an accepted flow leaving it.
    assert!(
        lines.iter().any(|line| {
            let values: Vec<&str> = line.split(' ').collect();
            values.get(2) == Some(&ACCEPT) && values.get(3) == Some(&"egress")
        }),
        "case {case:?}: expected the same attempt accepted on the way out, got {lines:?}"
    );
}
