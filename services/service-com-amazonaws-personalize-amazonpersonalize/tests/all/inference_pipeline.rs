// SPDX-License-Identifier: CC0-1.0

//! The Amazon Personalize provisioning pipeline, end to end over the wire, and the
//! inference it makes reachable.
//!
//! Every case drives the production `MultiServiceRouter` with three services mounted on
//! ONE shared engine — the Personalize control plane (awsJson1_1, `POST /` with
//! `X-Amz-Target: AmazonPersonalize.<Operation>`), Amazon S3 (where the training data
//! is uploaded) and Amazon Personalize Runtime (restJson1, `POST /recommendations`,
//! `/personalize-ranking`, `/action-recommendations`) — so what is asserted is what a
//! signing AWS client would see: routing, deserialization, constraint validation, the
//! handlers, the cross-service read and serialization included.
//!
//! The rule under test: a client provisions a pipeline through the control plane
//! (CreateSchema, CreateDatasetGroup, CreateDataset, CreateDatasetImportJob,
//! CreateSolution, CreateSolutionVersion, CreateCampaign), polling `Describe*` until
//! each resource reports a terminal status, and the inference plane then serves the
//! deployed campaign from the records that pipeline actually imported — with the
//! operation the solution's recipe type names serving it and the other two refusing it.
//!
//! The suites are TABLES: the rows vary what the rule generalises over (the recipe, the
//! data-location form, the import mode, the input list's shape, the failure), and the
//! recorded cases the issue cited — a personalized-ranking round trip, and a
//! USER_PERSONALIZATION campaign refused by the two operations needing another recipe
//! type — are rows among them.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// What a BULK IMPORT being outstanding means for the creates resting on the records it
/// reads — the one stage of this pipeline AWS documents as taking time of its own. A child
/// module of this suite rather than a suite of its own because this crate declares each
/// suite by hand in `tests/all.rs`, a file a fix may not edit; the `#[path]` is what points
/// it into this suite's own directory, since this file is itself reached through one.
#[path = "inference_pipeline/import_readiness.rs"]
mod import_readiness;

/// What the published recipe CATALOG reports, and which of its entries a listing
/// enumerates. A child module for the same reason as the one above it.
#[path = "inference_pipeline/recipe_catalog.rs"]
mod recipe_catalog;

/// The MODELLED outcome every `CreateDatasetImportJob` submission is answered with, and
/// the chain that import carries through to an inference the runtime plane serves. It
/// needs only services this crate's own harness mounts — the control plane, Amazon S3 and
/// the runtime plane on one engine — so it lives here rather than with the cross-service
/// tests, whose one test binary links every service crate. A child module for the same
/// reason as the two above it.
#[path = "inference_pipeline/dataset_import_job_modelled_outcomes.rs"]
mod dataset_import_job_modelled_outcomes;

/// Batch SEGMENT jobs: the audience a job generates for every record it reads out of
/// object storage, over the pipeline this harness provisions through real imports. It needs
/// only the services this harness mounts, and a child module for the same reason as the
/// three above it.
#[path = "inference_pipeline/batch_segment_jobs.rs"]
mod batch_segment_jobs;

/// The region every request is signed for, and every minted ARN is scoped to.
const REGION: &str = "us-east-1";
/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";
/// The bucket the training data is uploaded to.
const BUCKET: &str = "personalize-training-data";

/// The recipes under test. Source: the catalog the control plane resolves `recipeArn`
/// against (`service_com_amazonaws_personalize_amazonpersonalize::state::pipeline::RECIPES`),
/// which carries the recipe ARNs the Amazon Personalize "Choosing a recipe"
/// documentation publishes.
const RANKING_RECIPE: &str = "arn:aws:personalize:::recipe/aws-personalized-ranking";
/// A second `PERSONALIZED_RANKING` recipe, so the rule is tested on an entry the issue
/// did not cite.
const RANKING_RECIPE_V2: &str = "arn:aws:personalize:::recipe/aws-personalized-ranking-v2";
/// The `USER_PERSONALIZATION` recipe.
const USER_RECIPE: &str = "arn:aws:personalize:::recipe/aws-user-personalization";
/// A `RELATED_ITEMS` recipe.
const RELATED_RECIPE: &str = "arn:aws:personalize:::recipe/aws-sims";
/// The `PERSONALIZED_ACTIONS` recipe.
const ACTIONS_RECIPE: &str = "arn:aws:personalize:::recipe/aws-next-best-action";
/// A `USER_SEGMENTATION` recipe, whose results are read in batch rather than deployed
/// in a campaign.
const SEGMENTATION_RECIPE: &str = "arn:aws:personalize:::recipe/aws-item-affinity";

/// `GetRecommendations`: `POST /recommendations`.
const RECOMMENDATIONS: &str = "/recommendations";
/// `GetPersonalizedRanking`: `POST /personalize-ranking`.
const PERSONALIZE_RANKING: &str = "/personalize-ranking";
/// `GetActionRecommendations`: `POST /action-recommendations`.
const ACTION_RECOMMENDATIONS: &str = "/action-recommendations";

/// The statuses a resource reports before its create completes. Source: the model's own
/// documentation — "CREATE PENDING > CREATE IN_PROGRESS > ACTIVE -or- CREATE FAILED".
const TRANSIENT_STATUSES: &[&str] = &["CREATE PENDING", "CREATE IN_PROGRESS"];
/// How long a case waits for a create to reach a terminal status before calling it
/// stuck. Far above the emulator's own create span, so a slow machine does not fail the
/// suite.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(20);

/// How many items the imported interactions mention.
const CATALOG_ITEMS: usize = 10;
/// How many actions the imported action interactions mention.
const CATALOG_ACTIONS: usize = 6;

/// One emulator: the Personalize control plane, the Personalize Runtime inference plane
/// and S3, all on ONE shared engine — which is what the assembled router does.
///
/// The engine is kept beside the router so a case can also drive the CLOCK a stored
/// resource's status is derived from, which is the only way a pipeline this emulator
/// provisioned holds a resource whose create is still outstanding.
struct Pipeline {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Pipeline {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are verified by the emulator, never by a service; this suite is
        // about behaviour, so it signs with a fixed scope and verifies nothing.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_personalize_amazonpersonalize::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    /// One control-plane call (`AmazonPersonalize.<Operation>` on `POST /`).
    async fn control(&self, operation: &str, body: &Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri(format!("https://personalize.{REGION}.amazonaws.com/"))
            .header("host", format!("personalize.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
            .header("authorization", sigv4("personalize"))
            .body(::bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), parse(response.body()))
    }

    /// A control-plane call that must succeed.
    async fn control_ok(&self, operation: &str, body: &Value, case: &str) -> Value {
        let (status, parsed) = self.control(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200, got {status} {parsed}"
        );
        parsed
    }

    /// One inference call (restJson1 `POST <route>` on the runtime endpoint).
    async fn inference(&self, route: &str, body: &Value) -> (u16, Value) {
        let host = format!("personalize-runtime.{REGION}.amazonaws.com");
        let request = ::http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}{route}"))
            .header("host", host)
            .header("content-type", "application/json")
            .header("authorization", sigv4("personalize"))
            .body(::bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), parse(response.body()))
    }

    /// An inference call that must succeed.
    async fn inference_ok(&self, route: &str, body: &Value, case: &str) -> Value {
        let (status, parsed) = self.inference(route, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {route} to answer 200, got {status} {parsed}"
        );
        parsed
    }

    /// One path-style request to the emulator's S3 front door: S3 is a REST service, so
    /// the bucket and key live in the URI and the body is the object's bytes.
    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> u16 {
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", sigv4("s3"))
            .body(::bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        self.router.dispatch(request).await.status().as_u16()
    }

    /// Create [`BUCKET`] and upload one training file to it.
    ///
    /// The create names NO `LocationConstraint`: the unspecified constraint stands for
    /// us-east-1, which is the Region this suite signs for, and naming it explicitly is
    /// what S3 refuses.
    async fn upload(&self, key: &str, body: &str) {
        let created = self.s3("PUT", &format!("/{BUCKET}"), &[]).await;
        assert!(
            created == 200 || created == 409,
            "CreateBucket {BUCKET}: expected 200 or 409, got {created}"
        );
        let put = self
            .s3("PUT", &format!("/{BUCKET}/{key}"), body.as_bytes())
            .await;
        assert_eq!(put, 200, "PutObject {key}: expected 200, got {put}");
    }

    /// Poll `operation` until the resource it reports leaves the transient statuses, and
    /// return that resource.
    ///
    /// A create of this emulator finishes its own work before it answers, so the first
    /// read is already terminal and this returns on its first iteration; the loop is what
    /// keeps the suite honest about a stage that is genuinely still outstanding, and it
    /// waits for the CONDITION rather than for a span.
    async fn await_terminal(
        &self,
        operation: &str,
        arn_member: &str,
        resource_member: &str,
        arn: &str,
        case: &str,
    ) -> Value {
        let deadline = Instant::now() + TERMINAL_DEADLINE;
        loop {
            let body = self
                .control_ok(operation, &json!({arn_member: arn}), case)
                .await;
            let resource = body[resource_member].clone();
            let reported = resource["status"].as_str().unwrap_or("").to_string();
            if !TRANSIENT_STATUSES.contains(&reported.as_str()) {
                assert!(
                    !reported.is_empty(),
                    "case {case:?}: expected {operation} to report a status, got {body}"
                );
                return resource;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: {operation} never left {reported:?}"
            );
            ::tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Await a terminal status and assert it is `ACTIVE`.
    async fn await_active(
        &self,
        operation: &str,
        arn_member: &str,
        resource_member: &str,
        arn: &str,
        case: &str,
    ) -> Value {
        let resource = self
            .await_terminal(operation, arn_member, resource_member, arn, case)
            .await;
        assert_eq!(
            resource["status"].as_str().unwrap_or(""),
            "ACTIVE",
            "case {case:?}: expected {operation} to report ACTIVE, got {resource}"
        );
        resource
    }

    /// Move the instant the clock owes `campaign` its terminal status to `due`.
    ///
    /// The one member of the stored record a campaign's status is derived from, reached
    /// through this service's own store seam. Every create of this emulator finishes its
    /// own work before it answers, so a pipeline provisioned over the wire holds no
    /// campaign whose deployment is still outstanding, and this is what puts one in that
    /// state — the state a campaign chained behind a solution version that is not ready
    /// yet is in.
    fn set_campaign_due(&self, campaign: &str, due: SystemTime, case: &str) {
        let store = service_com_amazonaws_personalize_amazonpersonalize::state::service_state(
            &*self.engine,
        )
        .unwrap_or_else(|| panic!("case {case:?}: expected the engine to carry the store"));
        let mut store = store.lock();
        let record = store
            .campaigns
            .get_mut(campaign)
            .unwrap_or_else(|| panic!("case {case:?}: expected the store to hold {campaign}"));
        record.active_at = due;
    }

    /// Call `operation` EXACTLY ONCE and return the resource it reports.
    ///
    /// No poll loop and no wait: this is the one read a client issues straight after a
    /// create, which is what the create-status rule is about.
    async fn describe_once(
        &self,
        operation: &str,
        arn_member: &str,
        resource_member: &str,
        arn: &str,
        case: &str,
    ) -> Value {
        self.control_ok(operation, &json!({arn_member: arn}), case)
            .await[resource_member]
            .clone()
    }

    /// Create a schema and a dataset of `dataset_type` in `group`, import `csv` into it
    /// from object storage, and return the dataset ARN once the import is `ACTIVE`.
    async fn import_dataset(
        &self,
        case: &str,
        suffix: &str,
        group: &str,
        dataset_type: &str,
        columns: &[&str],
        csv: &str,
    ) -> String {
        let schema = self
            .control_ok(
                "CreateSchema",
                &json!({
                    "name": format!("{dataset_type}-{suffix}"),
                    "schema": avro_schema(dataset_type, columns),
                }),
                case,
            )
            .await["schemaArn"]
            .as_str()
            .expect("a schemaArn")
            .to_string();
        let dataset = self
            .control_ok(
                "CreateDataset",
                &json!({
                    "name": format!("{dataset_type}-{suffix}"),
                    "datasetGroupArn": group,
                    "datasetType": dataset_type,
                    "schemaArn": schema,
                }),
                case,
            )
            .await["datasetArn"]
            .as_str()
            .expect("a datasetArn")
            .to_string();

        let key = format!("{suffix}/{dataset_type}.csv");
        self.upload(&key, csv).await;
        let job = self.start_import(case, suffix, &dataset, &format!("s3://{BUCKET}/{key}"), None).await;
        self.await_active(
            "DescribeDatasetImportJob",
            "datasetImportJobArn",
            "datasetImportJob",
            &job,
            case,
        )
        .await;
        dataset
    }

    /// Submit one dataset import job and return its ARN.
    async fn start_import(
        &self,
        case: &str,
        suffix: &str,
        dataset: &str,
        data_location: &str,
        import_mode: Option<&str>,
    ) -> String {
        let mut body = json!({
            "jobName": format!("import-{suffix}-{}", short_hash(data_location)),
            "datasetArn": dataset,
            "dataSource": {"dataLocation": data_location},
            "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/PersonalizeImport"),
        });
        if let Some(mode) = import_mode {
            body["importMode"] = json!(mode);
        }
        self.control_ok("CreateDatasetImportJob", &body, case).await["datasetImportJobArn"]
            .as_str()
            .expect("a datasetImportJobArn")
            .to_string()
    }

    /// Create a dataset group and wait for it to become `ACTIVE`.
    async fn active_group(&self, case: &str, suffix: &str) -> String {
        let arn = self
            .control_ok("CreateDatasetGroup", &json!({"name": format!("group-{suffix}")}), case)
            .await["datasetGroupArn"]
            .as_str()
            .expect("a datasetGroupArn")
            .to_string();
        self.await_active(
            "DescribeDatasetGroup",
            "datasetGroupArn",
            "datasetGroup",
            &arn,
            case,
        )
        .await;
        arn
    }

    /// Train a solution version of `recipe` on `group` and wait for it to reach a
    /// terminal status; return `(solution ARN, solution version ARN, that status)`.
    async fn train(
        &self,
        case: &str,
        suffix: &str,
        group: &str,
        recipe: &str,
    ) -> (String, String, Value) {
        let solution = self
            .control_ok(
                "CreateSolution",
                &json!({
                    "name": format!("solution-{suffix}"),
                    "datasetGroupArn": group,
                    "recipeArn": recipe,
                }),
                case,
            )
            .await["solutionArn"]
            .as_str()
            .expect("a solutionArn")
            .to_string();
        let version = self
            .control_ok(
                "CreateSolutionVersion",
                &json!({"solutionArn": solution}),
                case,
            )
            .await["solutionVersionArn"]
            .as_str()
            .expect("a solutionVersionArn")
            .to_string();
        let reported = self
            .await_terminal(
                "DescribeSolutionVersion",
                "solutionVersionArn",
                "solutionVersion",
                &version,
                case,
            )
            .await;
        (solution, version, reported)
    }

    /// Deploy `version` in a campaign and wait for it to become `ACTIVE`.
    async fn deploy(&self, case: &str, suffix: &str, version: &str, metadata: bool) -> String {
        let mut body = json!({
            "name": format!("campaign-{suffix}"),
            "solutionVersionArn": version,
        });
        if metadata {
            body["campaignConfig"] = json!({"enableMetadataWithRecommendations": true});
        }
        let arn = self.control_ok("CreateCampaign", &body, case).await["campaignArn"]
            .as_str()
            .expect("a campaignArn")
            .to_string();
        self.await_active("DescribeCampaign", "campaignArn", "campaign", &arn, case)
            .await;
        arn
    }

    /// The whole pipeline for one recipe: a dataset group, the datasets `datasets`
    /// names imported into it, a trained solution version and a deployed campaign.
    async fn provision(
        &self,
        case: &str,
        suffix: &str,
        recipe: &str,
        datasets: &[DatasetFixture],
        metadata: bool,
    ) -> String {
        let group = self.active_group(case, suffix).await;
        for dataset in datasets {
            self.import_dataset(
                case,
                suffix,
                &group,
                dataset.dataset_type,
                dataset.columns,
                &dataset.csv,
            )
            .await;
        }
        let (_, version, reported) = self.train(case, suffix, &group, recipe).await;
        assert_eq!(
            reported["status"].as_str().unwrap_or(""),
            "ACTIVE",
            "case {case:?}: expected the solution version to train, got {reported}"
        );
        self.deploy(case, suffix, &version, metadata).await
    }
}

/// One dataset of a fixture pipeline: its type, the columns its schema declares and the
/// CSV uploaded for it.
struct DatasetFixture {
    dataset_type: &'static str,
    columns: &'static [&'static str],
    csv: String,
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name` — the
/// routing signal the router reads first.
fn sigv4(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0"
    )
}

/// A response body as JSON, or `Null` for an empty one.
fn parse(body: &::bytes::Bytes) -> Value {
    if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body).unwrap_or(Value::Null)
    }
}

/// The wire error code of a failure response, with any namespace stripped.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` member of a failure response.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// A short, stable suffix for a name derived from `value`, so two fixtures of one suite
/// never collide on a resource name.
fn short_hash(value: &str) -> String {
    let digest = <sha2::Sha256 as sha2::Digest>::digest(value.as_bytes());
    hex::encode(&digest[..4])
}

/// An Avro record schema for `dataset_type` declaring `columns`, in the Avro JSON format
/// `CreateSchema` documents.
fn avro_schema(dataset_type: &str, columns: &[&str]) -> String {
    let fields: Vec<Value> = columns
        .iter()
        .map(|column| json!({"name": column, "type": "string"}))
        .collect();
    json!({
        "type": "record",
        "name": dataset_type,
        "namespace": "com.amazonaws.personalize.schema",
        "fields": fields,
        "version": "1.0",
    })
    .to_string()
}

/// The id of the `index`-th fixture item.
fn item_id(index: usize) -> String {
    format!("item-{index:02}")
}

/// The id of the `index`-th fixture action.
fn action_id(index: usize) -> String {
    format!("action-{index:02}")
}

/// The interactions fixture: item `n` carries `n` interactions from cycling users, so
/// the IMPORTED data is what decides which items the trained catalog holds.
fn interactions_csv(items: usize) -> String {
    let mut csv = String::from("USER_ID,ITEM_ID,TIMESTAMP,EVENT_TYPE\n");
    for index in 1..=items {
        for occurrence in 0..index {
            csv.push_str(&format!(
                "user-{},{},{},watch\n",
                occurrence % 5 + 1,
                item_id(index),
                1_700_000_000 + occurrence
            ));
        }
    }
    csv
}

/// The Items fixture: one row per item, carrying the `GENRE` column a
/// `metadataColumns` request and a filter expression read.
fn items_csv(items: usize) -> String {
    let genres = ["Comedy", "Drama", "Action"];
    let mut csv = String::from("ITEM_ID,GENRE\n");
    for index in 1..=items {
        csv.push_str(&format!(
            "{},{}\n",
            item_id(index),
            genres[index % genres.len()]
        ));
    }
    csv
}

/// The action-interactions fixture, laid out like [`interactions_csv`].
fn action_interactions_csv(actions: usize) -> String {
    let mut csv = String::from("USER_ID,ACTION_ID,TIMESTAMP,EVENT_TYPE\n");
    for index in 1..=actions {
        for occurrence in 0..index {
            csv.push_str(&format!(
                "user-{},{},{},taken\n",
                occurrence % 3 + 1,
                action_id(index),
                1_700_000_000 + occurrence
            ));
        }
    }
    csv
}

/// The interactions dataset of a fixture pipeline.
fn interactions_fixture(items: usize) -> DatasetFixture {
    DatasetFixture {
        dataset_type: "Interactions",
        columns: &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"],
        csv: interactions_csv(items),
    }
}

/// The Items dataset of a fixture pipeline.
fn items_fixture(items: usize) -> DatasetFixture {
    DatasetFixture {
        dataset_type: "Items",
        columns: &["ITEM_ID", "GENRE"],
        csv: items_csv(items),
    }
}

/// The action-interactions dataset of a fixture pipeline.
fn action_interactions_fixture(actions: usize) -> DatasetFixture {
    DatasetFixture {
        dataset_type: "Action_Interactions",
        columns: &["USER_ID", "ACTION_ID", "TIMESTAMP", "EVENT_TYPE"],
        csv: action_interactions_csv(actions),
    }
}

/// The ids of a response list member, in response order.
fn ids(response: &Value, member: &str, id_member: &str) -> Vec<String> {
    response
        .get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("response {response} carries no {member}"))
        .iter()
        .map(|entry| {
            entry
                .get(id_member)
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("entry {entry} carries no {id_member}"))
                .to_string()
        })
        .collect()
}

/// The scores of a response list member, in response order.
fn scores(response: &Value, member: &str) -> Vec<f64> {
    response
        .get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("response {response} carries no {member}"))
        .iter()
        .map(|entry| {
            entry
                .get("score")
                .and_then(Value::as_f64)
                .unwrap_or_else(|| panic!("entry {entry} carries no score"))
        })
        .collect()
}

/// The `recommendationId` of a response, which must never be empty.
fn assert_recommendation_id(case: &str, response: &Value) {
    let id = response
        .get("recommendationId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(
        !id.is_empty(),
        "case {case:?}: expected a non-empty recommendationId, got {response}"
    );
}

/// Assert the scores of a reported list never increase — "sorted in descending order by
/// prediction score".
fn assert_descending(case: &str, scores: &[f64]) {
    for pair in scores.windows(2) {
        assert!(
            pair[0] >= pair[1],
            "case {case:?}: scores must not increase, got {scores:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The recipe type decides which operation serves the campaign
// ---------------------------------------------------------------------------

/// One row of the recipe table: the recipe a pipeline is provisioned with, the route
/// that serves the campaign it deploys, and the request that route needs.
struct RecipeCase {
    case: &'static str,
    recipe: &'static str,
    served: &'static str,
    /// Whether the pipeline needs an action-interactions dataset rather than an
    /// item-interactions one.
    actions: bool,
}

/// The routes an inference request can take, so a case can assert the two that must
/// refuse a campaign as well as the one that serves it.
const ROUTES: [&str; 3] = [RECOMMENDATIONS, PERSONALIZE_RANKING, ACTION_RECOMMENDATIONS];

/// The request body `route` needs against `campaign`, for a catalog of known ids.
fn request_for(route: &str, campaign: &str, known: &[String]) -> Value {
    match route {
        PERSONALIZE_RANKING => json!({
            "campaignArn": campaign,
            "userId": "user-1",
            "inputList": known,
        }),
        ACTION_RECOMMENDATIONS => json!({"campaignArn": campaign, "userId": "user-1"}),
        _ => json!({
            "campaignArn": campaign,
            "userId": "user-1",
            "itemId": known.first().cloned().unwrap_or_default(),
        }),
    }
}

/// The list member and id member `route` answers with.
fn list_of(route: &str) -> (&'static str, &'static str) {
    match route {
        PERSONALIZE_RANKING => ("personalizedRanking", "itemId"),
        ACTION_RECOMMENDATIONS => ("actionList", "actionId"),
        _ => ("itemList", "itemId"),
    }
}

#[tokio::test]
async fn every_recipe_type_is_provisioned_over_the_wire_and_served_by_its_own_operation() {
    let cases = [
        RecipeCase {
            case: "personalized ranking",
            recipe: RANKING_RECIPE,
            served: PERSONALIZE_RANKING,
            actions: false,
        },
        RecipeCase {
            case: "personalized ranking v2",
            recipe: RANKING_RECIPE_V2,
            served: PERSONALIZE_RANKING,
            actions: false,
        },
        RecipeCase {
            case: "user personalization",
            recipe: USER_RECIPE,
            served: RECOMMENDATIONS,
            actions: false,
        },
        RecipeCase {
            case: "related items",
            recipe: RELATED_RECIPE,
            served: RECOMMENDATIONS,
            actions: false,
        },
        RecipeCase {
            case: "personalized actions",
            recipe: ACTIONS_RECIPE,
            served: ACTION_RECOMMENDATIONS,
            actions: true,
        },
    ];

    for (index, row) in cases.iter().enumerate() {
        let emulator = Pipeline::new();
        let suffix = format!("recipe-{index}");
        let datasets = if row.actions {
            vec![action_interactions_fixture(CATALOG_ACTIONS)]
        } else {
            vec![interactions_fixture(CATALOG_ITEMS)]
        };
        let campaign = emulator
            .provision(row.case, &suffix, row.recipe, &datasets, false)
            .await;

        let known: Vec<String> = if row.actions {
            (1..=CATALOG_ACTIONS).map(action_id).collect()
        } else {
            (1..=CATALOG_ITEMS).map(item_id).collect()
        };

        // The operation the recipe type names serves the campaign, from the catalog the
        // imported records trained.
        let served = emulator
            .inference_ok(
                row.served,
                &request_for(row.served, &campaign, &known),
                row.case,
            )
            .await;
        let (member, id_member) = list_of(row.served);
        let reported = ids(&served, member, id_member);
        assert!(
            !reported.is_empty(),
            "case {:?}: expected {} to report entries trained from the imported records, got {served}",
            row.case,
            row.served
        );
        for id in &reported {
            assert!(
                known.contains(id),
                "case {:?}: {id:?} was never imported, so no campaign may recommend it \
                 (imported {known:?})",
                row.case
            );
        }
        assert_descending(row.case, &scores(&served, member));
        assert_recommendation_id(row.case, &served);

        // The other two refuse it: "The solution backing the campaign must have been
        // created using a recipe of type ..." is a different recipe type for each.
        for route in ROUTES.iter().filter(|route| **route != row.served) {
            let (status, body) = emulator
                .inference(route, &request_for(route, &campaign, &known))
                .await;
            assert_eq!(
                status, 400,
                "case {:?}: expected {route} to refuse the campaign with 400, got {status} {body}",
                row.case
            );
            assert_eq!(
                error_code(&body),
                "InvalidInputException",
                "case {:?}: expected {route} to refuse with InvalidInputException, got {body}",
                row.case
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The ranking is a permutation of the input list
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_personalized_ranking_is_a_scored_permutation_of_the_input_list() {
    let emulator = Pipeline::new();
    let campaign = emulator
        .provision(
            "ranking round trip",
            "ranking",
            RANKING_RECIPE,
            &[interactions_fixture(CATALOG_ITEMS)],
            false,
        )
        .await;

    let imported: Vec<String> = (1..=CATALOG_ITEMS).map(item_id).collect();
    // Rows vary what the rule generalises over: the size of the list, whether it names
    // ids the training data never held, and whether it repeats one.
    let unknown = "item-99".to_string();
    let cases: [(&str, Vec<String>); 5] = [
        ("every imported item", imported.clone()),
        ("one item", vec![imported[3].clone()]),
        (
            "a subset",
            imported.iter().take(4).cloned().collect::<Vec<_>>(),
        ),
        (
            "an item no import held",
            imported
                .iter()
                .take(3)
                .cloned()
                .chain([unknown.clone()])
                .collect::<Vec<_>>(),
        ),
        (
            "a repeated id",
            vec![imported[0].clone(), imported[0].clone(), imported[1].clone()],
        ),
    ];

    for (case, input_list) in cases {
        let response = emulator
            .inference_ok(
                PERSONALIZE_RANKING,
                &json!({
                    "campaignArn": campaign,
                    "userId": "user-2",
                    "inputList": input_list,
                }),
                case,
            )
            .await;
        let ranked = ids(&response, "personalizedRanking", "itemId");
        let distinct: BTreeSet<&String> = input_list.iter().collect();
        assert_eq!(
            ranked.iter().collect::<BTreeSet<_>>(),
            distinct,
            "case {case:?}: the ranking must be a permutation of the distinct inputList ids, \
             got {ranked:?} for {input_list:?}"
        );
        let reported = scores(&response, "personalizedRanking");
        assert_descending(case, &reported);
        assert_recommendation_id(case, &response);
        // "If an item was not included in the training dataset, the item is appended to
        // the end of the reranked list" — with no relevance for the user, so the
        // imported items all score ahead of it.
        if input_list.contains(&unknown) {
            assert_eq!(
                ranked.last(),
                Some(&unknown),
                "case {case:?}: an id the training data never held is appended last, got {ranked:?}"
            );
            assert_eq!(
                reported.last().copied(),
                Some(0.0),
                "case {case:?}: an id the training data never held carries no relevance, got \
                 {reported:?}"
            );
        }
        for (id, score) in ranked.iter().zip(&reported) {
            if id != &unknown {
                assert!(
                    *score > 0.0,
                    "case {case:?}: {id:?} was imported, so it carries a score, got {reported:?}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// What the import actually read is what the campaign serves
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_campaign_recommends_exactly_the_records_the_import_read() {
    // Rows vary the form the `dataLocation` takes and the import mode, which is what
    // decides the records a dataset holds.
    let cases: [(&str, bool, Option<&str>); 3] = [
        ("one file key", false, None),
        ("a folder prefix holding two files", true, None),
        ("an incremental import on top of a full one", false, Some("INCREMENTAL")),
    ];

    for (index, (case, folder, incremental)) in cases.into_iter().enumerate() {
        let emulator = Pipeline::new();
        let suffix = format!("import-{index}");
        let group = emulator.active_group(case, &suffix).await;

        let schema = emulator
            .control_ok(
                "CreateSchema",
                &json!({
                    "name": format!("interactions-{suffix}"),
                    "schema": avro_schema(
                        "Interactions",
                        &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"],
                    ),
                }),
                case,
            )
            .await["schemaArn"]
            .as_str()
            .expect("a schemaArn")
            .to_string();
        let dataset = emulator
            .control_ok(
                "CreateDataset",
                &json!({
                    "name": format!("interactions-{suffix}"),
                    "datasetGroupArn": group,
                    "datasetType": "Interactions",
                    "schemaArn": schema,
                }),
                case,
            )
            .await["datasetArn"]
            .as_str()
            .expect("a datasetArn")
            .to_string();

        // The records the pipeline is expected to recommend from, built from exactly
        // what is uploaded below.
        let mut expected: BTreeSet<String> = BTreeSet::new();
        let location = if folder {
            // Two files under one prefix: "you can specify the path to the folder".
            let first = format!("{suffix}/folder/first.csv");
            let second = format!("{suffix}/folder/second.csv");
            emulator.upload(&first, &interactions_csv(3)).await;
            emulator
                .upload(
                    &second,
                    "USER_ID,ITEM_ID,TIMESTAMP,EVENT_TYPE\nuser-9,item-77,1700000000,watch\n",
                )
                .await;
            expected.extend((1..=3).map(item_id));
            expected.insert("item-77".to_string());
            format!("s3://{BUCKET}/{suffix}/folder/")
        } else {
            let key = format!("{suffix}/history.csv");
            emulator.upload(&key, &interactions_csv(4)).await;
            expected.extend((1..=4).map(item_id));
            format!("s3://{BUCKET}/{key}")
        };

        let job = emulator
            .start_import(case, &suffix, &dataset, &location, None)
            .await;
        emulator
            .await_active(
                "DescribeDatasetImportJob",
                "datasetImportJobArn",
                "datasetImportJob",
                &job,
                case,
            )
            .await;

        if let Some(mode) = incremental {
            // "Specify INCREMENTAL to append the new records to the existing data in
            // your dataset", so the catalog afterwards holds BOTH imports' items.
            let key = format!("{suffix}/more.csv");
            emulator
                .upload(
                    &key,
                    "USER_ID,ITEM_ID,TIMESTAMP,EVENT_TYPE\nuser-4,item-55,1700000500,watch\n",
                )
                .await;
            expected.insert("item-55".to_string());
            let second = emulator
                .start_import(
                    case,
                    &suffix,
                    &dataset,
                    &format!("s3://{BUCKET}/{key}"),
                    Some(mode),
                )
                .await;
            emulator
                .await_active(
                    "DescribeDatasetImportJob",
                    "datasetImportJobArn",
                    "datasetImportJob",
                    &second,
                    case,
                )
                .await;
        }

        let (_, version, reported) = emulator.train(case, &suffix, &group, USER_RECIPE).await;
        assert_eq!(
            reported["status"].as_str().unwrap_or(""),
            "ACTIVE",
            "case {case:?}: expected the solution version to train on the imported records, \
             got {reported}"
        );
        let campaign = emulator.deploy(case, &suffix, &version, false).await;

        let response = emulator
            .inference_ok(
                RECOMMENDATIONS,
                &json!({"campaignArn": campaign, "userId": "user-1", "numResults": 50}),
                case,
            )
            .await;
        let recommended: BTreeSet<String> = ids(&response, "itemList", "itemId").into_iter().collect();
        assert_eq!(
            recommended, expected,
            "case {case:?}: the campaign must recommend exactly the items the import read"
        );
        assert_descending(case, &scores(&response, "itemList"));
    }
}

// ---------------------------------------------------------------------------
// Metadata and filters created over the wire
// ---------------------------------------------------------------------------

#[tokio::test]
async fn imported_item_columns_serve_metadata_and_a_filter_created_over_the_wire() {
    let emulator = Pipeline::new();
    let case = "metadata and filters";
    let group = emulator.active_group(case, "filtered").await;
    for fixture in [
        interactions_fixture(CATALOG_ITEMS),
        items_fixture(CATALOG_ITEMS),
    ] {
        emulator
            .import_dataset(
                case,
                "filtered",
                &group,
                fixture.dataset_type,
                fixture.columns,
                &fixture.csv,
            )
            .await;
    }
    let (_, version, _) = emulator.train(case, "filtered", &group, USER_RECIPE).await;
    let campaign = emulator.deploy(case, "filtered", &version, true).await;

    // A filter created over the wire: its expression is parsed where it is created, and
    // applied by the inference plane.
    let filter = emulator
        .control_ok(
            "CreateFilter",
            &json!({
                "name": "exclude-comedy",
                "datasetGroupArn": group,
                "filterExpression": "EXCLUDE ItemID WHERE Items.GENRE IN (\"Comedy\")",
            }),
            case,
        )
        .await["filterArn"]
        .as_str()
        .expect("a filterArn")
        .to_string();
    let described = emulator
        .await_active("DescribeFilter", "filterArn", "filter", &filter, case)
        .await;
    assert_eq!(
        described["filterExpression"].as_str().unwrap_or(""),
        "EXCLUDE ItemID WHERE Items.GENRE IN (\"Comedy\")",
        "case {case:?}: DescribeFilter must report the expression as created, got {described}"
    );

    // Unfiltered: every recommended item reports the GENRE its Items row carried.
    let unfiltered = emulator
        .inference_ok(
            RECOMMENDATIONS,
            &json!({
                "campaignArn": campaign,
                "userId": "user-1",
                "numResults": 50,
                "metadataColumns": {"ITEMS": ["GENRE"]},
            }),
            case,
        )
        .await;
    let genres = ["Comedy", "Drama", "Action"];
    let mut comedies = 0_usize;
    for entry in unfiltered["itemList"].as_array().expect("an itemList") {
        let id = entry["itemId"].as_str().expect("an itemId");
        let index: usize = id
            .trim_start_matches("item-")
            .parse()
            .unwrap_or_else(|_| panic!("case {case:?}: unexpected item id {id:?}"));
        let reported = entry["metadata"]["GENRE"].as_str().unwrap_or("");
        assert_eq!(
            reported,
            genres[index % genres.len()],
            "case {case:?}: {id} must report the GENRE its imported Items row carried, got {entry}"
        );
        if reported == "Comedy" {
            comedies += 1;
        }
    }
    assert!(
        comedies > 0,
        "case {case:?}: the fixture must hold a Comedy item for the filter to exclude"
    );

    // Filtered: the excluded items are gone, the rest are untouched.
    let filtered = emulator
        .inference_ok(
            RECOMMENDATIONS,
            &json!({
                "campaignArn": campaign,
                "userId": "user-1",
                "numResults": 50,
                "filterArn": filter,
                "metadataColumns": {"ITEMS": ["GENRE"]},
            }),
            case,
        )
        .await;
    for entry in filtered["itemList"].as_array().expect("an itemList") {
        assert_ne!(
            entry["metadata"]["GENRE"].as_str().unwrap_or(""),
            "Comedy",
            "case {case:?}: the filter excludes every Comedy item, got {entry}"
        );
    }
    assert_eq!(
        ids(&filtered, "itemList", "itemId").len(),
        ids(&unfiltered, "itemList", "itemId").len() - comedies,
        "case {case:?}: the filter removes exactly the Comedy items"
    );

    // An expression the runtime could not apply is refused where the filter is created.
    let (status, body) = emulator
        .control(
            "CreateFilter",
            &json!({
                "name": "not-an-expression",
                "datasetGroupArn": group,
                "filterExpression": "KEEP EVERYTHING",
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected CreateFilter to refuse an unparsable expression, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException, got {body}"
    );
}

// ---------------------------------------------------------------------------
// Work that could not be carried out
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_import_that_cannot_be_carried_out_fails_the_job_and_the_pipeline() {
    let emulator = Pipeline::new();
    let case = "unreadable data";
    let suffix = "failed";
    let group = emulator.active_group(case, suffix).await;
    let schema = emulator
        .control_ok(
            "CreateSchema",
            &json!({
                "name": format!("interactions-{suffix}"),
                "schema": avro_schema(
                    "Interactions",
                    &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"],
                ),
            }),
            case,
        )
        .await["schemaArn"]
        .as_str()
        .expect("a schemaArn")
        .to_string();
    let dataset = emulator
        .control_ok(
            "CreateDataset",
            &json!({
                "name": format!("interactions-{suffix}"),
                "datasetGroupArn": group,
                "datasetType": "Interactions",
                "schemaArn": schema,
            }),
            case,
        )
        .await["datasetArn"]
        .as_str()
        .expect("a datasetArn")
        .to_string();

    // A location this emulator cannot import from at all is refused at the submission:
    // the modelled pattern admits `http` and `https`, which name no Amazon S3 data, and
    // an `s3` URI that names no bucket.
    for location in [
        format!("https://example.invalid/{BUCKET}/history.csv"),
        "s3:///history.csv".to_string(),
    ] {
        let (status, body) = emulator
            .control(
                "CreateDatasetImportJob",
                &json!({
                    "jobName": format!("refused-{}", short_hash(&location)),
                    "datasetArn": dataset,
                    "dataSource": {"dataLocation": location},
                    "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/PersonalizeImport"),
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {location} to be refused, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {case:?}: expected InvalidInputException for {location}, got {body}"
        );
    }

    // An INCREMENTAL import into a dataset nothing was bulk-imported into yet: "If you
    // haven't imported bulk records into the dataset previously, you can only specify
    // FULL."
    let (status, body) = emulator
        .control(
            "CreateDatasetImportJob",
            &json!({
                "jobName": "incremental-first",
                "datasetArn": dataset,
                "dataSource": {"dataLocation": format!("s3://{BUCKET}/{suffix}/history.csv")},
                "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/PersonalizeImport"),
                "importMode": "INCREMENTAL",
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a first INCREMENTAL import to be refused, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException, got {body}"
    );

    // An S3 path that holds no object: the job is created, and its own status reports
    // that the work did not succeed.
    let location = format!("s3://{BUCKET}/{suffix}/not-there.csv");
    emulator.upload(&format!("{suffix}/other.csv"), "ITEM_ID\n").await;
    let job = emulator
        .start_import(case, suffix, &dataset, &location, None)
        .await;
    let reported = emulator
        .await_terminal(
            "DescribeDatasetImportJob",
            "datasetImportJobArn",
            "datasetImportJob",
            &job,
            case,
        )
        .await;
    assert_eq!(
        reported["status"].as_str().unwrap_or(""),
        "CREATE FAILED",
        "case {case:?}: an import that read nothing must report CREATE FAILED, got {reported}"
    );
    let reason = reported["failureReason"].as_str().unwrap_or("");
    assert!(
        reason.contains(&location),
        "case {case:?}: the failure must name the location it could not read, got {reported}"
    );

    // Nothing was imported into the INTERACTIONS dataset, so there is nothing to train on.
    // A solution is still created, because its dataset group does hold records — the Items
    // rows imported here, which are records and not interactions — and it is the TRAINING
    // that finds no interactions to fit: the version reports the failure, and a campaign
    // cannot deploy it.
    let items = items_fixture(CATALOG_ITEMS);
    emulator
        .import_dataset(
            case,
            suffix,
            &group,
            items.dataset_type,
            items.columns,
            &items.csv,
        )
        .await;
    let (_, version, trained) = emulator.train(case, suffix, &group, USER_RECIPE).await;
    assert_eq!(
        trained["status"].as_str().unwrap_or(""),
        "CREATE FAILED",
        "case {case:?}: training without interactions must report CREATE FAILED, got {trained}"
    );
    assert!(
        trained["failureReason"]
            .as_str()
            .unwrap_or("")
            .contains(&group),
        "case {case:?}: the failure must name the dataset group it found no data in, got {trained}"
    );
    let (status, body) = emulator
        .control(
            "CreateCampaign",
            &json!({"name": "no-model", "solutionVersionArn": version}),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected CreateCampaign to refuse an untrained version, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException, got {body}"
    );

    // And the campaign that was never created is what the inference plane refuses.
    let (status, body) = emulator
        .inference(
            RECOMMENDATIONS,
            &json!({
                "campaignArn": format!("arn:aws:personalize:{REGION}:{ACCOUNT}:campaign/no-model"),
                "userId": "user-1",
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the inference plane to refuse a campaign nothing created, \
         got {status} {body}"
    );
    assert!(
        error_message(&body).contains("does not exist or is not active yet"),
        "case {case:?}: expected the unresolvable-campaign refusal, got {body}"
    );
}

// ---------------------------------------------------------------------------
// A failed import leaves the dataset as it was
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_import_that_cannot_place_a_record_leaves_the_dataset_as_it_was() {
    let emulator = Pipeline::new();
    let case = "a record with no entity id";
    let suffix = "untouched";
    let group = emulator.active_group(case, suffix).await;
    emulator
        .import_dataset(
            case,
            suffix,
            &group,
            "Interactions",
            &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"],
            &interactions_csv(CATALOG_ITEMS),
        )
        .await;
    let items = emulator
        .import_dataset(
            case,
            suffix,
            &group,
            "Items",
            &["ITEM_ID", "GENRE"],
            &items_csv(CATALOG_ITEMS),
        )
        .await;

    // An INCREMENTAL import whose row names no entity id cannot be placed, so the whole
    // import fails — and a failed import imports nothing, leaving what the dataset
    // already held exactly as it was.
    let key = format!("{suffix}/no-id.csv");
    emulator.upload(&key, "ITEM_ID,GENRE\n,Documentary\n").await;
    let job = emulator
        .start_import(
            case,
            suffix,
            &items,
            &format!("s3://{BUCKET}/{key}"),
            Some("INCREMENTAL"),
        )
        .await;
    let reported = emulator
        .await_terminal(
            "DescribeDatasetImportJob",
            "datasetImportJobArn",
            "datasetImportJob",
            &job,
            case,
        )
        .await;
    assert_eq!(
        reported["status"].as_str().unwrap_or(""),
        "CREATE FAILED",
        "case {case:?}: a record that cannot be placed must fail the import, got {reported}"
    );
    assert!(
        reported["failureReason"]
            .as_str()
            .unwrap_or("")
            .contains("item_id"),
        "case {case:?}: the failure must name the column the record did not carry, got {reported}"
    );

    // What the earlier import stored is still what a model trained now is fitted to:
    // every item still reports the GENRE its Items row carried.
    let (_, version, trained) = emulator.train(case, suffix, &group, USER_RECIPE).await;
    assert_eq!(
        trained["status"].as_str().unwrap_or(""),
        "ACTIVE",
        "case {case:?}: the dataset still holds its records, so training succeeds, got {trained}"
    );
    let campaign = emulator.deploy(case, suffix, &version, true).await;
    let response = emulator
        .inference_ok(
            RECOMMENDATIONS,
            &json!({
                "campaignArn": campaign,
                "userId": "user-1",
                "numResults": 50,
                "metadataColumns": {"ITEMS": ["GENRE"]},
            }),
            case,
        )
        .await;
    let genres = ["Comedy", "Drama", "Action"];
    let reported_items = response["itemList"].as_array().expect("an itemList");
    assert_eq!(
        reported_items.len(),
        CATALOG_ITEMS,
        "case {case:?}: every item the earlier import stored is still served, got {response}"
    );
    for entry in reported_items {
        let id = entry["itemId"].as_str().expect("an itemId");
        let index: usize = id
            .trim_start_matches("item-")
            .parse()
            .unwrap_or_else(|_| panic!("case {case:?}: unexpected item id {id:?}"));
        assert_eq!(
            entry["metadata"]["GENRE"].as_str().unwrap_or(""),
            genres[index % genres.len()],
            "case {case:?}: {id} must still report the GENRE the earlier import stored, got {entry}"
        );
    }
}

// ---------------------------------------------------------------------------
// The recipe decides what a solution and a campaign may be
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_recipe_decides_what_a_solution_and_a_campaign_may_be() {
    let emulator = Pipeline::new();
    let case = "recipes";
    let group = emulator.active_group(case, "recipes").await;
    emulator
        .import_dataset(
            case,
            "recipes",
            &group,
            "Interactions",
            &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"],
            &interactions_csv(CATALOG_ITEMS),
        )
        .await;

    // A recipe ARN the catalog does not publish is an invalid value for `recipeArn`: a
    // recipe is the service's own, not a resource this account creates.
    let (status, body) = emulator
        .control(
            "CreateSolution",
            &json!({
                "name": "unknown-recipe",
                "datasetGroupArn": group,
                "recipeArn": "arn:aws:personalize:::recipe/aws-not-a-recipe",
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected an unknown recipe to be refused, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException, got {body}"
    );

    // `recipeArn` and `performAutoML` are alternatives: "recipeArn must not be
    // specified" with AutoML, and it "is required when performAutoML is false".
    for (row, request) in [
        (
            "both",
            json!({
                "name": "automl-and-recipe",
                "datasetGroupArn": group,
                "performAutoML": true,
                "recipeArn": USER_RECIPE,
            }),
        ),
        (
            "neither",
            json!({"name": "no-recipe", "datasetGroupArn": group}),
        ),
    ] {
        let (status, body) = emulator.control("CreateSolution", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}/{row}: expected CreateSolution to refuse, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {case:?}/{row}: expected InvalidInputException, got {body}"
        );
    }

    // AutoML "performs a search for the best USER_PERSONALIZATION recipe", and what it
    // settled on is what the solution reports.
    let auto = emulator
        .control_ok(
            "CreateSolution",
            &json!({
                "name": "automl",
                "datasetGroupArn": group,
                "performAutoML": true,
            }),
            case,
        )
        .await["solutionArn"]
        .as_str()
        .expect("a solutionArn")
        .to_string();
    let described = emulator
        .await_active("DescribeSolution", "solutionArn", "solution", &auto, case)
        .await;
    let best = described["autoMLResult"]["bestRecipeArn"]
        .as_str()
        .unwrap_or("");
    assert_eq!(
        best, USER_RECIPE,
        "case {case:?}: AutoML reports the recipe it searched out, got {described}"
    );
    assert_eq!(
        described["recipeArn"].as_str().unwrap_or(""),
        best,
        "case {case:?}: the solution trains with the recipe AutoML chose, got {described}"
    );

    // UPDATE training is available only where the recipe supports incremental training.
    for (row, recipe, mode, expected_status) in [
        ("user personalization", USER_RECIPE, "UPDATE", 200),
        ("personalized ranking", RANKING_RECIPE, "UPDATE", 400),
        ("personalized ranking full", RANKING_RECIPE, "FULL", 200),
    ] {
        let solution = emulator
            .control_ok(
                "CreateSolution",
                &json!({
                    "name": format!("mode-{}", short_hash(&format!("{row}{mode}"))),
                    "datasetGroupArn": group,
                    "recipeArn": recipe,
                }),
                case,
            )
            .await["solutionArn"]
            .as_str()
            .expect("a solutionArn")
            .to_string();
        let (status, body) = emulator
            .control(
                "CreateSolutionVersion",
                &json!({"solutionArn": solution, "trainingMode": mode}),
            )
            .await;
        assert_eq!(
            status, expected_status,
            "case {case:?}/{row}: expected trainingMode {mode} to answer {expected_status}, \
             got {status} {body}"
        );
        if expected_status == 200 {
            let version = body["solutionVersionArn"].as_str().expect("an ARN");
            let reported = emulator
                .await_terminal(
                    "DescribeSolutionVersion",
                    "solutionVersionArn",
                    "solutionVersion",
                    version,
                    case,
                )
                .await;
            assert_eq!(
                reported["trainingMode"].as_str().unwrap_or(""),
                mode,
                "case {case:?}/{row}: the version reports the mode it was trained in, got {reported}"
            );
        } else {
            assert_eq!(
                error_code(&body),
                "InvalidInputException",
                "case {case:?}/{row}: expected InvalidInputException, got {body}"
            );
        }
    }

    // A recipe whose results are read in batch is not deployed in a campaign.
    let segmentation = emulator
        .control_ok(
            "CreateSolution",
            &json!({
                "name": "segmentation",
                "datasetGroupArn": group,
                "recipeArn": SEGMENTATION_RECIPE,
            }),
            case,
        )
        .await["solutionArn"]
        .as_str()
        .expect("a solutionArn")
        .to_string();
    let version = emulator
        .control_ok(
            "CreateSolutionVersion",
            &json!({"solutionArn": segmentation}),
            case,
        )
        .await["solutionVersionArn"]
        .as_str()
        .expect("a solutionVersionArn")
        .to_string();
    emulator
        .await_active(
            "DescribeSolutionVersion",
            "solutionVersionArn",
            "solutionVersion",
            &version,
            case,
        )
        .await;
    let (status, body) = emulator
        .control(
            "CreateCampaign",
            &json!({"name": "segmentation", "solutionVersionArn": version}),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a batch recipe not to be deployable, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException, got {body}"
    );
}

// ---------------------------------------------------------------------------
// A campaign is served only once its create is complete
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_campaign_is_served_only_once_its_create_is_complete() {
    let emulator = Pipeline::new();
    let case = "campaign readiness";
    let group = emulator.active_group(case, "ready").await;
    emulator
        .import_dataset(
            case,
            "ready",
            &group,
            "Interactions",
            &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"],
            &interactions_csv(CATALOG_ITEMS),
        )
        .await;
    let (solution, version, _) = emulator.train(case, "ready", &group, USER_RECIPE).await;
    assert!(
        !solution.is_empty(),
        "case {case:?}: expected a solution ARN, got none"
    );

    let campaign = emulator
        .control_ok(
            "CreateCampaign",
            &json!({"name": "ready", "solutionVersionArn": version}),
            case,
        )
        .await["campaignArn"]
        .as_str()
        .expect("a campaignArn")
        .to_string();
    let request = json!({"campaignArn": campaign, "userId": "user-1"});

    // The campaign's deployment is complete when its create answers, so the first
    // DescribeCampaign reports it ACTIVE and the inference plane serves it at once.
    let described = emulator
        .control_ok("DescribeCampaign", &json!({"campaignArn": campaign}), case)
        .await["campaign"]
        .clone();
    assert_eq!(
        described["status"].as_str().unwrap_or(""),
        "ACTIVE",
        "case {case:?}: expected the first DescribeCampaign to report ACTIVE, got {described}"
    );

    // Once ACTIVE, the same request is served.
    emulator
        .await_active("DescribeCampaign", "campaignArn", "campaign", &campaign, case)
        .await;
    let response = emulator.inference_ok(RECOMMENDATIONS, &request, case).await;
    assert!(
        !ids(&response, "itemList", "itemId").is_empty(),
        "case {case:?}: expected the ACTIVE campaign to serve recommendations, got {response}"
    );
    assert_recommendation_id(case, &response);

    // Creating the campaign again collides on the name the ARN is minted from.
    let (status, body) = emulator
        .control(
            "CreateCampaign",
            &json!({"name": "ready", "solutionVersionArn": version}),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a duplicate campaign name to be refused, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceAlreadyExistsException",
        "case {case:?}: expected ResourceAlreadyExistsException, got {body}"
    );
}

// ---------------------------------------------------------------------------
// A create's own work is finished before that create answers
// ---------------------------------------------------------------------------

/// The statuses a create's own work can END in. Source: the model's own documentation for
/// every create of this service — "CREATE PENDING > CREATE IN_PROGRESS > ACTIVE -or-
/// CREATE FAILED".
const TERMINAL_STATUSES: &[&str] = &["ACTIVE", "CREATE FAILED"];

/// Assert the resource `operation` reported, as the FIRST read after its create, is in the
/// terminal status `expected`.
fn assert_first_read(case: &str, operation: &str, described: &Value, expected: &str) {
    let reported = described["status"].as_str().unwrap_or("");
    assert!(
        TERMINAL_STATUSES.contains(&reported),
        "case {case:?}: the first {operation} after the create must report a terminal status, \
         one of {TERMINAL_STATUSES:?}, got {described}"
    );
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the first {operation} after the create to report \
         {expected:?}, got {described}"
    );
}

/// Create a resource with `operation` and return the ARN it answers in `arn_member`.
async fn created(emulator: &Pipeline, operation: &str, body: &Value, arn_member: &str, case: &str) -> String {
    emulator.control_ok(operation, body, case).await[arn_member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected {operation} to answer an {arn_member}"))
        .to_string()
}

/// Every provisioning stage whose own work the create carries out is in its terminal
/// status for the FIRST `Describe*` that follows that create, so a client's poll loop
/// exits on its first iteration and the campaign at the end of the pipeline serves
/// inference straight away.
///
/// The BULK IMPORT is the one stage that is not: AWS documents it as taking time of its
/// own ("Importing takes time. You must wait until the status shows as ACTIVE before
/// training a model using the dataset"), so its submission is accepted and the job is read
/// here as still outstanding and then waited out — which is the rule
/// `import_readiness` is about.
///
/// The rows span the recipe families the pipeline can be provisioned with — which decides
/// the datasets imported and the inference route the campaign is served by — and the
/// recorded case the issue cited (a personalized-ranking round trip) is one row among
/// them. Nothing but that import is waited for: every other create is followed by exactly
/// one read.
#[tokio::test]
async fn every_stage_is_terminal_for_the_first_describe_after_its_create() {
    let cases = [
        RecipeCase {
            case: "personalized ranking",
            recipe: RANKING_RECIPE,
            served: PERSONALIZE_RANKING,
            actions: false,
        },
        RecipeCase {
            case: "user personalization",
            recipe: USER_RECIPE,
            served: RECOMMENDATIONS,
            actions: false,
        },
        RecipeCase {
            case: "related items",
            recipe: RELATED_RECIPE,
            served: RECOMMENDATIONS,
            actions: false,
        },
        RecipeCase {
            case: "personalized actions",
            recipe: ACTIONS_RECIPE,
            served: ACTION_RECOMMENDATIONS,
            actions: true,
        },
    ];

    for (index, row) in cases.iter().enumerate() {
        let emulator = Pipeline::new();
        let case = row.case;
        let suffix = format!("first-read-{index}");

        // The dataset group.
        let group = created(
            &emulator,
            "CreateDatasetGroup",
            &json!({"name": format!("group-{suffix}")}),
            "datasetGroupArn",
            case,
        )
        .await;
        let described = emulator
            .describe_once(
                "DescribeDatasetGroup",
                "datasetGroupArn",
                "datasetGroup",
                &group,
                case,
            )
            .await;
        assert_first_read(case, "DescribeDatasetGroup", &described, "ACTIVE");
        // A listing derives its summary's status the same way, so it agrees.
        let listed = emulator.control_ok("ListDatasetGroups", &json!({}), case).await;
        let summary = listed["datasetGroups"]
            .as_array()
            .and_then(|groups| {
                groups
                    .iter()
                    .find(|entry| entry["datasetGroupArn"].as_str() == Some(group.as_str()))
            })
            .cloned()
            .unwrap_or(Value::Null);
        assert_first_read(case, "ListDatasetGroups", &summary, "ACTIVE");

        // Each dataset of the pipeline, and the bulk import that fills it. The create of
        // the dataset is itself proof the group was ACTIVE: "you must wait until the
        // status of the dataset group is ACTIVE before adding a dataset to the group".
        let datasets = if row.actions {
            vec![action_interactions_fixture(CATALOG_ACTIONS)]
        } else {
            vec![interactions_fixture(CATALOG_ITEMS)]
        };
        for fixture in &datasets {
            let schema = created(
                &emulator,
                "CreateSchema",
                &json!({
                    "name": format!("{}-{suffix}", fixture.dataset_type),
                    "schema": avro_schema(fixture.dataset_type, fixture.columns),
                }),
                "schemaArn",
                case,
            )
            .await;
            let dataset = created(
                &emulator,
                "CreateDataset",
                &json!({
                    "name": format!("{}-{suffix}", fixture.dataset_type),
                    "datasetGroupArn": group,
                    "datasetType": fixture.dataset_type,
                    "schemaArn": schema,
                }),
                "datasetArn",
                case,
            )
            .await;
            let described = emulator
                .describe_once("DescribeDataset", "datasetArn", "dataset", &dataset, case)
                .await;
            assert_first_read(case, "DescribeDataset", &described, "ACTIVE");

            let key = format!("{suffix}/{}.csv", fixture.dataset_type);
            emulator.upload(&key, &fixture.csv).await;
            let job = emulator
                .start_import(
                    case,
                    &suffix,
                    &dataset,
                    &format!("s3://{BUCKET}/{key}"),
                    None,
                )
                .await;
            let described = emulator
                .describe_once(
                    "DescribeDatasetImportJob",
                    "datasetImportJobArn",
                    "datasetImportJob",
                    &job,
                    case,
                )
                .await;
            let reported = described["status"].as_str().unwrap_or("");
            assert!(
                TRANSIENT_STATUSES.contains(&reported),
                "case {case:?}: the first DescribeDatasetImportJob after the submission must \
                 report an import still outstanding, one of {TRANSIENT_STATUSES:?}, got \
                 {described}"
            );
            // And the clock makes it due: the stages below rest on the records it read.
            emulator
                .await_active(
                    "DescribeDatasetImportJob",
                    "datasetImportJobArn",
                    "datasetImportJob",
                    &job,
                    case,
                )
                .await;
        }

        // An event tracker appends its event data to the Item interactions dataset of its
        // dataset group, so the group holds that dataset before it holds a tracker. The
        // actions row's own dataset is the separate Action interactions type, so it creates
        // the Item interactions dataset here; it stays empty, which the precondition is
        // indifferent to.
        if row.actions {
            let interactions = interactions_fixture(CATALOG_ITEMS);
            let schema = created(
                &emulator,
                "CreateSchema",
                &json!({
                    "name": format!("{}-{suffix}", interactions.dataset_type),
                    "schema": avro_schema(interactions.dataset_type, interactions.columns),
                }),
                "schemaArn",
                case,
            )
            .await;
            created(
                &emulator,
                "CreateDataset",
                &json!({
                    "name": format!("{}-{suffix}", interactions.dataset_type),
                    "datasetGroupArn": group,
                    "datasetType": interactions.dataset_type,
                    "schemaArn": schema,
                }),
                "datasetArn",
                case,
            )
            .await;
        }

        // An event tracker and a filter belong to the same group and follow the same rule.
        let tracker = created(
            &emulator,
            "CreateEventTracker",
            &json!({"name": format!("tracker-{suffix}"), "datasetGroupArn": group}),
            "eventTrackerArn",
            case,
        )
        .await;
        let described = emulator
            .describe_once(
                "DescribeEventTracker",
                "eventTrackerArn",
                "eventTracker",
                &tracker,
                case,
            )
            .await;
        assert_first_read(case, "DescribeEventTracker", &described, "ACTIVE");

        let filter = created(
            &emulator,
            "CreateFilter",
            &json!({
                "name": format!("filter-{suffix}"),
                "datasetGroupArn": group,
                "filterExpression": "EXCLUDE ItemID WHERE Items.GENRE IN (\"Comedy\")",
            }),
            "filterArn",
            case,
        )
        .await;
        let described = emulator
            .describe_once("DescribeFilter", "filterArn", "filter", &filter, case)
            .await;
        assert_first_read(case, "DescribeFilter", &described, "ACTIVE");

        // The solution and the version trained from it.
        let solution = created(
            &emulator,
            "CreateSolution",
            &json!({
                "name": format!("solution-{suffix}"),
                "datasetGroupArn": group,
                "recipeArn": row.recipe,
            }),
            "solutionArn",
            case,
        )
        .await;
        let described = emulator
            .describe_once("DescribeSolution", "solutionArn", "solution", &solution, case)
            .await;
        assert_first_read(case, "DescribeSolution", &described, "ACTIVE");

        let version = created(
            &emulator,
            "CreateSolutionVersion",
            &json!({"solutionArn": solution}),
            "solutionVersionArn",
            case,
        )
        .await;
        let described = emulator
            .describe_once(
                "DescribeSolutionVersion",
                "solutionVersionArn",
                "solutionVersion",
                &version,
                case,
            )
            .await;
        assert_first_read(case, "DescribeSolutionVersion", &described, "ACTIVE");

        // The campaign, and the inference it makes reachable — read and called with no
        // poll interval anywhere between the create and the request.
        let campaign = created(
            &emulator,
            "CreateCampaign",
            &json!({"name": format!("campaign-{suffix}"), "solutionVersionArn": version}),
            "campaignArn",
            case,
        )
        .await;
        let described = emulator
            .describe_once("DescribeCampaign", "campaignArn", "campaign", &campaign, case)
            .await;
        assert_first_read(case, "DescribeCampaign", &described, "ACTIVE");

        let known: Vec<String> = if row.actions {
            (1..=CATALOG_ACTIONS).map(action_id).collect()
        } else {
            (1..=CATALOG_ITEMS).map(item_id).collect()
        };
        let response = emulator
            .inference_ok(row.served, &request_for(row.served, &campaign, &known), case)
            .await;
        let (member, id_member) = list_of(row.served);
        assert!(
            !ids(&response, member, id_member).is_empty(),
            "case {case:?}: expected {} to serve the campaign created a moment ago, got \
             {response}",
            row.served
        );
        assert_recommendation_id(case, &response);
    }
}

/// A stage whose own work did NOT succeed is in the OTHER terminal status once the clock
/// has made that status due: `CREATE FAILED`, carrying the reason the work recorded. The
/// status is the outcome of the work, not a constant — and for the bulk import, whose
/// completion AWS documents as taking time, the reads before it is due report the import
/// as still outstanding rather than the failure it will settle in.
#[tokio::test]
async fn a_stage_whose_work_failed_reports_create_failed_to_the_first_describe() {
    let emulator = Pipeline::new();
    let case = "work that could not be carried out";
    let suffix = "first-read-failed";

    let group = created(
        &emulator,
        "CreateDatasetGroup",
        &json!({"name": format!("group-{suffix}")}),
        "datasetGroupArn",
        case,
    )
    .await;
    let schema = created(
        &emulator,
        "CreateSchema",
        &json!({
            "name": format!("Interactions-{suffix}"),
            "schema": avro_schema("Interactions", &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"]),
        }),
        "schemaArn",
        case,
    )
    .await;
    let dataset = created(
        &emulator,
        "CreateDataset",
        &json!({
            "name": format!("Interactions-{suffix}"),
            "datasetGroupArn": group,
            "datasetType": "Interactions",
            "schemaArn": schema,
        }),
        "datasetArn",
        case,
    )
    .await;

    // The bucket exists and holds another object; the location the job names does not.
    emulator
        .upload(&format!("{suffix}/other.csv"), "ITEM_ID\n")
        .await;
    let location = format!("s3://{BUCKET}/{suffix}/not-there.csv");
    let job = emulator
        .start_import(case, suffix, &dataset, &location, None)
        .await;
    let described = emulator
        .describe_once(
            "DescribeDatasetImportJob",
            "datasetImportJobArn",
            "datasetImportJob",
            &job,
            case,
        )
        .await;
    assert!(
        TRANSIENT_STATUSES.contains(&described["status"].as_str().unwrap_or("")),
        "case {case:?}: the first read of a submitted import must report it outstanding, one of \
         {TRANSIENT_STATUSES:?}, got {described}"
    );
    // Once the clock makes the job due, the status is the outcome of the work that ran.
    let described = emulator
        .await_terminal(
            "DescribeDatasetImportJob",
            "datasetImportJobArn",
            "datasetImportJob",
            &job,
            case,
        )
        .await;
    assert_eq!(
        described["status"].as_str().unwrap_or(""),
        "CREATE FAILED",
        "case {case:?}: an import that read nothing must report CREATE FAILED, got {described}"
    );
    assert!(
        described["failureReason"]
            .as_str()
            .unwrap_or("")
            .contains(&location),
        "case {case:?}: the failure must name the location it could not read, got {described}"
    );

    // Nothing was imported, so the training run has nothing to fit: the version's first
    // read reports the failure the run recorded. The solution itself is created because
    // its dataset group holds records — the Items rows imported here are records that are
    // not interactions, which is what a training run needs.
    let items = items_fixture(CATALOG_ITEMS);
    emulator
        .import_dataset(
            case,
            suffix,
            &group,
            items.dataset_type,
            items.columns,
            &items.csv,
        )
        .await;
    let solution = created(
        &emulator,
        "CreateSolution",
        &json!({
            "name": format!("solution-{suffix}"),
            "datasetGroupArn": group,
            "recipeArn": USER_RECIPE,
        }),
        "solutionArn",
        case,
    )
    .await;
    let version = created(
        &emulator,
        "CreateSolutionVersion",
        &json!({"solutionArn": solution}),
        "solutionVersionArn",
        case,
    )
    .await;
    let described = emulator
        .describe_once(
            "DescribeSolutionVersion",
            "solutionVersionArn",
            "solutionVersion",
            &version,
            case,
        )
        .await;
    assert_first_read(case, "DescribeSolutionVersion", &described, "CREATE FAILED");
    assert!(
        described["failureReason"]
            .as_str()
            .unwrap_or("")
            .contains(&group),
        "case {case:?}: the failure must name the dataset group it found no data in, got \
         {described}"
    );
}

// ---------------------------------------------------------------------------
// The recipe catalog the pipeline is provisioned from
// ---------------------------------------------------------------------------
//
// The recipes above are entries of ONE catalog the service publishes
// (`state::pipeline::RECIPES`): `ListRecipes` reports it, `ListRecipes$domain` selects the
// Domain dataset group use cases out of it, `DescribeRecipe` resolves exactly its entries,
// and every operation resolving a `recipeArn` refuses an ARN that names none of them the
// same way. A recipe is the SERVICE's resource — no caller creates one — so these cases
// need no provisioning at all, only the control plane.
//
// The rows vary what the rules generalise over: the page size, the domain asked for, the
// recipe described, the ARN refused and the form of a `nextToken` offered.

/// The `Domain` values the model admits, which are the domains a listing can be filtered
/// by. Source: `DOMAIN_VALUES` in the crate's `src/ops/types/shared_types.rs`, generated
/// from the model's `Domain` enum.
const DOMAINS: &[&str] = service_com_amazonaws_personalize_amazonpersonalize::ops::types::DOMAIN_VALUES;

/// The one status this `awsJson1_1` service puts on a client error, whatever `@httpError`
/// the error shape models (the crate's `scaffolded::wire_status`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The catalog entry `arn` names.
fn recipe_entry_of(
    arn: &str,
) -> &'static service_com_amazonaws_personalize_amazonpersonalize::state::pipeline::RecipeEntry {
    service_com_amazonaws_personalize_amazonpersonalize::state::pipeline::RECIPES
        .iter()
        .find(|entry| entry.arn == arn)
        .unwrap_or_else(|| panic!("the listing reported {arn:?}, which is no catalog entry"))
}

/// The catalog's ARNs whose domain is `domain`, in the order a listing reports them (the
/// ARNs' own) — the ENUMERATED entries only, since a listing reports no entry the
/// published listing leaves out.
fn expected_recipe_arns(domain: Option<&str>) -> Vec<String> {
    let mut arns: Vec<String> =
        service_com_amazonaws_personalize_amazonpersonalize::state::pipeline::RECIPES
            .iter()
            .filter(|entry| !unlisted_recipe_arns().contains(&entry.arn))
            .filter(|entry| domain.is_none_or(|domain| entry.domain == Some(domain)))
            .map(|entry| entry.arn.to_string())
            .collect();
    arns.sort();
    arns
}

/// The catalog entries the published listing does not enumerate, though the service still
/// resolves their ARNs.
fn unlisted_recipe_arns() -> &'static [&'static str] {
    service_com_amazonaws_personalize_amazonpersonalize::state::pipeline::RECIPES_THE_LISTING_DOES_NOT_ENUMERATE
}

/// The refusal every operation resolving a `recipeArn` answers for an ARN naming no
/// published recipe, as the crate words it in one place.
///
/// The SENTENCE itself is pinned independently in `refusal_wording.rs`, which writes it
/// out rather than reading the crate's helper; this suite only asserts that every
/// resolution of a `recipeArn` answers the same one.
fn unpublished_recipe_message(arn: &str) -> String {
    service_com_amazonaws_personalize_amazonpersonalize::state::pipeline::unsupported_recipe_message(
        arn,
    )
}

/// The `recipeArn` of each listed summary.
fn listed_recipe_arns(listed: &[Value]) -> Vec<String> {
    listed
        .iter()
        .map(|summary| {
            summary["recipeArn"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Page through `ListRecipes` for `domain` at `max_results`, returning every summary it
/// reported.
///
/// Asserts the paging invariants as it goes: a page never exceeds the requested size, and
/// the last page carries no token so a client's loop terminates.
async fn list_recipes_all(
    emulator: &Pipeline,
    domain: Option<&str>,
    max_results: Option<i64>,
) -> Vec<Value> {
    let case = format!("domain {domain:?} at maxResults {max_results:?}");
    let mut collected: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    for page in 0..100 {
        let mut body = serde_json::Map::new();
        if let Some(domain) = domain {
            body.insert("domain".to_string(), Value::String(domain.to_string()));
        }
        if let Some(max_results) = max_results {
            body.insert("maxResults".to_string(), json!(max_results));
        }
        if let Some(token) = &next_token {
            body.insert("nextToken".to_string(), Value::String(token.clone()));
        }
        let response = emulator
            .control_ok("ListRecipes", &Value::Object(body), &case)
            .await;
        let items = response["recipes"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a recipes list, got {response}"))
            .clone();
        if let Some(max_results) = max_results {
            assert!(
                items.len() as i64 <= max_results,
                "case {case:?}: page {page} returned {} items, more than the requested \
                 {max_results}",
                items.len()
            );
        }
        collected.extend(items);
        next_token = response["nextToken"].as_str().map(ToString::to_string);
        if next_token.is_none() {
            return collected;
        }
    }
    panic!("case {case:?}: pagination did not terminate");
}

#[tokio::test]
async fn list_recipes_reports_the_published_catalog_at_every_page_size() {
    let emulator = Pipeline::new();
    let expected = expected_recipe_arns(None);
    assert!(
        expected.len() > 1,
        "the catalog must publish more than one recipe for paging to mean anything, publishes {}",
        expected.len()
    );

    // `maxResults` is modelled 1..100: every size inside the range reports exactly the
    // catalog, as does an absent `maxResults`, and both published bounds are accepted.
    for max_results in [None, Some(1), Some(2), Some(7), Some(100)] {
        let case = format!("maxResults {max_results:?}");
        let listed = list_recipes_all(&emulator, None, max_results).await;
        assert_eq!(
            listed_recipe_arns(&listed),
            expected,
            "case {case:?}: expected every published recipe exactly once, in ARN order"
        );

        for summary in &listed {
            let arn = summary["recipeArn"].as_str().unwrap_or_default();
            let entry = recipe_entry_of(arn);
            // A recipe is named by the last segment of its own ARN, and a recipe the
            // service publishes is ready to be used, so every summary reports it ACTIVE.
            assert_eq!(
                summary["name"].as_str(),
                Some(entry.name()),
                "case {case:?}: expected {arn:?} to be named after its ARN, got {summary}"
            );
            assert_eq!(
                summary["status"].as_str(),
                Some("ACTIVE"),
                "case {case:?}: expected {arn:?} to be ACTIVE, got {summary}"
            );
            assert_eq!(
                summary["domain"].as_str(),
                entry.domain,
                "case {case:?}: expected {arn:?}'s own domain, got {summary}"
            );
            assert!(
                summary["creationDateTime"].is_number()
                    && summary["lastUpdatedDateTime"].is_number(),
                "case {case:?}: expected {arn:?} to carry both timestamps, got {summary}"
            );
        }
    }

    // A listing REPORTS: two listings a call apart agree on every published property,
    // because a recipe's publication instant is the catalog's and not this read's. The
    // last-update member is the read's own instant (asserted in `recipe_catalog.rs`), so it
    // is the one member two listings do not share.
    let first = list_recipes_all(&emulator, None, None).await;
    let again = list_recipes_all(&emulator, None, None).await;
    assert_eq!(
        catalog_without_the_read_s_own_instant(&first),
        catalog_without_the_read_s_own_instant(&again),
        "case \"a second listing\": expected a read to change nothing"
    );
}

/// Every summary of `listed` without the member a read stamps with its own instant, so two
/// reads of the published catalog can be compared on what the catalog itself holds.
fn catalog_without_the_read_s_own_instant(listed: &[Value]) -> Vec<Value> {
    listed
        .iter()
        .map(|summary| {
            let mut summary = summary.clone();
            if let Some(members) = summary.as_object_mut() {
                members.remove("lastUpdatedDateTime");
            }
            summary
        })
        .collect()
}

#[tokio::test]
async fn list_recipes_domain_filter_selects_the_use_cases_of_that_domain() {
    let emulator = Pipeline::new();
    let whole_catalog = listed_recipe_arns(&list_recipes_all(&emulator, None, None).await);

    let mut from_domains: Vec<String> = Vec::new();
    for domain in DOMAINS {
        let case = format!("domain {domain}");
        // Every page size, so the filter is applied to each page and not only the first.
        for max_results in [None, Some(1), Some(100)] {
            let listed = list_recipes_all(&emulator, Some(domain), max_results).await;
            assert_eq!(
                listed_recipe_arns(&listed),
                expected_recipe_arns(Some(domain)),
                "case {case:?}: expected exactly that domain's use cases at maxResults \
                 {max_results:?}"
            );
        }

        let listed = list_recipes_all(&emulator, Some(domain), None).await;
        assert!(
            !listed.is_empty(),
            "case {case:?}: expected the domain to publish at least one use case"
        );
        for summary in &listed {
            let arn = summary["recipeArn"].as_str().unwrap_or_default();
            assert_eq!(
                summary["domain"].as_str(),
                Some(*domain),
                "case {case:?}: expected every reported recipe to belong to it, got {summary}"
            );
            assert!(
                whole_catalog.iter().any(|listed| listed == arn),
                "case {case:?}: expected {arn:?} to be in the unfiltered listing too"
            );
        }
        from_domains.extend(listed_recipe_arns(&listed));
    }

    // The domain listings PARTITION what they cover: no recipe is a use case of two
    // domains, and the recipes belonging to none are reported only by the unfiltered
    // listing.
    let unique: BTreeSet<&String> = from_domains.iter().collect();
    assert_eq!(
        unique.len(),
        from_domains.len(),
        "expected the domain listings to be disjoint, got {from_domains:?}"
    );
    assert!(
        from_domains.len() < whole_catalog.len(),
        "expected the unfiltered listing to also report the recipes of no domain, got \
         {whole_catalog:?}"
    );

    // `recipeProvider` narrows nothing: every recipe here is provided by the service,
    // which is the only value the member models.
    let listed = emulator
        .control_ok(
            "ListRecipes",
            &json!({"recipeProvider": "SERVICE", "maxResults": 100}),
            "recipeProvider SERVICE",
        )
        .await;
    assert_eq!(
        listed_recipe_arns(listed["recipes"].as_array().unwrap_or(&Vec::new())),
        whole_catalog,
        "case \"recipeProvider SERVICE\": expected the whole catalog"
    );
}

#[tokio::test]
async fn describe_recipe_agrees_with_the_listing_for_every_published_recipe() {
    let emulator = Pipeline::new();

    for summary in &list_recipes_all(&emulator, None, None).await {
        let arn = summary["recipeArn"].as_str().unwrap_or_default();
        let entry = recipe_entry_of(arn);
        let body = emulator
            .control_ok("DescribeRecipe", &json!({"recipeArn": arn}), arn)
            .await;
        let recipe = &body["recipe"];

        // A summary is the describe's answer without the members only a describe serves,
        // so every member the two share and the catalog publishes agrees. The last-update
        // member is the READ's own instant rather than a published one, so the two reads
        // report two instants; it is asserted in `recipe_catalog.rs`.
        for member in ["name", "recipeArn", "status", "creationDateTime"] {
            assert_eq!(
                recipe[member], summary[member],
                "case {arn:?}: expected the describe's {member} to agree with the listing's, got \
                 {recipe} against {summary}"
            );
        }

        // The members only a describe serves: the type the recipe belongs to, what it
        // does, and the algorithm and feature transformation it trains with — both named
        // after the recipe itself.
        assert_eq!(
            recipe["recipeType"].as_str(),
            Some(entry.recipe_type),
            "case {arn:?}: expected its own recipe type, got {recipe}"
        );
        assert!(
            recipe["description"]
                .as_str()
                .is_some_and(|text| !text.is_empty()),
            "case {arn:?}: expected a description, got {recipe}"
        );
        assert_eq!(
            (
                recipe["algorithmArn"].as_str(),
                recipe["featureTransformationArn"].as_str(),
            ),
            (
                Some(entry.algorithm_arn().as_str()),
                Some(entry.feature_transformation_arn().as_str()),
            ),
            "case {arn:?}: expected the algorithm and feature transformation named after it, got \
             {recipe}"
        );

        // A pure read: described twice, a recipe reads the same — every published property
        // of it, that is. The last-update member is the read's own instant, so the second
        // describe stamps its own (asserted in `recipe_catalog.rs`).
        let again = emulator
            .control_ok("DescribeRecipe", &json!({"recipeArn": arn}), arn)
            .await;
        for member in [
            "name",
            "recipeArn",
            "algorithmArn",
            "featureTransformationArn",
            "status",
            "description",
            "creationDateTime",
            "recipeType",
        ] {
            assert_eq!(
                again["recipe"][member], recipe[member],
                "case {arn:?}: expected a read to change nothing, {member} became {again}"
            );
        }
    }
}

#[tokio::test]
async fn an_arn_naming_no_published_recipe_is_refused_wherever_it_is_resolved() {
    let emulator = Pipeline::new();

    // Every row is a well-formed Personalize ARN (the modelled `Arn` pattern is checked
    // before the handler runs) naming no recipe the service publishes: a withdrawn
    // recipe, a version of a published recipe that does not exist, a domain use case under
    // another name, an account-scoped ARN, and another partition's.
    let rows: &[(&str, &str)] = &[
        (
            "a recipe the catalog does not publish",
            "arn:aws:personalize:::recipe/aws-hrnn",
        ),
        (
            "a version of a published recipe that does not exist",
            "arn:aws:personalize:::recipe/aws-user-personalization-v9",
        ),
        (
            "a domain use case under another name",
            "arn:aws:personalize:::recipe/aws-ecomm-most-viewed",
        ),
        (
            "an account-scoped recipe ARN",
            "arn:aws:personalize:us-east-1:000000000000:recipe/aws-sims",
        ),
        (
            "another partition's recipe ARN",
            "arn:aws-cn:personalize:::recipe/aws-sims",
        ),
    ];

    for (case, arn) in rows {
        let (status, body) = emulator
            .control("DescribeRecipe", &json!({"recipeArn": arn}))
            .await;
        assert_eq!(
            (status, error_code(&body), error_message(&body)),
            (
                CLIENT_ERROR_STATUS,
                "InvalidInputException".to_string(),
                unpublished_recipe_message(arn)
            ),
            "case {case:?}: expected the unpublished-recipe refusal for {arn:?}, got {status} \
             {body}"
        );
    }

    // The SAME refusal wherever a `recipeArn` is resolved: a create naming a recipe the
    // service does not publish reads exactly as a describe of one does.
    let unknown = "arn:aws:personalize:::recipe/aws-hrnn";
    let (status, body) = emulator
        .control(
            "CreateSolution",
            &json!({
                "name": "solution-of-an-unpublished-recipe",
                "datasetGroupArn":
                    format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/never-created"),
                "recipeArn": unknown,
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body), error_message(&body)),
        (
            CLIENT_ERROR_STATUS,
            "InvalidInputException".to_string(),
            unpublished_recipe_message(unknown)
        ),
        "case \"CreateSolution of an unpublished recipe\": expected the same refusal a describe \
         gives, got {status} {body}"
    );
}

#[tokio::test]
async fn list_recipes_resumes_only_from_a_token_it_issued() {
    let emulator = Pipeline::new();
    let expected = expected_recipe_arns(None);

    let page = emulator
        .control_ok("ListRecipes", &json!({"maxResults": 1}), "a real page")
        .await;
    let own_token = page["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case \"a real page\": expected a nextToken, got {page}"))
        .to_string();

    // A page of a SIBLING listing, which this one must not resume from either.
    let sibling = emulator
        .control_ok("ListSchemas", &json!({"maxResults": 1}), "a sibling listing")
        .await;
    let sibling_token = sibling["nextToken"].as_str().map(ToString::to_string);

    let mut refused: Vec<(String, String)> = vec![
        ("an arbitrary string".to_string(), "bogus".to_string()),
        ("an ARN pasted in raw".to_string(), expected[0].clone()),
        (
            "hex that decodes to no tagged key".to_string(),
            "6e6f742d612d746f6b656e".to_string(),
        ),
        ("the empty string".to_string(), String::new()),
    ];
    if let Some(sibling_token) = sibling_token {
        refused.push(("another listing's token".to_string(), sibling_token));
    }

    for (case, token) in refused {
        let (status, body) = emulator
            .control("ListRecipes", &json!({"nextToken": token}))
            .await;
        assert_eq!(
            (status, error_code(&body)),
            (CLIENT_ERROR_STATUS, "InvalidNextTokenException".to_string()),
            "case {case:?}: expected the token refusal, got {status} {body}"
        );
    }

    // The token this listing issued resumes it, after the recipe its page ended on.
    let resumed = emulator
        .control_ok(
            "ListRecipes",
            &json!({"nextToken": own_token}),
            "its own token",
        )
        .await;
    assert_eq!(
        listed_recipe_arns(resumed["recipes"].as_array().unwrap_or(&Vec::new())),
        expected[1..].to_vec(),
        "case \"its own token\": expected the listing to resume after the first recipe"
    );
}

// ---------------------------------------------------------------------------
// The catalog's MEMBERSHIP, its per-recipe dates and its published descriptions
// ---------------------------------------------------------------------------
//
// A recipe is published BY the service, so everything a read reports of one is a property
// of the published catalog rather than of this run or this read. Three rules follow, and
// each is a table below:
//
//  * the listing reports every recipe the published listing enumerates and nothing else —
//    each of them is also one a describe resolves and a create may name, while an entry
//    the published listing leaves out is resolvable without being listed (the cases in
//    `recipe_catalog.rs`);
//  * `creationDateTime` is the instant THAT recipe's entry was added to the catalog, so
//    entries added to the catalog apart report different instants, while
//    `lastUpdatedDateTime` is not an entry's date at all: one instant shared by every entry
//    of a response, later than each entry's own creation, stamped where the read is served
//    (the cases in `recipe_catalog.rs`);
//  * `description` is the text the catalog publishes for that recipe, so no two recipes
//    report the same one.

/// The recipes Amazon Personalize's published listing enumerates, each with the
/// `recipeType` and the `domain` its catalog entry carries. Hand-written: the model
/// enumerates no recipe at all — `recipeArn` is a plain `Arn` and a summary carries only
/// name/ARN/status/domain and the two dates (source:
/// `smithy_query(query="shape", shape="RecipeSummary")`) — so the listing's membership can
/// only be the set the service publishes under `arn:aws:personalize:::recipe/`.
///
/// The rows span the catalog rather than restating one case: every recipe type a listed
/// recipe belongs to, the user-segmentation and semantic-similarity recipes no campaign
/// serves, and each domain's use cases — so entries no report cited (aws-sims,
/// aws-trending-now, aws-vod-top-picks, …) are asserted beside the ones that were. A
/// recipe the published listing does NOT enumerate is a case of its own, in
/// `recipe_catalog.rs`.
const PUBLISHED_RECIPES: &[(&str, &str, Option<&str>)] = &[
    ("aws-user-personalization", "USER_PERSONALIZATION", None),
    ("aws-user-personalization-v2", "USER_PERSONALIZATION", None),
    ("aws-popularity-count", "USER_PERSONALIZATION", None),
    ("aws-trending-now", "USER_PERSONALIZATION", None),
    ("aws-similar-items", "RELATED_ITEMS", None),
    ("aws-sims", "RELATED_ITEMS", None),
    ("aws-semantic-similarity", "RELATED_ITEMS", None),
    ("aws-personalized-ranking", "PERSONALIZED_RANKING", None),
    ("aws-personalized-ranking-v2", "PERSONALIZED_RANKING", None),
    ("aws-item-affinity", "USER_SEGMENTATION", None),
    ("aws-item-attribute-affinity", "USER_SEGMENTATION", None),
    (
        "aws-ecomm-customers-who-viewed-x-also-viewed",
        "RELATED_ITEMS",
        Some("ECOMMERCE"),
    ),
    (
        "aws-ecomm-frequently-bought-together",
        "RELATED_ITEMS",
        Some("ECOMMERCE"),
    ),
    (
        "aws-ecomm-popular-items-by-views",
        "USER_PERSONALIZATION",
        Some("ECOMMERCE"),
    ),
    (
        "aws-ecomm-popular-items-by-purchases",
        "USER_PERSONALIZATION",
        Some("ECOMMERCE"),
    ),
    (
        "aws-ecomm-recommended-for-you",
        "USER_PERSONALIZATION",
        Some("ECOMMERCE"),
    ),
    (
        "aws-vod-because-you-watched-x",
        "RELATED_ITEMS",
        Some("VIDEO_ON_DEMAND"),
    ),
    (
        "aws-vod-more-like-x",
        "RELATED_ITEMS",
        Some("VIDEO_ON_DEMAND"),
    ),
    (
        "aws-vod-most-popular",
        "USER_PERSONALIZATION",
        Some("VIDEO_ON_DEMAND"),
    ),
    (
        "aws-vod-top-picks",
        "USER_PERSONALIZATION",
        Some("VIDEO_ON_DEMAND"),
    ),
    (
        "aws-vod-trending-now",
        "USER_PERSONALIZATION",
        Some("VIDEO_ON_DEMAND"),
    ),
];

/// Recipes whose entries were added to the catalog APART, so no two of them may report the
/// same `creationDateTime`: a recipe the catalog has carried since the service launched,
/// the two user-segmentation entries (added weeks apart), the trend-based entry, a
/// next-generation one, and the newest entry.
const RECIPES_OF_DIFFERENT_RELEASES: &[&str] = &[
    "aws-sims",
    "aws-item-affinity",
    "aws-item-attribute-affinity",
    "aws-trending-now",
    "aws-personalized-ranking-v2",
    "aws-semantic-similarity",
];

/// Recipes whose entries the catalog has carried since the SAME release, which therefore
/// report one `creationDateTime`: two of the recipes Amazon Personalize launched with, and
/// the two next-generation entries added together.
const RECIPES_OF_ONE_RELEASE: &[(&str, &str)] = &[
    ("aws-sims", "aws-personalized-ranking"),
    ("aws-user-personalization-v2", "aws-personalized-ranking-v2"),
];

/// The description the published catalog carries for the current User-Personalization
/// recipe, byte for byte. It is fixed text of the catalog entry — nothing in it is taken
/// from the request or from state — and it is what `Recipe$description`, "The description
/// of the recipe" (`smithy_query(query="shape", shape="Recipe")`), reports for that recipe.
const USER_PERSONALIZATION_DESCRIPTION: &str =
    "Predicts items a user will interact with and performs exploration on cold items. Based \
     on Hierarchical Recurrent Neural Networks which model the temporal order of user-item \
     interactions.";

/// The summary of the recipe named `name`, out of a whole listing.
fn summary_named<'a>(listed: &'a [Value], name: &str) -> &'a Value {
    listed
        .iter()
        .find(|summary| summary["name"].as_str() == Some(name))
        .unwrap_or_else(|| {
            panic!(
                "case {name:?}: expected the listing to publish it, got {:?}",
                listed
                    .iter()
                    .filter_map(|summary| summary["name"].as_str())
                    .collect::<Vec<_>>()
            )
        })
}

#[tokio::test]
async fn list_recipes_publishes_every_recipe_of_the_published_catalog() {
    let emulator = Pipeline::new();
    let listed = list_recipes_all(&emulator, None, None).await;

    for (name, recipe_type, domain) in PUBLISHED_RECIPES {
        let summary = summary_named(&listed, name);
        let arn = format!("arn:aws:personalize:::recipe/{name}");
        assert_eq!(
            (
                summary["recipeArn"].as_str(),
                summary["status"].as_str(),
                summary["domain"].as_str(),
            ),
            (Some(arn.as_str()), Some("ACTIVE"), *domain),
            "case {name:?}: expected the published recipe's ARN, status and domain, got {summary}"
        );

        // The same recipe is one a describe resolves, which is where its type is reported.
        let described = emulator
            .control_ok("DescribeRecipe", &json!({"recipeArn": arn}), name)
            .await;
        assert_eq!(
            described["recipe"]["recipeType"].as_str(),
            Some(*recipe_type),
            "case {name:?}: expected its published recipe type, got {described}"
        );
    }

    // The catalog is exactly that set: a listing reports no recipe beyond it either.
    let published: BTreeSet<&str> = PUBLISHED_RECIPES.iter().map(|(name, ..)| *name).collect();
    let reported: BTreeSet<&str> = listed
        .iter()
        .filter_map(|summary| summary["name"].as_str())
        .collect();
    assert_eq!(
        reported, published,
        "expected the listing to report exactly the published catalog"
    );
}

#[tokio::test]
async fn a_create_may_name_every_recipe_the_catalog_publishes() {
    let emulator = Pipeline::new();

    // A `CreateSolution` resolves its `recipeArn` BEFORE the dataset group it trains on,
    // so naming a dataset group that was never created separates the two refusals: a
    // published recipe gets past the recipe resolution and is refused for the group, while
    // one the catalog does not publish is refused for the recipe itself.
    let group = format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/never-created");
    for (index, (name, ..)) in PUBLISHED_RECIPES.iter().enumerate() {
        let arn = format!("arn:aws:personalize:::recipe/{name}");
        let (_, body) = emulator
            .control(
                "CreateSolution",
                &json!({
                    "name": format!("solution-of-a-published-recipe-{index}"),
                    "datasetGroupArn": group,
                    "recipeArn": arn,
                }),
            )
            .await;
        assert_eq!(
            (error_code(&body), error_message(&body) == unpublished_recipe_message(&arn)),
            ("ResourceNotFoundException".to_string(), false),
            "case {name:?}: expected a published recipe to resolve and the create to be refused \
             for its dataset group, got {body}"
        );
    }
}

#[tokio::test]
async fn recipe_dates_report_each_recipe_s_publication_and_the_instant_the_read_is_served() {
    let emulator = Pipeline::new();
    let listed = list_recipes_all(&emulator, None, None).await;

    let date_of = |summary: &Value, member: &str, name: &str| -> f64 {
        summary[member].as_f64().unwrap_or_else(|| {
            panic!("case {name:?}: expected {member} to be an epoch-seconds number, got {summary}")
        })
    };

    let mut last_updated: Option<f64> = None;
    for (name, ..) in PUBLISHED_RECIPES {
        let summary = summary_named(&listed, name);
        let created = date_of(summary, "creationDateTime", name);
        let updated = date_of(summary, "lastUpdatedDateTime", name);

        // A publication instant is the catalog's own, written in whole seconds.
        assert_eq!(
            created.fract(),
            0.0,
            "case {name:?}: expected creationDateTime in whole epoch seconds, got {created}"
        );
        for (member, value) in [("creationDateTime", created), ("lastUpdatedDateTime", updated)] {
            assert!(
                value > 0.0,
                "case {name:?}: expected {member} after the epoch, got {value}"
            );
        }

        // The last-update member is the instant this read was served, so it is later than
        // every entry's own publication and a client cannot read a recipe's creation out of
        // it.
        assert!(
            updated > created,
            "case {name:?}: expected the last-update instant {updated} to be later than the \
             instant the recipe's own entry was added, {created}"
        );

        // ONE last-update instant across the whole response.
        match last_updated {
            None => last_updated = Some(updated),
            Some(first) => assert_eq!(
                updated, first,
                "case {name:?}: expected the response's one last-update instant {first}, got \
                 {updated}"
            ),
        }
    }

    // `creationDateTime` is the ENTRY's own: recipes the catalog gained in different
    // releases report different instants, and recipes it gained together report one.
    let creation_of = |name: &str| date_of(summary_named(&listed, name), "creationDateTime", name);
    for (index, name) in RECIPES_OF_DIFFERENT_RELEASES.iter().enumerate() {
        for other in &RECIPES_OF_DIFFERENT_RELEASES[index + 1..] {
            assert!(
                (creation_of(name) - creation_of(other)).abs() > f64::EPSILON,
                "case {name:?} against {other:?}: expected recipes the catalog gained in \
                 different releases to report different creation instants, both report {}",
                creation_of(name)
            );
        }
    }
    for (first, second) in RECIPES_OF_ONE_RELEASE {
        assert_eq!(
            creation_of(first),
            creation_of(second),
            "case {first:?} against {second:?}: expected entries added to the catalog together \
             to report one creation instant"
        );
    }

    // A describe of a recipe reports the same publication instant the listing does, and a
    // second read reports it again: that date belongs to the catalog, not to the read. Its
    // last-update member is the describe's own instant, so it is not behind the listing's.
    for name in RECIPES_OF_DIFFERENT_RELEASES {
        let arn = format!("arn:aws:personalize:::recipe/{name}");
        let described = emulator
            .control_ok("DescribeRecipe", &json!({"recipeArn": arn}), name)
            .await;
        let summary = summary_named(&listed, name);
        assert_eq!(
            described["recipe"]["creationDateTime"], summary["creationDateTime"],
            "case {name:?}: expected the describe's creationDateTime to be the listing's, got \
             {described}"
        );
        let described_update = date_of(&described["recipe"], "lastUpdatedDateTime", name);
        assert!(
            Some(described_update) >= last_updated,
            "case {name:?}: expected the describe's last-update instant {described_update} not to \
             be earlier than the listing's {last_updated:?}, got {described}"
        );
    }
}

#[tokio::test]
async fn describe_recipe_reports_the_description_the_catalog_publishes() {
    let emulator = Pipeline::new();

    // The recorded case: the catalog's text for the current User-Personalization recipe,
    // byte for byte.
    let arn = "arn:aws:personalize:::recipe/aws-user-personalization";
    let described = emulator
        .control_ok("DescribeRecipe", &json!({"recipeArn": arn}), arn)
        .await;
    assert_eq!(
        described["recipe"]["description"].as_str(),
        Some(USER_PERSONALIZATION_DESCRIPTION),
        "case {arn:?}: expected the published description, got {described}"
    );

    // And the rule it is one case of: every published recipe reports ITS OWN description,
    // so no two recipes of the catalog report the same text.
    let mut texts: BTreeSet<String> = BTreeSet::new();
    for (name, ..) in PUBLISHED_RECIPES {
        let arn = format!("arn:aws:personalize:::recipe/{name}");
        let described = emulator
            .control_ok("DescribeRecipe", &json!({"recipeArn": arn}), name)
            .await;
        let description = described["recipe"]["description"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: expected a description, got {described}"))
            .to_string();
        assert!(
            description.ends_with('.') && description.len() > 1,
            "case {name:?}: expected the catalog's sentence, got {description:?}"
        );
        assert!(
            texts.insert(description.clone()),
            "case {name:?}: expected a description of its own, got one another recipe also \
             reports: {description:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// What a read reports of a resource's own stored properties
// ---------------------------------------------------------------------------

/// A solution carries a configuration OBJECT whether or not its create supplied one, so
/// `DescribeSolution` and `DescribeSolutionVersion` always report a traversable
/// `solutionConfig` — the configuration submitted, or an empty one.
///
/// The rows differ in the configuration the create supplies: none at all, an empty one,
/// and ones naming members the configuration shape declares (source:
/// `smithy_query(query="shape", shape="SolutionConfig")`, whose members include
/// `eventValueThreshold`, `algorithmHyperParameters`, `featureTransformationParameters`
/// and `trainingDataConfig`).
#[tokio::test]
async fn a_solution_reports_a_configuration_object_whatever_its_create_supplied() {
    let emulator = Pipeline::new();
    let suffix = "solution-config";
    let group = emulator.active_group("solution configurations", suffix).await;
    // A solution trains on a dataset group holding interactions, so the versions below
    // are real trained versions rather than failed ones.
    emulator
        .import_dataset(
            "solution configurations",
            suffix,
            &group,
            "Interactions",
            &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"],
            &interactions_csv(3),
        )
        .await;

    let rows: Vec<(&str, Option<Value>)> = vec![
        ("no solutionConfig member", None),
        ("an empty solutionConfig", Some(json!({}))),
        (
            "an event value threshold",
            Some(json!({"eventValueThreshold": "0.5"})),
        ),
        (
            "algorithm hyperparameters",
            Some(json!({"algorithmHyperParameters": {"hidden_dimension": "55"}})),
        ),
        (
            "a training data configuration",
            Some(json!({
                "trainingDataConfig": {"excludedDatasetColumns": {"Interactions": ["EVENT_TYPE"]}}
            })),
        ),
        (
            "a configuration naming two members",
            Some(json!({
                "eventValueThreshold": "1.25",
                "featureTransformationParameters": {"max_hist_length": "20"},
            })),
        ),
    ];

    for (index, (case, config)) in rows.iter().enumerate() {
        let mut body = json!({
            "name": format!("solution-config-{index}"),
            "datasetGroupArn": group,
            "recipeArn": RANKING_RECIPE,
        });
        if let Some(config) = config {
            body["solutionConfig"] = config.clone();
        }
        let solution = emulator.control_ok("CreateSolution", &body, case).await["solutionArn"]
            .as_str()
            .expect("a solutionArn")
            .to_string();

        // A create that named no configuration left an EMPTY one, which is what the read
        // reports: a client reading `solutionConfig` gets an object either way.
        let expected = config.clone().unwrap_or_else(|| json!({}));

        let reported = emulator
            .describe_once("DescribeSolution", "solutionArn", "solution", &solution, case)
            .await;
        assert_eq!(
            reported["solutionConfig"], expected,
            "case {case:?}: expected DescribeSolution to report solutionConfig {expected}, got \
             {reported}"
        );

        // The version trains with its solution's configuration, and reports the same one.
        let version = emulator
            .control_ok(
                "CreateSolutionVersion",
                &json!({"solutionArn": solution}),
                case,
            )
            .await["solutionVersionArn"]
            .as_str()
            .expect("a solutionVersionArn")
            .to_string();
        let reported = emulator
            .describe_once(
                "DescribeSolutionVersion",
                "solutionVersionArn",
                "solutionVersion",
                &version,
                case,
            )
            .await;
        assert_eq!(
            reported["solutionConfig"], expected,
            "case {case:?}: expected DescribeSolutionVersion to report solutionConfig \
             {expected}, got {reported}"
        );
    }
}

/// A created solution version is addressed by the name its create supplied: the last
/// segment of `solutionVersionArn` is that name, and a generated id is minted only for a
/// create that supplied none.
///
/// The rows span the modelled `Name` (source: `CreateSolutionVersion$name`, pattern
/// `^[a-zA-Z0-9][a-zA-Z0-9\-_]*$`, length 1..63): the shortest name, the longest, one
/// starting with a digit, and ones carrying the separators the pattern admits.
#[tokio::test]
async fn a_solution_version_is_addressed_by_the_name_its_create_supplied() {
    let emulator = Pipeline::new();
    let suffix = "version-naming";
    let case = "named solution versions";
    let group = emulator.active_group(case, suffix).await;
    emulator
        .import_dataset(
            case,
            suffix,
            &group,
            "Interactions",
            &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"],
            &interactions_csv(3),
        )
        .await;
    let solution_name = format!("solution-{suffix}");
    let solution = emulator
        .control_ok(
            "CreateSolution",
            &json!({
                "name": solution_name,
                "datasetGroupArn": group,
                "recipeArn": RANKING_RECIPE,
            }),
            case,
        )
        .await["solutionArn"]
        .as_str()
        .expect("a solutionArn")
        .to_string();

    // The longest name the model admits: 63 characters, the first of which the pattern
    // requires to be alphanumeric.
    let longest = format!("v{}", "x".repeat(62));
    let rows: Vec<(&str, String)> = vec![
        ("a plain name", "rerun".to_string()),
        ("the shortest name", "A".to_string()),
        (
            "a name carrying a hyphen and an underscore",
            "v2-2026_build".to_string(),
        ),
        ("a name starting with a digit", "2026rebuild".to_string()),
        ("the longest name", longest),
    ];

    for (case, name) in &rows {
        let created = emulator
            .control_ok(
                "CreateSolutionVersion",
                &json!({"solutionArn": solution, "name": name}),
                case,
            )
            .await;
        // Predicted rather than echoed: the solution's own ARN followed by the name the
        // request supplied.
        let expected =
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:solution/{solution_name}/{name}");
        assert_eq!(
            created["solutionVersionArn"].as_str().unwrap_or_default(),
            expected,
            "case {case:?}: expected the create to mint {expected}, got {created}"
        );

        // And the version answers to the ARN the caller's own name composed.
        let reported = emulator
            .describe_once(
                "DescribeSolutionVersion",
                "solutionVersionArn",
                "solutionVersion",
                &expected,
                case,
            )
            .await;
        assert_eq!(
            reported["solutionVersionArn"].as_str().unwrap_or_default(),
            expected,
            "case {case:?}: expected the version at {expected} to report that ARN, got {reported}"
        );
    }

    // A create that supplies NO name falls back to a generated id, which is still unique
    // per create — the name is used where the request gives one, never invented over one.
    let mut generated: Vec<String> = Vec::new();
    for case in ["the first unnamed create", "the second unnamed create"] {
        let arn = emulator
            .control_ok(
                "CreateSolutionVersion",
                &json!({"solutionArn": solution}),
                case,
            )
            .await["solutionVersionArn"]
            .as_str()
            .expect("a solutionVersionArn")
            .to_string();
        let segment = arn.rsplit('/').next().unwrap_or_default().to_string();
        assert!(
            arn.starts_with(&format!("{solution}/")) && !segment.is_empty(),
            "case {case:?}: expected a generated id under {solution}, got {arn:?}"
        );
        assert!(
            !rows.iter().any(|(_, name)| *name == segment),
            "case {case:?}: expected an id no request supplied, got {segment:?}"
        );
        emulator
            .describe_once(
                "DescribeSolutionVersion",
                "solutionVersionArn",
                "solutionVersion",
                &arn,
                case,
            )
            .await;
        generated.push(arn);
    }
    assert_ne!(
        generated[0], generated[1],
        "case \"two unnamed creates\": expected two distinguishable solution versions"
    );
}

/// A dataset import job reports whether it publishes attribution metrics: the flag the
/// create asked for, or the feature's off default when it asked for nothing — never an
/// absent member a caller cannot tell from publication being off.
///
/// The rows differ in the flag the create supplies (absent, set, cleared) and in the
/// dataset the job imports into, so the rule is not keyed to one request shape.
#[tokio::test]
async fn a_dataset_import_job_reports_whether_it_publishes_attribution_metrics() {
    let emulator = Pipeline::new();
    let suffix = "attribution-metrics";
    let case = "attribution metrics";
    let group = emulator.active_group(case, suffix).await;
    let interactions = emulator
        .import_dataset(
            case,
            suffix,
            &group,
            "Interactions",
            &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"],
            &interactions_csv(3),
        )
        .await;
    let items = emulator
        .import_dataset(
            case,
            &format!("{suffix}-items"),
            &group,
            "Items",
            &["ITEM_ID", "GENRE"],
            &items_csv(3),
        )
        .await;

    let interactions_key = format!("{suffix}/more-interactions.csv");
    emulator
        .upload(&interactions_key, &interactions_csv(2))
        .await;
    let items_key = format!("{suffix}/more-items.csv");
    emulator.upload(&items_key, &items_csv(2)).await;

    let rows: Vec<(&str, Option<bool>, bool, &String, &String)> = vec![
        (
            "no publishAttributionMetricsToS3 member",
            None,
            false,
            &interactions,
            &interactions_key,
        ),
        (
            "publication requested",
            Some(true),
            true,
            &interactions,
            &interactions_key,
        ),
        (
            "publication declined",
            Some(false),
            false,
            &interactions,
            &interactions_key,
        ),
        (
            "an items dataset, no member",
            None,
            false,
            &items,
            &items_key,
        ),
    ];

    for (index, (case, requested, expected, dataset, key)) in rows.iter().enumerate() {
        let mut body = json!({
            "jobName": format!("attribution-{suffix}-{index}"),
            "datasetArn": dataset,
            "dataSource": {"dataLocation": format!("s3://{BUCKET}/{key}")},
            "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/PersonalizeImport"),
        });
        if let Some(requested) = requested {
            body["publishAttributionMetricsToS3"] = json!(requested);
        }
        let job = emulator.control_ok("CreateDatasetImportJob", &body, case).await
            ["datasetImportJobArn"]
            .as_str()
            .expect("a datasetImportJobArn")
            .to_string();

        let reported = emulator
            .await_active(
                "DescribeDatasetImportJob",
                "datasetImportJobArn",
                "datasetImportJob",
                &job,
                case,
            )
            .await;
        // Compared against the BOOLEAN, so an absent member or a member of another type
        // fails the case rather than reading as publication-off.
        assert_eq!(
            reported["publishAttributionMetricsToS3"],
            Value::Bool(*expected),
            "case {case:?}: expected publishAttributionMetricsToS3 {expected}, got {reported}"
        );
    }
}

// ---------------------------------------------------------------------------
// ListSolutionVersions
// ---------------------------------------------------------------------------
//
// RULE: `ListSolutionVersions` REPORTS the solution versions the account holds — HTTP 200
// with one summary per version, rebuilt from that version's own stored record (its ARN,
// the terminal status its training actually reached, the training mode its create asked
// for, whether it was asked for or created automatically, its timestamps, and a failure
// reason only for a version that failed), in the stable ARN order the store is keyed by,
// writing nothing. `solutionArn` narrows the listing to the versions OF that solution, and
// an ARN the account holds no solution for is refused as a missing solution rather than
// answered with an empty listing. `maxResults` bounds ONE page, the `nextToken` a page
// hands back resumes after the version that page ended on, the last page carries no token,
// and a token the listing did not itself issue is `InvalidNextTokenException`.
//
// The rows vary what the rule generalises over: how many solutions the account holds and
// how many versions each of them has (none, one, two), whether a version trained on a
// dataset group holding interactions or on one holding none, the recipe and training mode
// it was created with, whether its create named it, the page size, the filter, and the form
// of the `nextToken` offered.

/// "Whether the solution version was created automatically or manually"
/// (`SolutionVersion$trainingType`): every version below is one a request asked for.
const MANUAL_TRAINING_TYPE: &str = "MANUAL";

/// The terminal status of a version whose training succeeded, and of one whose training
/// found no data to fit a model to. Source: the model's own progression, "CREATE PENDING >
/// CREATE IN_PROGRESS > ACTIVE -or- CREATE FAILED".
const TRAINED_STATUS: &str = "ACTIVE";
const UNTRAINED_STATUS: &str = "CREATE FAILED";

/// "A FULL training considers all of the data in your dataset group"
/// (`SolutionVersion$trainingMode`): the mode a create that names none asks for.
const FULL_TRAINING_MODE: &str = "FULL";

/// One solution of the listing fixture: the versions it is asked for, and whether its
/// dataset group holds the interactions a model can be fitted to.
struct SolutionFixtureRow {
    case: &'static str,
    name: &'static str,
    recipe: &'static str,
    /// Whether the solution trains on the group holding imported interactions.
    trained: bool,
    /// Each version to create: the `name` its create supplies (`None` for a create that
    /// supplies none) and the `trainingMode` it asks for (`None` for a create that asks
    /// for none).
    versions: &'static [(Option<&'static str>, Option<&'static str>)],
}

/// The solutions the listing suites read: two recipes on a dataset group holding imported
/// interactions, one on a group holding none, and one solution nobody ever trained — so a
/// filter has versions of every terminal status to report, and one solution with nothing.
const SOLUTION_FIXTURE: &[SolutionFixtureRow] = &[
    SolutionFixtureRow {
        case: "a ranking solution retrained once",
        name: "listing-ranking",
        recipe: RANKING_RECIPE,
        trained: true,
        versions: &[(None, None), (Some("rerun"), None)],
    },
    SolutionFixtureRow {
        case: "a user-personalization solution retrained incrementally",
        name: "listing-user",
        recipe: USER_RECIPE,
        trained: true,
        // Only a version of a recipe supporting incremental training may ask for UPDATE,
        // which this recipe does — so the two rows differ in training mode.
        versions: &[(Some("full_1"), Some("FULL")), (Some("update_2"), Some("UPDATE"))],
    },
    SolutionFixtureRow {
        case: "a solution whose dataset group holds no interactions",
        name: "listing-untrained",
        recipe: RANKING_RECIPE_V2,
        trained: false,
        versions: &[(Some("attempt"), None)],
    },
    SolutionFixtureRow {
        case: "a solution nobody trained",
        name: "listing-unused",
        recipe: RELATED_RECIPE,
        trained: true,
        versions: &[],
    },
];

/// One created solution version, and what the listing has to report for it — written down
/// from what the create ASKED FOR and what its dataset group held, not read back off a
/// reply.
struct VersionFixture {
    case: String,
    solution: String,
    arn: String,
    status: &'static str,
    training_mode: &'static str,
}

/// Provision [`SOLUTION_FIXTURE`] and return every version it created, with the ARNs of
/// the solutions it created (including the one with no versions).
async fn solution_version_fixture(emulator: &Pipeline) -> (Vec<VersionFixture>, Vec<String>) {
    let case = "the solution version listing fixture";
    let trained_group = emulator.active_group(case, "listing-trained").await;
    emulator
        .import_dataset(
            case,
            "listing-trained",
            &trained_group,
            "Interactions",
            &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"],
            &interactions_csv(3),
        )
        .await;
    // The group a model cannot be fitted to: it holds records (an imported Items dataset,
    // which a solution may be created against) but no interactions, so its training run
    // has nothing to fit.
    let untrainable_group = emulator.active_group(case, "listing-items-only").await;
    let items = items_fixture(3);
    emulator
        .import_dataset(
            case,
            "listing-items-only",
            &untrainable_group,
            items.dataset_type,
            items.columns,
            &items.csv,
        )
        .await;

    let mut versions: Vec<VersionFixture> = Vec::new();
    let mut solutions: Vec<String> = Vec::new();
    for row in SOLUTION_FIXTURE {
        let group = if row.trained {
            &trained_group
        } else {
            &untrainable_group
        };
        let solution = emulator
            .control_ok(
                "CreateSolution",
                &json!({
                    "name": row.name,
                    "datasetGroupArn": group,
                    "recipeArn": row.recipe,
                }),
                row.case,
            )
            .await["solutionArn"]
            .as_str()
            .expect("a solutionArn")
            .to_string();
        solutions.push(solution.clone());

        for (name, training_mode) in row.versions {
            let mut body = json!({"solutionArn": solution});
            if let Some(name) = name {
                body["name"] = json!(name);
            }
            if let Some(training_mode) = training_mode {
                body["trainingMode"] = json!(training_mode);
            }
            let arn = emulator
                .control_ok("CreateSolutionVersion", &body, row.case)
                .await["solutionVersionArn"]
                .as_str()
                .expect("a solutionVersionArn")
                .to_string();
            versions.push(VersionFixture {
                case: format!("{} ({})", row.case, name.unwrap_or("an unnamed version")),
                solution: solution.clone(),
                arn,
                status: if row.trained {
                    TRAINED_STATUS
                } else {
                    UNTRAINED_STATUS
                },
                training_mode: training_mode.unwrap_or(FULL_TRAINING_MODE),
            });
        }
    }
    (versions, solutions)
}

/// The `solutionVersionArn` of each listed summary.
fn listed_version_arns(listed: &[Value]) -> Vec<String> {
    listed
        .iter()
        .map(|summary| {
            summary["solutionVersionArn"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Page through `ListSolutionVersions` for `solution` at `max_results`, returning every
/// summary it reported.
///
/// Asserts the paging invariants as it goes: a page never exceeds the requested size, and
/// the last page carries no token so a client's loop terminates.
async fn list_solution_versions_all(
    emulator: &Pipeline,
    solution: Option<&str>,
    max_results: Option<i64>,
) -> Vec<Value> {
    let case = format!("solution {solution:?} at maxResults {max_results:?}");
    let mut collected: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    for page in 0..100 {
        let mut body = serde_json::Map::new();
        if let Some(solution) = solution {
            body.insert("solutionArn".to_string(), Value::String(solution.to_string()));
        }
        if let Some(max_results) = max_results {
            body.insert("maxResults".to_string(), json!(max_results));
        }
        if let Some(token) = &next_token {
            body.insert("nextToken".to_string(), Value::String(token.clone()));
        }
        let response = emulator
            .control_ok("ListSolutionVersions", &Value::Object(body), &case)
            .await;
        let items = response["solutionVersions"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a solutionVersions list, got {response}")
            })
            .clone();
        if let Some(max_results) = max_results {
            assert!(
                items.len() as i64 <= max_results,
                "case {case:?}: page {page} returned {} items, more than the requested \
                 {max_results}",
                items.len()
            );
        }
        collected.extend(items);
        next_token = response["nextToken"].as_str().map(ToString::to_string);
        if next_token.is_none() {
            return collected;
        }
    }
    panic!("case {case:?}: pagination did not terminate");
}

#[tokio::test]
async fn list_solution_versions_reports_every_version_of_each_solution_at_every_page_size() {
    let emulator = Pipeline::new();

    // An account holding no solution version answers a 200 with an empty list, never a
    // refusal — whatever page size it is asked for.
    for max_results in [None, Some(1), Some(100)] {
        let case = format!("an empty account at maxResults {max_results:?}");
        let listed = list_solution_versions_all(&emulator, None, max_results).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: expected no solution version, got {listed:?}"
        );
    }

    let (created, solutions) = solution_version_fixture(&emulator).await;

    // Every filter the rule covers: the whole account, and each solution it holds —
    // including the one with no versions of its own.
    let mut filters: Vec<(String, Option<String>)> =
        vec![("the whole account".to_string(), None)];
    for solution in &solutions {
        filters.push((format!("the versions of {solution}"), Some(solution.clone())));
    }

    for (filter_case, filter) in &filters {
        let mut expected: Vec<String> = created
            .iter()
            .filter(|version| {
                filter
                    .as_ref()
                    .is_none_or(|solution| version.solution == *solution)
            })
            .map(|version| version.arn.clone())
            .collect();
        expected.sort();

        // `maxResults` is modelled 1..100: every size inside the range reports exactly the
        // filter's versions, as does an absent `maxResults`, and both bounds are accepted.
        for max_results in [None, Some(1), Some(2), Some(3), Some(100)] {
            let case = format!("{filter_case} at maxResults {max_results:?}");
            let listed =
                list_solution_versions_all(&emulator, filter.as_deref(), max_results).await;
            assert_eq!(
                listed_version_arns(&listed),
                expected,
                "case {case:?}: expected every version of the filter exactly once, in ARN order"
            );

            for summary in &listed {
                let arn = summary["solutionVersionArn"].as_str().unwrap_or_default();
                let fixture = created
                    .iter()
                    .find(|version| version.arn == arn)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: unexpected solution version {summary}")
                    });
                assert_eq!(
                    summary["status"].as_str(),
                    Some(fixture.status),
                    "case {case:?}: expected {} to report the status its training reached, got \
                     {summary}",
                    fixture.case
                );
                assert_eq!(
                    summary["trainingMode"].as_str(),
                    Some(fixture.training_mode),
                    "case {case:?}: expected {} to report the training mode its create asked \
                     for, got {summary}",
                    fixture.case
                );
                assert_eq!(
                    summary["trainingType"].as_str(),
                    Some(MANUAL_TRAINING_TYPE),
                    "case {case:?}: expected {} to report a version a request asked for, got \
                     {summary}",
                    fixture.case
                );
                assert!(
                    summary["creationDateTime"].is_number()
                        && summary["lastUpdatedDateTime"].is_number(),
                    "case {case:?}: expected {} to carry both timestamps, got {summary}",
                    fixture.case
                );
                // "If training a solution version fails, the reason behind the failure":
                // reported for a version that failed, and for no other.
                let reason = summary["failureReason"].as_str();
                if fixture.status == UNTRAINED_STATUS {
                    assert!(
                        reason.is_some_and(|reason| !reason.is_empty()),
                        "case {case:?}: expected {} to report why its training failed, got \
                         {summary}",
                        fixture.case
                    );
                } else {
                    assert!(
                        reason.is_none(),
                        "case {case:?}: expected {} to report no failure reason, got {summary}",
                        fixture.case
                    );
                }
            }
        }
    }

    // A listing REPORTS: every summary is what a describe of that version serves, and a
    // second listing a call later agrees with the first.
    for fixture in &created {
        let described = emulator
            .describe_once(
                "DescribeSolutionVersion",
                "solutionVersionArn",
                "solutionVersion",
                &fixture.arn,
                &fixture.case,
            )
            .await;
        assert_eq!(
            (
                described["status"].as_str(),
                described["trainingMode"].as_str(),
                described["trainingType"].as_str(),
                described["solutionArn"].as_str(),
            ),
            (
                Some(fixture.status),
                Some(fixture.training_mode),
                Some(MANUAL_TRAINING_TYPE),
                Some(fixture.solution.as_str()),
            ),
            "case {:?}: expected the describe to agree with the listing, got {described}",
            fixture.case
        );
    }
    let mut every: Vec<String> = created.iter().map(|version| version.arn.clone()).collect();
    every.sort();
    let again = list_solution_versions_all(&emulator, None, None).await;
    assert_eq!(
        listed_version_arns(&again),
        every,
        "case \"a second listing\": expected a read to change nothing"
    );
}

/// What a `solutionArn` resolving to nothing is refused with, in this service's own
/// wording for a missing solution. Written out here rather than read from `crate::state`:
/// a test asserting the handler's own constant would pass whatever that constant said.
fn absent_solution_message(arn: &str) -> String {
    format!("The given solution does not exist: {arn}")
}

/// The same for a `solutionVersionArn` resolving to nothing, which Amazon Personalize words
/// Arn-generically — naming neither the kind of resource nor the solution the version's ARN
/// is nested in.
fn absent_solution_version_message(arn: &str) -> String {
    format!("Resource Arn {arn} does not exist.")
}

/// What a solution delete a campaign still deploys a version of is refused with: one fixed
/// sentence for the class, naming neither the solution nor the campaigns holding it.
const SOLUTION_IN_USE_MESSAGE: &str =
    "The provided solution is being referenced by one or more campaigns";

/// The terminal status of a solution version whose creation was stopped. Source:
/// `smithy_query(query="doc", shape="SolutionVersion", member="status")`, which lists
/// `CREATE STOPPED` among the states a solution version can be in.
const CREATE_STOPPED: &str = "CREATE STOPPED";

/// The columns the interactions schema of the suite below declares.
const MUTATION_COLUMNS: &[&str] = &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"];

/// RULE: a mutation this control plane ACCEPTS is applied to the stored resource before it
/// answers, so the next read of that resource serves the mutated state and nothing else: a
/// deleted solution and every version of it stop resolving, a version whose creation was
/// stopped reports `CREATE STOPPED` and can no longer be deployed, and an updated solution
/// reports both the configuration the update submitted and a summary of that update. A
/// mutation it REFUSES changes nothing at all.
///
/// Driven on a real pipeline — a dataset group whose interactions an import actually read,
/// so each solution version here trained successfully and each campaign deploys a model —
/// which is what makes the in-use refusal and the undeployable stopped version reachable.
#[tokio::test]
async fn every_accepted_solution_mutation_reaches_the_following_read() {
    let emulator = Pipeline::new();
    let case = "solution mutations over a provisioned pipeline";
    let group = emulator.active_group(case, "mutations").await;
    emulator
        .import_dataset(
            case,
            "mutations",
            &group,
            "Interactions",
            MUTATION_COLUMNS,
            &interactions_csv(CATALOG_ITEMS),
        )
        .await;

    // Three solutions of the one group: one deployed in a campaign, one to delete, and one
    // whose version's creation is stopped.
    let (deployed, deployed_version, _) = emulator
        .train(case, "mutations-deployed", &group, RANKING_RECIPE)
        .await;
    let campaign = emulator
        .deploy(case, "mutations-deployed", &deployed_version, false)
        .await;
    let (doomed, doomed_version, _) = emulator
        .train(case, "mutations-deleted", &group, RANKING_RECIPE)
        .await;
    let (stopped_solution, stopped_version, reported) = emulator
        .train(case, "mutations-stopped", &group, RANKING_RECIPE)
        .await;
    assert_eq!(
        reported["status"].as_str().unwrap_or(""),
        "ACTIVE",
        "case {case:?}: expected the version to train before it is stopped, got {reported}"
    );

    // A solution a campaign deploys a version of cannot be deleted: "before deleting a
    // solution, you must delete all campaigns based on the solution".
    let (status, body) = emulator
        .control("DeleteSolution", &json!({"solutionArn": deployed}))
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a deployed solution's delete to be refused, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceInUseException",
        "case {case:?}: expected the in-use class, got {body}"
    );
    assert_eq!(
        error_message(&body),
        SOLUTION_IN_USE_MESSAGE,
        "case {case:?}: expected the in-use wording, got {body}"
    );
    let still_there = emulator
        .describe_once("DescribeSolution", "solutionArn", "solution", &deployed, case)
        .await;
    assert_eq!(
        still_there["status"].as_str().unwrap_or(""),
        "ACTIVE",
        "case {case:?}: expected the refused delete to leave the solution, got {still_there}"
    );

    // The solution nothing deploys goes, and takes its versions with it.
    emulator
        .control_ok("DeleteSolution", &json!({"solutionArn": doomed}), case)
        .await;
    for (lookup, member, arn, expected) in [
        (
            "DescribeSolution",
            "solutionArn",
            doomed.clone(),
            absent_solution_message(&doomed),
        ),
        (
            "ListSolutionVersions",
            "solutionArn",
            doomed.clone(),
            absent_solution_message(&doomed),
        ),
        (
            "DescribeSolutionVersion",
            "solutionVersionArn",
            doomed_version.clone(),
            absent_solution_version_message(&doomed_version),
        ),
    ] {
        let (status, body) = emulator.control(lookup, &json!({ member: arn })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {lookup} to refuse the deleted resource, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected the missing-resource class from {lookup}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?} from {lookup}, got {body}"
        );
    }
    // The delete reached what it named and nothing beside it.
    emulator
        .describe_once(
            "DescribeSolutionVersion",
            "solutionVersionArn",
            "solutionVersion",
            &deployed_version,
            case,
        )
        .await;
    let serving = emulator
        .describe_once("DescribeCampaign", "campaignArn", "campaign", &campaign, case)
        .await;
    assert_eq!(
        serving["status"].as_str().unwrap_or(""),
        "ACTIVE",
        "case {case:?}: expected the campaign of another solution to be untouched, got {serving}"
    );

    // A stopped creation is terminal: the version reports `CREATE STOPPED`, under the name
    // its ARN carries inside its solution, and holds no model a campaign could deploy.
    emulator
        .control_ok(
            "StopSolutionVersionCreation",
            &json!({"solutionVersionArn": stopped_version}),
            case,
        )
        .await;
    let after_stop = emulator
        .describe_once(
            "DescribeSolutionVersion",
            "solutionVersionArn",
            "solutionVersion",
            &stopped_version,
            case,
        )
        .await;
    assert_eq!(
        after_stop["status"].as_str().unwrap_or(""),
        CREATE_STOPPED,
        "case {case:?}: expected the stopped version to report {CREATE_STOPPED}, got {after_stop}"
    );
    let expected_name = stopped_version
        .split_once(":solution/")
        .map(|(_, identity)| identity.to_string())
        .unwrap_or_default();
    assert_eq!(
        after_stop["name"].as_str().unwrap_or(""),
        expected_name,
        "case {case:?}: expected the version to report the name {expected_name:?}, got \
         {after_stop}"
    );
    assert_eq!(
        after_stop["solutionConfig"],
        json!({}),
        "case {case:?}: expected the configuration of a solution created without one, got \
         {after_stop}"
    );
    let (status, body) = emulator
        .control(
            "CreateCampaign",
            &json!({
                "name": "campaign-from-a-stopped-version",
                "solutionVersionArn": stopped_version,
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a campaign deploying a stopped version to be refused, got \
         {status} {body}"
    );
    // Its solution is untouched: the stop reached the version it named.
    let owner = emulator
        .describe_once(
            "DescribeSolution",
            "solutionArn",
            "solution",
            &stopped_solution,
            case,
        )
        .await;
    assert_eq!(
        owner["status"].as_str().unwrap_or(""),
        "ACTIVE",
        "case {case:?}: expected the stopped version's solution to stay ACTIVE, got {owner}"
    );

    // An accepted update is what the next read of the solution reports.
    let submitted = json!({
        "eventsConfig": {
            "eventParametersList": [
                {"eventType": "click", "eventValueThreshold": 1.0, "weight": 0.5},
            ],
        },
    });
    emulator
        .control_ok(
            "UpdateSolution",
            &json!({
                "solutionArn": deployed,
                "performAutoTraining": false,
                "solutionUpdateConfig": submitted,
            }),
            case,
        )
        .await;
    let updated = emulator
        .describe_once("DescribeSolution", "solutionArn", "solution", &deployed, case)
        .await;
    assert_eq!(
        updated["latestSolutionUpdate"]["status"].as_str().unwrap_or(""),
        "ACTIVE",
        "case {case:?}: expected the update to report ACTIVE, got {updated}"
    );
    assert_eq!(
        updated["latestSolutionUpdate"]["solutionUpdateConfig"], submitted,
        "case {case:?}: expected the update to carry the configuration it submitted, got {updated}"
    );
    assert_eq!(
        updated["latestSolutionUpdate"]["performAutoTraining"],
        json!(false),
        "case {case:?}: expected the update to carry the performAutoTraining it submitted, got \
         {updated}"
    );
    assert_eq!(
        updated["solutionConfig"]["eventsConfig"], submitted["eventsConfig"],
        "case {case:?}: expected the solution's own configuration to hold the update's \
         eventsConfig, got {updated}"
    );
    // And the campaign deploying a version of it still serves: the update reached the
    // solution and nothing below it.
    let serving = emulator
        .describe_once("DescribeCampaign", "campaignArn", "campaign", &campaign, case)
        .await;
    assert_eq!(
        serving["status"].as_str().unwrap_or(""),
        "ACTIVE",
        "case {case:?}: expected the deployed campaign to be untouched by the update, got \
         {serving}"
    );
}

#[tokio::test]
async fn list_solution_versions_refuses_an_unknown_solution_and_a_token_it_did_not_issue() {
    let emulator = Pipeline::new();
    let (created, solutions) = solution_version_fixture(&emulator).await;
    let present = solutions.first().expect("a created solution").clone();

    // The rows span the forms an ARN that addresses no solution of this account takes: a
    // name nothing was created under, the ARN of a VERSION (which is not a solution), the
    // ARN of another kind of resource entirely, and another region and account.
    let absent: Vec<(String, String)> = vec![
        (
            "a solution name nothing was created under".to_string(),
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:solution/absent-solution"),
        ),
        (
            "a version's ARN offered as a solution's".to_string(),
            created[0].arn.clone(),
        ),
        (
            "a dataset group's ARN".to_string(),
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/group-listing-trained"),
        ),
        (
            "a solution in another region and account".to_string(),
            "arn:aws:personalize:eu-west-1:210987654321:solution/elsewhere".to_string(),
        ),
    ];

    for (case, arn) in &absent {
        let (status, body) = emulator
            .control("ListSolutionVersions", &json!({"solutionArn": arn}))
            .await;
        // An `awsJson1_1` service puts one client status on every modelled client error
        // (see `client_error_status.rs`), whatever `@httpError` the shape records.
        assert_eq!(
            status, 400,
            "case {case:?}: expected a client error, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected the missing-solution class, got {body}"
        );
        assert_eq!(
            error_message(&body),
            absent_solution_message(arn),
            "case {case:?}: expected this service's wording for a missing solution, got {body}"
        );
    }

    // The modelled range for `maxResults` is 1..100, so each value just outside it is
    // refused before the handler runs.
    for max_results in [0, 101, -1] {
        let case = format!("maxResults {max_results}");
        let (status, body) = emulator
            .control("ListSolutionVersions", &json!({"maxResults": max_results}))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a maxResults outside 1..100 to be refused, got {status} \
             {body}"
        );
    }

    // A real page of this listing, and a real page of a SIBLING listing: the first is the
    // only thing `ListSolutionVersions` resumes from.
    let (status, body) = emulator
        .control("ListSolutionVersions", &json!({"maxResults": 1}))
        .await;
    assert_eq!(
        status, 200,
        "case \"a real page\": expected HTTP 200, got {status} {body}"
    );
    let own_token = body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case \"a real page\": expected a nextToken, got {body}"))
        .to_string();
    let (status, body) = emulator
        .control("ListRecipes", &json!({"maxResults": 1}))
        .await;
    assert_eq!(
        status, 200,
        "case \"a sibling listing's page\": expected HTTP 200, got {status} {body}"
    );
    let sibling_token = body["nextToken"].as_str().map(ToString::to_string);

    let mut refused: Vec<(String, String)> = vec![
        ("an arbitrary string".to_string(), "bogus".to_string()),
        ("an ARN pasted in raw".to_string(), created[0].arn.clone()),
        (
            "hex that decodes to no tagged key".to_string(),
            "6e6f742d612d746f6b656e".to_string(),
        ),
        ("the empty string".to_string(), String::new()),
    ];
    if let Some(sibling_token) = sibling_token {
        refused.push(("another listing's token".to_string(), sibling_token));
    }

    for (case, token) in &refused {
        let (status, body) = emulator
            .control("ListSolutionVersions", &json!({"nextToken": token}))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a client error, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidNextTokenException",
            "case {case:?}: expected the invalid-token class, got {body}"
        );
    }

    // The token this listing issued resumes it, after the version its page ended on —
    // unfiltered, and narrowed to one solution.
    let mut every: Vec<String> = created.iter().map(|version| version.arn.clone()).collect();
    every.sort();
    let (status, body) = emulator
        .control("ListSolutionVersions", &json!({"nextToken": own_token}))
        .await;
    assert_eq!(
        status, 200,
        "case \"its own token\": expected HTTP 200, got {status} {body}"
    );
    let resumed = listed_version_arns(body["solutionVersions"].as_array().unwrap_or_else(|| {
        panic!("case \"its own token\": expected a solutionVersions list, got {body}")
    }));
    assert_eq!(
        resumed,
        every[1..].to_vec(),
        "case \"its own token\": expected the listing to resume after the first version"
    );

    let mut of_present: Vec<String> = created
        .iter()
        .filter(|version| version.solution == present)
        .map(|version| version.arn.clone())
        .collect();
    of_present.sort();
    assert!(
        of_present.len() > 1,
        "case \"a filtered page\": expected the fixture's first solution to hold several \
         versions, got {of_present:?}"
    );
    let (status, body) = emulator
        .control(
            "ListSolutionVersions",
            &json!({"solutionArn": present, "maxResults": 1}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a filtered page\": expected HTTP 200, got {status} {body}"
    );
    let filtered_token = body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case \"a filtered page\": expected a nextToken, got {body}"))
        .to_string();
    let (status, body) = emulator
        .control(
            "ListSolutionVersions",
            &json!({"solutionArn": present, "nextToken": filtered_token}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a filtered resume\": expected HTTP 200, got {status} {body}"
    );
    let resumed = listed_version_arns(body["solutionVersions"].as_array().unwrap_or_else(|| {
        panic!("case \"a filtered resume\": expected a solutionVersions list, got {body}")
    }));
    assert_eq!(
        resumed,
        of_present[1..].to_vec(),
        "case \"a filtered resume\": expected the solution's remaining versions"
    );
}

// ---------------------------------------------------------------------------
// Deleting a campaign releases the deployment, in both planes
// ---------------------------------------------------------------------------

/// What a `campaignArn` resolving to no campaign is refused with: Amazon Personalize words
/// a missing campaign Arn-generically, naming neither the resource kind nor the operation,
/// so the ARN the request carried is the sentence's one variable part. Written out here
/// rather than read from `crate::state`: a test asserting the handler's own constant would
/// pass whatever that constant said.
fn absent_campaign_message(arn: &str) -> String {
    format!("Resource Arn {arn} does not exist.")
}

/// What the INFERENCE plane answers for a `campaignArn` its registry does not resolve to a
/// deployed campaign — one that was never created, and one whose deployment is gone.
fn undeployed_campaign_message(arn: &str) -> String {
    format!("{arn} does not exist or is not active yet.")
}

/// One row of the teardown table: the recipe the pipeline under test is provisioned with
/// and the inference route that serves the campaign it deploys.
struct TeardownCase {
    case: &'static str,
    recipe: &'static str,
    served: &'static str,
    /// Whether the pipeline needs an action-interactions dataset rather than an
    /// item-interactions one.
    actions: bool,
}

/// RULE: an accepted `DeleteCampaign` removes the deployment its `campaignArn` names from
/// BOTH planes and answers HTTP 200 with an empty body — the control plane stops resolving
/// the ARN, the inference plane stops serving it, the name the ARN is minted from is free
/// again and the solution underneath, which no campaign deploys a version of any more, can
/// be deleted. Nothing else of the pipeline is touched.
///
/// The rows vary the recipe the deployed model was trained with, so the rule is asserted
/// over each inference operation that can serve a campaign; the recorded case — a
/// personalized-ranking pipeline torn down after a `GetPersonalizedRanking` — is one row
/// among them.
#[tokio::test]
async fn deleting_a_campaign_withdraws_the_deployment_from_both_planes() {
    let cases = [
        TeardownCase {
            case: "personalized ranking",
            recipe: RANKING_RECIPE,
            served: PERSONALIZE_RANKING,
            actions: false,
        },
        TeardownCase {
            case: "user personalization",
            recipe: USER_RECIPE,
            served: RECOMMENDATIONS,
            actions: false,
        },
        TeardownCase {
            case: "personalized actions",
            recipe: ACTIONS_RECIPE,
            served: ACTION_RECOMMENDATIONS,
            actions: true,
        },
    ];

    for (index, row) in cases.iter().enumerate() {
        let emulator = Pipeline::new();
        let suffix = format!("teardown-{index}");
        let name = format!("campaign-{suffix}");
        let group = emulator.active_group(row.case, &suffix).await;
        let fixture = if row.actions {
            action_interactions_fixture(CATALOG_ACTIONS)
        } else {
            interactions_fixture(CATALOG_ITEMS)
        };
        emulator
            .import_dataset(
                row.case,
                &suffix,
                &group,
                fixture.dataset_type,
                fixture.columns,
                &fixture.csv,
            )
            .await;
        let (solution, version, _) = emulator.train(row.case, &suffix, &group, row.recipe).await;
        let campaign = emulator.deploy(row.case, &suffix, &version, false).await;
        let known: Vec<String> = if row.actions {
            (1..=CATALOG_ACTIONS).map(action_id).collect()
        } else {
            (1..=CATALOG_ITEMS).map(item_id).collect()
        };
        let request = request_for(row.served, &campaign, &known);
        let (member, id_member) = list_of(row.served);

        // The deployment serves before it is deleted, so what the delete withdraws is a
        // campaign the inference plane really was answering from.
        let served = emulator
            .inference_ok(row.served, &request, row.case)
            .await;
        assert!(
            !ids(&served, member, id_member).is_empty(),
            "case {:?}: expected the deployed campaign to serve before it is deleted, got {served}",
            row.case
        );

        // While the campaign stands, the solution underneath cannot be deleted.
        let (status, body) = emulator
            .control("DeleteSolution", &json!({"solutionArn": solution}))
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {:?}: expected a deployed solution's delete to be refused, got {status} {body}",
            row.case
        );
        assert_eq!(
            error_message(&body),
            SOLUTION_IN_USE_MESSAGE,
            "case {:?}: expected the in-use wording, got {body}",
            row.case
        );

        // The delete is accepted, and its output carries no members at all.
        let (status, body) = emulator
            .control("DeleteCampaign", &json!({"campaignArn": campaign}))
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected DeleteCampaign to answer 200, got {status} {body}",
            row.case
        );
        assert!(
            body.as_object().is_none_or(|members| members.is_empty()),
            "case {:?}: expected DeleteCampaign to answer an empty body, got {body}",
            row.case
        );

        // The control plane no longer resolves the ARN — and neither does a second delete
        // of it, which has nothing left to remove.
        for operation in ["DescribeCampaign", "DeleteCampaign"] {
            let (status, body) = emulator
                .control(operation, &json!({"campaignArn": campaign}))
                .await;
            assert_eq!(
                status, CLIENT_ERROR_STATUS,
                "case {:?}: expected {operation} to refuse the deleted campaign, got {status} \
                 {body}",
                row.case
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {:?}: expected the missing-resource class from {operation}, got {body}",
                row.case
            );
            assert_eq!(
                error_message(&body),
                absent_campaign_message(&campaign),
                "case {:?}: expected the absent-campaign wording from {operation}, got {body}",
                row.case
            );
        }

        // "A deleted campaign can no longer be specified in a GetRecommendations request":
        // the inference plane refuses the same request it was serving a moment ago, exactly
        // as it refuses a campaign that was never deployed.
        let (status, body) = emulator.inference(row.served, &request).await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {:?}: expected {} to stop serving the deleted campaign, got {status} {body}",
            row.case, row.served
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {:?}: expected the invalid-input class from {}, got {body}",
            row.case,
            row.served
        );
        assert_eq!(
            error_message(&body),
            undeployed_campaign_message(&campaign),
            "case {:?}: expected the unresolved-campaign wording from {}, got {body}",
            row.case,
            row.served
        );

        // The name is free again: "the solution that the campaign is based on is not
        // deleted and can be redeployed when needed", and the redeployment mints the same
        // ARN and serves — which only a registry the delete really withdrew the entry from
        // can accept.
        let again = emulator
            .control_ok(
                "CreateCampaign",
                &json!({"name": name, "solutionVersionArn": version}),
                row.case,
            )
            .await["campaignArn"]
            .as_str()
            .expect("a campaignArn")
            .to_string();
        assert_eq!(
            again, campaign,
            "case {:?}: expected the redeployment to mint the ARN of the freed name",
            row.case
        );
        emulator
            .await_active("DescribeCampaign", "campaignArn", "campaign", &again, row.case)
            .await;
        let reserved = emulator.inference_ok(row.served, &request, row.case).await;
        assert!(
            !ids(&reserved, member, id_member).is_empty(),
            "case {:?}: expected the redeployed campaign to serve, got {reserved}",
            row.case
        );

        // With no campaign deploying a version of it, the solution goes too — the teardown
        // the deployment used to dead-end runs to its end.
        emulator
            .control_ok("DeleteCampaign", &json!({"campaignArn": again}), row.case)
            .await;
        emulator
            .control_ok("DeleteSolution", &json!({"solutionArn": solution}), row.case)
            .await;
        let (status, body) = emulator
            .control("DescribeSolution", &json!({"solutionArn": solution}))
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {:?}: expected the deleted solution to stop resolving, got {status} {body}",
            row.case
        );
        assert_eq!(
            error_message(&body),
            absent_solution_message(&solution),
            "case {:?}: expected the absent-solution wording, got {body}",
            row.case
        );

        // The dataset group and its dataset are untouched: the delete reached the campaign
        // and the solution it was asked about, and nothing below them.
        let standing = emulator
            .describe_once(
                "DescribeDatasetGroup",
                "datasetGroupArn",
                "datasetGroup",
                &group,
                row.case,
            )
            .await;
        assert_eq!(
            standing["status"].as_str().unwrap_or(""),
            "ACTIVE",
            "case {:?}: expected the dataset group to be untouched, got {standing}",
            row.case
        );
    }
}

/// RULE: a `campaignArn` this store holds no campaign for is refused as a missing
/// resource, whatever shape the ARN has, and the refusal removes nothing.
///
/// The rows span what the rule generalises over: a campaign name nothing was created
/// under, a campaign of another region and of another partition, and ARNs whose resource
/// part names another KIND of resource of the very pipeline under test.
#[tokio::test]
async fn delete_campaign_refuses_every_arn_this_store_holds_no_campaign_for() {
    let emulator = Pipeline::new();
    let case = "an ARN naming no campaign";
    let group = emulator.active_group(case, "absent").await;
    emulator
        .import_dataset(
            case,
            "absent",
            &group,
            "Interactions",
            &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"],
            &interactions_csv(CATALOG_ITEMS),
        )
        .await;
    let (solution, version, _) = emulator.train(case, "absent", &group, RANKING_RECIPE).await;
    // One campaign the store DOES hold, so every row below is refused for the ARN it
    // carries and not for an empty store.
    let campaign = emulator.deploy(case, "absent", &version, false).await;

    let rows: Vec<(&str, String)> = vec![
        (
            "a campaign name nothing was created under",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:campaign/never-created"),
        ),
        (
            "the stored campaign's name in another region",
            campaign.replace(REGION, "eu-west-1"),
        ),
        (
            "the stored campaign's ARN in another partition",
            campaign.replace("arn:aws:", "arn:aws-us-gov:"),
        ),
        ("the solution of the same pipeline", solution.clone()),
        (
            "the solution version the campaign deploys",
            version.clone(),
        ),
        ("the dataset group of the same pipeline", group.clone()),
    ];

    for (row, arn) in &rows {
        let (status, body) = emulator
            .control("DeleteCampaign", &json!({"campaignArn": arn}))
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {row:?}: expected DeleteCampaign to refuse {arn}, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {row:?}: expected the missing-resource class, got {body}"
        );
        assert_eq!(
            error_message(&body),
            absent_campaign_message(arn),
            "case {row:?}: expected the absent-campaign wording, got {body}"
        );
    }

    // None of those refusals removed anything: the campaign the store does hold is still
    // ACTIVE, and so is the solution one of the rows named.
    let standing = emulator
        .describe_once("DescribeCampaign", "campaignArn", "campaign", &campaign, case)
        .await;
    assert_eq!(
        standing["status"].as_str().unwrap_or(""),
        "ACTIVE",
        "case {case:?}: expected the refused deletes to leave the campaign, got {standing}"
    );
    let owner = emulator
        .describe_once("DescribeSolution", "solutionArn", "solution", &solution, case)
        .await;
    assert_eq!(
        owner["status"].as_str().unwrap_or(""),
        "ACTIVE",
        "case {case:?}: expected the refused deletes to leave the solution, got {owner}"
    );
}

/// RULE boundary: a campaign whose deployment the clock has not completed is work in
/// flight, so `DeleteCampaign` refuses it through the modelled in-use channel and removes
/// nothing; once that deployment is due, the same request is accepted.
///
/// Every create of this emulator finishes its own work before it answers, so the stored due
/// instant — the one member of the record a campaign's status is derived from — is what the
/// rows vary, which is also what a campaign chained behind a solution version that is not
/// ready yet carries.
#[tokio::test]
async fn a_campaign_whose_deployment_is_not_complete_yet_is_not_deleted() {
    let emulator = Pipeline::new();
    let case = "a deployment still outstanding";
    let group = emulator.active_group(case, "pending").await;
    emulator
        .import_dataset(
            case,
            "pending",
            &group,
            "Interactions",
            &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"],
            &interactions_csv(CATALOG_ITEMS),
        )
        .await;
    let (_, version, _) = emulator.train(case, "pending", &group, RANKING_RECIPE).await;
    let campaign = emulator.deploy(case, "pending", &version, false).await;

    // The deployment is owed its terminal status well after this call, so the control
    // plane reports it as still being created.
    emulator.set_campaign_due(
        &campaign,
        SystemTime::now() + Duration::from_secs(600),
        case,
    );
    let described = emulator
        .describe_once("DescribeCampaign", "campaignArn", "campaign", &campaign, case)
        .await;
    let reported = described["status"].as_str().unwrap_or("").to_string();
    assert!(
        TRANSIENT_STATUSES.contains(&reported.as_str()),
        "case {case:?}: expected a status the create has not settled, got {described}"
    );

    let (status, body) = emulator
        .control("DeleteCampaign", &json!({"campaignArn": campaign}))
        .await;
    assert_eq!(
        status, CLIENT_ERROR_STATUS,
        "case {case:?}: expected the delete of an outstanding deployment to be refused, got \
         {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceInUseException",
        "case {case:?}: expected the in-use class, got {body}"
    );
    assert_eq!(
        error_message(&body),
        format!("Campaign {campaign} is in status {reported}; wait until it is ACTIVE."),
        "case {case:?}: expected the not-settled-yet wording, got {body}"
    );
    let survived = emulator
        .describe_once("DescribeCampaign", "campaignArn", "campaign", &campaign, case)
        .await;
    assert_eq!(
        survived["status"].as_str().unwrap_or(""),
        reported,
        "case {case:?}: expected the refused delete to leave the campaign as it was, got \
         {survived}"
    );

    // Once the deployment is due, the very same request is accepted and the campaign is
    // gone.
    emulator.set_campaign_due(&campaign, SystemTime::now(), case);
    emulator
        .await_active("DescribeCampaign", "campaignArn", "campaign", &campaign, case)
        .await;
    emulator
        .control_ok("DeleteCampaign", &json!({"campaignArn": campaign}), case)
        .await;
    let (status, body) = emulator
        .control("DescribeCampaign", &json!({"campaignArn": campaign}))
        .await;
    assert_eq!(
        status, CLIENT_ERROR_STATUS,
        "case {case:?}: expected the deleted campaign to stop resolving, got {status} {body}"
    );
    assert_eq!(
        error_message(&body),
        absent_campaign_message(&campaign),
        "case {case:?}: expected the absent-campaign wording, got {body}"
    );
}

/// The columns an interactions schema of these cases declares.
const INTERACTION_COLUMNS: &[&str] = &["USER_ID", "ITEM_ID", "TIMESTAMP", "EVENT_TYPE"];

/// RULE: an accepted `DeleteCampaign` removes EXACTLY the deployment its `campaignArn`
/// names — "removes a campaign by deleting the solution deployment", singular — so every
/// other campaign of the same solution version keeps resolving in the control plane and
/// keeps serving in the inference plane, and the solution underneath stays undeletable
/// until the LAST campaign deploying one of its versions is gone.
///
/// The rows vary which member of a set of deployments the delete names (the first, a
/// middle one, the last), which is what the rule generalises over: a handler that cleared
/// the campaign map, or withdrew more than the named registration, answers the recorded
/// single-campaign teardown correctly and fails every row here.
#[tokio::test]
async fn deleting_one_campaign_of_a_solution_leaves_every_other_deployment_standing() {
    // Three deployments of ONE solution version, named so each row can delete a different
    // member of the set.
    const DEPLOYMENTS: [&str; 3] = ["first", "middle", "last"];
    let (member, id_member) = list_of(PERSONALIZE_RANKING);
    let known: Vec<String> = (1..=CATALOG_ITEMS).map(item_id).collect();

    for (removed, name) in DEPLOYMENTS.iter().enumerate() {
        let case = format!("deleting the {name} deployment of a solution");
        let case = case.as_str();
        let suffix = format!("fanout-{removed}");
        let emulator = Pipeline::new();
        let group = emulator.active_group(case, &suffix).await;
        emulator
            .import_dataset(
                case,
                &suffix,
                &group,
                "Interactions",
                INTERACTION_COLUMNS,
                &interactions_csv(CATALOG_ITEMS),
            )
            .await;
        let (solution, version, _) = emulator.train(case, &suffix, &group, RANKING_RECIPE).await;

        let mut campaigns = Vec::new();
        for deployment in DEPLOYMENTS {
            let arn = emulator
                .control_ok(
                    "CreateCampaign",
                    &json!({
                        "name": format!("campaign-{suffix}-{deployment}"),
                        "solutionVersionArn": version,
                    }),
                    case,
                )
                .await["campaignArn"]
                .as_str()
                .expect("a campaignArn")
                .to_string();
            emulator
                .await_active("DescribeCampaign", "campaignArn", "campaign", &arn, case)
                .await;
            campaigns.push(arn);
        }

        // Every deployment serves before the delete, so what the delete withdraws is one
        // entry of a registry that really holds all three.
        for arn in &campaigns {
            let served = emulator
                .inference_ok(
                    PERSONALIZE_RANKING,
                    &request_for(PERSONALIZE_RANKING, arn, &known),
                    case,
                )
                .await;
            assert!(
                !ids(&served, member, id_member).is_empty(),
                "case {case:?}: expected {arn} to serve before the delete, got {served}"
            );
        }

        let deleted = campaigns[removed].clone();
        let standing: Vec<String> = campaigns
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != removed)
            .map(|(_, arn)| arn.clone())
            .collect();

        let (status, body) = emulator
            .control("DeleteCampaign", &json!({"campaignArn": deleted}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteCampaign to answer 200, got {status} {body}"
        );
        assert!(
            body.as_object().is_none_or(|members| members.is_empty()),
            "case {case:?}: expected DeleteCampaign to answer an empty body, got {body}"
        );

        // The named deployment is gone from both planes.
        let (status, body) = emulator
            .control("DescribeCampaign", &json!({"campaignArn": deleted}))
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected the deleted campaign to stop resolving, got {status} {body}"
        );
        assert_eq!(
            error_message(&body),
            absent_campaign_message(&deleted),
            "case {case:?}: expected the absent-campaign wording, got {body}"
        );
        let (status, body) = emulator
            .inference(
                PERSONALIZE_RANKING,
                &request_for(PERSONALIZE_RANKING, &deleted, &known),
            )
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected the inference plane to stop serving {deleted}, got {status} \
             {body}"
        );
        assert_eq!(
            error_message(&body),
            undeployed_campaign_message(&deleted),
            "case {case:?}: expected the unresolved-campaign wording, got {body}"
        );

        // Its siblings are untouched: each still reports ACTIVE and still serves the very
        // request the deleted one no longer answers.
        for arn in &standing {
            let described = emulator
                .describe_once("DescribeCampaign", "campaignArn", "campaign", arn, case)
                .await;
            assert_eq!(
                described["status"].as_str().unwrap_or(""),
                "ACTIVE",
                "case {case:?}: expected {arn} to be untouched, got {described}"
            );
            let served = emulator
                .inference_ok(
                    PERSONALIZE_RANKING,
                    &request_for(PERSONALIZE_RANKING, arn, &known),
                    case,
                )
                .await;
            assert!(
                !ids(&served, member, id_member).is_empty(),
                "case {case:?}: expected {arn} to keep serving, got {served}"
            );
        }

        // "Before deleting a solution, you must delete all campaigns based on the
        // solution": the delete of one of three leaves two, so the solution is still
        // refused, and it is accepted only once the last of them is gone.
        let (status, body) = emulator
            .control("DeleteSolution", &json!({"solutionArn": solution}))
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected the solution of two standing campaigns to be refused, got \
             {status} {body}"
        );
        assert_eq!(
            error_message(&body),
            SOLUTION_IN_USE_MESSAGE,
            "case {case:?}: expected the in-use wording, got {body}"
        );
        for arn in &standing {
            emulator
                .control_ok("DeleteCampaign", &json!({"campaignArn": arn}), case)
                .await;
        }
        emulator
            .control_ok("DeleteSolution", &json!({"solutionArn": solution}), case)
            .await;
        let (status, body) = emulator
            .control("DescribeSolution", &json!({"solutionArn": solution}))
            .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected the deleted solution to stop resolving, got {status} {body}"
        );
        assert_eq!(
            error_message(&body),
            absent_solution_message(&solution),
            "case {case:?}: expected the absent-solution wording, got {body}"
        );
    }
}
