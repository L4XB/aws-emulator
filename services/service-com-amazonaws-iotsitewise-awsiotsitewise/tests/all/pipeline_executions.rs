// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the IoT SiteWise workspace -> task -> pipeline ->
//! pipeline-execution slice, driven over HTTP through the same
//! `MultiServiceRouter` the emulator boots with, so every assertion is about the
//! wire behaviour a real client sees.
//!
//! The rules these suites pin:
//!
//! * `DescribePipelineExecution` answers from the stored execution the request's
//!   workspace, pipeline and execution id together name, and reports the record
//!   `StartPipelineExecution` resolved — never a fabricated one, and never the
//!   same answer for an id the store does not hold (that is the modelled 404);
//! * a pipeline's compute nodes are reported in the DAG order their `dependsOn`
//!   edges define: every node after every node it depends on, ties in declaration
//!   order, whatever order the create declared them in;
//! * a compute node's reported environment variables are the resolution of the
//!   whole hierarchy — task, then pipeline, then compute node, then the
//!   execution's global overrides, then its per-node overrides, each layer
//!   replacing an earlier layer's value for the same key and keeping the keys it
//!   does not name;
//! * a compute node's reported mounts are its task's mounts with the execution's
//!   overrides for that node merged BY NAME: a matching name replaces, a new name
//!   adds, an unreferenced task mount stays, and a node the overrides do not list
//!   keeps its task mounts as-is;
//! * the compute nodes paginate: `maxResults` bounds a page, `nextToken` resumes
//!   the same enumeration, and a token the operation never issued for that
//!   execution is a refusal rather than an empty page;
//! * `StartPipelineExecution` records a NEW execution of the pipeline's current
//!   version under an id of its own, at the scheduling priority the request named
//!   inside the member's modelled range (the documented default when it named
//!   none), and a priority outside that range is refused rather than recorded;
//! * a pipeline whose `computations` is not a DAG (a repeated node name, a
//!   dependency on a node it does not declare, a cycle) is refused at create
//!   time, and a create naming a workspace or task the store does not hold is the
//!   modelled 404;
//! * a pipeline's `artifactsPersistenceConfiguration` round-trips through
//!   `DescribePipeline` at every retention the modelled range admits, an update
//!   that omits it preserves it, and an execution CAPTURES the effective one at
//!   the call that starts it, so a later update to the pipeline cannot change
//!   what that execution reports;
//! * the retained artifacts of a pipeline execution have a status only once the
//!   execution has FAILED and its pipeline retains anything, they are deleted
//!   only for a FAILED execution — idempotently, through `DELETING` to `DELETED`
//!   — and they are gone once their retention has run out;
//! * a re-drive accepts only the FAILED compute nodes of an execution that is
//!   FAILED or RUNNING with its artifacts still available, gives each accepted
//!   node a fresh attempt, and refuses every other request the operation
//!   documents a conflict for.
//!
//! The HTTP harness (`call`, `router`, `error_code`, `is_modelled_id`,
//! `hex_token`) is the one the asset suite already has; this suite reuses it
//! rather than growing a second.

use std::time::{Duration, SystemTime};

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iotsitewise_awsiotsitewise::state::{
    service_state, ARTIFACTS_PERSISTENCE_AVAILABLE, ARTIFACTS_PERSISTENCE_DELETED,
    ARTIFACTS_PERSISTENCE_DELETING, EXECUTION_STATE_FAILED, EXECUTION_STATE_NOT_STARTED,
    EXECUTION_STATE_QUEUED, EXECUTION_STATE_RUNNING, FIRST_PIPELINE_VERSION,
};

use super::asset_lifecycle::{
    call, error_code, hex_token, is_modelled_id, router, router_with_engine, REGION,
};
use super::hierarchies_etags_and_refusals::error_message;

/// The workspace every suite below works in.
const WORKSPACE: &str = "pipeline-workspace";

/// The pipeline every suite that needs only one works with.
const PIPELINE: &str = "daily-rollup";

/// A container image URI inside the modelled `EcrUri` pattern
/// (`^(\d{12}\.dkr\.ecr\.[a-z0-9-]+\.[a-z.]+)/...`).
const ECR_URI: &str = "123456789012.dkr.ecr.us-west-2.amazonaws.com/pipeline-task:v1";

/// A role ARN inside the modelled `IamRoleArn` pattern.
const TASK_ROLE: &str = "arn:aws:iam::123456789012:role/sitewise-task";

/// One row of the mount-merge table: the case name, the compute node it is
/// about, and the `(name, relativePath)` pairs that node's mounts must report,
/// in order.
type MountCase = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// One `ComputeNode` of a pipeline's `computations`, as the table rows below
/// declare it.
#[derive(Debug, Clone)]
pub(crate) struct Node {
    name: &'static str,
    task: &'static str,
    depends_on: Vec<&'static str>,
    /// The node-level environment variables, the third layer of the hierarchy.
    environment: Vec<(&'static str, &'static str)>,
}

impl Node {
    /// A node with no dependencies and no environment variables of its own.
    pub(crate) fn new(name: &'static str, task: &'static str) -> Self {
        Self {
            name,
            task,
            depends_on: Vec::new(),
            environment: Vec::new(),
        }
    }

    /// The same, waiting on `depends_on`.
    pub(crate) fn after(name: &'static str, task: &'static str, depends_on: &[&'static str]) -> Self {
        Self {
            name,
            task,
            depends_on: depends_on.to_vec(),
            environment: Vec::new(),
        }
    }

    /// The same, carrying node-level environment variables.
    fn with_environment(mut self, environment: &[(&'static str, &'static str)]) -> Self {
        self.environment = environment.to_vec();
        self
    }

    /// The JSON body this node sends, with every absent member OMITTED rather
    /// than sent as null.
    fn to_json(&self) -> Value {
        let mut body = json!({ "computeNodeName": self.name, "taskName": self.task });
        let object = body.as_object_mut().expect("an object body");
        if !self.depends_on.is_empty() {
            object.insert("dependsOn".to_string(), json!(self.depends_on));
        }
        if !self.environment.is_empty() {
            object.insert("environmentVariables".to_string(), map_of(&self.environment));
        }
        body
    }
}

/// A JSON object of `pairs`, for an environment-variable or tag map.
fn map_of(pairs: &[(&str, &str)]) -> Value {
    Value::Object(
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), json!(value)))
            .collect::<Map<String, Value>>(),
    )
}

/// A `Mount` naming an S3 access point, in the modelled shape.
///
/// `pub(crate)` because the sibling `pipeline_execution_client_token` suite sends
/// the same mount overrides: one definition of them, so the two cannot drift.
pub(crate) fn mount(name: &str, relative_path: &str) -> Value {
    json!({
        "name": name,
        "relativePath": relative_path,
        "source": {
            "s3AccessPoint": {
                "accessPointArn":
                    format!("arn:aws:s3:{REGION}:123456789012:accesspoint/{name}"),
            }
        },
        "storageType": "SHARED_STORAGE",
    })
}

/// Create a workspace with the service's default encryption and assert it was
/// accepted.
pub(crate) async fn create_workspace(router: &MultiServiceRouter, name: &str) -> Value {
    let (status, body) = call(
        router,
        "POST",
        "/workspaces",
        Some(json!({
            "workspaceName": name,
            "encryptionConfiguration": { "encryptionType": "SITEWISE_DEFAULT_ENCRYPTION" },
        })),
    )
    .await;
    assert_eq!(status, 200, "create workspace {name}: got {status} {body}");
    body
}

/// Create a task carrying `environment` and `mounts`, and assert it was accepted.
pub(crate) async fn create_task(
    router: &MultiServiceRouter,
    workspace: &str,
    task: &str,
    environment: &[(&str, &str)],
    mounts: &[Value],
) -> Value {
    let mut container = json!({
        "ecrUri": ECR_URI,
        "taskExecutionRole": TASK_ROLE,
        "processingType": "GENERIC_COMPUTE_PROCESSING",
        "processingUnit": "UNITS_2",
    });
    let object = container.as_object_mut().expect("an object body");
    if !environment.is_empty() {
        object.insert("environmentVariables".to_string(), map_of(environment));
    }
    if !mounts.is_empty() {
        object.insert("mounts".to_string(), json!(mounts));
    }
    let (status, body) = call(
        router,
        "POST",
        &format!("/workspaces/{workspace}/tasks"),
        Some(json!({
            "taskName": task,
            "taskConfiguration": { "containerTaskConfiguration": container },
        })),
    )
    .await;
    assert_eq!(status, 200, "create task {task}: got {status} {body}");
    body
}

/// Create a pipeline out of `nodes`, returning the raw `(status, body)` so a
/// suite can assert a refusal too.
pub(crate) async fn create_pipeline(
    router: &MultiServiceRouter,
    workspace: &str,
    pipeline: &str,
    environment: &[(&str, &str)],
    nodes: &[Node],
) -> (u16, Value) {
    let computations: Vec<Value> = nodes.iter().map(Node::to_json).collect();
    let mut body = json!({ "pipelineName": pipeline, "computations": computations });
    let object = body.as_object_mut().expect("an object body");
    if !environment.is_empty() {
        object.insert("environmentVariables".to_string(), map_of(environment));
    }
    call(
        router,
        "POST",
        &format!("/workspaces/{workspace}/pipelines"),
        Some(body),
    )
    .await
}

/// Start an execution of `pipeline` with `body`, returning the raw
/// `(status, body)`.
pub(crate) async fn start_execution(
    router: &MultiServiceRouter,
    workspace: &str,
    pipeline: &str,
    body: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/workspaces/{workspace}/pipelines/{pipeline}/executions"),
        Some(body),
    )
    .await
}

/// Start an execution with no overrides at all and return its id.
pub(crate) async fn start_plain(
    router: &MultiServiceRouter,
    workspace: &str,
    pipeline: &str,
) -> String {
    let (status, body) = start_execution(router, workspace, pipeline, json!({})).await;
    assert_eq!(status, 202, "start execution: got {status} {body}");
    let id = body["pipelineExecutionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        is_modelled_id(&id),
        "start execution: {id:?} is not a modelled ID"
    );
    id
}

/// Describe an execution, appending `query` (already in `?a=b` form) to the URI.
pub(crate) async fn describe_execution(
    router: &MultiServiceRouter,
    workspace: &str,
    pipeline: &str,
    id: &str,
    query: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/workspaces/{workspace}/pipelines/{pipeline}/executions/{id}{query}"),
        None,
    )
    .await
}

/// The compute node names a `DescribePipelineExecution` body reports, in the
/// order it reports them.
fn reported_nodes(body: &Value) -> Vec<String> {
    body["computeNodeExecutionDetails"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|detail| {
            detail["computeNodeName"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// One compute node's reported detail, by name.
fn reported_node<'a>(body: &'a Value, name: &str) -> &'a Value {
    body["computeNodeExecutionDetails"]
        .as_array()
        .expect("a compute node list")
        .iter()
        .find(|detail| detail["computeNodeName"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("no compute node named {name} in {body}"))
}

/// Assert that `reported` holds each of `nodes` exactly once and places every
/// node after every node it depends on.
fn assert_dag_order(case: &str, nodes: &[Node], reported: &[String]) {
    assert_eq!(
        reported.len(),
        nodes.len(),
        "case {case:?}: expected {} compute nodes, got {reported:?}",
        nodes.len()
    );
    for node in nodes {
        let at = reported
            .iter()
            .position(|name| name == node.name)
            .unwrap_or_else(|| panic!("case {case:?}: {} missing from {reported:?}", node.name));
        for dependency in &node.depends_on {
            let dependency_at = reported
                .iter()
                .position(|name| name == dependency)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {dependency} missing from {reported:?}")
                });
            assert!(
                dependency_at < at,
                "case {case:?}: {} must be reported after its dependency {dependency}, \
                 got {reported:?}",
                node.name
            );
        }
    }
}

#[tokio::test]
async fn pipeline_execution_reads_back_through_describe() {
    let router = router();
    create_workspace(&router, WORKSPACE).await;
    let task = create_task(
        &router,
        WORKSPACE,
        "extract",
        &[("TASK_ONLY", "task")],
        &[mount("inputs", "inputs")],
    )
    .await;
    let task_arn = task["taskArn"].as_str().unwrap_or_default().to_string();
    assert_eq!(
        task_arn,
        format!("arn:aws:iotsitewise:{REGION}:{}:task/{WORKSPACE}/extract", account_id()),
        "the created task's ARN names the workspace and the task"
    );

    let nodes = [
        Node::new("extract-node", "extract"),
        Node::after("load-node", "extract", &["extract-node"]),
    ];

    // Before anything is started, the execution the id names is absent — the
    // modelled 404, never a 501 and never an empty success.
    let (status, created) = create_pipeline(&router, WORKSPACE, PIPELINE, &[], &nodes).await;
    assert_eq!(status, 200, "create pipeline: got {status} {created}");
    assert_eq!(
        created["version"].as_str(),
        Some("1"),
        "a freshly created pipeline is at version 1, got {created}"
    );
    let absent = "11111111-2222-3333-4444-555555555555";
    let (status, body) = describe_execution(&router, WORKSPACE, PIPELINE, absent, "").await;
    assert_eq!(
        status, 404,
        "an execution nothing started: got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "an execution nothing started: got {body}"
    );

    let id = start_plain(&router, WORKSPACE, PIPELINE).await;
    let (status, body) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
    assert_eq!(status, 200, "describe execution: got {status} {body}");

    assert_eq!(
        body["pipelineExecutionId"].as_str(),
        Some(id.as_str()),
        "describe reports the id it was asked about, got {body}"
    );
    assert_eq!(
        body["pipelineName"].as_str(),
        Some(PIPELINE),
        "describe reports the pipeline, got {body}"
    );
    assert_eq!(
        body["workspaceName"].as_str(),
        Some(WORKSPACE),
        "describe reports the workspace, got {body}"
    );
    assert_eq!(
        body["pipelineVersion"].as_str(),
        Some("1"),
        "describe reports the pipeline version the execution ran against, got {body}"
    );
    assert_eq!(
        body["executionPriority"].as_i64(),
        Some(2),
        "an execution that named no priority runs at the documented default of 2, got {body}"
    );
    assert_eq!(
        body["status"]["state"].as_str(),
        Some("NOT_STARTED"),
        "nothing ran, so the execution is reported NOT_STARTED, got {body}"
    );
    assert!(
        body.get("startTime").is_none() && body.get("endTime").is_none(),
        "nothing ran, so neither instant is reported, got {body}"
    );

    let order = reported_nodes(&body);
    assert_dag_order("round trip", &nodes, &order);
    let detail = reported_node(&body, "extract-node");
    assert_eq!(
        detail["taskArn"].as_str(),
        Some(task_arn.as_str()),
        "a compute node names the task the pipeline resolved, got {detail}"
    );
    assert_eq!(
        detail["taskVersion"].as_str(),
        Some("1"),
        "a compute node names the task version it resolved, got {detail}"
    );
    assert_eq!(
        detail["status"]["state"].as_str(),
        Some("NOT_STARTED"),
        "nothing ran, so the node is reported NOT_STARTED, got {detail}"
    );
    assert_eq!(
        detail["executionEnvironmentVariables"]["TASK_ONLY"].as_str(),
        Some("task"),
        "a node with no other layer runs with the task's own variables, got {detail}"
    );
    let dependent = reported_node(&body, "load-node");
    assert_eq!(
        dependent["dependsOn"].as_array().map(Vec::len),
        Some(1),
        "a node reports the dependencies the pipeline declared, got {dependent}"
    );

    // A read changes nothing a later caller sees.
    let (status, again) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
    assert_eq!(status, 200, "second describe: got {status} {again}");
    assert_eq!(
        again, body,
        "a second describe of the same execution answers the same, got {again}"
    );
}

/// The account id every ARN this emulator mints carries.
fn account_id() -> String {
    engine::EMULATOR_ACCOUNT_ID.to_string()
}

#[tokio::test]
async fn compute_nodes_are_reported_in_dag_order() {
    // The rows differ in the SHAPE of the graph and in the order the create
    // declares it: a chain declared backwards, a diamond declared out of order,
    // independent nodes, a single node and no nodes at all.
    let cases: [(&str, Vec<Node>); 6] = [
        ("no nodes", vec![]),
        ("one node", vec![Node::new("only", "alpha")]),
        (
            "chain declared backwards",
            vec![
                Node::after("third", "alpha", &["second"]),
                Node::after("second", "alpha", &["first"]),
                Node::new("first", "alpha"),
            ],
        ),
        (
            "diamond declared out of order",
            vec![
                Node::after("sink", "beta", &["left", "right"]),
                Node::after("left", "alpha", &["source"]),
                Node::new("source", "alpha"),
                Node::after("right", "beta", &["source"]),
            ],
        ),
        (
            "independent nodes",
            vec![
                Node::new("one", "alpha"),
                Node::new("two", "beta"),
                Node::new("three", "alpha"),
            ],
        ),
        (
            "fan-in from two tasks",
            vec![
                Node::after("merge", "beta", &["ingest", "clean"]),
                Node::new("ingest", "alpha"),
                Node::new("clean", "beta"),
            ],
        ),
    ];

    for (case, nodes) in cases {
        let router = router();
        create_workspace(&router, WORKSPACE).await;
        create_task(&router, WORKSPACE, "alpha", &[], &[]).await;
        create_task(&router, WORKSPACE, "beta", &[], &[]).await;
        let (status, body) = create_pipeline(&router, WORKSPACE, PIPELINE, &[], &nodes).await;
        assert_eq!(
            status, 200,
            "case {case:?}: create pipeline got {status} {body}"
        );
        let id = start_plain(&router, WORKSPACE, PIPELINE).await;
        let (status, body) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: describe execution got {status} {body}"
        );
        assert_dag_order(case, &nodes, &reported_nodes(&body));
    }
}

#[tokio::test]
async fn environment_variables_resolve_through_the_hierarchy() {
    // Every layer defines `SHARED`, so each row's expected winner is the highest
    // layer it supplies; each layer also defines a key only it names, so a row
    // also pins that no layer's keys are dropped.
    const TASK: [(&str, &str); 2] = [("SHARED", "task"), ("TASK_ONLY", "task")];
    const PIPELINE_ENV: [(&str, &str); 2] = [("SHARED", "pipeline"), ("PIPELINE_ONLY", "pipeline")];
    const NODE: [(&str, &str); 2] = [("SHARED", "node"), ("NODE_ONLY", "node")];
    const GLOBAL: [(&str, &str); 2] = [("SHARED", "global"), ("GLOBAL_ONLY", "global")];
    const PER_NODE: [(&str, &str); 2] = [("SHARED", "per_node"), ("PER_NODE_ONLY", "per_node")];

    /// Which layers a row supplies: task, pipeline, node, execution global,
    /// execution per-node.
    #[derive(Debug, Clone, Copy)]
    struct Layers {
        task: bool,
        pipeline: bool,
        node: bool,
        global: bool,
        per_node: bool,
    }

    let cases: [(&str, Layers, &str, &[&str]); 6] = [
        (
            "task only",
            Layers { task: true, pipeline: false, node: false, global: false, per_node: false },
            "task",
            &["TASK_ONLY"],
        ),
        (
            "pipeline over task",
            Layers { task: true, pipeline: true, node: false, global: false, per_node: false },
            "pipeline",
            &["TASK_ONLY", "PIPELINE_ONLY"],
        ),
        (
            "node over pipeline",
            Layers { task: true, pipeline: true, node: true, global: false, per_node: false },
            "node",
            &["TASK_ONLY", "PIPELINE_ONLY", "NODE_ONLY"],
        ),
        (
            "execution global over node",
            Layers { task: true, pipeline: true, node: true, global: true, per_node: false },
            "global",
            &["TASK_ONLY", "PIPELINE_ONLY", "NODE_ONLY", "GLOBAL_ONLY"],
        ),
        (
            "execution per node over global",
            Layers { task: true, pipeline: true, node: true, global: true, per_node: true },
            "per_node",
            &[
                "TASK_ONLY",
                "PIPELINE_ONLY",
                "NODE_ONLY",
                "GLOBAL_ONLY",
                "PER_NODE_ONLY",
            ],
        ),
        (
            "per node without the layers under it",
            Layers { task: false, pipeline: false, node: false, global: false, per_node: true },
            "per_node",
            &["PER_NODE_ONLY"],
        ),
    ];

    for (case, layers, expected_shared, expected_keys) in cases {
        let router = router();
        create_workspace(&router, WORKSPACE).await;
        create_task(
            &router,
            WORKSPACE,
            "alpha",
            if layers.task { &TASK } else { &[] },
            &[],
        )
        .await;
        let mut node = Node::new("target", "alpha");
        if layers.node {
            node = node.with_environment(&NODE);
        }
        // A second node, which the per-node override never names, is what pins
        // that a per-node override applies only to the node it names.
        let nodes = [node, Node::new("other", "alpha")];
        let (status, body) = create_pipeline(
            &router,
            WORKSPACE,
            PIPELINE,
            if layers.pipeline { &PIPELINE_ENV } else { &[] },
            &nodes,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: create pipeline got {status} {body}"
        );

        let mut overrides = Map::new();
        if layers.global {
            overrides.insert("global".to_string(), map_of(&GLOBAL));
        }
        if layers.per_node {
            overrides.insert(
                "computeNodes".to_string(),
                json!({ "target": map_of(&PER_NODE) }),
            );
        }
        let start_body = if overrides.is_empty() {
            json!({})
        } else {
            json!({ "executionEnvironmentVariableOverrides": Value::Object(overrides) })
        };
        let (status, body) = start_execution(&router, WORKSPACE, PIPELINE, start_body).await;
        assert_eq!(
            status, 202,
            "case {case:?}: start execution got {status} {body}"
        );
        let id = body["pipelineExecutionId"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        let (status, body) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: describe execution got {status} {body}"
        );
        let resolved = &reported_node(&body, "target")["executionEnvironmentVariables"];
        if expected_keys.is_empty() {
            assert!(
                resolved["SHARED"].is_null(),
                "case {case:?}: expected no SHARED, got {resolved}"
            );
        } else {
            assert_eq!(
                resolved["SHARED"].as_str(),
                Some(expected_shared),
                "case {case:?}: expected SHARED={expected_shared}, got {resolved}"
            );
        }
        let reported_keys = resolved.as_object().expect("a variable map");
        assert_eq!(
            reported_keys.len(),
            expected_keys.len() + 1,
            "case {case:?}: expected the keys {expected_keys:?} and SHARED, got {resolved}"
        );
        for key in expected_keys {
            assert!(
                reported_keys.contains_key(*key),
                "case {case:?}: expected the key {key}, got {resolved}"
            );
        }

        // The node the per-node override does not name resolves without it.
        let other = &reported_node(&body, "other")["executionEnvironmentVariables"];
        assert!(
            other["PER_NODE_ONLY"].is_null(),
            "case {case:?}: a per-node override must not reach another node, got {other}"
        );
    }
}

#[tokio::test]
async fn mount_overrides_merge_by_name() {
    let router = router();
    create_workspace(&router, WORKSPACE).await;
    create_task(
        &router,
        WORKSPACE,
        "alpha",
        &[],
        &[mount("inputs", "inputs"), mount("outputs", "outputs")],
    )
    .await;
    let nodes = [Node::new("target", "alpha"), Node::new("other", "alpha")];
    let (status, body) = create_pipeline(&router, WORKSPACE, PIPELINE, &[], &nodes).await;
    assert_eq!(status, 200, "create pipeline: got {status} {body}");

    // `inputs` is replaced by name, `extra` is added, and `outputs` — which the
    // overrides never name — stays as the task defined it.
    let (status, body) = start_execution(
        &router,
        WORKSPACE,
        PIPELINE,
        json!({
            "executionMountOverrides": {
                "computeNodes": {
                    "target": [mount("inputs", "replaced/inputs"), mount("extra", "extra")],
                }
            }
        }),
    )
    .await;
    assert_eq!(status, 202, "start execution: got {status} {body}");
    let id = body["pipelineExecutionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let (status, body) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
    assert_eq!(status, 200, "describe execution: got {status} {body}");

    let cases: [MountCase; 2] = [
        (
            "the overridden node",
            "target",
            &[
                ("inputs", "replaced/inputs"),
                ("outputs", "outputs"),
                ("extra", "extra"),
            ],
        ),
        (
            "a node the overrides do not list",
            "other",
            &[("inputs", "inputs"), ("outputs", "outputs")],
        ),
    ];
    for (case, node, expected) in cases {
        let mounts = reported_node(&body, node)["executionMounts"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no mounts reported for {node}"))
            .clone();
        let reported: Vec<(String, String)> = mounts
            .iter()
            .map(|entry| {
                (
                    entry["name"].as_str().unwrap_or_default().to_string(),
                    entry["relativePath"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect();
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(name, path)| ((*name).to_string(), (*path).to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the mounts {expected:?}, got {reported:?}"
        );
    }

    // The request's own override map is reported back as the execution's input.
    assert_eq!(
        body["requestMountOverrides"]["computeNodes"]["target"]
            .as_array()
            .map(Vec::len),
        Some(2),
        "the execution reports the mount overrides its start request carried, got {body}"
    );
}

#[tokio::test]
async fn compute_nodes_paginate_by_max_results() {
    let router = router();
    create_workspace(&router, WORKSPACE).await;
    create_task(&router, WORKSPACE, "alpha", &[], &[]).await;
    // A chain, so the DAG order is fully determined and a page boundary is too.
    let nodes = [
        Node::new("n1", "alpha"),
        Node::after("n2", "alpha", &["n1"]),
        Node::after("n3", "alpha", &["n2"]),
        Node::after("n4", "alpha", &["n3"]),
        Node::after("n5", "alpha", &["n4"]),
    ];
    let (status, body) = create_pipeline(&router, WORKSPACE, PIPELINE, &[], &nodes).await;
    assert_eq!(status, 200, "create pipeline: got {status} {body}");
    let id = start_plain(&router, WORKSPACE, PIPELINE).await;

    let (status, whole) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
    assert_eq!(status, 200, "describe execution: got {status} {whole}");
    let every_node = reported_nodes(&whole);
    assert_eq!(
        every_node.len(),
        nodes.len(),
        "a request carrying no maxResults takes the modelled default of 50, got {every_node:?}"
    );
    assert!(
        whole.get("nextToken").is_none(),
        "a single page carries no nextToken, got {whole}"
    );

    // Each row walks the whole enumeration at a different page size, so the page
    // boundary falls in a different place: a size that divides the node count, one
    // that does not, one page per node, and one page for all of them.
    for page_size in [1_usize, 2, 3, 5, 250] {
        let mut walked = Vec::new();
        let mut query = format!("?maxResults={page_size}");
        loop {
            let (status, page) = describe_execution(&router, WORKSPACE, PIPELINE, &id, &query).await;
            assert_eq!(
                status, 200,
                "case {page_size}: describe page got {status} {page}"
            );
            let names = reported_nodes(&page);
            assert!(
                names.len() <= page_size,
                "case {page_size}: a page holds at most {page_size} nodes, got {names:?}"
            );
            assert_eq!(
                page["pipelineExecutionId"].as_str(),
                Some(id.as_str()),
                "case {page_size}: every page names the same execution, got {page}"
            );
            walked.extend(names);
            match page["nextToken"].as_str() {
                Some(token) => {
                    let resume = every_node
                        .get(walked.len())
                        .unwrap_or_else(|| panic!("case {page_size}: a token past the last node"));
                    assert_eq!(
                        token,
                        hex_token(resume),
                        "case {page_size}: the token names the node the next page resumes from"
                    );
                    query = format!("?maxResults={page_size}&nextToken={token}");
                }
                None => break,
            }
        }
        assert_eq!(
            walked, every_node,
            "case {page_size}: paging through the execution walks the same DAG order"
        );
    }

    // A token this operation never issued for this execution is a refusal, not an
    // empty page.
    let cases: [(&str, String); 2] = [
        ("not a token at all", "not-a-token".to_string()),
        ("a node of no pipeline", hex_token("absent-node")),
    ];
    for (case, token) in cases {
        let (status, body) =
            describe_execution(&router, WORKSPACE, PIPELINE, &id, &format!("?nextToken={token}"))
                .await;
        assert_eq!(status, 400, "case {case:?}: got {status} {body}");
        assert_eq!(
            error_code(&body),
            "InvalidRequestException",
            "case {case:?}: got {body}"
        );
    }
}

#[tokio::test]
async fn an_execution_of_another_pipeline_is_not_this_one() {
    let router = router();
    create_workspace(&router, WORKSPACE).await;
    create_workspace(&router, "other-workspace").await;
    create_task(&router, WORKSPACE, "alpha", &[], &[]).await;
    create_task(&router, "other-workspace", "alpha", &[], &[]).await;
    let nodes = [Node::new("only", "alpha")];
    for (workspace, pipeline) in [
        (WORKSPACE, PIPELINE),
        (WORKSPACE, "second-pipeline"),
        ("other-workspace", PIPELINE),
    ] {
        let (status, body) = create_pipeline(&router, workspace, pipeline, &[], &nodes).await;
        assert_eq!(
            status, 200,
            "create pipeline {workspace}/{pipeline}: got {status} {body}"
        );
    }
    let id = start_plain(&router, WORKSPACE, PIPELINE).await;

    // The id is the execution's, but each row addresses it through a pipeline it
    // does not belong to, which is an absence.
    let cases: [(&str, &str, &str); 3] = [
        ("another pipeline of the same workspace", WORKSPACE, "second-pipeline"),
        ("the same pipeline name in another workspace", "other-workspace", PIPELINE),
        ("a pipeline nothing created", WORKSPACE, "no-such-pipeline"),
    ];
    for (case, workspace, pipeline) in cases {
        let (status, body) = describe_execution(&router, workspace, pipeline, &id, "").await;
        assert_eq!(status, 404, "case {case:?}: got {status} {body}");
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: got {body}"
        );
    }

    // Through its own pipeline the same id resolves.
    let (status, body) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
    assert_eq!(
        status, 200,
        "the execution's own pipeline resolves it: got {status} {body}"
    );
}

#[tokio::test]
async fn a_pipeline_that_is_not_a_dag_is_refused() {
    let router = router();
    create_workspace(&router, WORKSPACE).await;
    create_task(&router, WORKSPACE, "alpha", &[], &[]).await;

    let cases: [(&str, Vec<Node>); 5] = [
        (
            "a repeated compute node name",
            vec![Node::new("twice", "alpha"), Node::new("twice", "alpha")],
        ),
        (
            "a dependency on a node the pipeline does not declare",
            vec![Node::after("one", "alpha", &["absent"])],
        ),
        (
            "a node depending on itself",
            vec![Node::after("loop", "alpha", &["loop"])],
        ),
        (
            "a two-node cycle",
            vec![
                Node::after("left", "alpha", &["right"]),
                Node::after("right", "alpha", &["left"]),
            ],
        ),
        (
            "a cycle behind a node that can run",
            vec![
                Node::new("root", "alpha"),
                Node::after("left", "alpha", &["root", "right"]),
                Node::after("right", "alpha", &["left"]),
            ],
        ),
    ];
    for (case, nodes) in cases {
        let (status, body) = create_pipeline(&router, WORKSPACE, PIPELINE, &[], &nodes).await;
        assert_eq!(status, 400, "case {case:?}: got {status} {body}");
        assert_eq!(
            error_code(&body),
            "InvalidRequestException",
            "case {case:?}: got {body}"
        );
    }

    // A compute node "references a task", so an execution of a pipeline whose node
    // names a task the workspace does not hold resolves to nothing. The pipeline
    // itself stores the reference (`CreatePipeline` holds no task registry), so the
    // absence shows at the call that has to resolve it.
    let (status, body) = create_pipeline(
        &router,
        WORKSPACE,
        "unresolvable",
        &[],
        &[Node::new("one", "no-such-task")],
    )
    .await;
    assert_eq!(status, 200, "create pipeline: got {status} {body}");
    let (status, body) = start_execution(&router, WORKSPACE, "unresolvable", json!({})).await;
    assert_eq!(status, 404, "an unknown task: got {status} {body}");
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "an unknown task: got {body}"
    );

    // And an execution of a pipeline nothing created is an absence too, whether or
    // not the workspace it names exists.
    for (case, workspace) in [
        ("a workspace the store holds", WORKSPACE),
        ("a workspace nothing created", "no-such-workspace"),
    ] {
        let (status, body) =
            start_execution(&router, workspace, "no-such-pipeline", json!({})).await;
        assert_eq!(status, 404, "case {case:?}: got {status} {body}");
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: got {body}"
        );
    }
}

/// A `ClientToken`, which the model bounds at `len 36..64, pattern ^\S{36,64}$`.
fn client_token(suffix: &str) -> String {
    format!("retry-token-{suffix:0>24}")
}

#[tokio::test]
async fn a_retry_with_the_same_client_token_replays_its_answer() {
    // Each row retries one `@idempotencyToken` call with the token the first,
    // successful call carried: the retry must answer as that call did and write
    // nothing, while the same call under a DIFFERENT token collides or starts
    // afresh.
    let router = router();
    let workspace_body = json!({
        "workspaceName": WORKSPACE,
        "encryptionConfiguration": { "encryptionType": "SITEWISE_DEFAULT_ENCRYPTION" },
        "clientToken": client_token("ws"),
    });
    let (status, first) = call(&router, "POST", "/workspaces", Some(workspace_body.clone())).await;
    assert_eq!(status, 200, "create workspace: got {status} {first}");
    let (status, replay) = call(&router, "POST", "/workspaces", Some(workspace_body)).await;
    assert_eq!(status, 200, "retried create workspace: got {status} {replay}");
    assert_eq!(
        replay["workspaceArn"], first["workspaceArn"],
        "case \"workspace retry\": expected the first answer's ARN, got {replay}"
    );
    let (status, body) = call(
        &router,
        "POST",
        "/workspaces",
        Some(json!({
            "workspaceName": WORKSPACE,
            "encryptionConfiguration": { "encryptionType": "SITEWISE_DEFAULT_ENCRYPTION" },
            "clientToken": client_token("other"),
        })),
    )
    .await;
    assert_eq!(
        status, 409,
        "case \"workspace, another token\": got {status} {body}"
    );

    let task_body = json!({
        "taskName": "alpha",
        "taskConfiguration": { "containerTaskConfiguration": {
            "ecrUri": ECR_URI,
            "taskExecutionRole": TASK_ROLE,
            "processingType": "GENERIC_COMPUTE_PROCESSING",
            "processingUnit": "UNITS_2",
        }},
        "clientToken": client_token("task"),
    });
    let uri = format!("/workspaces/{WORKSPACE}/tasks");
    let (status, first) = call(&router, "POST", &uri, Some(task_body.clone())).await;
    assert_eq!(status, 200, "create task: got {status} {first}");
    let (status, replay) = call(&router, "POST", &uri, Some(task_body)).await;
    assert_eq!(status, 200, "retried create task: got {status} {replay}");
    assert_eq!(
        replay["taskArn"], first["taskArn"],
        "case \"task retry\": expected the first answer's ARN, got {replay}"
    );
    assert_eq!(
        replay["version"], first["version"],
        "case \"task retry\": expected the first answer's version, got {replay}"
    );

    let (status, body) = create_pipeline(
        &router,
        WORKSPACE,
        PIPELINE,
        &[],
        &[Node::new("only", "alpha")],
    )
    .await;
    assert_eq!(status, 200, "create pipeline: got {status} {body}");
    let start_body = json!({ "clientToken": client_token("exec") });
    let (status, first) = start_execution(&router, WORKSPACE, PIPELINE, start_body.clone()).await;
    assert_eq!(status, 202, "start execution: got {status} {first}");
    let (status, replay) = start_execution(&router, WORKSPACE, PIPELINE, start_body).await;
    assert_eq!(status, 202, "retried start execution: got {status} {replay}");
    assert_eq!(
        replay["pipelineExecutionId"], first["pipelineExecutionId"],
        "case \"execution retry\": expected the first answer's id, got {replay}"
    );
    let (status, fresh) = start_execution(
        &router,
        WORKSPACE,
        PIPELINE,
        json!({ "clientToken": client_token("second") }),
    )
    .await;
    assert_eq!(status, 202, "a second start: got {status} {fresh}");
    assert_ne!(
        fresh["pipelineExecutionId"], first["pipelineExecutionId"],
        "case \"execution, another token\": expected a new execution, got {fresh}"
    );
}

#[tokio::test]
async fn a_workspace_scoped_time_series_lookup_resolves_to_nothing() {
    // A workspace this store holds NO time series under: a scoped lookup or delete
    // is an absence there, as it is for a workspace that was never created — the
    // rows are one of each. (A workspace that does hold series is pinned by the
    // `workspace_time_series` suite.)
    let router = router();
    create_workspace(&router, WORKSPACE).await;
    let cases: [(&str, &str); 2] = [
        ("a workspace the store holds", WORKSPACE),
        ("a workspace nothing created", "no-such-workspace"),
    ];
    for (case, workspace) in cases {
        let query = format!("alias=/plant/1/line/2&workspaceName={workspace}");
        let (status, body) = call(
            &router,
            "GET",
            &format!("/timeseries/describe?{query}"),
            None,
        )
        .await;
        assert_eq!(status, 404, "case {case:?}: describe got {status} {body}");
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: describe got {body}"
        );
        let (status, body) =
            call(&router, "POST", &format!("/timeseries/delete?{query}"), None).await;
        assert_eq!(status, 404, "case {case:?}: delete got {status} {body}");
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: delete got {body}"
        );
    }

    // A LISTING is not a lookup of one series: scoped to a workspace the store
    // holds nothing under, it is empty, and only a workspace it does not hold at
    // all is the refusal.
    let (status, body) = call(
        &router,
        "GET",
        &format!("/timeseries?workspaceName={WORKSPACE}"),
        None,
    )
    .await;
    assert_eq!(status, 200, "a scoped listing: got {status} {body}");
    assert_eq!(
        body["TimeSeriesSummaries"].as_array().map(Vec::len),
        Some(0),
        "this workspace holds no time series, so the listing is empty, got {body}"
    );
    assert_eq!(
        body["workspaceName"].as_str(),
        Some(WORKSPACE),
        "a scoped listing reports the workspace it was scoped to, got {body}"
    );
    let (status, body) = call(
        &router,
        "GET",
        "/timeseries?workspaceName=no-such-workspace",
        None,
    )
    .await;
    assert_eq!(status, 404, "a listing of an absent workspace: got {status} {body}");
}

#[tokio::test]
async fn workspace_encryption_configuration_is_checked() {
    let router = router();
    // `kmsKeyId` is "Required for KMS_BASED_ENCRYPTION; must be omitted for
    // SITEWISE_DEFAULT_ENCRYPTION", as the member documents; the rows are the two
    // `EncryptionType` values with and without a key.
    let key = format!("arn:aws:kms:{REGION}:123456789012:key/abcd");
    let cases: [(&str, &str, Option<&str>, u16); 4] = [
        ("default encryption", "SITEWISE_DEFAULT_ENCRYPTION", None, 200),
        (
            "default encryption with a key",
            "SITEWISE_DEFAULT_ENCRYPTION",
            Some(&key),
            400,
        ),
        ("kms encryption with a key", "KMS_BASED_ENCRYPTION", Some(&key), 200),
        ("kms encryption without a key", "KMS_BASED_ENCRYPTION", None, 400),
    ];
    for (at, (case, encryption_type, kms_key, expected)) in cases.into_iter().enumerate() {
        let mut configuration = json!({ "encryptionType": encryption_type });
        if let Some(kms_key) = kms_key {
            configuration
                .as_object_mut()
                .expect("an object body")
                .insert("kmsKeyId".to_string(), json!(kms_key));
        }
        let name = format!("workspace-{at}");
        let (status, body) = call(
            &router,
            "POST",
            "/workspaces",
            Some(json!({ "workspaceName": name, "encryptionConfiguration": configuration })),
        )
        .await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected {expected}, got {status} {body}"
        );
        if expected == 200 {
            assert_eq!(
                body["workspaceArn"].as_str(),
                Some(
                    format!(
                        "arn:aws:iotsitewise:{REGION}:{}:workspace/{name}",
                        account_id()
                    )
                    .as_str()
                ),
                "case {case:?}: got {body}"
            );
            assert_eq!(
                body["workspaceStatus"]["state"].as_str(),
                Some("CREATING"),
                "case {case:?}: a created workspace is CREATING, got {body}"
            );
        } else {
            assert_eq!(
                error_code(&body),
                "InvalidRequestException",
                "case {case:?}: got {body}"
            );
        }
    }

    // A second create of a name a workspace already holds collides with it.
    create_workspace(&router, WORKSPACE).await;
    let (status, body) = call(
        &router,
        "POST",
        "/workspaces",
        Some(json!({
            "workspaceName": WORKSPACE,
            "encryptionConfiguration": { "encryptionType": "SITEWISE_DEFAULT_ENCRYPTION" },
        })),
    )
    .await;
    assert_eq!(status, 409, "a repeated workspace name: got {status} {body}");
    assert_eq!(
        error_code(&body),
        "ConflictingOperationException",
        "a repeated workspace name: got {body}"
    );
}

/// The published bounds of `executionPriority` — `@range(min: 0, max: 2)` on
/// `StartPipelineExecution`'s input (smithy_query query="operation"
/// operation="StartPipelineExecution").
const PRIORITY_MIN: i64 = 0;
const PRIORITY_MAX: i64 = 2;

/// The priority an execution that names none runs at, from the member's own doc:
/// "Defaults to 2 when not specified."
const DEFAULT_PRIORITY: i64 = 2;

#[tokio::test]
async fn an_execution_records_the_priority_and_the_version_it_started_against() {
    let router = router();
    create_workspace(&router, WORKSPACE).await;
    create_task(&router, WORKSPACE, "alpha", &[], &[]).await;
    let (status, created) = create_pipeline(
        &router,
        WORKSPACE,
        PIPELINE,
        &[],
        &[Node::new("one", "alpha")],
    )
    .await;
    assert_eq!(status, 200, "create pipeline: got {status} {created}");
    let first_version = FIRST_PIPELINE_VERSION.to_string();

    // The rows differ in the priority the start names: none at all, each published
    // bound of the modelled range, and the value between them. Each row starts its
    // OWN execution of the SAME pipeline, so what a later read reports can only
    // have come from that execution's stored record.
    let cases: [(&str, Option<i64>, i64); 4] = [
        ("no priority named", None, DEFAULT_PRIORITY),
        ("the range minimum", Some(PRIORITY_MIN), PRIORITY_MIN),
        (
            "between the bounds",
            Some(PRIORITY_MIN + 1),
            PRIORITY_MIN + 1,
        ),
        ("the range maximum", Some(PRIORITY_MAX), PRIORITY_MAX),
    ];
    let mut started: Vec<(&str, String, i64)> = Vec::new();
    for (case, requested, expected) in cases {
        let body = match requested {
            Some(priority) => json!({ "executionPriority": priority }),
            None => json!({}),
        };
        let (status, answer) = start_execution(&router, WORKSPACE, PIPELINE, body).await;
        assert_eq!(status, 202, "case {case:?}: start got {status} {answer}");
        let id = answer["pipelineExecutionId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            is_modelled_id(&id),
            "case {case:?}: expected a modelled execution id, got {id:?}"
        );
        assert!(
            started.iter().all(|(_, earlier, _)| earlier != &id),
            "case {case:?}: expected an id no earlier start minted, got {id:?}"
        );
        started.push((case, id, expected));
    }

    for (case, id, expected) in &started {
        let (status, body) = describe_execution(&router, WORKSPACE, PIPELINE, id, "").await;
        assert_eq!(status, 200, "case {case:?}: describe got {status} {body}");
        assert_eq!(
            body["executionPriority"].as_i64(),
            Some(*expected),
            "case {case:?}: expected priority {expected}, got {body}"
        );
        assert_eq!(
            body["pipelineVersion"].as_str(),
            Some(first_version.as_str()),
            "case {case:?}: expected the pipeline version the start ran against \
             ({first_version}), got {body}"
        );
        assert_eq!(
            body["status"]["state"].as_str(),
            Some("NOT_STARTED"),
            "case {case:?}: nothing ran, so the execution is NOT_STARTED, got {body}"
        );
    }

    // One step past each published bound is outside the modelled range, so the
    // start is refused rather than recorded.
    for (case, priority) in [
        ("one below the range minimum", PRIORITY_MIN - 1),
        ("one above the range maximum", PRIORITY_MAX + 1),
    ] {
        let (status, body) = start_execution(
            &router,
            WORKSPACE,
            PIPELINE,
            json!({ "executionPriority": priority }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a priority outside the modelled range must be refused, \
             got {status} {body}"
        );
    }

    // A refused start writes nothing, so every execution above still reports the
    // priority it was started with.
    for (case, id, expected) in &started {
        let (status, body) = describe_execution(&router, WORKSPACE, PIPELINE, id, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: describe after the refusals got {status} {body}"
        );
        assert_eq!(
            body["executionPriority"].as_i64(),
            Some(*expected),
            "case {case:?}: a refused start must not change a stored execution, got {body}"
        );
    }

    // An execution runs against the pipeline's CURRENT version, so a start after an
    // update records the version that update wrote, runs the DAG that version
    // declares, and leaves every earlier execution on the version it started
    // against.
    let (status, updated) = call(
        &router,
        "PUT",
        &format!("/workspaces/{WORKSPACE}/pipelines/{PIPELINE}"),
        Some(json!({ "computations": [Node::new("two", "alpha").to_json()] })),
    )
    .await;
    assert_eq!(status, 200, "update pipeline: got {status} {updated}");
    let next_version = (FIRST_PIPELINE_VERSION + 1).to_string();
    assert_eq!(
        updated["version"].as_str(),
        Some(next_version.as_str()),
        "an update writes the next version, got {updated}"
    );

    let after_update = start_plain(&router, WORKSPACE, PIPELINE).await;
    let (status, body) = describe_execution(&router, WORKSPACE, PIPELINE, &after_update, "").await;
    assert_eq!(
        status, 200,
        "case \"after an update\": describe got {status} {body}"
    );
    assert_eq!(
        body["pipelineVersion"].as_str(),
        Some(next_version.as_str()),
        "case \"after an update\": expected version {next_version}, got {body}"
    );
    assert_eq!(
        reported_nodes(&body),
        vec!["two".to_string()],
        "case \"after an update\": the execution runs the updated DAG, got {body}"
    );
    for (case, id, _) in &started {
        let (status, body) = describe_execution(&router, WORKSPACE, PIPELINE, id, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: describe after the update got {status} {body}"
        );
        assert_eq!(
            body["pipelineVersion"].as_str(),
            Some(first_version.as_str()),
            "case {case:?}: an execution keeps the version it started against \
             ({first_version}), got {body}"
        );
    }
}

/// The bottom of `failedExecutionRetentionInHours`'s modelled range.
///
/// Source: `smithy_query(query="shape",
/// shape="ArtifactsPersistenceConfiguration")` — `@range(min: 0, max: 168)`.
const RETENTION_MIN: i64 = 0;

/// The top of that range; see [`RETENTION_MIN`].
const RETENTION_MAX: i64 = 168;

/// `/workspaces/{workspaceName}/pipelines/{pipelineName}`, the pipeline a read
/// and an update address.
fn pipeline_uri(workspace: &str, pipeline: &str) -> String {
    format!("/workspaces/{workspace}/pipelines/{pipeline}")
}

/// Create a pipeline out of `nodes`, retaining its failed executions' artifacts
/// for `hours` when a retention is given at all.
async fn create_pipeline_retaining(
    router: &MultiServiceRouter,
    workspace: &str,
    pipeline: &str,
    nodes: &[Node],
    hours: Option<i64>,
) -> (u16, Value) {
    let computations: Vec<Value> = nodes.iter().map(Node::to_json).collect();
    let mut body = json!({ "pipelineName": pipeline, "computations": computations });
    let object = body.as_object_mut().expect("an object body");
    if let Some(hours) = hours {
        object.insert(
            "artifactsPersistenceConfiguration".to_string(),
            json!({ "failedExecutionRetentionInHours": hours }),
        );
    }
    call(
        router,
        "POST",
        &format!("/workspaces/{workspace}/pipelines"),
        Some(body),
    )
    .await
}

/// The `failedExecutionRetentionInHours` a body reports, and `None` when it
/// reports no configuration at all.
fn reported_retention(body: &Value) -> Option<i64> {
    body["artifactsPersistenceConfiguration"]["failedExecutionRetentionInHours"].as_i64()
}

/// `DescribePipeline` on `pipeline`, asserting it was answered.
async fn described_pipeline(
    router: &MultiServiceRouter,
    workspace: &str,
    pipeline: &str,
) -> Value {
    let (status, body) = call(router, "GET", &pipeline_uri(workspace, pipeline), None).await;
    assert_eq!(status, 200, "describe pipeline: got {status} {body}");
    body
}

/// `DeletePipelineExecutionArtifacts` on one execution.
async fn delete_artifacts(
    router: &MultiServiceRouter,
    workspace: &str,
    pipeline: &str,
    id: &str,
) -> (u16, Value) {
    call(
        router,
        "DELETE",
        &format!("/workspaces/{workspace}/pipelines/{pipeline}/executions/{id}/artifacts"),
        None,
    )
    .await
}

/// `RedrivePipelineExecution` on one execution, with `body` as the request.
async fn redrive(
    router: &MultiServiceRouter,
    workspace: &str,
    pipeline: &str,
    id: &str,
    body: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/workspaces/{workspace}/pipelines/{pipeline}/executions/{id}/redrive"),
        Some(body),
    )
    .await
}

/// Put a stored execution's RUN into `run_state` as of `ended_at`, with the
/// compute nodes `failed_nodes` names FAILED with it.
///
/// Nothing in this emulator runs a compute node's container image, so no
/// recorded execution's run reaches a terminal state on its own. The two
/// operations below are about the state the RECORD stands in, and this is what
/// puts one record in each state their rules distinguish — the way the
/// query-cancellation suite seeds the statuses a run cannot be waited into.
fn seed_run(
    engine: &engine::InMemoryEngine,
    pipeline_execution_id: &str,
    run_state: &str,
    ended_at: Option<SystemTime>,
    failed_nodes: &[&str],
) {
    let state = service_state(engine).expect("the IoT SiteWise store");
    let mut store = state.lock();
    let execution = store
        .pipeline_executions
        .get_mut(pipeline_execution_id)
        .expect("a started execution");
    execution.run_state = run_state.to_string();
    execution.end_time = ended_at;
    for node in &mut execution.compute_nodes {
        if failed_nodes.contains(&node.compute_node_name.as_str()) {
            node.state = EXECUTION_STATE_FAILED.to_string();
            // A node that FAILED has been attempted, so its attempt number is 1: "the
            // first attempt is 1, and the value increases each time the compute node is
            // re-driven", which is what a re-drive of this node must then report.
            node.attempts = 1;
        }
    }
}

/// Backdate the recorded deletion of one execution's retained artifacts to `at`,
/// so the suite observes the status the clock has since made due without waiting
/// for it.
fn backdate_artifacts_deletion(
    engine: &engine::InMemoryEngine,
    pipeline_execution_id: &str,
    at: SystemTime,
) {
    let state = service_state(engine).expect("the IoT SiteWise store");
    let mut store = state.lock();
    let execution = store
        .pipeline_executions
        .get_mut(pipeline_execution_id)
        .expect("a started execution");
    assert!(
        execution.artifacts_deletion_requested_at.is_some(),
        "backdating a deletion nothing recorded"
    );
    execution.artifacts_deletion_requested_at = Some(at);
}

#[tokio::test]
async fn artifacts_persistence_configuration_round_trips_and_an_execution_captures_it() {
    // The rows span the retention the modelled range admits — both published
    // bounds and a value between them — and one step past each bound, which the
    // boundary refuses before the handler runs.
    let cases: [(&str, i64, u16); 5] = [
        ("the bottom of the range", RETENTION_MIN, 200),
        ("a day", 24, 200),
        ("the top of the range", RETENTION_MAX, 200),
        ("one below the bottom", RETENTION_MIN - 1, 400),
        ("one above the top", RETENTION_MAX + 1, 400),
    ];

    for (case, hours, expected) in cases {
        let router = router();
        create_workspace(&router, WORKSPACE).await;
        create_task(&router, WORKSPACE, "alpha", &[], &[]).await;
        let nodes = [Node::new("only", "alpha")];
        let (status, body) =
            create_pipeline_retaining(&router, WORKSPACE, PIPELINE, &nodes, Some(hours)).await;
        assert_eq!(
            status, expected,
            "case {case:?}: create pipeline got {status} {body}"
        );
        if expected != 200 {
            continue;
        }

        let read = described_pipeline(&router, WORKSPACE, PIPELINE).await;
        assert_eq!(
            reported_retention(&read),
            Some(hours),
            "case {case:?}: the pipeline reports the retention it was created with, got {read}"
        );

        // The execution captures the EFFECTIVE configuration at the call that
        // starts it.
        let id = start_plain(&router, WORKSPACE, PIPELINE).await;
        let (status, execution) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: describe execution got {status} {execution}"
        );
        assert_eq!(
            reported_retention(&execution),
            Some(hours),
            "case {case:?}: the execution captured the pipeline's retention, got {execution}"
        );
        // Nothing has run, so nothing is retained: an execution that does not
        // participate in the retained-artifact lifecycle reports no status for
        // it and no expiry, and a node nothing has attempted has no attempt
        // number.
        assert!(
            execution["artifactsPersistenceStatus"].is_null(),
            "case {case:?}: an execution with no retained artifacts reports no status, \
             got {execution}"
        );
        assert!(
            execution["artifactsPersistenceExpiresAt"].is_null(),
            "case {case:?}: an execution with no retained artifacts reports no expiry, \
             got {execution}"
        );
        assert!(
            reported_node(&execution, "only")["attemptNumber"].is_null(),
            "case {case:?}: a node nothing has attempted reports no attempt number, \
             got {execution}"
        );

        // "If omitted, the existing configuration is preserved."
        let (status, body) = call(
            &router,
            "PUT",
            &pipeline_uri(WORKSPACE, PIPELINE),
            Some(json!({ "description": "unchanged retention" })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: update without a retention got {status} {body}"
        );
        let read = described_pipeline(&router, WORKSPACE, PIPELINE).await;
        assert_eq!(
            reported_retention(&read),
            Some(hours),
            "case {case:?}: an update that omits the retention preserves it, got {read}"
        );

        // A present one replaces it — and leaves the execution that captured the
        // earlier one reporting what it captured.
        let replaced = if hours == RETENTION_MAX {
            RETENTION_MIN
        } else {
            RETENTION_MAX
        };
        let (status, body) = call(
            &router,
            "PUT",
            &pipeline_uri(WORKSPACE, PIPELINE),
            Some(json!({
                "artifactsPersistenceConfiguration": {
                    "failedExecutionRetentionInHours": replaced,
                },
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: update with a retention got {status} {body}"
        );
        let read = described_pipeline(&router, WORKSPACE, PIPELINE).await;
        assert_eq!(
            reported_retention(&read),
            Some(replaced),
            "case {case:?}: an update replaces the retention, got {read}"
        );
        let (status, execution) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: describe execution after the update got {status} {execution}"
        );
        assert_eq!(
            reported_retention(&execution),
            Some(hours),
            "case {case:?}: the captured configuration is unaffected by a later update \
             to the pipeline, got {execution}"
        );
    }

    // A pipeline created without one retains nothing, and neither its read nor
    // an execution of it reports a configuration it never carried.
    let router = router();
    create_workspace(&router, WORKSPACE).await;
    create_task(&router, WORKSPACE, "alpha", &[], &[]).await;
    let nodes = [Node::new("only", "alpha")];
    let (status, body) =
        create_pipeline_retaining(&router, WORKSPACE, PIPELINE, &nodes, None).await;
    assert_eq!(status, 200, "create pipeline got {status} {body}");
    let read = described_pipeline(&router, WORKSPACE, PIPELINE).await;
    assert!(
        read["artifactsPersistenceConfiguration"].is_null(),
        "a pipeline created with no retention reports none, got {read}"
    );
    let id = start_plain(&router, WORKSPACE, PIPELINE).await;
    let (status, execution) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
    assert_eq!(status, 200, "describe execution got {status} {execution}");
    assert!(
        execution["artifactsPersistenceConfiguration"].is_null(),
        "an execution of a pipeline that retains nothing reports no configuration, \
         got {execution}"
    );
}

#[tokio::test]
async fn retained_artifacts_are_deleted_only_for_a_failed_execution() {
    let (router, engine) = router_with_engine();
    create_workspace(&router, WORKSPACE).await;
    create_task(&router, WORKSPACE, "alpha", &[], &[]).await;
    let nodes = [Node::new("only", "alpha")];
    let (status, body) =
        create_pipeline_retaining(&router, WORKSPACE, PIPELINE, &nodes, Some(RETENTION_MAX)).await;
    assert_eq!(status, 200, "create pipeline got {status} {body}");
    let now = SystemTime::now();

    // The rows span the `PipelineExecutionState` values an execution can stand
    // in (`smithy_query(query="shape", shape="PipelineExecutionState")` —
    // NOT_STARTED | RUNNING | SUCCEEDED | FAILED | CANCELLING | CANCELLED):
    // only the FAILED row retains anything to delete.
    let cases: [(&str, &str, bool); 4] = [
        ("not started", EXECUTION_STATE_NOT_STARTED, false),
        ("running", EXECUTION_STATE_RUNNING, false),
        // SUCCEEDED is a terminal state of the same enum; it retains nothing,
        // because only a failed execution's artifacts are retained.
        ("succeeded", "SUCCEEDED", false),
        ("failed", EXECUTION_STATE_FAILED, true),
    ];

    for (case, run_state, deletable) in cases {
        let id = start_plain(&router, WORKSPACE, PIPELINE).await;
        let ended_at = (run_state != EXECUTION_STATE_NOT_STARTED
            && run_state != EXECUTION_STATE_RUNNING)
            .then_some(now);
        seed_run(&engine, &id, run_state, ended_at, &[]);

        let (status, read) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: describe execution got {status} {read}"
        );
        let expected_status = deletable.then_some(ARTIFACTS_PERSISTENCE_AVAILABLE);
        assert_eq!(
            read["artifactsPersistenceStatus"].as_str(),
            expected_status,
            "case {case:?}: expected artifacts status {expected_status:?}, got {read}"
        );

        let (status, body) = delete_artifacts(&router, WORKSPACE, PIPELINE, &id).await;
        if !deletable {
            assert_eq!(
                status, 409,
                "case {case:?}: an execution that is not FAILED retains nothing to \
                 delete, got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "ConflictingOperationException",
                "case {case:?}: unexpected error code in {body}"
            );
            assert_eq!(
                error_message(&body),
                format!(
                    "The pipeline execution {id} is in the {run_state} state; the retained \
                     artifacts of only a FAILED execution can be deleted."
                ),
                "case {case:?}: unexpected message in {body}"
            );
            assert_eq!(
                body["resourceId"].as_str(),
                Some(id.as_str()),
                "case {case:?}: the conflict names the execution, got {body}"
            );
            assert_eq!(
                body["resourceArn"].as_str(),
                Some(
                    format!(
                        "arn:aws:iotsitewise:{REGION}:{}:pipeline/{WORKSPACE}/{PIPELINE}",
                        account_id()
                    )
                    .as_str()
                ),
                "case {case:?}: the conflict names the pipeline's ARN, got {body}"
            );
            continue;
        }

        // The deletion is asynchronous: it answers DELETING and a read agrees.
        assert_eq!(
            status, 202,
            "case {case:?}: deleting a FAILED execution's artifacts got {status} {body}"
        );
        assert_eq!(
            body["artifactsPersistenceStatus"].as_str(),
            Some(ARTIFACTS_PERSISTENCE_DELETING),
            "case {case:?}: a recorded deletion is in flight, got {body}"
        );
        let (_, read) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
        assert_eq!(
            read["artifactsPersistenceStatus"].as_str(),
            Some(ARTIFACTS_PERSISTENCE_DELETING),
            "case {case:?}: a read agrees with the deletion's own answer, got {read}"
        );

        // Idempotent: a repeat reports the status the first call left.
        let (status, again) = delete_artifacts(&router, WORKSPACE, PIPELINE, &id).await;
        assert_eq!(
            status, 202,
            "case {case:?}: a repeat deletion got {status} {again}"
        );
        assert_eq!(
            again["artifactsPersistenceStatus"].as_str(),
            Some(ARTIFACTS_PERSISTENCE_DELETING),
            "case {case:?}: a repeat reports the status in flight, got {again}"
        );

        // Once the recorded deletion falls due the artifacts are DELETED, and a
        // further call says so rather than deleting a second time.
        backdate_artifacts_deletion(&engine, &id, now - Duration::from_secs(3_600));
        let (_, read) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
        assert_eq!(
            read["artifactsPersistenceStatus"].as_str(),
            Some(ARTIFACTS_PERSISTENCE_DELETED),
            "case {case:?}: the deletion falls due, got {read}"
        );
        let (status, done) = delete_artifacts(&router, WORKSPACE, PIPELINE, &id).await;
        assert_eq!(
            status, 202,
            "case {case:?}: deleting deleted artifacts got {status} {done}"
        );
        assert_eq!(
            done["artifactsPersistenceStatus"].as_str(),
            Some(ARTIFACTS_PERSISTENCE_DELETED),
            "case {case:?}: a call on deleted artifacts reports DELETED, got {done}"
        );
    }

    // Retention is counted from the failure: a failed execution whose retention
    // has run out holds nothing either, and one of a pipeline that retains
    // nothing never held anything.
    let expired = start_plain(&router, WORKSPACE, PIPELINE).await;
    seed_run(
        &engine,
        &expired,
        EXECUTION_STATE_FAILED,
        // RETENTION_MAX hours is the pipeline's retention, so a failure that
        // long ago is exactly at the boundary the artifacts expire on.
        Some(now - Duration::from_secs(RETENTION_MAX as u64 * 3_600)),
        &[],
    );
    let (_, read) = describe_execution(&router, WORKSPACE, PIPELINE, &expired, "").await;
    assert_eq!(
        read["artifactsPersistenceStatus"].as_str(),
        Some(ARTIFACTS_PERSISTENCE_DELETED),
        "artifacts whose retention has run out are gone, got {read}"
    );

    // The absences: a workspace, a pipeline and an execution this store does not
    // hold, each reported where the path names it.
    let held = start_plain(&router, WORKSPACE, PIPELINE).await;
    let absent_id = "11111111-2222-3333-4444-555555555555";
    let cases: [(&str, &str, &str, &str, String); 3] = [
        (
            "a workspace this service does not hold",
            "no-such-workspace",
            PIPELINE,
            &held,
            "Workspace with ID no-such-workspace not found".to_string(),
        ),
        (
            "a pipeline that workspace does not hold",
            WORKSPACE,
            "no-such-pipeline",
            &held,
            "Pipeline with ID no-such-pipeline not found".to_string(),
        ),
        (
            "an execution that pipeline does not hold",
            WORKSPACE,
            PIPELINE,
            absent_id,
            format!("Pipeline Execution with ID {absent_id} not found"),
        ),
    ];
    for (case, workspace, pipeline, id, expected) in &cases {
        let (status, body) = delete_artifacts(&router, workspace, pipeline, id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: unexpected error code in {body}"
        );
        assert_eq!(
            error_message(&body),
            expected.as_str(),
            "case {case:?}: unexpected message in {body}"
        );
    }
}

#[tokio::test]
async fn a_redrive_accepts_only_the_failed_compute_nodes_of_an_execution() {
    let (router, engine) = router_with_engine();
    create_workspace(&router, WORKSPACE).await;
    create_task(&router, WORKSPACE, "alpha", &[], &[]).await;
    let nodes = [
        Node::new("extract", "alpha"),
        Node::after("load", "alpha", &["extract"]),
    ];
    let (status, body) =
        create_pipeline_retaining(&router, WORKSPACE, PIPELINE, &nodes, Some(RETENTION_MAX)).await;
    assert_eq!(status, 200, "create pipeline got {status} {body}");
    let now = SystemTime::now();

    // The rows span the refusals the operation documents and the two ways it
    // accepts a re-drive: the execution's state, the state of the nodes it
    // holds, and whether the request names nodes at all.
    //
    // (case, run state, nodes seeded FAILED, names the request carries,
    //  the nodes the answer must carry — `None` for a refusal)
    type RedriveCase = (
        &'static str,
        &'static str,
        &'static [&'static str],
        Option<&'static [&'static str]>,
        Option<&'static [&'static str]>,
    );
    let cases: [RedriveCase; 7] = [
        (
            "not started, so neither FAILED nor RUNNING",
            EXECUTION_STATE_NOT_STARTED,
            &[],
            None,
            None,
        ),
        (
            "running with no failed node",
            EXECUTION_STATE_RUNNING,
            &[],
            None,
            None,
        ),
        (
            "failed with no failed node",
            EXECUTION_STATE_FAILED,
            &[],
            None,
            None,
        ),
        (
            "failed with one failed node, naming none",
            EXECUTION_STATE_FAILED,
            &["load"],
            None,
            Some(&["load"]),
        ),
        (
            "failed with two failed nodes, naming none",
            EXECUTION_STATE_FAILED,
            &["extract", "load"],
            None,
            Some(&["extract", "load"]),
        ),
        (
            "naming the failed node of two",
            EXECUTION_STATE_FAILED,
            &["extract", "load"],
            Some(&["load"]),
            Some(&["load"]),
        ),
        (
            "naming a node that is not failed",
            EXECUTION_STATE_FAILED,
            &["load"],
            Some(&["extract"]),
            None,
        ),
    ];

    for (case, run_state, failed_nodes, named, accepted) in cases {
        let id = start_plain(&router, WORKSPACE, PIPELINE).await;
        let ended_at = (run_state == EXECUTION_STATE_FAILED).then_some(now);
        seed_run(&engine, &id, run_state, ended_at, failed_nodes);

        let body = match named {
            Some(names) => json!({ "computeNodeNames": names }),
            None => json!({}),
        };
        let (status, answer) = redrive(&router, WORKSPACE, PIPELINE, &id, body).await;
        let Some(accepted) = accepted else {
            assert_eq!(
                status, 409,
                "case {case:?}: expected the modelled conflict, got {status} {answer}"
            );
            assert_eq!(
                error_code(&answer),
                "ConflictingOperationException",
                "case {case:?}: unexpected error code in {answer}"
            );
            assert_eq!(
                answer["resourceId"].as_str(),
                Some(id.as_str()),
                "case {case:?}: the conflict names the execution, got {answer}"
            );
            // A refused re-drive writes nothing: every node stands where it did.
            let (_, read) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
            for node in ["extract", "load"] {
                let expected = if failed_nodes.contains(&node) {
                    EXECUTION_STATE_FAILED
                } else {
                    EXECUTION_STATE_NOT_STARTED
                };
                assert_eq!(
                    reported_node(&read, node)["status"]["state"].as_str(),
                    Some(expected),
                    "case {case:?}: {node} must still be {expected}, got {read}"
                );
            }
            continue;
        };

        assert_eq!(
            status, 202,
            "case {case:?}: a re-drive of failed nodes got {status} {answer}"
        );
        assert_eq!(
            answer["pipelineExecutionId"].as_str(),
            Some(id.as_str()),
            "case {case:?}: the answer names the execution it re-drove, got {answer}"
        );
        let reported: Vec<String> = answer["computeNodeNames"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .map(|name| name.as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            reported,
            accepted
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the accepted nodes {accepted:?}, got {answer}"
        );

        // The accepted nodes left FAILED for a fresh attempt, the ones that did
        // not fail are untouched, and the execution is running again.
        let (_, read) = describe_execution(&router, WORKSPACE, PIPELINE, &id, "").await;
        assert_eq!(
            read["status"]["state"].as_str(),
            Some(EXECUTION_STATE_RUNNING),
            "case {case:?}: a re-driven execution is running again, got {read}"
        );
        for node in ["extract", "load"] {
            let detail = reported_node(&read, node);
            if accepted.contains(&node) {
                assert_eq!(
                    detail["status"]["state"].as_str(),
                    Some(EXECUTION_STATE_QUEUED),
                    "case {case:?}: {node} was accepted for re-drive, got {read}"
                );
                assert_eq!(
                    detail["attemptNumber"].as_i64(),
                    Some(2),
                    "case {case:?}: {node}'s re-drive is the attempt past the one that \
                     failed, got {read}"
                );
            } else {
                let expected = if failed_nodes.contains(&node) {
                    EXECUTION_STATE_FAILED
                } else {
                    EXECUTION_STATE_NOT_STARTED
                };
                assert_eq!(
                    detail["status"]["state"].as_str(),
                    Some(expected),
                    "case {case:?}: {node} was not re-driven, got {read}"
                );
                // A node that failed carries the attempt that failed; one nothing has
                // attempted carries none.
                let attempts = failed_nodes.contains(&node).then_some(1);
                assert_eq!(
                    detail["attemptNumber"].as_i64(),
                    attempts,
                    "case {case:?}: expected {node} at attempt {attempts:?}, got {read}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_redrive_is_refused_where_the_execution_has_nothing_to_re_run_from() {
    let (router, engine) = router_with_engine();
    create_workspace(&router, WORKSPACE).await;
    create_task(&router, WORKSPACE, "alpha", &[], &[]).await;
    let nodes = [Node::new("only", "alpha")];
    let (status, body) =
        create_pipeline_retaining(&router, WORKSPACE, PIPELINE, &nodes, Some(1)).await;
    assert_eq!(status, 200, "create pipeline got {status} {body}");
    let now = SystemTime::now();

    // A FAILED execution whose retained artifacts are gone — expired, or taken
    // by a deletion — can no longer be re-driven, however many of its nodes are
    // FAILED.
    let expired = start_plain(&router, WORKSPACE, PIPELINE).await;
    seed_run(
        &engine,
        &expired,
        EXECUTION_STATE_FAILED,
        Some(now - Duration::from_secs(2 * 3_600)),
        &["only"],
    );
    let deleted = start_plain(&router, WORKSPACE, PIPELINE).await;
    seed_run(&engine, &deleted, EXECUTION_STATE_FAILED, Some(now), &["only"]);
    let (status, body) = delete_artifacts(&router, WORKSPACE, PIPELINE, &deleted).await;
    assert_eq!(status, 202, "delete artifacts got {status} {body}");

    for (case, id) in [("expired", &expired), ("being deleted", &deleted)] {
        let (status, body) = redrive(&router, WORKSPACE, PIPELINE, id, json!({})).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected the modelled conflict, got {status} {body}"
        );
        assert_eq!(
            error_message(&body),
            format!(
                "The retained artifacts of the pipeline execution {id} are no longer \
                 available, so it can no longer be re-driven."
            ),
            "case {case:?}: unexpected message in {body}"
        );
    }

    // A name this execution holds no compute node under addresses nothing.
    let failed = start_plain(&router, WORKSPACE, PIPELINE).await;
    seed_run(&engine, &failed, EXECUTION_STATE_FAILED, Some(now), &["only"]);
    let (status, body) = redrive(
        &router,
        WORKSPACE,
        PIPELINE,
        &failed,
        json!({ "computeNodeNames": ["no-such-node"] }),
    )
    .await;
    assert_eq!(status, 404, "a node nothing holds: got {status} {body}");
    assert_eq!(
        error_message(&body),
        "Compute Node with ID no-such-node not found",
        "a node nothing holds: unexpected message in {body}"
    );

    // `clientToken` makes the re-drive idempotent: the SAME request under that
    // token replays the answer and re-drives nothing a second time, while a
    // DIFFERENT request under it is the modelled conflict.
    let token = "11111111-2222-3333-4444-555555555555";
    let (status, first) = redrive(
        &router,
        WORKSPACE,
        PIPELINE,
        &failed,
        json!({ "clientToken": token }),
    )
    .await;
    assert_eq!(status, 202, "the first re-drive got {status} {first}");
    let (status, replayed) = redrive(
        &router,
        WORKSPACE,
        PIPELINE,
        &failed,
        json!({ "clientToken": token }),
    )
    .await;
    assert_eq!(status, 202, "the retry got {status} {replayed}");
    assert_eq!(
        replayed, first,
        "a retry under the same token replays the original answer"
    );
    let (_, read) = describe_execution(&router, WORKSPACE, PIPELINE, &failed, "").await;
    assert_eq!(
        reported_node(&read, "only")["attemptNumber"].as_i64(),
        Some(2),
        "a retry re-drives nothing a second time, got {read}"
    );

    let (status, body) = redrive(
        &router,
        WORKSPACE,
        PIPELINE,
        &failed,
        json!({ "clientToken": token, "computeNodeNames": ["only"] }),
    )
    .await;
    assert_eq!(
        status, 409,
        "another request under a spent token: got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "ConflictingOperationException",
        "another request under a spent token: unexpected error code in {body}"
    );
}
