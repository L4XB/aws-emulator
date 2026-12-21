// SPDX-License-Identifier: CC0-1.0

//! Which CLASS a read of one network is refused in, driven over HTTP against one running
//! emulator.
//!
//! The rule under test: a read of one network resolves the `networkId` path label against
//! the caller's own account before it reports anything, and no label it cannot serve the
//! caller a network for is reported back as a not-found or as a validation failure.
//! How far the label resolves decides WHERE the refusal is taken, WHICH fixed sentence
//! it states and WHICH class it travels in:
//!
//! * a well-formed `NetworkId` (`@length(8, 8)`, `@pattern ^[0-9]{8}$`, from
//!   `smithy_query(query="shape",shape="NetworkId")`) this store cannot PLACE as a network
//!   of this account resolves to no network the caller can be shown to own, and is refused
//!   by the read itself in the PERMISSION class — the modelled `ForbiddenError`
//!   (`@httpError(403)`, from `smithy_query(query="operation",operation="GetNetwork")`) —
//!   with this API's fixed denial sentence;
//! * a label outside `NetworkId` altogether is denied in front of the operation, before
//!   the model's own constraints are reached, in that same permission class, with that
//!   same denial sentence;
//! * an id that DOES place as a network of this account whose resource is gone is refused
//!   by the read in that same permission class with the service's "gone" sentence.
//!
//! The authentication class — the modelled `UnauthorizedError` (`@httpError(401)`) — is
//! for a request whose credentials were not accepted, so an authenticated read is never
//! refused in it, whatever the label resolves to.
//!
//! Every refusal states the fixed sentence for its outcome and names neither the member nor
//! the id, so it discloses nothing about whether a network holds it. A network the store
//! holds is the control: it is reported with 200, so the rule is not "every read is
//! refused".
//!
//! The table below carries SEVERAL rows per outcome — over the published bounds of the id
//! space and either side of the modelled length — so the three outcomes cannot drift in
//! what they state. The dimension the answer must NOT depend on, what the store holds while
//! the read is made, is the subject of `get_network_unplaceable_id_denial.rs`.
//!
//! Every case goes through the real multi-service router — route resolution, restJson1
//! deserialization, modelled-constraint validation, the handler and response serialization —
//! so what it asserts is the wire behaviour a client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_wickr_wickradminapi::state::{
    ACCESS_DENIED_MESSAGE, NETWORK_GONE_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

/// The status the model declares for `UnauthorizedError` (`@httpError(401)`) — the
/// authentication class, which no refusal of an authenticated read travels in.
const UNAUTHORIZED_STATUS: u16 = 401;

/// The status the model declares for `ForbiddenError` (`@httpError(403)`) — the permission
/// class, which every label this read cannot serve the caller a network for travels in.
const FORBIDDEN_STATUS: u16 = 403;

/// The error shape the permission class names on the wire.
const FORBIDDEN_SHAPE: &str = "ForbiddenError";

/// Well-formed `NetworkId` values no network of the account holds: both published bounds
/// of the 8-digit space, leading zeros, one digit repeated, and the middle of the space.
const UNPLACEABLE_IDS: &[(&str, &str)] = &[
    ("the low bound of the id space", "00000000"),
    ("the high bound of the id space", "99999999"),
    ("leading zeros", "00004242"),
    ("one digit repeated", "33333333"),
    ("the middle of the id space", "50000001"),
];

/// Labels outside `NetworkId`: one under and one over the modelled length, eight characters
/// that are not digits, a digit string with a non-digit at either end, and a separator
/// inside.
const LABELS_OUTSIDE_THE_SHAPE: &[(&str, &str)] = &[
    ("one under the length", "1234567"),
    ("one over the length", "123456789"),
    ("eight non-digits", "abcdefgh"),
    ("last character not a digit", "1234567a"),
    ("first character not a digit", "a1234567"),
    ("a separator inside", "1234-678"),
];

/// One answer as a client sees it: the status, the `x-amzn-errortype` header restJson1
/// resolves an error shape from, and the parsed body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    /// The `message` member of the body, or `""` when there is none.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    /// The `__type` discriminator of the body, or `""` when there is none.
    fn wire_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }
}

/// A fresh emulator holding only this service, over its own engine, so one case's networks
/// are invisible to another's.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not the subject here: every request below carries credentials, and
    // what is under test is how the read resolves the label it names.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_wickr_wickradminapi::EmulatedService::new(
        engine,
    ));
    router
}

/// One request/response round trip.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("serialize the request body"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "admin.wickr.us-east-1.amazonaws.com")
        // The SigV4 credential scope is how the router picks the service.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260102/us-east-1/wickr/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("build the request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).into_owned()))
    };
    Answer {
        status,
        error_type,
        body,
    }
}

/// Create a network and return its minted id, failing the case if it was refused.
async fn create_network(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let answer = call(
        router,
        "POST",
        "/networks",
        Some(json!({ "networkName": name, "accessLevel": "STANDARD" })),
    )
    .await;
    assert!(
        (200..300).contains(&answer.status),
        "case {case:?}: CreateNetwork {name:?} expected a success, got {} with {}",
        answer.status,
        answer.body
    );
    answer.body["networkId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: CreateNetwork {name:?} returned no networkId in {}",
                answer.body
            )
        })
        .to_string()
}

/// Delete a network, failing the case if the delete was refused.
async fn delete_network(router: &MultiServiceRouter, case: &str, network_id: &str) {
    let answer = call(router, "DELETE", &format!("/networks/{network_id}"), None).await;
    assert!(
        (200..300).contains(&answer.status),
        "case {case:?}: DeleteNetwork expected a success, got {} with {}",
        answer.status,
        answer.body
    );
}

/// Assert `answer` is this API's refusal of a label it cannot serve: the expected status,
/// the modelled shape in both places it travels, the expected fixed sentence, and nothing
/// in the body naming the id that was asked about.
fn assert_refused(
    case: &str,
    answer: &Answer,
    status: u16,
    shape: &str,
    message: &str,
    asked: &str,
) {
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected status {status}, got {} with {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.wire_code(),
        shape,
        "case {case:?}: expected the modelled {shape} in the body, got {}",
        answer.body
    );
    assert_eq!(
        answer.error_type, shape,
        "case {case:?}: expected x-amzn-errortype {shape}, got {:?}",
        answer.error_type
    );
    assert_eq!(
        answer.message(),
        message,
        "case {case:?}: expected the fixed sentence {message:?}, got {:?}",
        answer.message()
    );
    assert!(
        !answer.body.to_string().contains(asked),
        "case {case:?}: the refusal must not disclose the id it was asked about, got {}",
        answer.body
    );
}

#[tokio::test]
async fn the_three_resolutions_are_refused_in_the_class_each_resolution_decides() {
    let router = emulator();
    let case = "the three resolutions";
    // Two networks minted and deleted, so the "gone" rows are per id rather than per
    // store, and one the store keeps as the control.
    let mut deleted = Vec::new();
    for which in 0..2 {
        let id = create_network(&router, case, &format!("resolution-doomed-{which}")).await;
        delete_network(&router, case, &id).await;
        deleted.push(id);
    }
    let kept = create_network(&router, case, "resolution-kept").await;

    // (case, the label asked for, and the status, shape and sentence its resolution
    // decides — three resolutions, three answers)
    let mut cases: Vec<(String, String, u16, &str, &str)> = Vec::new();
    for (which, id) in UNPLACEABLE_IDS {
        if *id == kept || deleted.iter().any(|minted| minted == id) {
            // This store minted the very id, so it is not one it cannot place; the
            // remaining rows still span the id space.
            continue;
        }
        cases.push((
            format!("well formed and unplaceable: {which}"),
            (*id).to_string(),
            FORBIDDEN_STATUS,
            FORBIDDEN_SHAPE,
            ACCESS_DENIED_MESSAGE,
        ));
    }
    for (which, label) in LABELS_OUTSIDE_THE_SHAPE {
        cases.push((
            format!("outside the modelled shape: {which}"),
            (*label).to_string(),
            FORBIDDEN_STATUS,
            FORBIDDEN_SHAPE,
            ACCESS_DENIED_MESSAGE,
        ));
    }
    for (which, id) in deleted.iter().enumerate() {
        cases.push((
            format!("owned and deleted: number {which}"),
            id.clone(),
            FORBIDDEN_STATUS,
            FORBIDDEN_SHAPE,
            NETWORK_GONE_MESSAGE,
        ));
    }

    for (case, label, status, shape, message) in &cases {
        let answer = call(&router, "GET", &format!("/networks/{label}"), None).await;
        assert_refused(case, &answer, *status, shape, message, label);
        assert_ne!(
            answer.wire_code(),
            "ResourceNotFoundError",
            "case {case:?}: a read this API refuses is never a not-found report, got {}",
            answer.body
        );
        assert_ne!(
            answer.wire_code(),
            "ValidationError",
            "case {case:?}: a read this API refuses is never a validation failure, got {}",
            answer.body
        );
        assert_ne!(
            answer.status, UNAUTHORIZED_STATUS,
            "case {case:?}: an authenticated read is never refused in the authentication \
             class, got {}",
            answer.body
        );
        // The refusal body carries its shape and its fixed sentence and nothing else, so
        // it can say nothing about the label it was asked about.
        let members: Vec<&str> = answer
            .body
            .as_object()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a modelled error body, got {}",
                    answer.body
                )
            })
            .keys()
            .map(String::as_str)
            .collect();
        assert!(
            members
                .iter()
                .all(|member| *member == "__type" || *member == "message"),
            "case {case:?}: a refusal must disclose nothing beyond its shape and its fixed \
             sentence, got {members:?} in {}",
            answer.body
        );
    }

    // The table has to reach every resolution, or it says nothing about the ones it
    // missed — each in the class that resolution decides.
    for (outcome, prefix, sentence, status) in [
        (
            "an id it cannot place as this account's",
            "well formed and unplaceable",
            ACCESS_DENIED_MESSAGE,
            FORBIDDEN_STATUS,
        ),
        (
            "a label this API will not place",
            "outside the modelled shape",
            ACCESS_DENIED_MESSAGE,
            FORBIDDEN_STATUS,
        ),
        (
            "a network of this account that is gone",
            "owned and deleted",
            NETWORK_GONE_MESSAGE,
            FORBIDDEN_STATUS,
        ),
    ] {
        assert!(
            cases.iter().any(|(case, _, carried, _, row)| {
                case.starts_with(prefix) && *row == sentence && *carried == status
            }),
            "the table must cover {outcome} at {status}, got {:?}",
            cases
                .iter()
                .map(|(case, _, carried, _, row)| (case.clone(), *carried, *row))
                .collect::<Vec<_>>()
        );
    }

    // The control: an id this store CAN place as a network of this account is reported.
    let answer = call(&router, "GET", &format!("/networks/{kept}"), None).await;
    assert_eq!(
        answer.status, 200,
        "case \"a network this store holds\": expected 200, got {} with {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.body["networkId"].as_str(),
        Some(kept.as_str()),
        "case \"a network this store holds\": expected the network back, got {}",
        answer.body
    );
}
