// SPDX-License-Identifier: CC0-1.0

//! An AppSync GraphQL API whose fields are resolved by an `AMAZON_OPENSEARCH_SERVICE` data
//! source pointed at a PROVISIONED Amazon OpenSearch Service domain — end to end over the real
//! `MultiServiceRouter`, with AppSync, OpenSearch, IAM and the token service mounted on one
//! engine.
//!
//! The RULE the rows assert, one level above the recorded cases:
//!
//! > A resolver step whose data source is an Amazon OpenSearch Service domain MAKES the
//! > search-engine request its request half described against the endpoint the data source
//! > configures: the `operation` it states as the HTTP method, the `path` under the endpoint's
//! > own, and the `params` it carries — its `queryString`, its `headers` and its `body`. What
//! > the domain answered is the document the response half is handed. A request object the data
//! > source CANNOT act on is never sent at all: a value that is not what one HTTP field, one
//! > query-string parameter or one request body carries, and a content type that is not JSON,
//! > are each refused as a fault of the half that produced the object, naming the field at
//! > fault. Those rules belong to the REQUEST object alone — the object a RESPONSE half returns
//! > is the field's value, so it is never judged by them.
//!
//! The rows span what that rule generalises over: the operation the object states (a read and
//! two writes), which member carries an offending value (`headers`, `queryString`, `body`), what
//! that value is (a number, a flag, text where an object is required), the content type stated
//! (JSON, plain text, form encoding), whether the offending object came from the request half or
//! the response half, and whether the call reached the domain at all.
//!
//! Two services have to agree for the rule to hold — OpenSearch provisions the domain, serves
//! its REST data plane and authorizes the signed call, while AppSync builds the request, signs it
//! as the data source's role and binds the answer — so this is the target that can pin it. The
//! GraphQL request is POSTed to the address the API itself PUBLISHED, as a client does, and the
//! data source is configured with the address the OpenSearch control plane PUBLISHED for the
//! domain, as a client does.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call here is made in.
const REGION: &str = "us-east-1";

/// The long-term key every emulator publishes, which every SETUP call is signed with.
const AMBIENT_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

/// Amazon OpenSearch Service's signing name (`sigv4Name: es`) and the URI its domain resource is
/// bound to.
const OPENSEARCH_SIGNING_NAME: &str = "es";
const OPENSEARCH_DOMAIN_URI: &str = "/2021-01-01/opensearch/domain";

/// The domain the suite provisions, the index the documents live in and the one document a read
/// row finds.
const DOMAIN: &str = "appsync-search-domain";
const INDEX: &str = "catalog";
const DOCUMENT_ID: &str = "a-1";
const DOCUMENT_TITLE: &str = "a title the search finds";

/// The engine release the domain runs.
const ENGINE_VERSION: &str = "OpenSearch_2.11";

/// The service principal a data source's role is assumed by.
const APPSYNC_PRINCIPAL: &str = "appsync.amazonaws.com";

/// The role the data source names, which the call is made as.
const DATA_SOURCE_ROLE: &str = "appsync-opensearch-role";

/// The data source every resolver of this suite resolves against.
const DATA_SOURCE: &str = "search";

/// The path a GraphQL API's `GRAPHQL` endpoint serves.
const GRAPHQL_PATH: &str = "/graphql";

/// How long a poll loop waits for a state another service owes, and how often it looks again.
/// Generous: what is under test is what the endpoint answers, never how fast the host reaches a
/// transition.
const BUDGET: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The class AppSync reports a request object its data source cannot act on under, when the half
/// that produced it is a mapping template.
const MAPPING_TEMPLATE_ERROR: &str = "MappingTemplate";

/// The whole estate over ONE engine: OpenSearch holds the domain, IAM and the token service hold
/// the data source's role and vend its session, and AppSync publishes the endpoint and makes the
/// call.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Request authentication is off in this target, as it is for every other data-plane suite
    // here: what a row pins is what the endpoint ANSWERS, never signature verification.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_opensearch_amazonopensearchservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_appsync_awsdeepdishcontrolplaneservice::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential is `access_key_id` — the key a service reads
/// the caller's identity from.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One request answered by the router: the status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

/// One Amazon OpenSearch Service request over its `restJson1` wire — the control plane under
/// `/2021-01-01/opensearch`, and the domain's own REST data plane under the prefixed path.
async fn es(router: &MultiServiceRouter, method: &str, path: &str, payload: String) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("{OPENSEARCH_SIGNING_NAME}.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            authorization(AMBIENT_KEY, OPENSEARCH_SIGNING_NAME),
        )
        .header("content-type", "application/json")
        .body(Bytes::from(payload))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    Answer { status, body }
}

/// One AppSync control-plane call (restJson1), signed with the ambient key, asserted served.
async fn appsync_ok(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Value {
    let payload = body.map_or_else(Vec::new, |body| {
        serde_json::to_vec(&body).expect("the test body serializes")
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://appsync.{REGION}.amazonaws.com{path}"))
        .header("host", format!("appsync.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(AMBIENT_KEY, "appsync"))
        .body(Bytes::from(payload))
        .expect("the test request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "setup: {method} {path} expected 200, got {status} {parsed}"
    );
    parsed
}

/// One IAM call (awsQuery), signed with the ambient key, answering the response body.
async fn iam(router: &MultiServiceRouter, body: String) -> String {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("iam.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(AMBIENT_KEY, "iam"))
        .body(Bytes::from(body.clone()))
        .expect("the test request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "setup: iam {body} expected 200, got {status} {text}"
    );
    text
}

/// The text of the first `<name>…</name>` element of an XML body.
fn xml_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// Create the role the data source is reached under, answering its ARN. Its trust policy admits
/// AppSync and its one inline policy allows every search action on the domain.
async fn create_role(router: &MultiServiceRouter) -> String {
    let trust = format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"{APPSYNC_PRINCIPAL}\"}},\
         \"Action\":\"sts:AssumeRole\"}}]}}"
    );
    let answered = iam(
        router,
        format!(
            "Action=CreateRole&Version=2010-05-08&RoleName={DATA_SOURCE_ROLE}\
             &AssumeRolePolicyDocument={trust}"
        ),
    )
    .await;
    let arn = xml_element(&answered, "Arn").expect("setup: CreateRole answers the role's ARN");
    let document = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                    \"Action\":\"es:ESHttp*\",\"Resource\":\"*\"}]}";
    iam(
        router,
        format!(
            "Action=PutRolePolicy&Version=2010-05-08&RoleName={DATA_SOURCE_ROLE}\
             &PolicyName=search&PolicyDocument={document}"
        ),
    )
    .await;
    arn
}

/// Provision the domain and wait until `DescribeDomain` reports it created, with nothing in
/// flight and an endpoint published — the condition a client's readiness poll waits for, rather
/// than a span of time. Answers the endpoint the control plane published for it.
async fn given_domain(router: &MultiServiceRouter) -> String {
    let created = es(
        router,
        "POST",
        OPENSEARCH_DOMAIN_URI,
        json!({
            "DomainName": DOMAIN,
            "EngineVersion": ENGINE_VERSION,
            "ClusterConfig": {"InstanceType": "t3.small.search", "InstanceCount": 1},
            "EBSOptions": {"EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10},
        })
        .to_string(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup CreateDomain: expected 200, got {} with {}",
        created.status, created.body
    );
    let deadline = Instant::now() + BUDGET;
    loop {
        let answer = es(
            router,
            "GET",
            &format!("{OPENSEARCH_DOMAIN_URI}/{DOMAIN}"),
            String::new(),
        )
        .await;
        let status = &answer.body["DomainStatus"];
        let endpoint = status["Endpoint"].as_str().unwrap_or_default().to_string();
        if status["Created"].as_bool() == Some(true)
            && status["Processing"].as_bool() == Some(false)
            && !endpoint.is_empty()
        {
            return endpoint;
        }
        assert!(
            Instant::now() < deadline,
            "setup DescribeDomain: the domain never became usable, last read {}",
            answer.body
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Create the index and write the one document a read row finds, over the domain's own REST data
/// plane — refreshed, so the write is in the view a search reads.
async fn given_document(router: &MultiServiceRouter) {
    let created = es(
        router,
        "PUT",
        &format!("/_aws/es/{DOMAIN}/{INDEX}"),
        json!({}).to_string(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup PUT /{INDEX}: expected 200, got {} with {}",
        created.status, created.body
    );
    let written = es(
        router,
        "PUT",
        &format!("/_aws/es/{DOMAIN}/{INDEX}/_doc/{DOCUMENT_ID}?refresh=true"),
        json!({"title": DOCUMENT_TITLE}).to_string(),
    )
    .await;
    assert!(
        (200..300).contains(&written.status),
        "setup the document write: expected a 2xx, got {} with {}",
        written.status,
        written.body
    );
}

/// One created GraphQL API: what it is addressed by, and where it is served.
struct Api {
    api_id: String,
    graphql_uri: String,
}

/// Create the API, install the schema one field per row, and attach the OpenSearch data source
/// pointed at the address the control plane published for the domain.
async fn create_api(router: &MultiServiceRouter, endpoint: &str, role_arn: &str) -> Api {
    let created = appsync_ok(
        router,
        "POST",
        "/v1/apis",
        Some(json!({"name": "opensearch-resolvers", "authenticationType": "AWS_IAM"})),
    )
    .await;
    let api = &created["graphqlApi"];
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql_uri = api["uris"]["GRAPHQL"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        graphql_uri.ends_with(GRAPHQL_PATH) && graphql_uri.contains("127.0.0.1:"),
        "setup: uris.GRAPHQL must be a URL this emulator serves, got {graphql_uri:?}"
    );
    let mut schema = String::from("type Query {\n");
    for row in ROWS {
        schema.push_str(&format!("  {}: AWSJSON\n", row.field));
    }
    schema.push_str("}\n");
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/schemacreation"),
        Some(json!({"definition": ::aws_smithy_types::base64::encode(&schema)})),
    )
    .await;
    let deadline = Instant::now() + BUDGET;
    loop {
        let settled = appsync_ok(
            router,
            "GET",
            &format!("/v1/apis/{api_id}/schemacreation"),
            None,
        )
        .await;
        if settled["status"].as_str() == Some("SUCCESS") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the schema creation must be performed, last read {settled}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({
            "name": DATA_SOURCE,
            "type": "AMAZON_OPENSEARCH_SERVICE",
            "serviceRoleArn": role_arn,
            "openSearchServiceConfig": {
                "endpoint": format!("https://{endpoint}"),
                "awsRegion": REGION,
            },
        })),
    )
    .await;
    Api {
        api_id,
        graphql_uri,
    }
}

/// Attach the row's resolver: a VTL request half rendering its request object, and the shared
/// response half — which re-raises the step's own failure where there is one.
async fn create_resolver(router: &MultiServiceRouter, api_id: &str, row: &Row) {
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(json!({
            "fieldName": row.field,
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "requestMappingTemplate": row.request,
            "responseMappingTemplate": row.response,
        })),
    )
    .await;
}

/// POST one GraphQL document to the URL the API PUBLISHED, as a client does: the host, the port
/// and the path all come from `uris.GRAPHQL` rather than from anything this suite knows.
///
/// The socket client itself is this target's ONE reading of how a client reaches a published
/// GraphQL endpoint
/// ([`crate::appsync_lambda_data_source_and_authorizer::post_published_uri`]), rather than a copy
/// of it per suite.
async fn post_published(case: &str, api: &Api, body: &Value) -> (u16, Value) {
    crate::appsync_lambda_data_source_and_authorizer::post_published_uri(
        case,
        &api.graphql_uri,
        body,
        &[("authorization", authorization(AMBIENT_KEY, "appsync"))],
    )
    .await
}

/// What a row expects of its field: the answer the domain produced, or the refusal the request
/// object was never sent for.
enum Expected {
    /// The field resolved, and its value carries this text somewhere in it.
    Carries(&'static str),
    /// The field did not resolve: the error's message carries this text, under
    /// [`MAPPING_TEMPLATE_ERROR`].
    Refused(&'static str),
}

/// One row: the field it drives, the request half rendering its request object, the response
/// half, and what the field must come to.
struct Row {
    case: &'static str,
    field: &'static str,
    request: &'static str,
    response: &'static str,
    expected: Expected,
}

/// The response half every row carries but the last: a failure of the step is re-raised as the
/// field's own error, and anything else is the document the domain answered.
const RESPONSE: &str = "#if($ctx.error)$util.error($ctx.error.message, $ctx.error.type)#end\
                        $util.toJson($ctx.result)";

/// The rows.
const ROWS: &[Row] = &[
    Row {
        case: "a search of the index the document was written into",
        field: "search",
        request: r#"{"version":"2017-02-28","operation":"GET","path":"/catalog/_search",
                    "params":{"headers":{"Content-Type":"application/json"},
                    "body":{"query":{"match_all":{}}}}}"#,
        response: RESPONSE,
        expected: Expected::Carries(DOCUMENT_TITLE),
    },
    Row {
        case: "a write of one document, which the domain reports as created",
        field: "write",
        request: r#"{"version":"2017-02-28","operation":"PUT","path":"/catalog/_doc/b-2",
                    "params":{"headers":{"Content-Type":"application/json"},
                    "body":{"title":"written through the resolver"}}}"#,
        response: RESPONSE,
        expected: Expected::Carries(r#""_id":"b-2""#),
    },
    Row {
        case: "a read stating a content type that is not JSON",
        field: "textContentType",
        request: r#"{"version":"2017-02-28","operation":"GET","path":"/catalog/_search",
                    "params":{"headers":{"Content-Type":"text/plain"},
                    "body":{"query":{"match_all":{}}}}}"#,
        response: RESPONSE,
        expected: Expected::Refused("$[params][headers][Content-Type]"),
    },
    Row {
        case: "a write stating a content type that is not JSON",
        field: "textContentTypePut",
        request: r#"{"version":"2017-02-28","operation":"PUT","path":"/catalog/_doc/c-3",
                    "params":{"headers":{"Content-Type":"application/x-www-form-urlencoded"},
                    "body":{"title":"never written"}}}"#,
        response: RESPONSE,
        expected: Expected::Refused("$[params][headers][Content-Type]"),
    },
    Row {
        case: "a write whose body is not an object",
        field: "textBodyPut",
        request: r#"{"version":"2017-02-28","operation":"PUT","path":"/catalog/_doc/d-4",
                    "params":{"headers":{"Content-Type":"application/json"},
                    "body":"{\"title\":\"never written\"}"}}"#,
        response: RESPONSE,
        expected: Expected::Refused("$[params][body]"),
    },
    Row {
        case: "a write stating a header value that is not a string",
        field: "numberHeaderPut",
        request: r#"{"version":"2017-02-28","operation":"PUT","path":"/catalog/_doc/e-5",
                    "params":{"headers":{"Content-Type":"application/json","x-count":7},
                    "body":{"title":"never written"}}}"#,
        response: RESPONSE,
        expected: Expected::Refused("$[params][headers][x-count]"),
    },
    Row {
        case: "a read stating a query-string value that is not text",
        field: "numberQueryString",
        request: r#"{"version":"2017-02-28","operation":"GET","path":"/catalog/_search",
                    "params":{"queryString":{"size":5},
                    "body":{"query":{"match_all":{}}}}}"#,
        response: RESPONSE,
        expected: Expected::Refused("$[params][queryString][size]"),
    },
    Row {
        case: "a response half returning the very params a request half would be refused for",
        field: "responseParams",
        request: r#"{"version":"2017-02-28","operation":"GET","path":"/catalog/_search",
                    "params":{"body":{"query":{"match_all":{}}}}}"#,
        response: r#"{"params":{"headers":{"Content-Type":"text/plain","x-count":7},
                     "queryString":{"size":5},"body":"not an object"}}"#,
        expected: Expected::Carries("not an object"),
    },
];

/// RULE: see the module header. Every row drives one field of one API over the socket that API
/// published, against the domain OpenSearch provisioned.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_opensearch_data_source_resolver_calls_the_domain_and_refuses_what_it_cannot_send() {
    let router = build_router();
    let role_arn = create_role(&router).await;
    let endpoint = given_domain(&router).await;
    given_document(&router).await;
    let api = create_api(&router, &endpoint, &role_arn).await;
    for row in ROWS {
        create_resolver(&router, &api.api_id, row).await;
    }
    for row in ROWS {
        let (status, answered) =
            post_published(row.case, &api, &json!({"query": format!("{{ {} }}", row.field)})).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from the published endpoint, got {status} with {answered}",
            row.case
        );
        match row.expected {
            Expected::Carries(text) => {
                let value = answered["data"][row.field].as_str().unwrap_or_default();
                assert!(
                    value.contains(text),
                    "case {:?}: expected the field's value to carry {text:?}, got {answered}",
                    row.case
                );
            }
            Expected::Refused(located) => {
                let error = &answered["errors"][0];
                let message = error["message"].as_str().unwrap_or_default();
                assert!(
                    message.contains(located),
                    "case {:?}: expected a refusal naming {located:?}, got {answered}",
                    row.case
                );
                assert_eq!(
                    error["errorType"].as_str(),
                    Some(MAPPING_TEMPLATE_ERROR),
                    "case {:?}: expected the refusal to be a fault of the template, got {answered}",
                    row.case
                );
                assert!(
                    answered["data"][row.field].is_null(),
                    "case {:?}: a refused request resolves to nothing, got {answered}",
                    row.case
                );
            }
        }
    }
    // The write the one accepted write row made is in the domain's own store, read back through
    // the domain's REST data plane rather than off what the endpoint answered.
    let read = es(
        &router,
        "GET",
        &format!("/_aws/es/{DOMAIN}/{INDEX}/_doc/b-2"),
        String::new(),
    )
    .await;
    assert_eq!(
        read.body["_source"]["title"].as_str(),
        Some("written through the resolver"),
        "the document the resolver wrote must be the one the domain holds, got {}",
        read.body
    );
    // ... and no document a refused request named was ever written: nothing was sent for it.
    for id in ["c-3", "d-4", "e-5"] {
        let missing = es(
            &router,
            "GET",
            &format!("/_aws/es/{DOMAIN}/{INDEX}/_doc/{id}"),
            String::new(),
        )
        .await;
        assert_eq!(
            missing.body["found"].as_bool(),
            Some(false),
            "case {id:?}: a refused request writes nothing, got {} with {}",
            missing.status,
            missing.body
        );
    }
}
