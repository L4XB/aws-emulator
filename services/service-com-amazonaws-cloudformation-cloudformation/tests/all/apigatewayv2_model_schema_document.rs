// SPDX-License-Identifier: CC0-1.0

//! What a stack operation makes of a property whose resource type states a JSON DOCUMENT or a
//! MAP for its value and whose declaration carries a scalar instead, end to end over the
//! awsQuery wire.
//!
//! RULE: CloudFormation holds every declared resource to its resource type's schema before it
//! asks any provider for anything, so a property whose schema states an OBJECT — a property
//! type's structure, a map, or a whole JSON document the deployment serialises into the member
//! the owning service takes it in — carrying a value that is not one fails the operation at
//! that stage: nothing is provisioned, the operation records a `PROPERTY_VALIDATION` result
//! reading `Property [<member>] expected type: JSONObject, found: <JSON type>` at that member's
//! own path in the submitted template, and the stack rolls back.
//!
//! The document-valued property is the sharp end of that rule: the TEXT of a document is not a
//! spelling of it but a scalar where the type states an object, so a template that serialized
//! the document itself is refused exactly as one that wrote a number there is.
//!
//! The rows differ along what the rule generalises over: which resource type and property
//! states the object (a model's schema document, an integration's template map, a stage's
//! variable map), the FORM the value takes instead (the document's own serialized text, other
//! text, a whole number, a fraction, a flag, a list, and text an intrinsic function produced),
//! and — as the control — the same declaration carrying the document itself, which deploys and
//! reads back through the owning service's own API.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_vpc_link_resources::apigateway;
use crate::harness::{
    call, create_stack, member, physical_resource_id, router, settled_stack, xml_blocks, xml_text,
    REGION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's schema. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// `OperationEvent$ValidationStatus` for a validation the declaration did not pass, and
/// `OperationEvent$ValidationFailureMode` for one whose failure was handled by FAILING the
/// operation.
const FAILED: &str = "FAILED";
const FAIL: &str = "FAIL";

/// The logical ids the templates below declare their resources under.
const API: &str = "Api";
const MODEL: &str = "Model";
const INTEGRATION: &str = "Integration";
const STAGE: &str = "Stage";

/// The content type a model's JSON Schema document is the schema FOR (`Model$ContentType`: "for
/// example, \"application/json\"").
const CONTENT_TYPE: &str = "application/json";

/// How the stage reports a value whose structure its property's schema does not state. Source:
/// `state::property_validation::structured_properties::type_mismatch_reason`, whose tokens are
/// the JSON type names CloudFormation's own template validator renders.
fn wrong_structure(property: &str, found: &str) -> String {
    format!("Property [{property}] expected type: JSONObject, found: {found}")
}

/// The JSON-Schema draft-04 document a model declares, in the form a template normally writes
/// it in: the document itself. The dialect is the one `CreateModel$Schema` names ("for
/// application/json models, this should be JSON schema draft 4 model").
fn schema_document() -> Value {
    json!({
        "$schema": "http://json-schema.org/draft-04/schema#",
        "title": "Action",
        "type": "object",
        "properties": {"action": {"type": "string"}}
    })
}

/// A template declaring a WEBSOCKET api — the protocol a model belongs to — and one model of it
/// whose `Schema` is `declared`.
fn api_and_model(declared: Value) -> String {
    json!({
        "Resources": {
            API: {
                "Type": "AWS::ApiGatewayV2::Api",
                "Properties": {
                    "Name": "model-schema-api",
                    "ProtocolType": "WEBSOCKET",
                    "RouteSelectionExpression": "$request.body.action",
                },
            },
            MODEL: {
                "Type": "AWS::ApiGatewayV2::Model",
                "Properties": {
                    "ApiId": {"Ref": API},
                    "Name": "Payload",
                    "ContentType": CONTENT_TYPE,
                    "Schema": declared,
                },
            },
        },
    })
    .to_string()
}

/// A template declaring an HTTP api and a MOCK integration of it whose `RequestTemplates` is
/// `declared` — the map `CreateIntegration$RequestTemplates` takes, keyed by content type.
fn api_and_integration(declared: Value) -> String {
    json!({
        "Resources": {
            API: {
                "Type": "AWS::ApiGatewayV2::Api",
                "Properties": {"Name": "model-schema-integration-api", "ProtocolType": "HTTP"},
            },
            INTEGRATION: {
                "Type": "AWS::ApiGatewayV2::Integration",
                "Properties": {
                    "ApiId": {"Ref": API},
                    "IntegrationType": "MOCK",
                    "RequestTemplates": declared,
                },
            },
        },
    })
    .to_string()
}

/// A template declaring an HTTP api and a stage of it whose `StageVariables` is `declared` —
/// the map `CreateStage$StageVariables` takes, keyed by variable name.
fn api_and_stage(declared: Value) -> String {
    json!({
        "Resources": {
            API: {
                "Type": "AWS::ApiGatewayV2::Api",
                "Properties": {"Name": "model-schema-stage-api", "ProtocolType": "HTTP"},
            },
            STAGE: {
                "Type": "AWS::ApiGatewayV2::Stage",
                "Properties": {
                    "ApiId": {"Ref": API},
                    "StageName": "prod",
                    "StageVariables": declared,
                },
            },
        },
    })
    .to_string()
}

/// One row: the template submitted, and what the stage must report about it — `None` for the
/// declaration whose value IS the document its type states, which is deployed.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: String,
    /// The `(logical id, property, structure found)` the validation result must be about.
    refused: Option<(&'static str, &'static str, &'static str)>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a model whose schema is the document's own serialized text",
            stack: "model-schema-serialized-text",
            template: api_and_model(Value::String(schema_document().to_string())),
            refused: Some((MODEL, "Schema", "String")),
        },
        Row {
            case: "a model whose schema is text that is no document at all",
            stack: "model-schema-plain-text",
            template: api_and_model(json!("an object, honestly")),
            refused: Some((MODEL, "Schema", "String")),
        },
        Row {
            case: "a model whose schema is a whole number",
            stack: "model-schema-whole-number",
            template: api_and_model(json!(4)),
            refused: Some((MODEL, "Schema", "Integer")),
        },
        Row {
            case: "a model whose schema is a fraction",
            stack: "model-schema-fraction",
            template: api_and_model(json!(4.5)),
            refused: Some((MODEL, "Schema", "Double")),
        },
        Row {
            case: "a model whose schema is a flag",
            stack: "model-schema-flag",
            template: api_and_model(json!(true)),
            refused: Some((MODEL, "Schema", "Boolean")),
        },
        Row {
            case: "a model whose schema is a list of documents",
            stack: "model-schema-list",
            template: api_and_model(json!([schema_document()])),
            refused: Some((MODEL, "Schema", "JSONArray")),
        },
        Row {
            // The stage judges the value the template's own function PRODUCED, which here is
            // the document's text: the form the declaration was written in is not what is held
            // to the type's schema.
            case: "a model whose schema is text an intrinsic function produced",
            stack: "model-schema-joined-text",
            template: api_and_model(json!({"Fn::Join": ["", ["{\"type\":", "\"object\"}"]]})),
            refused: Some((MODEL, "Schema", "String")),
        },
        Row {
            case: "an integration whose request templates are one plain template",
            stack: "model-schema-integration-templates",
            template: api_and_integration(json!("{\"statusCode\": 200}")),
            refused: Some((INTEGRATION, "RequestTemplates", "String")),
        },
        Row {
            case: "a stage whose stage variables are one plain value",
            stack: "model-schema-stage-variables",
            template: api_and_stage(json!("beta")),
            refused: Some((STAGE, "StageVariables", "String")),
        },
        Row {
            case: "a model whose schema IS the document its type states",
            stack: "model-schema-document",
            template: api_and_model(schema_document()),
            refused: None,
        },
    ]
}

/// The validation RESULTS `DescribeEvents` reports for `stack`: one tuple per event carrying a
/// `ValidationName`.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String, String, String, String)> {
    let (code, body) = call(router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the operation's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "ValidationName").is_some())
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "EventType").unwrap_or_default(),
                xml_text(event, "ValidationName").unwrap_or_default(),
                xml_text(event, "ValidationStatus").unwrap_or_default(),
                xml_text(event, "ValidationFailureMode").unwrap_or_default(),
                xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                xml_text(event, "ValidationPath").unwrap_or_default(),
            )
        })
        .collect()
}

/// The apis Amazon API Gateway v2 holds (`GetApis`, `GET /v2/apis`), as that collection's own
/// `items` member carries them.
async fn apis(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let (code, document) = apigateway(router, "GET", "/v2/apis").await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetApis must answer 200, got {code} {document}"
    );
    document
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The models Amazon API Gateway v2 holds for one api (`GetModels`, `GET
/// /v2/apis/{ApiId}/models`).
async fn models(router: &MultiServiceRouter, case: &str, api_id: &str) -> Vec<Value> {
    let (code, document) = apigateway(router, "GET", &format!("/v2/apis/{api_id}/models")).await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetModels must answer 200, got {code} {document}"
    );
    document
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Every row: a declaration carrying a scalar where its property's schema states an object is
/// refused before anything is provisioned — the diagnosis on the operation's validation result
/// and nothing at all in the service that owns the resource — while the declaration carrying
/// the document itself is deployed and reads back there with the document the template stated.
#[tokio::test]
async fn a_scalar_where_an_object_is_stated_rolls_the_stack_back() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not
        // what another row left behind.
        let router = router();

        let (code, created) = create_stack(&router, row.stack, &row.template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} {created}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let expected_status = match row.refused {
            Some(_) => status::ROLLBACK_COMPLETE,
            None => status::CREATE_COMPLETE,
        };
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled, expected_status,
            "case {case:?}: expected the stack to settle {expected_status}, got {settled:?} \
             ({described})"
        );

        // The DETAIL of the failure: an event about the resource nothing was done to, naming
        // the validation, its status, how its failure was handled, the structure expected and
        // the one found, and the member it was applied at.
        let results = validation_results(&router, case, row.stack).await;
        let expected_results: Vec<(String, String, String, String, String, String, String)> = row
            .refused
            .map(|(logical_id, property, found)| {
                vec![(
                    logical_id.to_string(),
                    VALIDATION_ERROR.to_string(),
                    PROPERTY_VALIDATION.to_string(),
                    FAILED.to_string(),
                    FAIL.to_string(),
                    wrong_structure(property, found),
                    format!("/Resources/{logical_id}/Properties/{property}"),
                )]
            })
            .unwrap_or_default();
        assert_eq!(
            results, expected_results,
            "case {case:?}: expected the validation results {expected_results:?}, got \
             {results:?}"
        );

        // What the owning service holds is the proof: a refused declaration left no api there
        // at all, so the resource the template declared beside the refused one was never
        // created either.
        let held = apis(&router, case).await;
        if row.refused.is_some() {
            assert!(
                held.is_empty(),
                "case {case:?}: a refused declaration must leave no api behind, got {held:?}"
            );
            continue;
        }

        // ...and the deployed one carries the model, with the DOCUMENT the template stated: the
        // text API Gateway v2 stores it as parses back to exactly that document.
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: expected the deployed api to be the one api held, got {held:?}"
        );
        let api_id = physical_resource_id(&router, case, row.stack, API).await;
        let model_id = physical_resource_id(&router, case, row.stack, MODEL).await;
        let listed = models(&router, case, &api_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: expected the api to hold the one declared model, got {listed:?}"
        );
        let model = &listed[0];
        assert_eq!(
            model.get("modelId").and_then(Value::as_str),
            Some(model_id.as_str()),
            "case {case:?}: expected the listed model to be the one the stack published \
             ({model_id}), got {model}"
        );
        assert_eq!(
            model.get("contentType").and_then(Value::as_str),
            Some(CONTENT_TYPE),
            "case {case:?}: expected the declared content type, got {model}"
        );
        let stored = model
            .get("schema")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let parsed: Value = serde_json::from_str(&stored).unwrap_or_else(|failure| {
            panic!("case {case:?}: the stored schema is no JSON document: {failure} in {stored:?}")
        });
        assert_eq!(
            parsed,
            schema_document(),
            "case {case:?}: expected the declared schema document {}, got {parsed}",
            schema_document()
        );
    }
}
