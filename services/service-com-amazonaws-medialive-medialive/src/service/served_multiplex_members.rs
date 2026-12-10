// SPDX-License-Identifier: CC0-1.0

//! The `passthroughInterfaces` member a recorded MediaLive multiplex body carries, on the
//! multiplex-returning shapes whose model snapshot does not declare it.
//!
//! # The gap this closes
//!
//! Every recorded 2xx that answers a multiplex carries a `passthroughInterfaces` list beside
//! the members `Multiplex` declares — on the create's `$.multiplex`, on a describe, on a stop
//! and on a delete alike — and it is EMPTY: the multiplex passes no interface through.
//!
//! The model snapshot this crate is generated from declares no such member on any shape:
//! `smithy_query(query="shape",shape="Multiplex",model_path="services/service-com-amazonaws-medialive-medialive/smithy-model/com-amazonaws-medialive-medialive.json")`
//! lists Arn/AvailabilityZones/Destinations/Id/MultiplexSettings/Name/PipelinesRunningCount/
//! ProgramCount/State/Tags and nothing else, and the service model holds no
//! `PassthroughInterfaces` shape at all.
//!
//! A member the model declares on no shape cannot be a field of a generated shape
//! (`smithy_macros::smithy` refuses a field corresponding to no Smithy member), so neither a
//! handler nor the schema serializer in this crate can write it. It is written HERE instead,
//! over the body the framework's own serializer just rendered, at the seam this service
//! already runs every answered request through
//! ([`super::error_envelope::ErrorEnvelopeOperation`]).
//!
//! # What it reports
//!
//! The empty list, for every multiplex. A passthrough interface is a network interface of the
//! caller's that a multiplex passes a stream through untouched; nothing in this emulator
//! creates one — no operation of this model accepts one, since the model declares the member
//! nowhere — so no multiplex has one to report. The member is on the wire holding NO
//! interface, which is a list a client reads rather than a missing key: a strict
//! deserializer and a desired-versus-reported diff both need the key to be there.
//!
//! Nothing else about the body is touched. The multiplex's `Destinations` are a MODELLED
//! member, reported by the state slice that owns the multiplex record
//! (`crate::state::multiplexes`), so they are the serializer's and not this module's.
//!
//! # Where it goes
//!
//! On the MULTIPLEX the body carries, wherever that is: at the root for the
//! multiplex-description responses ([`MULTIPLEX_BODY_OPERATIONS`]) and under the `multiplex`
//! member for the create and the update ([`MULTIPLEX_MEMBER_OPERATIONS`]). A recording
//! covers the create, the describe, the stop, the delete and the update; the start answers
//! that same object, so a multiplex read through it cannot report differently from a
//! describe of it.
//!
//! `ListMultiplexes` is deliberately NOT one of them: its entries are the `MultiplexSummary`
//! shape, a projection of its own whose recorded entries carry no such member.
//!
//! The rewrite ITSELF is not this module's: the body is read and written back value by value
//! through the shared plumbing every service whose wire carries an unmodelled member rewrites
//! a rendered success body with ([`service_common::success_body_members`]), so every value the
//! renderer wrote — a program count, an entitlement ARN, a tag — is written back byte for
//! byte, and a response this rule owns nothing about (a failure, another operation's answer)
//! is left exactly as the renderer wrote it.
//!
//! REMOVE this rewrite when the model is refreshed to a snapshot that declares the member on
//! every multiplex-returning shape: it is then a field of each output shape like any other,
//! and `tests/all/multiplex_output_destinations.rs` pins the wire form either way.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::serde_json::value::RawValue;
use ::service_common::success_body_members::{raw_value, with_rewritten_success_body, RawObject};

/// The operations whose success body IS the multiplex object: the
/// multiplex-description responses, which carry one member set between them
/// (`smithy_query(query="operation",operation="DescribeMultiplex,DeleteMultiplex,StartMultiplex,StopMultiplex")`).
const MULTIPLEX_BODY_OPERATIONS: [&str; 4] = [
    "DeleteMultiplex",
    "DescribeMultiplex",
    "StartMultiplex",
    "StopMultiplex",
];

/// The operations whose success body carries that same multiplex object under one member:
/// their output is `{Multiplex -> "multiplex"}`
/// (`smithy_query(query="operation",operation="CreateMultiplex,UpdateMultiplex")`).
const MULTIPLEX_MEMBER_OPERATIONS: [&str; 2] = ["CreateMultiplex", "UpdateMultiplex"];

/// The member those two carry the multiplex under.
const MULTIPLEX_MEMBER: &str = "multiplex";

/// A member every multiplex-returning shape binds, which is what makes a body a
/// multiplex's: `Multiplex$ProgramCount` is "The number of programs in the multiplex", and
/// this service reports it on every one of them.
const PROGRAM_COUNT: &str = "programCount";

/// The member the recorded wire carries the passthrough interfaces under.
const PASSTHROUGH_INTERFACES: &str = "passthroughInterfaces";

/// What a multiplex passing no interface through reports: the member on the wire, holding no
/// interface. Rendered once, as the bytes the rewrite inserts.
const NO_PASSTHROUGH_INTERFACES: &str = "[]";

/// Whether this value is a multiplex — one carrying the modelled member every
/// multiplex-returning shape binds. A body that is not one is left alone: there is no
/// multiplex in it to report passthrough interfaces for.
fn is_a_multiplex(multiplex: &RawValue) -> bool {
    ::serde_json::from_str::<RawObject>(multiplex.get())
        .is_ok_and(|object| object.contains_key(PROGRAM_COUNT))
}

/// The multiplex object `multiplex` as this service sends it — its passthrough interfaces on
/// the wire — or `None` when this rule owns nothing about it: a value that is not a
/// multiplex, or one already carrying the member.
fn served_multiplex(multiplex: &RawValue) -> Option<Vec<u8>> {
    if !is_a_multiplex(multiplex) {
        return None;
    }
    let mut object: RawObject = ::serde_json::from_str(multiplex.get()).ok()?;
    if object.contains_key(PASSTHROUGH_INTERFACES) {
        return None;
    }
    object.insert(
        PASSTHROUGH_INTERFACES.to_string(),
        raw_value(NO_PASSTHROUGH_INTERFACES.as_bytes())?,
    );
    ::serde_json::to_vec(&object).ok()
}

/// `body` as this service sends it for `operation` — the passthrough interfaces on the
/// multiplex the body carries — or `None` when this rule owns nothing about it: an operation
/// that answers no multiplex object, a body that carries none, or one already carrying the
/// member.
#[must_use]
pub fn served_success_body(operation: &str, body: &[u8]) -> Option<Vec<u8>> {
    if MULTIPLEX_BODY_OPERATIONS.contains(&operation) {
        return served_multiplex(raw_value(body)?);
    }
    if !MULTIPLEX_MEMBER_OPERATIONS.contains(&operation) {
        return None;
    }
    // The multiplex's own rewritten bytes, taken first so they outlive the body object that
    // carries them.
    let served = {
        let object: RawObject = ::serde_json::from_slice(body).ok()?;
        served_multiplex(object.get(MULTIPLEX_MEMBER).copied()?)?
    };
    let mut object: RawObject = ::serde_json::from_slice(body).ok()?;
    object.insert(MULTIPLEX_MEMBER.to_string(), raw_value(&served)?);
    ::serde_json::to_vec(&object).ok()
}

/// `resp` as this service answers `operation`: a success whose multiplex carries the member
/// the recorded wire carries ([`served_success_body`]).
#[must_use]
pub fn with_served_success_body(operation: &str, resp: RtResponse) -> RtResponse {
    with_rewritten_success_body(resp, |body| served_success_body(operation, body))
}

#[cfg(test)]
mod tests {
    //! The rewriting rule, driven on bodies built by hand. The wire behaviour it adds up to
    //! — which members a multiplex body carries, over this service's own wire — is
    //! `tests/all/multiplex_output_destinations.rs`.

    use super::*;
    use ::serde_json::{json, Value};

    /// A multiplex body carrying the modelled members every multiplex-returning shape binds,
    /// with `destinations` as the row supplies them.
    fn multiplex(destinations: &str) -> String {
        format!(
            r#"{{"id":"6000000","destinations":{destinations},"programCount":0,"pipelinesRunningCount":0,"state":"IDLE"}}"#
        )
    }

    /// RULE: the member is on the wire holding no interface, whatever the multiplex carries
    /// beside it, and every modelled member is left exactly as the renderer wrote it. The
    /// rows differ along the destinations the multiplex reports, which is the member the
    /// rewrite sits next to.
    #[test]
    fn the_member_is_on_the_wire_holding_no_interface() {
        for (case, destinations) in [
            ("a multiplex with no destination yet", "[]"),
            (
                "a multiplex body carrying a destination the renderer wrote",
                r#"[{"mediaConnectSettings":{"entitlementArn":"arn:aws:mediaconnect:us-west-2:000000000000:entitlement:1-00000001:a"}}]"#,
            ),
        ] {
            let body = multiplex(destinations);
            let rewritten = served_success_body("DescribeMultiplex", body.as_bytes())
                .unwrap_or_else(|| panic!("case {case:?}: expected a rewritten body"));
            let document: Value =
                ::serde_json::from_slice(&rewritten).expect("the rewritten body is JSON");
            assert_eq!(
                document[PASSTHROUGH_INTERFACES],
                json!([]),
                "case {case:?}: expected the member to hold no interface, got {document}"
            );
            let carried: Value = ::serde_json::from_str(&body).expect("the row's body is JSON");
            for (member, value) in carried.as_object().expect("an object") {
                assert_eq!(
                    &document[member], value,
                    "case {case:?}: expected {member} written back unchanged, got {document}"
                );
            }
        }
    }

    /// RULE: the member goes ON the multiplex, wherever the body carries it — at the root for
    /// the multiplex-description responses, and under the `multiplex` member for the create
    /// and the update.
    #[test]
    fn the_member_is_reported_on_the_multiplex_the_body_carries() {
        for operation in MULTIPLEX_BODY_OPERATIONS {
            let body = multiplex("[]");
            let rewritten = served_success_body(operation, body.as_bytes())
                .unwrap_or_else(|| panic!("case {operation:?}: expected a rewritten body"));
            let document: Value =
                ::serde_json::from_slice(&rewritten).expect("the rewritten body is JSON");
            assert_eq!(
                document[PASSTHROUGH_INTERFACES],
                json!([]),
                "case {operation:?}: expected the member at the root, got {document}"
            );
        }

        for operation in MULTIPLEX_MEMBER_OPERATIONS {
            let body = format!(r#"{{"multiplex":{}}}"#, multiplex("[]"));
            let rewritten = served_success_body(operation, body.as_bytes())
                .unwrap_or_else(|| panic!("case {operation:?}: expected a rewritten body"));
            let document: Value =
                ::serde_json::from_slice(&rewritten).expect("the rewritten body is JSON");
            assert_eq!(
                document[MULTIPLEX_MEMBER][PASSTHROUGH_INTERFACES],
                json!([]),
                "case {operation:?}: expected the member on the multiplex, got {document}"
            );
            assert!(
                document[PASSTHROUGH_INTERFACES].is_null(),
                "case {operation:?}: the member belongs to the multiplex, not beside it, got \
                 {document}"
            );
        }
    }

    /// RULE: every value the body already carried is written back byte for byte — a
    /// renderer's own digits above all, which no re-rendering of a number may touch.
    #[test]
    fn every_value_the_body_already_carried_is_written_back_unchanged() {
        for (case, body, kept) in [
            (
                "a count",
                r#"{"programCount":2,"pipelinesRunningCount":2}"#,
                "\"programCount\":2",
            ),
            (
                "a trailing zero a shorter rendering would drop",
                r#"{"programCount":0,"score":1.2500}"#,
                "1.2500",
            ),
            (
                "escaped text",
                r#"{"programCount":0,"name":"a \"quoted\" name"}"#,
                r#"a \"quoted\" name"#,
            ),
        ] {
            let rewritten = served_success_body("DescribeMultiplex", body.as_bytes())
                .unwrap_or_else(|| panic!("case {case:?}: expected a rewritten body"));
            let rendered = String::from_utf8(rewritten).expect("the rewritten body is text");
            assert!(
                rendered.contains(kept),
                "case {case:?}: expected {kept:?} written back unchanged, got {rendered}"
            );
        }
    }

    /// Nothing to rewrite: an operation this rule does not cover — the listing, whose entries
    /// are a summary shape of their own, and a program's own answer — a body carrying no
    /// multiplex, one that already carries the member, one that is not an object, and one
    /// that is not JSON.
    #[test]
    fn a_body_this_rule_does_not_own_is_left_alone() {
        let body = multiplex("[]");
        for operation in ["ListMultiplexes", "DescribeMultiplexProgram"] {
            assert!(
                served_success_body(operation, body.as_bytes()).is_none(),
                "case {operation:?}: the body must be left alone"
            );
        }

        for (case, operation, body) in [
            ("no multiplex in it", "DescribeMultiplex", r#"{"id":"6000000"}"#),
            (
                "already served",
                "DescribeMultiplex",
                r#"{"programCount":0,"passthroughInterfaces":[]}"#,
            ),
            ("not an object", "DescribeMultiplex", "[]"),
            ("not JSON", "DescribeMultiplex", "<Error/>"),
            (
                "the multiplex member is not an object",
                "CreateMultiplex",
                r#"{"multiplex":null}"#,
            ),
        ] {
            assert!(
                served_success_body(operation, body.as_bytes()).is_none(),
                "case {case:?}: the body must be left alone"
            );
        }
    }

    /// A failure is never rewritten: its body is this service's own refusal, whose wording
    /// belongs to the error envelope's path.
    #[test]
    fn a_failure_body_is_left_alone() {
        let refusal = r#"{"message":"no such multiplex","programCount":0}"#;
        let resp = RtResponse::new(
            ::aws_smithy_runtime_api::http::StatusCode::try_from(404u16).expect("a status"),
            ::aws_smithy_types::body::SdkBody::from(refusal),
        );
        let answered = with_served_success_body("DescribeMultiplex", resp);
        assert_eq!(
            answered.body().bytes().expect("bytes"),
            refusal.as_bytes(),
            "a failure body must be byte-identical"
        );
    }
}
