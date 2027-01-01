// SPDX-License-Identifier: CC0-1.0

//! The members a refused request's message names, and the ORDER they are stated in.
//!
//! A refusal of this service states one clause per violation ([`crate::service::refusal`]), and
//! those clauses are ordered by the MEMBER OF THE INPUT each is about — which is neither the
//! order the input shape declares its members in, nor its reverse, nor the order the request
//! wrote them in. What the recorded refusals of this service show instead is the order a TABLE
//! keyed on those members is walked: by ascending bucket, the bucket being the low bits of the
//! member's folded string hash at the table's own width, so a validator that holds what it found
//! per member and then enumerates that holding states them in an order that belongs to the
//! member NAMES and to nothing else.
//!
//! The TABLE is the one this tree already reads for such a holding
//! (`service_common::submitted_collections`), so the width, the hash and the reduction are not
//! written again here. The KEY is this service's: the member of the INPUT, which is the first
//! segment of the path the framework's validating walk reports, so every finding about one
//! member — one nested inside it, or inside an element of a collection it holds — is held under
//! that member and stated with it.
//!
//! Nothing about a clause is decided here: the member path, the requirement and the envelope
//! stay where they are written, and only the order the clauses are stated in is this module's.

use ::aws_smithy_schema_server::constraints::Violation;
use ::service_common::submitted_collections::{map_entry_bucket, map_entry_table_buckets};
use ::std::collections::BTreeSet;

/// `violations` in the order a table keyed on the members they name is walked.
///
/// STABLE, and over that member alone, so two findings about ONE member keep the order the walk
/// collected them in — which is what decides the order of the clauses WITHIN one member
/// ([`crate::service::refusal`]) — and only the members move. Each violation's bucket is read
/// once, in a single pass, rather than inside the comparator, and the walk hands over at most
/// its own ceiling of violations, so the work is bounded by the framework rather than by one
/// request.
#[must_use]
pub fn in_member_table_order(violations: &[Violation]) -> Vec<Violation> {
    let members: BTreeSet<&str> = violations
        .iter()
        .map(|violation| reported_member(&violation.path))
        .collect();
    let buckets = map_entry_table_buckets(members.len());
    let mut ordered: Vec<(usize, &Violation)> = violations
        .iter()
        .map(|violation| {
            (
                map_entry_bucket(reported_member(&violation.path), buckets),
                violation,
            )
        })
        .collect();
    ordered.sort_by_key(|(bucket, _)| *bucket);
    ordered
        .into_iter()
        .map(|(_, violation)| violation.clone())
        .collect()
}

/// The member of the INPUT a violation reported at `path` is about: the first segment of the
/// dotted path, whatever depth the offending value itself sat at.
fn reported_member(path: &str) -> &str {
    path.split('.').next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_schema_server::constraints::ViolationKind;

    /// One violation at `path`, the only thing the order reads.
    fn at(path: &str) -> Violation {
        Violation {
            path: path.to_owned(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        }
    }

    /// The paths of `violations` as this order states them.
    fn stated(paths: &[&str]) -> Vec<String> {
        let violations: Vec<Violation> = paths.iter().map(|path| at(path)).collect();
        in_member_table_order(&violations)
            .into_iter()
            .map(|violation| violation.path)
            .collect()
    }

    /// The order is the table's: it depends on the member NAMES alone, so it is neither the
    /// order the violations arrived in nor its reverse, and a finding nested under a member
    /// travels with that member.
    #[test]
    fn the_members_are_stated_in_the_tables_order() {
        // (case, the paths the walk reports, the paths as they must be stated)
        let rows: [(&str, &[&str], &[&str]); 6] = [
            (
                "two members the table holds the other way round from the walk",
                &["instanceArn", "resourceArn"],
                &["resourceArn", "instanceArn"],
            ),
            (
                "the same two members reported the other way round",
                &["resourceArn", "instanceArn"],
                &["resourceArn", "instanceArn"],
            ),
            (
                "a nested collection's element, held under the member that holds it",
                &[
                    "instanceArn",
                    "networkConfiguration.excludeApplicationArns.1.member",
                ],
                &[
                    "networkConfiguration.excludeApplicationArns.1.member",
                    "instanceArn",
                ],
            ),
            (
                "a nested member the table holds behind a top-level one",
                &["customerManagedPolicyReference.path", "instanceArn"],
                &["instanceArn", "customerManagedPolicyReference.path"],
            ),
            (
                "a member inside a list element, beside another top-level member",
                &["tags.1.member.key", "name"],
                &["name", "tags.1.member.key"],
            ),
            (
                "three members at once",
                &["instanceArn", "tags.1.member.key", "resourceArn"],
                &["resourceArn", "instanceArn", "tags.1.member.key"],
            ),
        ];

        for (case, reported, expected) in rows {
            let stated = stated(reported);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// Two findings about ONE member keep the order the walk collected them in, whichever of
    /// its constraints they are about and however many members the refusal names.
    #[test]
    fn findings_about_one_member_keep_the_walks_order() {
        let stated = stated(&[
            "instanceArn",
            "instanceArn",
            "tags.1.member.key",
            "tags.2.member.value",
        ]);
        assert_eq!(
            stated,
            vec![
                "instanceArn".to_owned(),
                "instanceArn".to_owned(),
                "tags.1.member.key".to_owned(),
                "tags.2.member.value".to_owned(),
            ],
            "expected the findings of one member to keep the walk's order, got {stated:?}"
        );
    }
}
