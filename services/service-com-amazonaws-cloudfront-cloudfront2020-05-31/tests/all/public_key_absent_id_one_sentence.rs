// SPDX-License-Identifier: CC0-1.0

//! ONE code under ONE sentence, over every operation that addresses a public key by `Id`.
//!
//! RULE: `GetPublicKey`, `GetPublicKeyConfig`, `UpdatePublicKey` and `DeletePublicKey` model
//! one 404 error for an `Id` they cannot resolve — `NoSuchPublicKey`
//! (`smithy_query(query="operation",operation="GetPublicKey,GetPublicKeyConfig,UpdatePublicKey,DeletePublicKey")`
//! reports it and `AccessDenied` and no argument error) — and `Id` is a plain `string`
//! `@httpLabel` with no `@pattern` and no `@length`, so WHICH identifier of this kind was ever
//! issued is a property of the STORE: every value written as an identifier a public key could
//! have been ISSUED as — this kind's namespace letter over a body of the issued width, or the
//! identifier alphabet under a letter no kind of this service issues an identifier under, at any
//! width — is carried through to the store, and the key the account holds none under is the key
//! reported ABSENT under that one code and its ONE fixed absent-key sentence, identically on all
//! four routes. The sentence is fixed text and echoes nothing the request sent.
//!
//! The rows span what the rule generalises over — which value OF THAT FORM is submitted: a
//! never-minted id of the issued shape, the stored id with its last character replaced, the
//! issued width over the digits of the alphabet, a letter no kind of this service issues an
//! identifier under, an uppercase word wider than any issued identifier, and a bare digit. The
//! key the account really holds is the control: it still answers 200 after every row, so none of
//! them touched the record.
//!
//! What a value that could NEVER have been issued as a public key's identifier earns from the
//! same four routes — the identifier they report they cannot read — is the other half of this
//! rule, and lives in [`crate::public_key_identifier_form_decides_the_sentence`].
//!
//! The wire harness and the create helpers are the crate's own.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::PUBLIC_KEY_ID_PREFIX;
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};
use crate::public_key_delete::delete_key;
use crate::public_key_lifecycle::{create_key, get_key, pem, Key};

/// The sentence `NoSuchPublicKey` carries for an `Id` the account holds no key under, written
/// out here rather than read off the crate under test: the WORDING is what these rows are held
/// to.
const NO_SUCH_PUBLIC_KEY: &str = "The specified CloudFront public key does not exist.";

/// The sentence a route reports an identifier it cannot READ with, written out here so every row
/// can assert that a value of the ISSUED form never earns it.
const UNREADABLE_IDENTIFIER: &str = "Id format is invalid";

/// `GET /2020-05-31/public-key/{Id}/config` — the second reader of the one stored record.
async fn get_key_config(router: &MultiServiceRouter, id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/public-key/{id}/config"),
        None,
        None,
    )
    .await
}

/// `PUT /2020-05-31/public-key/{Id}/config` with the `PublicKeyConfig` document `body`,
/// under the version token `if_match`.
async fn update_key(router: &MultiServiceRouter, id: &str, body: &str, if_match: &str) -> Answer {
    call(
        router,
        "PUT",
        &format!("/{API_VERSION}/public-key/{id}/config"),
        Some(body),
        Some(if_match),
    )
    .await
}

#[tokio::test]
async fn one_code_carries_one_sentence_over_every_public_key_route() {
    let router = emulator();

    // The one key the account holds, which every row below must leave alone.
    let present = Key {
        case: "the one key the account holds".to_string(),
        caller_reference: "public-key-absent-id".to_string(),
        name: "public-key-absent-id".to_string(),
        encoded_key: pem(2, 'A'),
        comment: Some("the key every refusal below must leave alone".to_string()),
    };
    let created = create_key(&router, &present.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreatePublicKey, got {} with {}",
        created.status, created.raw
    );
    let known = created.root().text_at("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();
    let body_width = known
        .strip_prefix(PUBLIC_KEY_ID_PREFIX)
        .unwrap_or_else(|| panic!("a minted public key id carries its namespace letter: {known:?}"))
        .chars()
        .count();

    // (case, the `Id` each operation is addressed with) — every value written as an identifier
    // this kind could have been issued as, which the store alone decides, so each earns the one
    // absent-key sentence on all four routes.
    let rows: Vec<(&str, String)> = vec![
        (
            "a public key id of this namespace that was never minted",
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width)),
        ),
        (
            "the stored id with its last character replaced",
            format!(
                "{}{}",
                &known[..known.len() - 1],
                if known.ends_with('Z') { '7' } else { 'Z' }
            ),
        ),
        (
            "the issued width over the digits of the alphabet",
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "9".repeat(body_width)),
        ),
        (
            "a letter no kind of this service issues an identifier under",
            format!("W{}", "7".repeat(body_width)),
        ),
        (
            "an uppercase word wider than any identifier is issued at",
            format!("NONEXISTENTRECORD{}", "8".repeat(body_width)),
        ),
        ("a bare digit", "0".to_string()),
    ];

    let body = Key {
        comment: Some("never stored".to_string()),
        ..present.clone()
    }
    .xml();

    for (case, id) in &rows {
        assert_ne!(
            *id, known,
            "case {case:?}: the value submitted must not be the id the store holds"
        );
        for (operation, answer) in [
            ("GetPublicKey", get_key(&router, id).await),
            ("GetPublicKeyConfig", get_key_config(&router, id).await),
            ("UpdatePublicKey", update_key(&router, id, &body, &etag).await),
            ("DeletePublicKey", delete_key(&router, id, Some(&etag)).await),
        ] {
            assert_eq!(
                answer.status, 404,
                "case {case:?} ({operation}, Id {id:?}): expected HTTP 404, got {} with {}",
                answer.status, answer.raw
            );
            assert_eq!(
                answer.error_code(),
                "NoSuchPublicKey",
                "case {case:?} ({operation}, Id {id:?}): expected NoSuchPublicKey, got {}",
                answer.raw
            );
            let message = answer.root().find_text("Message").unwrap_or_default();
            assert_eq!(
                message, NO_SUCH_PUBLIC_KEY,
                "case {case:?} ({operation}, Id {id:?}): expected {NO_SUCH_PUBLIC_KEY:?}, got \
                 {message:?}"
            );
            assert_ne!(
                message, UNREADABLE_IDENTIFIER,
                "case {case:?} ({operation}, Id {id:?}): the value is written as an identifier \
                 this kind could have been issued as, so the store decides the answer and the \
                 unreadable-identifier sentence may not be answered"
            );
            assert!(
                !message.contains(id.as_str()),
                "case {case:?} ({operation}): the refusal must not echo the Id, got {message:?}"
            );
        }
    }

    // The control: the key the account really holds still answers, under the version token
    // its create handed out, so not one of those refusals touched the record.
    let still = get_key(&router, &known).await;
    assert_eq!(
        still.status, 200,
        "expected the stored key to still answer, got {} with {}",
        still.status, still.raw
    );
    assert_eq!(
        still.header("etag"),
        etag,
        "expected the stored key to keep its version token, got {:?}",
        still.header("etag")
    );
}
