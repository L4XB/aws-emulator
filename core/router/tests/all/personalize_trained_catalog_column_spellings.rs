// SPDX-License-Identifier: CC0-1.0

//! What a TRAINED catalog row holds when the two sources that describe one entry spell a
//! dataset field their own way: the import file's own column names, and the caller's
//! `properties` keys on a record the ingestion data plane took.
//!
//! RULE: a row of dataset columns holds exactly one value per dataset FIELD — a value
//! written under another spelling of a field the row already holds replaces that field's
//! value instead of standing beside it as a second column — so the catalog a solution
//! version is trained on carries the value the LATEST source wrote for a field, and every
//! reader of the row (a requested `metadataColumns` entry, a filter clause) answers from
//! that one value whichever spelling it names the field by.
//!
//! Two spellings of one field differ only in case and in the word separators between its
//! words, the correspondence the ingestion model publishes for a `properties` key ("The
//! keys use camel case names that match the fields in the schema for the Items dataset.
//! In the previous example, the `numberOfRatings` matches the 'NUMBER_OF_RATINGS' field
//! defined in the Items schema") — the source of every spelling written out below.
//!
//! Four crates have to agree for the rule to hold here, which is why the suite lives with
//! the cross-service tests: Amazon S3 holds the CSV the import reads, the Amazon
//! Personalize control plane trains the catalog out of the imported rows AND the ingested
//! records, the Amazon Personalize Events data plane takes those records, and Amazon
//! Personalize Runtime serves the campaign the chain ends in. All four are mounted on ONE
//! shared engine, as the assembled router mounts them.
//!
//! The assertions are a TABLE whose rows differ along what the rule generalises over: how
//! many words the field name has, whether a record overwrote the imported value at all,
//! the spelling the record wrote it under (the documented camel case, lower snake case,
//! upper camel case) and the spellings the reader names the field by. Every expected value
//! is one this suite imported or put, never one the emulator invented.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call here is signed for and addressed in.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = emulator_server::EMULATOR_ACCOUNT_ID;

/// The bucket the CSV training data is uploaded to.
const BUCKET: &str = "personalize-column-spellings";

/// A `USER_PERSONALIZATION` recipe, the recipe type `GetRecommendations` serves.
const USER_RECIPE: &str = "arn:aws:personalize:::recipe/aws-user-personalization";

/// The states a create passes through before it is terminal. Source: the control plane's
/// own documentation of a create ("CREATE PENDING > CREATE IN_PROGRESS > ACTIVE -or-
/// CREATE FAILED").
const TRANSIENT_STATUSES: &[&str] = &["CREATE PENDING", "CREATE IN_PROGRESS"];
const STATUS_ACTIVE: &str = "ACTIVE";

/// How long a stage is waited for, and how often it is looked at while waiting. Far above
/// any span this emulator owes a create, so a loaded machine has room; the wait is for the
/// CONDITION, never for a span.
const PATIENCE: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_millis(20);

/// The user every recommendation is personalized for, and the item whose row the table
/// reads.
const USER: &str = "user-1";
const SUBJECT: &str = "item-01";

/// The columns the Items schema declares and the Items CSV carries: the entry's id and
/// three metadata fields, one of a single word and two of two words. The last is declared
/// OPTIONAL (an Avro union with `null`), so a record may leave it to the imported value;
/// a column whose declared type does not admit `null` has to have a value in every record.
const ITEMS_COLUMNS: &[(&str, bool)] = &[
    ("ITEM_ID", false),
    ("GENRE", false),
    ("RUNTIME_MINUTES", false),
    ("COUNTRY_CODE", true),
];

/// The columns an Interactions schema and its CSV carry. The first three are the fields
/// Amazon Personalize requires of an interactions schema (user, item, time).
const INTERACTIONS_COLUMNS: &[(&str, bool)] = &[
    ("USER_ID", false),
    ("ITEM_ID", false),
    ("TIMESTAMP", false),
    ("EVENT_TYPE", false),
];

/// The values the Items CSV imports for [`SUBJECT`], under the schema's own spellings.
const IMPORTED_GENRE: &str = "Drama";
const IMPORTED_RUNTIME: &str = "90";
const IMPORTED_COUNTRY: &str = "US";

/// The values the ingested record puts for [`SUBJECT`], under the caller's own spellings —
/// the latest write for those two fields before the catalog is trained.
const PUT_GENRE: &str = "Comedy";
const PUT_RUNTIME: &str = "120";

/// The value put AFTER the campaign was deployed, under a third spelling: the overlay the
/// inference plane applies over the fitted row.
const OVERLAID_GENRE: &str = "Documentary";

/// One row of the table: a dataset field, the spellings a reader names it by, and the
/// value every one of those readers must answer with.
struct FieldRow {
    case: &'static str,
    /// The spellings a `metadataColumns` entry names the field by: the schema's own, the
    /// documented camel case, and (for a two-word field) lower snake and upper camel.
    readers: &'static [&'static str],
    /// The value the field holds after everything this suite wrote for it.
    expected: &'static str,
}

/// The Amazon Personalize control plane, the ingestion data plane, Amazon Personalize
/// Runtime and Amazon S3 over ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are verified by the emulator, never by a service; this suite is about
    // behaviour, so it signs with a fixed scope and verifies nothing. The header is still
    // what routes the request and names the Region, exactly as a signed client's would.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_personalize_amazonpersonalize::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_personalizeevents_amazonpersonalizeevents::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header scoped to `signing_name` in [`REGION`], which is what
/// routes the request and what a service reads the caller's Region from.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// A response body as JSON, or `Null` for an empty one.
fn parse(body: &Bytes) -> Value {
    if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body).unwrap_or(Value::Null)
    }
}

/// One request to `host`, with the content type and any target header already set.
async fn send(
    router: &MultiServiceRouter,
    host: &str,
    path: &str,
    target: Option<&str>,
    signing_name: &str,
    body: &Value,
) -> (u16, Value) {
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("authorization", authorization(signing_name));
    builder = match target {
        Some(target) => builder
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AmazonPersonalize.{target}")),
        None => builder.header("content-type", "application/json"),
    };
    let request = builder
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (response.status().as_u16(), parse(response.body()))
}

/// One `awsJson1_1` control-plane call that must succeed.
async fn control(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let host = format!("personalize.{REGION}.amazonaws.com");
    let (status, answered) = send(router, &host, "/", Some(operation), "personalize", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} {answered}"
    );
    answered
}

/// A control-plane create that must succeed, returning the ARN it reports.
async fn created(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
    arn_member: &str,
) -> String {
    let answered = control(router, case, operation, body).await;
    answered[arn_member]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {operation} to report {arn_member}, got {answered}")
        })
        .to_string()
}

/// One ingestion call (`personalize-events`) that must succeed. Its modelled output is
/// `Unit`, so what the call produced is what it persisted.
async fn ingest(router: &MultiServiceRouter, case: &str, path: &str, body: &Value) {
    let host = format!("personalize-events.{REGION}.amazonaws.com");
    let (status, answered) = send(router, &host, path, None, "personalize", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {path} to answer 200, got {status} {answered}"
    );
}

/// One inference call (`personalize-runtime`) that must succeed.
async fn runtime(router: &MultiServiceRouter, case: &str, path: &str, body: &Value) -> Value {
    let host = format!("personalize-runtime.{REGION}.amazonaws.com");
    let (status, answered) = send(router, &host, path, None, "personalize", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {path} to answer 200, got {status} {answered}"
    );
    answered
}

/// One path-style request to the emulator's Amazon S3 front door.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &[u8]) -> u16 {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("authorization", authorization("s3"))
        .body(Bytes::copy_from_slice(body))
        .expect("a well-formed request");
    router.dispatch(request).await.status().as_u16()
}

/// Create [`BUCKET`] if it is not there yet and upload one object into it.
async fn upload(router: &MultiServiceRouter, key: &str, body: &str) {
    let created = s3(router, "PUT", &format!("/{BUCKET}"), &[]).await;
    assert!(
        created == 200 || created == 409,
        "case \"upload {key}\": expected CreateBucket to answer 200 or 409, got {created}"
    );
    let put = s3(router, "PUT", &format!("/{BUCKET}/{key}"), body.as_bytes()).await;
    assert_eq!(
        put, 200,
        "case \"upload {key}\": expected PutObject to answer 200, got {put}"
    );
}

/// Poll `operation` until the resource it reports leaves the transient create statuses,
/// and assert the status it settled in is `ACTIVE`.
///
/// The loop waits for the CONDITION; the deadline is what turns a stage that is genuinely
/// stuck into a report instead of a suite that never returns.
async fn await_active(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    arn_member: &str,
    resource_member: &str,
    arn: &str,
) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let answered = control(router, case, operation, &json!({arn_member: arn})).await;
        let resource = answered[resource_member].clone();
        let reported = resource["status"].as_str().unwrap_or("").to_string();
        if !reported.is_empty() && !TRANSIENT_STATUSES.contains(&reported.as_str()) {
            assert_eq!(
                reported, STATUS_ACTIVE,
                "case {case:?}: expected {operation} to report {STATUS_ACTIVE}, got {resource}"
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {operation} to report a terminal status, it never left \
             {reported:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// An Avro record schema for `dataset_type` declaring `columns`, in the Avro JSON format
/// `CreateSchema` documents. A column marked optional is declared as the union with
/// `null`, which is how an Avro document states a field a record may leave out.
fn avro_schema(dataset_type: &str, columns: &[(&str, bool)]) -> String {
    let fields: Vec<Value> = columns
        .iter()
        .map(|(column, optional)| {
            if *optional {
                json!({"name": column, "type": ["null", "string"]})
            } else {
                json!({"name": column, "type": "string"})
            }
        })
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

/// Create a schema and a dataset of `dataset_type` in `group`, and return the dataset ARN.
async fn dataset(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    dataset_type: &str,
    columns: &[(&str, bool)],
) -> String {
    let schema = created(
        router,
        case,
        "CreateSchema",
        &json!({
            "name": format!("spellings-{}", dataset_type.to_lowercase()),
            "schema": avro_schema(dataset_type, columns),
        }),
        "schemaArn",
    )
    .await;
    created(
        router,
        case,
        "CreateDataset",
        &json!({
            "name": format!("spellings-{}", dataset_type.to_lowercase()),
            "datasetGroupArn": group,
            "datasetType": dataset_type,
            "schemaArn": schema,
        }),
        "datasetArn",
    )
    .await
}

/// Import `csv` into `dataset_arn` and wait for the job to finish.
async fn import(
    router: &MultiServiceRouter,
    case: &str,
    job_name: &str,
    dataset_arn: &str,
    key: &str,
    csv: &str,
) {
    upload(router, key, csv).await;
    let job = created(
        router,
        case,
        "CreateDatasetImportJob",
        &json!({
            "jobName": job_name,
            "datasetArn": dataset_arn,
            "dataSource": {"dataLocation": format!("s3://{BUCKET}/{key}")},
            "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/PersonalizeImport"),
        }),
        "datasetImportJobArn",
    )
    .await;
    await_active(
        router,
        case,
        "DescribeDatasetImportJob",
        "datasetImportJobArn",
        "datasetImportJob",
        &job,
    )
    .await;
}

/// The interactions CSV: every item of the catalog interacted with by one of three users,
/// so the group holds the interactions a solution version is fitted to.
fn interactions_csv(items: &[&str]) -> String {
    let header: Vec<&str> = INTERACTIONS_COLUMNS
        .iter()
        .map(|(column, _)| *column)
        .collect();
    let mut csv = format!("{}\n", header.join(","));
    for (index, item) in items.iter().enumerate() {
        for occurrence in 0..=index {
            csv.push_str(&format!(
                "user-{},{item},{},watch\n",
                occurrence % 3 + 1,
                1_700_000_000 + occurrence
            ));
        }
    }
    csv
}

/// The Items CSV, whose header row names the schema's own spellings of the columns.
fn items_csv(items: &[&str]) -> String {
    let header: Vec<&str> = ITEMS_COLUMNS.iter().map(|(column, _)| *column).collect();
    let mut csv = format!("{}\n", header.join(","));
    for (index, item) in items.iter().enumerate() {
        csv.push_str(&format!(
            "{item},{IMPORTED_GENRE},{},{IMPORTED_COUNTRY}\n",
            IMPORTED_RUNTIME.parse::<i64>().expect("a number") + index as i64,
        ));
    }
    csv
}

/// The `metadata` map a `GetRecommendations` response reports for [`SUBJECT`] when the
/// request asks for the one column `column`, with the assertion that ONE column was
/// answered: a row holds one column per dataset field.
async fn reported_value(
    router: &MultiServiceRouter,
    case: &str,
    campaign: &str,
    column: &str,
) -> String {
    let answered = runtime(
        router,
        case,
        "/recommendations",
        &json!({
            "campaignArn": campaign,
            "userId": USER,
            "numResults": 10,
            "metadataColumns": {"ITEMS": [column]},
        }),
    )
    .await;
    let entry = answered["itemList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an itemList, got {answered}"))
        .iter()
        .find(|entry| entry["itemId"].as_str() == Some(SUBJECT))
        .unwrap_or_else(|| panic!("case {case:?}: no entry for {SUBJECT} in {answered}"))
        .clone();
    let metadata = entry["metadata"].clone();
    let reported = metadata
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a metadata map, got {entry}"));
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: the column {column:?} must be answered with one value, got {metadata}"
    );
    reported[column]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the column {column:?} in {metadata}"))
        .to_string()
}

#[tokio::test]
async fn a_trained_row_holds_one_value_per_field_however_its_sources_spelled_it() {
    let router = emulator();
    let case = "an imported Items row a record overwrote";
    let items = ["item-01", "item-02", "item-03"];

    // Steps 1 to 4 of the provisioning chain: the group, its two datasets, and the bulk
    // imports that put the training records on them.
    let group = created(
        &router,
        case,
        "CreateDatasetGroup",
        &json!({"name": "column-spellings"}),
        "datasetGroupArn",
    )
    .await;
    await_active(
        &router,
        case,
        "DescribeDatasetGroup",
        "datasetGroupArn",
        "datasetGroup",
        &group,
    )
    .await;
    let interactions = dataset(
        &router,
        case,
        &group,
        "Interactions",
        INTERACTIONS_COLUMNS,
    )
    .await;
    let items_dataset = dataset(&router, case, &group, "Items", ITEMS_COLUMNS).await;
    import(
        &router,
        case,
        "spellings-interactions",
        &interactions,
        "interactions.csv",
        &interactions_csv(&items),
    )
    .await;
    import(
        &router,
        case,
        "spellings-items",
        &items_dataset,
        "items.csv",
        &items_csv(&items),
    )
    .await;

    // The ingestion data plane puts the LATEST values for two of the imported fields,
    // under the caller's own spellings: the documented camel case for the two-word field,
    // lower case for the one-word field. Neither key is the one the import file used.
    ingest(
        &router,
        case,
        "/items",
        &json!({
            "datasetArn": items_dataset,
            "items": [{
                "itemId": SUBJECT,
                "properties": json!({
                    "genre": PUT_GENRE,
                    "runtimeMinutes": PUT_RUNTIME,
                })
                .to_string(),
            }],
        }),
    )
    .await;

    // Steps 5 to 7: the solution, the version trained on everything the group holds, and
    // the campaign that deploys it with metadata in recommendations enabled.
    let solution = created(
        &router,
        case,
        "CreateSolution",
        &json!({
            "name": "column-spellings",
            "datasetGroupArn": group,
            "recipeArn": USER_RECIPE,
        }),
        "solutionArn",
    )
    .await;
    let version = created(
        &router,
        case,
        "CreateSolutionVersion",
        &json!({"solutionArn": solution}),
        "solutionVersionArn",
    )
    .await;
    await_active(
        &router,
        case,
        "DescribeSolutionVersion",
        "solutionVersionArn",
        "solutionVersion",
        &version,
    )
    .await;
    let campaign = created(
        &router,
        case,
        "CreateCampaign",
        &json!({
            "name": "column-spellings",
            "solutionVersionArn": version,
            "campaignConfig": {"enableMetadataWithRecommendations": true},
        }),
        "campaignArn",
    )
    .await;
    await_active(
        &router,
        case,
        "DescribeCampaign",
        "campaignArn",
        "campaign",
        &campaign,
    )
    .await;

    // The trained row: one value per field, the latest source's, read back under every
    // spelling of each field's name.
    let rows: &[FieldRow] = &[
        FieldRow {
            case: "a one-word field a record overwrote",
            readers: &["GENRE", "genre", "Genre"],
            expected: PUT_GENRE,
        },
        FieldRow {
            case: "a two-word field a record overwrote",
            readers: &[
                "RUNTIME_MINUTES",
                "runtimeMinutes",
                "runtime_minutes",
                "RuntimeMinutes",
            ],
            expected: PUT_RUNTIME,
        },
        FieldRow {
            case: "a two-word field only the import wrote",
            readers: &[
                "COUNTRY_CODE",
                "countryCode",
                "country_code",
                "CountryCode",
            ],
            expected: IMPORTED_COUNTRY,
        },
    ];
    for row in rows {
        for reader in row.readers {
            let reported = reported_value(&router, row.case, &campaign, reader).await;
            assert_eq!(
                reported, row.expected,
                "case {:?}: the column {reader:?} expected {:?}, got {reported:?}",
                row.case, row.expected
            );
        }
    }

    // A put AFTER the catalog was fitted is the inference plane's overlay over the fitted
    // row, and it replaces the field's value under a THIRD spelling of its name — so every
    // reader answers the latest put, not the value it replaced.
    let overlay = "a field overlaid by a put after the catalog was fitted";
    ingest(
        &router,
        overlay,
        "/items",
        &json!({
            "datasetArn": items_dataset,
            "items": [{
                "itemId": SUBJECT,
                // The record carries every column its schema requires of one; the field
                // under test is the one written under a THIRD spelling of its name.
                "properties": json!({
                    "Genre": OVERLAID_GENRE,
                    "runtimeMinutes": PUT_RUNTIME,
                })
                .to_string(),
            }],
        }),
    )
    .await;
    for reader in ["GENRE", "genre", "Genre"] {
        let reported = reported_value(&router, overlay, &campaign, reader).await;
        assert_eq!(
            reported, OVERLAID_GENRE,
            "case {overlay:?}: the column {reader:?} expected {OVERLAID_GENRE:?}, got \
             {reported:?}"
        );
    }
    // The fields the overlay did not change still answer the value they held, so the
    // overlay replaced one column rather than reshaping the row.
    for (reader, expected) in [
        ("RUNTIME_MINUTES", PUT_RUNTIME),
        ("runtimeMinutes", PUT_RUNTIME),
        ("COUNTRY_CODE", IMPORTED_COUNTRY),
        ("countryCode", IMPORTED_COUNTRY),
    ] {
        let reported = reported_value(&router, overlay, &campaign, reader).await;
        assert_eq!(
            reported, expected,
            "case {overlay:?}: the column {reader:?} expected {expected:?}, got {reported:?}"
        );
    }
}
