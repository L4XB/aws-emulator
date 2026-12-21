// SPDX-License-Identifier: CC0-1.0

//! The message header fields a send may not state for itself, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so routing, deserialization, the handler and serialization are all
//! exercised.
//!
//! The rules these cases pin:
//!
//! * `Template$Headers` and `BulkEmailEntry$ReplacementHeaders` are "the list of message
//!   headers that will be added to the email message", so a header naming a field the service
//!   writes ITSELF cannot be among them: the request already states that field through its
//!   own member — the originator, recipient and subject fields the send's members state and
//!   the MIME fields an `Attachment`'s members state
//!   (`smithy_query(query="shape",shape="Attachment")`) — or the service stamps it on the
//!   document it assembles. Such a request is refused `BadRequestException` (HTTP 400) in the
//!   sentence naming that header as the request spelled it.
//! * A header field name "is case-insensitive" (RFC 5322), so the refusal does not depend on
//!   the case the request wrote the name in, and it names the FIRST such header in request
//!   order.
//! * The same reading applies wherever a request states headers — a bulk send's default
//!   template headers and each entry's replacement headers, and a single send's own content
//!   headers — and a request naming only headers of the CALLER's own sends every message.
//!
//! The table spans what the rule generalises over: the field named (one of each class the
//! rule covers), the case it is written in, WHERE it sits (the default template headers and
//! one entry's replacement headers), and both send operations.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::ComAmazonawsSesv2SimpleemailserviceV2State;
use service_com_amazonaws_sesv2_simpleemailservice_v2::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const HOME: &str = "us-east-1";

/// The verified sender and the domain identity that authorises it.
const SENDER: &str = "sender@senders.example.com";
const SENDER_DOMAIN: &str = "senders.example.com";

/// The stored template every call renders, and the values it is rendered with.
const TEMPLATE: &str = "receipt";
const DATA: &str = "{\"name\":\"Ada\"}";

/// The recipient every call addresses.
const RECIPIENT: &str = "reader@recipient.example";

/// One answered request.
struct Reply {
    status: u16,
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    fn error_code(&self) -> String {
        let raw = self
            .error_type
            .as_deref()
            .or_else(|| self.body.get("__type").and_then(Value::as_str))
            .unwrap_or_default();
        let name = raw.split('#').next_back().unwrap_or(raw);
        name.split(':').next().unwrap_or(name).to_string()
    }

    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The `Status` of every `BulkEmailEntryResults` entry, in the order reported.
    fn statuses(&self) -> Vec<String> {
        self.body
            .get("BulkEmailEntryResults")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        row.get("Status")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The emulated service behind its router, plus the shared engine.
struct Ses {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Ses {
    fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise handler behaviour, not SigV4.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // These cases are about the headers a request states, not about the sandbox's
        // destination gate (`send_sandbox_destination_gate.rs`).
        crate::send_sandbox_destination_gate::given_production_access(&engine);
        Self { engine, router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://email.{HOME}.amazonaws.com{path}"))
            .header("host", format!("email.{HOME}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIAEMULATOR0000000/20260101/{HOME}/ses/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(payload)
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_type,
            body,
        }
    }

    async fn send(&self, body: Value) -> Reply {
        self.call("POST", "/v2/email/outbound-emails", Some(body))
            .await
    }

    async fn send_bulk(&self, body: Value) -> Reply {
        self.call("POST", "/v2/email/outbound-bulk-emails", Some(body))
            .await
    }

    fn settle_identities(&self) {
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let mut store = state.lock();
        let past = SystemTime::now()
            .checked_sub(Duration::from_secs(1))
            .expect("an instant before now");
        for record in store.identities.values_mut() {
            record.verification_due_at = past;
        }
        store.settle(SystemTime::now());
    }
}

/// A service holding the verified sending domain and the stored template.
async fn seeded() -> Ses {
    let ses = Ses::new();
    let identity = ses
        .call(
            "POST",
            "/v2/email/identities",
            Some(json!({"EmailIdentity": SENDER_DOMAIN})),
        )
        .await;
    assert_eq!(
        identity.status, 200,
        "the sending domain must be created first, got {} {:?}",
        identity.status, identity.body
    );
    ses.settle_identities();
    let template = ses
        .call(
            "POST",
            "/v2/email/templates",
            Some(json!({
                "TemplateName": TEMPLATE,
                "TemplateContent": {"Subject": "Your receipt, {{name}}", "Text": "Thanks."},
            })),
        )
        .await;
    assert_eq!(
        template.status, 200,
        "the template must be created first, got {} {:?}",
        template.status, template.body
    );
    ses
}

/// The sentence a request stating a header the service writes itself is refused with: fixed
/// text around the header's name, as the request spelled it.
fn unsupported(name: &str) -> String {
    format!("Header <{name}> is not supported")
}

/// A bulk send through the stored template, with `default_headers` on the template and
/// `entry_headers` on its one entry.
fn bulk(default_headers: Value, entry_headers: Value) -> Value {
    let mut template = json!({"TemplateName": TEMPLATE, "TemplateData": DATA});
    if !default_headers.as_array().is_some_and(Vec::is_empty) {
        template["Headers"] = default_headers;
    }
    let mut entry = json!({"Destination": {"ToAddresses": [RECIPIENT]}});
    if !entry_headers.as_array().is_some_and(Vec::is_empty) {
        entry["ReplacementHeaders"] = entry_headers;
    }
    json!({
        "FromEmailAddress": SENDER,
        "DefaultContent": {"Template": template},
        "BulkEmailEntries": [entry],
    })
}

/// One header, as a request states it.
fn header(name: &str) -> Value {
    json!({"Name": name, "Value": "stated by the caller"})
}

/// Every field the rule covers, in a spelling a caller might write it in. Each one is a field
/// the send states through its own member or the service stamps itself: the originator,
/// recipient, reply and subject fields; the MIME fields of the document and of a part an
/// `Attachment` describes (`ContentDisposition`, `ContentId`, `ContentTransferEncoding`,
/// `ContentType`, `ContentDescription` —
/// `smithy_query(query="shape",shape="Attachment")`); the origination date and message
/// identifier; the bounce address; the signature; and the trace field. The lower-cased rows
/// are the case-insensitivity of a header field name.
const RESERVED_FIELDS: &[&str] = &[
    "From",
    "from",
    "To",
    "Cc",
    "Bcc",
    "Reply-To",
    "Subject",
    "Date",
    "date",
    "Message-ID",
    "MIME-Version",
    "Content-Type",
    "content-type",
    "Content-Disposition",
    "Content-ID",
    "Content-Transfer-Encoding",
    "Content-Description",
    "DKIM-Signature",
    "Received",
    "Return-Path",
    "Sender",
];

#[tokio::test]
async fn a_bulk_send_naming_a_field_the_service_writes_itself_is_refused_naming_that_header() {
    let ses = seeded().await;
    for field in RESERVED_FIELDS {
        for (where_stated, body) in [
            (
                "the default template headers",
                bulk(json!([header(field)]), json!([])),
            ),
            (
                "one entry's replacement headers",
                bulk(json!([]), json!([header(field)])),
            ),
            (
                "the default headers, after a header of the caller's own",
                bulk(
                    json!([header("X-Campaign"), header(field)]),
                    json!([]),
                ),
            ),
        ] {
            let case = format!("{field:?} on {where_stated}");
            let reply = ses.send_bulk(body).await;
            assert_eq!(
                (reply.status, reply.error_code().as_str()),
                (400, "BadRequestException"),
                "case {case:?}: expected 400 BadRequestException, got {} {:?}",
                reply.status,
                reply.body
            );
            assert_eq!(
                reply.message(),
                unsupported(field),
                "case {case:?}: expected the refusal to name the header as supplied, got {:?}",
                reply.message()
            );
        }
    }
}

#[tokio::test]
async fn the_refusal_names_the_first_such_header_the_request_lists() {
    let ses = seeded().await;
    // Two fields the service writes itself in one list: the refusal names the one the request
    // listed first, whichever order it chose.
    for (case, names, expected) in [
        ("Reply-To before Date", ["Reply-To", "Date"], "Reply-To"),
        ("Date before Reply-To", ["Date", "Reply-To"], "Date"),
        ("To before From", ["To", "From"], "To"),
    ] {
        let reply = ses
            .send_bulk(bulk(
                json!([header(names[0]), header(names[1])]),
                json!([]),
            ))
            .await;
        assert_eq!(
            (reply.status, reply.error_code(), reply.message()),
            (400, "BadRequestException".to_string(), unsupported(expected)),
            "case {case:?}: expected the first such header to be named, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}

#[tokio::test]
async fn headers_of_the_callers_own_let_every_entry_through() {
    let ses = seeded().await;
    // The counter-case: names outside the set the service writes, including ones that only
    // start like a field it does. Stated in both places at once, so neither reading refuses
    // them.
    let reply = ses
        .send_bulk(bulk(
            json!([header("X-Notice-Batch"), header("From-Us")]),
            json!([header("X-Notice-Entry"), header("In-Reply-To")]),
        ))
        .await;
    assert_eq!(
        reply.status, 200,
        "case \"headers of the caller's own\": expected the send to be served, got {} {:?} ({})",
        reply.status,
        reply.body,
        reply.message()
    );
    assert_eq!(
        reply.statuses(),
        vec!["SUCCESS".to_string()],
        "case \"headers of the caller's own\": expected the entry to be sent, got {:?}",
        reply.body
    );
}

#[tokio::test]
async fn a_single_send_reads_its_own_content_headers_the_same_way() {
    let ses = seeded().await;
    // The rule is the send path's, not the bulk path's: the same fields are refused on a
    // single send's simple and templated content alike, and a caller's own header is served.
    for field in RESERVED_FIELDS {
        for (form, mut content) in [
            (
                "a simple message",
                json!({"Simple": {
                    "Subject": {"Data": "hello"},
                    "Body": {"Text": {"Data": "a message"}},
                }}),
            ),
            (
                "a templated message",
                json!({"Template": {"TemplateName": TEMPLATE, "TemplateData": DATA}}),
            ),
        ] {
            let case = format!("{field:?} on {form}");
            let member = if content.get("Simple").is_some() {
                "Simple"
            } else {
                "Template"
            };
            content[member]["Headers"] = json!([header(field)]);
            let reply = ses
                .send(json!({
                    "FromEmailAddress": SENDER,
                    "Destination": {"ToAddresses": [RECIPIENT]},
                    "Content": content,
                }))
                .await;
            assert_eq!(
                (reply.status, reply.error_code(), reply.message()),
                (400, "BadRequestException".to_string(), unsupported(field)),
                "case {case:?}: expected the refusal naming the header, got {} {:?}",
                reply.status,
                reply.body
            );
        }
    }

    let served = ses
        .send(json!({
            "FromEmailAddress": SENDER,
            "Destination": {"ToAddresses": [RECIPIENT]},
            "Content": {"Simple": {
                "Subject": {"Data": "hello"},
                "Body": {"Text": {"Data": "a message"}},
                "Headers": [header("X-Campaign")],
            }},
        }))
        .await;
    assert_eq!(
        served.status, 200,
        "case \"a header of the caller's own\": expected the send to be served, got {} {:?} ({})",
        served.status,
        served.body,
        served.message()
    );
}
