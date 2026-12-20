// SPDX-License-Identifier: CC0-1.0

//! The rules the blueprint lifecycle of Amazon Textract's document-intelligence control
//! plane follows, each asserted over a TABLE of inputs rather than one request:
//!
//! * a `Schema` is checked against the Textract Blueprint schema, and the refusal reports
//!   how many violations the SUBMITTED document holds under the detail for the KIND of
//!   violation: a document that does not parse as a JSON object at all, or a schema the
//!   Blueprint schema does not admit;
//! * a blueprint is not dropped out from under its versions: the version-less delete is
//!   refused while any immutable version remains, and removes the blueprint once none does;
//! * a read that names no version reports the blueprint's LIVE state, so an accepted update
//!   is what a later read answers, while a read that pins a version reports that immutable
//!   cut;
//! * `ListBlueprints` reports a blueprint once there is an immutable version of it, while a
//!   read by ARN resolves one that has never been versioned.
//!
//! The resolution every instant of this control plane is reported at is
//! `crate::reported_instant_precision`' rule, not this suite's.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use service_com_amazonaws_textract_textract::state::intelligence;
use service_com_amazonaws_textract_textract::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The emulator, with this one service mounted on a shared engine.
fn harness() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One call in this service's own wire envelope (`awsJson1_1`).
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("Textract.{operation}"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The wire error code (`__type`), without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn string_member(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A blueprint schema naming `fields`, in the form the Textract Blueprint schema takes: the
/// class of document, and one property per field to extract.
fn schema(class: &str, fields: &[&str]) -> String {
    let properties: Map<String, Value> = fields
        .iter()
        .map(|field| ((*field).to_string(), json!({ "type": "string" })))
        .collect();
    json!({ "class": class, "properties": Value::Object(properties) }).to_string()
}

/// Create a blueprint and hand back its `BlueprintArn`.
async fn create_blueprint(router: &MultiServiceRouter, name: &str, fields: &[&str]) -> String {
    let (status, body) = call(
        router,
        "CreateBlueprint",
        &json!({ "BlueprintName": name, "Schema": schema("ShippingLabel", fields) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: the blueprint must be created, got {status} with {body}"
    );
    string_member(&body, "BlueprintArn")
}

/// Cut one immutable version of `blueprint_arn` and hand back its `BlueprintVersion`.
async fn cut_version(router: &MultiServiceRouter, blueprint_arn: &str) -> String {
    let (status, body) = call(
        router,
        "CreateBlueprintVersion",
        &json!({ "BlueprintArn": blueprint_arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {blueprint_arn:?}: the version must be cut, got {status} with {body}"
    );
    string_member(&body, "BlueprintVersion")
}

/// The `BlueprintArn`s a `ListBlueprints` request reports, paged to the end.
async fn listed(router: &MultiServiceRouter, request: &Value) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut next: Option<String> = None;
    // A generous page budget: the tables below hold a handful of blueprints, so a listing
    // still handing out cursors after 32 pages is a defect rather than a slow host.
    for _ in 0..32u32 {
        let mut page_request = request.as_object().cloned().unwrap_or_default();
        if let Some(token) = &next {
            page_request.insert("NextToken".to_string(), json!(token));
        }
        let (status, body) = call(router, "ListBlueprints", &Value::Object(page_request)).await;
        assert_eq!(
            status, 200,
            "case {request}: the listing must succeed, got {status} with {body}"
        );
        for entry in body
            .get("Blueprints")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            seen.push(string_member(&entry, "BlueprintArn"));
        }
        next = body
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next.is_none() {
            break;
        }
    }
    assert!(
        next.is_none(),
        "case {request}: the listing must end, still holding {next:?}"
    );
    seen
}

/// RULE: a `Schema` is checked against the Textract Blueprint schema, and a document outside
/// it is refused with the modelled `ValidationException` whose message carries, after the
/// fixed lead sentence, how many violations THIS document holds and the detail for the kind
/// of violation each of them is.
#[tokio::test]
async fn a_schema_refusal_reports_the_count_and_the_kind_of_each_violation() {
    let router = harness();
    let live = schema("ShippingLabel", &["TrackingCode"]);
    let subject = create_blueprint(&router, "schema-rule-subject", &["TrackingCode"]).await;

    // Rows differ along the KIND of violation (a document that is no JSON object, and a
    // schema the Blueprint schema does not admit), along the JSON form a non-object takes,
    // and along HOW MANY violations the document holds.
    let not_an_object = intelligence::BLUEPRINT_SCHEMA_NOT_AN_OBJECT_DETAIL;
    let incompatible = intelligence::BLUEPRINT_SCHEMA_INCOMPATIBLE_DETAIL;
    let rows: Vec<(&str, String, usize, &str)> = vec![
        ("a JSON number", "42".to_string(), 1, not_an_object),
        (
            "a JSON string",
            "\"ShippingLabel\"".to_string(),
            1,
            not_an_object,
        ),
        ("a JSON boolean", "true".to_string(), 1, not_an_object),
        ("JSON null", "null".to_string(), 1, not_an_object),
        (
            "an object that was cut off before it closed",
            "{\"class\": \"ShippingLabel\"".to_string(),
            1,
            not_an_object,
        ),
        (
            "a JSON array of properties",
            json!([{ "type": "string" }]).to_string(),
            1,
            not_an_object,
        ),
        (
            "an object naming a class and no fields",
            json!({ "class": "ShippingLabel" }).to_string(),
            1,
            incompatible,
        ),
        (
            "an object naming neither a class nor fields",
            json!({ "title": "ShippingLabel" }).to_string(),
            2,
            incompatible,
        ),
        (
            "a class that is blank",
            json!({
                "class": "   ",
                "properties": { "TrackingCode": { "type": "string" } },
            })
            .to_string(),
            1,
            incompatible,
        ),
        (
            "three properties outside the vocabularies",
            json!({
                "class": "ShippingLabel",
                "properties": {
                    "TrackingCode": { "type": "enum" },
                    "WeightKg": { "type": "timestamp" },
                    "Carrier": { "type": "string", "inferenceType": "guessed" },
                },
            })
            .to_string(),
            3,
            incompatible,
        ),
    ];
    for (case, document, violations, detail) in &rows {
        let expected = format!(
            "The provided blueprint schema is not valid. Blueprint has invalid schema\n\
             {violations} {detail}"
        );
        // The same document on the create and on the update: ONE validator guards both, so
        // neither can store a schema the other refuses.
        for request in [
            json!({ "BlueprintName": "schema-rule-refused", "Schema": document }),
            json!({ "BlueprintArn": subject.clone(), "Schema": document }),
        ] {
            let operation = if request.get("BlueprintArn").is_some() {
                "UpdateBlueprint"
            } else {
                "CreateBlueprint"
            };
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?} on {operation}: expected HTTP 400, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?} on {operation}: expected ValidationException, got {body}"
            );
            assert_eq!(
                string_member(&body, "Message"),
                expected,
                "case {case:?} on {operation}: expected {expected:?}, got {body}"
            );
        }
    }

    // Nothing the refusals asked for was stored: the subject still carries the schema it was
    // created with, and no blueprint was minted under the name the refused creates used.
    let (status, body) = call(&router, "GetBlueprint", &json!({ "BlueprintArn": subject })).await;
    assert_eq!(status, 200, "the subject must still read back, got {body}");
    assert_eq!(
        string_member(&body, "Schema"),
        live,
        "a refused update must leave the live schema as it was, got {body}"
    );
    let (status, body) = call(
        &router,
        "CreateBlueprint",
        &json!({
            "BlueprintName": "schema-rule-refused",
            "Schema": schema("ShippingLabel", &["TrackingCode"]),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the refused name must be free to take, got {status} with {body}"
    );
}

/// RULE: a version is cut so that projects can pin to it, so the blueprint is not dropped out
/// from under its versions — the version-less delete is refused while any immutable version
/// remains, removes nothing, and succeeds once every version has been deleted.
#[tokio::test]
async fn a_blueprint_that_still_has_versions_is_not_deleted() {
    // The sentence itself, so this pins the WORDING and not merely the constant the handler
    // reads it from.
    assert_eq!(
        intelligence::BLUEPRINT_HAS_VERSIONS_MESSAGE,
        "The blueprint cannot be deleted because one or more versions still exist."
    );

    let router = harness();
    // Rows differ along how many versions stand when the version-less delete is attempted.
    for cuts in [1u32, 2, 3] {
        let case = format!("{cuts} version(s) standing");
        let blueprint =
            create_blueprint(&router, &format!("guarded-{cuts}"), &["TrackingCode"]).await;
        let mut versions: Vec<String> = Vec::new();
        for _ in 0..cuts {
            versions.push(cut_version(&router, &blueprint).await);
        }

        let (status, body) = call(
            &router,
            "DeleteBlueprint",
            &json!({ "BlueprintArn": blueprint.clone() }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the version-less delete must be refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
        assert_eq!(
            string_member(&body, "Message"),
            intelligence::BLUEPRINT_HAS_VERSIONS_MESSAGE,
            "case {case:?}: expected the sentence Amazon Textract states this with, got {body}"
        );

        // The refusal removed NOTHING: the blueprint and every version of it still read back.
        let (status, body) = call(
            &router,
            "GetBlueprint",
            &json!({ "BlueprintArn": blueprint.clone() }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the refused delete must leave the blueprint, got {status} with {body}"
        );
        for version in &versions {
            let (status, body) = call(
                &router,
                "GetBlueprint",
                &json!({ "BlueprintArn": blueprint.clone(), "BlueprintVersion": version }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: version {version:?} must still read back, got {status} with \
                 {body}"
            );
        }

        // Each version deleted by name, and then the blueprint itself.
        for version in &versions {
            let (status, body) = call(
                &router,
                "DeleteBlueprint",
                &json!({ "BlueprintArn": blueprint.clone(), "BlueprintVersion": version }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: deleting version {version:?} must succeed, got {status} with \
                 {body}"
            );
        }
        let (status, body) = call(
            &router,
            "DeleteBlueprint",
            &json!({ "BlueprintArn": blueprint.clone() }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: with no version left the delete must succeed, got {status} with \
             {body}"
        );
        let (status, body) = call(
            &router,
            "GetBlueprint",
            &json!({ "BlueprintArn": blueprint.clone() }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the deleted blueprint must name nothing, got {status} with {body}"
        );
        assert_eq!(
            string_member(&body, "Message"),
            intelligence::BLUEPRINT_NOT_FOUND_MESSAGE,
            "case {case:?}: expected the blueprint not-found sentence, got {body}"
        );
    }
}

/// RULE: a read that names no version reports the blueprint's LIVE state — the schema the
/// last accepted update left — while a read that pins a version reports that immutable cut,
/// and a version the blueprint never had names no blueprint to report.
#[tokio::test]
async fn a_read_with_no_version_reports_the_live_schema() {
    let router = harness();
    let blueprint = create_blueprint(&router, "live-state", &["TrackingCode"]).await;

    // Rows differ along the field set each update writes, and each row cuts a version BEFORE
    // the next update, so every row reads back a blueprint whose latest cut is older than its
    // live schema.
    let updates: Vec<Vec<&str>> = vec![
        vec!["TrackingCode", "WeightKg"],
        vec!["TrackingCode", "WeightKg", "Carrier"],
        vec!["Carrier"],
    ];
    let mut cut: Vec<(String, String)> = Vec::new();
    for (index, fields) in updates.iter().enumerate() {
        let case = format!("update #{index} to {fields:?}");
        // The cut snapshots the blueprint as it stands BEFORE this update.
        let snapshot_schema = {
            let (status, body) = call(
                &router,
                "GetBlueprint",
                &json!({ "BlueprintArn": blueprint.clone() }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the blueprint must read back, got {status} with {body}"
            );
            string_member(&body, "Schema")
        };
        let version = cut_version(&router, &blueprint).await;
        cut.push((version.clone(), snapshot_schema));

        let updated = schema("ShippingLabel", fields);
        let (status, body) = call(
            &router,
            "UpdateBlueprint",
            &json!({ "BlueprintArn": blueprint.clone(), "Schema": updated.clone() }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the update must be accepted, got {status} with {body}"
        );

        // Read back with no version named: the live schema, at the number of the latest cut.
        let (status, body) = call(
            &router,
            "GetBlueprint",
            &json!({ "BlueprintArn": blueprint.clone() }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read must succeed, got {status} with {body}"
        );
        assert_eq!(
            string_member(&body, "Schema"),
            updated,
            "case {case:?}: a read after an accepted update must report the updated schema, got \
             {body}"
        );
        assert_eq!(
            string_member(&body, "BlueprintVersion"),
            version,
            "case {case:?}: the read must report the latest version cut, got {body}"
        );

        // Every cut still reports the schema it was taken from.
        for (version, snapshot) in &cut {
            let (status, body) = call(
                &router,
                "GetBlueprint",
                &json!({ "BlueprintArn": blueprint.clone(), "BlueprintVersion": version }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: version {version:?} must read back, got {status} with {body}"
            );
            assert_eq!(
                &string_member(&body, "Schema"),
                snapshot,
                "case {case:?}: version {version:?} must report the schema it was cut from, got \
                 {body}"
            );
        }
    }

    // A version the blueprint never had names no blueprint to report.
    for wanted in ["0", "99", "4"] {
        let (status, body) = call(
            &router,
            "GetBlueprint",
            &json!({ "BlueprintArn": blueprint.clone(), "BlueprintVersion": wanted }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {wanted:?}: a version never cut must be refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {wanted:?}: expected ResourceNotFoundException, got {body}"
        );
        assert_eq!(
            string_member(&body, "Message"),
            intelligence::BLUEPRINT_NOT_FOUND_MESSAGE,
            "case {wanted:?}: expected the blueprint not-found sentence, got {body}"
        );
    }
}

/// RULE: `ListBlueprints` reports a blueprint once there is an immutable version of it, so a
/// never-versioned blueprint is absent from every page whatever the filters say — while a
/// read by ARN resolves it, and the published catalogue is reported as it is published.
#[tokio::test]
async fn the_listing_reports_a_blueprint_once_a_version_of_it_exists() {
    let router = harness();
    // Rows differ along whether the blueprint has been versioned, and the versioned ones
    // along how many cuts they hold.
    let unversioned = create_blueprint(&router, "never-versioned", &["TrackingCode"]).await;
    let one_cut = create_blueprint(&router, "one-cut", &["TrackingCode"]).await;
    let two_cuts = create_blueprint(&router, "two-cuts", &["TrackingCode"]).await;
    let first = cut_version(&router, &one_cut).await;
    for _ in 0..2u32 {
        cut_version(&router, &two_cuts).await;
    }

    for (case, request, expected) in [
        (
            "no filter reports the versioned blueprints alone",
            json!({}),
            vec![one_cut.clone(), two_cuts.clone()],
        ),
        (
            "the ACCOUNT owner reports the versioned blueprints alone",
            json!({ "ResourceOwner": intelligence::RESOURCE_OWNER_ACCOUNT }),
            vec![one_cut.clone(), two_cuts.clone()],
        ),
        (
            "an ARN filter naming a versioned blueprint reports it",
            json!({ "BlueprintArn": one_cut.clone() }),
            vec![one_cut.clone()],
        ),
        (
            "an ARN filter naming a never-versioned blueprint reports nothing",
            json!({ "BlueprintArn": unversioned.clone() }),
            vec![],
        ),
        (
            "a page smaller than the listing still reports the versioned blueprints",
            json!({ "MaxResults": 1 }),
            vec![one_cut.clone(), two_cuts.clone()],
        ),
    ] {
        let mut reported = listed(&router, &request).await;
        reported.sort();
        let mut wanted = expected.clone();
        wanted.sort();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected {wanted:?}, got {reported:?}"
        );
    }

    // The never-versioned blueprint is absent from the listing and present to a read.
    let (status, body) = call(
        &router,
        "GetBlueprint",
        &json!({ "BlueprintArn": unversioned.clone() }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a never-versioned blueprint must still read back, got {status} with {body}"
    );

    // And it enters the listing when a version is cut, leaving it again when that version is
    // deleted: membership follows the versions, not the moment of the create.
    cut_version(&router, &unversioned).await;
    let reported = listed(&router, &json!({})).await;
    assert!(
        reported.contains(&unversioned),
        "a blueprint that has been versioned must be listed, got {reported:?}"
    );
    let (status, body) = call(
        &router,
        "DeleteBlueprint",
        &json!({ "BlueprintArn": one_cut.clone(), "BlueprintVersion": first }),
    )
    .await;
    assert_eq!(
        status, 200,
        "deleting the only version must succeed, got {status} with {body}"
    );
    let reported = listed(&router, &json!({})).await;
    assert!(
        !reported.contains(&one_cut),
        "a blueprint whose last version was deleted must leave the listing, got {reported:?}"
    );

    // The blueprints Amazon Textract publishes are published, so the SERVICE listing reports
    // the whole catalogue.
    let published: Vec<String> = intelligence::PUBLIC_BLUEPRINTS
        .iter()
        .map(|entry| intelligence::public_blueprint_arn("us-east-1", entry.blueprint_name))
        .collect();
    let mut reported = listed(
        &router,
        &json!({ "ResourceOwner": intelligence::RESOURCE_OWNER_SERVICE }),
    )
    .await;
    reported.sort();
    let mut wanted = published.clone();
    wanted.sort();
    assert_eq!(
        reported, wanted,
        "the SERVICE listing must report the published catalogue, got {reported:?}"
    );
}
