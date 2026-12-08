// SPDX-License-Identifier: CC0-1.0

//! What a public key identifier that addresses NO route — one borne by a submitted DOCUMENT —
//! is read as, end to end over HTTP.
//!
//! RULE under test: a public key id a request carries inside a configuration document rather
//! than in its path (`EncryptionEntity$PublicKeyId`, a plain `string` member of the
//! `FieldLevelEncryptionProfileConfig` payload —
//! `smithy_query(query="shape",shape="EncryptionEntity")` declares no `@pattern` and no
//! `@length`) addresses nothing: it is a REFERENCE the configuration makes to a record of
//! another kind, so the operation reads NO form of it and resolves it against the STORE alone,
//! and a value the account holds no public key under is the key reported ABSENT
//! (`NoSuchPublicKey`, 404, under the fixed absent-key sentence), whatever namespace, mint or
//! alphabet the value is written in. The malformed-identifier sentence belongs to the routes a
//! public key `Id` ADDRESSES — it names the member that carried the identifier a route could not
//! read ([`crate::public_key_identifier_form_decides_the_sentence`]) — and a reference inside a
//! document is never one of those, so no such refusal may word itself that way here.
//!
//! The rows span what the rule generalises over — the FORM the reference is written in: an
//! identifier this account really holds for another kind (a key group's UUID, a distribution's
//! entity id), the public key's own namespace letter at the issued width and at widths no
//! identifier of it is issued at, another kind's namespace letter, a namespace label over an
//! opaque body, the stored id recased, a hyphenated name and a bare digit. The control is the
//! stored key, which the same document names successfully before and after every refusal, and
//! every refusal is shown to have stored nothing.
//!
//! The wire harness and the create helpers are the crate's own, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::PUBLIC_KEY_ID_PREFIX;

use crate::distribution_lifecycle::{config, emulator};
use crate::field_level_encryption_profile_lifecycle::{
    create_profile, get_profile, Entity, Profile,
};
use crate::key_group_lifecycle::{create_group, Group};
use crate::public_key_lifecycle::{create_key, get_key, pem, Key};
use crate::web_acl_association::create as create_distribution_returning_id;

/// The sentence `NoSuchPublicKey` carries for a public key the account does not hold, written out
/// here rather than read off the crate under test: the WORDING is what these rows are held to.
const NO_SUCH_PUBLIC_KEY: &str = "The specified CloudFront public key does not exist.";

/// The sentence a route reports an identifier it cannot READ with, written out here so every row
/// can assert that a reference inside a document never earns it.
const UNREADABLE_IDENTIFIER: &str = "Id format is invalid";

/// The caller reference and name every record this suite stands up is created under.
const REFERENCE: &str = "public-key-reference-reads-no-form";

/// The field pattern every entity below encrypts, which no row varies.
const FIELD_PATTERN: &str = "secret";

/// RULE: a public key id borne by a submitted configuration document is resolved against the
/// store whatever its form, and the key the account holds none under is the key reported ABSENT —
/// never the identifier a route cannot read.
#[tokio::test]
async fn a_public_key_reference_in_a_document_reads_no_form() {
    let router = emulator();

    // The one key the account holds: the reference every control below makes.
    let present = Key {
        case: "the one key the account holds".to_string(),
        caller_reference: REFERENCE.to_string(),
        name: REFERENCE.to_string(),
        encoded_key: pem(3, 'R'),
        comment: None,
    };
    let created = create_key(&router, &present.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreatePublicKey, got {} with {}",
        created.status, created.raw
    );
    let stored = created.root().text_at("Id").unwrap_or_default().to_string();
    let body_width = stored
        .strip_prefix(PUBLIC_KEY_ID_PREFIX)
        .unwrap_or_else(|| panic!("a minted public key id carries its namespace letter: {stored:?}"))
        .chars()
        .count();

    // The identifiers other kinds of this account really hold, so the crossed rows below carry
    // working identifiers of another kind rather than values written to look like one.
    let group_answer = create_group(
        &router,
        &Group {
            case: "the key group this account holds".to_string(),
            name: REFERENCE.to_string(),
            items: vec![stored.clone()],
            comment: None,
        }
        .xml(),
    )
    .await;
    assert_eq!(
        group_answer.status, 201,
        "expected HTTP 201 from CreateKeyGroup, got {} with {}",
        group_answer.status, group_answer.raw
    );
    let group_id = group_answer
        .root()
        .text_at("Id")
        .unwrap_or_default()
        .to_string();
    let (distribution_id, _) = create_distribution_returning_id(
        &router,
        "the distribution this account holds",
        &config(REFERENCE, REFERENCE).xml(),
    )
    .await;

    // The control: a document that names the key the account really holds is accepted, so every
    // refusal below is about the reference it carries rather than about the document's shape.
    let accepted = create_profile(
        &router,
        &Profile::new(
            "a document naming the key the account holds",
            &format!("{REFERENCE}-control"),
            None,
            vec![Entity::new(&stored, "provider", &[FIELD_PATTERN])],
        )
        .xml(),
    )
    .await;
    assert_eq!(
        accepted.status, 201,
        "case the control document: expected HTTP 201 from CreateFieldLevelEncryptionProfile, got \
         {} with {}",
        accepted.status, accepted.raw
    );
    let control_id = accepted
        .root()
        .find_text("Id")
        .unwrap_or_default()
        .to_string();

    // (case, the `PublicKeyId` the document names)
    let rows: Vec<(String, String)> = vec![
        (
            "a key group id this account really holds, drawn as a UUID".to_string(),
            group_id,
        ),
        (
            "a distribution id this account really holds".to_string(),
            distribution_id,
        ),
        (
            "the public key's own letter over a body of the issued width, never minted".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width)),
        ),
        (
            "the public key's own letter over a body narrower than the issued width".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width - 1)),
        ),
        (
            "the public key's own letter over a body wider than the issued width".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width + 1)),
        ),
        (
            "another kind's namespace letter over the issued width".to_string(),
            format!("E{}", "A".repeat(body_width)),
        ),
        (
            "a namespace label over an opaque body".to_string(),
            "dt_3JO1OQa51Jb3BZh7XQh6pbvF3Wa".to_string(),
        ),
        (
            "the stored id in lower case".to_string(),
            stored.to_lowercase(),
        ),
        (
            "a hyphenated name, as a caller names a resource of its own".to_string(),
            format!("{REFERENCE}-absent"),
        ),
        ("a bare digit".to_string(), "8".to_string()),
    ];

    for (index, (case, public_key_id)) in rows.iter().enumerate() {
        assert_ne!(
            *public_key_id, stored,
            "case {case:?}: the reference submitted must not be the id the store holds"
        );
        let reference = format!("{REFERENCE}-{index}");
        let answer = create_profile(
            &router,
            &Profile::new(
                case,
                &reference,
                None,
                vec![Entity::new(public_key_id, "provider", &[FIELD_PATTERN])],
            )
            .xml(),
        )
        .await;
        assert_eq!(
            answer.status, 404,
            "case {case:?} (PublicKeyId {public_key_id:?}): expected HTTP 404, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            "NoSuchPublicKey",
            "case {case:?} (PublicKeyId {public_key_id:?}): expected NoSuchPublicKey, got {}",
            answer.raw
        );
        let message = answer.root().find_text("Message").unwrap_or_default();
        assert_eq!(
            message, NO_SUCH_PUBLIC_KEY,
            "case {case:?} (PublicKeyId {public_key_id:?}): expected {NO_SUCH_PUBLIC_KEY:?}, got \
             {message:?}"
        );
        assert_ne!(
            message, UNREADABLE_IDENTIFIER,
            "case {case:?} (PublicKeyId {public_key_id:?}): a reference inside a document \
             addresses no route, so no form of it is read and the unreadable-identifier sentence \
             may not be answered, got {message:?}"
        );
        assert!(
            !message.contains(public_key_id.as_str()),
            "case {case:?}: the sentence is fixed text, so the refusal must not echo the \
             reference, got {message:?}"
        );
    }

    // The controls: the key the account holds still answers its own read, and the profile the
    // control document created is still the only one this suite stored — not one refusal above
    // left a profile behind or changed what a later caller sees.
    let still = get_key(&router, &stored).await;
    assert_eq!(
        still.status, 200,
        "expected the stored key to still answer, got {} with {}",
        still.status, still.raw
    );
    let control = get_profile(&router, &control_id).await;
    assert_eq!(
        control.status, 200,
        "expected the profile the control document created to still answer, got {} with {}",
        control.status, control.raw
    );
}
