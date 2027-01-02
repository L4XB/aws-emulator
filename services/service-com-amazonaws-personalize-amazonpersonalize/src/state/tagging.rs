// SPDX-License-Identifier: CC0-1.0

//! Resolving a resource ARN to the tags this service holds for the resource it addresses,
//! and the tag set a tag write leaves behind.
//!
//! Amazon Personalize's tagging operations name a resource by its ARN ALONE — no member
//! says which KIND of resource that is — so the resolution is one walk over every map the
//! store holds rather than a per-kind lookup written into each tagging handler. The tags
//! live on the same record every other read of that resource reports from — written there
//! by the create that was given them and by every later tag write — so a tag listing and a
//! describe can never disagree about one resource.

use super::{
    arn_generic_not_found_message, resource_not_found_message,
    ComAmazonawsPersonalizeAmazonpersonalizeState, MissingResource,
};
use crate::ops::types::Tag;

/// How many colon-separated fields precede an ARN's resource field:
/// `arn:<partition>:<service>:<region>:<account>:<resource>`.
const ARN_FIELDS_BEFORE_RESOURCE: usize = 5;

/// How many tags one resource holds at most: "The request contains more tag keys than can
/// be associated with a resource (50 tag keys per resource)"
/// (`smithy_query(query="shape", shape="TooManyTagKeysException")`).
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// The tags this store holds for the resource `arn` addresses, or `None` when it addresses
/// no resource the store holds.
///
/// A resource the store DOES hold but keeps no tags for resolves to an empty list rather
/// than to `None`: a schema is such a resource, because `CreateSchema` takes no `tags`
/// member at all (`smithy_query(query="operation", operation="CreateSchema")`), so a
/// schema exists and holds no tags until one is attached. `None` is reserved for an ARN
/// that addresses nothing, which is the only case a tagging call refuses as a missing
/// resource.
pub fn tags_of(
    state: &ComAmazonawsPersonalizeAmazonpersonalizeState,
    arn: &str,
) -> Option<Vec<Tag>> {
    stored_tags(state, arn).cloned()
}

/// Which KIND of resource this store holds under `arn`, or `None` when it holds none.
///
/// Resolved from the STORE rather than from the ARN's own text ([`resource_kind`]): a
/// solution and a VERSION of one are addressed inside the same `solution/...` ARN space,
/// so only the map that actually holds the record says which of them an ARN addresses.
///
/// [`MissingResource`] is this service's resource-KIND enum, reused here rather than
/// duplicated; it is named for the refusal it words, not for the resource's presence.
fn held_resource(
    state: &ComAmazonawsPersonalizeAmazonpersonalizeState,
    arn: &str,
) -> Option<MissingResource> {
    if state.schemas.contains_key(arn) {
        Some(MissingResource::Schema)
    } else if state.dataset_groups.contains_key(arn) {
        Some(MissingResource::DatasetGroup)
    } else if state.datasets.contains_key(arn) {
        Some(MissingResource::Dataset)
    } else if state.event_trackers.contains_key(arn) {
        Some(MissingResource::EventTracker)
    } else if state.dataset_import_jobs.contains_key(arn) {
        Some(MissingResource::DatasetImportJob)
    } else if state.dataset_export_jobs.contains_key(arn) {
        Some(MissingResource::DatasetExportJob)
    } else if state.solutions.contains_key(arn) {
        Some(MissingResource::Solution)
    } else if state.solution_versions.contains_key(arn) {
        Some(MissingResource::SolutionVersion)
    } else if state.campaigns.contains_key(arn) {
        Some(MissingResource::Campaign)
    } else if state.filters.contains_key(arn) {
        Some(MissingResource::Filter)
    } else if state.recommenders.contains_key(arn) {
        Some(MissingResource::Recommender)
    } else if state.batch_segment_jobs.contains_key(arn) {
        Some(MissingResource::BatchSegmentJob)
    } else {
        None
    }
}

/// The tag list held on the record `arn` keys, for every kind of resource this store
/// holds. Each map is keyed by that resource's own ARN, so at most one of them can answer.
fn stored_tags<'a>(
    state: &'a ComAmazonawsPersonalizeAmazonpersonalizeState,
    arn: &str,
) -> Option<&'a Vec<Tag>> {
    Some(match held_resource(state, arn)? {
        MissingResource::Schema => &state.schemas.get(arn)?.tags,
        MissingResource::DatasetGroup => &state.dataset_groups.get(arn)?.tags,
        MissingResource::Dataset => &state.datasets.get(arn)?.tags,
        MissingResource::EventTracker => &state.event_trackers.get(arn)?.tags,
        MissingResource::DatasetImportJob => &state.dataset_import_jobs.get(arn)?.tags,
        MissingResource::DatasetExportJob => &state.dataset_export_jobs.get(arn)?.tags,
        MissingResource::Solution => &state.solutions.get(arn)?.tags,
        MissingResource::SolutionVersion => &state.solution_versions.get(arn)?.tags,
        MissingResource::Campaign => &state.campaigns.get(arn)?.tags,
        MissingResource::Filter => &state.filters.get(arn)?.tags,
        MissingResource::Recommender => &state.recommenders.get(arn)?.tags,
        MissingResource::BatchSegmentJob => &state.batch_segment_jobs.get(arn)?.tags,
        // A metric attribution holds no tags: `CreateMetricAttribution` takes no `tags`
        // member and no tagging call reaches one, so [`held_resource`] never answers this
        // kind and the arm resolves to the missing-resource answer every unaddressed ARN
        // reads.
        MissingResource::MetricAttribution => return None,
    })
}

/// The same tag list, to WRITE: what a tag mutation edits, so the set it leaves behind is
/// the one [`tags_of`] reports and every other read of that resource carries.
///
/// `None` for an ARN that addresses no resource this store holds — the one case a tagging
/// call refuses ([`not_found_message`]).
pub fn tags_mut<'a>(
    state: &'a mut ComAmazonawsPersonalizeAmazonpersonalizeState,
    arn: &str,
) -> Option<&'a mut Vec<Tag>> {
    Some(match held_resource(state, arn)? {
        MissingResource::Schema => &mut state.schemas.get_mut(arn)?.tags,
        MissingResource::DatasetGroup => &mut state.dataset_groups.get_mut(arn)?.tags,
        MissingResource::Dataset => &mut state.datasets.get_mut(arn)?.tags,
        MissingResource::EventTracker => &mut state.event_trackers.get_mut(arn)?.tags,
        MissingResource::DatasetImportJob => &mut state.dataset_import_jobs.get_mut(arn)?.tags,
        MissingResource::DatasetExportJob => &mut state.dataset_export_jobs.get_mut(arn)?.tags,
        MissingResource::Solution => &mut state.solutions.get_mut(arn)?.tags,
        MissingResource::SolutionVersion => &mut state.solution_versions.get_mut(arn)?.tags,
        MissingResource::Campaign => &mut state.campaigns.get_mut(arn)?.tags,
        MissingResource::Filter => &mut state.filters.get_mut(arn)?.tags,
        MissingResource::Recommender => &mut state.recommenders.get_mut(arn)?.tags,
        MissingResource::BatchSegmentJob => &mut state.batch_segment_jobs.get_mut(arn)?.tags,
        // See [`stored_tags`]: a metric attribution keeps no tag list to hand out.
        MissingResource::MetricAttribution => return None,
    })
}

/// `held` with `submitted` applied as an UPSERT: a key already held takes the submitted
/// value in the position it already occupies, and a key not held is appended in the order
/// the request lists it. Submitting the same key twice leaves the last value, the same way
/// two successive tag calls would.
pub fn upserted(held: &[Tag], submitted: &[Tag]) -> Vec<Tag> {
    let mut merged = held.to_vec();
    for tag in submitted {
        match merged.iter_mut().find(|held| held.tag_key == tag.tag_key) {
            Some(held) => held.tag_value.clone_from(&tag.tag_value),
            None => merged.push(tag.clone()),
        }
    }
    merged
}

/// `held` with every tag whose key `keys` names removed; the survivors keep the order they
/// were held in, and a key the resource does not hold removes nothing.
pub fn without_keys(held: &[Tag], keys: &[String]) -> Vec<Tag> {
    held.iter()
        .filter(|tag| !keys.contains(&tag.tag_key))
        .cloned()
        .collect()
}

/// The kind of resource the resource field of `arn` names, or `None` when it names none
/// this service addresses.
///
/// The kind is the resource field's first `/`-separated segment — the same segment this
/// service's own ARN minting writes ([`super::dataset_group_arn`] and the per-kind
/// minters beside it) — so an ARN's own text says what kind of resource it addresses.
pub fn resource_kind(arn: &str) -> Option<MissingResource> {
    let resource = arn
        .splitn(ARN_FIELDS_BEFORE_RESOURCE + 1, ':')
        .nth(ARN_FIELDS_BEFORE_RESOURCE)?;
    match resource.split('/').next()? {
        "schema" => Some(MissingResource::Schema),
        "dataset-group" => Some(MissingResource::DatasetGroup),
        "dataset" => Some(MissingResource::Dataset),
        // A solution and a VERSION of one are addressed inside the same `solution/...`
        // ARN space — a version's ARN is its solution's with the version id appended — and
        // both read the same not-found sentence, so either resolves as the solution it
        // names.
        "solution" => Some(MissingResource::Solution),
        "campaign" => Some(MissingResource::Campaign),
        "filter" => Some(MissingResource::Filter),
        "event-tracker" => Some(MissingResource::EventTracker),
        "dataset-import-job" => Some(MissingResource::DatasetImportJob),
        "dataset-export-job" => Some(MissingResource::DatasetExportJob),
        "batch-segment-job" => Some(MissingResource::BatchSegmentJob),
        _ => None,
    }
}

/// What a tagging call whose ARN addresses no resource answers: the not-found sentence
/// Amazon Personalize words for the KIND the ARN names, the same sentence a READ of that
/// kind reads — a tagging call resolves the resource it tags rather than deleting it, so it
/// is worded like a reference and not like that kind's own delete
/// ([`super::delete_not_found_message`]).
///
/// An ARN naming a kind this service holds no resources of reads the Arn-generic sentence,
/// so the refusal is the same whether the kind is one this emulator keeps a map for.
pub fn not_found_message(arn: &str) -> String {
    match resource_kind(arn) {
        Some(kind) => resource_not_found_message(kind, arn),
        None => arn_generic_not_found_message(arn),
    }
}

#[cfg(test)]
mod tests {
    use super::{not_found_message, resource_kind, upserted, without_keys, MissingResource};
    use crate::ops::types::Tag;

    /// A tag, as a record holds it.
    fn tag(key: &str, value: &str) -> Tag {
        Tag {
            tag_key: key.to_string(),
            tag_value: value.to_string(),
        }
    }

    /// The key/value pairs of a tag list, in order — what an assertion compares.
    fn pairs(tags: &[Tag]) -> Vec<(String, String)> {
        tags.iter()
            .map(|tag| (tag.tag_key.clone(), tag.tag_value.clone()))
            .collect()
    }

    /// One row of the upsert table: what the resource holds, what the request submits, and
    /// the key/value pairs the merged set must carry, in order.
    struct UpsertRow {
        case: &'static str,
        held: Vec<Tag>,
        submitted: Vec<Tag>,
        expected: Vec<(&'static str, &'static str)>,
    }

    /// An upsert re-values the keys the resource already holds WHERE IT HOLDS THEM and
    /// appends the ones it does not, whatever the submitted list's own order and length.
    #[test]
    fn an_upsert_re_values_held_keys_in_place_and_appends_new_ones() {
        // The rows vary what the rule generalises over: how many keys are held and
        // submitted, whether each submitted key is held already, the POSITION a re-valued
        // key occupies, and a key submitted twice in one request.
        let rows = vec![
            UpsertRow {
                case: "nothing submitted",
                held: vec![tag("a", "1")],
                submitted: vec![],
                expected: vec![("a", "1")],
            },
            UpsertRow {
                case: "nothing held",
                held: vec![],
                submitted: vec![tag("a", "1")],
                expected: vec![("a", "1")],
            },
            UpsertRow {
                case: "one key re-valued and one added",
                held: vec![tag("a", "1"), tag("b", "2")],
                submitted: vec![tag("a", "9"), tag("c", "3")],
                expected: vec![("a", "9"), ("b", "2"), ("c", "3")],
            },
            UpsertRow {
                case: "the LAST held key re-valued",
                held: vec![tag("a", "1"), tag("b", "2")],
                submitted: vec![tag("b", "9")],
                expected: vec![("a", "1"), ("b", "9")],
            },
            UpsertRow {
                case: "every held key re-valued, in the reverse order",
                held: vec![tag("a", "1"), tag("b", "2"), tag("c", "3")],
                submitted: vec![tag("c", "9"), tag("b", "8"), tag("a", "7")],
                expected: vec![("a", "7"), ("b", "8"), ("c", "9")],
            },
            UpsertRow {
                case: "one key submitted twice",
                held: vec![],
                submitted: vec![tag("a", "1"), tag("a", "2")],
                expected: vec![("a", "2")],
            },
            UpsertRow {
                case: "a key re-valued to the empty value",
                held: vec![tag("a", "1")],
                submitted: vec![tag("a", "")],
                expected: vec![("a", "")],
            },
        ];

        for row in rows {
            let merged = upserted(&row.held, &row.submitted);
            let expected: Vec<(String, String)> = row
                .expected
                .into_iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect();
            let case = row.case;
            assert_eq!(
                pairs(&merged),
                expected,
                "case {case:?}: expected the submitted tags upserted onto the held ones, \
                 got {:?}",
                pairs(&merged)
            );
        }
    }

    /// A removal deletes exactly the named keys and leaves the survivors in the order they
    /// were held, whether or not the resource holds each named key.
    #[test]
    fn a_removal_deletes_exactly_the_named_keys() {
        let held = vec![tag("a", "1"), tag("b", "2"), tag("c", "3")];
        // The rows vary how many keys are named, whether each is held, and whether a key
        // is named twice.
        let rows: Vec<(&str, Vec<&str>, Vec<&str>)> = vec![
            ("no key named", vec![], vec!["a", "b", "c"]),
            ("one held key", vec!["b"], vec!["a", "c"]),
            ("every held key", vec!["a", "b", "c"], vec![]),
            ("a key the resource does not hold", vec!["z"], vec!["a", "b", "c"]),
            ("a held key and an absent one", vec!["a", "z"], vec!["b", "c"]),
            ("the same key named twice", vec!["c", "c"], vec!["a", "b"]),
        ];

        for (case, keys, expected) in rows {
            let keys: Vec<String> = keys.into_iter().map(str::to_string).collect();
            let survivors = without_keys(&held, &keys);
            let surviving_keys: Vec<String> = survivors
                .iter()
                .map(|tag| tag.tag_key.clone())
                .collect();
            assert_eq!(
                surviving_keys,
                expected
                    .into_iter()
                    .map(str::to_string)
                    .collect::<Vec<String>>(),
                "case {case:?}: expected only the keys the removal did not name, got \
                 {surviving_keys:?}"
            );
        }
    }

    /// Every kind of resource this service mints an ARN for, the segment its ARN carries
    /// and the kind that segment resolves to. Source: the ARN minters in `src/state.rs`,
    /// `src/state/trackers.rs`, `src/state/export.rs` and `src/state/pipeline.rs`.
    const KIND_CATALOG: &[(&str, MissingResource)] = &[
        ("schema/a-schema", MissingResource::Schema),
        ("dataset-group/a-group", MissingResource::DatasetGroup),
        ("dataset/a-group/INTERACTIONS", MissingResource::Dataset),
        ("solution/a-solution", MissingResource::Solution),
        ("solution/a-solution/00000001", MissingResource::Solution),
        ("campaign/a-campaign", MissingResource::Campaign),
        ("filter/a-filter", MissingResource::Filter),
        ("event-tracker/a-tracker", MissingResource::EventTracker),
        (
            "dataset-import-job/a-job",
            MissingResource::DatasetImportJob,
        ),
        (
            "dataset-export-job/a-job",
            MissingResource::DatasetExportJob,
        ),
    ];

    /// The resource field of an ARN says which kind of resource it addresses, for every
    /// kind this service mints an ARN for.
    #[test]
    fn an_arns_resource_field_names_its_kind() {
        for (resource, expected) in KIND_CATALOG {
            let arn = format!("arn:aws:personalize:us-east-1:000000000000:{resource}");
            let resolved = resource_kind(&arn);
            assert_eq!(
                resolved,
                Some(*expected),
                "case {resource:?}: expected the kind the resource field names, got \
                 {resolved:?}"
            );
            let message = not_found_message(&arn);
            assert!(
                message.contains(&arn),
                "case {resource:?}: the not-found sentence names the ARN asked about, got \
                 {message:?}"
            );
        }
    }

    /// A resource field naming a kind this service does not address resolves to no kind,
    /// and its not-found sentence is the Arn-generic one — so the wording never says which
    /// kinds this emulator keeps resources of.
    #[test]
    fn an_unaddressed_resource_field_reads_the_arn_generic_sentence() {
        // One kind Amazon Personalize itself has (a recommender), one of another service,
        // one with no `/` at all, and an ARN whose resource field is missing entirely.
        let cases = [
            "arn:aws:personalize:us-east-1:000000000000:recommender/a-recommender",
            "arn:aws:personalize:us-east-1:000000000000:metric-attribution/an-attribution",
            "arn:aws:personalize:us-east-1:000000000000:something",
            "arn:aws:personalize:us-east-1:000000000000",
        ];
        for case in cases {
            assert_eq!(
                resource_kind(case),
                None,
                "case {case:?}: expected no kind for a resource field this service does \
                 not address"
            );
            let message = not_found_message(case);
            assert_eq!(
                message,
                format!("Resource Arn {case} does not exist."),
                "case {case:?}: expected the Arn-generic sentence, got {message:?}"
            );
        }
    }
}
