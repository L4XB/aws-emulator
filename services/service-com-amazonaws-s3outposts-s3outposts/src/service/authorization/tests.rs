// SPDX-License-Identifier: CC0-1.0

//! What this gate decides from the documents alone, and the sentence it words a refusal with.
//!
//! The decision end to end — over the wire, with real roles, real documents, a real ceiling, a
//! real session scope and real session tags held by the IAM and STS services on one engine —
//! is pinned by `core/router/tests/all/s3outposts_caller_authorization.rs`, which is where it
//! belongs: it needs three services. What is pinned HERE is the part that is a pure function of
//! the documents and of the request — which wording a refusal carries, and which resource a call
//! is judged against — so each row can state one policy shape rather than a session.

use ::serde_json::json;

use super::*;

/// An Outpost id of `OutpostId`'s `op-[a-f0-9]{17}` branch.
const AN_OUTPOST: &str = "op-0a1b2c3d4e5f60718";

/// A well-formed `EndpointId` (`^[a-zA-Z0-9]{19}$`).
const AN_ENDPOINT: &str = "A1B2C3D4E5F6G7H8I9J";

/// A policy document holding `statements`.
fn document(statements: ::serde_json::Value) -> String {
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// A caller whose identity-based documents are `documents`, speaking as a role session.
fn caller_holding(documents: Vec<String>, principal: &str) -> Caller {
    Caller {
        principals: vec![principal.to_string()],
        arn: principal.to_string(),
        documents,
        tags_known: true,
        ..Caller::default()
    }
}

/// RULE: an explicit `Deny` is a fact about the document that carries it, so the refusal names
/// the principal, the action, the resource the request addressed and that document — whichever
/// order the statements are written in — while every implicit deny names the principal alone.
#[test]
fn the_two_refusal_wordings_are_told_apart_by_what_refused_the_call() {
    let action = "s3-outposts:ListEndpoints";
    let resource = Addressed::EveryEndpoint.arn("us-east-1");
    let principal = format!(
        "arn:aws:sts::{}:assumed-role/a-role/a-session",
        ::engine::emulator_account_id()
    );
    let statement = |effect: &str, action: &str| {
        document(json!([{"Effect": effect, "Action": action, "Resource": "*"}]))
    };

    for (case, documents) in [
        (
            "the deny written after the allow",
            vec![statement("Allow", action), statement("Deny", action)],
        ),
        (
            "the deny written before the allow",
            vec![statement("Deny", action), statement("Allow", action)],
        ),
        (
            "one document holding both",
            vec![document(json!([
                {"Effect": "Allow", "Action": action, "Resource": "*"},
                {"Effect": "Deny", "Action": action, "Resource": "*"},
            ]))],
        ),
    ] {
        let caller = caller_holding(documents, &principal);
        let refused = decide(&caller, action, &resource)
            .expect_err(&format!("case {case:?}: expected the deny to refuse"));
        assert_eq!(
            refused,
            format!(
                "User: {principal} is not authorized to perform: {action} on resource: \
                 {resource} with an explicit deny in an identity-based policy"
            ),
            "case {case:?}: expected the explicit-deny sentence, got {refused:?}"
        );
    }

    // Nothing granted at all, a grant of another service's actions, and a grant of another
    // action of this service: each is the implicit deny, which names the principal alone.
    for (case, documents) in [
        ("no document at all", Vec::new()),
        (
            "a grant of another service's actions",
            vec![statement("Allow", "s3:GetObject")],
        ),
        (
            "a grant of another action of this service",
            vec![statement("Allow", "s3-outposts:ListOutpostsWithS3")],
        ),
    ] {
        let caller = caller_holding(documents, &principal);
        let refused = decide(&caller, action, &resource)
            .expect_err(&format!("case {case:?}: expected no grant to refuse"));
        assert_eq!(
            refused,
            format!("User: {principal} is not authorized to perform this operation"),
            "case {case:?}: expected the implicit-deny sentence, got {refused:?}"
        );
    }

    // And a grant of the action over every resource is not refused at all.
    let entitled = caller_holding(vec![statement("Allow", "s3-outposts:*")], &principal);
    assert!(
        decide(&entitled, action, &resource).is_ok(),
        "case \"a grant of every action of this service\": expected the call to be allowed"
    );
}

/// RULE: the resource a call is judged against is built from the REQUEST alone — the endpoint
/// ARN family of this account in the request's Region, with IAM's wildcard in each position the
/// request does not name, and that wildcard alone for a call addressing no resource of this
/// service.
#[test]
fn the_addressed_resource_is_built_from_the_request_alone() {
    let account = ::engine::emulator_account_id();
    for (case, region, what, expected) in [
        (
            "a listing of the account's own endpoints",
            "us-east-1",
            Addressed::EveryEndpoint,
            format!("arn:aws:s3-outposts:us-east-1:{account}:outpost/*/endpoint/*"),
        ),
        (
            "an Outpost-scoped call",
            "eu-west-1",
            Addressed::EndpointsOf(AN_OUTPOST),
            format!("arn:aws:s3-outposts:eu-west-1:{account}:outpost/{AN_OUTPOST}/endpoint/*"),
        ),
        (
            "one endpoint, in another partition",
            "us-gov-west-1",
            Addressed::Endpoint(AN_OUTPOST, AN_ENDPOINT),
            format!(
                "arn:aws-us-gov:s3-outposts:us-gov-west-1:{account}:outpost/{AN_OUTPOST}/\
                 endpoint/{AN_ENDPOINT}"
            ),
        ),
        (
            "a call addressing no resource of this service",
            "us-east-1",
            Addressed::NoResource,
            "*".to_string(),
        ),
    ] {
        let built = what.arn(region);
        assert_eq!(
            built, expected,
            "case {case:?}: expected {expected}, got {built}"
        );
    }
}
