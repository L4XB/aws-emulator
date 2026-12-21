// SPDX-License-Identifier: CC0-1.0

//! What the nodes of a managed node group DO with a pod whose image comes through an
//! Amazon ECR pull through cache rule — the group's node role being what that pull is
//! made as.
//!
//! The RULE under test: **a managed node group settles into a data plane of its own
//! instances — once the span this service owes the create has passed `DescribeNodegroup`
//! reports `ACTIVE` and the cluster's Kubernetes API reports one node per instance the
//! group launched, each carrying `{type: Ready, status: "True"}` — and the kubelet of
//! such a node pulls a pod's image AS the group's `nodeRole` ("the IAM role ... that
//! provides permissions for the Kubernetes control plane to make calls to Amazon Web
//! Services API operations on your behalf", `CreateNodegroup$nodeRole`), so the policies
//! in force on that role decide the pull whatever the reference addresses. A reference
//! under the `ecrRepositoryPrefix` of a pull through cache rule is served by caching the
//! upstream image ("a way to cache images from an upstream registry source in your Amazon
//! ECR private registry", `CreatePullThroughCacheRule`): for a role granted the calls a
//! pull makes, the FIRST pull materialises the mirrored repository in the registry under
//! the tag that was asked for and the container then runs its program to the terminal
//! phase that program's exit status decides; for a role no policy grants them to the pull
//! is refused, the container waits on it, and nothing is cached — an image nobody may
//! pull is not imported. A reference into that same registry that no rule covers and no
//! repository holds is refused just the same.**
//!
//! The rows differ along what the rule generalises over: the GRANT in force on the node
//! group's node role (the AWS-managed read-only Amazon ECR policy AWS documents for a node
//! role, and the node policy alone, which carries no Amazon ECR grant at all), whether a
//! cache rule covers the reference, how the covered path is written (a two-level path
//! under a plain prefix, one segment under a nested prefix) and which tag it asks for, and
//! the program the container declares — including one that exits non-zero, so the phase
//! reported is the program's own status rather than a constant.
//!
//! Three stores have to agree for that to hold, all three in the ONE shared engine: this
//! service serves the cluster's Kubernetes API and runs the pod's container, Amazon ECR
//! holds the cache rule and decides the pull, and IAM holds the documents in force on the
//! node role. The instances a node group launched are written the way the Amazon EC2
//! services report them ([`crate::kubernetes_cluster_resources::register_nodes`]), which is
//! the one part of this estate no store of this emulator owns.
//!
//! Every wait is for a CONDITION, re-read until it holds or a generous deadline passes;
//! nothing here measures elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority::{create_cluster, REGION};
use crate::kubernetes_api::{dial, kubeconfig_of, poll_until_active, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{instance, register_nodes};
use crate::nodegroup_lifecycle::create_nodegroup_in;
use crate::pod_identity_resolves_the_cluster_first::{create_role, role_arn, service_trust_policy};
use crate::wire::{call, encode_label, query, DEFAULT_ACCESS_KEY_ID};

/// How long a polled condition is given before the case fails, and how often it is looked
/// at again. Generous: the spans these cases wait out are the service's own node group,
/// pod start, image pull and container run spans, and nothing here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The two AWS-managed policies AWS documents for the node role of a managed node group:
/// the node policy itself, which carries no Amazon ECR grant, and the read-only Amazon ECR
/// policy that carries the calls a pull makes ("your nodes need permissions to pull images
/// from Amazon ECR").
///
/// Reachable from the sibling suites of this test binary, so a suite that stands a node
/// group's data plane up names the same documents rather than a copy of them.
pub(crate) const WORKER_NODE_POLICY: &str = "arn:aws:iam::aws:policy/AmazonEKSWorkerNodePolicy";
pub(crate) const ECR_READ_POLICY: &str =
    "arn:aws:iam::aws:policy/AmazonEC2ContainerRegistryReadOnly";

/// The upstream registry the rules of this suite cache from, in the spelling
/// `CreatePullThroughCacheRule$upstreamRegistryUrl` states for the public gallery.
const UPSTREAM_REGISTRY_URL: &str = "public.ecr.aws";

/// The prefixes the two rules are registered under: one plain and one nested, which is how
/// `ecrRepositoryPrefix` can be written.
const PLAIN_PREFIX: &str = "ptc-nodes";
const NESTED_PREFIX: &str = "team/mirror";

/// The container every pod of this suite declares.
pub(crate) const CONTAINER: &str = "app";

/// The node group every cluster of this suite runs its pods on.
const NODEGROUP: &str = "runners";

/// The emulator the rows drive: this service beside the two stores a pull is decided from
/// — Amazon ECR, which holds the cache rules and the repositories, and IAM, which holds the
/// documents in force on the node role — all over the SAME shared engine, with a handle on
/// that engine for the instances the Amazon EC2 services report.
pub(crate) fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_eks_awswesleyfrontend::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// One Amazon ECR call, as a client makes one: `awsJson1_1` with the target header that
/// service's protocol names the operation in.
pub(crate) async fn ecr(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://ecr.{REGION}.amazonaws.com/"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AmazonEC2ContainerRegistry_V20150921.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={DEFAULT_ACCESS_KEY_ID}/20260101/{REGION}/ecr/\
                 aws4_request, SignedHeaders=host, Signature=deadbeef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed awsJson1_1 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Register the pull through cache rule `prefix` caches `UPSTREAM_REGISTRY_URL` into,
/// through Amazon ECR's own operation, so the rule the pull is served through is the rule
/// that service holds.
pub(crate) async fn create_cache_rule(router: &MultiServiceRouter, prefix: &str) {
    let (status, body) = ecr(
        router,
        "CreatePullThroughCacheRule",
        &json!({
            "ecrRepositoryPrefix": prefix,
            "upstreamRegistryUrl": UPSTREAM_REGISTRY_URL,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the cache rule for {prefix:?} must be created, got {status} {body}"
    );
}

/// The repository names `DescribeRepositories` reports for the account's registry.
pub(crate) async fn described_repositories(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = ecr(router, "DescribeRepositories", &json!({})).await;
    assert_eq!(
        status, 200,
        "DescribeRepositories must be served, got {status} {body}"
    );
    body["repositories"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|repository| repository["repositoryName"].as_str().map(str::to_string))
        .collect()
}

/// The tags `DescribeImages` reports for the images of `repository`.
async fn described_tags(router: &MultiServiceRouter, repository: &str) -> Vec<String> {
    let (status, body) = ecr(
        router,
        "DescribeImages",
        &json!({ "repositoryName": repository }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the images of {repository:?} must be served, got {status} {body}"
    );
    body["imageDetails"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .flat_map(|detail| {
            detail["imageTags"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|tag| tag.as_str().map(str::to_string))
                .collect::<Vec<String>>()
        })
        .collect()
}

/// The address Amazon ECR ITSELF hands a client to pull with: "the registry URL ... The
/// URL contains the account ID" (`AuthorizationData$proxyEndpoint`), with the scheme
/// stripped, which is the host a pod's image reference carries. Read from that service
/// rather than built here, exactly as a client that has just logged in writes one.
pub(crate) async fn proxy_registry_host(router: &MultiServiceRouter) -> String {
    let (status, body) = ecr(router, "GetAuthorizationToken", &json!({})).await;
    assert_eq!(
        status, 200,
        "setup: GetAuthorizationToken must be served, got {status} {body}"
    );
    let endpoint = body["authorizationData"][0]["proxyEndpoint"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the token must report a proxyEndpoint, got {body}"))
        .to_string();
    endpoint
        .strip_prefix("https://")
        .unwrap_or(&endpoint)
        .trim_end_matches('/')
        .to_string()
}

/// Create the role `name` with `policies` attached, through IAM's own operations, and
/// answer its ARN — so the documents the pull is decided over are the ones IAM holds.
pub(crate) async fn node_role(
    router: &MultiServiceRouter,
    name: &str,
    policies: &[&str],
) -> String {
    create_role(router, name, service_trust_policy("ec2.amazonaws.com")).await;
    for policy in policies {
        let (status, body) = query(
            router,
            "iam",
            "2010-05-08",
            "AttachRolePolicy",
            &[
                ("RoleName", name.to_string()),
                ("PolicyArn", (*policy).to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: {policy} must attach to {name:?}, got {status} {body}"
        );
    }
    role_arn(name)
}

/// `DescribeNodegroup` until the group reports `ACTIVE`, which is the span this service
/// owes its create.
async fn poll_until_nodegroup_active(router: &MultiServiceRouter, cluster: &str, nodegroup: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = call(
            router,
            REGION,
            "GET",
            &format!(
                "/clusters/{}/node-groups/{}",
                encode_label(cluster),
                encode_label(nodegroup)
            ),
            "",
        )
        .await;
        if described.body["nodegroup"]["status"] == json!("ACTIVE") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "node group {nodegroup:?}: the clock owes it ACTIVE, got {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A cluster running one managed node group under `role`, whose one instance has joined it
/// as a `Ready` node: the kubeconfig a client reaches that cluster with, and the name of
/// that node.
///
/// This is the estate the rows' pods run on, so it asserts the data plane it hands back:
/// the group reports `ACTIVE` and the cluster reports its instance as a node whose `Ready`
/// condition is `True`.
pub(crate) async fn cluster_with_a_ready_node(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    cluster: &str,
    role: &str,
    launched: &str,
    address: &str,
) -> (Kubeconfig, String) {
    let created = create_cluster(router, REGION, cluster).await;
    assert_eq!(
        created.status, 200,
        "setup: the cluster {cluster:?} must be created, got {created:?}"
    );
    let described = poll_until_active(router, REGION, cluster).await;
    let config = kubeconfig_of(cluster, &described);

    let group = create_nodegroup_in(
        router,
        REGION,
        cluster,
        &json!({
            "nodegroupName": NODEGROUP,
            "nodeRole": role,
            "subnets": ["subnet-aaaa1111", "subnet-bbbb2222"],
            "scalingConfig": { "minSize": 1, "maxSize": 1, "desiredSize": 1 },
            "instanceTypes": ["t3.medium"],
            "amiType": "AL2023_x86_64_STANDARD",
        }),
    )
    .await;
    assert_eq!(
        group.status, 200,
        "setup: the node group of {cluster:?} must be created, got {group:?}"
    );
    poll_until_nodegroup_active(router, cluster, NODEGROUP).await;

    // The instance that group's Auto Scaling group launched, as the Amazon EC2 services
    // report one — the one part of this estate no store of this emulator owns.
    let launched = instance(launched, "us-west-2a", "t3.medium", address);
    let node_name = launched.node_name().to_string();
    register_nodes(engine, cluster, NODEGROUP, std::slice::from_ref(&launched));

    let listed = dial(&config, cluster, "GET", "/api/v1/nodes", None).await;
    assert_eq!(
        listed.status, 200,
        "setup: the nodes of {cluster:?} must be served, got {listed:?}"
    );
    let items = listed.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        items.len(),
        1,
        "setup: {cluster:?} reports one node per instance its group launched, got {listed:?}"
    );
    assert_eq!(
        items[0]["metadata"]["name"],
        json!(node_name),
        "setup: the node of {cluster:?} names the instance it is, got {listed:?}"
    );
    let ready = items[0]["status"]["conditions"]
        .as_array()
        .and_then(|conditions| {
            conditions
                .iter()
                .find(|condition| condition["type"] == json!("Ready"))
                .cloned()
        })
        .unwrap_or_else(|| {
            panic!("setup: {cluster:?} must report a Ready condition, got {listed:?}")
        });
    assert_eq!(
        ready["status"],
        json!("True"),
        "setup: a node of an ACTIVE node group has joined {cluster:?}, got {ready}"
    );
    (config, node_name)
}

/// The pod `pod`, read again until `holds` answers true; panics naming `case` when the
/// deadline passes first.
async fn pod_until(
    config: &Kubeconfig,
    case: &str,
    pod: &str,
    what: &str,
    holds: impl Fn(&ApiAnswer) -> bool,
) -> ApiAnswer {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(
            config,
            case,
            "GET",
            &format!("/api/v1/namespaces/default/pods/{pod}"),
            None,
        )
        .await;
        if holds(&read) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}; the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What the registry must have answered a row's pull, and what the pod then came to.
enum Outcome {
    /// The pull was served, so the container ran: the status its program exited with and
    /// the terminal phase that status decides. The mirrored repository is the one the
    /// first pull under the rule's prefix materialised.
    Ran { exit_code: i64, phase: &'static str },
    /// The pull was refused, so the container waits on it and nothing was cached. The
    /// sentence the kubelet recorded must name `names` — the call that was withheld, for a
    /// refusal the policies decided.
    Waited { names: Option<&'static str> },
}

/// One row: the pod, the repository its image addresses in the account's own registry, the
/// tag it asks for, the program its container declares, and what must have become of it.
struct Row {
    case: &'static str,
    pod: &'static str,
    /// Whether the pod is created on the cluster whose node role carries the Amazon ECR
    /// read grant, as against the one whose node role carries none.
    granted: bool,
    repository: String,
    tag: &'static str,
    command: &'static [&'static str],
    outcome: Outcome,
}

/// The manifest one row is created from: one container running that row's image under the
/// program it declares, and a restart policy under which a container that terminates is not
/// started again — the policy a pod reporting the phase its containers reached is admitted
/// under.
fn manifest(row: &Row, image: &str) -> Value {
    json!({
        "metadata": { "name": row.pod },
        "spec": {
            "restartPolicy": "Never",
            "containers": [{
                "name": CONTAINER,
                "image": image,
                "command": row.command,
            }],
        },
    })
}

/// The events the cluster recorded about `pod`, as a client asks for them: the namespace's
/// collection narrowed by the field the API server indexes an event's object by.
async fn pod_events(config: &Kubeconfig, case: &str, pod: &str) -> Vec<Value> {
    let answered = dial(
        config,
        case,
        "GET",
        &format!("/api/v1/namespaces/default/events?fieldSelector=involvedObject.name%3D{pod}"),
        None,
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: the pod's events must be served, got {answered:?}"
    );
    answered.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[tokio::test]
async fn a_node_groups_node_pulls_its_pods_cached_image_as_the_groups_node_role() {
    let (router, engine) = emulator();

    // THE REGISTRY'S OWN RECORDS: two cache rules, and nothing cached through either yet.
    create_cache_rule(&router, PLAIN_PREFIX).await;
    create_cache_rule(&router, NESTED_PREFIX).await;
    let before = described_repositories(&router).await;
    assert!(
        before.is_empty(),
        "setup: the registry must hold no repository before any pull, got {before:?}"
    );
    let registry = proxy_registry_host(&router).await;

    // Two estates: one node group whose role carries the read grant a node that pulls needs,
    // and one whose role carries the node policy alone. A pod is scheduled onto the nodes of
    // the group it was created beside, so the grant under test is the one in force on it.
    let granted_role = node_role(
        &router,
        "eksCachePullingNodeRole",
        &[WORKER_NODE_POLICY, ECR_READ_POLICY],
    )
    .await;
    let withheld_role = node_role(&router, "eksCacheUngrantedNodeRole", &[WORKER_NODE_POLICY]).await;
    let (granted, granted_node) = cluster_with_a_ready_node(
        &router,
        &engine,
        "cache-granted-cluster",
        &granted_role,
        "i-0aaa1111aaa1111aa",
        "10.0.1.11",
    )
    .await;
    let (withheld, withheld_node) = cluster_with_a_ready_node(
        &router,
        &engine,
        "cache-withheld-cluster",
        &withheld_role,
        "i-0bbb2222bbb2222bb",
        "10.0.2.22",
    )
    .await;

    let rows = vec![
        Row {
            case: "a two-level path under a plain prefix, pulled by a granted node role",
            pod: "cache-amazonlinux",
            granted: true,
            repository: format!("{PLAIN_PREFIX}/amazonlinux/amazonlinux"),
            tag: "latest",
            command: &["sh", "-c", "echo pulled-ok"],
            outcome: Outcome::Ran {
                exit_code: 0,
                phase: "Succeeded",
            },
        },
        Row {
            case: "one segment under a nested prefix, at a version tag",
            pod: "cache-pause",
            granted: true,
            repository: format!("{NESTED_PREFIX}/pause"),
            tag: "3.9",
            // A program that computes a status of its own, so the phase reported is what
            // the container exited with rather than a constant.
            command: &["sh", "-c", "exit $(seq 2 | wc -l)"],
            outcome: Outcome::Ran {
                exit_code: 2,
                phase: "Failed",
            },
        },
        Row {
            case: "a repository of the same registry no rule covers and nothing holds",
            pod: "cache-uncovered",
            granted: true,
            repository: "uncached-app".to_string(),
            tag: "1",
            command: &["sh", "-c", "echo pulled-ok"],
            outcome: Outcome::Waited { names: None },
        },
        Row {
            case: "the same covered prefix, pulled by a node role carrying no ECR grant",
            pod: "cache-withheld",
            granted: false,
            repository: format!("{PLAIN_PREFIX}/withheld/app"),
            tag: "latest",
            command: &["sh", "-c", "echo pulled-ok"],
            // The first call a pull makes is the registry-level authorization token, so a
            // role granted nothing of this registry is refused at that call.
            outcome: Outcome::Waited {
                names: Some("ecr:GetAuthorizationToken"),
            },
        },
    ];

    // Every pod is created before any is waited on, so the spans the cluster owes them run
    // alongside one another rather than one after the other.
    for row in &rows {
        let config = if row.granted { &granted } else { &withheld };
        let image = format!("{registry}/{}:{}", row.repository, row.tag);
        let created = dial(
            config,
            row.case,
            "POST",
            "/api/v1/namespaces/default/pods",
            Some(&manifest(row, &image)),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: the pod must be created, got {created:?}",
            row.case
        );
    }

    for row in &rows {
        let case = row.case;
        let config = if row.granted { &granted } else { &withheld };
        let node = if row.granted {
            &granted_node
        } else {
            &withheld_node
        };
        let image = format!("{registry}/{}:{}", row.repository, row.tag);
        match row.outcome {
            Outcome::Ran { exit_code, phase } => {
                let concluded = pod_until(
                    config,
                    case,
                    row.pod,
                    "the pod to reach the phase its container decides",
                    |read| {
                        read.body["status"]["phase"] == json!("Succeeded")
                            || read.body["status"]["phase"] == json!("Failed")
                    },
                )
                .await;
                assert_eq!(
                    concluded.body["spec"]["nodeName"],
                    json!(node),
                    "case {case:?}: the pod runs on a node of its own node group, got {}",
                    concluded.body
                );
                assert_eq!(
                    concluded.body["status"]["phase"],
                    json!(phase),
                    "case {case:?}: expected the phase the container's status decides, got {}",
                    concluded.body
                );
                let held = concluded.body["status"]["containerStatuses"][0].clone();
                assert_eq!(
                    held["state"]["terminated"]["exitCode"],
                    json!(exit_code),
                    "case {case:?}: expected the status the program exited with, got {held}"
                );
                // THE PULL WAS SERVED: the kubelet recorded it, and the container carries
                // the manifest digest the registry resolved the reference to.
                let image_id = held["imageID"].as_str().unwrap_or_default().to_string();
                assert!(
                    image_id.contains("@sha256:"),
                    "case {case:?}: expected the digest the registry resolved, got {image_id:?}"
                );
                let recorded = pod_events(config, case, row.pod).await;
                assert!(
                    recorded.iter().any(|event| {
                        event["reason"] == json!("Pulled")
                            && event["message"]
                                .as_str()
                                .is_some_and(|message| message.contains(&image))
                    }),
                    "case {case:?}: the kubelet records the pull it served, got {recorded:?}"
                );

                // AND THE IMPORT HAPPENED: the mirrored repository is one the registry's own
                // read reports, holding the tag the pull asked for.
                let held_repositories = described_repositories(&router).await;
                assert!(
                    held_repositories.contains(&row.repository),
                    "case {case:?}: the first pull must materialise {:?} in the registry, got \
                     {held_repositories:?}",
                    row.repository
                );
                let tags = described_tags(&router, &row.repository).await;
                assert!(
                    tags.contains(&row.tag.to_string()),
                    "case {case:?}: the imported image must carry the tag the pull asked for, \
                     got {tags:?}"
                );
            }
            Outcome::Waited { names } => {
                let waiting = pod_until(
                    config,
                    case,
                    row.pod,
                    "the container to wait on the pull that was refused",
                    |read| {
                        read.body["status"]["containerStatuses"][0]["state"]["waiting"]["reason"]
                            == json!("ImagePullBackOff")
                    },
                )
                .await;
                let held = waiting.body["status"]["containerStatuses"][0].clone();
                assert_eq!(
                    held["imageID"],
                    json!(""),
                    "case {case:?}: no digest was resolved for it, got {held}"
                );
                let recorded = pod_events(config, case, row.pod).await;
                let failed: Vec<String> = recorded
                    .iter()
                    .filter(|event| event["reason"] == json!("Failed"))
                    .filter_map(|event| event["message"].as_str().map(str::to_string))
                    .collect();
                let begins = format!("Failed to pull image \"{image}\"");
                assert!(
                    failed.iter().any(|message| message.starts_with(&begins)),
                    "case {case:?}: the kubelet records the pull that was refused, got \
                     {recorded:?}"
                );
                if let Some(names) = names {
                    assert!(
                        failed.iter().any(|message| message.contains(names)),
                        "case {case:?}: the refusal names the call that was withheld, got \
                         {failed:?}"
                    );
                }

                // AND NOTHING WAS CACHED: an image nobody may pull, and one no rule covers,
                // leave no repository behind.
                let held_repositories = described_repositories(&router).await;
                assert!(
                    !held_repositories.contains(&row.repository),
                    "case {case:?}: a refused pull caches nothing, got {held_repositories:?}"
                );
            }
        }
    }
}
