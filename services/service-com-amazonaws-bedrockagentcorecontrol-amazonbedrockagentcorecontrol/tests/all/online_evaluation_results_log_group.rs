// SPDX-License-Identifier: CC0-1.0

//! Where an online evaluation's RESULTS are written: the output configuration this service
//! resolves for a configuration, and the CloudWatch Logs group it creates for it.
//!
//! The rule under test: **an online evaluation configuration whose results go to a dedicated
//! results log group is stored and reported with the group they are written to — the one the
//! caller named, or the service-managed group under this service's reserved
//! `/aws/bedrock-agentcore/evaluations/` namespace when the caller named none — and that group
//! exists in CloudWatch Logs from the served write onward.** So a client that creates a
//! configuration without an `outputConfig` still reads the destination off the configuration
//! and finds the group there, which is the one piece of information needed to read, query or
//! clean up the results.
//!
//! Sources: `OutputConfig.cloudWatchConfig` is `@required` and
//! `CloudWatchOutputConfig.resultDestination` defaults to `DEDICATED_LOG_GROUP`, with
//! `SOURCE_LOG_GROUP` writing results "back to the log group that the agent traces were read
//! from"; `logGroupName`'s own documentation states "An existing log group is used as-is;
//! otherwise the service creates it" and names the reserved namespace as the one
//! "this configuration's own service-managed default group" lives under
//! (`smithy_query(query="shape", shape="OutputConfig,CloudWatchOutputConfig")`).
//!
//! Every row drives the operations as a client does — one shared engine behind one router,
//! with the emulator's own CloudWatch Logs mounted beside the control plane, which is what the
//! assembled emulator is — and reads the group through that service's own front door
//! (`DescribeLogGroups`), so what is asserted is a group CloudWatch Logs really holds.
//!
//! What the rows span: whether the write names an output configuration at all, whether it
//! names the destination, whether it names a group of its own, which destination it names, the
//! other member of the configuration beside them, the Region the request is signed for, and
//! whether the configuration arrives on a create or on an update.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The Region the rows are signed for unless one names another.
const REGION: &str = "us-east-1";

/// The namespace this service holds a configuration's own service-managed results group under.
/// Spelled out here rather than read off the implementation, so a drift in it is a failing
/// test.
const RESULTS_PREFIX: &str = "/aws/bedrock-agentcore/evaluations/";

/// The two values of `ResultDestination`.
const DEDICATED: &str = "DEDICATED_LOG_GROUP";
const SOURCE: &str = "SOURCE_LOG_GROUP";

/// An IAM role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
/// No IAM is mounted, so nothing is known about the role and the role gate refuses nothing:
/// what each row turns on is the results destination.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AgentCoreEvaluation";

/// How long a poll for the clock-owed `ACTIVE` keeps looking, and how long it waits between
/// looks. Generous: the condition is what the test waits for, not a duration.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// The emulator the rows run against: the control plane, and CloudWatch Logs beside it on the
/// one shared engine.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // `default()` registers no authenticator, so the suite exercises routing and the handlers
    // rather than this process's SigV4 keys.
    let mut router = MultiServiceRouter::default();
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// One answer from the emulator: its status and its JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn of(response: http::Response<Bytes>) -> Self {
        let status = response.status().as_u16();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Self { status, body }
    }
}

/// One `restJson1` request to the control plane, signed for `region` — which is what the router
/// routes on and what the handlers read the Region from.
async fn control(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    body: Option<&Value>,
) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    );
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization)
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    Answer::of(router.dispatch(request).await)
}

async fn create_config(router: &MultiServiceRouter, region: &str, body: &Value) -> Answer {
    control(
        router,
        "POST",
        "/online-evaluation-configs/create",
        region,
        Some(body),
    )
    .await
}

async fn get_config(router: &MultiServiceRouter, region: &str, id: &str) -> Answer {
    control(
        router,
        "GET",
        &format!("/online-evaluation-configs/{id}"),
        region,
        None,
    )
    .await
}

async fn update_config(
    router: &MultiServiceRouter,
    region: &str,
    id: &str,
    body: &Value,
) -> Answer {
    control(
        router,
        "PUT",
        &format!("/online-evaluation-configs/{id}"),
        region,
        Some(body),
    )
    .await
}

/// Every log group CloudWatch Logs reports under `prefix` in `region`, as a client reads them
/// (`awsJson1_1`, `Logs_20140328.DescribeLogGroups`).
async fn log_group_names(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    prefix: &str,
) -> Vec<String> {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/logs/aws4_request, \
         SignedHeaders=host, Signature=abc"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://logs.{region}.amazonaws.com/"))
        .header("authorization", authorization)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", "Logs_20140328.DescribeLogGroups")
        .body(Bytes::from(
            serde_json::to_vec(&json!({"logGroupNamePrefix": prefix}))
                .expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let answer = Answer::of(router.dispatch(request).await);
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from DescribeLogGroups, got {} ({})",
        answer.status, answer.body
    );
    answer.body["logGroups"]
        .as_array()
        .map(|groups| {
            groups
                .iter()
                .filter_map(|group| group["logGroupName"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `logGroupName` a response reports for the configuration's results.
fn reported_results_group(body: &Value) -> Option<&str> {
    body["outputConfig"]["cloudWatchConfig"]["logGroupName"].as_str()
}

/// The CloudWatch Logs data source a configuration reads agent traces from, as the one
/// `DataSourceConfig` union member the model declares.
fn data_source() -> Value {
    json!({"cloudWatchLogs": {
        "serviceNames": ["agentservice"],
        "logGroupNames": ["/aws/agentcore/traces"]
    }})
}

/// A create body carrying `output_config` where it names one.
fn create_body(name: &str, output_config: Option<Value>) -> Value {
    let mut body = json!({
        "onlineEvaluationConfigName": name,
        "rule": {"samplingConfig": {"samplingPercentage": 100.0}},
        "dataSourceConfig": data_source(),
        "evaluators": [{"evaluatorId": "Builtin.Helpfulness"}],
        "evaluationExecutionRoleArn": EXECUTION_ROLE,
        "enableOnCreate": false
    });
    if let Some(output_config) = output_config {
        body["outputConfig"] = output_config;
    }
    body
}

/// What a row expects of the configuration's resolved results destination.
enum Expect {
    /// The service-managed group named for the configuration's own id, which this service
    /// CREATES.
    ServiceManaged,
    /// Exactly this group, which the write named itself and this service creates because the
    /// results are written to it.
    Named(&'static str),
    /// Exactly this group, which the results go BACK to: it is the group the traces were read
    /// from, so it is the caller's and this service creates nothing for it.
    SourceGroup(&'static str),
}

impl Expect {
    /// The group the configuration must report, for the configuration whose id is `config_id`.
    fn group(&self, config_id: &str) -> String {
        match self {
            Self::ServiceManaged => format!("{RESULTS_PREFIX}{config_id}"),
            Self::Named(named) | Self::SourceGroup(named) => (*named).to_string(),
        }
    }

    /// Whether this service creates that group as part of the write.
    fn is_created_by_the_service(&self) -> bool {
        !matches!(self, Self::SourceGroup(_))
    }
}

/// One row: a create, and the destination the service must resolve for it.
struct Row {
    case: &'static str,
    /// The name the configuration is created under (`EvaluationConfigName` is
    /// `^[a-zA-Z][a-zA-Z0-9_]{0,47}$`).
    name: &'static str,
    region: &'static str,
    output_config: Option<Value>,
    expected_destination: &'static str,
    expected_group: Expect,
    /// The members of the output configuration the write named that must read back unchanged.
    kept: Vec<(&'static str, Value)>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no output configuration at all",
            name: "resultsDefaulted",
            region: REGION,
            output_config: None,
            expected_destination: DEDICATED,
            expected_group: Expect::ServiceManaged,
            kept: Vec::new(),
        },
        Row {
            case: "an output configuration naming neither the destination nor a group",
            name: "resultsEmptyConfig",
            region: REGION,
            output_config: Some(json!({"cloudWatchConfig": {}})),
            expected_destination: DEDICATED,
            expected_group: Expect::ServiceManaged,
            kept: Vec::new(),
        },
        Row {
            case: "the dedicated destination named without a group",
            name: "resultsDedicated",
            region: REGION,
            output_config: Some(json!({"cloudWatchConfig": {"resultDestination": DEDICATED}})),
            expected_destination: DEDICATED,
            expected_group: Expect::ServiceManaged,
            kept: Vec::new(),
        },
        Row {
            case: "the dedicated destination with a metrics namespace but no group, in another \
                   Region",
            name: "resultsNamespaced",
            region: "us-west-2",
            output_config: Some(json!({"cloudWatchConfig": {
                "resultDestination": DEDICATED,
                "metricsNamespace": "AgentCore/MyEvaluations"
            }})),
            expected_destination: DEDICATED,
            expected_group: Expect::ServiceManaged,
            kept: vec![("metricsNamespace", json!("AgentCore/MyEvaluations"))],
        },
        Row {
            case: "a group the create named itself",
            name: "resultsNamedGroup",
            region: REGION,
            output_config: Some(json!({"cloudWatchConfig": {
                "resultDestination": DEDICATED,
                "logGroupName": "/aws/agentcore/my-results"
            }})),
            expected_destination: DEDICATED,
            expected_group: Expect::Named("/aws/agentcore/my-results"),
            kept: Vec::new(),
        },
        Row {
            case: "results written back to the source log group",
            name: "resultsAtSource",
            region: REGION,
            output_config: Some(json!({"cloudWatchConfig": {
                "resultDestination": SOURCE,
                "logGroupName": "/aws/agentcore/traces"
            }})),
            expected_destination: SOURCE,
            expected_group: Expect::SourceGroup("/aws/agentcore/traces"),
            kept: Vec::new(),
        },
    ]
}

/// The create reports the destination in force, every read of the configuration reports the
/// same one, and the group it names is a group CloudWatch Logs holds.
#[tokio::test]
async fn a_created_config_reports_and_holds_its_results_log_group() {
    let router = router();

    for row in rows() {
        let case = row.case;
        let created = create_config(
            &router,
            row.region,
            &create_body(row.name, row.output_config.clone()),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202 from CreateOnlineEvaluationConfig, got {} ({})",
            created.status, created.body
        );
        let id = text(&created.body, "onlineEvaluationConfigId");
        let expected_group = row.expected_group.group(&id);

        // The create's own answer carries the resolved configuration.
        assert_eq!(
            reported_results_group(&created.body),
            Some(expected_group.as_str()),
            "case {case:?}: the create reports the group the results are written to, got {}",
            created.body
        );

        // ...and so does every read of the configuration, before and after the clock-owed
        // transition to ACTIVE: the read is served off the one record.
        let fetched = get_config(&router, row.region, &id).await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: expected HTTP 200 from GetOnlineEvaluationConfig, got {} ({})",
            fetched.status, fetched.body
        );
        assert_eq!(
            (
                reported_results_group(&fetched.body),
                fetched.body["outputConfig"]["cloudWatchConfig"]["resultDestination"].as_str()
            ),
            (Some(expected_group.as_str()), Some(row.expected_destination)),
            "case {case:?}: the read reports the resolved results destination, got {}",
            fetched.body
        );
        for (member, value) in &row.kept {
            assert_eq!(
                fetched.body["outputConfig"]["cloudWatchConfig"].get(member),
                Some(value),
                "case {case:?}: the read reports the {member} the create named, got {}",
                fetched.body
            );
        }

        let active = poll_until_active(&router, case, row.region, &id).await;
        assert_eq!(
            reported_results_group(&active),
            Some(expected_group.as_str()),
            "case {case:?}: an ACTIVE configuration reports the same destination, got {active}"
        );

        // The group the results are WRITTEN to is one CloudWatch Logs really holds, in the
        // Region the configuration belongs to; a configuration whose results go back to the
        // source group names the caller's own group, which this service creates nothing for.
        if row.expected_group.is_created_by_the_service() {
            let held = log_group_names(&router, case, row.region, &expected_group).await;
            assert!(
                held.contains(&expected_group),
                "case {case:?}: CloudWatch Logs holds the group the results are written to, got \
                 {held:?}"
            );
        }
    }
}

/// A configuration whose results go back to the SOURCE log group has no group of this
/// service's own: nothing is created under the reserved namespace for it, while a
/// configuration that takes the default does have one there.
#[tokio::test]
async fn only_a_dedicated_destination_takes_a_group_in_the_reserved_namespace() {
    let router = router();
    let case = "the reserved namespace";

    let at_source = create_config(
        &router,
        REGION,
        &create_body(
            "reservedAtSource",
            Some(json!({"cloudWatchConfig": {
                "resultDestination": SOURCE,
                "logGroupName": "/aws/agentcore/traces"
            }})),
        ),
    )
    .await;
    assert_eq!(
        at_source.status, 202,
        "case {case:?}: expected HTTP 202 for the source-destination create, got {} ({})",
        at_source.status, at_source.body
    );
    let dedicated = create_config(&router, REGION, &create_body("reservedDefaulted", None)).await;
    assert_eq!(
        dedicated.status, 202,
        "case {case:?}: expected HTTP 202 for the defaulted create, got {} ({})",
        dedicated.status, dedicated.body
    );

    let under_reserved = log_group_names(&router, case, REGION, RESULTS_PREFIX).await;
    let expected = vec![format!(
        "{RESULTS_PREFIX}{}",
        text(&dedicated.body, "onlineEvaluationConfigId")
    )];
    assert_eq!(
        under_reserved, expected,
        "case {case:?}: the reserved namespace holds exactly the service-managed group of the \
         configuration that took the default, got {under_reserved:?}"
    );
}

/// Two configurations do not share one results group: the service-managed name is derived from
/// the configuration's own id, so each has its own.
#[tokio::test]
async fn each_config_takes_its_own_service_managed_group() {
    let router = router();
    let case = "two configurations";

    let mut groups = Vec::new();
    for name in ["ownGroupFirst", "ownGroupSecond"] {
        let created = create_config(&router, REGION, &create_body(name, None)).await;
        assert_eq!(
            created.status, 202,
            "case {case:?} ({name}): expected HTTP 202, got {} ({})",
            created.status, created.body
        );
        let id = text(&created.body, "onlineEvaluationConfigId");
        let reported = reported_results_group(&created.body).unwrap_or_default().to_string();
        assert_eq!(
            reported,
            format!("{RESULTS_PREFIX}{id}"),
            "case {case:?} ({name}): the group is named for the configuration's own id, got {}",
            created.body
        );
        groups.push(reported);
    }
    assert!(
        groups[0] != groups[1],
        "case {case:?}: each configuration takes a group of its own, got {groups:?}"
    );
    let held = log_group_names(&router, case, REGION, RESULTS_PREFIX).await;
    let mut expected = groups.clone();
    expected.sort();
    assert_eq!(
        held, expected,
        "case {case:?}: CloudWatch Logs holds both groups, got {held:?}"
    );
}

/// An update is resolved the same way: a change that names the dedicated destination without a
/// group reports — and creates — the configuration's own service-managed group, and one that
/// names a group of its own keeps it.
#[tokio::test]
async fn an_update_resolves_the_results_destination_too() {
    let router = router();
    let case = "an updated destination";
    let created = create_config(
        &router,
        REGION,
        &create_body(
            "updatedDestination",
            Some(json!({"cloudWatchConfig": {
                "resultDestination": SOURCE,
                "logGroupName": "/aws/agentcore/traces"
            }})),
        ),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: expected HTTP 202 from the create, got {} ({})",
        created.status, created.body
    );
    let id = text(&created.body, "onlineEvaluationConfigId");
    // An update is refused while the create's own work is still under way, so the change is
    // asked once the configuration reports ACTIVE.
    poll_until_active(&router, case, REGION, &id).await;

    // (case, the output configuration the update names, the group it must report)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "the dedicated destination without a group",
            json!({"cloudWatchConfig": {"resultDestination": DEDICATED}}),
            format!("{RESULTS_PREFIX}{id}"),
        ),
        (
            "a group the update names itself",
            json!({"cloudWatchConfig": {
                "resultDestination": DEDICATED,
                "logGroupName": "/aws/agentcore/updated-results"
            }}),
            "/aws/agentcore/updated-results".to_string(),
        ),
    ];

    for (case, output_config, expected_group) in rows {
        let updated = update_config(&router, REGION, &id, &json!({"outputConfig": output_config}))
            .await;
        assert_eq!(
            updated.status, 202,
            "case {case:?}: expected HTTP 202 from UpdateOnlineEvaluationConfig, got {} ({})",
            updated.status, updated.body
        );
        let fetched = get_config(&router, REGION, &id).await;
        assert_eq!(
            reported_results_group(&fetched.body),
            Some(expected_group.as_str()),
            "case {case:?}: the read reports the resolved destination of the change, got {}",
            fetched.body
        );
        let held = log_group_names(&router, case, REGION, &expected_group).await;
        assert!(
            held.contains(&expected_group),
            "case {case:?}: CloudWatch Logs holds the group the change named, got {held:?}"
        );
        // The configuration is UPDATING until the clock owes it ACTIVE again, which the next
        // change waits for.
        poll_until_active(&router, case, REGION, &id).await;
    }
}

/// Look again until the configuration reports `ACTIVE`, which is what a caller polling the
/// status does, and answer that read. The deadline only catches a configuration that never
/// settles at all.
async fn poll_until_active(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    id: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let answer = get_config(router, region, id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the read of {id} is served while polling for ACTIVE, got {} ({})",
            answer.status, answer.body
        );
        if text(&answer.body, "status") == "ACTIVE" {
            return answer.body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {id} never reported ACTIVE, last read {}",
            answer.body
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}
