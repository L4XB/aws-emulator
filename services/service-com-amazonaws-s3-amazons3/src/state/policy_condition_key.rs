// SPDX-License-Identifier: CC0-1.0

//! Whether the condition keys a bucket-policy statement holds its grant under are keys this
//! service answers requests for at all.
//!
//! A statement's `Condition` block compares a condition KEY against values, and a key is a
//! `<namespace>:<name>` pair whose namespace says which service answers it. A clause written
//! over a key this service's own namespace has no name for is a clause nothing can ever
//! satisfy: the request carries no value for it, so the statement it is written in grants
//! nothing (or, for a `Deny`, refuses nothing). S3 refuses such a document rather than storing
//! it, exactly as it refuses one naming an action the service does not publish
//! ([`super::policy_action_fault`]), so the caller learns of the misspelling while it is still
//! looking at the error instead of reading the document back as a valid grant.
//!
//! Only the keys of THIS service's namespace are judged, and they are judged by NAME:
//!
//! * a key of another namespace — a global `aws:` key, a directory bucket's `s3express:`
//!   key, another service's — names no value this catalogue is the authority on, so it is
//!   admitted;
//! * a key whose namespace is itself a pattern is admitted for the same reason the action
//!   reading admits one ([`super::names_a_published_action`]): the pattern reaches this
//!   service's keys among others;
//! * a key of a published FAMILY ([`PUBLISHED_CONDITION_KEY_FAMILIES`]) is named by the family
//!   together with the tag key the caller chose, so what is compared is the family it stands
//!   in.
//!
//! The reading is the document's own, so it holds for every statement of every document put on
//! the subresource rather than for the forms one request happened to use.

#[allow(unused_imports)]
use super::*;

/// How S3 words the `MalformedPolicy` of a document whose `Condition` names a condition key
/// this service publishes none of — fixed text stating the condition and nothing of the
/// request, the way the sibling action and resource refusals word theirs
/// (`::service_common::iam_policy::POLICY_INVALID_ACTION_MESSAGE` and
/// [`super::INVALID_RESOURCE_MESSAGE`]).
pub const INVALID_CONDITION_KEY_MESSAGE: &str = "Policy has an invalid condition key";

/// The first condition key `policy`'s statements name that is no condition key of this
/// service, or `None` when every one of them is.
///
/// The statements are walked in the order the document writes them and, within one, the
/// clauses in the order it writes them, so the key reported is the first a reader of the
/// document would reach, and it is reported as submitted. A text that is no policy names no
/// clause, so it carries no fault here: what makes a document unusable as a policy at all is
/// [`super::is_valid_policy_document`]'s reading, taken before this one.
#[must_use]
pub fn policy_condition_key_fault(policy: &str) -> Option<String> {
    let parsed = ::serde_json::from_str::<::serde_json::Value>(policy).ok()?;
    super::policy_statements(&parsed)?
        .iter()
        .filter_map(|statement| statement.as_object())
        .flat_map(statement_condition_keys)
        .find(|key| !names_a_published_condition_key(key))
}

/// The condition keys ONE statement compares, in the order the document writes them: the
/// member names inside each operator of its `Condition` block.
///
/// Empty for a statement holding no condition, and for one whose condition block is not an
/// object of operators — a block of that shape keys no clause, so there is no key in it to
/// read; whether such a document is a policy at all is the grammar's question
/// ([`super::bucket_policy_defect`]).
fn statement_condition_keys(
    statement: &::serde_json::Map<String, ::serde_json::Value>,
) -> Vec<String> {
    statement
        .get(CONDITION_ELEMENT)
        .and_then(::serde_json::Value::as_object)
        .map(|operators| {
            operators
                .values()
                .filter_map(::serde_json::Value::as_object)
                .flat_map(|compared| compared.keys().cloned())
                .collect()
        })
        .unwrap_or_default()
}

/// The element a statement holds its grant under, as the policy language names it.
const CONDITION_ELEMENT: &str = "Condition";

/// Whether `key` names a condition key of this service — or one this catalogue is not the
/// authority on, which is admitted (see the module docs).
///
/// The comparison folds case, because "condition key names are not case-sensitive" (IAM User
/// Guide, *IAM JSON policy elements: Condition*), so a document spelling a published key in
/// another casing names that key.
///
/// A key is a member name out of the submitted document, so it is arbitrary text: the family
/// comparison is made on the key's own `/`-delimited head
/// ([`FAMILY_SEPARATOR`]) rather than by slicing it at the family's byte length, which is the
/// idiom the sibling action reading uses ([`super::names_a_published_action`] splits before it
/// compares) and the only one that cannot be handed a byte index inside a character.
#[must_use]
pub fn names_a_published_condition_key(key: &str) -> bool {
    let Some((namespace, _)) = key.split_once(':') else {
        return true;
    };
    if namespace.contains(&super::WILDCARD_CHARACTERS[..])
        || !namespace.eq_ignore_ascii_case(S3_CONDITION_KEY_NAMESPACE)
    {
        return true;
    }
    PUBLISHED_CONDITION_KEY_NAMES
        .iter()
        .any(|published| published.eq_ignore_ascii_case(key))
        || names_a_published_family(key)
}

/// Whether `key` stands in one of the published FAMILIES: its head up to the separator is that
/// family's, and it names something BEHIND the separator — the tag key the caller chose.
fn names_a_published_family(key: &str) -> bool {
    let Some((head, named)) = key.split_once(FAMILY_SEPARATOR) else {
        return false;
    };
    !named.is_empty()
        && PUBLISHED_CONDITION_KEY_FAMILIES.iter().any(|family| {
            family
                .strip_suffix(FAMILY_SEPARATOR)
                .is_some_and(|published| published.eq_ignore_ascii_case(head))
        })
}

/// What separates a published family from the tag key a clause over it names.
const FAMILY_SEPARATOR: char = '/';

/// The namespace Amazon S3 publishes its own condition keys under, which is the one this
/// catalogue answers for.
const S3_CONDITION_KEY_NAMESPACE: &str = "s3";

/// Every condition key Amazon S3 publishes whose NAME is the whole key.
///
/// SOURCE: the Service Authorization Reference's "Condition keys for Amazon S3" table — the
/// condition-key column of every row — together with the request headers this service's own
/// model binds, since each `s3:x-amz-<header>` row of that table names one of them
/// (`x-amz-object-ownership` on `CreateBucket`, `x-amz-bucket-object-lock-enabled` on the same,
/// the four `x-amz-grant-*` headers, the server-side-encryption headers and so on). It is the
/// publication the keys this service ANSWERS are named from as well
/// (`crate::service::authorization::PUBLISHED_CONDITION_KEYS` is the subset of this catalogue a
/// request carries a value for; every one of them is a name here, asserted below). Answering a
/// key and publishing it are two questions: a key S3 publishes and this emulator cannot answer
/// still names a clause a caller may legitimately write, so a document naming it is stored.
///
/// It is read as AUTHORITATIVE — a key of this service's namespace matching no name here is
/// refused — exactly as the sibling action catalogue is ([`super::PUBLISHED_ACTIONS`]), so a
/// published key the list leaves out would refuse a document AWS stores: a key belongs here as
/// soon as the publication carries it, whether or not anything answers it.
///
/// Ascending, so a new name is filed at its place rather than appended and a duplicate cannot
/// hide in the list (asserted below).
pub const PUBLISHED_CONDITION_KEY_NAMES: &[&str] = &[
    "s3:AccessGrantsInstanceArn",
    "s3:AccessPointNetworkOrigin",
    "s3:DataAccessPointAccount",
    "s3:DataAccessPointArn",
    "s3:ExistingJobOperation",
    "s3:ExistingJobPriority",
    "s3:JobSuspendedCause",
    "s3:LocationConstraint",
    "s3:RequestJobOperation",
    "s3:RequestJobPriority",
    "s3:RequestObjectTagKeys",
    "s3:ResourceAccount",
    "s3:TlsVersion",
    "s3:VersionId",
    "s3:authType",
    "s3:delimiter",
    "s3:if-match",
    "s3:if-none-match",
    "s3:max-keys",
    "s3:object-lock-legal-hold",
    "s3:object-lock-mode",
    "s3:object-lock-remaining-retention-days",
    "s3:object-lock-retain-until-date",
    "s3:prefix",
    "s3:signatureage",
    "s3:signatureversion",
    "s3:x-amz-acl",
    "s3:x-amz-bucket-object-lock-enabled",
    "s3:x-amz-content-sha256",
    "s3:x-amz-copy-source",
    "s3:x-amz-grant-full-control",
    "s3:x-amz-grant-read",
    "s3:x-amz-grant-read-acp",
    "s3:x-amz-grant-write",
    "s3:x-amz-grant-write-acp",
    "s3:x-amz-metadata-directive",
    "s3:x-amz-object-ownership",
    "s3:x-amz-server-side-encryption",
    "s3:x-amz-server-side-encryption-aws-kms-key-id",
    "s3:x-amz-server-side-encryption-context",
    "s3:x-amz-server-side-encryption-customer-algorithm",
    "s3:x-amz-storage-class",
    "s3:x-amz-website-redirect-location",
];

/// The condition keys of the same publication whose name carries the TAG KEY the caller chose:
/// `s3:ExistingObjectTag/<key>` compares the tag a stored object carries and
/// `s3:RequestObjectTag/<key>` the tag a write asks for. Each is published as a family, so a
/// clause over one is judged by the family it stands in and the part behind the separator is
/// the caller's own tag key.
pub const PUBLISHED_CONDITION_KEY_FAMILIES: &[&str] =
    &["s3:ExistingObjectTag/", "s3:RequestObjectTag/"];

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the catalogue ascends strictly, every entry is written in this service's own
    /// namespace, and every key this service ANSWERS is one the catalogue publishes — so a key
    /// the gate answers can never be refused by the document reading.
    #[test]
    fn the_catalogue_is_ordered_and_covers_every_answered_key() {
        for pair in PUBLISHED_CONDITION_KEY_NAMES.windows(2) {
            assert!(
                pair[0] < pair[1],
                "the published names must ascend strictly: {:?} is not before {:?}",
                pair[0],
                pair[1]
            );
        }
        for key in PUBLISHED_CONDITION_KEY_NAMES {
            assert!(
                key.starts_with("s3:"),
                "case {key:?}: every row must name a key of this service's namespace"
            );
        }
        for key in PUBLISHED_CONDITION_KEY_FAMILIES {
            assert!(
                key.starts_with("s3:") && key.ends_with('/'),
                "case {key:?}: every family must name this service's namespace and end at the \
                 separator"
            );
        }
        for key in crate::service::authorization::PUBLISHED_CONDITION_KEYS {
            assert!(
                names_a_published_condition_key(key),
                "case {key:?}: every key the gate answers must be one the catalogue publishes"
            );
        }
    }

    /// RULE: a key of this service's namespace names one the service publishes; a key of any
    /// other namespace, and one whose namespace is a pattern, is admitted.
    #[test]
    fn a_published_condition_key_is_matched_by_name() {
        // Rows differ along what the rule generalises over: the namespace, the casing, the
        // family form, and the misspellings that name no key of this service.
        let rows: &[(&str, bool)] = &[
            ("s3:prefix", true),
            ("s3:Prefix", true),
            ("s3:x-amz-acl", true),
            ("s3:VersionId", true),
            // The request-header keys a bucket policy over a CREATE is written with, which the
            // catalogue publishes beside the object-write ones.
            ("s3:x-amz-object-ownership", true),
            ("s3:x-amz-bucket-object-lock-enabled", true),
            ("s3:x-amz-server-side-encryption-context", true),
            // A key the catalogue publishes that this emulator answers for no request: still a
            // clause a caller may write.
            ("s3:TlsVersion", true),
            ("s3:ExistingObjectTag/department", true),
            ("s3:existingobjecttag/Department", true),
            ("s3:RequestObjectTag/project", true),
            // Another namespace: not this catalogue's question.
            ("aws:SecureTransport", true),
            ("aws:SourceVpc", true),
            ("s3express:SessionMode", true),
            ("kms:ViaService", true),
            // No namespace at all, and a namespace that is a pattern.
            ("prefix", true),
            ("s3*:prefix", true),
            // Keys of this service's namespace that it publishes none of.
            ("s3:nosuchkey", false),
            ("s3:prefixx", false),
            ("s3:ExistingObjectTag", false),
            ("s3:ExistingObjectTag/", false),
            ("s3:", false),
            // A key whose bytes carry MULTI-BYTE characters: a member name is arbitrary text,
            // so the reading is asked about one whose length straddles a published family's and
            // whose characters do not begin where that family's bytes end.
            ("s3:ExistingObjectTag\u{1f600}", false),
            ("s3:ExistingObjectTag\u{1f600}/colour", false),
            ("s3:\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}", false),
            ("s3:ExistingObjectTag/\u{1f600}", true),
        ];
        for (key, published) in rows {
            assert_eq!(
                names_a_published_condition_key(key),
                *published,
                "case {key:?}: expected published={published}, got {}",
                names_a_published_condition_key(key)
            );
        }
    }

    /// RULE: the document reading reports the first key naming no condition key of this
    /// service, over the forms a statement and its condition block are written in.
    #[test]
    fn the_first_unpublished_condition_key_is_reported() {
        let rows: &[(&str, Option<&str>)] = &[
            (
                r#"{"Statement":[{"Effect":"Allow","Principal":"*","Action":"s3:GetObject","Resource":"arn:aws:s3:::reports/*","Condition":{"StringEquals":{"s3:prefix":"home/"}}}]}"#,
                None,
            ),
            (
                r#"{"Statement":[{"Effect":"Deny","Principal":"*","Action":"s3:GetObject","Resource":"arn:aws:s3:::reports/*","Condition":{"StringEquals":{"s3:nosuchkey":"x"}}}]}"#,
                Some("s3:nosuchkey"),
            ),
            // The statement written as the object itself, and a clause under an operator
            // carrying the existence suffix.
            (
                r#"{"Statement":{"Effect":"Deny","Principal":"*","Action":"s3:PutObject","Resource":"arn:aws:s3:::reports/*","Condition":{"StringNotEqualsIfExists":{"s3:x-amz-aclx":"private"}}}}"#,
                Some("s3:x-amz-aclx"),
            ),
            // A global key beside an unpublished one: only the unpublished one is a fault.
            (
                r#"{"Statement":[{"Effect":"Deny","Principal":"*","Action":"s3:*","Resource":"arn:aws:s3:::reports","Condition":{"Bool":{"aws:SecureTransport":"false"},"StringEquals":{"s3:Prefixes":"home/"}}}]}"#,
                Some("s3:Prefixes"),
            ),
            // A statement holding no condition has no key to be wrong about, and a text that
            // is no policy names no statement.
            (
                r#"{"Statement":[{"Effect":"Allow","Principal":"*","Action":"s3:GetObject","Resource":"arn:aws:s3:::reports/*"}]}"#,
                None,
            ),
            ("not a policy at all", None),
        ];
        for (document, expected) in rows {
            let reported = policy_condition_key_fault(document);
            assert_eq!(
                reported.as_deref(),
                *expected,
                "case {document:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}
