// SPDX-License-Identifier: CC0-1.0

//! What ONE `SendBulkEmail` entry's own result reports, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so routing, deserialization, the handler and serialization are all
//! exercised, and every switch a case throws is thrown through the API that writes it
//! (`PutConfigurationSetSendingOptions`).
//!
//! The rules these cases pin:
//!
//! * `SendBulkEmail` answers one `BulkEmailEntryResult` per entry, so a condition that stops
//!   ONE MESSAGE occupies that entry's slot — its `BulkEmailStatus`, the `Error` describing
//!   it and no `MessageId` — while the entries the same call could send are sent. The
//!   configuration set's own sending switch is such a condition: `BulkEmailStatus` carries
//!   `CONFIGURATION_SET_SENDING_PAUSED` for it, so a call through a paused set is answered
//!   HTTP 200 with that status per entry rather than refused, a sibling set still delivers,
//!   and the set delivers again once its switch is back on.
//! * An entry whose own `ReplacementTemplateData` is no set of key-value pairs is
//!   `INVALID_PARAMETER` with the sentence a per-entry slot states for it, beside a sibling
//!   entry that is sent.
//! * A stopped entry leaves the account exactly as it was: no message in the outbound log and
//!   nothing charged against the 24-hour quota for it.
//!
//! The tables span what the rules generalise over: the number of entries a call carries, how
//! an entry can be stopped (a paused set, its own malformed values, its own empty
//! destination), and whether the set a call names is the paused one, a sibling, or none at
//! all.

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

/// The two configuration sets: one switched off, one left sending.
const PAUSED_SET: &str = "paused-set";
const RUNNING_SET: &str = "running-set";

/// `BulkEmailStatus`'s value for an entry stopped by the set's own sending switch.
const PAUSED_STATUS: &str = "CONFIGURATION_SET_SENDING_PAUSED";

/// One answered request: the status and the parsed body. Every case here is answered 200,
/// with what became of each entry inside the body, so no error shape is read.
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// The message an unexpected error carried, which is what a failed assertion reports.
    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The `(Status, MessageId, Error)` of every `BulkEmailEntryResults` entry, in the order
    /// reported. An absent member reads as the empty string.
    fn results(&self) -> Vec<(String, String, String)> {
        self.body
            .get("BulkEmailEntryResults")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        let member = |name: &str| {
                            row.get(name)
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string()
                        };
                        (member("Status"), member("MessageId"), member("Error"))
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
        // These cases are about what one entry's result reports, not about the sandbox's
        // destination gate (`send_sandbox_destination_gate.rs`).
        crate::send_sandbox_destination_gate::given_production_access(&engine);
        Self { engine, router }
    }

    /// One call, signed for [`HOME`].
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
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }

    async fn send_bulk(&self, body: Value) -> Reply {
        self.call("POST", "/v2/email/outbound-bulk-emails", Some(body))
            .await
    }

    async fn set_configuration_set_sending(&self, name: &str, enabled: bool) -> Reply {
        self.call(
            "PUT",
            &format!("/v2/email/configuration-sets/{name}/sending"),
            Some(json!({"SendingEnabled": enabled})),
        )
        .await
    }

    /// What the account's 24-hour counter has been charged.
    async fn charged(&self) -> f64 {
        self.call("GET", "/v2/email/account", None)
            .await
            .body
            .pointer("/SendQuota/SentLast24Hours")
            .and_then(Value::as_f64)
            .unwrap_or_default()
    }

    /// How many messages the account's outbound log holds.
    fn logged_messages(&self) -> usize {
        self.engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>()
            .lock()
            .sent_messages
            .len()
    }

    /// Bring every identity's verification transition into the past.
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

/// A service holding the verified sending domain, the stored template and both configuration
/// sets, with [`PAUSED_SET`] switched off.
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
    for name in [PAUSED_SET, RUNNING_SET] {
        let created = ses
            .call(
                "POST",
                "/v2/email/configuration-sets",
                Some(json!({"ConfigurationSetName": name})),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "the set {name} must be created first, got {} {:?}",
            created.status, created.body
        );
    }
    let paused = ses.set_configuration_set_sending(PAUSED_SET, false).await;
    assert_eq!(
        paused.status, 200,
        "the set {PAUSED_SET} must be switched off, got {} {:?}",
        paused.status, paused.body
    );
    ses
}

/// The sentence an entry stopped by the set's own sending switch reports.
fn paused_sentence(name: &str) -> String {
    format!("Sending is paused for configuration set {name}")
}

/// One `BulkEmailEntries` entry addressing `to`.
fn entry(to: &str) -> Value {
    json!({"Destination": {"ToAddresses": [to]}})
}

/// A bulk send of `entries` through the set `set` names, when it names one.
fn request(set: Option<&str>, entries: Vec<Value>) -> Value {
    let mut body = json!({
        "FromEmailAddress": SENDER,
        "DefaultContent": {"Template": {"TemplateName": TEMPLATE, "TemplateData": DATA}},
        "BulkEmailEntries": entries,
    });
    if let Some(set) = set {
        body["ConfigurationSetName"] = json!(set);
    }
    body
}

#[tokio::test]
async fn an_entry_sent_with_a_paused_set_reports_that_in_its_own_result() {
    // The rows span the number of entries one call carries: the set's switch stops each
    // message of the call, so every entry reports it and none is sent.
    for entries in [1_usize, 2, 3] {
        let case = format!("{entries} entries through the paused set");
        let ses = seeded().await;
        let reply = ses
            .send_bulk(request(
                Some(PAUSED_SET),
                (0..entries)
                    .map(|index| entry(&format!("reader-{index}@recipient.example")))
                    .collect(),
            ))
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: a paused set is reported per entry rather than refusing the call, \
             got {} {:?} ({})",
            reply.status,
            reply.body,
            reply.message()
        );
        let results = reply.results();
        assert_eq!(
            results.len(),
            entries,
            "case {case:?}: expected one result per entry, got {results:?}"
        );
        for (index, result) in results.iter().enumerate() {
            assert_eq!(
                (result.0.as_str(), result.2.as_str()),
                (PAUSED_STATUS, paused_sentence(PAUSED_SET).as_str()),
                "case {case:?}: expected entry {index} to report the paused set, got {result:?}"
            );
            assert!(
                result.1.is_empty(),
                "case {case:?}: an entry nothing was sent for carries no MessageId, got \
                 {result:?}"
            );
        }
        assert_eq!(
            ses.logged_messages(),
            0,
            "case {case:?}: nothing was sent, so the outbound log stays empty, got {}",
            ses.logged_messages()
        );
        let charged = ses.charged().await;
        assert_eq!(
            charged, 0.0,
            "case {case:?}: nothing was sent, so nothing is charged, got {charged}"
        );
    }
}

#[tokio::test]
async fn the_pause_stops_the_messages_of_that_set_alone_and_only_while_it_is_off() {
    let ses = seeded().await;

    // A sibling set, and a call naming no set at all, still deliver while the other set is
    // paused.
    for (case, set) in [
        ("a sibling set", Some(RUNNING_SET)),
        ("no set at all", None),
    ] {
        let reply = ses
            .send_bulk(request(set, vec![entry("reader@recipient.example")]))
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected the send to be served, got {} {:?} ({})",
            reply.status,
            reply.body,
            reply.message()
        );
        let results = reply.results();
        assert_eq!(
            results.len(),
            1,
            "case {case:?}: expected one result, got {results:?}"
        );
        assert_eq!(
            results[0].0, "SUCCESS",
            "case {case:?}: expected the entry to be sent, got {:?}",
            results[0]
        );
        assert!(
            !results[0].1.is_empty(),
            "case {case:?}: expected the sent entry to answer a MessageId, got {:?}",
            results[0]
        );
    }

    // Switched back on, the same set delivers again.
    let restored = ses.set_configuration_set_sending(PAUSED_SET, true).await;
    assert_eq!(
        restored.status, 200,
        "case \"restored\": expected the set's sending to be switched on, got {} {:?}",
        restored.status, restored.body
    );
    let reply = ses
        .send_bulk(request(
            Some(PAUSED_SET),
            vec![entry("reader@recipient.example")],
        ))
        .await;
    let results = reply.results();
    assert_eq!(
        (reply.status, results.len()),
        (200, 1),
        "case \"restored\": expected one accepted result, got {} {:?}",
        reply.status,
        reply.body
    );
    assert_eq!(
        results[0].0, "SUCCESS",
        "case \"restored\": expected the restored set to send the entry, got {:?}",
        results[0]
    );
    assert!(
        !results[0].1.is_empty(),
        "case \"restored\": expected the sent entry to answer a MessageId, got {:?}",
        results[0]
    );
}

#[tokio::test]
async fn each_entry_of_one_call_reports_what_stopped_it_beside_the_entries_that_were_sent() {
    /// One row: the entry to put beside two well-formed ones, the set the call names, and
    /// the `(Status, Error)` that entry's slot must carry.
    struct Row {
        case: &'static str,
        set: Option<&'static str>,
        entry: fn() -> Value,
        status: &'static str,
        error: fn() -> String,
        /// Whether the entries beside it are sent: the paused set stops those too.
        siblings_sent: bool,
    }

    // The rows span how an entry can be stopped: by the set its message would have been sent
    // with, by its own replacement values, and by its own destination.
    let rows: &[Row] = &[
        Row {
            case: "replacement data that is a JSON list",
            set: Some(RUNNING_SET),
            entry: || {
                json!({
                    "Destination": {"ToAddresses": ["listy@recipient.example"]},
                    "ReplacementEmailContent": {"ReplacementTemplate": {
                        "ReplacementTemplateData": "[1,2]",
                    }},
                })
            },
            status: "INVALID_PARAMETER",
            error: || "The template data is invalid".to_string(),
            siblings_sent: true,
        },
        Row {
            case: "replacement data that is no JSON at all",
            set: None,
            entry: || {
                json!({
                    "Destination": {"ToAddresses": ["texty@recipient.example"]},
                    "ReplacementEmailContent": {"ReplacementTemplate": {
                        "ReplacementTemplateData": "name=Ada",
                    }},
                })
            },
            status: "INVALID_PARAMETER",
            error: || "The template data is invalid".to_string(),
            siblings_sent: true,
        },
        Row {
            case: "replacement data that is a JSON scalar",
            set: Some(RUNNING_SET),
            entry: || {
                json!({
                    "Destination": {"ToAddresses": ["scalar@recipient.example"]},
                    "ReplacementEmailContent": {"ReplacementTemplate": {
                        "ReplacementTemplateData": "42",
                    }},
                })
            },
            status: "INVALID_PARAMETER",
            error: || "The template data is invalid".to_string(),
            siblings_sent: true,
        },
        Row {
            case: "a destination addressing nobody",
            set: Some(RUNNING_SET),
            entry: || json!({"Destination": {}}),
            status: "INVALID_PARAMETER",
            error: || "Destination cannot be empty".to_string(),
            siblings_sent: true,
        },
        Row {
            case: "a well-formed entry sent with a paused set",
            set: Some(PAUSED_SET),
            entry: || entry("paused@recipient.example"),
            status: PAUSED_STATUS,
            error: || paused_sentence(PAUSED_SET),
            siblings_sent: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let ses = seeded().await;
        let reply = ses
            .send_bulk(request(
                row.set,
                vec![
                    entry("before@recipient.example"),
                    (row.entry)(),
                    entry("after@recipient.example"),
                ],
            ))
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected HTTP 200 with a result per entry, got {} {:?} ({})",
            reply.status,
            reply.body,
            reply.message()
        );
        let results = reply.results();
        assert_eq!(
            results.len(),
            3,
            "case {case:?}: expected one result per entry, got {results:?}"
        );
        assert_eq!(
            (results[1].0.as_str(), results[1].2.as_str()),
            (row.status, (row.error)().as_str()),
            "case {case:?}: expected the stopped entry to report what stopped it, got {:?}",
            results[1]
        );
        assert!(
            results[1].1.is_empty(),
            "case {case:?}: a stopped entry carries no MessageId, got {:?}",
            results[1]
        );
        for index in [0, 2] {
            if row.siblings_sent {
                assert_eq!(
                    results[index].0, "SUCCESS",
                    "case {case:?}: expected entry {index} to be sent, got {:?}",
                    results[index]
                );
                assert!(
                    !results[index].1.is_empty(),
                    "case {case:?}: expected entry {index} to answer a MessageId, got {:?}",
                    results[index]
                );
            } else {
                assert_eq!(
                    results[index].0, row.status,
                    "case {case:?}: expected entry {index} to be stopped by the same \
                     condition, got {:?}",
                    results[index]
                );
            }
        }
        let expected_logged = if row.siblings_sent { 2 } else { 0 };
        assert_eq!(
            ses.logged_messages(),
            expected_logged,
            "case {case:?}: expected {expected_logged} messages in the outbound log, got {}",
            ses.logged_messages()
        );
    }
}
