// SPDX-License-Identifier: CC0-1.0

//! The standard Elastic Beanstalk deploy loop, driven through CloudFormation: a stack that
//! creates an application, an application version built from a source bundle a client
//! uploaded to the Elastic Beanstalk storage location, the identities the environment runs
//! on, and an environment that deploys that version, SETTLES — and the environment it
//! created is one a client can act on.
//!
//! The rule under test: **a stack whose resources the owning services accept reaches a
//! TERMINAL status, and an Elastic Beanstalk environment the clock has finished launching
//! reports its operational status `Ready` with a health status out of the running
//! vocabulary, whatever source bundle the version it deploys was built from and whichever
//! health reporting system its configuration asks for.** `EnvironmentDescription$Status`
//! documents `Ready` as "Environment is available to have an action performed on it, such as
//! update or terminate", and `DescribeEnvironmentHealthResult$Status` is "the environment's
//! operational status. Ready, Launching, Updating, Terminating, or Terminated", beside a
//! `HealthStatus` out of `EnvironmentHealthStatus` — so a client polling either report
//! reaches an answer rather than polling for ever, and a client polling the stack reaches a
//! verdict it can branch on.
//!
//! Four crates have to agree for that to hold (CloudFormation makes the calls and holds each
//! resource open until the owning service reports it up, Elastic Beanstalk serves the
//! application, the version and the launch, Amazon S3 holds the source bundle the version is
//! built from, IAM holds the service role and the instance profile the launch passes), so
//! the suite lives here rather than in any one of them.
//!
//! The rows differ along what the rule generalises over: the health reporting system the
//! environment's configuration asks for (`enhanced`, and the published default `basic`, in
//! the `aws:elasticbeanstalk:healthreporting:system` namespace), whether the environment runs
//! as a single instance or behind the documented default load balancer, WHAT the uploaded
//! source bundle carries (the files a Node.js platform deploys an application from, and a file
//! no platform starts one from), the platform it runs, and the Region the whole estate is
//! deployed in. The two reports Elastic Beanstalk documents as needing enhanced health
//! (`DescribeEnvironmentHealth`: "only available with Elastic Beanstalk Enhanced Health";
//! `DescribeInstancesHealth`: "requires enhanced health reporting") are read on the rows that
//! ask for it, and the row that asks for `basic` is held to the environment's own report.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML element readers this crate writes ONCE
// (`tests/all/query_wire.rs`): "Nothing new should write another one — call this module."
use super::query_wire::{element, elements, form_encode, opt_element, outputs_of};

/// Elastic Beanstalk's API version, as its model declares it (`version: 2010-12-01`), and
/// CloudFormation's (`version: 2010-05-15`).
const EB_API_VERSION: &str = "2010-12-01";
const CFN_API_VERSION: &str = "2010-05-15";

/// How long a poll below waits for a stack or an environment to settle: generous, so a loaded
/// host is not what decides the outcome. The spans the services themselves owe are each
/// service's own and far shorter (`eb::state::STATUS_TRANSITION_SPAN`). Nothing here asserts
/// on elapsed time; the deadline is only a backstop against a wait nothing ends.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll below waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The status a stack that has created everything its template declares reports, and the one a
/// stack still working reports. Spelled out here rather than imported, so a wrong constant in
/// the implementation cannot make this suite pass.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";

/// The operational status a settled environment reports, and the health statuses a RUNNING one
/// reports out of the `EnvironmentHealthStatus` vocabulary: `Ok` for an environment the health
/// agent reports no problem for, `Info` while a deployment is still in flight.
const ENVIRONMENT_READY: &str = "Ready";
const RUNNING_HEALTH_STATUSES: [&str; 2] = ["Ok", "Info"];

/// The label Elastic Beanstalk gives the sample application a version created with no source at
/// all deploys — never the label of a version a client's own bundle was created under, which is
/// what the rows assert.
const SAMPLE_APPLICATION: &str = "Sample Application";

/// The value of `aws:elasticbeanstalk:healthreporting:system` / `SystemType` that turns
/// enhanced health reporting on.
const ENHANCED: &str = "enhanced";

/// The emulator with the four services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(eb::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which is
/// what routes the request and what each handler reads its Region from. The signature is never
/// checked: this router runs with request authentication off.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one awsQuery operation of `service` in `region`, returning its status and body.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    region: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(service, region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = String::from_utf8_lossy(response.body()).to_string();
    (status, payload)
}

/// Call one CloudFormation operation, failing the named case unless it answered 200.
async fn cloudformation(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) =
        query(router, "cloudformation", region, CFN_API_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Call one Elastic Beanstalk operation, failing the named case unless it answered 200: every
/// call this scenario makes is one that service models no error for.
async fn elasticbeanstalk(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) =
        query(router, "elasticbeanstalk", region, EB_API_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// A ZIP archive carrying one STORED, EMPTY entry per name — what a client uploads as an
/// Elastic Beanstalk source bundle, carrying the files whose NAMES decide what the platform
/// deploys.
///
/// Written out here rather than built with the maintained `zip` crate for one reason, and it
/// is not `Cargo.lock`: `core/router/Cargo.toml` is a PINNED path in this repository, so no
/// dependency can be added to this test crate at all (`tests/all/query_wire.rs` says the same
/// about its encoders, and `tests/all/elastic_beanstalk_environment_event_notification_\
/// reaches_its_subscribed_queue.rs` writes the empty archive the same way). WHAT a bundle's
/// files make an environment run is the owning crate's own table, whose suites build their
/// archives with that crate; what this suite needs of the archive is that object storage holds
/// one Elastic Beanstalk can read.
///
/// Every entry is empty, which is also why this writer computes no checksum: an entry's header
/// carries the CRC-32 of its content, and the CRC-32 of no bytes is zero.
fn zip_archive(names: &[&str]) -> Vec<u8> {
    let mut body = Vec::new();
    let mut directory = Vec::new();
    for name in names {
        let offset = u32::try_from(body.len()).expect("a small archive");
        let name_length = u16::try_from(name.len()).expect("a short name");
        // The local file header: the signature, the version needed, no flags, no compression,
        // no modification time or date, the entry's checksum and its two sizes, then its name.
        body.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        body.extend_from_slice(&20u16.to_le_bytes());
        for _ in 0..4 {
            body.extend_from_slice(&0u16.to_le_bytes());
        }
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&name_length.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(name.as_bytes());

        // Its central-directory header: the same entry again, with where its local header
        // sits, and the attribute fields an archive of stored files leaves zero.
        directory.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        directory.extend_from_slice(&20u16.to_le_bytes());
        directory.extend_from_slice(&20u16.to_le_bytes());
        for _ in 0..4 {
            directory.extend_from_slice(&0u16.to_le_bytes());
        }
        directory.extend_from_slice(&0u32.to_le_bytes());
        directory.extend_from_slice(&0u32.to_le_bytes());
        directory.extend_from_slice(&0u32.to_le_bytes());
        directory.extend_from_slice(&name_length.to_le_bytes());
        for _ in 0..4 {
            directory.extend_from_slice(&0u16.to_le_bytes());
        }
        directory.extend_from_slice(&0u32.to_le_bytes());
        directory.extend_from_slice(&offset.to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
    }
    let directory_offset = u32::try_from(body.len()).expect("a small archive");
    let directory_size = u32::try_from(directory.len()).expect("a small directory");
    let entries = u16::try_from(names.len()).expect("few entries");
    // The end-of-central-directory record: one disk, this many entries, and where the
    // directory sits.
    body.extend_from_slice(&directory);
    body.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    body.extend_from_slice(&entries.to_le_bytes());
    body.extend_from_slice(&entries.to_le_bytes());
    body.extend_from_slice(&directory_size.to_le_bytes());
    body.extend_from_slice(&directory_offset.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    body
}

/// The files a Node.js platform's source bundle carries: the `package.json` the platform reads
/// the application's entry point out of, and that entry point itself (Elastic Beanstalk's
/// Node.js platform documentation: the platform runs the `main` a `package.json` names, and
/// otherwise `app.js`).
const NODE_BUNDLE: &[&str] = &["package.json", "app.js"];

/// A bundle carrying one file no platform starts an application from, so the version whose
/// bundle it is deploys nothing — the other side of what the rule generalises over.
const STATIC_BUNDLE: &[&str] = &["notes.txt"];

/// Store the source bundle at `bucket`/`key` over the Amazon S3 front door, so the archive
/// Elastic Beanstalk downloads while creating the version is one object storage really holds.
/// The bucket is the account's own Elastic Beanstalk storage location, which
/// `CreateStorageLocation` has already stood up.
async fn put_bundle(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    key: &str,
    bytes: Vec<u8>,
) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("/{bucket}/{key}"))
        .header("host", format!("s3.{region}.amazonaws.com"))
        .header("authorization", authorization("s3", region))
        .body(Bytes::from(bytes))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert!(
        response.status().is_success(),
        "case {case:?}: expected a success from PutObject of {key}, got {} with body {}",
        response.status(),
        String::from_utf8_lossy(response.body())
    );
}

/// A non-Docker Node.js platform of the service's OWN published catalog
/// (`eb::state::SOLUTION_STACKS`, what `ListAvailableSolutionStacks` reports), named the way
/// that service reports it.
fn node_solution_stack() -> String {
    eb::state::SOLUTION_STACKS
        .iter()
        .map(eb::state::SolutionStack::name)
        .find(|name| name.contains("Node.js") && !name.contains("Docker"))
        .expect("the catalog publishes a Node.js platform")
}

/// A platform of another family of the same catalog, so no row is the only platform exercised.
fn last_solution_stack() -> String {
    eb::state::SOLUTION_STACKS
        .last()
        .expect("the catalog publishes at least one platform")
        .name()
}

/// One row: what the stack declares, and so what the rule must hold over.
struct Row {
    case: &'static str,
    /// The Region the whole estate is deployed in.
    region: &'static str,
    /// The platform the environment runs.
    solution_stack: String,
    /// The files the uploaded source bundle carries.
    bundle: &'static [&'static str],
    /// The `aws:elasticbeanstalk:environment` / `EnvironmentType` the template declares, or
    /// `None` for one that declares none and runs the documented default (`LoadBalanced`).
    environment_type: Option<&'static str>,
    /// The `aws:elasticbeanstalk:healthreporting:system` / `SystemType` the template declares,
    /// or `None` for one that declares none and runs the option's published default (`basic`).
    system_type: Option<&'static str>,
}

impl Row {
    /// Whether this row's environment reports ENHANCED health, which is what decides whether
    /// the two reports that need it are read for it.
    fn enhanced(&self) -> bool {
        self.system_type == Some(ENHANCED)
    }
}

/// One row per thing the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an enhanced-health single instance deploying the uploaded Node.js bundle",
            region: "us-west-2",
            solution_stack: node_solution_stack(),
            bundle: NODE_BUNDLE,
            environment_type: Some("SingleInstance"),
            system_type: Some(ENHANCED),
        },
        Row {
            case: "a load-balanced environment on the default health system, in another Region",
            region: "eu-central-1",
            solution_stack: last_solution_stack(),
            bundle: NODE_BUNDLE,
            environment_type: None,
            system_type: None,
        },
        Row {
            case: "an enhanced-health single instance whose bundle deploys nothing",
            region: "ap-southeast-2",
            solution_stack: node_solution_stack(),
            bundle: STATIC_BUNDLE,
            environment_type: Some("SingleInstance"),
            system_type: Some(ENHANCED),
        },
    ]
}

/// The option settings one row's environment declares: the identities the launch passes, and
/// whichever of the two settings the row states.
fn option_settings(row: &Row) -> Value {
    let mut settings = vec![
        json!({
            "Namespace": "aws:elasticbeanstalk:environment",
            "OptionName": "ServiceRole",
            "Value": { "Ref": "ServiceRole" }
        }),
        json!({
            "Namespace": "aws:autoscaling:launchconfiguration",
            "OptionName": "IamInstanceProfile",
            "Value": { "Ref": "InstanceProfile" }
        }),
    ];
    if let Some(environment_type) = row.environment_type {
        settings.push(json!({
            "Namespace": "aws:elasticbeanstalk:environment",
            "OptionName": "EnvironmentType",
            "Value": environment_type
        }));
    }
    if let Some(system_type) = row.system_type {
        settings.push(json!({
            "Namespace": "aws:elasticbeanstalk:healthreporting:system",
            "OptionName": "SystemType",
            "Value": system_type
        }));
    }
    Value::Array(settings)
}

/// The template one row deploys: the application, the version built from the uploaded bundle,
/// the service role and the instance role plus profile the launch passes, and the environment
/// that deploys that version.
fn template(row: &Row, application: &str, bucket: &str, key: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "EbApplication": {
                "Type": "AWS::ElasticBeanstalk::Application",
                "Properties": { "ApplicationName": application }
            },
            "AppVersion": {
                "Type": "AWS::ElasticBeanstalk::ApplicationVersion",
                "Properties": {
                    "ApplicationName": { "Ref": "EbApplication" },
                    "SourceBundle": { "S3Bucket": bucket, "S3Key": key }
                }
            },
            "ServiceRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "elasticbeanstalk.amazonaws.com" },
                            "Action": "sts:AssumeRole"
                        }]
                    },
                    "ManagedPolicyArns": [
                        "arn:aws:iam::aws:policy/service-role/AWSElasticBeanstalkEnhancedHealth",
                        "arn:aws:iam::aws:policy/AWSElasticBeanstalkManagedUpdatesCustomerRolePolicy"
                    ]
                }
            },
            "InstanceRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "ec2.amazonaws.com" },
                            "Action": "sts:AssumeRole"
                        }]
                    },
                    "ManagedPolicyArns": [
                        "arn:aws:iam::aws:policy/AWSElasticBeanstalkWebTier"
                    ]
                }
            },
            "InstanceProfile": {
                "Type": "AWS::IAM::InstanceProfile",
                "Properties": { "Roles": [{ "Ref": "InstanceRole" }] }
            },
            "EbEnvironment": {
                "Type": "AWS::ElasticBeanstalk::Environment",
                "Properties": {
                    "ApplicationName": { "Ref": "EbApplication" },
                    "VersionLabel": { "Ref": "AppVersion" },
                    "SolutionStackName": row.solution_stack,
                    "OptionSettings": option_settings(row)
                }
            }
        },
        "Outputs": {
            "AppRef": { "Value": { "Ref": "EbApplication" } },
            "VersionRef": { "Value": { "Ref": "AppVersion" } },
            "EnvRef": { "Value": { "Ref": "EbEnvironment" } }
        }
    })
    .to_string()
}

/// Every resource of the stack with the status it is in, so a stack that never settles says
/// WHICH resource it was waiting on.
async fn resource_states(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack_name: &str,
) -> BTreeMap<String, String> {
    let described = cloudformation(
        router,
        case,
        region,
        "DescribeStackResources",
        &[("StackName", stack_name)],
    )
    .await;
    elements(&described, "LogicalResourceId")
        .into_iter()
        .zip(elements(&described, "ResourceStatus"))
        .collect()
}

/// Look again until the stack reaches a status that is not `CREATE_IN_PROGRESS`, and answer the
/// `DescribeStacks` body that reported it — the poll a client's deploy loop runs.
///
/// The CONDITION is what is waited on, never a fixed time: the spans both services owe are
/// their own, and this only fails where the stack never leaves that status at all.
async fn settled(router: &MultiServiceRouter, case: &str, region: &str, stack_name: &str) -> String {
    let started = Instant::now();
    loop {
        let described =
            cloudformation(router, case, region, "DescribeStacks", &[("StackName", stack_name)])
                .await;
        if opt_element(&described, "StackStatus").unwrap_or_default() != CREATE_IN_PROGRESS {
            return described;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "case {case:?}: the stack never reached a terminal status; resources {:?}, last body \
             {described}",
            resource_states(router, case, region, stack_name).await
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until the environment's own health report says it has settled, and answer that
/// report — the other poll that deploy loop runs, waiting for the CONDITION it waits on.
async fn settled_health(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    environment: &str,
) -> String {
    let started = Instant::now();
    loop {
        let health = elasticbeanstalk(
            router,
            case,
            region,
            "DescribeEnvironmentHealth",
            &[
                ("EnvironmentName", environment),
                ("AttributeNames.member.1", "All"),
            ],
        )
        .await;
        let status = opt_element(&health, "Status").unwrap_or_default();
        let health_status = opt_element(&health, "HealthStatus").unwrap_or_default();
        if status == ENVIRONMENT_READY && RUNNING_HEALTH_STATUSES.contains(&health_status.as_str())
        {
            return health;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "case {case:?}: the environment never reported {ENVIRONMENT_READY:?} with a running \
             health status, last body {health}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: every row's stack reaches the terminal status `CREATE_COMPLETE`, the application then
/// holds exactly the ONE application version the stack created (never the sample application's
/// label), the environment reports that same `VersionLabel` and the status that service
/// documents as available to be acted on, and — where the configuration asks for enhanced
/// health — its own health report settles on `Status` = `Ready` with a `HealthStatus` out of
/// the running vocabulary. So the deploy loop a client runs over those reports terminates.
#[tokio::test]
async fn a_source_bundle_deploy_settles_for_every_environment_it_launches() {
    let router = build_router();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let region = row.region;

        // The bucket the client uploads its bundle into is the account's own Elastic Beanstalk
        // storage location, which that service stands up in object storage.
        let located = elasticbeanstalk(&router, case, region, "CreateStorageLocation", &[]).await;
        let bucket = element(&located, "S3Bucket");
        let application = format!("bundle-deploy-app-{index}");
        let key = format!("{application}/bundle.zip");
        put_bundle(&router, case, region, &bucket, &key, zip_archive(row.bundle)).await;

        let stack_name = format!("bundle-deploy-stack-{index}");
        let created = cloudformation(
            &router,
            case,
            region,
            "CreateStack",
            &[
                ("StackName", &stack_name),
                ("Capabilities.member.1", "CAPABILITY_IAM"),
                ("TemplateBody", &template(row, &application, &bucket, &key)),
            ],
        )
        .await;
        assert!(
            opt_element(&created, "StackId").is_some(),
            "case {case:?}: CreateStack must answer the stack it created, got {created}"
        );

        // THE defect this suite is about: the stack reaches a terminal status a client can
        // branch on, rather than being polled for ever.
        let described = settled(&router, case, region, &stack_name).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, resources {:?}, got \
             {described}",
            resource_states(&router, case, region, &stack_name).await
        );

        let outputs = outputs_of(&described);
        let published = |key: &str| {
            outputs
                .get(key)
                .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {described}"))
                .clone()
        };
        let version = published("VersionRef");
        let environment = published("EnvRef");
        assert_eq!(
            published("AppRef"),
            application,
            "case {case:?}: the stack must create the application its template declares, got \
             {described}"
        );

        // The application holds exactly the one version the stack created, under the label
        // CloudFormation decided for it and carrying the bundle the template named.
        let versions = elasticbeanstalk(
            &router,
            case,
            region,
            "DescribeApplicationVersions",
            &[("ApplicationName", &application)],
        )
        .await;
        assert_eq!(
            elements(&versions, "VersionLabel"),
            vec![version.clone()],
            "case {case:?}: the application must hold exactly the version the stack created, got \
             {versions}"
        );
        assert_ne!(
            version, SAMPLE_APPLICATION,
            "case {case:?}: the version the stack created is the client's own, never the sample \
             application, got {versions}"
        );
        assert_eq!(
            opt_element(&versions, "S3Key").as_deref(),
            Some(key.as_str()),
            "case {case:?}: the version must carry the source bundle the template declared, got \
             {versions}"
        );

        // The environment runs that version, and reports the status that service documents as
        // available to be acted on.
        let environments = elasticbeanstalk(
            &router,
            case,
            region,
            "DescribeEnvironments",
            &[("ApplicationName", &application)],
        )
        .await;
        for (member, expected) in [
            ("EnvironmentName", environment.clone()),
            ("VersionLabel", version.clone()),
            ("SolutionStackName", row.solution_stack.clone()),
            ("Status", ENVIRONMENT_READY.to_string()),
        ] {
            assert_eq!(
                opt_element(&environments, member),
                Some(expected.clone()),
                "case {case:?}: expected the environment's {member} to be {expected:?}, got \
                 {environments}"
            );
        }

        if !row.enhanced() {
            continue;
        }
        // And for an environment reporting enhanced health, that report settles on an answer
        // the deploy loop accepts.
        let health = settled_health(&router, case, region, &environment).await;
        assert_eq!(
            opt_element(&health, "EnvironmentName").as_deref(),
            Some(environment.as_str()),
            "case {case:?}: the health report must be about the environment asked for, got \
             {health}"
        );
        // The per-instance report covers the instances the environment really runs, so a
        // client reading either report sees the environment the stack created running.
        let instances = elasticbeanstalk(
            &router,
            case,
            region,
            "DescribeInstancesHealth",
            &[
                ("EnvironmentName", &environment),
                ("AttributeNames.member.1", "All"),
            ],
        )
        .await;
        assert!(
            !elements(&instances, "InstanceId").is_empty(),
            "case {case:?}: a settled environment runs the instances its health report counts, \
             got {instances}"
        );
    }
}
