// SPDX-License-Identifier: CC0-1.0

//! Which class an AUTHENTICATED read of one network is refused in, driven over HTTP
//! against one running emulator.
//!
//! The rule under test: a well-formed `networkId` this API cannot PLACE as a network of
//! the caller's account resolves to no network the caller can be shown to own, and the
//! credentials the request carried were accepted, so it is refused in the PERMISSION
//! class — the modelled `ForbiddenError` (`@httpError(403)`, from
//! `smithy_query(query="operation",operation="GetNetwork")`) with this API's fixed denial
//! sentence. An id that DOES place as a network of this account whose resource is gone is
//! refused in that same class with the service's own "gone" sentence, so the two refusals
//! differ in their message alone: how far the label resolves decides the sentence, and the
//! class is the permission one either way. The authentication class — the modelled
//! `UnauthorizedError` (`@httpError(401)`) — is for a request whose credentials were not
//! accepted, and is never what an authenticated read answers.
//!
//! What this suite adds beside the table in
//! `get_network_refusal_class_by_resolution.rs` and the generated property in
//! `get_network_refusal_class_invariants.rs` is the dimension the rule must NOT depend on:
//! WHAT THE STORE HOLDS while the read is made. Each case is a store population — empty,
//! one network, several networks, and a store whose networks have all been deleted —
//! crossed with the ids an account cannot be shown: the two published bounds of the
//! `NetworkId` space (`@length(8, 8)`, `@pattern ^[0-9]{8}$`, from
//! `smithy_query(query="shape",shape="NetworkId")`), an id with leading zeros, one digit
//! repeated, the middle of the space, and an id computed one digit away from a network the
//! store does hold.
//!
//! The control keeps the rule from collapsing into "every read is refused": a network the
//! store holds is reported with 200 in each population that has one.
//!
//! Every case goes through the real multi-service router — route resolution, restJson1
//! deserialization, modelled-constraint validation, the handler and response
//! serialization — so what it asserts is the wire behaviour a client sees.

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
/// class, which a read of an id this store cannot place and a read of a network of this
/// account that is gone both travel in.
const FORBIDDEN_STATUS: u16 = 403;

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
    // The signature is not the subject here: every request below is an AUTHENTICATED one,
    // which is exactly what makes the authentication class the wrong answer for it.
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
            panic!("case {case:?}: CreateNetwork {name:?} returned no networkId in {}", answer.body)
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

/// Assert `answer` is this API's refusal of a label it cannot serve: the class this
/// outcome decides, the modelled shape in both places it travels, the expected fixed
/// sentence, and nothing naming the id that was asked about.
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
        "case {case:?}: expected the class this outcome decides ({status}), got {} with {}",
        answer.status, answer.body
    );
    assert_ne!(
        answer.status, UNAUTHORIZED_STATUS,
        "case {case:?}: an authenticated read is never refused in the authentication class, \
         got {}",
        answer.body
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

/// How many networks the store holds while the read is made, and whether they were then
/// deleted — the dimension the rule does NOT depend on.
struct Population {
    /// Names the case for every assertion it makes.
    case: &'static str,
    /// How many networks this population creates.
    created: usize,
    /// Whether those networks are deleted again before the read.
    deleted: bool,
}

/// The populations the refusal is asked under: nothing, one network, several, and a store
/// whose networks have all been deleted.
const POPULATIONS: &[Population] = &[
    Population {
        case: "an empty store",
        created: 0,
        deleted: false,
    },
    Population {
        case: "a store holding one network",
        created: 1,
        deleted: false,
    },
    Population {
        case: "a store holding several networks",
        created: 3,
        deleted: false,
    },
    Population {
        case: "a store whose networks have all been deleted",
        created: 2,
        deleted: true,
    },
];

/// Well-formed `NetworkId` values no network of the account holds: both published bounds
/// of the 8-digit space, leading zeros, one digit repeated, and the middle of the space.
const UNPLACEABLE_IDS: &[(&str, &str)] = &[
    ("the low bound of the id space", "00000000"),
    ("the high bound of the id space", "99999999"),
    ("leading zeros", "00004242"),
    ("one digit repeated", "33333333"),
    ("the middle of the id space", "50000001"),
];

#[tokio::test]
async fn an_id_the_store_cannot_place_is_refused_in_the_permission_class_whatever_it_holds() {
    for (population_index, population) in POPULATIONS.iter().enumerate() {
        let case_prefix = population.case;
        let router = emulator();
        let mut held = Vec::new();
        for which in 0..population.created {
            held.push(
                create_network(
                    &router,
                    case_prefix,
                    &format!("denial-net-{population_index}-{which}"),
                )
                .await,
            );
        }
        if population.deleted {
            for id in &held {
                delete_network(&router, case_prefix, id).await;
            }
        }

        for (which, id) in UNPLACEABLE_IDS {
            if held.iter().any(|minted| minted.as_str() == *id) {
                // The store minted this very id, so it is no longer an id it cannot
                // place; the remaining rows still carry the dimension.
                continue;
            }
            let case = format!("{case_prefix}, {which}");
            let answer = call(&router, "GET", &format!("/networks/{id}"), None).await;
            assert_refused(
                &case,
                &answer,
                FORBIDDEN_STATUS,
                "ForbiddenError",
                ACCESS_DENIED_MESSAGE,
                id,
            );
        }

        // An id one digit away from a network this store does hold is still an id it
        // cannot place, and is refused exactly as the rows above are.
        if let Some(minted) = held.first() {
            let neighbour = neighbouring_id(minted);
            let case = format!("{case_prefix}, one digit away from a minted id");
            assert_ne!(
                neighbour, *minted,
                "case {case:?}: the neighbour must differ from the id this store minted"
            );
            if !held.contains(&neighbour) {
                let answer = call(&router, "GET", &format!("/networks/{neighbour}"), None).await;
                assert_refused(
                    &case,
                    &answer,
                    FORBIDDEN_STATUS,
                    "ForbiddenError",
                    ACCESS_DENIED_MESSAGE,
                    &neighbour,
                );
            }
        }

        // The controls, per population: a network the store still holds is REPORTED, and
        // one the account deleted is refused in the permission class with its own
        // sentence, because its id still places as a network of this account.
        for id in &held {
            let answer = call(&router, "GET", &format!("/networks/{id}"), None).await;
            if population.deleted {
                let case = format!("{case_prefix}, a network this account deleted");
                assert_refused(
                    &case,
                    &answer,
                    FORBIDDEN_STATUS,
                    "ForbiddenError",
                    NETWORK_GONE_MESSAGE,
                    id,
                );
            } else {
                assert_eq!(
                    answer.status, 200,
                    "case {case_prefix:?}: a network this store holds must be reported, got {} \
                     with {}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.body["networkId"].as_str(),
                    Some(id.as_str()),
                    "case {case_prefix:?}: expected the network back, got {}",
                    answer.body
                );
            }
        }
    }
}

/// A `NetworkId` one digit away from `minted`: its last digit advanced by one, wrapping
/// from `9` to `0`, so the result stays inside the modelled 8-digit space.
fn neighbouring_id(minted: &str) -> String {
    let mut digits: Vec<char> = minted.chars().collect();
    if let Some(last) = digits.last_mut() {
        *last = match *last {
            '9' => '0',
            other => char::from(other as u8 + 1),
        };
    }
    digits.into_iter().collect()
}
