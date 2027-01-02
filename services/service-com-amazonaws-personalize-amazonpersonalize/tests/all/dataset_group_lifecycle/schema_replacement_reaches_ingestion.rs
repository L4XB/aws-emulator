// SPDX-License-Identifier: CC0-1.0

//! A dataset's schema replacement reaches the plane that ingests into it.
//!
//! RULE: `UpdateDataset` replaces the schema of the dataset it names, and the columns a
//! metadata record is judged against are the ones the dataset's CURRENT schema declares —
//! so a column the replacement added is required of the next put, and a put that fitted
//! the old schema alone no longer fits. A replacement that would drop a field the current
//! schema declares is refused (`InvalidInputException`, HTTP 400) and changes neither
//! plane.
//!
//! This has to be driven through ONE router over ONE engine: the schema is created and
//! associated with the dataset in the CONTROL plane (`personalize`), while the put happens
//! in the DATA plane (`personalize-events`), whose API carries no dataset definition at
//! all — so only the assembled emulator can show that a replacement in the one is in force
//! in the other. The control plane's own view of the replacement (`DescribeDataset`'s
//! `schemaArn` and `latestDatasetUpdate`), and the field-superset rule over a table of
//! dataset types, additions and drops, are pinned beside this suite by the `UpdateDataset`
//! handler's own suite.
//!
//! It lives in THIS crate rather than in `core/router/tests/all/`: the ingestion plane is a
//! dependency of this control plane, so both mount here on one engine, and this crate's test
//! target links those two rather than every service crate of the workspace, whose compiled
//! code has to stay inside the link budget the x86-64 release links under.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header scoped to the signing name the Personalize family
/// shares. The signature is never checked: the router here runs with request
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIAIOSFODNN7EXAMPLE/20260101/us-east-1/personalize/aws4_request, \
     SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000";

/// How long the dataset group's create is waited for before it is called stuck. Far above
/// the control plane's own create span, so a loaded machine does not fail the suite.
const ACTIVE_DEADLINE: Duration = Duration::from_secs(30);

/// One answer: the status and the parsed JSON body (`Null` for the empty 200 every
/// ingestion operation answers with).
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code: both protocols carry it as the body's `__type`.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_owned()
    }

    /// The `message` an error body carries, or `""`.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }
}

/// The control plane and the ingestion data plane, mounted on one engine as
/// `core/router/src/lib.rs` mounts them.
fn build_router(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_personalize_amazonpersonalize::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_personalizeevents_amazonpersonalizeevents::EmulatedService::new(
            Arc::clone(engine),
        ),
    );
    router
}

/// One request through the whole router.
async fn dispatch(
    router: &MultiServiceRouter,
    path: &str,
    target: Option<&str>,
    body: &Value,
) -> Answer {
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://emulator.local{path}"))
        .header("host", "emulator.local")
        .header("authorization", AUTHORIZATION);
    builder = match target {
        Some(target) => builder
            .header("x-amz-target", format!("AmazonPersonalize.{target}"))
            .header("content-type", "application/x-amz-json-1.1"),
        None => builder.header("content-type", "application/json"),
    };
    let request = builder
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null),
    }
}

/// An awsJson1_1 control-plane call.
async fn control(router: &MultiServiceRouter, operation: &str, body: Value) -> Answer {
    dispatch(router, "/", Some(operation), &body).await
}

/// A `PutUsers` of one user record, whose `properties` travel as the modelled JSON string.
async fn put_user(
    router: &MultiServiceRouter,
    dataset_arn: &str,
    user_id: &str,
    properties: &Value,
) -> Answer {
    dispatch(
        router,
        "/users",
        None,
        &json!({
            "datasetArn": dataset_arn,
            "users": [{"userId": user_id, "properties": properties.to_string()}],
        }),
    )
    .await
}

/// Create a dataset group and poll `DescribeDatasetGroup` until it reports `ACTIVE`: "You
/// must wait until the status of the dataset group is ACTIVE before adding a dataset to
/// the group". The wait is for the CONDITION, with a generous deadline.
async fn create_active_group(router: &MultiServiceRouter, name: &str) -> String {
    let created = control(router, "CreateDatasetGroup", json!({"name": name})).await;
    assert_eq!(
        created.status, 200,
        "setup {name:?}: expected CreateDatasetGroup to answer 200, got {} with body {}",
        created.status, created.body
    );
    let arn = created.body["datasetGroupArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "setup {name:?}: expected a datasetGroupArn, got {}",
                created.body
            )
        })
        .to_owned();
    let deadline = Instant::now() + ACTIVE_DEADLINE;
    loop {
        let described = control(
            router,
            "DescribeDatasetGroup",
            json!({"datasetGroupArn": arn}),
        )
        .await;
        assert_eq!(
            described.status, 200,
            "setup {name:?}: expected DescribeDatasetGroup to answer 200, got {} with body {}",
            described.status, described.body
        );
        let status = described.body["datasetGroup"]["status"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if status == "ACTIVE" {
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "setup {name:?}: the dataset group never reported ACTIVE (last status {status:?})"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Create a Users schema named `name` declaring `fields`, and return its ARN.
async fn create_schema(router: &MultiServiceRouter, name: &str, fields: Value) -> String {
    let created = control(
        router,
        "CreateSchema",
        json!({
            "name": name,
            "schema": json!({
                "type": "record",
                "name": "Users",
                "namespace": "com.amazonaws.personalize.schema",
                "fields": fields,
                "version": "1.0",
            })
            .to_string(),
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup {name:?}: expected CreateSchema to answer 200, got {} with body {}",
        created.status, created.body
    );
    created.body["schemaArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: expected a schemaArn, got {}", created.body))
        .to_owned()
}

/// The sentence a record missing a value for a column its dataset's schema requires is
/// refused with, as the sibling `metadata_properties` suite pins it; `column` is the
/// field's name in the normal form both of its spellings fold to.
fn missing_required(column: &str) -> String {
    format!("Schema validation failed with {column}: missing required attribute")
}

#[tokio::test]
async fn a_replaced_schema_is_the_one_the_next_metadata_put_is_judged_against() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = build_router(&engine);
    let group = create_active_group(&router, "schema-replacement-dsg").await;

    // The dataset's first schema: the column a user is keyed by, and one column every
    // record must carry.
    let first = create_schema(
        &router,
        "users-replacement-v1",
        json!([
            {"name": "USER_ID", "type": "string"},
            {"name": "TIER", "type": "string"},
        ]),
    )
    .await;
    let created = control(
        &router,
        "CreateDataset",
        json!({
            "name": "ds-users-replacement",
            "schemaArn": first,
            "datasetGroupArn": group,
            "datasetType": "Users",
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: expected CreateDataset to answer 200, got {} with body {}",
        created.status, created.body
    );
    let dataset = created.body["datasetArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a datasetArn, got {}", created.body))
        .to_owned();

    // Under the first schema a record carrying TIER alone fits: LOYALTY is not a column of
    // this dataset yet, and a property its schema does not declare constrains nothing.
    let case = "a record under the dataset's first schema";
    let fitted = put_user(&router, &dataset, "u-1", &json!({"tier": "gold"})).await;
    assert_eq!(
        (fitted.status, fitted.error_code().as_str()),
        (200, ""),
        "case {case:?}: expected the record accepted, got {} with body {}",
        fitted.status,
        fitted.body
    );

    // Replace the schema with one that adds a column no record may leave unset.
    let second = create_schema(
        &router,
        "users-replacement-v2",
        json!([
            {"name": "USER_ID", "type": "string"},
            {"name": "TIER", "type": "string"},
            {"name": "LOYALTY", "type": "string"},
        ]),
    )
    .await;
    let updated = control(
        &router,
        "UpdateDataset",
        json!({"datasetArn": dataset, "schemaArn": second}),
    )
    .await;
    assert_eq!(
        (updated.status, updated.body["datasetArn"].as_str()),
        (200, Some(dataset.as_str())),
        "case \"the replacement is accepted\": expected 200 naming the dataset, got {} with \
         body {}",
        updated.status,
        updated.body
    );

    // The control plane reports the replacement as the dataset's schema, and describes the
    // update that put it there.
    let described = control(&router, "DescribeDataset", json!({"datasetArn": dataset})).await;
    assert_eq!(
        (
            described.status,
            described.body["dataset"]["schemaArn"].as_str(),
            described.body["dataset"]["latestDatasetUpdate"]["schemaArn"].as_str(),
            described.body["dataset"]["latestDatasetUpdate"]["status"].as_str(),
        ),
        (200, Some(second.as_str()), Some(second.as_str()), Some("ACTIVE")),
        "case \"the described dataset after the replacement\": got {} with body {}",
        described.status,
        described.body
    );

    // The data plane judges the NEXT put against those columns: the record that fitted the
    // first schema no longer carries every column this dataset has.
    let case = "the same record after the replacement added a column";
    let refused = put_user(&router, &dataset, "u-2", &json!({"tier": "gold"})).await;
    assert_eq!(
        (
            refused.status,
            refused.error_code().as_str(),
            refused.message()
        ),
        (400, "InvalidInputException", missing_required("loyalty")),
        "case {case:?}: expected the put refused for the added column, got {} with body {}",
        refused.status,
        refused.body
    );
    let case = "a record carrying the added column";
    let accepted = put_user(
        &router,
        &dataset,
        "u-3",
        &json!({"tier": "gold", "loyalty": "silver"}),
    )
    .await;
    assert_eq!(
        (accepted.status, accepted.error_code().as_str()),
        (200, ""),
        "case {case:?}: expected the record accepted, got {} with body {}",
        accepted.status,
        accepted.body
    );

    // Going back to the first schema would DROP the column the dataset now has, so the
    // replacement is refused — and neither plane moves: the dataset keeps the second
    // schema and the data plane goes on requiring its column.
    let case = "a replacement that would drop the dataset's added column";
    let rolled_back = control(
        &router,
        "UpdateDataset",
        json!({"datasetArn": dataset, "schemaArn": first}),
    )
    .await;
    assert_eq!(
        (
            rolled_back.status,
            rolled_back.error_code().as_str(),
            rolled_back.message()
        ),
        (
            400,
            "InvalidInputException",
            "Missing field(s) in new schema: [loyalty]. Deletion of schema fields is not \
             supported yet."
                .to_string()
        ),
        "case {case:?}: expected the drop refused, got {} with body {}",
        rolled_back.status,
        rolled_back.body
    );
    let described = control(&router, "DescribeDataset", json!({"datasetArn": dataset})).await;
    assert_eq!(
        described.body["dataset"]["schemaArn"].as_str(),
        Some(second.as_str()),
        "case {case:?}: expected the dataset to keep its schema, got {}",
        described.body
    );
    let still_refused = put_user(&router, &dataset, "u-4", &json!({"tier": "gold"})).await;
    assert_eq!(
        (
            still_refused.status,
            still_refused.error_code().as_str(),
            still_refused.message()
        ),
        (400, "InvalidInputException", missing_required("loyalty")),
        "case {case:?}: expected the data plane to keep requiring the column, got {} with \
         body {}",
        still_refused.status,
        still_refused.body
    );
}
