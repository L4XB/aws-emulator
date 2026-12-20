// SPDX-License-Identifier: CC0-1.0

//! Rules of Amazon Textract's document-intelligence control plane, each asserted over a
//! TABLE of inputs rather than one request:
//!
//! * a refusal for a resource that is not there names the KIND of resource the request
//!   addressed — "The requested `<kind>` was not found." — whichever operation addressed it,
//!   and a create refused because the name it asks for is taken says that a resource of that
//!   kind with THE SAME name already exists;
//! * a read pinned to a blueprint version that was never cut is refused for the blueprint it
//!   addressed, while the delete of that version is refused for the version itself;
//! * a `Schema` is checked against the Textract Blueprint schema rather than merely parsed:
//!   a document outside that schema is refused with the modelled `ValidationException`,
//!   reporting how many ways the SUBMITTED document breaks it and which kind of failure was
//!   found — no JSON object at all, or an object incompatible with the Blueprint schema;
//! * the blueprints Amazon Textract publishes are a real catalogue: `ListBlueprints` reports
//!   them under `ResourceOwner` `SERVICE`, never mixed with the account's own, and every one
//!   of them reads back through `GetBlueprint` carrying a schema that is itself valid.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_textract_textract::state::intelligence;
use service_com_amazonaws_textract_textract::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is served in: textract serves a request carrying no
/// credential scope in its default Region.
const REGION: &str = "us-east-1";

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

fn message_of(body: &Value) -> String {
    body.get("Message")
        .and_then(Value::as_str)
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
/// class of document, and a property per field to extract.
fn schema(class: &str, fields: &[&str]) -> String {
    let properties: serde_json::Map<String, Value> = fields
        .iter()
        .map(|field| {
            (
                (*field).to_string(),
                json!({ "type": "string", "inferenceType": "explicit" }),
            )
        })
        .collect();
    json!({ "class": class, "properties": Value::Object(properties) }).to_string()
}

/// Assert `status` and `body` are the refusal `code` carrying `message`.
fn assert_refusal(case: &str, status: u16, body: &Value, code: &str, message: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        code,
        "case {case:?}: expected {code}, got {body}"
    );
    assert_eq!(
        message_of(body),
        message,
        "case {case:?}: expected the sentence Amazon Textract states this with, got {body}"
    );
}

/// RULE: a refusal for a resource that is not there states that the REQUESTED resource of
/// the kind the request addressed was not found — one sentence per kind, whichever operation
/// looked it up and whether the resource was never created or already deleted.
#[tokio::test]
async fn a_not_found_refusal_names_the_kind_of_resource_that_was_addressed() {
    // The sentences themselves, so this pins the WORDING and not merely the constants the
    // handlers read it from.
    assert_eq!(
        intelligence::PROJECT_NOT_FOUND_MESSAGE,
        "The requested project was not found."
    );
    assert_eq!(
        intelligence::BLUEPRINT_NOT_FOUND_MESSAGE,
        "The requested blueprint was not found."
    );
    assert_eq!(
        intelligence::BLUEPRINT_VERSION_NOT_FOUND_MESSAGE,
        "The requested blueprint version was not found."
    );

    let router = harness();
    let account = engine::emulator_account_id();
    // One project and one blueprint that really exist, so a refusal below is about the
    // resource addressed and not about an empty store.
    let (status, body) = call(
        &router,
        "CreateProject",
        &json!({
            "ProjectName": "lookups-live",
            "ExtractionConfiguration": {
                "BoundingBox": { "State": "ENABLED" },
                "Granularity": { "Types": ["LINE"] },
                "OutputFormat": {
                    "AdditionalFileFormat": { "State": "DISABLED" },
                    "TextFormat": { "Types": ["PLAIN_TEXT"] },
                },
            },
        }),
    )
    .await;
    assert_eq!(status, 200, "the live project must be created, got {body}");
    let (status, body) = call(
        &router,
        "CreateBlueprint",
        &json!({
            "BlueprintName": "lookups-live",
            "Schema": schema("Invoice", &["TOTAL"]),
        }),
    )
    .await;
    assert_eq!(status, 200, "the live blueprint must be created, got {body}");
    let live_blueprint = string_member(&body, "BlueprintArn");

    // A project and a blueprint that were created and then deleted, so the table covers an
    // ARN that once resolved as well as one that never did.
    let (status, body) = call(
        &router,
        "CreateBlueprint",
        &json!({
            "BlueprintName": "lookups-deleted",
            "Schema": schema("Receipt", &["TOTAL"]),
        }),
    )
    .await;
    assert_eq!(status, 200, "the doomed blueprint must be created, got {body}");
    let deleted_blueprint = string_member(&body, "BlueprintArn");
    let (status, body) = call(
        &router,
        "DeleteBlueprint",
        &json!({ "BlueprintArn": deleted_blueprint.clone() }),
    )
    .await;
    assert_eq!(status, 200, "the doomed blueprint must be deleted, got {body}");

    let absent_project = format!(
        "arn:aws:textract:{REGION}:{account}:project/{}",
        "a".repeat(12)
    );
    let absent_blueprint = format!(
        "arn:aws:textract:{REGION}:{account}:blueprint/{}",
        "b".repeat(12)
    );
    // Rows differ along the KIND of resource addressed, the operation that addressed it, and
    // whether the ARN never resolved or resolved until a delete.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "GetProject of a project that was never created",
            "GetProject",
            json!({ "ProjectArn": absent_project.clone() }),
            intelligence::PROJECT_NOT_FOUND_MESSAGE,
        ),
        (
            "DeleteProject of a project that was never created",
            "DeleteProject",
            json!({ "ProjectArn": absent_project.clone() }),
            intelligence::PROJECT_NOT_FOUND_MESSAGE,
        ),
        (
            "UpdateProject of a project that was never created",
            "UpdateProject",
            json!({ "ProjectArn": absent_project.clone(), "ProjectDescription": "x" }),
            intelligence::PROJECT_NOT_FOUND_MESSAGE,
        ),
        (
            "ListBlueprints filtered by a project that was never created",
            "ListBlueprints",
            json!({ "ProjectFilter": { "ProjectArn": absent_project.clone() } }),
            intelligence::PROJECT_NOT_FOUND_MESSAGE,
        ),
        (
            "GetBlueprint of a blueprint that was never created",
            "GetBlueprint",
            json!({ "BlueprintArn": absent_blueprint.clone() }),
            intelligence::BLUEPRINT_NOT_FOUND_MESSAGE,
        ),
        (
            "GetBlueprint of a blueprint that was deleted",
            "GetBlueprint",
            json!({ "BlueprintArn": deleted_blueprint.clone() }),
            intelligence::BLUEPRINT_NOT_FOUND_MESSAGE,
        ),
        (
            "DeleteBlueprint of a blueprint that was deleted",
            "DeleteBlueprint",
            json!({ "BlueprintArn": deleted_blueprint.clone() }),
            intelligence::BLUEPRINT_NOT_FOUND_MESSAGE,
        ),
        (
            "UpdateBlueprint of a blueprint that was deleted",
            "UpdateBlueprint",
            json!({
                "BlueprintArn": deleted_blueprint.clone(),
                "Schema": schema("Receipt", &["TOTAL"]),
            }),
            intelligence::BLUEPRINT_NOT_FOUND_MESSAGE,
        ),
        (
            "ListProjects filtered by a blueprint that was never created",
            "ListProjects",
            json!({ "BlueprintFilter": { "BlueprintArn": absent_blueprint.clone() } }),
            intelligence::BLUEPRINT_NOT_FOUND_MESSAGE,
        ),
        (
            // A read that pins a version addresses the blueprint AT that version, so a
            // version it never had names no blueprint to report.
            "GetBlueprint of a version the blueprint never had",
            "GetBlueprint",
            json!({ "BlueprintArn": live_blueprint.clone(), "BlueprintVersion": "7" }),
            intelligence::BLUEPRINT_NOT_FOUND_MESSAGE,
        ),
        (
            // A delete addresses the version itself, so that is the resource it reports.
            "DeleteBlueprint of a version the blueprint never had",
            "DeleteBlueprint",
            json!({ "BlueprintArn": live_blueprint.clone(), "BlueprintVersion": "7" }),
            intelligence::BLUEPRINT_VERSION_NOT_FOUND_MESSAGE,
        ),
    ];
    for (case, operation, request, expected) in &rows {
        let (status, body) = call(&router, operation, request).await;
        assert_refusal(case, status, &body, "ResourceNotFoundException", expected);
    }
}

/// RULE: a read that PINS a blueprint version the blueprint never had has no blueprint state
/// to report, and Amazon Textract refuses it as the requested BLUEPRINT not being found — the
/// read addresses one blueprint, of which the pin selects a cut — while the delete, which
/// removes the named version itself, is refused as the requested blueprint VERSION not being
/// found.
#[tokio::test]
async fn a_version_pin_that_resolves_to_nothing_is_refused_for_the_resource_addressed() {
    let router = harness();
    let (status, body) = call(
        &router,
        "CreateBlueprint",
        &json!({
            "BlueprintName": "version-pins",
            "Schema": schema("Invoice", &["TOTAL"]),
        }),
    )
    .await;
    assert_eq!(status, 200, "the blueprint must be created, got {body}");
    let blueprint = string_member(&body, "BlueprintArn");

    // One version IS cut, so the refusals below are about the version asked for and not
    // about a blueprint that has none: version numbers start at 1.
    let (status, body) = call(
        &router,
        "CreateBlueprintVersion",
        &json!({ "BlueprintArn": blueprint.clone() }),
    )
    .await;
    assert_eq!(status, 200, "a version must be cut, got {body}");
    let cut = string_member(&body, "BlueprintVersion");

    // Rows span the version numbers `BlueprintVersion`'s modelled `^[0-9]*$` admits — below
    // the first cut, the number that was cut, just past it, far past it, and a long number —
    // over a blueprint that has a version and one that has none at all.
    let (status, body) = call(
        &router,
        "CreateBlueprint",
        &json!({
            "BlueprintName": "never-versioned",
            "Schema": schema("Receipt", &["TOTAL"]),
        }),
    )
    .await;
    assert_eq!(status, 200, "the second blueprint must be created, got {body}");
    let never_versioned = string_member(&body, "BlueprintArn");

    for (subject_name, subject) in [
        ("a blueprint with one version cut", &blueprint),
        ("a blueprint that was never versioned", &never_versioned),
    ] {
        for version in ["0", "1", "2", "7", "99", "1000000"] {
            // The number that WAS cut resolves on the blueprint that has it, so that one pair
            // is the positive control below rather than a refusal; every other pair, and the
            // same number on the blueprint that was never versioned, resolves to nothing.
            if subject == &never_versioned || version != cut {
                let case = format!("{subject_name}, version {version}");
                let (status, body) = call(
                    &router,
                    "GetBlueprint",
                    &json!({ "BlueprintArn": subject, "BlueprintVersion": version }),
                )
                .await;
                assert_refusal(
                    &format!("GetBlueprint of {case}"),
                    status,
                    &body,
                    "ResourceNotFoundException",
                    intelligence::BLUEPRINT_NOT_FOUND_MESSAGE,
                );
                // The delete of that same version names the version instead.
                let (status, body) = call(
                    &router,
                    "DeleteBlueprint",
                    &json!({ "BlueprintArn": subject, "BlueprintVersion": version }),
                )
                .await;
                assert_refusal(
                    &format!("DeleteBlueprint of {case}"),
                    status,
                    &body,
                    "ResourceNotFoundException",
                    intelligence::BLUEPRINT_VERSION_NOT_FOUND_MESSAGE,
                );
            }
        }
    }

    // The positive control: the version that WAS cut reads back through the same pin, so
    // the refusals above are about the version asked for and not about pinning one.
    let (status, body) = call(
        &router,
        "GetBlueprint",
        &json!({ "BlueprintArn": blueprint.clone(), "BlueprintVersion": cut.clone() }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {cut:?}: the version that was cut must read back, got {status} with {body}"
    );
    assert_eq!(
        string_member(&body, "BlueprintVersion"),
        cut,
        "case {cut:?}: the read must report the version it was pinned to, got {body}"
    );
}

/// RULE: a create whose name is already another resource's of the same kind is refused with
/// the modelled `ConflictException` stating that a resource of that kind with the same name
/// already exists — whatever `ClientRequestToken` the second call carries, since the token
/// only replays a call that was already made.
#[tokio::test]
async fn a_name_already_taken_is_refused_as_the_same_name_already_existing() {
    // The sentences themselves, as above.
    assert_eq!(
        intelligence::PROJECT_NAME_IN_USE_MESSAGE,
        "A project with the same name already exists."
    );
    assert_eq!(
        intelligence::BLUEPRINT_NAME_IN_USE_MESSAGE,
        "A blueprint with the same name already exists."
    );

    let router = harness();
    let extraction = json!({
        "BoundingBox": { "State": "ENABLED" },
        "Granularity": { "Types": ["LINE"] },
        "OutputFormat": {
            "AdditionalFileFormat": { "State": "DISABLED" },
            "TextFormat": { "Types": ["PLAIN_TEXT"] },
        },
    });
    // Rows differ along the KIND of resource whose name is taken and along the token the
    // second create carries: none at all, and one no call has spent.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a project name taken, retried with no token",
            "CreateProject",
            json!({ "ProjectName": "taken-project", "ExtractionConfiguration": extraction }),
            intelligence::PROJECT_NAME_IN_USE_MESSAGE,
        ),
        (
            "a blueprint name taken, retried with no token",
            "CreateBlueprint",
            json!({ "BlueprintName": "taken-blueprint", "Schema": schema("Invoice", &["TOTAL"]) }),
            intelligence::BLUEPRINT_NAME_IN_USE_MESSAGE,
        ),
    ];
    for (case, operation, request, expected) in &rows {
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first create must succeed, got {status} with {body}"
        );
        // The same request again, and again under a token this store has never seen: the
        // name is taken either way.
        for token in [None, Some("a-token-no-call-has-spent")] {
            let mut retry = request.as_object().cloned().unwrap_or_default();
            if let Some(token) = token {
                retry.insert("ClientRequestToken".to_string(), json!(token));
            }
            let (status, body) = call(&router, operation, &Value::Object(retry)).await;
            assert_refusal(
                &format!("{case} (token {token:?})"),
                status,
                &body,
                "ConflictException",
                expected,
            );
        }
    }
}

/// RULE: a `Schema` is checked against the Textract Blueprint schema — the class of document
/// and the fields to extract, each field declaring a value type and, where it states one, an
/// `inferenceType` from the schema's own vocabulary — and a document outside it is refused
/// with the modelled `ValidationException` reporting how many ways THIS document breaks it,
/// under the detail for the kind of violation: a document that does not parse as a JSON
/// object at all, or a schema the Blueprint schema does not admit.
#[tokio::test]
async fn a_blueprint_schema_is_checked_against_the_blueprint_schema() {
    let router = harness();
    let (status, body) = call(
        &router,
        "CreateBlueprint",
        &json!({
            "BlueprintName": "schema-subject",
            "Schema": schema("Invoice", &["TOTAL"]),
        }),
    )
    .await;
    assert_eq!(status, 200, "the subject blueprint must be created, got {body}");
    let subject = string_member(&body, "BlueprintArn");

    // Rows differ along WHAT the document gets wrong and along HOW MANY ways it does: a
    // value outside each vocabulary, a structure that names no class or no fields, a
    // document that is no object at all, and one breaking the schema twice over. The last
    // column is the detail line the violation is reported under, which is the kind of
    // violation it is.
    let not_an_object = intelligence::BLUEPRINT_SCHEMA_NOT_AN_OBJECT_DETAIL;
    let incompatible = intelligence::BLUEPRINT_SCHEMA_INCOMPATIBLE_DETAIL;
    let bad: Vec<(&str, String, usize, &str)> = vec![
        (
            "a property whose inferenceType is outside the vocabulary",
            json!({
                "class": "GymPass",
                "properties": {
                    "MemberSince": { "type": "string", "inferenceType": "estimated" },
                },
            })
            .to_string(),
            1,
            incompatible,
        ),
        (
            "a property whose type is outside the vocabulary",
            json!({
                "class": "GymPass",
                "properties": { "MemberSince": { "type": "timestamp" } },
            })
            .to_string(),
            1,
            incompatible,
        ),
        (
            "a property that is not an object",
            json!({ "class": "GymPass", "properties": { "MemberSince": "string" } }).to_string(),
            1,
            incompatible,
        ),
        (
            "a schema naming no class",
            json!({ "properties": { "TOTAL": { "type": "string" } } }).to_string(),
            1,
            incompatible,
        ),
        (
            "a schema naming no fields to extract",
            json!({ "class": "GymPass", "properties": {} }).to_string(),
            1,
            incompatible,
        ),
        (
            "a schema that is a JSON array",
            "[1,2,3]".to_string(),
            1,
            not_an_object,
        ),
        (
            "a schema that is not JSON at all",
            "not json at all".to_string(),
            1,
            not_an_object,
        ),
        (
            "two properties each outside the vocabulary",
            json!({
                "class": "GymPass",
                "properties": {
                    "MemberSince": { "type": "string", "inferenceType": "estimated" },
                    "Tier": { "type": "enum" },
                },
            })
            .to_string(),
            2,
            incompatible,
        ),
        (
            "one property wrong twice over",
            json!({
                "class": "GymPass",
                "properties": { "MemberSince": { "type": "enum", "inferenceType": "guessed" } },
            })
            .to_string(),
            2,
            incompatible,
        ),
    ];
    for (case, document, violations, detail) in &bad {
        let counted = intelligence::blueprint_schema_violations(document);
        assert_eq!(
            counted.len(),
            *violations,
            "case {case:?}: expected {violations} violations, counted {counted:?}"
        );
        assert!(
            counted.iter().all(|reported| reported == detail),
            "case {case:?}: expected every violation reported as {detail:?}, counted {counted:?}"
        );
        let expected = intelligence::invalid_blueprint_schema(&counted)
            .message
            .unwrap_or_default();
        // The whole sentence, so the fixed text, the request-derived count and the detail of
        // the violation are all pinned rather than only the builder that assembles them.
        assert_eq!(
            expected,
            format!(
                "The provided blueprint schema is not valid. Blueprint has invalid schema\n\
                 {violations} {detail}"
            ),
            "case {case:?}: the refusal must be worded as Amazon Textract words it"
        );
        let (status, body) = call(
            &router,
            "CreateBlueprint",
            &json!({ "BlueprintName": "schema-refused", "Schema": document }),
        )
        .await;
        assert_refusal(case, status, &body, "ValidationException", &expected);
        // The same validator guards the update, so a document the create refuses cannot be
        // written over a live blueprint either.
        let (status, body) = call(
            &router,
            "UpdateBlueprint",
            &json!({ "BlueprintArn": subject.clone(), "Schema": document }),
        )
        .await;
        assert_refusal(
            &format!("{case} on UpdateBlueprint"),
            status,
            &body,
            "ValidationException",
            &expected,
        );
    }
    // And the refused documents really were refused: the subject still carries the schema it
    // was created with, and no blueprint was stored under the name the refusals asked for.
    let (status, body) = call(
        &router,
        "GetBlueprint",
        &json!({ "BlueprintArn": subject.clone() }),
    )
    .await;
    assert_eq!(status, 200, "the subject must still be there, got {body}");
    assert_eq!(
        string_member(&body, "Schema"),
        schema("Invoice", &["TOTAL"]),
        "a refused update must leave the live schema as it was, got {body}"
    );

    // Each shape the schema DOES admit is accepted, so the rule refuses the documents outside
    // the vocabulary rather than everything.
    let good: Vec<(&str, String)> = vec![
        (
            "every value type the schema admits, with no inferenceType stated",
            json!({
                "class": "Shipment",
                "properties": {
                    "Code": { "type": "string" },
                    "Weight": { "type": "number" },
                    "Count": { "type": "integer" },
                    "Fragile": { "type": "boolean" },
                    "Stops": { "type": "array" },
                    "Origin": { "type": "object" },
                },
            })
            .to_string(),
            ),
        (
            "both inference types the schema admits",
            json!({
                "class": "Shipment",
                "properties": {
                    "Code": { "type": "string", "inferenceType": "explicit" },
                    "Route": { "type": "string", "inferenceType": "inferred" },
                },
            })
            .to_string(),
        ),
    ];
    for (index, (case, document)) in good.iter().enumerate() {
        let counted = intelligence::blueprint_schema_violations(document);
        assert!(
            counted.is_empty(),
            "case {case:?}: expected a schema the Blueprint schema admits, counted {counted:?}"
        );
        let (status, body) = call(
            &router,
            "CreateBlueprint",
            &json!({ "BlueprintName": format!("schema-admitted-{index}"), "Schema": document }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {body}"
        );
    }
}

/// RULE: the blueprints Amazon Textract publishes are reported under `ResourceOwner`
/// `SERVICE` and never under `ACCOUNT`, and each of them is a blueprint a caller can really
/// read: `GetBlueprint` answers it with a schema that is itself a valid Blueprint schema.
#[tokio::test]
async fn the_published_blueprints_are_listed_under_service_and_read_back() {
    let router = harness();
    // One blueprint of this account's own, so the two owners can be told apart in the same
    // store.
    let (status, body) = call(
        &router,
        "CreateBlueprint",
        &json!({
            "BlueprintName": "an-account-blueprint",
            "Schema": schema("Invoice", &["TOTAL"]),
        }),
    )
    .await;
    assert_eq!(status, 200, "the account's blueprint must be created, got {body}");
    let own = string_member(&body, "BlueprintArn");
    // The listing reports a blueprint once there is an immutable version of it, so one is
    // cut here: what this test is about is which OWNER each listing reports, and both
    // listings must have something to report.
    let (status, body) = call(
        &router,
        "CreateBlueprintVersion",
        &json!({ "BlueprintArn": own.clone() }),
    )
    .await;
    assert_eq!(status, 200, "the account blueprint's version must be cut, got {body}");

    assert!(
        !intelligence::PUBLIC_BLUEPRINTS.is_empty(),
        "Amazon Textract publishes a catalogue, so it cannot be empty"
    );
    let published: BTreeSet<String> = intelligence::PUBLIC_BLUEPRINTS
        .iter()
        .map(|entry| intelligence::public_blueprint_arn(REGION, entry.blueprint_name))
        .collect();

    // The listing under each owner, paged at a size smaller than the catalogue so the pages
    // are really cut from it.
    let mut listed: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut request = json!({
            "ResourceOwner": intelligence::RESOURCE_OWNER_SERVICE,
            "MaxResults": 2,
        });
        if let Some(token) = &next_token {
            request["NextToken"] = json!(token);
        }
        let (status, body) = call(&router, "ListBlueprints", &request).await;
        assert_eq!(
            status, 200,
            "the service listing must succeed, got {status} with {body}"
        );
        listed.extend(
            body.get("Blueprints")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        );
        next_token = body
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            break;
        }
    }
    let service_arns: BTreeSet<String> = listed
        .iter()
        .map(|entry| string_member(entry, "BlueprintArn"))
        .collect();
    assert_eq!(
        service_arns, published,
        "the SERVICE listing must be the published catalogue, got {service_arns:?}"
    );
    assert!(
        !service_arns.contains(&own),
        "the SERVICE listing must carry none of this account's own blueprints, got \
         {service_arns:?}"
    );
    for entry in &listed {
        assert_eq!(
            string_member(entry, "ResourceOwner"),
            intelligence::RESOURCE_OWNER_SERVICE,
            "case {entry}: a published blueprint is owned by the service"
        );
        // `BlueprintArn`'s modelled pattern spells a service-owned identifier
        // `aws:blueprint/public-<name>`, so the ARN names no account.
        let arn = string_member(entry, "BlueprintArn");
        assert!(
            arn.contains(":aws:blueprint/") && !arn.contains(engine::emulator_account_id()),
            "case {arn:?}: a published blueprint's ARN belongs to the service, not an account"
        );
    }

    // The ACCOUNT listing is this account's own blueprints and nothing else.
    let (status, body) = call(
        &router,
        "ListBlueprints",
        &json!({ "ResourceOwner": intelligence::RESOURCE_OWNER_ACCOUNT }),
    )
    .await;
    assert_eq!(status, 200, "the account listing must succeed, got {body}");
    let account_arns: BTreeSet<String> = body
        .get("Blueprints")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| string_member(entry, "BlueprintArn"))
        .collect();
    assert_eq!(
        account_arns,
        BTreeSet::from([own.clone()]),
        "the ACCOUNT listing must carry this account's blueprints alone, got {account_arns:?}"
    );

    // Every published blueprint reads back, carrying the schema the catalogue describes —
    // and that schema is itself one the Blueprint schema admits, so a job can run under it.
    for entry in intelligence::PUBLIC_BLUEPRINTS {
        let arn = intelligence::public_blueprint_arn(REGION, entry.blueprint_name);
        let (status, body) = call(&router, "GetBlueprint", &json!({ "BlueprintArn": arn })).await;
        assert_eq!(
            status, 200,
            "case {:?}: a published blueprint must read back, got {status} with {body}",
            entry.blueprint_name
        );
        assert_eq!(
            string_member(&body, "BlueprintName"),
            entry.blueprint_name,
            "case {:?}: the read must report the published name, got {body}",
            entry.blueprint_name
        );
        let read = string_member(&body, "Schema");
        assert_eq!(
            read,
            intelligence::public_blueprint_schema(entry),
            "case {:?}: the read must report the published schema, got {body}",
            entry.blueprint_name
        );
        let violations = intelligence::blueprint_schema_violations(&read);
        assert!(
            violations.is_empty(),
            "case {:?}: a published schema must be one this service accepts, counted \
             {violations:?} in {read}",
            entry.blueprint_name
        );
        assert!(
            !entry.fields.is_empty(),
            "case {:?}: a published blueprint names the fields it extracts",
            entry.blueprint_name
        );
    }

    // And reading the catalogue changes nothing a later caller sees.
    let (status, again) = call(
        &router,
        "ListBlueprints",
        &json!({ "ResourceOwner": intelligence::RESOURCE_OWNER_SERVICE }),
    )
    .await;
    assert_eq!(status, 200, "the listing must succeed again, got {again}");
    let (status, once_more) = call(
        &router,
        "ListBlueprints",
        &json!({ "ResourceOwner": intelligence::RESOURCE_OWNER_SERVICE }),
    )
    .await;
    assert_eq!(status, 200, "the listing must succeed again, got {once_more}");
    assert_eq!(
        again, once_more,
        "reading the published catalogue must answer the same twice"
    );
}
