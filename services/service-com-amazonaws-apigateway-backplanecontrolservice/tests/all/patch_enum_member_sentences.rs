// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH sentence a PATCH refusal states: the one the violated MEMBER
//! has of its own, and the service's generic template for a member that has none.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder and the PATCH
//! wrappers are this crate's existing harness, reused from `rest_api_lifecycle` and
//! `patch_updates`.
//!
//! The RULE under test, stated over `UpdateRestApi$apiKeySource` here and over the same
//! member of the other patchable resources in `invalid_endpoint_access_mode`: a patch that
//! sets an enum-typed member to a value the member's modelled enum does not declare is
//! refused with HTTP 400 / `BadRequestException` carrying the ONE sentence API Gateway
//! words for that member — entirely fixed text, quoting back neither the rejected value,
//! nor the patch path or op that carried it, nor the values it would have accepted — and
//! the stored record keeps the value it already had. A member AWS has no sentence of its
//! own for keeps the service's generic template, which names the pointer, the accepted
//! values and the rejected one.
//!
//! The cases assert that rule over SETS of inputs rather than one recorded call: both ops
//! that set a single-valued member, out-of-set values derived from EVERY declared value of
//! the member (case changed, padded, suffixed) plus values in none of those forms, a list
//! whose refused op is not the first, the whole declared value set on the accepting side,
//! and a member of the same resource that has no sentence of its own.

use serde_json::{json, Value};
use service_com_amazonaws_apigateway_backplanecontrolservice::ops::types::{
    API_KEY_SOURCE_TYPE_VALUES, IP_ADDRESS_TYPE_VALUES,
};
use service_com_amazonaws_apigateway_backplanecontrolservice::state::{
    INVALID_API_KEY_SOURCE, INVALID_ENDPOINT_ACCESS_MODE,
};

use crate::patch_updates::{patch, replace};
use crate::rest_api_lifecycle::{assert_failure, string_member, Answer, Gateway};

/// The status and code every refusal below carries.
const BAD_REQUEST: (u16, &str) = (400, "BadRequestException");

/// The `apiKeySource` the API under test is created with: a declared value that is NOT the
/// one a create defaults to, so a read-back proving the record unchanged cannot pass by
/// reporting a default.
const CREATED_SOURCE: &str = "AUTHORIZER";

/// One `patchOperations` entry, as a client spells it on the wire.
fn op(kind: &str, path: &str, value: &str) -> Value {
    json!({ "op": kind, "path": path, "value": value })
}

/// Assert `answer` is the modelled failure `(status, code)` carrying exactly `message`.
fn assert_refusal(answer: &Answer, expected: (u16, &str), message: &str, case: &str) {
    assert_failure(answer, expected.0, expected.1, case);
    assert_eq!(
        answer.body["message"].as_str(),
        Some(message),
        "case {case}: expected the message {message:?}, got {:?}",
        answer.body["message"]
    );
}

/// A REST API created with [`CREATED_SOURCE`], and the URI both `UpdateRestApi` and
/// `GetRestApi` take for it.
async fn created_api(gateway: &Gateway) -> String {
    let created = gateway
        .call(
            "POST",
            "/restapis",
            Some(json!({ "name": "api-key-source", "apiKeySource": CREATED_SOURCE })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case CreateRestApi: expected 201, got {} with {:?}",
        created.status, created.body
    );
    format!(
        "/restapis/{}",
        string_member(&created.body, "id", "CreateRestApi")
    )
}

/// The `apiKeySource` the API at `uri` reports NOW, read through its own getter.
async fn stored_source(gateway: &Gateway, uri: &str, case: &str) -> String {
    let read = gateway.call("GET", uri, None).await;
    assert_eq!(
        read.status, 200,
        "case {case}: expected 200 from the read, got {} with {:?}",
        read.status, read.body
    );
    string_member(&read.body, "apiKeySource", case)
}

/// Values the modelled `ApiKeySourceType` enum does not declare, derived from the declared
/// set itself — `smithy_query(query="shape", shape="ApiKeySourceType")`, as the crate's
/// generated catalog holds it — so every declared value contributes rows and none of them
/// is a value this suite invented.
fn out_of_set_values() -> Vec<String> {
    let mut values: Vec<String> = Vec::new();
    for declared in API_KEY_SOURCE_TYPE_VALUES {
        values.push(declared.to_lowercase());
        values.push(format!(" {declared} "));
        values.push(format!("{declared}_EXTRA"));
    }
    // Values in none of those forms: a word in the member's own vocabulary that the set
    // does not hold, another member's declared value, and a name no key source takes. A
    // value of NO characters is not one of them: a `replace` carrying none names no value
    // to set, so it is the documented unset of the member rather than a value outside the
    // set (see the `valueless_patch_replace` suite).
    for free in ["COOKIE", "STRICT", "NOT_A_SOURCE"] {
        values.push(free.to_string());
    }
    values.retain(|value| !API_KEY_SOURCE_TYPE_VALUES.contains(&value.as_str()));
    values
}

#[tokio::test]
async fn an_out_of_set_api_key_source_is_refused_with_the_members_own_sentence() {
    let gateway = Gateway::new();
    let api = created_api(&gateway).await;

    for value in out_of_set_values() {
        // Both ops that set a single-valued member, so the refusal does not depend on
        // which one carried the value.
        for kind in ["replace", "add"] {
            let case = format!("rest api {kind} /apiKeySource {value:?}");
            let answer = patch(&gateway, &api, vec![op(kind, "/apiKeySource", &value)]).await;
            assert_refusal(&answer, BAD_REQUEST, INVALID_API_KEY_SOURCE, &case);
            // The sentence is entirely fixed text: none of the request's own words reaches
            // it, and neither does the set the value missed.
            let message = answer.body["message"].as_str().unwrap_or_default();
            for absent in ["apiKeySource", value.as_str(), "takes one of"]
                .into_iter()
                .chain(API_KEY_SOURCE_TYPE_VALUES.iter().copied())
            {
                assert!(
                    !message.contains(absent),
                    "case {case}: expected the sentence to carry no {absent:?}, got {message:?}"
                );
            }
            // A refused patch changes nothing: the record still reports the value it was
            // created with.
            let kept = stored_source(&gateway, &api, &case).await;
            assert_eq!(
                kept, CREATED_SOURCE,
                "case {case}: the refused patch must leave the stored source at \
                 {CREATED_SOURCE:?}, got {kept:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_out_of_set_api_key_source_refuses_the_whole_list_whatever_its_position() {
    let gateway = Gateway::new();
    let api = created_api(&gateway).await;

    // The refused op is the LAST of the list, so the op before it must not be kept either:
    // the value a legal op would have set is read back afterwards.
    let other = API_KEY_SOURCE_TYPE_VALUES
        .iter()
        .find(|value| **value != CREATED_SOURCE)
        .expect("the modelled set declares more than one source");
    let case = "rest api: a list whose last op sets /apiKeySource badly";
    let answer = patch(
        &gateway,
        &api,
        vec![
            replace("/apiKeySource", other),
            replace("/apiKeySource", "NOT_A_DECLARED_VALUE"),
        ],
    )
    .await;
    assert_refusal(&answer, BAD_REQUEST, INVALID_API_KEY_SOURCE, case);
    let kept = stored_source(&gateway, &api, case).await;
    assert_eq!(
        kept, CREATED_SOURCE,
        "case {case}: no op of a refused list may be kept, got {kept:?}"
    );
}

#[tokio::test]
async fn every_declared_api_key_source_is_still_accepted_and_read_back() {
    let gateway = Gateway::new();
    let api = created_api(&gateway).await;

    for declared in API_KEY_SOURCE_TYPE_VALUES {
        let case = format!("rest api replace /apiKeySource {declared:?}");
        let answer = patch(&gateway, &api, vec![replace("/apiKeySource", declared)]).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected the modelled 200, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["apiKeySource"].as_str(),
            Some(*declared),
            "case {case}: the update must report the source it set, got {:?}",
            answer.body["apiKeySource"]
        );
        let kept = stored_source(&gateway, &api, &case).await;
        assert_eq!(
            kept, *declared,
            "case {case}: the accepted source must be stored, got {kept:?}"
        );
    }
}

#[tokio::test]
async fn a_member_with_no_sentence_of_its_own_keeps_the_generic_refusal() {
    let gateway = Gateway::new();
    let api = created_api(&gateway).await;

    // An enum-typed member of the same resource that the service has no
    // condition-specific sentence for: its refusal still names the pointer, the values it
    // would have taken and the rejected value — which is what says the sentences above
    // follow the MEMBER rather than the operation.
    let pointer = "/endpointConfiguration/ipAddressType";
    let value = "IPV8";
    let case = format!("rest api replace {pointer} {value:?}");
    let answer = patch(&gateway, &api, vec![replace(pointer, value)]).await;
    let expected = format!(
        "{pointer} takes one of {}, got {value:?}",
        IP_ADDRESS_TYPE_VALUES.join(", ")
    );
    assert_refusal(&answer, BAD_REQUEST, &expected, &case);
    for sentence in [INVALID_API_KEY_SOURCE, INVALID_ENDPOINT_ACCESS_MODE] {
        assert_ne!(
            answer.body["message"].as_str(),
            Some(sentence),
            "case {case}: another member must not borrow the sentence {sentence:?}"
        );
    }
}
