// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP cover for the AMIs a DISTRIBUTION configuration's targets get.
//!
//! Every case drives the real wire path (the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers) with the emulator's own Amazon
//! EC2 mounted beside imagebuilder on one engine, exactly the way the assembled emulator runs
//! them — because an AMI a distribution creates is EC2's resource, so every AMI asserted here is
//! read back out of EC2 through the endpoint of the Region it was distributed to.
//!
//! THE RULE: each entry of a distribution configuration "defines how output images are
//! distributed in one target Amazon Web Services Region", and an image's output resources are
//! "the Amazon EC2 AMIs created by this image. The list contains one entry per AMI, including
//! copies that distribution created in each target Amazon Web Services Region and account"
//! (`smithy_query(query="shape",shape="OutputResources")`). So a build that reaches its
//! available status reports one AMI per Region it produced one in — the Region the build ran in
//! and every other target Region its configuration names — each with that Region's own AMI id,
//! the name that entry's `amiDistributionConfiguration` resolves to (its
//! `{{ imagebuilder:buildDate }}` tag expanded) and the `amiTags` that entry asked for, and each
//! of those AMIs is one EC2 holds in that Region on a snapshot of its own.
//!
//! The rows below span what that rule generalises over: how many target Regions a configuration
//! names, which of them is the build's own Region (first, last, or named by no entry at all),
//! and what each entry configures about its AMI — a name, a description, tags, or nothing
//! beyond its target.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The Region every imagebuilder call is signed for, which is the Region every build of these
/// cases runs in.
const BUILD_REGION: &str = "us-west-2";

/// How long a case waits for a condition it polls for before giving up. Generous: a build passes
/// through several stages, each of its own span, and what a case asserts is the CONDITION it
/// polls for, never how fast the host reached it.
const CONDITION_DEADLINE: Duration = Duration::from_secs(120);

/// How long a case waits between two reads while polling for that condition.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The dynamic tag an output AMI's name carries, which the AMI a build produces has expanded:
/// "the name must include the `{{ imagebuilder:buildDate }}` dynamic tag so that each build
/// produces a uniquely named AMI" (`AmiDistributionConfiguration`'s `name`).
const BUILD_DATE_TAG: &str = "{{ imagebuilder:buildDate }}";

/// The tag Image Builder files the ARN of the build that produced a resource under, and the tag
/// it marks a resource it created itself with — two of the keys the service reserves.
const EC2_IMAGE_BUILDER_ARN_TAG: &str = "Ec2ImageBuilderArn";

/// See [`EC2_IMAGE_BUILDER_ARN_TAG`].
const CREATED_BY_TAG: &str = "CreatedBy";

/// The value that tag carries: this service, under the name AWS publishes it as.
const CREATED_BY_VALUE: &str = "EC2 Image Builder";

/// The status a build reports once it has run every stage, and the status the modelled
/// `Ami`'s state reports for an AMI EC2 can launch.
const AVAILABLE_STATUS: &str = "AVAILABLE";

/// The state EC2 reports for an AMI it has finished registering (`ec2:Image`'s `State`).
const EC2_IMAGE_AVAILABLE: &str = "available";

/// The state EC2 reports for a snapshot that holds its source's data (`ec2:Snapshot`'s
/// `State`).
const EC2_SNAPSHOT_COMPLETED: &str = "completed";

/// The root device type an AMI created from an Amazon EBS-backed instance reports.
const EBS_ROOT_DEVICE_TYPE: &str = "ebs";

/// A build component document: one `build` phase, which is all a recipe these cases reference
/// needs.
const BUILD_DOCUMENT: &str = concat!(
    "name: HelloWorld\n",
    "schemaVersion: 1.0\n",
    "phases:\n",
    "  - name: build\n",
    "    steps:\n",
    "      - name: Greet\n",
    "        action: ExecuteBash\n",
    "        inputs:\n",
    "          commands:\n",
    "            - echo hello\n",
);

/// One entry of a case's distribution configuration: the target Region it names, and what it
/// configures about the AMI distributed there.
struct Entry {
    /// "The target Region" (`Distribution`'s `region`).
    region: &'static str,
    /// The name template the entry's `amiDistributionConfiguration` configures, and `None` for
    /// an entry that configures none — "if you don't specify a name, Image Builder names the
    /// output AMI with the image name followed by the build timestamp".
    name: Option<&'static str>,
    /// "The description to apply to the distributed AMI", when the entry configures one.
    description: Option<&'static str>,
    /// "The tags to apply to AMIs distributed to this Region" (`amiTags`).
    tags: &'static [(&'static str, &'static str)],
}

/// One case: the entries of its distribution configuration.
struct Row {
    /// The case name every assertion of the row names.
    case: &'static str,
    /// The entries, in the order the configuration carries them.
    entries: &'static [Entry],
}

/// One case's build, once it has been queued: the row it belongs to, the name of the image it
/// builds, the pipeline that queued it and the build version ARN it was queued as.
struct Queued<'row> {
    /// The row this build belongs to.
    row: &'row Row,
    /// The name of the image the build produces, which its default AMI name carries.
    image_name: String,
    /// The pipeline whose run queued it, whose listing reports it.
    pipeline: String,
    /// The build version the run queued.
    build: String,
}

/// One emulator: imagebuilder and Amazon EC2 on a single shared engine behind the production
/// router — what `build_router` assembles, narrowed to the two services under test.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// An EC2 client addressed to `region` over the router's own in-process callback: no socket is
/// opened and nothing leaves the process, and the endpoint below is only the address that
/// transport routes on.
fn ec2_client(router: &MultiServiceRouter, region: &str) -> ::aws_sdk_ec2::Client {
    let callback = EmbeddedEmulator::from_router(router.clone());
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

/// A request signed for `imagebuilder` in [`BUILD_REGION`]: the signal the router routes on and
/// the handlers read the Region from.
fn request(method: &str, uri: &str, body: Option<&Value>) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("imagebuilder.{BUILD_REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{BUILD_REGION}/\
                 imagebuilder/aws4_request, SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status and parsed body of one imagebuilder call.
async fn call(
    method: &str,
    uri: &str,
    body: Option<&Value>,
    router: &MultiServiceRouter,
) -> (u16, Value) {
    let response = router.dispatch(request(method, uri, body)).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, parsed)
}

/// Assert the call succeeded and answer its body.
fn assert_ok(case: &str, status: u16, body: Value) -> Value {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {body}"
    );
    body
}

/// Read `name` out of an answer, panicking with the case when it is absent.
fn text(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected text in {name} of {body}"))
        .to_string()
}

/// `CreateComponent` for `name`, answering its build version ARN.
async fn create_component(router: &MultiServiceRouter, name: &str) -> String {
    let body = json!({
        "name": name,
        "semanticVersion": "1.0.0",
        "platform": "Linux",
        "clientToken": format!("component-{name}"),
        "data": BUILD_DOCUMENT,
    });
    let case = format!("create the component {name}");
    let (status, answer) = call("PUT", "/CreateComponent", Some(&body), router).await;
    let answer = assert_ok(&case, status, answer);
    text(&case, &answer, "componentBuildVersionArn")
}

/// `CreateInfrastructureConfiguration` for `name`, answering its ARN.
async fn create_configuration(router: &MultiServiceRouter, name: &str) -> String {
    let body = json!({
        "name": name,
        "clientToken": format!("configuration-{name}"),
        "instanceProfileName": "EC2InstanceProfileForImageBuilder",
    });
    let case = format!("create the infrastructure configuration {name}");
    let (status, answer) =
        call("PUT", "/CreateInfrastructureConfiguration", Some(&body), router).await;
    let answer = assert_ok(&case, status, answer);
    text(&case, &answer, "infrastructureConfigurationArn")
}

/// One Amazon-published Amazon EBS-backed image the account's own catalog holds, read from EC2
/// rather than written here: the published images a fresh account already has are the ones it
/// can build from.
async fn published_base_image(router: &MultiServiceRouter) -> String {
    let answered = ec2_client(router, BUILD_REGION)
        .describe_images()
        .owners("amazon")
        .send()
        .await
        .expect("ec2:DescribeImages answers");
    answered
        .images()
        .iter()
        .find(|image| {
            image.root_device_type().map(|value| value.as_str()) == Some(EBS_ROOT_DEVICE_TYPE)
        })
        .and_then(|image| image.image_id())
        .expect("the account's catalog holds an Amazon EBS-backed published image")
        .to_string()
}

/// `CreateImageRecipe` for `name` over `base_image`, answering the recipe's ARN.
async fn create_recipe(
    router: &MultiServiceRouter,
    name: &str,
    base_image: &str,
    component_arn: &str,
) -> String {
    let body = json!({
        "name": name,
        "semanticVersion": "1.0.0",
        "parentImage": base_image,
        "clientToken": format!("recipe-{name}"),
        "components": [{ "componentArn": component_arn }],
    });
    let case = format!("create the image recipe {name}");
    let (status, answer) = call("PUT", "/CreateImageRecipe", Some(&body), router).await;
    let answer = assert_ok(&case, status, answer);
    text(&case, &answer, "imageRecipeArn")
}

/// `CreateDistributionConfiguration` for `name` over `entries`, answering its ARN.
async fn create_distribution(
    router: &MultiServiceRouter,
    name: &str,
    entries: &[Entry],
) -> String {
    let distributions: Vec<Value> = entries
        .iter()
        .map(|entry| {
            let mut settings = serde_json::Map::new();
            if let Some(configured) = entry.name {
                settings.insert("name".to_string(), json!(configured));
            }
            if let Some(description) = entry.description {
                settings.insert("description".to_string(), json!(description));
            }
            if !entry.tags.is_empty() {
                let tags: BTreeMap<&str, &str> = entry.tags.iter().copied().collect();
                settings.insert("amiTags".to_string(), json!(tags));
            }
            json!({
                "region": entry.region,
                "amiDistributionConfiguration": Value::Object(settings),
            })
        })
        .collect();
    let body = json!({
        "name": name,
        "clientToken": format!("distribution-{name}"),
        "distributions": distributions,
    });
    let case = format!("create the distribution configuration {name}");
    let (status, answer) =
        call("PUT", "/CreateDistributionConfiguration", Some(&body), router).await;
    let answer = assert_ok(&case, status, answer);
    text(&case, &answer, "distributionConfigurationArn")
}

/// `CreateImagePipeline` for `name` over the recipe, infrastructure and distribution
/// configurations, answering the pipeline's ARN.
async fn create_pipeline(
    router: &MultiServiceRouter,
    name: &str,
    recipe: &str,
    configuration: &str,
    distribution: &str,
) -> String {
    let body = json!({
        "name": name,
        "clientToken": format!("pipeline-{name}"),
        "imageRecipeArn": recipe,
        "infrastructureConfigurationArn": configuration,
        "distributionConfigurationArn": distribution,
    });
    let case = format!("create the pipeline {name}");
    let (status, answer) = call("PUT", "/CreateImagePipeline", Some(&body), router).await;
    let answer = assert_ok(&case, status, answer);
    text(&case, &answer, "imagePipelineArn")
}

/// `StartImagePipelineExecution` for `arn`, answering the build version ARN it queued.
async fn start_pipeline(router: &MultiServiceRouter, arn: &str, token: &str) -> String {
    let body = json!({ "imagePipelineArn": arn, "clientToken": token });
    let case = format!("start the pipeline {arn}");
    let (status, answer) =
        call("PUT", "/StartImagePipelineExecution", Some(&body), router).await;
    let answer = assert_ok(&case, status, answer);
    text(&case, &answer, "imageBuildVersionArn")
}

/// The `amis` of one answered image, keyed by the Region each one reports.
fn amis_by_region(image: &Value) -> BTreeMap<String, Value> {
    image
        .get("outputResources")
        .and_then(|resources| resources.get("amis"))
        .and_then(Value::as_array)
        .map(|amis| {
            amis.iter()
                .filter_map(|ami| {
                    Some((
                        ami.get("region")?.as_str()?.to_string(),
                        ami.clone(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Read the build version `reference` until it reports an AMI for every Region in `expected`,
/// and answer those AMIs keyed by Region.
///
/// A build reports what it produced only once it has reached its available status, and the AMI
/// of each target Region is one EC2 registers there, so the read is repeated until every target
/// is reported — polling for the CONDITION, never waiting out a fixed time and never asserting
/// how fast the host got there.
async fn poll_for_output_amis(
    router: &MultiServiceRouter,
    case: &str,
    reference: &str,
    expected: &BTreeSet<String>,
) -> BTreeMap<String, Value> {
    let uri = format!(
        "/GetImage?imageBuildVersionArn={}",
        percent_encoding::utf8_percent_encode(reference, percent_encoding::NON_ALPHANUMERIC)
    );
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let (status, answer) = call("GET", &uri, None, router).await;
        let answer = assert_ok(case, status, answer);
        let image = answer
            .get("image")
            .unwrap_or_else(|| panic!("case {case:?}: expected an image member in {answer}"))
            .clone();
        let amis = amis_by_region(&image);
        if amis.keys().cloned().collect::<BTreeSet<String>>() == *expected {
            let status = image
                .get("state")
                .and_then(|state| state.get("status"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                status, AVAILABLE_STATUS,
                "case {case:?}: a build that produced its AMIs is {AVAILABLE_STATUS}, got \
                 {status:?} in {image}"
            );
            return amis;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected an output AMI in each of {expected:?} before the deadline, \
             last read {image}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `outputResources.amis` the pipeline listing reports for the build version `reference`,
/// keyed by Region.
async fn listed_output_amis(
    router: &MultiServiceRouter,
    case: &str,
    pipeline: &str,
    reference: &str,
) -> BTreeMap<String, Value> {
    let body = json!({ "imagePipelineArn": pipeline });
    let (status, answer) = call("POST", "/ListImagePipelineImages", Some(&body), router).await;
    let answer = assert_ok(case, status, answer);
    let listed = answer
        .get("imageSummaryList")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let summary = listed
        .iter()
        .find(|summary| summary.get("arn").and_then(Value::as_str) == Some(reference))
        .unwrap_or_else(|| panic!("case {case:?}: expected {reference} among {answer}"));
    amis_by_region(summary)
}

/// What EC2 answers for the AMI `image_id` through `region`'s own endpoint.
async fn described_image(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    image_id: &str,
) -> ::aws_sdk_ec2::types::Image {
    let answered = ec2_client(router, region)
        .describe_images()
        .image_ids(image_id)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: ec2:DescribeImages answers in {region}: {error:?}")
        });
    answered
        .images()
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: EC2 holds {image_id} in {region}"))
        .clone()
}

/// The tags one image carries, as a map.
fn tags_of(image: &::aws_sdk_ec2::types::Image) -> BTreeMap<String, String> {
    image
        .tags()
        .iter()
        .filter_map(|tag| Some((tag.key()?.to_string(), tag.value()?.to_string())))
        .collect()
}

/// Read the snapshot `snapshot_id` through `region`'s endpoint until it reports the state a
/// snapshot that holds its source's data is in, polling for that CONDITION.
async fn poll_for_completed_snapshot(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    snapshot_id: &str,
) {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let answered = ec2_client(router, region)
            .describe_snapshots()
            .snapshot_ids(snapshot_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: ec2:DescribeSnapshots answers in {region}: {error:?}")
            });
        let state = answered
            .snapshots()
            .first()
            .and_then(|snapshot| snapshot.state())
            .map(|state| state.as_str().to_string());
        if state.as_deref() == Some(EC2_SNAPSHOT_COMPLETED) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the snapshot {snapshot_id} of {region} to reach \
             {EC2_SNAPSHOT_COMPLETED} before the deadline, last read {state:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a build reports one output AMI per Region it produced one in — the Region it ran in and
/// every other target Region its distribution configuration names — each with that Region's own
/// AMI id, the name that target's entry resolves to and the tags that entry asked for, and each
/// of those AMIs is one EC2 holds in that Region on a completed snapshot.
#[tokio::test]
async fn a_build_reports_one_output_ami_per_target_region_of_its_distribution() {
    let router = emulator();
    let component = create_component(&router, "greet").await;
    let configuration = create_configuration(&router, "build-infra").await;
    let base_image = published_base_image(&router).await;

    let rows: &[Row] = &[
        Row {
            case: "two target Regions, the build's own named first",
            entries: &[
                Entry {
                    region: BUILD_REGION,
                    name: Some("golden-0-us-west-2-{{ imagebuilder:buildDate }}"),
                    description: None,
                    tags: &[("Channel", "golden")],
                },
                Entry {
                    region: "us-east-2",
                    name: Some("golden-0-us-east-2-{{ imagebuilder:buildDate }}"),
                    description: Some("the copy of the golden image in us-east-2"),
                    tags: &[("DistributionRegion", "us-east-2"), ("Channel", "golden")],
                },
            ],
        },
        Row {
            case: "three target Regions, the build's own named last and configuring nothing",
            entries: &[
                Entry {
                    region: "eu-west-1",
                    name: Some("golden-1-eu-west-1-{{ imagebuilder:buildDate }}"),
                    description: None,
                    tags: &[("DistributionRegion", "eu-west-1")],
                },
                Entry {
                    region: "ap-southeast-2",
                    name: Some("golden-1-ap-southeast-2-{{imagebuilder:buildDate}}"),
                    description: Some("the copy of the golden image in ap-southeast-2"),
                    tags: &[],
                },
                Entry {
                    region: BUILD_REGION,
                    name: None,
                    description: None,
                    tags: &[],
                },
            ],
        },
        Row {
            case: "a configuration that names no entry for the build Region",
            entries: &[Entry {
                region: "us-east-1",
                name: Some("golden-2-us-east-1-{{ imagebuilder:buildDate }}"),
                description: None,
                tags: &[("DistributionRegion", "us-east-1")],
            }],
        },
        Row {
            case: "the build Region as the only target",
            entries: &[Entry {
                region: BUILD_REGION,
                name: Some("golden-3-us-west-2-{{ imagebuilder:buildDate }}"),
                description: Some("the golden image of the build Region"),
                tags: &[("Channel", "golden")],
            }],
        },
    ];

    // Every build is queued first and polled for afterwards: the builds are independent, so
    // nothing is served by running them one after another.
    let mut queued: Vec<Queued<'_>> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let name = format!("distributed-image-{index}");
        let recipe = create_recipe(&router, &name, &base_image, &component).await;
        let distribution = create_distribution(&router, &name, row.entries).await;
        let pipeline =
            create_pipeline(&router, &name, &recipe, &configuration, &distribution).await;
        let build = start_pipeline(&router, &pipeline, &format!("start-{name}")).await;
        queued.push(Queued {
            row,
            image_name: name,
            pipeline,
            build,
        });
    }

    for Queued {
        row,
        image_name,
        pipeline,
        build,
    } in &queued
    {
        let case = row.case;
        // The Regions an AMI is expected in: every target the configuration names, and the
        // Region the build ran in, which registers the image the build made of its instance
        // whether or not an entry names that Region.
        let mut expected: BTreeSet<String> = row
            .entries
            .iter()
            .map(|entry| entry.region.to_string())
            .collect();
        expected.insert(BUILD_REGION.to_string());

        let amis = poll_for_output_amis(&router, case, build, &expected).await;
        let ids: BTreeSet<String> = amis
            .values()
            .filter_map(|ami| ami.get("image").and_then(Value::as_str))
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            ids.len(),
            expected.len(),
            "case {case:?}: expected one AMI id per target Region, all distinct, got {amis:?}"
        );
        // The same set is what the pipeline's own listing reports for this build, so two reads
        // of one build cannot disagree about what it distributed.
        let listed = listed_output_amis(&router, case, pipeline, build).await;
        assert_eq!(
            listed, amis,
            "case {case:?}: expected the pipeline listing to report the AMIs the read reports"
        );

        for region in &expected {
            let ami = &amis[region];
            let image_id = text(case, ami, "image");
            let reported_name = text(case, ami, "name");
            assert_eq!(
                ami.get("state")
                    .and_then(|state| state.get("status"))
                    .and_then(Value::as_str),
                Some(AVAILABLE_STATUS),
                "case {case:?}: expected the AMI of {region} to be {AVAILABLE_STATUS}, got {ami}"
            );
            assert_eq!(
                ami.get("accountId").and_then(Value::as_str),
                Some(::engine::EMULATOR_ACCOUNT_ID),
                "case {case:?}: expected the AMI of {region} to be owned by this account, got \
                 {ami}"
            );

            // The name the entry of this target configured, with its build-date tag expanded —
            // and the documented default name for a target that configured none.
            let entry = row.entries.iter().find(|entry| entry.region == *region);
            match entry.and_then(|entry| entry.name) {
                Some(template) => {
                    let (prefix, _) = template
                        .split_once('{')
                        .expect("every configured name of these cases carries the dynamic tag");
                    assert!(
                        reported_name.starts_with(prefix)
                            && !reported_name.contains('{')
                            && reported_name != template,
                        "case {case:?}: expected the AMI of {region} to carry {template:?} with \
                         its build-date tag expanded, got {reported_name:?}"
                    );
                }
                None => assert!(
                    reported_name.starts_with(&format!("{image_name} "))
                        && !reported_name.contains(BUILD_DATE_TAG),
                    "case {case:?}: expected the AMI of {region} to be named after the image and \
                     its build timestamp, got {reported_name:?}"
                ),
            }

            // The AMI is EC2's own resource in that Region, and what the image reports about it
            // is what EC2 answers for it.
            let described = described_image(&router, case, region, &image_id).await;
            assert_eq!(
                described.name(),
                Some(reported_name.as_str()),
                "case {case:?}: expected EC2 in {region} to hold the AMI under the name the \
                 image reports, got {described:?}"
            );
            assert_eq!(
                described.state().map(|state| state.as_str()),
                Some(EC2_IMAGE_AVAILABLE),
                "case {case:?}: expected the AMI of {region} to be registered, got {described:?}"
            );
            assert_eq!(
                ami.get("description").and_then(Value::as_str),
                entry.and_then(|entry| entry.description),
                "case {case:?}: expected the description the entry of {region} configured, got \
                 {ami}"
            );

            // The tags: the two the service applies to what it creates, and every tag the entry
            // of this target asked for.
            let tags = tags_of(&described);
            assert_eq!(
                tags.get(EC2_IMAGE_BUILDER_ARN_TAG).map(String::as_str),
                Some(build.as_str()),
                "case {case:?}: expected the build version ARN in the service's own tag on the \
                 AMI of {region}, got {tags:?}"
            );
            assert_eq!(
                tags.get(CREATED_BY_TAG).map(String::as_str),
                Some(CREATED_BY_VALUE),
                "case {case:?}: expected the service's own creator tag on the AMI of {region}, \
                 got {tags:?}"
            );
            for (key, value) in entry.map(|entry| entry.tags).unwrap_or_default() {
                assert_eq!(
                    tags.get(*key).map(String::as_str),
                    Some(*value),
                    "case {case:?}: expected the tag {key} the entry of {region} asked for, got \
                     {tags:?}"
                );
            }

            // Each AMI restores its root device from a snapshot of its own Region, which holds
            // that AMI's data once EC2 has finished copying it.
            let root = described
                .block_device_mappings()
                .iter()
                .find(|mapping| mapping.device_name() == described.root_device_name())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a root device mapping in {described:?}")
                });
            let snapshot_id = root
                .ebs()
                .and_then(|ebs| ebs.snapshot_id())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a snapshot behind the root device of \
                            {described:?}")
                });
            poll_for_completed_snapshot(&router, case, region, snapshot_id).await;
        }

        // The AMI of a target Region other than the build's is a COPY of the build Region's,
        // which is what records that Region's AMI as the one it was distributed from.
        let home = text(case, &amis[BUILD_REGION], "image");
        for region in expected.iter().filter(|region| *region != BUILD_REGION) {
            let image_id = text(case, &amis[region], "image");
            let described = described_image(&router, case, region, &image_id).await;
            assert_eq!(
                (described.source_image_id(), described.source_image_region()),
                (Some(home.as_str()), Some(BUILD_REGION)),
                "case {case:?}: expected the AMI of {region} to be a copy of the build Region's, \
                 got {described:?}"
            );
        }
    }
}
