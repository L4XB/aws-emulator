// SPDX-License-Identifier: CC0-1.0

//! The rule the batch package-version write operations share: a batch is applied WHOLE, or
//! not at all — and each entry of the per-version answer carries the sentence the service
//! states for ITS code.
//!
//! `CopyPackageVersions`, `DeletePackageVersions`, `DisposePackageVersions` and
//! `UpdatePackageVersionsStatus` each name a LIST of versions and answer 200 with two
//! modelled maps — `successfulVersions` and `failedVersions`. The decision each one owes a
//! named version is its own (a version the addressed side does not hold, a revision or a
//! status precondition that does not hold, a destination that already holds it, an origin
//! configuration that blocks it), but whether the call APPLIES those decisions is a
//! property of the whole batch: one named version that cannot be written stops the call, so
//! nothing is written and every version that could have been written is reported
//! [`PACKAGE_VERSION_ERROR_SKIPPED`] instead — the modelled code
//! (`PackageVersionErrorCode` = ALREADY_EXISTS | MISMATCHED_REVISION | MISMATCHED_STATUS |
//! NOT_ALLOWED | NOT_FOUND | SKIPPED) that exists for exactly this outcome and for no
//! other.
//!
//! So a handler of this family decides every named version against the store as the call
//! found it and writes NOTHING while deciding; only once every decision is in does it
//! commit, and only when all of them succeeded. A caller using a precondition as an
//! optimistic lock therefore gets the whole transition or none of it, and the state-change
//! events the call announces are exactly the writes it made.
//!
//! ## The sentence an entry carries
//!
//! `PackageVersionError` carries two members — the code and an `errorMessage` — and the
//! message is a per-CODE sentence whose only variable parts are the version the entry is
//! keyed by and, for a precondition that did not hold, the two tokens it compared. It is
//! built HERE, once per sentence, for every operation of the family: the maps carry no other
//! per-version detail, so a caller branching on an entry reads the code and that sentence,
//! and two handlers wording one outcome differently would make the same failure
//! unrecognisable from one operation to the next. Nothing internal to the store — a
//! repository's internal id, the shape of a stored record — belongs in it: an entry reports
//! the version the REQUEST named.
//!
//! One outcome is nevertheless worded differently depending on WHICH operation reports it,
//! because CodeArtifact itself words it so: the copy, which reads one repository and writes
//! another, states [`skipped_copy`], while the three operations that write the versions of
//! ONE repository state [`skipped_version_write`]. That is why there are two functions for
//! the one code, and it is the only place this family's wording splits.

use crate::ops::types::PackageVersionError;

/// `PackageVersionErrorCode$SKIPPED`: this version could have been written, and was not,
/// because another version named by the same call could not.
pub const PACKAGE_VERSION_ERROR_SKIPPED: &str = "SKIPPED";

/// `PackageVersionErrorCode$NOT_FOUND`: the side the call reads holds no version of that
/// name.
pub const PACKAGE_VERSION_ERROR_NOT_FOUND: &str = "NOT_FOUND";

/// `PackageVersionErrorCode$ALREADY_EXISTS`: the destination already holds that version,
/// with other content.
pub const PACKAGE_VERSION_ERROR_ALREADY_EXISTS: &str = "ALREADY_EXISTS";

/// `PackageVersionErrorCode$MISMATCHED_REVISION`: the version is not at the revision the
/// caller's `versionRevisions` entry pinned.
pub const PACKAGE_VERSION_ERROR_MISMATCHED_REVISION: &str = "MISMATCHED_REVISION";

/// `PackageVersionErrorCode$MISMATCHED_STATUS`: the version is not in the status the
/// caller's `expectedStatus` pinned.
pub const PACKAGE_VERSION_ERROR_MISMATCHED_STATUS: &str = "MISMATCHED_STATUS";

/// One entry of a `failedVersions` map: the modelled error code and why.
#[must_use]
pub fn version_error(error_code: &str, error_message: String) -> PackageVersionError {
    PackageVersionError {
        error_code: Some(error_code.to_string()),
        error_message: Some(error_message),
    }
}

/// The entry a version the addressed side holds no record of carries.
#[must_use]
pub fn not_found(version: &str) -> PackageVersionError {
    version_error(
        PACKAGE_VERSION_ERROR_NOT_FOUND,
        format!("Could not find version {version}"),
    )
}

/// The entry a version the destination already holds, with content other than the source's,
/// carries.
#[must_use]
pub fn already_exists(version: &str) -> PackageVersionError {
    version_error(
        PACKAGE_VERSION_ERROR_ALREADY_EXISTS,
        format!("Version {version} already exists"),
    )
}

/// The entry a version the stopped COPY did not act on carries.
///
/// The sentence states only that this version was not acted on: the reason is ANOTHER
/// version's failure, which the entry for that version already carries.
#[must_use]
pub fn skipped_copy(version: &str) -> PackageVersionError {
    version_error(
        PACKAGE_VERSION_ERROR_SKIPPED,
        format!("Version {version} was skipped"),
    )
}

/// The entry a version the stopped delete, disposal or status move did not act on carries —
/// the same outcome as [`skipped_copy`], worded as the operations that write the versions of
/// ONE repository word it.
#[must_use]
pub fn skipped_version_write(version: &str) -> PackageVersionError {
    version_error(
        PACKAGE_VERSION_ERROR_SKIPPED,
        format!("version {version} is skipped"),
    )
}

/// The entry a version whose stored revision is not the one the request pinned carries.
///
/// Both tokens are reported, labelled: `current` is the revision the version is actually
/// at, read off the stored record, and `expected` is the one the request's
/// `versionRevisions` entry named — the pair a caller needs to re-pin and retry.
#[must_use]
pub fn mismatched_revision(current: &str, expected: &str) -> PackageVersionError {
    version_error(
        PACKAGE_VERSION_ERROR_MISMATCHED_REVISION,
        format!("current revision: {current}, expected revision: {expected}"),
    )
}

/// The entry a version whose stored status is not the one the request pinned carries.
///
/// The same labelled pair as [`mismatched_revision`], for the other precondition of this
/// family: `current` is the status the version is actually in, read off the stored record,
/// and `expected` is the one the request's `expectedStatus` named. It is the only place these
/// operations report the status a version is in, which is what a caller re-issuing the call
/// with the right precondition needs.
#[must_use]
pub fn mismatched_status(current: &str, expected: &str) -> PackageVersionError {
    version_error(
        PACKAGE_VERSION_ERROR_MISMATCHED_STATUS,
        format!("current status: {current}, expected status: {expected}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every entry carries its modelled code and the fixed sentence of that code, with
    /// the version from the request as its only variable part — whichever operation of the
    /// family reports it. The rows differ along the version string's shape.
    #[test]
    fn each_entry_carries_its_code_and_that_codes_sentence() {
        for version in ["1.0.0", "2.4.0-rc.1", "10.20.30", "0.0.1+build.7"] {
            for (entry, code, expected) in [
                (
                    not_found(version),
                    PACKAGE_VERSION_ERROR_NOT_FOUND,
                    format!("Could not find version {version}"),
                ),
                (
                    already_exists(version),
                    PACKAGE_VERSION_ERROR_ALREADY_EXISTS,
                    format!("Version {version} already exists"),
                ),
                (
                    skipped_copy(version),
                    PACKAGE_VERSION_ERROR_SKIPPED,
                    format!("Version {version} was skipped"),
                ),
                (
                    skipped_version_write(version),
                    PACKAGE_VERSION_ERROR_SKIPPED,
                    format!("version {version} is skipped"),
                ),
            ] {
                assert_eq!(
                    entry.error_code.as_deref(),
                    Some(code),
                    "case {version:?}/{code}: expected the modelled code, got {:?}",
                    entry.error_code
                );
                assert_eq!(
                    entry.error_message.as_deref(),
                    Some(expected.as_str()),
                    "case {version:?}/{code}: expected {expected:?}, got {:?}",
                    entry.error_message
                );
            }
        }
    }

    /// RULE: a revision mismatch reports the revision the version IS at and the one the
    /// request pinned, each in its own labelled slot.
    #[test]
    fn a_revision_mismatch_reports_both_tokens() {
        for (current, expected) in [
            ("AAAA/BBBB+CCCC=", "DDDD/EEEE+FFFF="),
            ("r1", "r2"),
            ("one-token", "another-token"),
        ] {
            let entry = mismatched_revision(current, expected);
            assert_eq!(
                entry.error_code.as_deref(),
                Some(PACKAGE_VERSION_ERROR_MISMATCHED_REVISION),
                "case {current:?}: expected the modelled code, got {:?}",
                entry.error_code
            );
            let want = format!("current revision: {current}, expected revision: {expected}");
            assert_eq!(
                entry.error_message.as_deref(),
                Some(want.as_str()),
                "case {current:?}: expected {want:?}, got {:?}",
                entry.error_message
            );
        }
    }

    /// RULE: a status mismatch reports the same labelled pair — the status the version IS in
    /// and the one the request pinned. The rows span the `PackageVersionStatus` values a
    /// precondition compares.
    #[test]
    fn a_status_mismatch_reports_both_statuses() {
        for (current, expected) in [
            ("Published", "Archived"),
            ("Unlisted", "Published"),
            ("Archived", "Unfinished"),
        ] {
            let entry = mismatched_status(current, expected);
            assert_eq!(
                entry.error_code.as_deref(),
                Some(PACKAGE_VERSION_ERROR_MISMATCHED_STATUS),
                "case {current:?}: expected the modelled code, got {:?}",
                entry.error_code
            );
            let want = format!("current status: {current}, expected status: {expected}");
            assert_eq!(
                entry.error_message.as_deref(),
                Some(want.as_str()),
                "case {current:?}: expected {want:?}, got {:?}",
                entry.error_message
            );
        }
    }
}
