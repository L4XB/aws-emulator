// SPDX-License-Identifier: CC0-1.0

//! The sentence each paginated listing of this service refuses a `nextToken` it never issued
//! with, driven end to end through the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! A `nextToken` this service did not issue is refused 400 `ValidationException` with the
//! sentence the ANSWERING API states: Amazon Bedrock words this refusal per API, so
//! `ListGuardrails` and `ListAutomatedReasoningPolicies` answer "This pagination token is
//! invalid.", `ListInferenceProfiles` answers "The provided next token is invalid" and
//! `ListPromptRouters` answers "The request contains an invalid next token" — each fixed text
//! with no variable part: the refusal quotes neither the token nor the member that carried it.
//! The refusal reads the request and writes nothing, so a token a page really did hand back is
//! still usable after one.
//!
//! # What the tables below generalise over
//!
//! [`an_unissued_next_token_is_refused_in_the_words_of_the_api_that_answered`] drives every
//! listing below against each form an unissued token arrives in — base64 text, a word, a
//! single character, a cursor with its instant half cut short, and the position half of a
//! published row on its own — so the sentence is a fact about the API rather than about the
//! token. The listings span the ones whose wording is recorded and ones that take this
//! service's own sentence, over several URI spaces.
//!
//! [`a_token_a_page_handed_back_is_still_usable_after_a_refusal`] drives the other half of the
//! rule: a legitimately issued token resumes the listing it came from, before and after the
//! refusals above.

use crate::support::{emulator, Emulator, Reply};

/// This service's own sentence for an unissued token, and the two an API of its own states.
/// Spelled out here rather than read off the crate, so a re-wording fails this suite instead
/// of following it.
const PAGINATION_TOKEN_INVALID: &str = "This pagination token is invalid.";
const NEXT_TOKEN_INVALID: &str = "The provided next token is invalid";
const REQUEST_NEXT_TOKEN_INVALID: &str = "The request contains an invalid next token";

/// One listing: the URI it is bound to, and the sentence its own API states.
struct Listing {
    case: &'static str,
    path: &'static str,
    sentence: &'static str,
}

/// The listings this suite drives, each with the sentence its API is recorded stating — or
/// this service's own, for a listing whose own wording is not recorded
/// (`smithy_query(query="operation",operation="ListGuardrails,ListAutomatedReasoningPolicies,ListInferenceProfiles,ListPromptRouters,ListProjects,ListCustomModels,ListProvisionedModelThroughputs")`).
const LISTINGS: &[Listing] = &[
    Listing {
        case: "ListGuardrails",
        path: "/guardrails",
        sentence: PAGINATION_TOKEN_INVALID,
    },
    Listing {
        case: "ListAutomatedReasoningPolicies",
        path: "/automated-reasoning-policies",
        sentence: PAGINATION_TOKEN_INVALID,
    },
    Listing {
        case: "ListInferenceProfiles",
        path: "/inference-profiles",
        sentence: NEXT_TOKEN_INVALID,
    },
    Listing {
        case: "ListPromptRouters",
        path: "/prompt-routers",
        sentence: REQUEST_NEXT_TOKEN_INVALID,
    },
    Listing {
        case: "ListProjects",
        path: "/projects",
        sentence: PAGINATION_TOKEN_INVALID,
    },
    Listing {
        case: "ListCustomModels",
        path: "/custom-models",
        sentence: PAGINATION_TOKEN_INVALID,
    },
    Listing {
        case: "ListProvisionedModelThroughputs",
        path: "/provisioned-model-throughputs",
        sentence: PAGINATION_TOKEN_INVALID,
    },
];

/// The forms an unissued token arrives in. Each satisfies `PaginationToken`'s own constraint
/// (`^\S*$`, length 1..2048), so what refuses it is the service rather than the model
/// (`smithy_query(query="shape",shape="PaginationToken")`), and none of them is a cursor any
/// listing of this service renders — a cursor names a POSITION in a listing's order, so one
/// that IS well-formed is a token to resume at rather than one to refuse.
const FORGED_TOKENS: &[(&str, &str)] = &[
    ("base64 text", "bm90LWEtcGFnaW5hdGlvbi10b2tlbg"),
    ("a word", "next"),
    ("a cursor with a short instant half", "123:arn:aws:bedrock"),
    (
        "the position half of a published row",
        "published-0000000000000000000",
    ),
    ("a single character", "x"),
];

/// That one answer is the refusal this suite is about.
fn assert_refused(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    let stated = reply.get("message").as_str().unwrap_or_default().to_string();
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
}

#[tokio::test]
async fn an_unissued_next_token_is_refused_in_the_words_of_the_api_that_answered() {
    let emu = emulator();
    for listing in LISTINGS {
        for (form, token) in FORGED_TOKENS {
            let case = format!("{} / {form}", listing.case);
            let reply = emu
                .call("GET", &format!("{}?nextToken={token}", listing.path), None)
                .await;
            assert_refused(&case, &reply, listing.sentence);
        }
    }
}

/// Three guardrails, so a page of one hands a token back.
async fn three_guardrails(emu: &Emulator) {
    for index in 1..=3 {
        emu.create_named(&format!("token-walk-{index}")).await;
    }
}

#[tokio::test]
async fn a_token_a_page_handed_back_is_still_usable_after_a_refusal() {
    let emu = emulator();
    three_guardrails(&emu).await;

    let first = emu.list("maxResults=1").await;
    assert_eq!(
        first.status, 200,
        "case \"the first page\": expected 200, got {} {:?}",
        first.status, first.body
    );
    let token = first.text("nextToken");

    // A refusal in between changes nothing: the token the first page handed back still
    // resumes the listing, and the rows it reports continue it.
    assert_refused(
        "ListGuardrails / a forged token between two pages",
        &emu.list("nextToken=not-a-token").await,
        PAGINATION_TOKEN_INVALID,
    );

    let second = emu.list(&format!("maxResults=1&nextToken={token}")).await;
    assert_eq!(
        second.status, 200,
        "case \"the page the issued token resumes\": expected 200, got {} {:?}",
        second.status, second.body
    );
    let first_rows = first.get("guardrails");
    let second_rows = second.get("guardrails");
    let first_id = first_rows
        .as_array()
        .and_then(|rows| rows.first())
        .and_then(|row| row.get("id"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    let second_id = second_rows
        .as_array()
        .and_then(|rows| rows.first())
        .and_then(|row| row.get("id"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    assert!(
        first_id.is_some() && second_id.is_some() && first_id != second_id,
        "case \"the two pages\": the second page continues the first, got {first_id:?} then \
         {second_id:?}"
    );
}
