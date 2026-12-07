// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the refusal of an endpoint access mode outside the modelled value
//! set, on every resource whose `endpointAccessMode` a caller can patch.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder, the PATCH wrappers
//! and the domain-name create helper are this crate's existing harness, reused from
//! `rest_api_lifecycle`, `patch_updates` and `domain_name_collection`.
//!
//! The RULE under test: a request that sets `endpointAccessMode` to a value the modelled
//! `EndpointAccessMode` enum does not declare is refused with HTTP 400 /
//! `BadRequestException` carrying the one sentence API Gateway words for that condition —
//! fixed text with no variable part, so it quotes back neither the rejected value, nor the
//! patch path or op that carried it, nor the resource, nor the modes it would have accepted
//! — and the stored record keeps the mode it already had.
//!
//! The cases assert that rule over SETS of inputs rather than one recorded call: both
//! patchable resources (`UpdateRestApi` and `UpdateDomainName`), both ops that set a
//! single-valued member, out-of-set values derived from EVERY declared mode (case changed,
//! padded, suffixed) plus values in none of those forms, a list whose refused op is not the
//! first, and the whole declared value set on the accepting side.

use serde_json::{json, Value};
use service_com_amazonaws_apigateway_backplanecontrolservice::ops::types::ENDPOINT_ACCESS_MODE_VALUES;
use service_com_amazonaws_apigateway_backplanecontrolservice::state::INVALID_ENDPOINT_ACCESS_MODE;

use crate::domain_name_collection::created_domain;
use crate::patch_updates::{patch, replace};
use crate::rest_api_lifecycle::{assert_failure, string_member, Answer, Gateway};

/// The status and code every refusal below carries.
const BAD_REQUEST: (u16, &str) = (400, "BadRequestException");

/// The security policy both records under test are created with: `endpointAccessMode` is
/// "only available for RestApis/DomainNames that use security policies that start with
/// `SecurityPolicy_`", so a record that is to CARRY a mode is created under one of those
/// (`smithy_query(query="doc", shape="CreateRestApiRequest",
/// member="endpointAccessMode")`).
const ADMITTING_POLICY: &str = "SecurityPolicy_TLS13_1_2_2021_06";

/// The mode both records are created with: a declared value, so a read-back proving the
/// record unchanged reads a mode rather than an absent member.
const CREATED_MODE: &str = "BASIC";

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

/// A resource under test: how its update is addressed and how it is read back.
struct Resource {
    /// The resource's name, for the case label.
    kind: &'static str,
    /// The URI both the update and the matching reader take.
    uri: String,
}

/// The two resources whose `endpointAccessMode` a caller patches, each created under a
/// policy that admits one and ready to patch.
async fn resources(gateway: &Gateway) -> Vec<Resource> {
    let domain_name = "endpoint-access-mode.example.com";
    created_domain(
        gateway,
        domain_name,
        json!({
            // A regional record's endpoint is in place the moment it is created, so no
            // create span is running while a row patches it.
            "endpointConfiguration": { "types": ["REGIONAL"] },
            "regionalCertificateArn":
                "arn:aws:acm:us-west-2:000000000000:certificate/endpoint-access-mode",
            "securityPolicy": ADMITTING_POLICY,
            "endpointAccessMode": CREATED_MODE,
        }),
    )
    .await;

    let created = gateway
        .call(
            "POST",
            "/restapis",
            Some(json!({
                "name": "endpoint-access-mode",
                "securityPolicy": ADMITTING_POLICY,
                "endpointAccessMode": CREATED_MODE,
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case CreateRestApi: expected 201, got {} with {:?}",
        created.status, created.body
    );
    let api = string_member(&created.body, "id", "CreateRestApi");

    vec![
        Resource {
            kind: "rest api",
            uri: format!("/restapis/{api}"),
        },
        Resource {
            kind: "domain name",
            uri: format!("/domainnames/{domain_name}"),
        },
    ]
}

/// The `endpointAccessMode` the resource at `uri` reports NOW, read through its own getter.
async fn stored_mode(gateway: &Gateway, uri: &str, case: &str) -> String {
    let read = gateway.call("GET", uri, None).await;
    assert_eq!(
        read.status, 200,
        "case {case}: expected 200 from the read, got {} with {:?}",
        read.status, read.body
    );
    string_member(&read.body, "endpointAccessMode", case)
}

/// Values the modelled `EndpointAccessMode` enum does not declare, derived from the
/// declared set itself — `smithy_query(query="shape", shape="EndpointAccessMode")`, as the
/// crate's generated catalog holds it — so every declared mode contributes rows and none of
/// them is a value this suite invented.
fn out_of_set_values() -> Vec<String> {
    let mut values: Vec<String> = Vec::new();
    for declared in ENDPOINT_ACCESS_MODE_VALUES {
        values.push(declared.to_lowercase());
        values.push(format!(" {declared} "));
        values.push(format!("{declared}_EXTRA"));
    }
    // Values in none of those forms: a word in the member's own vocabulary that the set
    // does not hold, another member's declared value, and a name no mode takes. A value of
    // NO characters is not one of them: a `replace` carrying none names no value to set, so
    // it is the documented unset of the member rather than a mode outside the set.
    for free in ["RELAXED", "TLS_1_2", "NOT_A_MODE"] {
        values.push(free.to_string());
    }
    values.retain(|value| !ENDPOINT_ACCESS_MODE_VALUES.contains(&value.as_str()));
    values
}

#[tokio::test]
async fn an_out_of_set_endpoint_access_mode_is_refused_with_the_services_own_sentence() {
    let gateway = Gateway::new();
    let under_test = resources(&gateway).await;
    let values = out_of_set_values();

    for resource in &under_test {
        for value in &values {
            // Both ops that set a single-valued member, so the refusal does not depend on
            // which one carried the value.
            for kind in ["replace", "add"] {
                let case = format!("{} {kind} /endpointAccessMode {value:?}", resource.kind);
                let answer = patch(
                    &gateway,
                    &resource.uri,
                    vec![op(kind, "/endpointAccessMode", value)],
                )
                .await;
                assert_refusal(&answer, BAD_REQUEST, INVALID_ENDPOINT_ACCESS_MODE, &case);
                // The sentence is entirely fixed text: none of the request's own words
                // reaches it, and neither does the set it missed.
                let message = answer.body["message"].as_str().unwrap_or_default();
                for absent in ["endpointAccessMode", value.as_str(), "takes one of"]
                    .into_iter()
                    .chain(ENDPOINT_ACCESS_MODE_VALUES.iter().copied())
                {
                    assert!(
                        !message.contains(absent),
                        "case {case}: expected the sentence to carry no {absent:?}, got \
                         {message:?}"
                    );
                }
                // A refused patch changes nothing: the record still reports the mode it was
                // created with.
                let stored = stored_mode(&gateway, &resource.uri, &case).await;
                assert_eq!(
                    stored, CREATED_MODE,
                    "case {case}: the refused patch must leave the stored mode at \
                     {CREATED_MODE:?}, got {stored:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn an_out_of_set_mode_refuses_the_whole_list_whatever_its_position() {
    let gateway = Gateway::new();
    let under_test = resources(&gateway).await;

    for resource in &under_test {
        // The refused op is the LAST of the list, so the op before it must not be kept
        // either: the mode a legal op would have set is read back afterwards.
        let other = ENDPOINT_ACCESS_MODE_VALUES
            .iter()
            .find(|mode| **mode != CREATED_MODE)
            .expect("the modelled set declares more than one mode");
        let case = format!("{}: a list whose last op is refused", resource.kind);
        let answer = patch(
            &gateway,
            &resource.uri,
            vec![
                replace("/endpointAccessMode", other),
                replace("/endpointAccessMode", "RELAXED"),
            ],
        )
        .await;
        assert_refusal(&answer, BAD_REQUEST, INVALID_ENDPOINT_ACCESS_MODE, &case);
        let stored = stored_mode(&gateway, &resource.uri, &case).await;
        assert_eq!(
            stored, CREATED_MODE,
            "case {case}: no op of a refused list may be kept, got {stored:?}"
        );
    }
}

#[tokio::test]
async fn every_declared_endpoint_access_mode_is_still_accepted_and_read_back() {
    let gateway = Gateway::new();
    let under_test = resources(&gateway).await;

    for resource in &under_test {
        for declared in ENDPOINT_ACCESS_MODE_VALUES {
            let case = format!("{} replace /endpointAccessMode {declared:?}", resource.kind);
            let answer = patch(
                &gateway,
                &resource.uri,
                vec![replace("/endpointAccessMode", declared)],
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {case}: expected the modelled 200, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.body["endpointAccessMode"].as_str(),
                Some(*declared),
                "case {case}: the update must report the mode it set, got {:?}",
                answer.body["endpointAccessMode"]
            );
            let stored = stored_mode(&gateway, &resource.uri, &case).await;
            assert_eq!(
                stored, *declared,
                "case {case}: the accepted mode must be stored, got {stored:?}"
            );
        }
    }
}
