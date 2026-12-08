// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH sentence the content plane refuses an `uploadId` with, driven
//! over HTTP through the same router the production emulator mounts.
//!
//! The rule under test: an upload pointer is scoped to the knowledge base it was started
//! under, and a content-plane call naming one judges that scope from the pointer itself, so
//! the modelled `ValidationException` (HTTP 400) carries one fixed sentence when this
//! endpoint holds the pointer under a DIFFERENT knowledge base than the route addresses and
//! another when it holds no live pointer for the id at all (never issued, or expired); the
//! error carries no sub-code, so the sentence is the only thing a caller can branch on.
//! Either refusal stores nothing: the addressed knowledge base gains no content and the
//! addressed content keeps its revision and its served asset.
//!
//! The assertions are made over a TABLE spanning both operations that take a pointer, both
//! directions between two knowledge bases, both ways a pointer can fail to be live, and the
//! form and size of the id — the recorded request is one row of it.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_wisdom_wisdomservice::{state, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite is signed for.
const REGION: &str = "us-west-2";

/// The endpoint host those requests address.
const ENDPOINT_HOST: &str = "wisdom.us-west-2.amazonaws.com";

/// The routing key this service answers under (`src/service.rs`'s `OWN_REGISTRATION_KEY`).
const ROUTE_KEY: &str = "com-amazonaws-wisdom-wisdomservice";

/// A UUID no mint of this service ever hands out, in the form the endpoint's own receipts
/// take.
const ABSENT_UUID: &str = "00000000-0000-0000-0000-000000000000";

/// The only `KnowledgeBaseType` a content may be uploaded into, which `CreateContent`'s own
/// documentation states ("You can only upload content to a knowledge base of type CUSTOM").
const TYPE_CUSTOM: &str = "CUSTOM";

/// A media type this endpoint takes an upload of.
const TYPE_TEXT: &str = "text/plain";

/// The published maximum of `UploadId`, the target of every `uploadId` member
/// (`smithy_query(query="operation",operation="CreateContent")`: `uploadId` -> `UploadId`,
/// `@length{min:1,max:1200}`), so the table reaches that bound as well as the short
/// spellings.
const UPLOAD_ID_MAX_LENGTH: usize = 1200;

/// The sentence a pointer this endpoint holds NO live upload for is refused with, written
/// out here rather than imported from the implementation so the assertions pin the wire text.
const MESSAGE_INVALID_UPLOAD_ID: &str = "Invalid uploadId";

/// The sentence a pointer this endpoint holds under ANOTHER knowledge base is refused with.
const MESSAGE_UPLOAD_ID_OF_ANOTHER_KNOWLEDGE_BASE: &str = "Invalid Upload Id";

/// One wire answer, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_type: String,
    body: Value,
}

impl Reply {
    fn string(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The error code a client branches on: the `x-amzn-errortype` header, falling back to
    /// the body's `__type` for a protocol that carries it only there.
    fn code(&self) -> String {
        if self.error_type.is_empty() {
            self.string("/__type")
        } else {
            self.error_type.clone()
        }
    }

    fn message(&self) -> String {
        self.string("/message")
    }
}

/// An emulator with just this service mounted on a fresh engine, driven in-process through
/// the production router.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not what these tests are about; the router still routes by the
        // SigV4 credential scope below, which is also where an ARN's region comes from.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// One signed call of this endpoint, built the way an SDK builds it.
    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> Reply {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{ROUTE_KEY}/aws4_request, \
             SignedHeaders=host, Signature=not-verified-in-this-suite"
        );
        let builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{ENDPOINT_HOST}{uri}"))
            .header("host", ENDPOINT_HOST)
            .header("authorization", authorization);
        let request = match &body {
            Some(value) => builder
                .header("content-type", "application/json")
                .body(Bytes::from(
                    serde_json::to_vec(value).expect("serialize body"),
                ))
                .expect("build request"),
            None => builder.body(Bytes::new()).expect("build request"),
        };
        self.dispatch(request).await
    }

    /// Follow a URL this service handed out exactly as a client does: `method` against the
    /// absolute URL, with NO credential of any kind.
    async fn follow(&self, method: &str, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Reply {
        let mut builder = http::Request::builder().method(method).uri(url);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(Bytes::copy_from_slice(body))
            .expect("build request");
        self.dispatch(request).await
    }

    async fn dispatch(&self, request: http::Request<Bytes>) -> Reply {
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                // A non-JSON body is an asset the plane served: keep the bytes so an
                // assertion can compare what a client reads.
                json!({ "assetBody": String::from_utf8_lossy(&bytes) })
            })
        };
        Reply {
            status,
            error_type,
            body,
        }
    }

    /// A `CUSTOM` knowledge base, as its create persisted it.
    async fn knowledge_base(&self, name: &str) -> String {
        let reply = self
            .send(
                "POST",
                "/knowledgeBases",
                Some(json!({ "name": name, "knowledgeBaseType": TYPE_CUSTOM })),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case \"knowledge base {name}\": expected HTTP 200, got {} with {}",
            reply.status, reply.body
        );
        reply.string("/knowledgeBase/knowledgeBaseId")
    }

    /// Start an upload under `knowledge_base_id` and write `asset` through the URL it hands
    /// out, so the `uploadId` names bytes this store holds.
    async fn written_upload(&self, knowledge_base_id: &str, asset: &[u8]) -> String {
        let reply = self
            .send(
                "POST",
                &format!("/knowledgeBases/{knowledge_base_id}/upload"),
                Some(json!({ "contentType": TYPE_TEXT })),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case \"upload under {knowledge_base_id}\": expected HTTP 200, got {} with {}",
            reply.status, reply.body
        );
        let upload_id = reply.string("/uploadId");
        let put = self
            .follow("PUT", &reply.string("/url"), &[("content-type", TYPE_TEXT)], asset)
            .await;
        assert_eq!(
            put.status, 200,
            "case \"PUT the asset of {upload_id}\": expected HTTP 200, got {} with {}",
            put.status, put.body
        );
        upload_id
    }

    async fn create_content(&self, knowledge_base_id: &str, name: &str, upload_id: &str) -> Reply {
        self.send(
            "POST",
            &format!("/knowledgeBases/{knowledge_base_id}/contents"),
            Some(json!({ "name": name, "uploadId": upload_id })),
        )
        .await
    }

    async fn update_content(&self, knowledge_base_id: &str, content_id: &str, upload_id: &str) -> Reply {
        self.send(
            "POST",
            &format!("/knowledgeBases/{knowledge_base_id}/contents/{content_id}"),
            Some(json!({ "uploadId": upload_id })),
        )
        .await
    }

    /// A content created from a live pointer of its own knowledge base: the accepted path,
    /// which is what makes the refusals below meaningful.
    async fn content(&self, knowledge_base_id: &str, name: &str, asset: &[u8]) -> String {
        let upload = self.written_upload(knowledge_base_id, asset).await;
        let created = self.create_content(knowledge_base_id, name, &upload).await;
        assert_eq!(
            created.status, 200,
            "case \"content {name} from a live pointer of its own knowledge base\": expected \
             HTTP 200, got {} with {}",
            created.status, created.body
        );
        created.string("/content/contentId")
    }

    /// The revision one content carries and the bytes its published URL serves, which is
    /// what a refusal must leave untouched.
    async fn revision_and_asset(&self, knowledge_base_id: &str, content_id: &str) -> (String, String) {
        let read = self
            .send(
                "GET",
                &format!("/knowledgeBases/{knowledge_base_id}/contents/{content_id}"),
                None,
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case \"read {content_id}\": expected HTTP 200, got {} with {}",
            read.status, read.body
        );
        let served = self
            .follow("GET", &read.string("/content/url"), &[], b"")
            .await;
        assert_eq!(
            served.status, 200,
            "case \"read the asset of {content_id}\": expected HTTP 200, got {} with {}",
            served.status, served.body
        );
        (
            read.string("/content/revisionId"),
            served.string("/assetBody"),
        )
    }

    /// How many contents one knowledge base holds, so a refusal can be shown to have stored
    /// nothing.
    async fn content_count(&self, knowledge_base_id: &str) -> usize {
        let listed = self
            .send(
                "GET",
                &format!("/knowledgeBases/{knowledge_base_id}/contents"),
                None,
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "case \"list the contents of {knowledge_base_id}\": expected HTTP 200, got {} with {}",
            listed.status, listed.body
        );
        listed
            .body
            .pointer("/contentSummaries")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default()
    }

    /// Backdate one upload's expiry through the state seam, so the "the URL is no longer
    /// usable" condition is reachable without waiting out the published window.
    fn expire_upload(&self, upload_id: &str) {
        let store = state::service_state(&*self.engine).expect("the service state");
        let mut store = store.lock();
        let upload = store
            .content_upload_mut(upload_id)
            .expect("the upload just started");
        upload.url_expiry = SystemTime::now() - Duration::from_secs(1);
    }
}

/// One row of the table: the condition, which knowledge base the call addresses, which
/// content `UpdateContent` is aimed at, the `uploadId` the call names and the sentence the
/// condition is worded with.
struct Row {
    case: &'static str,
    knowledge_base_id: String,
    content_id: String,
    upload_id: String,
    message: &'static str,
}

/// RULE: a live upload pointer this endpoint holds under a knowledge base OTHER than the one
/// the route addresses is refused with its own fixed sentence, while a pointer the endpoint
/// holds no live upload for at all keeps the sentence for that condition — over both
/// operations that take a pointer, in both directions between two knowledge bases — and
/// neither refusal stores anything.
#[tokio::test]
async fn the_sentence_tells_a_foreign_pointer_from_one_that_is_not_live() {
    let emulator = Emulator::new();
    let home = emulator.knowledge_base("sentence-home").await;
    let elsewhere = emulator.knowledge_base("sentence-elsewhere").await;

    let home_content = emulator.content(&home, "home-article", b"the home asset").await;
    let elsewhere_content = emulator
        .content(&elsewhere, "elsewhere-article", b"the other asset")
        .await;

    // A live pointer of each knowledge base, so the table can name each one from the other
    // side as well, plus one whose URL has expired and one of another knowledge base whose
    // URL has expired too.
    let home_pointer = emulator.written_upload(&home, b"home's unfinalized asset").await;
    let elsewhere_pointer = emulator
        .written_upload(&elsewhere, b"elsewhere's unfinalized asset")
        .await;
    let expired_home_pointer = emulator.written_upload(&home, b"too late").await;
    emulator.expire_upload(&expired_home_pointer);
    let expired_foreign_pointer = emulator.written_upload(&elsewhere, b"also too late").await;
    emulator.expire_upload(&expired_foreign_pointer);

    let before_home = emulator.revision_and_asset(&home, &home_content).await;
    let before_elsewhere = emulator
        .revision_and_asset(&elsewhere, &elsewhere_content)
        .await;
    let counts_before = (
        emulator.content_count(&home).await,
        emulator.content_count(&elsewhere).await,
    );

    let rows = vec![
        Row {
            case: "another knowledge base's live pointer, named by this one",
            knowledge_base_id: home.clone(),
            content_id: home_content.clone(),
            upload_id: elsewhere_pointer.clone(),
            message: MESSAGE_UPLOAD_ID_OF_ANOTHER_KNOWLEDGE_BASE,
        },
        Row {
            // The same condition from the other side: the sentence is about the pointer's
            // scope, not about which knowledge base was created first.
            case: "this knowledge base's live pointer, named by the other one",
            knowledge_base_id: elsewhere.clone(),
            content_id: elsewhere_content.clone(),
            upload_id: home_pointer.clone(),
            message: MESSAGE_UPLOAD_ID_OF_ANOTHER_KNOWLEDGE_BASE,
        },
        Row {
            // Scope is a property of the pointer itself, so it is judged before the
            // pointer's lifetime is.
            case: "another knowledge base's pointer whose URL has expired",
            knowledge_base_id: home.clone(),
            content_id: home_content.clone(),
            upload_id: expired_foreign_pointer.clone(),
            message: MESSAGE_UPLOAD_ID_OF_ANOTHER_KNOWLEDGE_BASE,
        },
        Row {
            case: "a pointer of this knowledge base whose URL has expired",
            knowledge_base_id: home.clone(),
            content_id: home_content.clone(),
            upload_id: expired_home_pointer.clone(),
            message: MESSAGE_INVALID_UPLOAD_ID,
        },
        Row {
            case: "a pointer no start ever issued, in the form this endpoint mints",
            knowledge_base_id: home.clone(),
            content_id: home_content.clone(),
            upload_id: ABSENT_UUID.to_string(),
            message: MESSAGE_INVALID_UPLOAD_ID,
        },
        Row {
            case: "a pointer no start ever issued, at the member's maximum length",
            knowledge_base_id: elsewhere.clone(),
            content_id: elsewhere_content.clone(),
            upload_id: "u".repeat(UPLOAD_ID_MAX_LENGTH),
            message: MESSAGE_INVALID_UPLOAD_ID,
        },
    ];

    for row in &rows {
        for operation in ["CreateContent", "UpdateContent"] {
            let case = format!("{} ({operation})", row.case);
            let refused = match operation {
                "CreateContent" => {
                    emulator
                        .create_content(
                            &row.knowledge_base_id,
                            &format!("content-for-{}", row.case),
                            &row.upload_id,
                        )
                        .await
                }
                _ => {
                    emulator
                        .update_content(&row.knowledge_base_id, &row.content_id, &row.upload_id)
                        .await
                }
            };
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected HTTP 400, got {} with {}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.code(),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {:?} with {}",
                refused.code(),
                refused.body
            );
            assert_eq!(
                refused.message(),
                row.message,
                "case {case:?}: expected {:?}, got {:?}",
                row.message,
                refused.message()
            );
            // The sentence is fixed text: nothing of the request reaches it.
            assert!(
                !refused.message().contains(row.upload_id.as_str())
                    && !refused.message().contains(row.knowledge_base_id.as_str()),
                "case {case:?}: expected a sentence carrying nothing of the request, got {:?}",
                refused.message()
            );
        }
    }

    // No refusal wrote anything: both contents keep their revision and their served asset,
    // and neither knowledge base gained a content.
    let after_home = emulator.revision_and_asset(&home, &home_content).await;
    let after_elsewhere = emulator
        .revision_and_asset(&elsewhere, &elsewhere_content)
        .await;
    assert_eq!(
        (after_home, after_elsewhere),
        (before_home, before_elsewhere),
        "case \"the refused calls changed a content\": expected every revision and asset to \
         survive the refusals"
    );
    let counts_after = (
        emulator.content_count(&home).await,
        emulator.content_count(&elsewhere).await,
    );
    assert_eq!(
        counts_after, counts_before,
        "case \"the refused calls stored a content\": expected {counts_before:?} contents, got \
         {counts_after:?}"
    );

    // The pointers the refusals named are still live for their OWN knowledge base: a refusal
    // of the wrong scope consumes nothing.
    for (case, knowledge_base_id, upload_id) in [
        ("home's pointer, in home", &home, &home_pointer),
        (
            "elsewhere's pointer, in elsewhere",
            &elsewhere,
            &elsewhere_pointer,
        ),
    ] {
        let accepted = emulator
            .create_content(knowledge_base_id, &format!("accepted-{case}"), upload_id)
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {}",
            accepted.status, accepted.body
        );
    }
}
