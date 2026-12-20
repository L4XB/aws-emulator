// SPDX-License-Identifier: CC0-1.0

//! The page tail every BOUNDARY-paged reader of Compute Optimizer shares, driven over the
//! wire of the assembled emulator.
//!
//! RULE: a reader of this service that pages its selection by a BOUNDARY identifier — the
//! resource ARN of a recommendation, the name of an Auto Scaling group, the stored key of a
//! preference record — starts its page at the item the request's `nextToken` names, reports at
//! most the places `maxResults` asks for from there, and hands out a `nextToken` exactly when
//! the selected sequence continues past the page, naming the item the page stopped before; a
//! value NO WALK of this service minted, one another reader minted among them, names no boundary
//! of that result set, so the read is refused with `InvalidParameterValueException` rather than
//! answered with a page of a different result set.
//!
//! That rule lives in ONE place (`crate::state::boundary_page`, and `boundary_page_tail` for a
//! reader whose page reports only some of the items it reaches), so what this suite pins is
//! that every reader that used to spell the tail out for itself answers by it.
//!
//! Only a cross-service suite can drive all of them at once: five of the eight readers below
//! report an analysis computed over ANOTHER service's resources — the Amazon EBS volumes
//! Amazon EC2 holds and the `AWS/EBS` utilization published for them, the functions AWS Lambda
//! holds, the Amazon ECS services ECS holds with the `AWS/ECS` utilization published for them,
//! the licensed Amazon EC2 instances a CloudWatch Application Insights application watches
//! — so every service is mounted on ONE engine, exactly as `core/router/src/lib.rs` mounts
//! them, and each resource is created in the service that OWNS it before Compute Optimizer is
//! asked about it.
//!
//! The rows span what the rule generalises over: the eight readers, each walked at the page
//! sizes that split its sequence differently (one item at a time, two at a time, and the whole
//! sequence in one page), and the token forms a reader cannot resume (another reader's token,
//! and values no walk of this service minted).

use std::sync::Arc;

use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_applicationinsights_ec2windowsbarleyservice::state as application_insights;
use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state as compute_optimizer;
use service_com_amazonaws_ec2_amazonec2 as ec2;

/// The Region every request below is signed for: the SigV4 credential scope is what routes a
/// request and names the regional endpoint it addressed.
const REGION: &str = "us-east-1";

/// The one account this emulator presents, and so the account that owns every resource here.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The sentence this service answers a `nextToken` it cannot resume with, spelled out here
/// rather than imported from the implementation so a wrong wording cannot make this suite
/// pass.
const INVALID_NEXT_TOKEN_MESSAGE: &str = "The value supplied for parameter nextToken is not valid.";

/// The cluster the analysed Amazon ECS services run in.
const CLUSTER: &str = "page-tail";

/// The VPC and subnet an `awsvpc` ECS service is placed in: Amazon ECS resolves a placement
/// against Amazon VPC's own records before it creates the service.
const VPC: &str = "vpc-0123456789abcdef0";
const SUBNET: &str = "subnet-0123456789abcdef0";

/// The Availability Zone the analysed volumes are in, and so the Region they are reported at.
const VOLUME_ZONE: &str = "us-east-1a";

/// The `PlatformDetails`/`UsageOperation` billing pair of the AMI the licensed instances below
/// were launched from, from Amazon's own billing-code table ("Understand AMI billing
/// information"): the hour that includes a SQL Server Enterprise license, which is what the
/// license analysis reads the license in force off.
const SQL_SERVER_ENTERPRISE_BILLING: (&str, &str) =
    ("Windows with SQL Server Enterprise", "RunInstances:0102");

/// The `Tier` the Application Insights components below are configured with: the plain SQL Server
/// workload, which is the metric source's own statement that those instances run that licensed
/// product.
const SQL_SERVER_TIER: &str = "SQL_SERVER";

/// The resource group of the application that watches both licensed instances below.
const LICENSE_RESOURCE_GROUP: &str = "page-tail-sql";

/// The values a `LambdaFunctionRecommendationFilter` of name `Finding` takes
/// (`smithy_query(query="shape",shape="LambdaFunctionRecommendationFinding")`): a function the
/// analysis holds no observation for is found `Unavailable`, which that reader reports only
/// when a request asks for that finding by name.
const LAMBDA_FINDING_UNAVAILABLE: &str = "Unavailable";

/// One boundary-paged reader of Compute Optimizer: how to call it, where its page is reported,
/// and what identifies an item of that page — the boundary the walk resumes by.
struct Reader {
    /// The operation name, as `X-Amz-Target` carries it.
    operation: &'static str,
    /// The request members other than `maxResults` and `nextToken`.
    request: Value,
    /// The output member the page is reported in.
    items: &'static str,
    /// The path to the member of an item that identifies it.
    identity: &'static [&'static str],
}

/// Every reader of this service whose page resumes at a BOUNDARY identifier: the seven that
/// report one recommendation per analysed resource, and the preference reader, whose boundary
/// is a stored record's key instead of a resource ARN.
fn readers() -> Vec<Reader> {
    vec![
        Reader {
            operation: "GetEC2InstanceRecommendations",
            request: json!({}),
            items: "instanceRecommendations",
            identity: &["instanceArn"],
        },
        Reader {
            operation: "GetAutoScalingGroupRecommendations",
            request: json!({}),
            items: "autoScalingGroupRecommendations",
            identity: &["autoScalingGroupArn"],
        },
        Reader {
            operation: "GetEBSVolumeRecommendations",
            request: json!({}),
            items: "volumeRecommendations",
            identity: &["volumeArn"],
        },
        Reader {
            operation: "GetLambdaFunctionRecommendations",
            // The analysis holds no invocation of these functions, so each is found
            // `Unavailable` and is reported only to a request that asks for that finding.
            request: json!({
                "filters": [{"name": "Finding", "values": [LAMBDA_FINDING_UNAVAILABLE]}]
            }),
            items: "lambdaFunctionRecommendations",
            identity: &["functionArn"],
        },
        Reader {
            operation: "GetECSServiceRecommendations",
            request: json!({}),
            items: "ecsServiceRecommendations",
            identity: &["serviceArn"],
        },
        Reader {
            operation: "GetRecommendationPreferences",
            request: json!({"resourceType": "Ec2Instance"}),
            items: "recommendationPreferencesDetails",
            identity: &["scope", "value"],
        },
        Reader {
            operation: "GetRDSDatabaseRecommendations",
            request: json!({}),
            items: "rdsDBRecommendations",
            identity: &["resourceArn"],
        },
        Reader {
            operation: "GetLicenseRecommendations",
            request: json!({}),
            items: "licenseRecommendations",
            identity: &["resourceArn"],
        },
    ]
}

/// Whatever page size walks a boundary-paged reader's sequence, the walk reports that reader's
/// unpaged sequence exactly once, each page holds the items that follow the point the previous
/// one stopped at, and a `nextToken` comes with a page exactly while items remain.
#[tokio::test]
async fn every_boundary_paged_reader_walks_its_sequence_by_the_one_page_tail() {
    let (router, _engine) = analysed_emulator().await;

    for reader in readers() {
        let whole = page_of(&read(&router, &reader, "the unpaged read", None, None).await, &reader);
        let count = whole.len();
        assert!(
            count >= 2,
            "case {:?}: this fixture must hold at least two items for a page boundary to be \
             observable, got {whole:?}",
            reader.operation
        );

        for page_size in [1, 2, count] {
            let case = format!("{} / maxResults={page_size}", reader.operation);
            let mut walked: Vec<String> = Vec::new();
            let mut pages: Vec<Vec<String>> = Vec::new();
            let mut token: Option<String> = None;
            loop {
                let body = read(&router, &reader, &case, Some(page_size), token.as_deref()).await;
                let page = page_of(&body, &reader);
                let expected: Vec<String> = whole
                    .iter()
                    .skip(walked.len())
                    .take(page_size)
                    .cloned()
                    .collect();
                assert_eq!(
                    page, expected,
                    "case {case:?}: page {} must hold the items after the previous page, \
                     expected {expected:?}, got {page:?}",
                    pages.len() + 1
                );
                pages.push(page.clone());
                walked.extend(page);
                token = body["nextToken"].as_str().map(ToString::to_string);
                let remaining = count - walked.len();
                assert_eq!(
                    token.is_some(),
                    remaining > 0,
                    "case {case:?}: with {remaining} item(s) left, expected a nextToken: {}, got \
                     {body}",
                    remaining > 0
                );
                if token.is_none() {
                    break;
                }
                assert!(
                    pages.len() <= count,
                    "case {case:?}: the walk must terminate, pages so far {pages:?}"
                );
            }
            assert_eq!(
                walked, whole,
                "case {case:?}: a paged walk must report the unpaged sequence exactly once, got \
                 {walked:?}"
            );
        }
    }
}

/// The forms a value that is no boundary of the walk it was handed to arrives in: not a token
/// at all, the empty value (`NextToken` carries no length constraint —
/// `smithy_query(query="shape",shape="NextToken")`), a value that decodes as this service's own
/// hex encoding but names no boundary (`7b7d`, the empty JSON object), one that decodes to
/// bytes that are no payload of this service (`deadbeef`), and one hex decoding itself refuses
/// because its length is odd (`0`).
const UNRESUMABLE_TOKENS: &[&str] = &["not-a-token", "", "7b7d", "deadbeef", "0"];

/// A `nextToken` NO WALK of a reader minted is refused by every boundary-paged reader with the
/// same refusal, whether no walk of this service minted it or ANOTHER reader did — never with a
/// page of a different result set, and never with an empty final page.
#[tokio::test]
async fn a_boundary_token_this_walk_cannot_resume_is_refused_by_every_reader() {
    let (router, _engine) = analysed_emulator().await;

    // One token per reader, minted by a one-item page of its own walk: every row of the
    // fixture reports more than one item, so each hands one out.
    let mut minted: Vec<(&'static str, String)> = Vec::new();
    for reader in readers() {
        let body = read(&router, &reader, "minting a token", Some(1), None).await;
        let token = body["nextToken"].as_str().unwrap_or_else(|| {
            panic!(
                "case {:?}: a one-item page of a longer sequence must hand out a nextToken, got \
                 {body}",
                reader.operation
            )
        });
        minted.push((reader.operation, token.to_string()));
    }

    for reader in readers() {
        let foreign = minted
            .iter()
            .filter(|(operation, _)| *operation != reader.operation)
            .map(|(operation, token)| ((*operation).to_string(), token.clone()));
        let unresumable = UNRESUMABLE_TOKENS
            .iter()
            .map(|token| ("no walk of this service".to_string(), (*token).to_string()));
        for (minted_by, token) in foreign.chain(unresumable) {
            let case = format!("{} handed a token {minted_by} minted", reader.operation);
            let mut request = reader.request.clone();
            request["nextToken"] = json!(token);
            let (status, body) = call(&router, reader.operation, request.clone()).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected {request} to be refused with 400, got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidParameterValueException",
                "case {case:?}: expected InvalidParameterValueException, got {body}"
            );
            assert_eq!(
                body["message"].as_str().unwrap_or_default(),
                INVALID_NEXT_TOKEN_MESSAGE,
                "case {case:?}: expected the one sentence this service refuses such a value \
                 with, got {body}"
            );
            assert!(
                body[reader.items].is_null(),
                "case {case:?}: a refused read reports no page at all, got {body}"
            );
        }
    }
}

/// Its OWN token resumes a reader's walk at the item the page that minted it stopped before,
/// which is the boundary half of the rule: a token names the item the next page starts at.
#[tokio::test]
async fn a_boundary_token_resumes_the_walk_at_the_item_it_names() {
    let (router, _engine) = analysed_emulator().await;

    for reader in readers() {
        let whole = page_of(&read(&router, &reader, "the unpaged read", None, None).await, &reader);
        let case = format!("{} resuming its own token", reader.operation);
        let first = read(&router, &reader, &case, Some(1), None).await;
        let token = first["nextToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a nextToken, got {first}"));
        let resumed = page_of(
            &read(&router, &reader, &case, Some(1), Some(token)).await,
            &reader,
        );
        assert_eq!(
            resumed,
            whole[1..2].to_vec(),
            "case {case:?}: the token must name the item the next page starts at, expected {:?}, \
             got {resumed:?}",
            &whole[1..2]
        );
    }
}

/// One page of `reader`'s response, as the identities of the items it carries.
fn page_of(body: &Value, reader: &Reader) -> Vec<String> {
    body[reader.items]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected a list of {}, got {body}",
                reader.operation, reader.items
            )
        })
        .iter()
        .map(|item| {
            let mut found = item;
            for member in reader.identity {
                found = &found[*member];
            }
            found
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: expected every item to carry {:?}, got {item}",
                        reader.operation, reader.identity
                    )
                })
                .to_string()
        })
        .collect()
}

/// Read one page from `reader`, asserting the call was accepted.
async fn read(
    router: &MultiServiceRouter,
    reader: &Reader,
    case: &str,
    max_results: Option<usize>,
    token: Option<&str>,
) -> Value {
    let mut request = reader.request.clone();
    if let Some(max_results) = max_results {
        request["maxResults"] = json!(max_results);
    }
    if let Some(token) = token {
        request["nextToken"] = json!(token);
    }
    let (status, body) = call(router, reader.operation, request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {request}, got {status}: {body}"
    );
    body
}

/// The emulator every reader above has more than one item to report from: Compute Optimizer,
/// Amazon ECS, CloudWatch, AWS Lambda and Amazon EC2 on ONE engine, with the account enrolled,
/// its analysis due, two preference records written, two Amazon EC2 instances running with the
/// utilization published for them, two Amazon EBS volumes held with the utilization published
/// for them, two Lambda functions held, and two Amazon ECS services held with the `AWS/ECS`
/// utilization published for them, beside two analysed databases recorded in the findings
/// catalog, and two licensed Amazon EC2 instances a CloudWatch Application Insights application
/// watches as a SQL Server workload.
async fn analysed_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These callers sign nothing, so they must not be refused for it; the credential scope on
    // each request is what routes it and names its Region.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_computeoptimizer_computeoptimizerservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));

    register_network(&engine);
    register_volumes(&engine);
    register_instances(&engine);
    // Two Auto Scaling groups of the account's own, each holding one of the instances above:
    // the group reader analyses the groups Amazon EC2 Auto Scaling holds, and a page boundary
    // is only observable over a sequence of more than one.
    register_auto_scaling_groups(
        &engine,
        &[
            ("page-tail-first-asg", "i-0a1b2c3d4e5f6b001"),
            ("page-tail-second-asg", "i-0a1b2c3d4e5f6b002"),
        ],
    );
    register_licensed_instances(&engine);
    opt_in(&router).await;
    // The analysis an enrollment starts is the gate every recommendation reader applies, so
    // the fixture moves the stored enrollment instant back instead of waiting for the clock to
    // reach the instant it comes due.
    make_analysis_due(&engine);
    record_analysed_databases(&engine);
    write_preference_records(&router).await;
    create_functions(&router).await;
    analyse_ecs_services(&router, &engine).await;
    (router, engine)
}

/// Opt the account in, which every reader above requires.
async fn opt_in(router: &MultiServiceRouter) {
    let (status, body) = call(
        router,
        "UpdateEnrollmentStatus",
        json!({"status": "Active", "includeMemberAccounts": false}),
    )
    .await;
    assert_eq!(status, 200, "opting in: expected 200, got {status}: {body}");
}

/// Make the analysis the account's enrollment started DUE, by moving the stored enrollment
/// instant back a span rather than sleeping for one: the condition is then true however fast
/// or loaded the host is, and nothing here depends on elapsed time.
fn make_analysis_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = compute_optimizer::service_state(&**engine)
        .expect("the engine bears Compute Optimizer's state");
    let mut store = state.lock();
    let written = store
        .enrollment
        .last_updated_timestamp
        .as_ref()
        .map(DateTime::as_secs_f64)
        .expect("the account must be opted in before its analysis can be made due");
    store.enrollment.last_updated_timestamp = Some(DateTime::from_secs_f64(
        written - compute_optimizer::ANALYSIS_DELAY.as_secs_f64(),
    ));
}

/// Record two analysed Amazon Aurora or RDS databases into the findings catalog, the way
/// Compute Optimizer's own analysis of an observed workload would: the database reader reports
/// one recommendation per catalog row beside the DB instances of the account's Amazon RDS
/// inventory, and a page boundary is only observable over a sequence of more than one.
fn record_analysed_databases(engine: &Arc<engine::InMemoryEngine>) {
    let state = compute_optimizer::service_state(&**engine)
        .expect("the engine bears Compute Optimizer's state");
    let mut store = state.lock();
    for identifier in ["db:tail-primary", "db:tail-replica"] {
        store
            .analysed_resources
            .push(compute_optimizer::AnalysedResource {
                account_id: ACCOUNT.to_string(),
                resource_type: compute_optimizer::SOURCE_TYPE_RDS_DB_INSTANCE.to_string(),
                // The catalog records a resource's REGION-FREE identity; the ARN reported for it
                // names the region of the endpoint that reports it.
                arn_service: "rds".to_string(),
                arn_resource: identifier.to_string(),
                // An `RDSInstanceFinding` value with nothing to change, so the row needs no
                // recommendation option of its own.
                finding: "Optimized".to_string(),
                finding_reason_codes: Vec::new(),
                current_performance_risk: "VeryLow".to_string(),
                current_monthly_cost: 120.0,
                recommended_monthly_cost: 120.0,
                inferred_workload_types: Vec::new(),
                rds_database: None,
            });
    }
}

/// Write one preference record at each of two distinct `ResourceArn` scopes, which is what
/// `GetRecommendationPreferences` reports one row per. The value written is the one the store
/// already presents, so no other reader's recommendation changes.
async fn write_preference_records(router: &MultiServiceRouter) {
    for instance_id in ["i-0ab100000000000a1", "i-0ab100000000000a2"] {
        let (status, body) = call(
            router,
            "PutRecommendationPreferences",
            json!({
                "resourceType": "Ec2Instance",
                "scope": {
                    "name": "ResourceArn",
                    "value": format!("arn:aws:ec2:{REGION}:{ACCOUNT}:instance/{instance_id}"),
                },
                "enhancedInfrastructureMetrics": "Inactive",
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "writing the preference of {instance_id}: expected 200, got {status}: {body}"
        );
    }
}

/// The VPC and the subnet an analysed ECS service is placed in, in Amazon EC2's own store: an
/// ECS service of the `awsvpc` network mode — which a Fargate service is — is placed in subnets
/// Amazon ECS resolves against Amazon VPC's records before it creates the service.
fn register_network(engine: &Arc<engine::InMemoryEngine>) {
    let state = ec2::state::service_state(&**engine).expect("the engine bears Amazon EC2's state");
    let mut store = state.lock();
    store.vpcs.insert(
        VPC.to_string(),
        ec2::ops::types::Vpc {
            vpc_id: Some(VPC.to_string()),
            cidr_block: Some("10.0.0.0/16".to_string()),
            state: Some(ec2::state::VPC_STATE_AVAILABLE.to_string()),
            ..Default::default()
        },
    );
    store.subnets.insert(
        SUBNET.to_string(),
        ec2::ops::types::Subnet {
            subnet_id: Some(SUBNET.to_string()),
            vpc_id: Some(VPC.to_string()),
            cidr_block: Some("10.0.0.0/24".to_string()),
            availability_zone: Some(VOLUME_ZONE.to_string()),
            state: Some(ec2::state::SUBNET_STATE_AVAILABLE.to_string()),
            ..Default::default()
        },
    );
}

/// Two Amazon EBS volumes of the account's own Amazon EC2 inventory, each with utilization
/// published for it in the CloudWatch metric store: a volume becomes an analysed resource once
/// Amazon EC2 holds it and the account has published utilization for it, so both stores hold
/// what they own.
fn register_volumes(engine: &Arc<engine::InMemoryEngine>) {
    let now = cloudwatch::now_secs();
    let available_at = std::time::Instant::now();
    for volume_id in ["vol-0a1b2c3d4e5f6a001", "vol-0a1b2c3d4e5f6a002"] {
        {
            let state =
                ec2::state::service_state(&**engine).expect("the engine bears Amazon EC2's state");
            let mut store = state.lock();
            let view = ec2::state::VolumeView {
                volume_id: Some(volume_id.to_string()),
                owner_id: Some(ACCOUNT.to_string()),
                availability_zone: Some(VOLUME_ZONE.to_string()),
                volume_type: Some("gp3".to_string()),
                size: Some(100),
                iops: Some(3_000),
                throughput: Some(125),
                create_time: Some(DateTime::from_secs_f64(now)),
                ..Default::default()
            };
            store.volumes.insert(
                volume_id.to_string(),
                ec2::state::VolumeRecord::created(view, available_at),
            );
        }
        // Amazon EBS publishes a volume's ops as a COUNT over the datapoint's period, under
        // the AWS-reserved namespace a client cannot publish into, so the series is seeded
        // into the store that owns it and read back through the recommendation.
        seed_series(
            engine,
            "AWS/EBS",
            "VolumeReadOps",
            &[("VolumeId", volume_id)],
            Some("Count"),
            now,
            &[60_000.0],
        );
    }
}

/// Two Amazon EC2 instances of the account's own inventory, each with utilization published for
/// it in the CloudWatch metric store: an instance becomes an analysed resource once Amazon EC2
/// holds it RUNNING and the account has published utilization for it, so both stores hold what
/// they own.
///
/// The record is Amazon EC2's own ([`ec2::state::InstanceRecord`]), written straight into that
/// store the way [`register_volumes`] writes a volume: what this fixture needs is an instance
/// the owning service holds, and the launch path that mints one is driven by the suites of that
/// service.
fn register_instances(engine: &Arc<engine::InMemoryEngine>) {
    let now = cloudwatch::now_secs();
    for (index, (instance_id, instance_type)) in [
        ("i-0a1b2c3d4e5f6b001", "m5.2xlarge"),
        ("i-0a1b2c3d4e5f6b002", "m5.4xlarge"),
    ]
    .into_iter()
    .enumerate()
    {
        {
            let state =
                ec2::state::service_state(&**engine).expect("the engine bears Amazon EC2's state");
            let mut store = state.lock();
            store.instances.insert(
                instance_id.to_string(),
                ec2::state::InstanceRecord {
                    instance_id: instance_id.to_string(),
                    reservation_id: format!("r-{:017x}", index + 1),
                    image_id: None,
                    instance_type: instance_type.to_string(),
                    key_name: None,
                    subnet_id: None,
                    security_groups: Vec::new(),
                    private_dns_name: format!("ip-10-0-0-{}.ec2.internal", index + 10),
                    private_ip: format!("10.0.0.{}", index + 10),
                    public_ip: None,
                    mapped_public_ipv4: false,
                    state: ec2::state::InstanceStateName::Running,
                    pending_transition: None,
                    state_transition_reason: None,
                    state_reason: None,
                    queued_reboots: 0,
                    last_reboot_queued_at: None,
                    boots: Vec::new(),
                    guest_files: std::collections::BTreeMap::new(),
                    instance_store_data: std::collections::BTreeMap::new(),
                    guest_runtime: ec2::state::GuestRuntime::default(),
                    managed_ssh_keys: Vec::new(),
                    boot_due: None,
                    // ... so no boot of it has been waited for either.
                    guest_program_waits: 0,
                    diagnostic_interrupts: 0,
                    last_diagnostic_interrupt_at: None,
                    launch_time: std::time::SystemTime::now(),
                    ami_launch_index: 0,
                    user_data: None,
                    placement_az: VOLUME_ZONE.to_string(),
                    monitoring_state: "disabled".to_string(),
                    monitoring_transition: None,
                    detail: ec2::state::InstanceDetail::default(),
                    architecture: ec2::state::architecture_for(instance_type),
                    kernel_id: None,
                    ramdisk_id: None,
                    source_dest_check: true,
                    ebs_optimized: false,
                    sriov_net_support: None,
                    ena_support: None,
                    hibernation_configured: false,
                    hibernated: false,
                    root_block_device: None,
                    data_block_devices: Vec::new(),
                    disable_api_termination: false,
                    tags: std::collections::BTreeMap::new(),
                    launched_volume_tags: Vec::new(),
                    launched_interface_tags: Vec::new(),
                    client_token: None,
                    spot_instance_request_id: None,
                    cpu_credits: None,
                },
            );
        }
        // Amazon EC2 publishes an instance's CPU utilization as a percentage in the
        // AWS-reserved namespace a client cannot publish into, and a guest's memory is
        // measured by the CloudWatch agent inside it, so both series are seeded into the store
        // that owns them and read back through the recommendation.
        seed_series(
            engine,
            "AWS/EC2",
            "CPUUtilization",
            &[("InstanceId", instance_id)],
            Some("Percent"),
            now,
            &[20.0],
        );
        seed_series(
            engine,
            "CWAgent",
            "mem_used_percent",
            &[("InstanceId", instance_id)],
            Some("Percent"),
            now,
            &[25.0],
        );
    }
}

/// Two licensed Amazon EC2 instances of the account's own inventory: each instance (and the AMI
/// whose billing pair says what its hour licenses) in Amazon EC2's own store, and the CloudWatch
/// Application Insights application that watches both workloads in that service's own store.
///
/// A license recommendation exists for an instance the account RUNS that an Application Insights
/// component groups under a tier of the licensed product, so both stores hold what they own. The
/// records are those services' own (`ec2::state::InstanceRecord`,
/// `application_insights::Application`), written straight into their stores: what this fixture
/// needs is the resources the owning services hold, and the paths that mint them are driven by
/// the suites of those services.
fn register_licensed_instances(engine: &Arc<engine::InMemoryEngine>) {
    let instances = [
        ("i-0a1b2c3d4e5f7c001", "m5.2xlarge"),
        ("i-0a1b2c3d4e5f7c002", "r5.4xlarge"),
    ];
    {
        let state =
            ec2::state::service_state(&**engine).expect("the engine bears Amazon EC2's state");
        let mut store = state.lock();
        let image_id = store.insert_image(ec2::state::ImageSpec {
            name: "page-tail-sql-server".to_string(),
            platform: Some(ec2::state::IMAGE_PLATFORM_WINDOWS.to_string()),
            platform_details: SQL_SERVER_ENTERPRISE_BILLING.0.to_string(),
            usage_operation: SQL_SERVER_ENTERPRISE_BILLING.1.to_string(),
            ..ec2::state::ImageSpec::default()
        });
        for (index, (instance_id, instance_type)) in instances.into_iter().enumerate() {
            store.instances.insert(
                instance_id.to_string(),
                ec2::state::InstanceRecord {
                    instance_id: instance_id.to_string(),
                    reservation_id: format!("r-{:017x}", index + 101),
                    image_id: Some(image_id.clone()),
                    instance_type: instance_type.to_string(),
                    key_name: None,
                    subnet_id: None,
                    security_groups: Vec::new(),
                    private_dns_name: format!("ip-10-0-1-{}.ec2.internal", index + 10),
                    private_ip: format!("10.0.1.{}", index + 10),
                    public_ip: None,
                    mapped_public_ipv4: false,
                    state: ec2::state::InstanceStateName::Running,
                    pending_transition: None,
                    state_transition_reason: None,
                    state_reason: None,
                    queued_reboots: 0,
                    last_reboot_queued_at: None,
                    boots: Vec::new(),
                    guest_files: std::collections::BTreeMap::new(),
                    instance_store_data: std::collections::BTreeMap::new(),
                    guest_runtime: ec2::state::GuestRuntime::default(),
                    managed_ssh_keys: Vec::new(),
                    boot_due: None,
                    // ... so no boot of it has been waited for either.
                    guest_program_waits: 0,
                    diagnostic_interrupts: 0,
                    last_diagnostic_interrupt_at: None,
                    launch_time: std::time::SystemTime::now(),
                    ami_launch_index: 0,
                    user_data: None,
                    placement_az: VOLUME_ZONE.to_string(),
                    monitoring_state: "disabled".to_string(),
                    monitoring_transition: None,
                    detail: ec2::state::InstanceDetail::default(),
                    architecture: ec2::state::architecture_for(instance_type),
                    kernel_id: None,
                    ramdisk_id: None,
                    source_dest_check: true,
                    ebs_optimized: false,
                    sriov_net_support: None,
                    ena_support: None,
                    hibernation_configured: false,
                    hibernated: false,
                    root_block_device: None,
                    data_block_devices: Vec::new(),
                    disable_api_termination: false,
                    tags: std::collections::BTreeMap::new(),
                    launched_volume_tags: Vec::new(),
                    launched_interface_tags: Vec::new(),
                    client_token: None,
                    spot_instance_request_id: None,
                    cpu_credits: None,
                },
            );
        }
    }

    let state = application_insights::service_state(&**engine)
        .expect("the engine bears Application Insights' state");
    let mut store = state.lock();
    let components = instances
        .into_iter()
        .map(|(instance_id, _)| {
            let resource_arn = format!("arn:aws:ec2:{REGION}:{ACCOUNT}:instance/{instance_id}");
            (
                resource_arn.clone(),
                application_insights::Component {
                    component_name: resource_arn.clone(),
                    resource_list: vec![resource_arn],
                    resource_type: Some(
                        application_insights::RESOURCE_TYPE_EC2_INSTANCE.to_string(),
                    ),
                    os_type: None,
                    tier: SQL_SERVER_TIER.to_string(),
                    // Monitored: a component is monitored once its configuration says so, which
                    // is what makes the metric source one the analysis can read.
                    monitor: true,
                    component_remarks: None,
                    component_configuration: None,
                    origin: application_insights::ComponentOrigin::Discovered,
                },
            )
        })
        .collect();
    store.applications.insert(
        LICENSE_RESOURCE_GROUP.to_string(),
        application_insights::Application {
            resource_group_name: LICENSE_RESOURCE_GROUP.to_string(),
            account_id: ACCOUNT.to_string(),
            ops_center_enabled: None,
            cwe_monitor_enabled: None,
            auto_config_enabled: None,
            ops_item_sns_topic_arn: None,
            sns_notification_arn: None,
            attach_missing_permission: None,
            discovery_type: Some(
                application_insights::DISCOVERY_TYPE_RESOURCE_GROUP_BASED.to_string(),
            ),
            remarks: None,
            tags: Vec::new(),
            components,
            // Onboarded: the span the create owes has already passed, so the application is as
            // configured as its components are.
            onboarded_at: std::time::SystemTime::now() - application_insights::ONBOARDING_SPAN,
        },
    );
}

/// Two AWS Lambda functions in that service's own inventory, created over its own wire and read
/// back through `GetFunction` — which proves the service that owns a function holds the function
/// the analysis is about.
async fn create_functions(router: &MultiServiceRouter) {
    for name in ["ledger-writer", "statement-renderer"] {
        let (status, created) = call_lambda(
            router,
            "POST",
            "/2015-03-31/functions",
            Some(json!({
                "FunctionName": name,
                "Role": "arn:aws:iam::000000000000:role/service-role/analysed",
                "Runtime": "python3.12",
                "Handler": "index.handler",
                // A deployment package as `Code.ZipFile` carries it: base64 in a JSON body.
                // What it holds is irrelevant here, only that Lambda stores a function.
                "Code": {"ZipFile": "UEsDBAoAAAAAAAAAAAA="},
                "MemorySize": 512,
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {name:?}: creating the function must succeed, got {status}: {created}"
        );
        let (status, held) =
            call_lambda(router, "GET", &format!("/2015-03-31/functions/{name}"), None).await;
        assert_eq!(
            status, 200,
            "case {name:?}: AWS Lambda must hold the function it created, got {status}: {held}"
        );
    }
}

/// Two Amazon ECS services with the inputs a recommendation is computed from: the service the
/// ECS store holds, and the `AWS/ECS` utilization published for it.
async fn analyse_ecs_services(router: &MultiServiceRouter, engine: &Arc<engine::InMemoryEngine>) {
    let observed_at = cloudwatch::now_secs() - 3_600.0;
    ecs_ok(router, "CreateCluster", json!({"clusterName": CLUSTER})).await;
    for service in ["alpha", "bravo"] {
        let family = format!("{service}-family");
        ecs_ok(
            router,
            "RegisterTaskDefinition",
            json!({
                "family": family,
                "networkMode": "awsvpc",
                "requiresCompatibilities": ["FARGATE"],
                "cpu": "1024",
                "memory": "2048",
                "containerDefinitions": [{
                    "name": "web",
                    "image": "public.ecr.aws/nginx/nginx:latest",
                    "cpu": 128,
                    "memory": 256,
                    "memoryReservation": 192,
                }],
            }),
        )
        .await;
        ecs_ok(
            router,
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": service,
                "taskDefinition": family,
                "desiredCount": 1,
                "launchType": "FARGATE",
                "networkConfiguration": {
                    "awsvpcConfiguration": {
                        "subnets": [SUBNET],
                        "securityGroups": [],
                    }
                },
            }),
        )
        .await;
        // `AWS/ECS` is a namespace AWS reserves for the service that owns the metric, so the
        // utilization analysed here is seeded the way Amazon ECS publishes it.
        for metric_name in ["CPUUtilization", "MemoryUtilization"] {
            seed_series(
                engine,
                "AWS/ECS",
                metric_name,
                &[("ClusterName", CLUSTER), ("ServiceName", service)],
                Some("Percent"),
                observed_at,
                &[20.0, 30.0],
            );
        }
    }
}

/// One Amazon ECS call that must be accepted.
async fn ecs_ok(router: &MultiServiceRouter, operation: &str, body: Value) {
    let (status, parsed) = dispatch(
        router,
        "ecs",
        "application/x-amz-json-1.1",
        &format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {operation:?}: expected 200, got {status}: {parsed}"
    );
}

/// Put two Auto Scaling groups into the store that OWNS them — Amazon EC2 Auto Scaling's own
/// group store — each holding one of the account's analysed Amazon EC2 instances
/// ([`register_instances`]), so Compute Optimizer has more than one group to page over.
///
/// A group is a resource Amazon EC2 Auto Scaling owns, so a fixture that needs the account to
/// have one writes it there, exactly as [`register_instances`] writes an instance into Amazon
/// EC2's store: the recommendation reader then analyses the groups the account really owns.
///
/// `pub(crate)` because `tests/all/` is ONE crate root and the summaries suite needs the same
/// groups: a suite that writes its own would drift in what the analysis is computed over.
pub(crate) fn register_auto_scaling_groups(
    engine: &Arc<engine::InMemoryEngine>,
    members: &[(&str, &str)],
) {
    let state = autoscaling::state::service_state(&**engine)
        .expect("the engine bears Amazon EC2 Auto Scaling's state");
    let mut store = state.lock();
    for (index, (name, instance_id)) in members.iter().enumerate() {
        let group_id = format!("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f{index}");
        store.groups.insert(
            (*name).to_string(),
            autoscaling::state::StoredGroup {
                name: (*name).to_string(),
                arn: autoscaling::state::group_arn(REGION, &group_id, name),
                region: REGION.to_string(),
                launch_configuration_name: None,
                launch_template: Some(autoscaling::ops::types::LaunchTemplateSpecification {
                    launch_template_name: Some(format!("{name}-template")),
                    ..Default::default()
                }),
                mixed_instances_policy: None,
                requirements_instance_type: None,
                min_size: 1,
                max_size: 4,
                desired_capacity: 1,
                default_cooldown: autoscaling::state::DEFAULT_COOLDOWN_SECONDS,
                availability_zones: vec![VOLUME_ZONE.to_string()],
                availability_zone_ids: None,
                load_balancer_names: None,
                target_group_arns: None,
                // Attached to nothing, so the group's create made no attachment that the
                // Elastic Load Balancing health check is waived for.
                attached_at_create: std::collections::BTreeSet::new(),
                health_check_type: autoscaling::state::DEFAULT_HEALTH_CHECK_TYPE.to_string(),
                health_check_grace_period: None,
                placement_group: None,
                vpc_zone_identifier: None,
                termination_policies: vec![
                    autoscaling::state::DEFAULT_TERMINATION_POLICY.to_string(),
                ],
                new_instances_protected_from_scale_in: false,
                service_linked_role_arn: format!(
                    "arn:aws:iam::{ACCOUNT}:role/aws-service-role/autoscaling.amazonaws.com/\
                     AWSServiceRoleForAutoScaling"
                ),
                max_instance_lifetime: None,
                capacity_rebalance: None,
                context: None,
                desired_capacity_type: None,
                default_instance_warmup: None,
                traffic_sources: None,
                instance_maintenance_policy: None,
                availability_zone_distribution: None,
                availability_zone_impairment_policy: None,
                capacity_reservation_specification: None,
                instance_lifecycle_policy: None,
                operator: None,
                deletion_protection: None,
                tags: Vec::new(),
                status: None,
                created_time: std::time::SystemTime::now(),
                instances: vec![autoscaling::state::StoredInstance {
                    instance_id: (*instance_id).to_string(),
                    availability_zone: VOLUME_ZONE.to_string(),
                    lifecycle_state: autoscaling::state::LIFECYCLE_IN_SERVICE.to_string(),
                    health_status: autoscaling::state::HEALTH_STATUS_HEALTHY.to_string(),
                    launch_configuration_name: None,
                    launch_template: None,
                    // The type Amazon EC2 holds for the same instance, which is the type this
                    // group launches.
                    instance_type: instance_type_of(engine, instance_id),
                    image_id: None,
                    protected_from_scale_in: false,
                    launched_at: std::time::SystemTime::now(),
                    launch_sequence: index as u64,
                    transition_due: None,
                    health_check_due: None,
                    pending_lifecycle_actions: Vec::new(),
                    held_step: None,
                    load_balancer_registration_withheld: false,
                    arrived_from: autoscaling::state::LifecycleEndpoint::Ec2,
                }],
                cooldown_until: None,
                cooldown_started: None,
                pending_capacity: None,
                owes_launch: false,
                launch_retry_due: None,
                lifecycle_hooks: autoscaling::state::LifecycleHooks::default(),
                notification_configurations:
                    autoscaling::state::NotificationConfigurations::default(),
                warm_pool: None,
                suspended_processes: autoscaling::state::SuspendedProcesses::default(),
                scheduled_actions: autoscaling::state::ScheduledActions::default(),
                enabled_metrics: autoscaling::state::EnabledMetrics::default(),
                refused_registrations: autoscaling::state::RefusedRegistrations::default(),
            },
        );
    }
}

/// The instance type Amazon EC2 holds for `instance_id`, read from the store that owns the
/// instance so a group's member and Amazon EC2's own record cannot state two types.
fn instance_type_of(engine: &Arc<engine::InMemoryEngine>, instance_id: &str) -> Option<String> {
    let state = ec2::state::service_state(&**engine).expect("the engine bears Amazon EC2's state");
    let store = state.lock();
    store
        .instances
        .get(instance_id)
        .map(|record| record.instance_type.clone())
}

/// Write datapoints straight into the CloudWatch metric store, the way the AWS service that
/// OWNS the metric writes them: `PutMetricData` refuses a namespace beginning with `AWS/`, and
/// the utilization Compute Optimizer analyses is exactly such a series.
///
/// `pub(crate)` because `tests/all/` is ONE crate root and the live-inventory paging suite
/// seeds the same kind of series: a suite that writes its own seeder can drift in what
/// utilization it publishes, so this one is shared instead.
pub(crate) fn seed_series(
    engine: &Arc<engine::InMemoryEngine>,
    namespace: &str,
    metric_name: &str,
    dimensions: &[(&str, &str)],
    unit: Option<&str>,
    at_secs: f64,
    values: &[f64],
) {
    let key = cloudwatch::MetricKey {
        namespace: namespace.to_string(),
        metric_name: metric_name.to_string(),
        dimensions: dimensions
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect(),
    };
    let data: Vec<cloudwatch::StoredDatum> = values
        .iter()
        .map(|value| cloudwatch::StoredDatum {
            timestamp_secs: at_secs,
            sample_count: 1.0,
            sum: *value,
            minimum: *value,
            maximum: *value,
            unit: unit.map(ToString::to_string),
            // The default `StorageResolution` of a published datum.
            storage_resolution: 60,
        })
        .collect();
    engine
        .state::<cloudwatch::ComAmazonawsCloudwatchGraniteserviceversion20100801State>()
        .lock()
        .append_datapoints(key, data)
        .expect("the metric store has room for the seeded series");
}

/// Call one Compute Optimizer operation, answering the HTTP status and the parsed JSON body.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    dispatch(
        router,
        "compute-optimizer",
        "application/x-amz-json-1.0",
        &format!("ComputeOptimizerService.{operation}"),
        body,
    )
    .await
}

/// One AWS Lambda call: a `restJson1` request as an SDK sends one, whose SigV4 credential scope
/// routes it to Lambda.
async fn call_lambda(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |body| Bytes::from(body.to_string()));
    let request = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", credential_scope("lambda"))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, parse(response.body()))
}

/// Dispatch one `awsJson` request routed by its `X-Amz-Target`.
async fn dispatch(
    router: &MultiServiceRouter,
    signing_name: &str,
    content_type: &str,
    target: &str,
    body: Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", content_type)
        .header("x-amz-target", target)
        .header("authorization", credential_scope(signing_name))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, parse(response.body()))
}

/// The SigV4 credential scope that routes a request to `signing_name` at [`REGION`]: the scope
/// is what names the service and the regional endpoint a request addressed.
fn credential_scope(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=not-verified"
    )
}

/// The parsed body of an answer, or `Null` for one that carries none.
fn parse(body: &[u8]) -> Value {
    if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body).unwrap_or(Value::Null)
    }
}

/// The wire error code of an error answer, as `__type` carries it.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}
