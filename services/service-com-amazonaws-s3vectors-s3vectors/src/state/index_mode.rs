// SPDX-License-Identifier: CC0-1.0

//! Which `IndexMode` a vector index can be moved to, which mode a query of one may be
//! processed in, and the refusal for a mode that is not available.
//!
//! Two questions about the same enum. The first is ASSIGNMENT: which mode an index (or a
//! bucket's default for its indexes) can be given, decided by the vector bucket's creation
//! time ([`ModeMember::refusal_if_unsupported`]). The second is PROCESSING: which mode a
//! query may ask an index to be processed in, decided by the mode that index already
//! carries ([`query_mode_refusal`]). Both are refused in the input member the mode arrived
//! in.
//!
//! `UpdateIndexModeInput$indexMode` states both halves of the assignment rule: `ENHANCED`
//! "applies metadata filters before the vector search" and is available to every vector
//! index, while `CLASSIC` "applies metadata filters during the vector search. You can
//! specify CLASSIC only for a vector index in a vector bucket created before September
//! 30, 2026." So whether a mode can be assigned is decided by the creation time of the
//! vector BUCKET the index lives in — not by the index's own age, and not by the mode it
//! currently carries, which a request is free to re-state.
//!
//! The cutoff is a property of the stored bucket, so it is read from that bucket's
//! `creationTime` rather than from the request: a bucket created in this emulator carries
//! the instant it was created, and one of these two modes is open to its indexes forever
//! after.
//!
//! The same question governs the BUCKET-level default, which is "the mode that is
//! automatically assigned to new vector indexes in the vector bucket": a default is a
//! mode those indexes will carry, so a mode a bucket's indexes cannot be assigned cannot
//! be its default either. Both writes are gated here, and each is refused in the input
//! member it arrived in ([`ModeMember`]).

use std::time::{Duration, SystemTime};

/// The date a vector bucket has to have been created before for `CLASSIC` to be open to
/// its vector indexes — September 30, 2026, as `UpdateIndexModeInput$indexMode` documents
/// it — as a Unix timestamp: 2026-09-30T00:00:00Z, which is 20,726 days after the epoch
/// (56 years, 14 of them leap, plus the 272 days from the start of 2026). A date AWS
/// publishes, so it is spelled once, here, rather than computed.
pub const CLASSIC_CUTOFF_UNIX_SECONDS: u64 = 1_790_726_400;

/// The instant [`CLASSIC_CUTOFF_UNIX_SECONDS`] names. A function rather than a constant
/// because `SystemTime` arithmetic is not available in a constant.
pub fn classic_cutoff() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(CLASSIC_CUTOFF_UNIX_SECONDS)
}

/// Whether `CLASSIC` is open to the vector indexes of a bucket created at
/// `bucket_creation_time`: it is open to a bucket created BEFORE the cutoff and to no
/// other, so a bucket created at the cutoff instant itself is already too new.
pub fn classic_available(bucket_creation_time: SystemTime) -> bool {
    bucket_creation_time < classic_cutoff()
}

/// The `ValidationException` message for a request that asks for `CLASSIC` on a vector
/// index whose bucket is too new for it ([`classic_available`]).
///
/// AWS's own sentence for this refusal, word for word: it names the input member and the
/// vector bucket's lack of support for the mode, interpolating no value from the request
/// or from the store — the date the support turns on is in the documentation rather than
/// in the sentence. The status (400) and the error code (`ValidationException`) are the
/// requirements either way, and the refusal is attributed to the member it names, so its
/// `fieldList` carries one entry for that member ([`ModeMember`]).
pub const CLASSIC_NOT_SUPPORTED: &str = "indexMode cannot be set to CLASSIC because the \
vector bucket does not support CLASSIC mode";

/// See [`CLASSIC_NOT_SUPPORTED`]: the same refusal for the BUCKET-level member, which a
/// vector bucket's default mode is named in. It is the sentence the service words this
/// member's refusal with, not the index-level sentence with the member swapped — the two
/// differ in their wording as well as in the member they name — so it is spelled here in
/// full, interpolating no bucket name, date or mode value either.
pub const DEFAULT_CLASSIC_NOT_SUPPORTED: &str = "defaultIndexMode cannot be set to CLASSIC \
because this vector bucket does not support CLASSIC mode";

/// An input member an `IndexMode` is named in, with the sentence the service refuses an
/// unsupported mode named in it with.
///
/// `ValidationException$fieldList` is "a list of specific validation failures ... each
/// entry in the list contains a path to the field that failed validation and a detailed
/// message", so a refusal of the mode ONE member carries names that member: the two
/// halves of this struct are the `path` of that entry and the sentence both it and the
/// top-level `message` carry. The modes themselves are the model's `IndexMode` enum,
/// which every operation that takes one shares; what differs per operation is only which
/// member the mode arrived in.
pub struct ModeMember {
    /// The member as the model spells it, which is how a handler-enforced rule about one
    /// input member spells a `ValidationExceptionField$path`.
    pub path: &'static str,
    /// The sentence this member's refusal carries, top level and in its field entry.
    pub message: &'static str,
}

impl ModeMember {
    /// The refusal a request earns for naming `requested` in this member, for a vector
    /// index of a bucket created at `bucket_creation_time` — `None` when the mode is open
    /// to that bucket.
    ///
    /// `ENHANCED` is open to every vector index, so only `CLASSIC` is ever refused, and
    /// only where [`classic_available`] says the bucket is too new for it. The refusal is
    /// member-attributed, so the `ValidationException` it renders into carries both its
    /// `message` and the one `fieldList` entry naming [`ModeMember::path`].
    pub fn refusal_if_unsupported(
        &self,
        requested: &str,
        bucket_creation_time: SystemTime,
    ) -> Option<crate::state::LookupError> {
        (requested == super::INDEX_MODE_CLASSIC && !classic_available(bucket_creation_time))
            .then(|| crate::state::LookupError::invalid(self.path, self.message))
    }
}

/// The `ValidationException` message for a query that asks to be processed in `CLASSIC`
/// against a vector index in `ENHANCED` mode.
///
/// AWS's own sentence for this refusal, word for word: it names the two members the rule
/// holds between and the two modes, and interpolates nothing from the request or the store
/// — no index name, bucket name or ARN. The status (400) and the error code
/// (`ValidationException`) are the requirements either way, and the refusal is attributed
/// to the member the mode arrived in, so its `fieldList` carries one entry for
/// [`QUERY_MODE_PATH`].
pub const QUERY_MODE_CLASSIC_ON_ENHANCED: &str =
    "queryMode cannot be CLASSIC when indexMode is ENHANCED";

/// The member a query names the mode it wants to be processed in, as the model spells it:
/// the `path` of the one `fieldList` entry [`QUERY_MODE_CLASSIC_ON_ENHANCED`] carries.
pub const QUERY_MODE_PATH: &str = "queryMode";

/// The refusal a query earns for asking to be processed in `requested` against an index
/// carrying `index_mode` — `None` where that index admits the processing mode asked for.
///
/// `QueryVectorsInput$queryMode` is "the mode to use to process the query. If you don't
/// specify a query mode, the operation uses the mode that's currently configured for the
/// vector index", and of its two values `CLASSIC` "applies metadata filters during the
/// vector search. You can't specify CLASSIC for an ENHANCED index"
/// (`smithy_query(query="operation",operation="QueryVectors")`). So a query that asks an
/// `ENHANCED` index to process it the `CLASSIC` way is inadmissible — whatever the result
/// would have been — while a query naming no mode asks for the index's own mode and one
/// naming `ENHANCED` asks for the mode every index can process, so neither is ever
/// refused.
pub fn query_mode_refusal(
    requested: Option<&str>,
    index_mode: &str,
) -> Option<crate::state::LookupError> {
    (requested == Some(super::INDEX_MODE_CLASSIC) && index_mode == super::INDEX_MODE_ENHANCED)
        .then(|| {
            crate::state::LookupError::invalid(QUERY_MODE_PATH, QUERY_MODE_CLASSIC_ON_ENHANCED)
        })
}

/// The member `UpdateIndexMode` takes a vector index's new mode in.
pub const INDEX_MODE_MEMBER: ModeMember = ModeMember {
    path: "indexMode",
    message: CLASSIC_NOT_SUPPORTED,
};

/// The member `PutVectorBucketDefaultIndexMode` takes a vector bucket's default mode in.
pub const DEFAULT_INDEX_MODE_MEMBER: ModeMember = ModeMember {
    path: "defaultIndexMode",
    message: DEFAULT_CLASSIC_NOT_SUPPORTED,
};

/// The mode a vector index created in a bucket created at `bucket_creation_time` inherits
/// when that bucket's stored default is `bucket_default`.
///
/// `CreateIndex` takes no mode, so a new index carries whatever default its bucket holds —
/// but only a mode that bucket admits can be assigned to its indexes, and `ENHANCED` is
/// the mode open to every one of them. So a default the bucket could not legally hold
/// never reaches an index: the inheritance is read through the same availability predicate
/// the writes are gated on.
pub fn inherited_mode(bucket_default: &str, bucket_creation_time: SystemTime) -> String {
    if bucket_default == super::INDEX_MODE_CLASSIC && !classic_available(bucket_creation_time) {
        super::INDEX_MODE_ENHANCED.to_string()
    } else {
        bucket_default.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{INDEX_MODE_CLASSIC, INDEX_MODE_ENHANCED};

    /// A day, for stating a creation time either side of the published date.
    const DAY: Duration = Duration::from_secs(86_400);

    /// Which mode a request names, paired with where its bucket's creation time falls
    /// against the published date: the two axes the rule generalises over. The modes are
    /// every value of the model's `IndexMode` enum
    /// (`smithy_query(query="shape",shape="IndexMode")`).
    fn rows() -> Vec<(&'static str, &'static str, SystemTime, bool)> {
        vec![
            (
                "CLASSIC on a bucket created a day before the published date",
                INDEX_MODE_CLASSIC,
                classic_cutoff() - DAY,
                true,
            ),
            (
                "CLASSIC on a bucket created the second before the published date",
                INDEX_MODE_CLASSIC,
                classic_cutoff() - Duration::from_secs(1),
                true,
            ),
            (
                "CLASSIC on a bucket created at the published date, which is not before it",
                INDEX_MODE_CLASSIC,
                classic_cutoff(),
                false,
            ),
            (
                "CLASSIC on a bucket created the second after the published date",
                INDEX_MODE_CLASSIC,
                classic_cutoff() + Duration::from_secs(1),
                false,
            ),
            (
                "CLASSIC on a bucket created a day after the published date",
                INDEX_MODE_CLASSIC,
                classic_cutoff() + DAY,
                false,
            ),
            (
                "ENHANCED on a bucket created before the published date",
                INDEX_MODE_ENHANCED,
                classic_cutoff() - DAY,
                true,
            ),
            (
                "ENHANCED on a bucket created after the published date",
                INDEX_MODE_ENHANCED,
                classic_cutoff() + DAY,
                true,
            ),
            (
                "ENHANCED on a bucket created at the epoch",
                INDEX_MODE_ENHANCED,
                SystemTime::UNIX_EPOCH,
                true,
            ),
        ]
    }

    /// Each member refuses exactly the mode its bucket does not admit, and the refusal is
    /// attributed to that member: its `ValidationException` carries the member's sentence
    /// and one `fieldList` entry whose `path` is the member and whose message repeats it.
    #[test]
    fn each_member_refuses_exactly_the_mode_its_bucket_does_not_admit() {
        for member in [&INDEX_MODE_MEMBER, &DEFAULT_INDEX_MODE_MEMBER] {
            for (case, requested, created, open) in rows() {
                let refusal = member.refusal_if_unsupported(requested, created);
                assert_eq!(
                    refusal.is_none(),
                    open,
                    "case {case:?} in {:?}: the mode must be {}, got {refusal:?}",
                    member.path,
                    if open { "accepted" } else { "refused" }
                );
                if let Some(refusal) = refusal {
                    assert!(
                        !refusal.is_not_found(),
                        "case {case:?} in {:?}: the refusal is the invalid-input one, \
                         got {refusal:?}",
                        member.path
                    );
                    let rendered = refusal.validation_exception();
                    let fields: Vec<(String, String)> = rendered
                        .field_list
                        .unwrap_or_default()
                        .into_iter()
                        .map(|field| (field.path, field.message))
                        .collect();
                    assert_eq!(
                        (rendered.message.as_str(), fields.as_slice()),
                        (
                            member.message,
                            [(member.path.to_string(), member.message.to_string())].as_slice()
                        ),
                        "case {case:?} in {:?}: the refusal must name its member in \
                         fieldList and repeat the sentence",
                        member.path
                    );
                }
            }
        }
    }

    /// A query is refused exactly when it asks an index for a processing mode that index
    /// does not admit — `CLASSIC` against an `ENHANCED` index — and the refusal names the
    /// member the mode arrived in. Every other pairing of the model's `IndexMode` values,
    /// and a query naming no mode at all, is admissible.
    #[test]
    fn a_query_is_refused_exactly_the_mode_its_index_does_not_admit() {
        // (case, the mode the query names, the index's own mode, refused)
        let rows: Vec<(&str, Option<&str>, &str, bool)> = vec![
            (
                "CLASSIC asked of an ENHANCED index",
                Some(INDEX_MODE_CLASSIC),
                INDEX_MODE_ENHANCED,
                true,
            ),
            (
                "ENHANCED asked of an ENHANCED index",
                Some(INDEX_MODE_ENHANCED),
                INDEX_MODE_ENHANCED,
                false,
            ),
            (
                "CLASSIC asked of a CLASSIC index",
                Some(INDEX_MODE_CLASSIC),
                INDEX_MODE_CLASSIC,
                false,
            ),
            (
                "ENHANCED asked of a CLASSIC index",
                Some(INDEX_MODE_ENHANCED),
                INDEX_MODE_CLASSIC,
                false,
            ),
            (
                "no mode named against an ENHANCED index",
                None,
                INDEX_MODE_ENHANCED,
                false,
            ),
            (
                "no mode named against a CLASSIC index",
                None,
                INDEX_MODE_CLASSIC,
                false,
            ),
        ];

        for (case, requested, index_mode, refused) in rows {
            let refusal = query_mode_refusal(requested, index_mode);
            assert_eq!(
                refusal.is_some(),
                refused,
                "case {case:?}: the query must be {}, got {refusal:?}",
                if refused { "refused" } else { "admitted" }
            );
            if let Some(refusal) = refusal {
                assert!(
                    !refusal.is_not_found(),
                    "case {case:?}: the refusal is the invalid-input one, got {refusal:?}"
                );
                let rendered = refusal.validation_exception();
                let fields: Vec<(String, String)> = rendered
                    .field_list
                    .unwrap_or_default()
                    .into_iter()
                    .map(|field| (field.path, field.message))
                    .collect();
                assert_eq!(
                    (rendered.message.as_str(), fields.as_slice()),
                    (
                        QUERY_MODE_CLASSIC_ON_ENHANCED,
                        [(
                            QUERY_MODE_PATH.to_string(),
                            QUERY_MODE_CLASSIC_ON_ENHANCED.to_string()
                        )]
                        .as_slice()
                    ),
                    "case {case:?}: the refusal must name queryMode in fieldList and repeat \
                     the sentence"
                );
            }
        }
    }

    /// An index inherits its bucket's default only where that default is a mode the
    /// bucket's indexes can be assigned; otherwise it inherits the mode open to every
    /// index.
    #[test]
    fn an_index_inherits_only_a_mode_its_bucket_admits() {
        for (case, stored_default, created, open) in rows() {
            let expected = if open {
                stored_default
            } else {
                INDEX_MODE_ENHANCED
            };
            let inherited = inherited_mode(stored_default, created);
            assert_eq!(
                inherited, expected,
                "case {case:?}: an index created in that bucket must inherit \
                 {expected:?}, got {inherited:?}"
            );
        }
    }
}