// SPDX-License-Identifier: CC0-1.0

//! WHICH guardrail revision a request addresses, read before this account's
//! guardrails are consulted.
//!
//! # The rules this module implements
//!
//! A request that applies a guardrail addresses it in two parts — the identifier
//! that names the guardrail and the version that selects one of its revisions — and
//! both are READ before anything is looked up: what a value addresses is a fact
//! about the value, while whether that revision exists is a fact about the account.
//!
//! **The identifier is of one Region.** Either spelling the member's `@pattern`
//! admits (`smithy_query(query="shape",shape="GuardrailIdentifier")`) addresses a
//! guardrail of the endpoint the request reached: a guardrail is a REGIONAL
//! resource, and the ARN spelling carries the Region field, so an ARN naming
//! another Region satisfies the pattern and still addresses no guardrail of this
//! endpoint — the same class as a value outside the pattern, refused in the
//! service's own words for an unreadable guardrail input
//! ([`super::GUARDRAIL_REFERENCE_FORMAT_MESSAGE`]) rather than reported as a
//! revision that is not there. Which it is cannot be decided from this account's
//! records: a guardrail of another Region may well exist there.
//!
//! **The version names a revision or it does not.** The published version
//! vocabulary is [`PUBLISHED_VERSION_PATTERN`] — a decimal version number, the
//! working revision, or the enforced one — and the WHOLE submitted value is read
//! against it, because a version reference is the value itself and not something
//! found inside one: a value that IS a decimal version number names a revision and
//! is answered by whether that revision was ever cut, whatever its digit count, since
//! how many revisions an account has cut is a fact of the account and not of the
//! reference. A value that is no such number is reported by WHAT it is: a version
//! NUMBER written from zero is a member
//! outside its constraint, reported in the per-member envelope that names the
//! member, the value and the pattern; a value carrying anything but digits — a word,
//! a number with a separator or a suffix, a named revision in the wrong case — is no
//! version reference at all and is
//! the service's own sentence for an input it cannot read
//! ([`super::INVALID_REQUEST_MESSAGE`]).
//!
//! Both halves are read by the surfaces that apply a guardrail — `ApplyGuardrail`,
//! which names them in its URI, and the invoke surfaces, which name them in their
//! guardrail headers — so no two of them can read one reference differently.

/// The version vocabulary this service publishes for `guardrailVersion`, as the
/// per-member refusal of a value outside it quotes it.
///
/// The modelled `@pattern` of the member
/// (`smithy_query(query="shape",shape="GuardrailVersion")`) is the same vocabulary
/// anchored and with the empty value admitted; what a REFUSAL quotes is this one,
/// and it names the enforced revision beside the working one.
pub const PUBLISHED_VERSION_PATTERN: &str = "(([1-9][0-9]{0,7})|(DRAFT)|(ENFORCED))";

/// The member a request names the guardrail REVISION with, as a refusal paths it.
pub const VERSION_MEMBER: &str = "guardrailVersion";

/// What a submitted `guardrailVersion` IS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionReading {
    /// It carries a version the published vocabulary admits, so it names a
    /// revision: whether that revision exists is the lookup's answer
    /// ([`super::guardrail_registry::GUARDRAIL_NOT_FOUND`]).
    NamesARevision,
    /// A version NUMBER outside the published vocabulary: the per-member
    /// constraint envelope, quoting [`PUBLISHED_VERSION_PATTERN`].
    OutsideThePattern,
    /// No version reference in any form: the service's own sentence for an input it
    /// cannot read ([`super::INVALID_REQUEST_MESSAGE`]).
    Unreadable,
}

/// The named revisions the published vocabulary admits beside a version NUMBER: the
/// working revision the control plane writes to and the account-enforced one, spelled
/// as [`PUBLISHED_VERSION_PATTERN`] names them.
const NAMED_REVISIONS: &[&str] = &[super::guardrail_registry::DRAFT_VERSION, "ENFORCED"];

/// What `value` is as a guardrail version.
///
/// The WHOLE value is read, because a version reference is the value itself: a value
/// is a version NUMBER only where every character of it is a decimal digit, and a
/// named revision only where it is that word. A number is read for what it names
/// whatever its digit count — which revisions were cut is a fact of the account, not
/// of the reference — and only a number written entirely from zero names none.
#[must_use]
pub fn read_version(value: &str) -> VersionReading {
    if NAMED_REVISIONS.contains(&value) {
        return VersionReading::NamesARevision;
    }
    // What the value IS decides how it is reported: a value made of decimal digits is
    // a version NUMBER — naming a revision unless it is written from zero, which the
    // published vocabulary admits no version written from — and a value carrying
    // anything else addresses no revision in any form.
    if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        return if value.starts_with('0') {
            VersionReading::OutsideThePattern
        } else {
            VersionReading::NamesARevision
        };
    }
    VersionReading::Unreadable
}

/// Whether `value` addresses a guardrail of the Region a request served in
/// `region` reached.
///
/// Both spellings of the reference are read ([`super::reads_as_guardrail_identifier`]);
/// the ARN spelling additionally has to name THIS Region, because each Region serves
/// its own guardrails and an ARN of another Region addresses a resource of another
/// endpoint. The bare-id spelling names no Region at all and is of the endpoint it
/// was sent to.
#[must_use]
pub fn addresses_a_guardrail_of(value: &str, region: &str) -> bool {
    if !super::reads_as_guardrail_identifier(value) {
        return false;
    }
    match ::service_common::arn::parse(value) {
        // An ARN: it addresses this endpoint's guardrails only where its Region
        // field is this Region.
        Some(_) => {
            ::service_common::arn::region_of(value, super::BEDROCK_ARN_VENDOR) == Some(region)
        }
        // The bare id spelling, which names no Region.
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a guardrail version is read as the WHOLE value against the vocabulary
    /// the service publishes — a value that IS a decimal version number names a
    /// revision whatever its digit count, a number written from zero is a member
    /// outside its constraint, and a value carrying anything but digits is no version
    /// reference at all.
    #[test]
    fn a_guardrail_version_is_read_against_the_published_vocabulary() {
        // (case, value, the reading owed)
        let rows: Vec<(&str, &str, VersionReading)> = vec![
            ("the first cut version", "1", VersionReading::NamesARevision),
            (
                "the largest version the vocabulary admits",
                "99999999",
                VersionReading::NamesARevision,
            ),
            (
                "a number one digit past it",
                "100000000",
                VersionReading::NamesARevision,
            ),
            (
                "the working revision",
                super::super::guardrail_registry::DRAFT_VERSION,
                VersionReading::NamesARevision,
            ),
            (
                "the enforced revision",
                "ENFORCED",
                VersionReading::NamesARevision,
            ),
            (
                "a number written from zero",
                "0",
                VersionReading::OutsideThePattern,
            ),
            (
                "a longer number written entirely from zero",
                "000",
                VersionReading::OutsideThePattern,
            ),
            (
                "a number written with a leading zero",
                "01",
                VersionReading::OutsideThePattern,
            ),
            (
                "a word that is no version",
                "latest",
                VersionReading::Unreadable,
            ),
            (
                "the working revision in the wrong case",
                "draft",
                VersionReading::Unreadable,
            ),
            (
                "a version written with a point",
                "v1.0",
                VersionReading::Unreadable,
            ),
            (
                "a number with a separator",
                "1.0",
                VersionReading::Unreadable,
            ),
            (
                "a named revision with a number after it",
                "DRAFT2",
                VersionReading::Unreadable,
            ),
            (
                "a number with a sign",
                "-1",
                VersionReading::Unreadable,
            ),
            ("no version at all", "", VersionReading::Unreadable),
        ];
        for (case, value, expected) in rows {
            let actual = read_version(value);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a guardrail reference addresses a guardrail of the Region the request
    /// reached — the bare id always, an ARN only where its Region field is that
    /// Region.
    #[test]
    fn a_guardrail_reference_addresses_this_regions_guardrails() {
        let id = "abcd1234efgh";
        let arn = |region: &str| format!("arn:aws:bedrock:{region}:000000000000:guardrail/{id}");
        // (case, the reference, the Region served, whether it addresses one)
        let rows: Vec<(&str, String, &str, bool)> = vec![
            ("the bare id", id.to_string(), "us-east-1", true),
            (
                "the ARN of this Region",
                arn("us-east-1"),
                "us-east-1",
                true,
            ),
            (
                "the ARN of this Region, served elsewhere",
                arn("eu-west-1"),
                "eu-west-1",
                true,
            ),
            (
                "an ARN naming another Region",
                arn("us-east-1"),
                "us-west-2",
                false,
            ),
            (
                "an ARN naming another Region of another partition spelling",
                "arn:aws-us-gov:bedrock:us-gov-west-1:000000000000:guardrail/abcd1234efgh"
                    .to_string(),
                "us-east-1",
                false,
            ),
            (
                "a value outside both spellings",
                "my-guardrail".to_string(),
                "us-east-1",
                false,
            ),
        ];
        for (case, value, region, expected) in rows {
            let actual = addresses_a_guardrail_of(&value, region);
            assert_eq!(
                actual, expected,
                "case {case:?}: {value} in {region} expected {expected}, got {actual}"
            );
        }
    }
}
