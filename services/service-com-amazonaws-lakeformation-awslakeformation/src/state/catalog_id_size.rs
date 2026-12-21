// SPDX-License-Identifier: CC0-1.0

//! The SIZE a Data Catalog identifier is held to.
//!
//! RULE: Lake Formation holds a Data Catalog identifier to a size limit of
//! [`CATALOG_ID_SIZE_LIMIT_BYTES`] BYTES, and it measures that limit over the identifier as
//! the SERVICE holds one — the account that holds the catalog, the separator, and the catalog
//! NAME the request supplied ([`super::held_catalog_id`]) — so what a request may supply at a
//! catalog name is that limit less the room the account and its separator take
//! ([`room_for_a_catalog_id`]). A value past it is invalid input, whatever the modelled error
//! of the operation that read it, and the sentence it draws names the member and the limit the
//! service states ([`catalog_id_over_size_limit`]).
//!
//! WHY the service's own rule rather than the model's: `CatalogIdString` is
//! `@length(min: 1, max: 255)` (`smithy_query(query="shape",shape="CatalogIdString")`), and
//! the boundary validator holds each member to that bound by COUNTING CHARACTERS
//! (`vendor/smithy-schema-server/src/constraints.rs`, read-only from here). Two things that
//! leaves:
//!
//! * a value of 255 characters outside the Basic Latin block — each of which is two to four
//!   bytes on the wire — satisfies the character count and is still past the size the service
//!   admits;
//! * the service admits FEWER than the modelled maximum even in bytes, because the maximum is
//!   over the identifier as it holds one: with the twelve-digit account id and its separator
//!   in front of a catalog NAME, a request-supplied name has 242 of those 255 bytes.
//!
//! The two readings only ever differ in that direction — a value within the service's limit is
//! within the character count too — so nothing this rule admits was refused before it.
//!
//! WHERE IT IS APPLIED: every request-supplied catalog identifier this store reads — the
//! `CatalogId` an operation takes directly ([`super::requested_catalog_id`]), the one it has
//! to be told outright ([`super::stated_catalog_id`]) and every catalog identifier the
//! `Resource` a grant, a revoke, a listing or an access analysis names
//! ([`validate_catalog_identifier_sizes`], reached from
//! [`super::validate_resource_identifiers`]). One rule, one wording, one place to widen it.
//!
//! A BATCH applies it per ENTRY: `BatchGrantPermissions` and `BatchRevokePermissions` read
//! each entry's resource through the same path the single-entry call reads it through
//! ([`super::plan_grant`], [`super::plan_revoke`]), so an entry naming an over-long catalog
//! identifier is reported in that batch's `Failures` with this sentence — the call itself
//! still answers 200 and the other entries are still applied.

use super::*;

/// The size limit Lake Formation holds a Data Catalog identifier to, in BYTES, and the one
/// its refusal names.
pub const CATALOG_ID_SIZE_LIMIT_BYTES: usize = 255;

/// What the account that holds a catalog is written under beside the name itself: the
/// account id and one separator, which is what leaves a request-supplied catalog name fewer
/// than [`CATALOG_ID_SIZE_LIMIT_BYTES`] bytes of the limit (see the module docs).
const CATALOG_ID_SEPARATOR_BYTES: usize = 1;

/// How many bytes of the limit a request-supplied catalog identifier may take: the limit less
/// the account that holds the catalog and the separator it is written under.
///
/// Read from the account this emulator serves rather than written as a number, so the room is
/// the limit minus what the service actually puts in front of the name
/// ([`super::held_catalog_id`]).
pub fn room_for_a_catalog_id() -> usize {
    CATALOG_ID_SIZE_LIMIT_BYTES
        .saturating_sub(::engine::emulator_account_id().len() + CATALOG_ID_SEPARATOR_BYTES)
}

/// What a catalog identifier past the limit is refused with.
///
/// Fixed text whose variable parts are the MEMBER that carried the value and the limit the
/// service states; the value itself is not echoed.
pub fn catalog_id_over_size_limit(member: &str) -> String {
    format!("{member} cannot exceed the size limit of {CATALOG_ID_SIZE_LIMIT_BYTES} bytes")
}

/// `Ok(())` when `value` — the content of `member`, or nothing when the request left it out
/// — is within the size limit, else the refusal naming that member.
///
/// The value is measured as the service HOLDS it ([`super::held_catalog_id`]), so a catalog
/// NAME is weighed with the account that holds it in front of it and an identifier already
/// written under an account is weighed as it stands.
pub fn reject_oversize_catalog_id(member: &str, value: Option<&str>) -> Result<(), String> {
    let held = value.map(|id| held_catalog_id(id, &resolve_catalog_id(None)));
    match held {
        Some(id) if id.len() > CATALOG_ID_SIZE_LIMIT_BYTES => {
            Err(catalog_id_over_size_limit(member))
        }
        _ => Ok(()),
    }
}

/// The members of `Resource`'s kinds that name a Data Catalog, i.e. that target
/// `CatalogIdString`: every kind's own `CatalogId`, the data cells filter's `TableCatalogId`
/// and the catalog's `Id` (`smithy_query(query="shape",shape="Resource")` and the shapes it
/// targets). Nothing else of a resource is a catalog identifier, so nothing else is held to
/// this size.
const CATALOG_IDENTIFIER_MEMBERS: [&str; 3] = [CATALOG_ID_MEMBER, "TableCatalogId", "Id"];

/// The members of the `Resource` a request names that name a Data Catalog, paired with what
/// the request stated at each: the member list
/// [`super::blank_members::resource_identifier_members`] reads off the model, narrowed to the
/// members that name a catalog.
fn resource_catalog_identifiers(resource: &Resource) -> Vec<(&'static str, Option<&str>)> {
    super::blank_members::resource_identifier_members(resource)
        .into_iter()
        .filter(|(member, _)| CATALOG_IDENTIFIER_MEMBERS.contains(member))
        .collect()
}

/// `Ok(())` when every catalog identifier the `Resource` a request names carries is within
/// the size limit, else the refusal naming the FIRST that is not.
pub fn validate_catalog_identifier_sizes(resource: &Resource) -> Result<(), String> {
    for (member, value) in resource_catalog_identifiers(resource) {
        reject_oversize_catalog_id(member, value)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The room an identifier has is the limit less the account and its separator, and the
    /// value is measured in BYTES: a value of as many CHARACTERS as the model admits is past
    /// it as soon as one of them takes more than a byte.
    #[test]
    fn a_catalog_id_is_measured_in_bytes_inside_the_room_it_has() {
        let room = room_for_a_catalog_id();
        let cases: [(&str, String, bool); 8] = [
            ("the account id", "123456789012".to_string(), true),
            ("a value one byte under the room", "c".repeat(room - 1), true),
            ("a value filling the room", "c".repeat(room), true),
            ("one byte past the room", "c".repeat(room + 1), false),
            (
                "the modelled maximum, which the room is smaller than",
                "c".repeat(CATALOG_ID_SIZE_LIMIT_BYTES),
                false,
            ),
            (
                "as many two-byte characters as the room has bytes",
                "é".repeat(room),
                false,
            ),
            (
                "a value filling the room but for one two-byte character",
                format!("{}é", "c".repeat(room - 1)),
                false,
            ),
            (
                "a name already written under an account, filling the whole limit",
                format!(
                    "{}:{}",
                    ::engine::emulator_account_id(),
                    "c".repeat(room)
                ),
                true,
            ),
        ];
        for (case, value, admitted) in cases {
            let answered = reject_oversize_catalog_id(CATALOG_ID_MEMBER, Some(&value));
            assert_eq!(
                answered.is_ok(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {answered:?}"
            );
            if !admitted {
                assert_eq!(
                    answered.unwrap_err(),
                    "CatalogId cannot exceed the size limit of 255 bytes",
                    "case {case:?}: expected the service's own wording"
                );
            }
        }
    }

    /// A member the request left out carries no value, so there is nothing to hold to the
    /// limit.
    #[test]
    fn an_absent_catalog_id_is_not_refused() {
        assert!(
            reject_oversize_catalog_id(CATALOG_ID_MEMBER, None).is_ok(),
            "an absent CatalogId states no value and cannot be over the limit"
        );
    }

    /// Every kind of resource that names a catalog is held to the rule, at the member that
    /// names it.
    #[test]
    fn every_catalog_identifier_of_a_resource_is_held_to_the_limit() {
        let over = "c".repeat(room_for_a_catalog_id() + 1);
        let cases: Vec<(&str, Resource, &str)> = vec![
            (
                "a database",
                Resource {
                    database: Some(DatabaseResource {
                        catalog_id: Some(over.clone()),
                        name: "warehouse".to_string(),
                    }),
                    ..Resource::default()
                },
                CATALOG_ID_MEMBER,
            ),
            (
                "the catalog itself",
                Resource {
                    catalog: Some(crate::ops::types::CatalogResource {
                        id: Some(over.clone()),
                    }),
                    ..Resource::default()
                },
                "Id",
            ),
            (
                "a data cells filter",
                Resource {
                    data_cells_filter: Some(crate::ops::types::DataCellsFilterResource {
                        table_catalog_id: Some(over.clone()),
                        database_name: Some("warehouse".to_string()),
                        table_name: Some("shipments".to_string()),
                        name: Some("rows".to_string()),
                    }),
                    ..Resource::default()
                },
                "TableCatalogId",
            ),
            (
                "an LF-tag policy",
                Resource {
                    lf_tag_policy: Some(crate::ops::types::LFTagPolicyResource {
                        catalog_id: Some(over.clone()),
                        resource_type: "DATABASE".to_string(),
                        expression: None,
                        expression_name: None,
                    }),
                    ..Resource::default()
                },
                CATALOG_ID_MEMBER,
            ),
        ];
        for (case, resource, member) in cases {
            let answered = validate_catalog_identifier_sizes(&resource);
            assert_eq!(
                answered,
                Err(catalog_id_over_size_limit(member)),
                "case {case:?}: expected the refusal naming {member}"
            );
        }
    }
}
