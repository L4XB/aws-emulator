// SPDX-License-Identifier: CC0-1.0

//! ONE assembler words every modelled `ValidationException` this service answers.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes.
//!
//! The rule under test: the modelled `ValidationException` this service answers for a set of
//! request violations is assembled in ONE place, so every decision that assembly makes —
//! which LAYER states the sentence, and which members the answer therefore blames — holds
//! for a violation this service applied ITSELF exactly as it holds for one the centralized
//! constraint walk applied.
//!
//! The case that tells one assembler from two is a request carrying BOTH a tag map past its
//! modelled entry maximum and a violation of a `@pattern` this service applies by hand. The
//! schema layer's property-count finding is asked FIRST and is the whole message, so such a
//! request is answered with that finding, names no member and carries no `fieldList` —
//! whichever applier found the violation beside the map's own. An assembly reached only by
//! the hand-applied half has no such branch: it would word the same request as the
//! per-member envelope and blame its member, which is the divergence
//! [`the_schema_layers_finding_outranks_a_hand_applied_violation_too`] refuses.
//!
//! Its sibling [`at_the_entry_maximum_every_appliers_violation_is_stated_by_the_envelope`]
//! drives the other side of that branch with the same requests one entry lower, so the
//! precedence is pinned to the map's COUNT rather than to which applier noticed anything.
//!
//! Each expectation is TRANSCRIBED — read from the parent suite's own renderings of the
//! schema finding and of the per-member envelope — so the cases state AWS's wording
//! independently of the code that produces it.
//!
//! A child module of `refusal_wording` rather than a suite of its own: it is the same rule
//! about the same answers, and it drives that suite's harness and reads its transcribed
//! expectations rather than growing a second copy of either.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::{
    as_object, blamed_members, envelope_blaming, generated, message, reason,
    tag_key_requirement, too_many_properties, FIELD_VALIDATION_FAILED,
};
use crate::email_contacts::{create, emulator, error_code, Emulator};
use crate::resource_tag_writes::tag;
use crate::resource_tags::{create_tagged, MAX_TAGS, MAX_TAG_VALUE_LEN};

/// The expression a refusal ADVERTISES for `CreateEmailContact$name`: the modelled
/// `EmailContactName` `@pattern` `[\w-.~]+`, which the model writes with neither anchor, so
/// what this service publishes for it is that expression itself
/// (`smithy_query(query="shape",shape="EmailContactName")`).
const PUBLISHED_NAME_PATTERN: &str = r"[\w-.~]+";

/// A `name` inside the modelled 1..64 length and OUTSIDE that expression — a space is not a
/// character its class admits — so the only violation such a value carries is the one this
/// service applies by hand.
const NAME_OUTSIDE_ITS_PATTERN: &str = "oncall primary";

/// A `name` inside every constraint `EmailContactName` declares, for a row whose answer is
/// about another member.
const ADMITTED_NAME: &str = "oncall";

/// A tag key carrying the reserved prefix the modelled `TagKey` expression's leading
/// `(?!aws:)` look-ahead excludes, so it is refused by the expression this service applies
/// by hand.
const RESERVED_TAG_KEY: &str = "aws:owner";

/// A key the generated maps below all carry, so a row may put an over-length VALUE at it
/// without changing how many entries the map holds.
const GENERATED_KEY: &str = "key-0007";

/// An address inside every constraint `EmailContactAddress` declares, so no row's answer is
/// about the address it carried.
const ADDRESS: &str = "oncall@example.com";

/// The requirement a `@pattern` clause states for the contact name.
fn name_requirement() -> String {
    format!("Member must satisfy regular expression pattern: {PUBLISHED_NAME_PATTERN}")
}

/// The requirement a `@length` clause states for a tag value past its modelled maximum.
fn tag_value_requirement() -> String {
    format!("Member must have length less than or equal to {MAX_TAG_VALUE_LEN}")
}

/// `entries` with one more key, the reserved prefix excluding it — a violation only this
/// service's own applier finds, the centralized walk visiting no map KEY at all.
fn with_a_reserved_key(mut entries: BTreeMap<String, String>) -> BTreeMap<String, String> {
    entries.insert(RESERVED_TAG_KEY.to_string(), "infra".to_string());
    entries
}

/// `entries` with the value at [`GENERATED_KEY`] replaced by one past the modelled `TagValue`
/// maximum — a violation the centralized walk finds itself, and no new entry.
fn with_an_over_length_value(mut entries: BTreeMap<String, String>) -> BTreeMap<String, String> {
    assert!(
        entries.contains_key(GENERATED_KEY),
        "a row needs a key the generated map carries, got {GENERATED_KEY:?}"
    );
    entries.insert(
        GENERATED_KEY.to_string(),
        "v".repeat(MAX_TAG_VALUE_LEN + 1),
    );
    entries
}

/// How one refused request reaches the service: the two operations of this service whose
/// input carries a tag MAP, both of them callers of the hand-applied refusal path.
enum Carried {
    /// `CreateEmailContact` with this `name` and these tags.
    Create {
        name: &'static str,
        tags: BTreeMap<String, String>,
    },
    /// `TagResource` on a freshly created contact, with these tags.
    Tag(BTreeMap<String, String>),
}

impl Carried {
    /// How many entries the tag map of this request holds — the count the schema layer's
    /// finding reports, read off the request itself rather than written out beside it.
    fn entries(&self) -> usize {
        match self {
            Carried::Create { tags, .. } | Carried::Tag(tags) => tags.len(),
        }
    }
}

/// Drive one row and return its status and body.
async fn drive(em: &Emulator, index: usize, carried: &Carried) -> (u16, Value) {
    match carried {
        Carried::Create { name, tags } => {
            let body = json!({
                "name": name,
                "emailAddress": ADDRESS,
                "tags": as_object(tags),
            });
            create(em, &body).await
        }
        Carried::Tag(tags) => {
            let arn = create_tagged(em, &format!("contact-{index}"), None).await;
            tag(em, &arn, tags).await
        }
    }
}

/// One request whose map is past the modelled entry maximum: what it varies, and the request
/// itself.
struct Outranked {
    /// What this row varies, named in every assertion.
    what: &'static str,
    carried: Carried,
}

/// Every row carries a tag map past the modelled entry maximum, and the rows differ along
/// what the rule generalises over: WHICH applier found the violation beside the map's own
/// (this service's own `@pattern` applier at the contact name, the same applier at a map
/// key, the centralized walk at a map value, and every one of them at once), which operation
/// carried the map, and how far past the maximum it reaches.
fn outranked_table() -> Vec<Outranked> {
    vec![
        Outranked {
            what: "a name outside the expression this service applies by hand, through the \
                   create",
            carried: Carried::Create {
                name: NAME_OUTSIDE_ITS_PATTERN,
                tags: generated(MAX_TAGS + 1),
            },
        },
        Outranked {
            what: "a map key the reserved prefix excludes, through the create",
            carried: Carried::Create {
                name: ADMITTED_NAME,
                tags: with_a_reserved_key(generated(MAX_TAGS + 1)),
            },
        },
        Outranked {
            what: "the same reserved map key, through the tag write",
            carried: Carried::Tag(with_a_reserved_key(generated(MAX_TAGS + 1))),
        },
        // The control: the violation beside the map's own is one the centralized walk finds
        // itself, which is the half of this service's refusals that always reached the
        // property-count branch.
        Outranked {
            what: "a map value past its own modelled length, through the tag write",
            carried: Carried::Tag(with_an_over_length_value(generated(MAX_TAGS + 7))),
        },
        Outranked {
            what: "both appliers' violations at once, through the create",
            carried: Carried::Create {
                name: NAME_OUTSIDE_ITS_PATTERN,
                tags: with_an_over_length_value(with_a_reserved_key(generated(MAX_TAGS))),
            },
        },
    ]
}

#[tokio::test]
async fn the_schema_layers_finding_outranks_a_hand_applied_violation_too() {
    let table = outranked_table();
    assert!(
        table.len() >= 5,
        "the table must span the appliers, got {} rows",
        table.len()
    );

    for (index, case) in table.iter().enumerate() {
        // One account per row: the published per-account email-contact quota bounds how many
        // contacts one account may hold, and these rows are about the answer's shape.
        let em = emulator();
        let entries = case.carried.entries();
        assert!(
            entries > MAX_TAGS,
            "case {:?}: the row must carry a map past the maximum, got {entries}",
            case.what
        );
        let (status, body) = drive(&em, index, &case.carried).await;

        assert_eq!(
            status, 400,
            "case {:?}: expected 400, got {status} / {body:?}",
            case.what
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {:?}: expected ValidationException, got {body:?}",
            case.what
        );

        // The schema layer answered, so its finding is the WHOLE message: no clause of the
        // per-member envelope, whichever applier collected one.
        let stated = message(&body);
        let expected = too_many_properties(entries, MAX_TAGS);
        assert_eq!(
            stated, expected,
            "case {:?}: expected {expected:?}, got {stated:?}",
            case.what
        );
        assert_eq!(
            reason(&body),
            FIELD_VALIDATION_FAILED,
            "case {:?}: expected the reason {FIELD_VALIDATION_FAILED:?}, got {body:?}",
            case.what
        );

        // A sentence that reports no member blames none.
        let blamed = blamed_members(&body);
        assert!(
            blamed.is_empty(),
            "case {:?}: a sentence reporting no member blames none, got {blamed:?}",
            case.what
        );
        assert!(
            body.get("fieldList").is_none(),
            "case {:?}: a sentence reporting no member carries no fieldList, got {body:?}",
            case.what
        );
    }
}

/// One request whose map is AT the modelled entry maximum: what it varies, the request, and
/// the one member its answer must blame with the requirement that member broke.
struct Envelope {
    /// What this row varies, named in every assertion.
    what: &'static str,
    carried: Carried,
    blamed: (&'static str, String),
}

/// The same requests one entry lower, so the schema layer has nothing to find and the
/// per-member envelope answers instead. The rows differ along the same axis as the table
/// above: which applier found the violation, and which operation carried it.
fn envelope_table() -> Vec<Envelope> {
    vec![
        Envelope {
            what: "a map key the reserved prefix excludes, through the create",
            carried: Carried::Create {
                name: ADMITTED_NAME,
                tags: with_a_reserved_key(generated(MAX_TAGS - 1)),
            },
            blamed: ("tags", tag_key_requirement()),
        },
        Envelope {
            what: "the same reserved map key, through the tag write",
            carried: Carried::Tag(with_a_reserved_key(generated(MAX_TAGS - 1))),
            blamed: ("tags", tag_key_requirement()),
        },
        Envelope {
            what: "a name outside the expression this service applies by hand, through the \
                   create",
            carried: Carried::Create {
                name: NAME_OUTSIDE_ITS_PATTERN,
                tags: generated(MAX_TAGS),
            },
            blamed: ("name", name_requirement()),
        },
        // The control again: a violation the centralized walk finds itself, stated in the
        // same envelope and blaming its member in the same list.
        Envelope {
            what: "a map value past its own modelled length, through the tag write",
            carried: Carried::Tag(with_an_over_length_value(generated(MAX_TAGS))),
            blamed: ("tags.key-0007", tag_value_requirement()),
        },
    ]
}

#[tokio::test]
async fn at_the_entry_maximum_every_appliers_violation_is_stated_by_the_envelope() {
    let table = envelope_table();
    assert!(
        table.len() >= 4,
        "the table must span the appliers, got {} rows",
        table.len()
    );

    for (index, case) in table.iter().enumerate() {
        let em = emulator();
        let entries = case.carried.entries();
        assert_eq!(
            entries, MAX_TAGS,
            "case {:?}: the row must carry a map at the maximum, got {entries}",
            case.what
        );
        let (status, body) = drive(&em, index, &case.carried).await;

        assert_eq!(
            status, 400,
            "case {:?}: expected 400, got {status} / {body:?}",
            case.what
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {:?}: expected ValidationException, got {body:?}",
            case.what
        );

        let (path, requirement) = &case.blamed;
        let stated = message(&body);
        let expected = envelope_blaming(&[(path, requirement.clone())]);
        assert_eq!(
            stated, expected,
            "case {:?}: expected {expected:?}, got {stated:?}",
            case.what
        );
        assert_eq!(
            reason(&body),
            FIELD_VALIDATION_FAILED,
            "case {:?}: expected the reason {FIELD_VALIDATION_FAILED:?}, got {body:?}",
            case.what
        );
        let blamed = blamed_members(&body);
        let owed = vec![((*path).to_string(), requirement.clone())];
        assert_eq!(
            blamed, owed,
            "case {:?}: expected the blamed members {owed:?}, got {blamed:?}",
            case.what
        );

        // Neither applier's clause quotes what the request submitted.
        assert!(
            !body.to_string().contains("Value '"),
            "case {:?}: the answer must quote no submitted value, got {body:?}",
            case.what
        );
    }
}
