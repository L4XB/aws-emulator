// SPDX-License-Identifier: CC0-1.0

//! The BYTES a deployed REST stage sends for a request the WAFv2 web ACL in front of it did
//! not let through.
//!
//! THE RULE UNDER TEST: a refusal the edge serves carries the rendered document under the
//! ending its rendering states — the body API Gateway rendered ITSELF from the response type's
//! own default template is terminated by exactly one LF, while configured text is served as
//! written, with no terminator appended to it and none it states stripped — and the
//! `Content-Length` the answer announces is that body's own byte length. The document is a
//! modelled value in both renderings a blocked request has: the
//! `WAF_FILTERED` gateway response's `responseTemplates` entry, "response templates of the
//! GatewayResponse as a string-to-string map of key-value pairs"
//! (`smithy_query(query="shape",shape="GatewayResponse")`) — which for an uncustomized type is
//! API Gateway's own default template — and, where the blocking action configures its own
//! custom response, the web ACL's `CustomResponseBody$Content`, "the payload of the custom
//! response" (`smithy_query(query="shape",shape="CustomResponseBody")`, pattern
//! `^[\s\S]*$`). What a developer CONFIGURED may neither gain nor lose a byte on the way to the
//! client: a client that byte-compares the refusal, hashes it or reads its declared length sees
//! exactly what the configuration holds.
//!
//! The rows differ along what the rule generalises over: WHICH rendering produced the body
//! (the response type's own default template, a developer's customization of it, and the
//! blocking action's own custom response), the FORM of the configured text (a compact object,
//! a nested object, text that is not JSON at all, and text whose own last byte IS a line
//! terminator), the status the refusal is answered under, and WHAT the rule inspected to
//! decide — the URI path, one header, the query string, and the caller's own address against
//! an `IPSet` the rule REFERENCES rather than criteria it carries itself — across two request
//! verbs. Each row
//! also drives a request its rule does not match, so every assertion is about the answer the
//! WEB ACL decided rather than the origin's.
//!
//! Every call goes the real wire path: the api, its stages and its gateway-response
//! customization through API Gateway's own control plane, the web ACLs through WAFv2's, and
//! the requests are unsigned calls to the api's own invoke host — both services mounted on ONE
//! shared engine behind the multi-service router, as `core/router/src/lib.rs` mounts them.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region the invoke host, both control planes and every ARN name.
const REGION: &str = "us-east-1";

/// The `Scope` an API Gateway stage's web ACL lives in: a stage is a REGIONAL resource.
const SCOPE: &str = "REGIONAL";

/// The gateway response type API Gateway answers a request its web ACL blocked through, one
/// value of `GatewayResponseType`
/// (`smithy_query(query="shape",shape="GatewayResponseType")`).
const WAF_FILTERED: &str = "WAF_FILTERED";

/// The status that type answers under, and the body API Gateway's own default template for it
/// renders: the refusal the edge serves a blocked request when neither the api nor the
/// blocking action customizes anything — one compact JSON object, fixed text whole, with
/// nothing taken from the request, terminated by the one LF the endpoint ends a body it
/// rendered itself with.
const DEFAULT_STATUS: u16 = 403;
const DEFAULT_BODY: &str = "{\"message\":\"Forbidden\"}\n";

/// The media type a gateway response's template is stored under and the stage renders from.
const JSON: &str = "application/json";

/// The path parts of the resources whose `MOCK` integrations answer a request the web ACL let
/// through, and the bodies they answer with — what tells an answer the edge decided from one
/// the origin served. The second is the sibling a row matching on the URI PATH drives its
/// unmatched call at, since its own path is what the rule matches.
const ORIGIN_PART: &str = "orders";
const ORIGIN_BODY: &str = r#"{"at":"orders"}"#;
const SIBLING_PART: &str = "admin";
const SIBLING_BODY: &str = r#"{"at":"admin"}"#;

/// The header a row that inspects one header matches on, and the value it matches.
const TRIGGER_HEADER: &str = "x-waf-trigger";
const TRIGGER_VALUE: &str = "deny";

/// The query string a row that inspects the query string matches on.
const TRIGGER_QUERY: &str = "deny=now";

/// The address a row whose rule references an IP SET matches on, and the header a caller
/// states it in. The rule carries an `IPSetForwardedIPConfig` naming that header, which is
/// what makes the STATED address the one it judges — a rule carrying none judges the address
/// the request's connection came from, which is the loopback for a call this emulator is
/// reached over and so the same for every row. The set holds the single-address prefix of
/// that address, which is what `IPSet$Addresses` takes ("contains an array of strings that
/// specifies zero or more IP addresses or blocks of IP addresses in CIDR notation",
/// `smithy_query(query="shape",shape="IPSet")`).
const TRIGGER_ADDRESS: &str = "198.51.100.7";
const FORWARDED_FOR_HEADER: &str = "x-forwarded-for";

/// One emulator with API Gateway and WAFv2 mounted on a single shared engine.
struct Edge {
    router: MultiServiceRouter,
}

/// One answered request: its status, its headers and its body BYTES, which is what the rule
/// is about.
struct Answered {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answered {
    /// The body as text, for a failing assertion to name.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The first value of the header `name`, or `None` when the response carries none.
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

impl Edge {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite exercises the services, not SigV4: the control-plane requests carry a
        // credential scope so the router can name the target service, and the invoke requests
        // carry no credential at all, as a client of a published invoke URL sends none.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_wafv2_awswaf_20190729::EmulatedService::new(Arc::clone(&engine)),
        );
        Self { router }
    }

    /// One API Gateway control-plane call that must be accepted with `expected`.
    async fn api_ok(&self, method: &str, uri: &str, body: Option<Value>, expected: u16) -> Value {
        let payload = body.map(|value| value.to_string()).unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("apigateway.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/apigateway/aws4_request, \
                     SignedHeaders=host, Signature=0"
                ),
            )
            .header("content-type", JSON)
            .body(Bytes::from(payload))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        assert_eq!(
            status, expected,
            "setup {method} {uri}: expected HTTP {expected}, got {status} with {parsed}"
        );
        parsed
    }

    /// One WAFv2 call that must succeed.
    async fn waf_ok(&self, operation: &str, body: Value) -> Value {
        let request = http::Request::builder()
            .method("POST")
            .uri("https://wafv2.example.com/")
            .header("host", "wafv2.example.com")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AWSWAF_20190729.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLEWAFV2/20260101/{REGION}/wafv2/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=00"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
        };
        assert_eq!(
            status, 200,
            "setup {operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// One unsigned request to a deployed stage's invoke URL — the api's own host, no
    /// credential, the verb, path and headers the row sends.
    async fn invoke(
        &self,
        api: &str,
        verb: &str,
        path: &str,
        headers: &[(&str, &str)],
    ) -> Answered {
        let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
        let mut builder = http::Request::builder()
            .method(verb)
            .uri(format!("https://{host}{path}"))
            .header("host", &host);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(Bytes::new())
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.to_string(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect();
        Answered {
            status,
            headers,
            body: response.into_body().to_vec(),
        }
    }
}

/// The ARN `AssociateWebACL` binds a web ACL to a REST API stage by:
/// `arn:aws:apigateway:{region}::/restapis/{api-id}/stages/{stage}`, the one form
/// `AssociateWebACLRequest$ResourceArn` documents for an API Gateway stage.
fn stage_arn(api: &str, stage: &str) -> String {
    format!("arn:aws:apigateway:{REGION}::/restapis/{api}/stages/{stage}")
}

/// A `Blob` member travels base64-encoded in an awsJson body, which is what
/// `ByteMatchStatement$SearchString` is.
fn base64_of(value: &str) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(value.as_bytes())
}

/// A `ByteMatchStatement` over `field` with no transformation.
fn byte_match(field: Value, search: &str, constraint: &str) -> Value {
    json!({
        "ByteMatchStatement": {
            "SearchString": base64_of(search),
            "FieldToMatch": field,
            "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
            "PositionalConstraint": constraint,
        }
    })
}

/// A `VisibilityConfig` for `metric`.
fn visibility(metric: &str) -> Value {
    json!({
        "SampledRequestsEnabled": true,
        "CloudWatchMetricsEnabled": true,
        "MetricName": metric,
    })
}

/// What a row's one blocking rule INSPECTS to decide, and so which part of the request makes
/// the row's call a blocked one.
#[derive(Clone, Copy, Debug)]
enum Inspected {
    /// The URI path the edge sees, `/{stage}/{resource-path}`.
    UriPath,
    /// One named header of the request.
    SingleHeader,
    /// The request's query string.
    QueryString,
    /// The address the request came from, against an `IPSet` the rule REFERENCES rather than
    /// a component of the request the rule carries the criteria for itself.
    IpSetMembership,
}

impl Inspected {
    /// The addresses the `IPSet` this component's rule references holds, or `None` for a
    /// component matched by criteria the rule itself carries.
    fn referenced_addresses(self) -> Option<Vec<String>> {
        match self {
            Self::UriPath | Self::SingleHeader | Self::QueryString => None,
            Self::IpSetMembership => Some(vec![format!("{TRIGGER_ADDRESS}/32")]),
        }
    }

    /// The `FieldToMatch`, search string and `PositionalConstraint` this component is matched
    /// by, or — for a component judged against a referenced `IPSet` — the statement naming
    /// that set by the ARN it was created under (`referenced`).
    fn statement(self, referenced: Option<&str>) -> Value {
        match self {
            Self::UriPath => byte_match(
                json!({ "UriPath": {} }),
                &format!("/{ORIGIN_PART}"),
                "ENDS_WITH",
            ),
            Self::SingleHeader => byte_match(
                json!({ "SingleHeader": { "Name": TRIGGER_HEADER } }),
                TRIGGER_VALUE,
                "EXACTLY",
            ),
            Self::QueryString => {
                byte_match(json!({ "QueryString": {} }), TRIGGER_QUERY, "CONTAINS")
            }
            Self::IpSetMembership => json!({
                "IPSetReferenceStatement": {
                    "ARN": referenced.expect("the row's rule references an ip set"),
                    "IPSetForwardedIPConfig": {
                        "HeaderName": FORWARDED_FOR_HEADER,
                        "FallbackBehavior": "NO_MATCH",
                        "Position": "FIRST",
                    },
                }
            }),
        }
    }

    /// The verb, the path within the stage and the headers of a request this component's rule
    /// MATCHES.
    fn matching_call(
        self,
        stage: &str,
    ) -> (&'static str, String, Vec<(&'static str, &'static str)>) {
        match self {
            Self::UriPath => ("GET", format!("/{stage}/{ORIGIN_PART}"), Vec::new()),
            // Addressed at the resource the origin serves, and blocked all the same: the
            // header alone decides, so the body asserted cannot be the integration's.
            Self::SingleHeader => (
                "GET",
                format!("/{stage}/{ORIGIN_PART}"),
                vec![(TRIGGER_HEADER, TRIGGER_VALUE)],
            ),
            Self::QueryString => (
                "POST",
                format!("/{stage}/{ORIGIN_PART}?{TRIGGER_QUERY}"),
                Vec::new(),
            ),
            // The address the caller states it comes from is in the referenced set, and the
            // rule's forwarded-IP configuration is what makes that the address it judges, so
            // the rule blocks the call the origin would otherwise answer.
            Self::IpSetMembership => (
                "GET",
                format!("/{stage}/{ORIGIN_PART}"),
                vec![(FORWARDED_FOR_HEADER, TRIGGER_ADDRESS)],
            ),
        }
    }

    /// The path of a `GET` this component's rule does NOT match, and the body the origin
    /// answers it with: the row's own resource without its trigger, and — for the row the URI
    /// path itself decides — the sibling resource.
    fn unmatched_call(self, stage: &str) -> (String, &'static str) {
        match self {
            Self::UriPath => (format!("/{stage}/{SIBLING_PART}"), SIBLING_BODY),
            Self::SingleHeader | Self::QueryString | Self::IpSetMembership => {
                (format!("/{stage}/{ORIGIN_PART}"), ORIGIN_BODY)
            }
        }
    }
}

/// Create a web ACL named `name` whose `DefaultAction` allows and whose one rule applies
/// `action` to the requests `inspected` matches, carrying `extra` members (the
/// `CustomResponseBodies` a custom response names). Answers its ARN.
///
/// A rule that judges the caller's ADDRESS references an `IPSet` rather than carrying its
/// criteria itself, so the set is created first and the rule is written against the ARN it was
/// created under.
async fn blocking_web_acl(
    edge: &Edge,
    name: &str,
    inspected: Inspected,
    action: Value,
    extra: Value,
) -> String {
    let referenced = match inspected.referenced_addresses() {
        None => None,
        Some(addresses) => {
            let created = edge
                .waf_ok(
                    "CreateIPSet",
                    json!({
                        "Name": format!("{name}-addresses"),
                        "Scope": SCOPE,
                        "IPAddressVersion": "IPV4",
                        "Addresses": addresses,
                    }),
                )
                .await;
            Some(
                created["Summary"]["ARN"]
                    .as_str()
                    .expect("Summary.ARN")
                    .to_string(),
            )
        }
    };
    let mut body = json!({
        "Name": name,
        "Scope": SCOPE,
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": [{
            "Name": "refuse",
            "Priority": 0,
            "Statement": inspected.statement(referenced.as_deref()),
            "Action": action,
            "VisibilityConfig": visibility("refuse"),
        }],
    });
    for (key, value) in extra.as_object().cloned().unwrap_or_default() {
        body[key] = value;
    }
    let created = edge.waf_ok("CreateWebACL", body).await;
    created["Summary"]["ARN"]
        .as_str()
        .expect("Summary.ARN")
        .to_string()
}

/// An api with two resources whose `MOCK` integrations answer `200` with a body naming the
/// resource, on `GET` and on `POST`, carrying the `WAF_FILTERED` customization in
/// `customization` when there is one, deployed to `stage`. Answers the api's id.
///
/// The customization is stored BEFORE the deployment, because a deployed stage serves the
/// gateway responses the deployment captured.
async fn deployed_api(
    edge: &Edge,
    name: &str,
    stage: &str,
    customization: Option<Value>,
) -> String {
    let created = edge
        .api_ok("POST", "/restapis", Some(json!({ "name": name })), 201)
        .await;
    let api = created["id"].as_str().expect("the api id").to_string();
    let root = created["rootResourceId"]
        .as_str()
        .expect("the root resource id")
        .to_string();
    for (path_part, answered) in [(ORIGIN_PART, ORIGIN_BODY), (SIBLING_PART, SIBLING_BODY)] {
        let resource = edge
            .api_ok(
                "POST",
                &format!("/restapis/{api}/resources/{root}"),
                Some(json!({ "pathPart": path_part })),
                201,
            )
            .await;
        let resource = resource["id"]
            .as_str()
            .expect("the resource id")
            .to_string();
        for verb in ["GET", "POST"] {
            edge.api_ok(
                "PUT",
                &format!("/restapis/{api}/resources/{resource}/methods/{verb}"),
                Some(json!({ "authorizationType": "NONE" })),
                201,
            )
            .await;
            edge.api_ok(
                "PUT",
                &format!("/restapis/{api}/resources/{resource}/methods/{verb}/integration"),
                Some(json!({ "type": "MOCK" })),
                201,
            )
            .await;
            edge.api_ok(
                "PUT",
                &format!(
                    "/restapis/{api}/resources/{resource}/methods/{verb}/integration/responses/200"
                ),
                Some(json!({ "responseTemplates": { JSON: answered } })),
                201,
            )
            .await;
        }
    }
    if let Some(members) = customization {
        edge.api_ok(
            "PUT",
            &format!("/restapis/{api}/gatewayresponses/{WAF_FILTERED}"),
            Some(members),
            201,
        )
        .await;
    }
    edge.api_ok(
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": stage })),
        201,
    )
    .await;
    api
}

/// Assert the FRAMING of one answered refusal: the status it was answered under, its body
/// verbatim, the length it announces — which an appended byte would overstate — and that the
/// bytes are the configured document rather than the origin's answer.
fn assert_framed(case: &str, answered: &Answered, status: u16, document: &str) {
    assert_eq!(
        answered.status, status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    assert_eq!(
        answered.body,
        document.as_bytes(),
        "case {case:?}: expected the body {document:?} byte for byte, got {:?}",
        answered.text()
    );
    assert_eq!(
        answered.header("content-length"),
        Some(document.len().to_string().as_str()),
        "case {case:?}: expected the announced length {}, got {:?}",
        document.len(),
        answered.header("content-length")
    );
    assert_ne!(
        answered.body,
        ORIGIN_BODY.as_bytes(),
        "case {case:?}: a refused request is never answered by the origin, got {:?}",
        answered.text()
    );
}

/// One row of the gateway-response table: which component the web ACL inspects, the
/// `WAF_FILTERED` customization the api carries (none for the uncustomized default), and the
/// status and bytes the blocked caller is answered.
struct Rendered {
    case: &'static str,
    /// The row's own stage, api name and web ACL name.
    stage: &'static str,
    inspected: Inspected,
    /// The `application/json` response template the api stores for `WAF_FILTERED`, and the
    /// `statusCode` it stores beside it; `None` for the uncustomized response type.
    customized: Option<(&'static str, &'static str)>,
    status: u16,
    /// The bytes the stage is expected to serve, whole.
    document: &'static str,
}

/// RULE: the body a stage serves for a request its web ACL BLOCKED is the rendered
/// gateway-response document under the ending its rendering states, and under the length it
/// announces — terminated by one LF where the document comes from the response type's own
/// default template, as written where it comes from a developer's customization of it, whatever
/// form that customization's text takes, and whatever the rule inspected to decide, criteria it
/// carries itself or a set it references.
#[tokio::test]
async fn a_blocked_requests_gateway_response_body_carries_the_ending_of_its_rendering() {
    // Rows differ along: the rendering (the type's own default template, then four
    // customizations), the FORM of the customized text (a compact object, a nested object,
    // text that is not JSON at all, and text whose own last byte is a line terminator — which
    // is carried as written, so the serializer neither appends a terminator to it nor strips
    // one), the status the refusal is answered under, and which component the rule inspected —
    // including the caller's own address, judged against a referenced `IPSet` rather than
    // criteria the rule carries itself — across two verbs.
    let rows = [
        Rendered {
            case: "a block with no customization at all, matched on the URI path",
            stage: "default-path",
            inspected: Inspected::UriPath,
            customized: None,
            status: DEFAULT_STATUS,
            document: DEFAULT_BODY,
        },
        Rendered {
            case: "a block with no customization at all, matched on one header",
            stage: "default-header",
            inspected: Inspected::SingleHeader,
            customized: None,
            status: DEFAULT_STATUS,
            document: DEFAULT_BODY,
        },
        Rendered {
            case: "a block with no customization at all, matched on the query string of a \
                   POST",
            stage: "default-query",
            inspected: Inspected::QueryString,
            customized: None,
            status: DEFAULT_STATUS,
            document: DEFAULT_BODY,
        },
        Rendered {
            case: "a block with no customization at all, decided by an IPSet the caller's \
                   address is in",
            stage: "default-ipset",
            inspected: Inspected::IpSetMembership,
            customized: None,
            status: DEFAULT_STATUS,
            document: DEFAULT_BODY,
        },
        Rendered {
            case: "a customization whose template is a compact object",
            stage: "compact",
            inspected: Inspected::UriPath,
            customized: Some((r#"{"message":"refused by the web acl"}"#, "403")),
            status: 403,
            document: r#"{"message":"refused by the web acl"}"#,
        },
        Rendered {
            case: "a customization whose template is a nested object, under another status",
            stage: "nested",
            inspected: Inspected::SingleHeader,
            customized: Some((r#"{"error":{"code":"blocked"},"at":"the edge"}"#, "429")),
            status: 429,
            document: r#"{"error":{"code":"blocked"},"at":"the edge"}"#,
        },
        Rendered {
            case: "a customization whose text ends with a line terminator of its own",
            stage: "terminated",
            inspected: Inspected::QueryString,
            customized: Some(("{\"message\":\"refused\"}\n", "403")),
            status: 403,
            document: "{\"message\":\"refused\"}\n",
        },
        Rendered {
            case: "a customization whose text is not a JSON document at all",
            stage: "prose",
            inspected: Inspected::UriPath,
            customized: Some(("refused by the web acl", "403")),
            status: 403,
            document: "refused by the web acl",
        },
    ];

    let edge = Edge::new();
    for row in &rows {
        let customization = row.customized.map(|(template, status_code)| {
            json!({
                "statusCode": status_code,
                "responseTemplates": { JSON: template },
            })
        });
        let api = deployed_api(
            &edge,
            &format!("waf-framing-{}", row.stage),
            row.stage,
            customization,
        )
        .await;
        let arn = blocking_web_acl(
            &edge,
            row.stage,
            row.inspected,
            json!({ "Block": {} }),
            json!({}),
        )
        .await;
        edge.waf_ok(
            "AssociateWebACL",
            json!({ "WebACLArn": arn, "ResourceArn": stage_arn(&api, row.stage) }),
        )
        .await;

        let (verb, path, headers) = row.inspected.matching_call(row.stage);
        let blocked = edge.invoke(&api, verb, &path, &headers).await;
        assert_framed(row.case, &blocked, row.status, row.document);

        // A request without the row's trigger: the rule does not match it, so the origin
        // answers it — which is what makes the refusal above the web ACL's decision rather
        // than the stage's own answer to the call.
        let (unmatched, origin) = row.inspected.unmatched_call(row.stage);
        let served = edge.invoke(&api, "GET", &unmatched, &[]).await;
        assert_eq!(
            served.status, 200,
            "case {:?}: a request the rule does not match is served by the origin, got {} \
             with {:?}",
            row.case,
            served.status,
            served.text()
        );
        assert_eq!(
            served.body,
            origin.as_bytes(),
            "case {:?}: the unmatched request is answered by the integration, got {:?}",
            row.case,
            served.text()
        );
    }
}

/// One row of the custom-response table: the `CustomResponseBody` the blocking action names
/// and the status it configures.
struct Served {
    case: &'static str,
    /// The row's own stage, api name and web ACL name.
    stage: &'static str,
    inspected: Inspected,
    /// `CustomResponse$ResponseCode`.
    status: u16,
    /// The `CustomResponseBodies` entry the action names: its key, its `ContentType` and its
    /// `Content`.
    body: (&'static str, &'static str, &'static str),
    /// The media type the entry's `ContentType` names.
    media_type: &'static str,
}

/// RULE, for the other rendering a blocked request has: where the blocking action configures
/// its own custom response, the body served is the web ACL's `CustomResponseBody$Content`
/// whole — nothing appended to it and nothing stripped from it, under the length the answer
/// announces and the media type the entry declares.
#[tokio::test]
async fn a_custom_responses_served_body_is_the_web_acls_content_whole() {
    // Rows differ along the `ResponseContentType` the entry declares
    // (`smithy_query(query="shape",shape="ResponseContentType")`: `TEXT_PLAIN`, `TEXT_HTML`,
    // `APPLICATION_JSON`), the FORM of the content — including one whose own last byte is a
    // line terminator, which `ResponseContent`'s `^[\s\S]*$` admits — the status, and which
    // component the rule inspected, including the caller's own address against a referenced
    // `IPSet`.
    let rows = [
        Served {
            case: "a JSON content, compact",
            stage: "custom-json",
            inspected: Inspected::UriPath,
            status: 418,
            body: ("denied", "APPLICATION_JSON", r#"{"waf":"denied"}"#),
            media_type: "application/json",
        },
        Served {
            case: "a plain-text content whose own text ends with a line terminator",
            stage: "custom-text",
            inspected: Inspected::SingleHeader,
            status: 503,
            body: ("busy", "TEXT_PLAIN", "denied at the edge\n"),
            media_type: "text/plain",
        },
        Served {
            case: "a JSON content, decided by an IPSet the caller's address is in",
            stage: "custom-ipset",
            inspected: Inspected::IpSetMembership,
            status: 451,
            body: ("listed", "APPLICATION_JSON", r#"{"waf":{"address":"listed"}}"#),
            media_type: "application/json",
        },
        Served {
            case: "an HTML content, at the lowest status the member allows",
            stage: "custom-html",
            inspected: Inspected::QueryString,
            // `ResponseStatusCode` is `@range(min: 200, max: 599)`
            // (`smithy_query(query="shape",shape="ResponseStatusCode")`).
            status: 200,
            body: ("markup", "TEXT_HTML", "<html><body>denied</body></html>"),
            media_type: "text/html",
        },
    ];

    let edge = Edge::new();
    for row in &rows {
        let api = deployed_api(
            &edge,
            &format!("waf-custom-{}", row.stage),
            row.stage,
            // No gateway-response customization: a custom response is served BY WAF, so the
            // api's gateway responses are not what this row asserts.
            None,
        )
        .await;
        let (key, content_type, content) = row.body;
        let arn = blocking_web_acl(
            &edge,
            row.stage,
            row.inspected,
            json!({
                "Block": {
                    "CustomResponse": {
                        "ResponseCode": row.status,
                        "CustomResponseBodyKey": key,
                    }
                }
            }),
            json!({
                "CustomResponseBodies": {
                    key: { "ContentType": content_type, "Content": content }
                }
            }),
        )
        .await;
        edge.waf_ok(
            "AssociateWebACL",
            json!({ "WebACLArn": arn, "ResourceArn": stage_arn(&api, row.stage) }),
        )
        .await;

        let (verb, path, headers) = row.inspected.matching_call(row.stage);
        let refused = edge.invoke(&api, verb, &path, &headers).await;
        assert_framed(row.case, &refused, row.status, content);
        assert_eq!(
            refused.header("content-type"),
            Some(row.media_type),
            "case {:?}: the content is served under the media type its ContentType declares, \
             got {:?}",
            row.case,
            refused.header("content-type")
        );
    }
}
