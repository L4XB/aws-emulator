// SPDX-License-Identifier: CC0-1.0

//! What a PUBLISHED guardrail version holds of its own, driven end to end through the same
//! `MultiServiceRouter` the emulator boots.
//!
//! # The rules
//!
//! 1. A version's metadata is its OWN, snapshotted when the version was cut:
//!    `CreateGuardrailVersion` stores the `description` that call carried and none when it
//!    carried none, `GetGuardrail` at the version reads back exactly that, and no later edit
//!    of the working copy reaches it. The DRAFT keeps answering with the working copy's
//!    current description, which is what makes the two different things.
//! 2. A request naming a guardrail beside one of its revisions names TWO things to resolve,
//!    and WHICH of them a miss is reported as follows the operation: `DeleteGuardrail`
//!    addresses the version as the thing it removes, so a guardrail this account holds at a
//!    version it never published answers 404 `ResourceNotFoundException` about the VERSION,
//!    while `GetGuardrail` addresses the guardrail and reports a revision of it, so it
//!    answers about the guardrail. An identifier that resolves to no guardrail answers about
//!    the guardrail either way.
//!
//! # What the tables below generalise over
//!
//! [`a_version_keeps_the_description_it_was_cut_with`] drives a sequence of cuts over the
//! descriptions a version can be cut with — one given on the call, one given after the
//! working copy was re-described, one OMITTED while the working copy has a description, and
//! one omitted while the working copy has none — and reads every revision back after each
//! step, so each assertion is about every version at once rather than the one just cut.
//! [`a_version_a_guardrail_never_published_is_reported_as_the_missing_version`] drives the
//! version numbers a guardrail does not carry (one past the highest it published, a far
//! higher one, a version that WAS published and then deleted) against the identifier
//! spellings a `guardrailIdentifier` admits, and the guardrail that is not there beside them.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::support::{emulator, Emulator, Reply, ACCOUNT, REGION};

/// The sentence a guardrail that is not there is reported with, and the one a version it does
/// not carry is reported with. Spelled out here rather than read off the crate, so a
/// re-wording of either fails this suite instead of following it.
const GUARDRAIL_NOT_FOUND: &str = "This guardrail does not exist.";
const VERSION_NOT_FOUND: &str = "This guardrail version does not exist.";

/// A `CreateGuardrail` / `UpdateGuardrail` body carrying the three required members and the
/// description the step names.
fn body(name: &str, description: Option<&str>) -> Value {
    let mut body = json!({
        "name": name,
        "blockedInputMessaging": "blocked in",
        "blockedOutputsMessaging": "blocked out",
    });
    if let Some(description) = description {
        body["description"] = json!(description);
    }
    body
}

/// The `description` a read of `identifier` at `version` reports, `None` when it reports
/// none.
async fn description_at(emu: &Emulator, identifier: &str, version: &str) -> Option<String> {
    let read = emu.get(identifier, Some(version)).await;
    assert_eq!(
        read.status, 200,
        "case {version:?}: the revision must read back 200, got {} {:?}",
        read.status, read.body
    );
    read.get("description").as_str().map(str::to_string)
}

/// Every revision's description, keyed by the version it is read at.
async fn descriptions(emu: &Emulator, identifier: &str, versions: &[&str]) -> BTreeMap<String, Option<String>> {
    let mut held = BTreeMap::new();
    for version in versions {
        held.insert(
            (*version).to_string(),
            description_at(emu, identifier, version).await,
        );
    }
    held
}

#[tokio::test]
async fn a_version_keeps_the_description_it_was_cut_with() {
    let emu = emulator();
    let created = emu.create(body("version-metadata", Some("working copy"))).await;
    assert_eq!(
        created.status, 202,
        "case \"the create that sets this suite up\": expected 202, got {} {:?}",
        created.status, created.body
    );
    let id = created.text("guardrailId");

    // 1. A version cut WITH a description of its own.
    let cut = emu
        .create_version(&id, json!({ "description": "release one" }))
        .await;
    assert_eq!(
        cut.status, 202,
        "case \"cut version 1\": expected 202, got {} {:?}",
        cut.status, cut.body
    );
    assert_eq!(
        descriptions(&emu, &id, &["DRAFT", "1"]).await,
        BTreeMap::from([
            ("DRAFT".to_string(), Some("working copy".to_string())),
            ("1".to_string(), Some("release one".to_string())),
        ]),
        "case \"after cutting version 1\": each revision reports its own description"
    );

    // 2. The working copy is re-described: the version already cut does not follow it.
    let updated = emu
        .update(&id, body("version-metadata", Some("working copy, edited")))
        .await;
    assert_eq!(
        updated.status, 202,
        "case \"re-describe the working copy\": expected 202, got {} {:?}",
        updated.status, updated.body
    );
    assert_eq!(
        descriptions(&emu, &id, &["DRAFT", "1"]).await,
        BTreeMap::from([
            ("DRAFT".to_string(), Some("working copy, edited".to_string())),
            ("1".to_string(), Some("release one".to_string())),
        ]),
        "case \"after re-describing the working copy\": a cut version is immutable"
    );

    // 3. A version cut with NO description, while the working copy has one: the version holds
    //    none — it does not inherit the working copy's.
    let cut = emu.create_version(&id, json!({})).await;
    assert_eq!(
        cut.status, 202,
        "case \"cut version 2 with no description\": expected 202, got {} {:?}",
        cut.status, cut.body
    );
    assert_eq!(
        descriptions(&emu, &id, &["DRAFT", "1", "2"]).await,
        BTreeMap::from([
            ("DRAFT".to_string(), Some("working copy, edited".to_string())),
            ("1".to_string(), Some("release one".to_string())),
            ("2".to_string(), None),
        ]),
        "case \"after cutting version 2 with no description\": the version holds none"
    );

    // 4. The working copy's description is cleared, and a further version is cut with a
    //    description: neither reaches the other.
    let updated = emu.update(&id, body("version-metadata", None)).await;
    assert_eq!(
        updated.status, 202,
        "case \"clear the working copy's description\": expected 202, got {} {:?}",
        updated.status, updated.body
    );
    let cut = emu
        .create_version(&id, json!({ "description": "release three" }))
        .await;
    assert_eq!(
        cut.status, 202,
        "case \"cut version 3\": expected 202, got {} {:?}",
        cut.status, cut.body
    );
    assert_eq!(
        descriptions(&emu, &id, &["DRAFT", "1", "2", "3"]).await,
        BTreeMap::from([
            ("DRAFT".to_string(), None),
            ("1".to_string(), Some("release one".to_string())),
            ("2".to_string(), None),
            ("3".to_string(), Some("release three".to_string())),
        ]),
        "case \"after cutting version 3\": every revision still holds its own description"
    );
}

/// That one answer is a 404 reporting `expected`.
fn assert_sentence(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (404, Some("ResourceNotFoundException")),
        "case {case:?}: expected 404 ResourceNotFoundException, got {} {:?}",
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
async fn a_version_a_guardrail_never_published_is_reported_as_the_missing_version() {
    let emu = emulator();
    let created = emu.create(body("version-misses", Some("published once"))).await;
    let id = created.text("guardrailId");
    let arn = created.text("guardrailArn");
    // Two cuts, the second of which is then deleted: version 2 is a number this guardrail
    // published and no longer carries, which is the same miss as one it never published.
    for step in 1..=2 {
        let cut = emu.create_version(&id, json!({})).await;
        assert_eq!(
            cut.status, 202,
            "case \"cut version {step}\": expected 202, got {} {:?}",
            cut.status, cut.body
        );
    }
    let removed = emu.delete(&id, Some("2")).await;
    assert_eq!(
        removed.status, 202,
        "case \"delete version 2\": expected 202, got {} {:?}",
        removed.status, removed.body
    );

    // The identifier spellings `GuardrailIdentifier` admits, for a guardrail this account
    // HOLDS and for one it does not.
    let unknown_arn = format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:guardrail/zzzzzzzzzzzz");
    let rows: Vec<(String, String, bool)> = vec![
        ("the bare id of a held guardrail".to_string(), id.clone(), true),
        ("the ARN of a held guardrail".to_string(), arn, true),
        (
            "the bare id of a guardrail nothing created".to_string(),
            "zzzzzzzzzzzz".to_string(),
            false,
        ),
        (
            "the ARN of a guardrail nothing created".to_string(),
            unknown_arn,
            false,
        ),
    ];

    // The versions this guardrail does not carry: the one past its highest, a far higher one,
    // and the one it published and deleted.
    for (identifier_case, identifier, held) in rows {
        for version in ["2", "3", "99999999"] {
            let case = format!("{identifier_case} at version {version}");
            let deleted = if held {
                VERSION_NOT_FOUND
            } else {
                GUARDRAIL_NOT_FOUND
            };
            assert_sentence(
                &format!("DeleteGuardrail / {case}"),
                &emu.delete(&identifier, Some(version)).await,
                deleted,
            );
            // The READ addresses the guardrail and reports a revision OF it, so a revision it
            // cannot report is reported as the guardrail not being there.
            assert_sentence(
                &format!("GetGuardrail / {case}"),
                &emu.get(&identifier, Some(version)).await,
                GUARDRAIL_NOT_FOUND,
            );
        }
    }

    // The version the guardrail DOES carry is still there: none of the refusals above
    // removed it.
    let read = emu.get(&id, Some("1")).await;
    assert_eq!(
        read.status, 200,
        "case \"version 1 after the refusals\": expected 200, got {} {:?}",
        read.status, read.body
    );
}
