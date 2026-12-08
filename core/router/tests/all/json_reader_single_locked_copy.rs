// SPDX-License-Identifier: CC0-1.0

//! ONE copy of the JSON reader in this workspace, at or past the release that fixes the
//! two advisories filed against the way it hands over a borrowed value.
//!
//! Nearly every service crate here parses a caller's JSON with `serde_json`, and a few of
//! them hand a record on as a BORROWED window over the caller's own bytes
//! (`serde_json::value::RawValue`, declared through the `raw_value` feature by the appflow
//! and codeartifact crates among others). Releases 1.0.154 through 1.0.156 break two
//! invariants of that window: one read through another crate's deserializer could come out
//! holding text that is not a single JSON value, which puts caller-chosen members into a
//! document this emulator wrote (RUSTSEC-2026-0649), and a document built out of such
//! windows got past the reader's nesting ceiling, which is what bounds the stack a
//! caller-supplied document costs (RUSTSEC-2026-0650). Both are fixed in 1.0.157.
//!
//! Which release a build actually links is decided by the committed `Cargo.lock`: the
//! requirement every member defers to is declared in the root manifest, which is a PINNED
//! path in this repository (no fix may change it, while `Cargo.lock` is editable), so the
//! lock entry is the only place this floor can be stated at all. A SECOND copy of the
//! reader would put an affected release back into the build beside the fixed one without a
//! single manifest changing.
//!
//! So this suite pins, on the committed lock, that it holds exactly one copy of the reader
//! at or past that release. The check is a function over text, driven once over the
//! committed lock and once over synthetic ones, so it is known to REPORT the states it is
//! there to catch rather than only to pass on the tree as it stands.
//!
//! It reads files only; it resolves nothing, starts no router and reaches no network. The
//! lock reader and the check itself come from `workspace_lockfile_covers_every_manifest`,
//! as `sql_engine_single_locked_copy` and `edwards25519_single_locked_copy` read their own
//! crates through: this suite brings only the crate, the floor and the refused release.

use crate::workspace_lockfile_covers_every_manifest::{
    committed_lock, locked_copy_reports, locked_packages, ReleaseBound,
};

/// The name the lock knows the JSON reader by: the crate the root manifest declares and
/// every member defers to.
const JSON_READER: &str = "serde_json";

/// The label the reports below carry.
const CASE: &str = "the JSON reader every service parses a caller's document with";

/// The lowest release a build of this workspace may link: the first that carries both
/// fixes.
const FLOOR: &str = "1.0.157";

/// The newest release that still carries them — the line a second locked copy, or a
/// resolution taken backwards, would put back into the build.
const REFUSED: &str = "1.0.156";

/// The bound the locked release is held to: the floor itself, and everything past it.
fn bound() -> ReleaseBound {
    ReleaseBound::AtOrPast(FLOOR)
}

/// RULE: the committed lock carries exactly ONE copy of the JSON reader, at or past the
/// release that fixes both advisories against its borrowed-window handover — so no build
/// here links a release that breaks either invariant.
#[test]
fn the_lock_carries_one_copy_of_the_json_reader_at_or_past_its_fixed_release() {
    let locked = locked_packages(&committed_lock());
    let reports = locked_copy_reports(&locked, CASE, JSON_READER, bound());
    assert!(
        reports.is_empty(),
        "case {CASE:?}: expected one locked copy of {JSON_READER:?} at or past {FLOOR}, got {} \
         report(s): {reports:#?}",
        reports.len()
    );
    // Not vacuous: the reader IS locked, and this is the version the rule is about.
    let versions = locked
        .get(JSON_READER)
        .unwrap_or_else(|| panic!("expected Cargo.lock to carry {JSON_READER:?}"));
    assert_eq!(
        versions.len(),
        1,
        "expected one locked copy of {JSON_READER:?}, got {versions:?}"
    );
}

/// RULE: the same — stated as the reader, over synthetic locks that each break the rule one
/// way, so the check above is known to fail on a second copy and on an affected one rather
/// than only to pass on the tree as it stands.
///
/// The rows differ in how many copies the lock holds and on which side of the floor each
/// one sits: the floor itself, a later release, two acceptable copies, one of each, a single
/// affected copy, the release the issue was filed against, and no copy at all.
#[test]
fn a_second_or_affected_locked_copy_is_reported() {
    // (case, the `[[package]]` entries of a synthetic lock, how many reports it owes)
    let cases = [
        (
            "one copy at the fixed release",
            "[[package]]\nname = \"serde_json\"\nversion = \"1.0.157\"\n",
            0,
        ),
        (
            "one copy past the fixed release",
            "[[package]]\nname = \"serde_json\"\nversion = \"1.1.0\"\n",
            0,
        ),
        (
            "two copies, both at or past it",
            "[[package]]\nname = \"serde_json\"\nversion = \"1.0.157\"\n\
             [[package]]\nname = \"serde_json\"\nversion = \"1.1.0\"\n",
            1,
        ),
        (
            // The state this suite exists to catch: another crate's requirement pulling an
            // affected release back in beside the fixed one.
            "two copies, one of them the newest affected release",
            "[[package]]\nname = \"serde_json\"\nversion = \"1.0.157\"\n\
             [[package]]\nname = \"serde_json\"\nversion = \"1.0.156\"\n",
            2,
        ),
        (
            "one copy, the newest affected release",
            "[[package]]\nname = \"serde_json\"\nversion = \"1.0.156\"\n",
            1,
        ),
        (
            "one copy, the release the advisories were reported against",
            "[[package]]\nname = \"serde_json\"\nversion = \"1.0.154\"\n",
            1,
        ),
        (
            "no copy at all",
            "[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\n",
            1,
        ),
    ];
    for case in cases {
        let (name, lock, expected) = case;
        let reports = locked_copy_reports(&locked_packages(lock), CASE, JSON_READER, bound());
        assert_eq!(
            reports.len(),
            expected,
            "case {name:?}: expected {expected} report(s), got {reports:#?}"
        );
    }
}

/// RULE: the same floor, stated as the release comparison the check makes, over releases
/// spanning it in both directions.
///
/// The rows are the floor itself, one step past it in each of the three components a
/// release is written in, one step below it, the newest release that carries the defects,
/// and the release the advisories were reported against.
#[test]
fn the_release_comparison_spans_the_fixed_release() {
    // (case, the release, whether a build here may link it)
    let cases = [
        ("the fixed release itself", FLOOR, true),
        ("one patch past it", "1.0.158", true),
        ("one minor past it", "1.1.0", true),
        ("one major past it", "2.0.0", true),
        ("one patch below it", "1.0.156", false),
        ("the newest affected release", REFUSED, false),
        ("the release the advisories were reported against", "1.0.154", false),
        ("the line before the defects were introduced", "1.0.153", false),
    ];
    for case in cases {
        let (name, release, allowed) = case;
        assert_eq!(
            bound().admits(release),
            Some(allowed),
            "case {name:?}: expected release {release:?} against the floor {FLOOR:?} to be \
             allowed = {allowed}, got {:?}",
            bound().admits(release)
        );
    }
    // A release that is not written as numbers is reported unreadable rather than
    // acceptable, so no check above can pass on one.
    assert_eq!(
        bound().admits("not-a-release"),
        None,
        "case \"an unreadable release\": expected no comparison at all, got {:?}",
        bound().admits("not-a-release")
    );
}
