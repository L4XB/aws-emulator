// SPDX-License-Identifier: CC0-1.0

//! The sibling censuses of `src/state.rs`, against the family that file actually defines.
//!
//! The RULE under test: where a doc comment over one member of a per-kind family states
//! that member's COUNTERPARTS — or states that the convention a field follows is the one
//! the sibling kinds follow — it names EVERY other member of the family the file defines,
//! derived from the code rather than written out in prose. A census that is definite and
//! short by a member is what lets a later edit change some copies of one rule and leave
//! the rest behind, because the doc says the rest do not exist.
//!
//! The rows span what the rule generalises over: every per-kind family of this store is
//! derived from the file (the miss classifiers, the name lookups and the mutable lookups,
//! each found by the shape of its method names), and every record field that documents the
//! tag-set convention is found by the member the doc cites, so a kind added to the store
//! later is covered without a new row — and so is a family that gains or loses a member.
//!
//! The last case closes the loop on the wire: the kinds the census names are driven end to
//! end over HTTP, and every one of them answers the same two refusal classes for an
//! unresolvable id and the same empty tag map for a create that supplied none. So the
//! census cannot name a family the emulator does not serve alike, nor omit one it does.
//!
//! The request harness is [`super::codegen_job_scope`]'s, which owns the refusal-class
//! rules themselves; `tag_member_shape.rs` owns the tag-set shape across every reader.

use serde_json::{json, Value};

use crate::codegen_job_scope::{
    create, emulator, read, Kind, APP_ID, ENVIRONMENT, READ_NOT_FOUND_MESSAGE,
    WRONG_SCOPE_PHRASE,
};

/// The store under test, pinned at COMPILE time rather than read from disk when the test
/// runs, so the suite checks the source it was built from and touches no filesystem.
const STATE_SOURCE: &str = include_str!("../../src/state.rs");

/// The path the assertions name, so a failure says which file to edit.
const STATE_PATH: &str = "src/state.rs";

/// The word that marks a doc sentence as a CENSUS of a method's siblings: the one this
/// store's prose states them with.
const COUNTERPART_MARKER: &str = "counterpart";

/// The phrase that marks a field doc as stating the convention holds for the sibling kinds
/// too — the census half of the tag-set doc.
const CONVENTION_MARKER: &str = "exactly as";

/// The field every tagged record of this store carries, and the doc marker that says the
/// doc above it is about the modelled `…$tags` member.
const TAGS_FIELD: &str = "pub tags: HashMap<String, String>,";
const TAGS_DOC_MARKER: &str = "$tags` is reported";

/// One per-kind family of the store: the shape of its method names, with the kind in the
/// middle.
struct Family {
    about: &'static str,
    prefix: &'static str,
    suffix: &'static str,
    /// Whether the file states the census on EVERY member of the family (the classifiers
    /// and the name lookups each carry it, so a member that dropped it would leave its
    /// reader no way to the siblings) or on one of them (the mutable lookups).
    documented_by_every_member: bool,
}

/// The families whose members this store factors one rule out of. Each is found by the
/// shape of its method names, so the members are derived from the file. The FIRST of them,
/// the miss classifiers, is also what [`record_kinds`] reads the store's record kinds out
/// of, because every record kind addressed by the identifier triple has one.
const FAMILIES: [Family; 3] = [
    Family {
        about: "the miss classifiers",
        prefix: "classify_",
        suffix: "_miss",
        documented_by_every_member: true,
    },
    Family {
        about: "the name lookups",
        prefix: "",
        suffix: "_named",
        documented_by_every_member: true,
    },
    Family {
        about: "the mutable lookups",
        prefix: "",
        suffix: "_mut",
        documented_by_every_member: false,
    },
];

/// One documented item of a source file: the doc lines above it joined into one sentence
/// stream, and the line that opens the item itself.
///
/// This is the file's one doc-block scanner: the sibling `stored_record_bookkeeping` suite
/// reads the records' struct docs through it rather than scanning the file a second time,
/// so the two readings cannot drift apart.
#[derive(Debug)]
pub(crate) struct Documented {
    pub(crate) signature: String,
    pub(crate) doc: String,
}

/// Every item of `source` that carries a `///` doc, in file order.
///
/// A doc block ends at the first line that is neither another doc line nor an attribute
/// nor blank; that line is the item the block documents. Module docs (`//!`) and ordinary
/// comments carry no item, so they are skipped.
pub(crate) fn documented_items(source: &str) -> Vec<Documented> {
    let mut doc: Vec<&str> = Vec::new();
    let mut items: Vec<Documented> = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some(text) = trimmed.strip_prefix("///") {
            doc.push(text.trim());
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("#[") {
            continue;
        }
        if !doc.is_empty() {
            items.push(Documented {
                signature: trimmed.to_string(),
                doc: doc.join(" "),
            });
            doc.clear();
        }
    }
    items
}

/// The name of the public method a signature line opens, or `None` when the line opens
/// something else. A private helper is not a member of a per-kind family: it is the one
/// place the family's rule lives.
fn public_method_name(signature: &str) -> Option<&str> {
    let rest = signature.strip_prefix("pub fn ")?;
    let end = rest.find(['(', '<']).unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Whether `doc` names `phrase` as a word, so `form` is not found inside `information`.
fn names_phrase(doc: &str, phrase: &str) -> bool {
    let bytes = doc.as_bytes();
    doc.match_indices(phrase).any(|(start, found)| {
        let end = start + found.len();
        let before = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let after = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        before && after
    })
}

/// One member of a family: the kind it serves, the method's name and its doc.
#[derive(Debug)]
struct Member {
    kind: String,
    method: String,
    doc: String,
}

/// The record kinds this store holds per (appId, environmentName): the kinds the miss
/// classifiers are written for, which is every resource of this service addressed by the
/// identifier triple. A method whose name happens to fit a family's shape but names no such
/// kind is no member of the family, so the families below are read against this set.
fn record_kinds(items: &[Documented]) -> Vec<String> {
    let classifiers = &FAMILIES[0];
    let mut kinds: Vec<String> = Vec::new();
    for item in items {
        if let Some(kind) = kind_in(classifiers, &item.signature) {
            kinds.push(kind.to_string());
        }
    }
    assert!(
        kinds.len() >= 2,
        "{STATE_PATH}: expected the per-kind miss classifiers to name the store's record \
         kinds, got {kinds:?}"
    );
    kinds
}

/// The kind a signature line's public method serves within one family, or `None` when the
/// line opens no method of that family.
fn kind_in<'a>(family: &Family, signature: &'a str) -> Option<&'a str> {
    let method = public_method_name(signature)?;
    if !method.starts_with(family.prefix) || !method.ends_with(family.suffix) {
        return None;
    }
    let kind = &method[family.prefix.len()..method.len() - family.suffix.len()];
    if kind.is_empty() || kind.starts_with('_') || kind.ends_with('_') {
        return None;
    }
    Some(kind)
}

/// The members of one family, derived from the file's public methods: one per record kind
/// the family is written for.
fn members_of(family: &Family, items: &[Documented], kinds: &[String]) -> Vec<Member> {
    let mut members: Vec<Member> = Vec::new();
    for item in items {
        let Some(kind) = kind_in(family, &item.signature) else {
            continue;
        };
        if !kinds.iter().any(|record| record == kind) {
            continue;
        }
        let method = public_method_name(&item.signature).expect("the method matched above");
        members.push(Member {
            kind: kind.to_string(),
            method: method.to_string(),
            doc: item.doc.clone(),
        });
    }
    members
}

/// Every doc that states a member's counterparts names every other member of its family.
#[test]
fn every_stated_counterpart_census_names_the_whole_family() {
    let items = documented_items(STATE_SOURCE);
    assert!(
        !items.is_empty(),
        "{STATE_PATH}: expected documented items to check the censuses of, found none in \
         {} bytes",
        STATE_SOURCE.len()
    );

    let kinds = record_kinds(&items);
    for family in &FAMILIES {
        let members = members_of(family, &items, &kinds);
        assert!(
            members.len() >= 2,
            "case {:?}: expected a family of at least two per-kind methods matching \
             `{}<kind>{}`, got {members:?}",
            family.about,
            family.prefix,
            family.suffix
        );

        let mut stating = 0usize;
        for member in &members {
            let case = format!("{}: {}", family.about, member.method);
            // Either spelling of the word states a census: one counterpart or several.
            if !member.doc.contains(COUNTERPART_MARKER) {
                assert!(
                    !family.documented_by_every_member,
                    "case {case:?}: every member of this family states its counterparts, \
                     so a reader of one is led to the rest; its doc states none: {:?}",
                    member.doc
                );
                continue;
            }
            stating += 1;

            for other in &members {
                if other.kind == member.kind {
                    continue;
                }
                let link = format!("[`Self::{}`]", other.method);
                assert!(
                    member.doc.contains(&link),
                    "case {case:?}: a doc that states its counterparts names every other \
                     member of the family ({:?}), so {link} must appear; got {:?}",
                    members
                        .iter()
                        .map(|member| member.method.as_str())
                        .collect::<Vec<&str>>(),
                    member.doc
                );
            }
        }

        assert!(
            stating >= 1,
            "case {:?}: the family's shared rule must be stated on at least one member, \
             got none of {members:?}",
            family.about
        );
        if family.documented_by_every_member {
            assert_eq!(
                stating,
                members.len(),
                "case {:?}: every member must state its counterparts, got {stating} of {}",
                family.about,
                members.len()
            );
        }
    }
}

/// The modelled shape a tag-set doc is about, read out of the `` `<Shape>$tags` `` member
/// the doc cites.
fn tagged_shape(doc: &str) -> Option<&str> {
    let marker = doc.find(TAGS_DOC_MARKER)?;
    let opening = doc[..marker].rfind('`')?;
    Some(&doc[opening + 1..marker])
}

/// The kind phrase a doc names one record by: the modelled shape's name in the words this
/// store's prose uses (`CodegenJob` is "codegen job").
fn kind_phrase(shape: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for character in shape.chars() {
        if character.is_ascii_uppercase() || words.is_empty() {
            words.push(String::new());
        }
        words
            .last_mut()
            .expect("a word was pushed above")
            .push(character.to_ascii_lowercase());
    }
    words.join(" ")
}

/// Every doc of the tag-set convention names every other record that follows it.
#[test]
fn every_tags_convention_census_names_the_whole_family() {
    let items = documented_items(STATE_SOURCE);
    let tagged: Vec<(String, String)> = items
        .iter()
        .filter(|item| item.signature == TAGS_FIELD)
        .filter_map(|item| {
            tagged_shape(&item.doc).map(|shape| (shape.to_string(), item.doc.clone()))
        })
        .collect();
    assert!(
        tagged.len() >= 2,
        "{STATE_PATH}: expected at least two records documenting the tag-set convention on \
         `{TAGS_FIELD}`, got {tagged:?}"
    );

    for (shape, doc) in &tagged {
        let case = format!("the tag-set convention on {shape}");
        assert!(
            doc.contains(CONVENTION_MARKER),
            "case {case:?}: the doc states the convention this record shares with its \
             siblings, so it must carry {CONVENTION_MARKER:?}; got {doc:?}"
        );
        for (other, _) in &tagged {
            if other == shape {
                continue;
            }
            let phrase = kind_phrase(other);
            assert!(
                names_phrase(doc, &phrase),
                "case {case:?}: a census of the records that follow the convention names \
                 every other one of them, so {phrase:?} must appear; got {doc:?}"
            );
        }
    }
}

/// An app environment no case creates anything in, for the wrong-scope row.
const OTHER_APP_ID: &str = "d5555wwww";
const OTHER_ENVIRONMENT: &str = "qa";

/// An id nothing ever created, in the version 4 UUID form this service mints ids in.
const UNKNOWN_ID: &str = "22222222-2222-4222-8222-222222222222";

/// The collection element one kind of the census is addressed under: the kind's snake-cased
/// name as the store spells it, pluralised the way this service's REST URIs spell it
/// (`codegen_job` is `codegen-jobs`; see this crate's `OPERATIONS.md`).
fn collection_of(kind: &str) -> String {
    format!("{}s", kind.replace('_', "-"))
}

/// The kinds the miss-classifier census names, as the request harness addresses them.
fn censused_kinds() -> Vec<(String, Kind)> {
    let items = documented_items(STATE_SOURCE);
    let family = &FAMILIES[0];
    let members = members_of(family, &items, &record_kinds(&items));
    let kinds: Vec<(String, Kind)> = members
        .iter()
        .map(|member| {
            let collection = collection_of(&member.kind);
            let kind = Kind::ALL
                .into_iter()
                .find(|kind| kind.collection() == collection)
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the census names a kind addressed under {collection:?}, \
                         which the harness must be able to drive; got {:?}",
                        member.method, Kind::ALL
                    )
                });
            (member.kind.clone(), kind)
        })
        .collect();
    assert_eq!(
        kinds.len(),
        Kind::ALL.len(),
        "the census must name exactly the kinds the harness drives ({:?}), got {:?}",
        Kind::ALL,
        kinds.iter().map(|(name, _)| name.as_str()).collect::<Vec<&str>>()
    );
    kinds
}

/// Every kind the census names is served alike on the wire: an id another app environment
/// owns is refused as wrong-scope, an id that resolves nowhere is reported absent, and a
/// create that supplied no tags reports the empty map. That is the behaviour the two
/// censuses above describe, so neither can state a family of a different size.
#[tokio::test]
async fn every_censused_kind_answers_the_same_classes_and_the_same_empty_tag_map() {
    for (name, kind) in censused_kinds() {
        let router = emulator();
        let id = create(&router, kind, APP_ID, ENVIRONMENT, "Censused").await;

        let own = read(&router, kind, APP_ID, ENVIRONMENT, &id).await;
        let case = format!("a {name} read in its own scope");
        assert_eq!(
            own.status, 200,
            "case {case:?}: the record must read back, got {} with {:?}",
            own.status, own.body
        );
        let tags = own.body.get("tags").cloned().unwrap_or(Value::Null);
        assert_eq!(
            tags,
            json!({}),
            "case {case:?}: a record created with no tags reports the empty map, got {tags:?}"
        );

        let elsewhere = read(&router, kind, OTHER_APP_ID, OTHER_ENVIRONMENT, &id).await;
        let case = format!("a {name} owned by another app environment");
        assert_eq!(
            elsewhere.status, 400,
            "case {case:?}: a wrong-scope id must answer HTTP 400, got {} with {:?}",
            elsewhere.status, elsewhere.body
        );
        assert!(
            elsewhere.message().contains(WRONG_SCOPE_PHRASE),
            "case {case:?}: the message must contain {WRONG_SCOPE_PHRASE:?}, got {:?}",
            elsewhere.message()
        );

        let absent = read(&router, kind, APP_ID, ENVIRONMENT, UNKNOWN_ID).await;
        let case = format!("a {name} id nothing owns");
        assert_eq!(
            absent.status, 404,
            "case {case:?}: an id resolving nowhere must answer HTTP 404, got {} with {:?}",
            absent.status, absent.body
        );
        assert_eq!(
            absent.message(),
            READ_NOT_FOUND_MESSAGE,
            "case {case:?}: expected the message {READ_NOT_FOUND_MESSAGE:?}, got {:?}",
            absent.message()
        );
    }
}
