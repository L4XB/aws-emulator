// SPDX-License-Identifier: CC0-1.0

//! How `DescribeKeyPairs` reads the IDENTIFIER a long-form `keyPairId` carries, driven over
//! the wire the service actually speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! The rule under test: EC2's long id form is an OBFUSCATED identifier rather than free text a
//! caller may compose, so this read DECODES the id before it resolves anything — an identifier
//! outside the space this service's mints allot from
//! ([`ec2::state::HIGHEST_ALLOTTED_IDENTIFIER`]) was issued to nothing at all and names no key
//! pair the account could ever have held, which is a complaint about the REQUEST
//! (`InvalidParameterValue`, `Invalid value '<value>' for keyPairId.`), while every identifier
//! INSIDE that space is looked up and reported as a key pair that does not exist
//! (`InvalidKeyPair.NotFound`, `The keyPairId '<id>' does not exist`). A client can therefore
//! tell "I composed an id that cannot name anything" — a bug it must fix — from "the key pair is
//! gone or another account's", which it may wait on.
//!
//! Each row is a distinct input along what the rule generalises over: whether the value carries
//! an identifier at all (the retired 8-digit short form and the all-zero placeholder carry
//! none), where its identifier sits relative to the allotted space (inside, at the boundary, one
//! past it, far past it, at the top of the 64-bit space), and whether the account holds key
//! pairs at all. Two further rows hold the other side in place: an id the service MINTED round
//! trips through the report, and the same id keeps the not-found sentence once its key pair is
//! deleted — so the decode refuses values no mint composed without ever refusing one it did.
//!
//! The sentences are spelled out here as literals rather than imported from `ec2::state`: a
//! suite that read the service's own constant would pass by agreeing with itself.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, indexed};
use super::wire::param;

/// The Region every call here is signed for. A key pair carries no Region member, so the Region
/// only selects the ec2Query envelope.
const REGION: &str = "ap-south-1";

/// EC2's code for a request member carrying a value the service cannot use.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's code for a key pair the account holds none of.
const INVALID_KEY_PAIR_NOT_FOUND: &str = "InvalidKeyPair.NotFound";

/// One long-form key pair id carrying `identifier`, printed the way every long id of this
/// service is: `key-` and 17 lowercase hexadecimal digits.
fn long_id(identifier: u128) -> String {
    format!("key-{identifier:017x}")
}

/// The identifier a long-form id carries, read back out of its digits — so a row can be derived
/// from what the account actually holds rather than written out by hand.
fn identifier_of(key_pair_id: &str) -> u128 {
    let digits = key_pair_id
        .strip_prefix("key-")
        .unwrap_or_else(|| panic!("{key_pair_id:?} must be a key pair id"));
    u128::from_str_radix(digits, 16)
        .unwrap_or_else(|_| panic!("{key_pair_id:?} must carry hexadecimal digits"))
}

/// One `CreateKeyPair` that must succeed, answering the id it minted.
async fn create(case: &str, router: &MultiServiceRouter, key_name: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "CreateKeyPair",
        &[param("KeyName", key_name), param("KeyType", "ed25519")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateKeyPair, got {status} with body {body}"
    );
    element(&body, "keyPairId")
        .unwrap_or_else(|| panic!("case {case:?}: no <keyPairId> in {body}"))
}

/// Assert that a `DescribeKeyPairs` naming `key_pair_id` is refused HTTP 400 with exactly `code`
/// and exactly `message`.
async fn assert_refused(
    case: &str,
    router: &MultiServiceRouter,
    key_pair_id: &str,
    code: &str,
    message: &str,
) {
    let (status, body) = call(
        router,
        REGION,
        "DescribeKeyPairs",
        &indexed("KeyPairId", &[key_pair_id]),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from DescribeKeyPairs, got {status} with body {body}"
    );
    let answered_code = error_code(&body);
    assert_eq!(
        answered_code, code,
        "case {case:?}: expected the code {code:?}, got {answered_code:?} in {body}"
    );
    let answered = error_message(&body);
    assert_eq!(
        answered, message,
        "case {case:?}: expected the message {message:?}, got {answered:?}"
    );
}

/// RULE: a `keyPairId` whose long-form identifier sits outside the space this service's mints
/// allot from is refused as a value the parameter cannot carry, while every identifier inside
/// that space — and every value carrying no identifier to decode at all — is looked up and
/// reported as a key pair that does not exist.
#[tokio::test]
async fn a_key_pair_id_is_decoded_before_the_key_pair_is_looked_up() {
    let (router, _engine) = super::ec2_query::emulator();
    let ceiling = u128::from(ec2::state::HIGHEST_ALLOTTED_IDENTIFIER);

    // The account holds key pairs, so the lookup half of the rule has something to miss and the
    // refusals below are not an empty store answering for everything.
    let held_id = create("the held key pair", &router, "deploy-key").await;
    let second_id = create("the second key pair", &router, "ops-key").await;

    // Identifiers OUTSIDE the allotted space: one past its ceiling, orders of magnitude past it,
    // and the top of the 64-bit space the long form carries. None of them names a key pair any
    // mint of this service could have issued, so each is a complaint about the request.
    for (case, identifier) in [
        ("one past the allotted space", ceiling + 1),
        ("far past the allotted space", ceiling << 8),
        ("the top of the 64-bit space", u128::from(u64::MAX)),
    ] {
        let id = long_id(identifier);
        assert_refused(
            case,
            &router,
            &id,
            INVALID_PARAMETER_VALUE,
            &format!("Invalid value '{id}' for keyPairId."),
        )
        .await;
    }

    // Identifiers INSIDE it, from the one just past the highest this store has allotted up to
    // the ceiling itself: the service could have issued each of them, so each is a key pair that
    // does not exist.
    for (case, identifier) in [
        (
            "the identifier just past the highest the mint has allotted",
            identifier_of(&second_id) + 1,
        ),
        ("an identifier well inside the allotted space", 0x0a1b_2c3d_4e5f),
        ("the ceiling of the allotted space itself", ceiling),
    ] {
        let id = long_id(identifier);
        assert_refused(
            case,
            &router,
            &id,
            INVALID_KEY_PAIR_NOT_FOUND,
            &format!("The keyPairId '{id}' does not exist"),
        )
        .await;
    }

    // Values carrying NO identifier to decode: the retired short form, at both ends of its digit
    // alphabet, and the all-zero long form no mint ever issues. Each is read and reported absent
    // rather than refused as a value, so the decode adds a clause to the id reader instead of
    // replacing its question about the printed form.
    for (case, id) in [
        ("the short form", "key-1a2b3c4d"),
        ("the short form of the highest digits", "key-ffffffff"),
        ("the all-zero long form", "key-00000000000000000"),
    ] {
        assert_refused(
            case,
            &router,
            id,
            INVALID_KEY_PAIR_NOT_FOUND,
            &format!("The keyPairId '{id}' does not exist"),
        )
        .await;
    }

    // The other side of the rule: the ids this service MINTED are read and reported, so the
    // decode above refuses values no mint composed without refusing one it did.
    let (status, body) = call(
        &router,
        REGION,
        "DescribeKeyPairs",
        &indexed("KeyPairId", &[held_id.as_str(), second_id.as_str()]),
    )
    .await;
    assert_eq!(
        status, 200,
        "a describe naming both minted ids must be served, got {status} with body {body}"
    );
    let reported = elements(&body, "keyPairId");
    assert_eq!(
        reported,
        vec![held_id.clone(), second_id.clone()],
        "a describe naming both minted ids must report both, got {reported:?}"
    );

    // And a MINTED id goes on being read after its key pair is deleted: the identifier was
    // allotted, so the account is told the key pair is gone rather than that its id is unusable.
    let (status, body) = call(
        &router,
        REGION,
        "DeleteKeyPair",
        &[param("KeyPairId", held_id.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "DeleteKeyPair must be served, got {status} with body {body}"
    );
    assert_refused(
        "the id of a deleted key pair",
        &router,
        &held_id,
        INVALID_KEY_PAIR_NOT_FOUND,
        &format!("The keyPairId '{held_id}' does not exist"),
    )
    .await;

    // Nothing any refusal touched: this operation REPORTS, so the account still holds the key
    // pair the delete left it.
    let (status, body) = call(&router, REGION, "DescribeKeyPairs", &[]).await;
    assert_eq!(
        status, 200,
        "an unnarrowed describe must be served, got {status} with body {body}"
    );
    assert_eq!(
        elements(&body, "keyPairId"),
        vec![second_id.clone()],
        "the account must still hold exactly the key pair the delete left, got body {body}"
    );
}

/// RULE (the same one read as an INVARIANT): the class a `keyPairId` is refused with never
/// swaps — an identifier outside the allotted space is never reported as a key pair that does
/// not exist, and one inside it is never refused as a value the parameter cannot carry,
/// whatever else the request names.
#[tokio::test]
async fn the_two_refusal_classes_of_a_key_pair_id_never_swap() {
    let (router, _engine) = super::ec2_query::emulator();
    let ceiling = u128::from(ec2::state::HIGHEST_ALLOTTED_IDENTIFIER);
    let minted = create("the held key pair", &router, "deploy-key").await;

    // (case, the id, whether its identifier is one the mints could have allotted)
    let rows: Vec<(String, String, bool)> = vec![
        ("an identifier at the ceiling", long_id(ceiling), true),
        ("one past the ceiling", long_id(ceiling + 1), false),
        (
            "an identifier a probe composed from the whole alphabet",
            long_id(0x1234_5678_9abc_def0),
            false,
        ),
        (
            "the identifier just past the one the mint allotted",
            long_id(identifier_of(&minted) + 1),
            true,
        ),
    ]
    .into_iter()
    .map(|(case, id, allottable)| (case.to_string(), id, allottable))
    .collect();

    for (case, id, allottable) in rows {
        // Alone, and beside the id of a key pair the account DOES hold: the reading of a value
        // does not depend on what stands next to it.
        for (position, ids) in [
            ("alone", vec![id.as_str()]),
            ("before a held id", vec![id.as_str(), minted.as_str()]),
            ("after a held id", vec![minted.as_str(), id.as_str()]),
        ] {
            let case = format!("{case} {position}");
            let (expected_code, expected_message) = if allottable {
                (
                    INVALID_KEY_PAIR_NOT_FOUND,
                    format!("The keyPairId '{id}' does not exist"),
                )
            } else {
                (
                    INVALID_PARAMETER_VALUE,
                    format!("Invalid value '{id}' for keyPairId."),
                )
            };
            let (status, body) =
                call(&router, REGION, "DescribeKeyPairs", &indexed("KeyPairId", &ids)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body}"
            );
            let answered_code = error_code(&body);
            assert_eq!(
                answered_code, expected_code,
                "case {case:?}: expected the code {expected_code:?}, got {answered_code:?} in \
                 {body}"
            );
            let answered = error_message(&body);
            assert_eq!(
                answered, expected_message,
                "case {case:?}: expected the message {expected_message:?}, got {answered:?}"
            );
        }
    }
}
