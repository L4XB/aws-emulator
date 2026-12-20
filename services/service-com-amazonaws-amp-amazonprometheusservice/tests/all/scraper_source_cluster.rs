// SPDX-License-Identifier: CC0-1.0

//! The CLUSTER a scraper's SOURCE names, end to end over HTTP: `CreateScraper` resolves
//! `source.eksConfiguration.clusterArn` against the service that OWNS clusters (Amazon EKS)
//! and refuses a request naming one the account does not have with the modelled
//! `ValidationException` (400), carrying the sentence Amazon EKS answered about that
//! cluster.
//!
//! A cluster is not a resource of this service: a client creates it with
//! `eks:CreateCluster` and then names it by ARN in `EksConfiguration$clusterArn`, whose
//! target `ClusterArn` is modelled `@arnReference(type: "AWS::EKS::Cluster")`. So this
//! suite mounts aps BESIDE Amazon EKS and Amazon EC2 on one engine — the way the assembled
//! emulator mounts them — creates every cluster through Amazon EKS's own API, reads the
//! account's subnets from Amazon EC2's, and drives the create against both the clusters
//! Amazon EKS holds and ARNs it holds no cluster of. The sibling of
//! [`crate::scraper_source_subnets`], which drives the same `source`'s SUBNETS against the
//! service that owns those.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_amp_amazonprometheusservice::state::VALIDATION_REASON;
use service_com_amazonaws_amp_amazonprometheusservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::scraper_creation::{
    dataset_destination_json, eks_source_json, workspace_destination_json,
};
use crate::scraper_update::scrape_configuration_json;

/// The Region every aps call below is signed for.
const REGION: &str = "us-west-2";

/// A Region of the account OTHER than [`REGION`]: a cluster name identifies a cluster
/// within ONE Region, so a cluster here is not the cluster of the same name anywhere else.
const OTHER_REGION: &str = "eu-west-1";

/// The IAM role every Amazon EKS cluster below is created with. No IAM is mounted beside
/// the three services, so nothing resolves it; it is there because `CreateCluster` requires
/// the member, and it is a well-formed role ARN of this account.
fn cluster_role() -> String {
    format!(
        "arn:aws:iam::{}:role/eksClusterRole",
        engine::emulator_account_id()
    )
}

/// How long this suite waits for a cluster deletion Amazon EKS ACCEPTED to finish: far
/// above the span EKS owes that removal, so the deadline is reached only when the removal
/// is not coming at all rather than when the host is slow.
const CLUSTER_REMOVAL_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll loop below waits between two looks at the cluster, a fraction of the
/// span it is waiting out: the loop ends on the CONDITION, never on a span.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One aps response, as this suite reads it.
#[derive(Debug)]
struct Reply {
    status: u16,
    headers: http::HeaderMap,
    body: Value,
}

impl Reply {
    /// The error code a modelled failure renders as the JSON envelope's `__type`.
    fn error_code(&self) -> String {
        self.body["__type"]
            .as_str()
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The refusal's message, as the wire carries it.
    fn message(&self) -> String {
        self.body["message"].as_str().unwrap_or_default().to_string()
    }
}

/// A router carrying this service BESIDE Amazon EKS and Amazon EC2 over ONE engine, so each
/// test starts from an empty store and the clusters a request names are the ones the owner
/// of clusters really holds.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_eks_awswesleyfrontend::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// Dispatch one aps request, signed (unverified — authentication is off here) for
/// [`REGION`].
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &str) -> Reply {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("aps.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/aps/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_owned()))
        .expect("a well-formed test request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Reply {
        status,
        headers,
        body,
    }
}

/// `POST /scrapers`, the binding the model gives `CreateScraper`.
async fn create_scraper(router: &MultiServiceRouter, body: &Value) -> Reply {
    call(router, "POST", "/scrapers", &body.to_string()).await
}

/// The `scraperId`s `ListScrapers` reports — what a refused create must leave unchanged.
async fn listed_scrapers(router: &MultiServiceRouter) -> Vec<String> {
    let reply = call(router, "GET", "/scrapers", "").await;
    assert_eq!(reply.status, 200, "ListScrapers must answer 200, got {reply:?}");
    reply.body["scrapers"]
        .as_array()
        .map(|scrapers| {
            scrapers
                .iter()
                .map(|scraper| scraper["scraperId"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// One workspace of this service, created through `CreateWorkspace`: the ARN an
/// `ampConfiguration` destination names.
async fn create_workspace(router: &MultiServiceRouter) -> String {
    let reply = call(router, "POST", "/workspaces", "{}").await;
    assert_eq!(
        reply.status, 202,
        "the destination workspace must be creatable, got {reply:?}"
    );
    reply.body["arn"].as_str().unwrap_or_default().to_string()
}

/// An Amazon EKS client for `region` over the in-process callback this router routes on: no
/// socket is opened, and the endpoint URL is only the address that transport routes by.
///
/// The very seam this service's own cluster resolution reaches Amazon EKS through, so a
/// cluster this suite creates is created exactly where a create will look for it.
fn eks(router: &MultiServiceRouter, region: &str) -> ::aws_sdk_eks::Client {
    let callback = ::smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
    let config = ::aws_sdk_eks::Config::builder()
        .behavior_version(::aws_sdk_eks::config::BehaviorVersion::latest())
        .region(::aws_sdk_eks::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://eks.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_eks::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_eks::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_eks::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_eks::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_eks::Client::from_conf(config)
}

/// An Amazon EC2 client over the same seam: the service that owns subnets, asked for the
/// ones the account has.
fn ec2(router: &MultiServiceRouter, region: &str) -> ::aws_sdk_ec2::Client {
    let callback = ::smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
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

/// `count` subnets the ACCOUNT has in `region`, one per Availability Zone, as Amazon EC2
/// reports them — never written out here: a suite that needs a subnet id asks the owner for
/// one.
async fn account_subnets(router: &MultiServiceRouter, region: &str, count: usize) -> Vec<String> {
    let described = ec2(router, region)
        .describe_subnets()
        .send()
        .await
        .expect("EC2 must report the account's subnets");
    let mut reported: Vec<(String, String)> = described
        .subnets()
        .iter()
        .filter_map(|subnet| {
            Some((
                subnet.availability_zone()?.to_string(),
                subnet.subnet_id()?.to_string(),
            ))
        })
        .collect();
    reported.sort();
    assert!(
        reported.len() >= count,
        "the account must have at least {count} subnets in {region}, got {reported:?}"
    );
    reported
        .into_iter()
        .take(count)
        .map(|(_, subnet_id)| subnet_id)
        .collect()
}

/// Create one Amazon EKS cluster named `name` in `region`, through Amazon EKS's own API: the
/// cluster exists because the owner of clusters created it.
///
/// "You must specify at least two subnets that are in different Availability Zones", so the
/// two the account has are what it is placed in.
async fn create_cluster(router: &MultiServiceRouter, region: &str, name: &str) {
    let subnets = account_subnets(router, region, 2).await;
    eks(router, region)
        .create_cluster()
        .name(name)
        .role_arn(cluster_role())
        .resources_vpc_config(
            ::aws_sdk_eks::types::VpcConfigRequest::builder()
                .set_subnet_ids(Some(subnets))
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("Amazon EKS must create the cluster {name:?}: {error:?}"));
}

/// Delete the cluster `name` through Amazon EKS's own API and wait until EKS reports it
/// ABSENT.
///
/// `DeleteCluster` ACCEPTS a deletion rather than completing one — EKS keeps answering for
/// the cluster in its `DELETING` status until the clock finishes it — so this LOOKS AGAIN
/// until EKS answers its own not-found, never waits out a span.
async fn delete_cluster(router: &MultiServiceRouter, region: &str, name: &str) {
    eks(router, region)
        .delete_cluster()
        .name(name)
        .send()
        .await
        .unwrap_or_else(|error| panic!("Amazon EKS must delete the cluster {name:?}: {error:?}"));
    let deadline = Instant::now() + CLUSTER_REMOVAL_DEADLINE;
    loop {
        if eks(router, region)
            .describe_cluster()
            .name(name)
            .send()
            .await
            .is_err()
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "Amazon EKS must finish the deletion of the cluster {name:?} it accepted"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What Amazon EKS itself answers about the cluster `name` in `region`: the error code, the
/// HTTP status and the sentence it states — read from the owner of clusters rather than
/// written out here, so the assertions below compare what aps carried through against what
/// Amazon EKS really said.
async fn eks_cluster_answer(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
) -> (String, u16, String) {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    let error = eks(router, region)
        .describe_cluster()
        .name(name)
        .send()
        .await
        .expect_err("Amazon EKS must refuse a name it holds no cluster of");
    let status = error
        .raw_response()
        .map(|response| response.status().as_u16())
        .expect("Amazon EKS's answer must carry a status");
    let service_error = error.as_service_error();
    (
        service_error
            .and_then(ProvideErrorMetadata::code)
            .unwrap_or_default()
            .to_string(),
        status,
        service_error
            .and_then(ProvideErrorMetadata::message)
            .unwrap_or_default()
            .to_string(),
    )
}

/// A `CreateScraper` body: a base-64 `scrapeConfiguration`, the `source` given and the
/// `destination` given.
fn create_body(source: Value, destination: Value) -> Value {
    json!({
        "scrapeConfiguration": scrape_configuration_json("global:\n  scrape_interval: 30s\n"),
        "source": source,
        "destination": destination,
    })
}

/// A VPC source — the `Source` union's other variant, which names security groups and
/// subnets and NO cluster at all.
fn vpc_source(subnets: &[String]) -> Value {
    json!({
        "vpcConfiguration": {
            "securityGroupIds": ["sg-0123456789abcdef0"],
            "subnetIds": subnets,
        },
    })
}

/// An EKS source naming the cluster `cluster` of `region` and the subnets `subnets`, as
/// `EksConfiguration` models it.
fn eks_source(region: &str, cluster: &str, subnets: &[String]) -> Value {
    let ids: Vec<&str> = subnets.iter().map(String::as_str).collect();
    eks_source_json(region, cluster, &ids, &[])
}

// ---------------------------------------------------------------------------
// Rule: `CreateScraper` resolves the cluster its `source` names against the service that
// OWNS clusters, in the Region that ARN names, and refuses a request naming a cluster that
// service holds none of with the modelled `ValidationException` (400) — carrying the
// sentence Amazon EKS answered about that cluster, verbatim, inside the envelope naming the
// relayed call. The request is judged on its own `source`, so the refusal does not depend on
// whether the `destination` resolves, and nothing is stored.
// Source: `CreateScraper$source` (`EksConfiguration$clusterArn`, target `ClusterArn`,
// `@arnReference(type: "AWS::EKS::Cluster")`), Amazon EKS's own `DescribeCluster`, and
// `services/common/src/network.rs` (the owner of a resource is the one answer to whether the
// account has it).
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_source_cluster_the_account_does_not_have_is_refused_and_stores_nothing() {
    let router = emulator();
    let subnets = account_subnets(&router, REGION, 2).await;

    // A cluster the account HAD in this Region and deleted: the same name, no longer held.
    create_cluster(&router, REGION, "retired").await;
    delete_cluster(&router, REGION, "retired").await;
    // A cluster of ANOTHER Region: held there, and so not one an ARN of this Region names.
    create_cluster(&router, OTHER_REGION, "elsewhere").await;
    // A cluster whose name differs from the one a row below names only in case.
    create_cluster(&router, REGION, "metrics").await;

    let workspace_arn = create_workspace(&router).await;
    let resolving = workspace_destination_json(&workspace_arn);
    let absent_workspace = workspace_destination_json(&format!(
        "arn:aws:aps:{REGION}:{}:workspace/ws-00000000-0000-0000-0000-000000000000",
        engine::emulator_account_id()
    ));

    // Rows differ along what the rule generalises over: WHY the ARN resolves to no cluster
    // (a name never created, a cluster that was deleted, a cluster of another Region, a
    // name differing only in case from one that is held, a name at the longest form EKS
    // admits), the Region the ARN names, and whether the destination resolves.
    let cases: Vec<(&str, &str, String, Value)> = vec![
        (
            "a cluster name never created",
            REGION,
            "absent-collector".to_string(),
            resolving.clone(),
        ),
        (
            "a cluster this Region held and lost",
            REGION,
            "retired".to_string(),
            resolving.clone(),
        ),
        (
            "a cluster of another Region, named by an ARN of this one",
            REGION,
            "elsewhere".to_string(),
            resolving.clone(),
        ),
        (
            // Cluster names are case-sensitive, so this is another cluster than the
            // `metrics` the account has.
            "a name differing only in case from a cluster the account has",
            REGION,
            "Metrics".to_string(),
            resolving.clone(),
        ),
        (
            // `ClusterName` is `len 1..100` (smithy_query: shape `ClusterName` of the eks
            // model), so a name of exactly 100 characters is one a cluster could carry.
            "a name of the longest form a cluster can carry",
            REGION,
            "c".repeat(100),
            resolving.clone(),
        ),
        (
            "an absent cluster and a destination workspace that does not resolve either",
            REGION,
            "absent-collector".to_string(),
            absent_workspace,
        ),
        (
            "an absent cluster and a CloudWatch destination",
            REGION,
            "absent-collector".to_string(),
            dataset_destination_json(REGION, "default"),
        ),
        (
            "an absent cluster of another Region",
            OTHER_REGION,
            "absent-collector".to_string(),
            resolving.clone(),
        ),
    ];

    for (case, region, cluster, destination) in cases {
        let (code, status, sentence) = eks_cluster_answer(&router, region, &cluster).await;
        assert_eq!(
            code, "ResourceNotFoundException",
            "case {case:?}: the owner of clusters must report {cluster:?} as no cluster of \
             {region}, got {code:?}"
        );

        let reply = create_scraper(
            &router,
            &create_body(eks_source(region, &cluster, &subnets), destination),
        )
        .await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: a source naming {cluster:?} must be refused 400, got {reply:?}"
        );
        assert_eq!(
            reply.error_code(),
            "ValidationException",
            "case {case:?}: expected the modelled ValidationException, got {reply:?}"
        );
        assert_eq!(
            reply
                .headers
                .get("x-amzn-errortype")
                .and_then(|value| value.to_str().ok()),
            Some("ValidationException"),
            "case {case:?}: the wire error type must name the modelled shape, got {reply:?}"
        );
        assert_eq!(
            reply.body["reason"].as_str(),
            Some(VALIDATION_REASON),
            "case {case:?}: expected this service's validation reason, got {reply:?}"
        );
        assert!(
            reply.body["fieldList"].is_null(),
            "case {case:?}: the request is refused on what it MEANS, not on a member \
             constraint, so no fieldList is reported, got {reply:?}"
        );

        // The message is what Amazon EKS answered, carried through verbatim, then the
        // envelope naming the relayed call: the service it was made to, the status that
        // service answered with, that call's own request id and the one attempt it took.
        let head = format!("{sentence} (Service: Eks, Status Code: {status}, Request ID: ");
        let tail = ") (SDK Attempt Count: 1)";
        let message = reply.message();
        assert!(
            message.starts_with(&head),
            "case {case:?}: expected the message to start {head:?}, got {message:?}"
        );
        assert!(
            message.ends_with(tail),
            "case {case:?}: expected the message to end {tail:?}, got {message:?}"
        );

        assert_eq!(
            listed_scrapers(&router).await,
            Vec::<String>::new(),
            "case {case:?}: a refused create must store nothing"
        );
    }
}

/// The request id in the envelope belongs to the relayed CALL, so two refusals of the same
/// request never report one id — it is the one the relayed answer carried rather than
/// anything derived from the request.
#[tokio::test]
async fn each_refusal_reports_its_own_relayed_request_id() {
    let router = emulator();
    let subnets = account_subnets(&router, REGION, 2).await;
    let workspace_arn = create_workspace(&router).await;
    let body = create_body(
        eks_source(REGION, "absent-collector", &subnets),
        workspace_destination_json(&workspace_arn),
    );

    let first = create_scraper(&router, &body).await.message();
    let second = create_scraper(&router, &body).await.message();
    assert_ne!(
        first, second,
        "case \"two refusals of one request\": each relayed call reports its own request \
         id, got {first:?} twice"
    );
}

/// A `source` naming a cluster the account HAS — or naming no cluster at all — is accepted
/// (the modelled 202) and the scraper reads back through `DescribeScraper` reporting that
/// same source.
#[tokio::test]
async fn a_source_naming_a_cluster_the_account_has_is_accepted_and_reads_back() {
    let router = emulator();
    let subnets = account_subnets(&router, REGION, 2).await;
    create_cluster(&router, REGION, "collected").await;
    // The ARN is the cluster's own address, so a cluster of another Region resolves when
    // the ARN names that Region — even though the scraper itself is created in [`REGION`].
    create_cluster(&router, OTHER_REGION, "abroad").await;
    let workspace_arn = create_workspace(&router).await;

    // Rows differ along which variant of the union the source is, how many subnets it
    // carries, and which Region the cluster it names is in.
    let cases: Vec<(&str, Value, Option<String>)> = vec![
        (
            "a cluster of this Region",
            eks_source(REGION, "collected", &subnets),
            Some(format!(
                "arn:aws:eks:{REGION}:{}:cluster/collected",
                engine::emulator_account_id()
            )),
        ),
        (
            "a cluster of this Region named with one subnet",
            eks_source(REGION, "collected", &subnets[..1]),
            Some(format!(
                "arn:aws:eks:{REGION}:{}:cluster/collected",
                engine::emulator_account_id()
            )),
        ),
        (
            "a cluster of another Region, named by an ARN of that Region",
            eks_source(OTHER_REGION, "abroad", &subnets),
            Some(format!(
                "arn:aws:eks:{OTHER_REGION}:{}:cluster/abroad",
                engine::emulator_account_id()
            )),
        ),
        (
            "a source that names no cluster at all",
            vpc_source(&subnets),
            None,
        ),
    ];

    for (case, source, cluster_arn) in cases {
        let reply = create_scraper(
            &router,
            &create_body(source, workspace_destination_json(&workspace_arn)),
        )
        .await;
        assert_eq!(
            reply.status, 202,
            "case {case:?}: the source names a cluster the account has, got {reply:?}"
        );
        let scraper_id = reply.body["scraperId"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        let read = call(&router, "GET", &format!("/scrapers/{scraper_id}"), "").await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the created scraper must read back, got {read:?}"
        );
        let reported = read.body["scraper"]["source"]["eksConfiguration"]["clusterArn"]
            .as_str()
            .map(str::to_string);
        assert_eq!(
            reported, cluster_arn,
            "case {case:?}: the stored source must carry the cluster the create named, got \
             {read:?}"
        );
    }
}
