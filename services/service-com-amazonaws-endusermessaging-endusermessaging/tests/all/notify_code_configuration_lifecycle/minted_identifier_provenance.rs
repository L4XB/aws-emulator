// SPDX-License-Identifier: CC0-1.0

//! WHERE a minted `notifyCodeConfigurationId` comes from: the service, once per
//! resource, and from nothing else.
//!
//! RULE: the identifier a notify code configuration is reported under is SERVER-
//! GENERATED and belongs to the resource, not to the call that asked for it. The model
//! pins no form for it — `NotifyCodeConfigurationId` is documented as an opaque token
//! whose length and format a client must not assume
//! (`smithy_query(query="shape",shape="NotifyCodeConfigurationId")`: `@length(1..64)`,
//! `^[A-Za-z0-9_-]+$`) — so what is required of the value is its PROVENANCE: no part of
//! it is a function of the request (its name, its passcode policy, its channel
//! parameters, its tags or its idempotency token) or of the position the create took in
//! the sequence of creates, which is why the same create body run against two
//! independent stores is answered with two different identifiers; and inside one store
//! one resource carries exactly ONE identifier, so a repeat of a create already served
//! (the same `@idempotencyToken`) is reported under the identifier already minted. The
//! ARN embeds whatever was minted, unchanged, under the Region the call was signed for.
//!
//! This is the half of the identifier rule its siblings do not pin: `minted_identifier`
//! pins the token's FORM and that two tokens of one run differ, and
//! `minted_identifier_consumers` pins that every operation taking one accepts it; the
//! parent suite pins what a repeated `clientToken` does to the STORE. Here the same
//! inputs are driven twice, through two stores that share nothing, so an identifier
//! derived from the request — or from the creation order — would come back equal where
//! it must differ.
//!
//! Every assertion goes through `MultiServiceRouter::dispatch` (this suite's parent
//! harness), so the identifiers asserted on are the ones a real SDK client is handed.
//! The table spans what the rule generalises over: the rows differ in the name (down to
//! the modelled minimum and up to the modelled maximum length), in which optional
//! members the body carries (passcode policy, channel parameters, tags, deletion
//! protection) and in whether the create carries an idempotency token; the two runs
//! differ in the Region they are signed for.

use serde_json::{json, Value};

use super::{Emulator, ACCOUNT_ID, CONFIGURATION_TYPE, SIGNING_NAME};

/// `NotifyCodeConfigurationId`'s modelled length
/// (`smithy_query(query="shape",shape="NotifyCodeConfigurationId")`: `@length(1..64)`).
const ID_LENGTH: std::ops::RangeInclusive<usize> = 1..=64;

/// One row of the table: a create body, and the idempotency token it carries when it
/// carries one.
struct Case {
    case: &'static str,
    body: Value,
    /// `Some` for a row whose create carries a `clientToken`, which is the row that
    /// pins that a repeat of an already-served create is reported under the identifier
    /// already minted rather than a second one.
    token: Option<&'static str>,
}

/// The rows span the name and the optional members the create body carries. Every name
/// is a form `NotifyCodeConfigurationName`'s modelled
/// `^[A-Za-z0-9_ -]*[A-Za-z0-9_-][A-Za-z0-9_ -]*$` and `@length(1..64)` accept, and none
/// of them is a run of hexadecimal digits, so "the identifier carries nothing of the
/// request" is a question the assertion below can actually answer.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a name at the modelled minimum length",
            body: json!({ "notifyCodeConfigurationName": "z" }),
            token: None,
        },
        Case {
            case: "a passcode policy",
            body: json!({
                "notifyCodeConfigurationName": "provenance-policy-row",
                "codeConfigurationParameters": { "codeType": "NUMERIC", "codeLength": 8 },
            }),
            token: None,
        },
        Case {
            case: "channel parameters and tags",
            body: json!({
                "notifyCodeConfigurationName": "provenance channel row",
                "channelParameters": { "text": { "inlineTemplateBody": "Your code is {{code}}" } },
                "tags": [{ "key": "team", "value": "messaging" }],
            }),
            token: None,
        },
        Case {
            case: "deletion protection and an idempotency token",
            body: json!({
                "notifyCodeConfigurationName": "provenance_protected_row",
                "deletionProtectionEnabled": true,
                "clientToken": "provenance-token-protected",
            }),
            token: Some("provenance-token-protected"),
        },
        Case {
            case: "an idempotency token on an otherwise bare create",
            body: json!({
                "notifyCodeConfigurationName": "provenance-token-row",
                "clientToken": "provenance-token-bare",
            }),
            token: Some("provenance-token-bare"),
        },
        Case {
            case: "a name at the modelled maximum length",
            body: json!({ "notifyCodeConfigurationName": "W".repeat(64) }),
            token: None,
        },
    ]
}

/// The name a row's body asks for.
fn name_of(body: &Value) -> String {
    body["notifyCodeConfigurationName"]
        .as_str()
        .expect("every row names its configuration")
        .to_string()
}

/// Assert `id` is inside the shape the model declares for a bare identifier, and that
/// the ARN reported beside it embeds that identifier unchanged under the Region the call
/// was signed for — the frame the cross-store comparison below rests on.
fn assert_modelled_identity(case: &str, id: &str, arn: &str, region: &str) {
    assert!(
        ID_LENGTH.contains(&id.len()),
        "case {case:?}: expected an id inside the modelled length {ID_LENGTH:?}, got \
         {id:?} ({} characters)",
        id.len()
    );
    assert!(
        id.chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'),
        "case {case:?}: expected an id inside the modelled ^[A-Za-z0-9_-]+$ pattern, got \
         {id:?}"
    );
    assert_eq!(
        arn,
        format!("arn:aws:{SIGNING_NAME}:{region}:{ACCOUNT_ID}:{CONFIGURATION_TYPE}/{id}"),
        "case {case:?}: the ARN must embed the minted id unchanged, in the Region the \
         call was signed for, got {arn:?}"
    );
}

/// Assert nothing a caller supplied travels inside `id`: neither the name the create
/// asked for nor the idempotency token it carried, whichever case either was written in.
fn assert_carries_no_request_material(case: &str, id: &str, name: &str, token: Option<&str>) {
    let folded = id.to_ascii_lowercase();
    for (part, supplied) in [("the name", Some(name)), ("the idempotency token", token)] {
        let Some(supplied) = supplied else {
            continue;
        };
        // Only a value long enough to be recognisable says anything: a one-character
        // name is a character every opaque token may legitimately contain.
        if supplied.len() < 4 {
            continue;
        }
        assert!(
            !folded.contains(&supplied.to_ascii_lowercase()),
            "case {case:?}: a server-generated identifier must carry nothing of {part} \
             ({supplied:?}), got {id:?}"
        );
    }
}

/// Run the whole table through one fresh store, in order, and report what each row's
/// create minted: `(case, name, token, id)`.
async fn mint_through_a_fresh_store(
    run: &str,
    region: &str,
) -> Vec<(&'static str, String, Option<&'static str>, String)> {
    let em = Emulator::in_region(region);
    let mut minted = Vec::new();

    for case in cases() {
        let name = name_of(&case.body);
        let created = em.create(case.body.clone()).await;
        assert_eq!(
            created.status, 200,
            "run {run}, case {:?}: the create must be served, got {} / {:?}",
            case.case, created.status, created.body
        );
        let id = created.string("notifyCodeConfigurationId");
        let arn = created.string("notifyCodeConfigurationArn");
        assert_modelled_identity(case.case, &id, &arn, region);
        assert_carries_no_request_material(case.case, &id, &name, case.token);

        // One resource, one identifier: a repeat of a create already served is reported
        // under the identifier that create minted, so the identifier is the resource's
        // and not the call's.
        if case.token.is_some() {
            let repeated = em.create(case.body.clone()).await;
            assert_eq!(
                repeated.status, 200,
                "run {run}, case {:?}: the repeat must be served, got {} / {:?}",
                case.case, repeated.status, repeated.body
            );
            let repeated_id = repeated.string("notifyCodeConfigurationId");
            assert_eq!(
                repeated_id, id,
                "run {run}, case {:?}: a repeat of an already-served create must report \
                 the identifier already minted, got {repeated_id:?} after {id:?}",
                case.case
            );
        }

        minted.push((case.case, name, case.token, id));
    }

    minted
}

#[tokio::test]
async fn a_minted_identifier_is_the_service_s_own_and_never_the_request_s() {
    // Two stores that share nothing, signed for different Regions, driven with the same
    // bodies in the same order.
    let first = mint_through_a_fresh_store("first", "us-east-1").await;
    let second = mint_through_a_fresh_store("second", "eu-west-1").await;

    assert_eq!(
        first.len(),
        second.len(),
        "both runs drive the same table, got {} rows and {} rows",
        first.len(),
        second.len()
    );

    // An identifier derived from the request, or from the position of the create, would
    // be equal here.
    for ((case, name, token, id), (_, _, _, other)) in first.iter().zip(second.iter()) {
        assert_ne!(
            id, other,
            "case {case:?}: the same create body in an independent store must be \
             answered with a different, server-generated identifier, got {id:?} twice"
        );
        assert_carries_no_request_material(case, other, name, *token);
    }
}
