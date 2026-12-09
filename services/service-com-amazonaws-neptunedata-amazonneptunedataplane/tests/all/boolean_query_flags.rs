// SPDX-License-Identifier: CC0-1.0

//! A BOOLEAN this data plane binds to the query string, end to end over HTTP.
//!
//! The rule under test: a request member this service's model types as `Boolean` and binds
//! to the query string (`@httpQuery`) is spelled on the wire as one of two words, so text
//! spelling neither is no boolean at all and the request is refused with HTTP 400 and the
//! operation's modelled `InvalidParameterException`, whose message states that a boolean
//! value is required for that member and names it by its `@httpQuery` name. A member
//! carried in one of the two spellings — or not carried at all — is served exactly as
//! before.
//!
//! The tables below span what the rule generalises over: which operation is called, which
//! of its boolean members carries the value, what the offending text is (a word, the empty
//! value, another case of a legal word, a numeral, padding), how many times the member is
//! repeated, and a parameter of the same name on an operation that does not bind it.
//!
//! Every case goes through the router, so it exercises routing, the query binding, the
//! refusal path and serialization — the same path a client takes.
use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value;
use service_com_amazonaws_neptunedata_amazonneptunedataplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service. `neptune-db` is neptunedata's sigv4
/// signing name, and it is what routes a request to this service.
const SIGNED_FOR_NEPTUNE_DB: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/neptune-db/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The modelled error class a parameter value that is not valid is refused in.
/// Source: smithy_query(query="operation", operation="ListGremlinQueries") — the operation's
/// `InvalidParameterException`, HTTP 400, "Raised when a parameter value is not valid".
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The fixed text of the message a boolean member's unreadable value is refused with; the
/// member's own wire name follows it.
const BOOLEAN_REQUIRED: &str = "Boolean value required for: ";

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`) without its shape namespace, or the empty string on a
    /// success.
    fn error_code(&self) -> &str {
        self.body["__type"]
            .as_str()
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
    }

    fn detailed_message(&self) -> &str {
        self.body["detailedMessage"].as_str().unwrap_or_default()
    }

    /// The member an SDK client surfaces as the error's message.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    fn request_id(&self) -> &str {
        self.body["requestId"].as_str().unwrap_or_default()
    }

    /// The `code` member a client branches on, which carries the error class.
    fn code(&self) -> &str {
        self.body["code"].as_str().unwrap_or_default()
    }
}

/// Call the emulator the way a client does, with no body.
async fn get(router: &MultiServiceRouter, method: &str, uri: &str) -> Answer {
    let request = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "neptune-db.us-east-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_NEPTUNE_DB)
        .body(Bytes::new())
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// Assert `answer` is the modelled refusal of `member`: the status, the error class a client
/// branches on, the message AWS words it with, and the two members every refusal of this
/// plane carries.
fn assert_boolean_required(case: &str, member: &str, answer: &Answer) {
    let expected = format!("{BOOLEAN_REQUIRED}{member}");
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        INVALID_PARAMETER,
        "case {case:?}: expected the error class {INVALID_PARAMETER}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.code(),
        INVALID_PARAMETER,
        "case {case:?}: expected code {INVALID_PARAMETER}, got {:?}",
        answer.code()
    );
    assert_eq!(
        answer.detailed_message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.detailed_message()
    );
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected {expected:?} under message, got {:?}",
        answer.message()
    );
    assert!(
        !answer.request_id().is_empty(),
        "case {case:?}: the refusal must carry a requestId, got {:?}",
        answer.body
    );
}

/// Assert `answer` was served, and carries no refusal at all.
fn assert_served(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200, got {} with body {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "",
        "case {case:?}: expected no refusal, got {:?}",
        answer.body
    );
}

/// The operations of this plane that bind a `Boolean` to the query string, each as the
/// method, path and member name a request carries.
/// Source: smithy_query(query="operation", operation="ListGremlinQueries,ListOpenCypherQueries,
/// ListLoaderJobs,GetLoaderJobStatus,DeleteMLEndpoint,CancelMLDataProcessingJob,
/// CancelMLModelTrainingJob,CancelMLModelTransformJob,CancelOpenCypherQuery") — the `@http`
/// binding of each operation and the `httpQuery` name of each of its `Boolean` members.
const BOOLEAN_QUERY_BINDINGS: &[(&str, &str, &str, &str)] = &[
    (
        "the Gremlin query list",
        "GET",
        "/gremlin/status",
        "includeWaiting",
    ),
    (
        "the openCypher query list",
        "GET",
        "/opencypher/status",
        "includeWaiting",
    ),
    (
        "the loader job list",
        "GET",
        "/loader",
        "includeQueuedLoads",
    ),
    (
        "a loader job status, asked for details",
        "GET",
        "/loader/00000000-0000-0000-0000-000000000000",
        "details",
    ),
    (
        "a loader job status, asked for errors",
        "GET",
        "/loader/00000000-0000-0000-0000-000000000000",
        "errors",
    ),
    (
        "an ML endpoint deletion",
        "DELETE",
        "/ml/endpoints/an-endpoint",
        "clean",
    ),
    (
        "an ML data-processing job cancellation",
        "DELETE",
        "/ml/dataprocessing/a-job",
        "clean",
    ),
    (
        "an ML model-training job cancellation",
        "DELETE",
        "/ml/modeltraining/a-job",
        "clean",
    ),
    (
        "an ML model-transform job cancellation",
        "DELETE",
        "/ml/modeltransform/a-job",
        "clean",
    ),
    (
        "an openCypher query cancellation",
        "DELETE",
        "/opencypher/status/00000000-0000-0000-0000-000000000000",
        "silent",
    ),
];

/// The text a boolean member cannot be read from, spanning what the rule generalises over:
/// a word that is no boolean, the empty value, either legal word in another case, the
/// numerals another wire spells booleans with, and a legal word with whitespace around it
/// (sent as the query encoding of a space).
const UNREADABLE_VALUES: &[(&str, &str)] = &[
    ("a word that is no boolean", "sometimes"),
    ("the empty value", ""),
    ("the legal word in upper case", "TRUE"),
    ("the other legal word in title case", "False"),
    ("the numeral another wire spells true with", "1"),
    ("the numeral another wire spells false with", "0"),
    ("a word of assent", "yes"),
    ("a padded legal word", "%20true"),
    ("a legal word with a trailing space", "true+"),
];

/// EVERY operation that binds a boolean to the query string refuses text spelling no boolean
/// in the modelled class, naming the member the value was required for.
#[tokio::test]
async fn an_unreadable_boolean_is_refused_naming_its_own_member() {
    let router = emulator();
    for (operation, method, path, member) in BOOLEAN_QUERY_BINDINGS {
        for (value_case, value) in UNREADABLE_VALUES {
            let case = format!("{operation} with {member}={value_case}");
            let answer = get(&router, method, &format!("{path}?{member}={value}")).await;
            assert_boolean_required(&case, member, &answer);
        }
    }
}

/// The two spellings the wire admits, and an absent member, are served unchanged — so the
/// rule narrows nothing: only the wording of a refusal that happened anyway has changed.
#[tokio::test]
async fn either_spelling_of_a_boolean_is_served() {
    let router = emulator();
    // The three list operations are the ones that need no resource to exist, so a served
    // answer is a 200 here; the refusals above cover the operations that address one.
    for (operation, path, member) in [
        ("the Gremlin query list", "/gremlin/status", "includeWaiting"),
        (
            "the openCypher query list",
            "/opencypher/status",
            "includeWaiting",
        ),
        ("the loader job list", "/loader", "includeQueuedLoads"),
    ] {
        for value in ["true", "false"] {
            let case = format!("{operation} with {member}={value}");
            let answer = get(&router, "GET", &format!("{path}?{member}={value}")).await;
            assert_served(&case, &answer);
        }
        let answer = get(&router, "GET", path).await;
        assert_served(&format!("{operation} with no {member} at all"), &answer);
    }
}

/// A member bound as a boolean on ONE operation is just another query parameter on an
/// operation that does not bind it, so a value spelling no boolean there refuses nothing.
#[tokio::test]
async fn a_boolean_member_of_another_operation_is_not_judged_here() {
    let router = emulator();
    for (case, path, member) in [
        (
            "the ML cleanup flag on the Gremlin query list",
            "/gremlin/status",
            "clean",
        ),
        (
            "the loader-job flag on the openCypher query list",
            "/opencypher/status",
            "includeQueuedLoads",
        ),
        (
            "the query-list flag on the loader job list",
            "/loader",
            "includeWaiting",
        ),
        (
            "the query-cancellation flag on the Gremlin query list",
            "/gremlin/status",
            "silent",
        ),
    ] {
        let answer = get(&router, "GET", &format!("{path}?{member}=sometimes")).await;
        assert_served(case, &answer);
    }
}

/// A member bound more than once is judged on the occurrence the query binding reads for a
/// member that is not a list — the FIRST — so the verdict here and the value the handler
/// would see never disagree.
#[tokio::test]
async fn a_repeated_member_is_judged_on_its_first_occurrence() {
    let router = emulator();
    let served = get(
        &router,
        "GET",
        "/gremlin/status?includeWaiting=true&includeWaiting=sometimes",
    )
    .await;
    assert_served("a legal first occurrence", &served);

    let refused = get(
        &router,
        "GET",
        "/gremlin/status?includeWaiting=sometimes&includeWaiting=true",
    )
    .await;
    assert_boolean_required("an unreadable first occurrence", "includeWaiting", &refused);
}

/// An operation binding TWO booleans names the one that was unreadable; where both are, the
/// refusal still names one of them, with the same fixed text.
#[tokio::test]
async fn the_refusal_names_the_member_that_was_unreadable() {
    let router = emulator();
    let status = "/loader/00000000-0000-0000-0000-000000000000";
    for (case, query, member) in [
        (
            "details alone is unreadable",
            "details=sometimes&errors=true",
            "details",
        ),
        (
            "errors alone is unreadable",
            "details=true&errors=sometimes",
            "errors",
        ),
        (
            "details is unreadable and errors is absent",
            "details=sometimes",
            "details",
        ),
        (
            "errors is unreadable and details is absent",
            "errors=sometimes",
            "errors",
        ),
    ] {
        let answer = get(&router, "GET", &format!("{status}?{query}")).await;
        assert_boolean_required(case, member, &answer);
    }

    // Both unreadable: the refusal names one of the two members, never a member the
    // request did not bind and never none at all.
    for (case, query) in [
        ("both unreadable, errors first", "errors=sometimes&details=no"),
        ("both unreadable, details first", "details=no&errors=sometimes"),
    ] {
        let answer = get(&router, "GET", &format!("{status}?{query}")).await;
        let named = [
            format!("{BOOLEAN_REQUIRED}details"),
            format!("{BOOLEAN_REQUIRED}errors"),
        ];
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            answer.status, answer.body
        );
        assert!(
            named.contains(&answer.detailed_message().to_string()),
            "case {case:?}: expected one of {named:?}, got {:?}",
            answer.detailed_message()
        );
    }
}

/// The other query parameters of the same request are untouched: a legal boolean beside a
/// parameter of another type still reaches the operation, and a refusal of that other
/// parameter is not reworded into the boolean one.
#[tokio::test]
async fn a_parameter_of_another_type_is_left_alone() {
    let router = emulator();
    let served = get(&router, "GET", "/loader?includeQueuedLoads=false&limit=5").await;
    assert_served("a boolean beside an integer", &served);

    // `limit` is a PositiveInteger, not a boolean: whatever this plane refuses an
    // unreadable integer with, it is not the boolean message, and it never names `limit` as
    // a boolean.
    let refused = get(&router, "GET", "/loader?limit=five").await;
    assert!(
        !refused.detailed_message().contains(BOOLEAN_REQUIRED),
        "an integer must not be refused as a boolean, got {:?}",
        refused.body
    );
}
