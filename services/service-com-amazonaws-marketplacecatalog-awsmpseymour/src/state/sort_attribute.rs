// SPDX-License-Identifier: CC0-1.0

//! The one `Sort$SortBy` decision every list of this service makes: the
//! attribute a page is ordered by, defaulted and judged in one place.
//!
//! The sibling of the other cross-operation list decisions this crate holds in
//! one place each — the page size ([`page_size`]), the page token
//! ([`page_offset`]), the sort DIRECTION ([`sorts_descending`]) and the
//! `FilterList` rule ([`filter_predicates`]) — so a list operation asks for the
//! attribute to order by rather than spelling the default and the refusal out
//! again.

use super::*;

/// The attribute a `Sort$SortBy` asks a list to order its page by, or the
/// modelled `ValidationException` that refuses the member.
///
/// `Sort$SortBy` names an attribute the list being called orders by, and its
/// doc publishes the attributes each list supports, marking one of them the
/// default ("For `ListEntities`, supported attributes include
/// `LastModifiedDate` (default) and `EntityId`", "For `ListChangeSets`,
/// supported attributes include `StartTime` and `EndTime`") — so a request
/// naming one of the attributes that list publishes is ordered on it, a request
/// naming none takes the first attribute the list publishes, and a request
/// naming anything else names no attribute that list can order by and is the
/// one [`invalid_sort_by`] fault. This is the one place that decision is made,
/// so each list operation defaults and judges a `Sort$SortBy` the same way:
/// `published` is the attributes the list being called publishes, the default
/// first, and `asked` the member as the request carried it.
///
/// The member is judged HERE rather than at the boundary walk (`skip_validation`
/// on `Sort`): a boundary refusal takes the protocol's status, where this
/// service answers the modelled `ValidationException` and its 422 for an
/// attribute outside the set the list publishes.
///
/// Every list of this service publishes at least one attribute, and a set that
/// published none would order a page by nothing: the decision then refuses
/// rather than assuming an attribute, so no request reaches the paging
/// arithmetic with an attribute the list does not publish.
pub fn sort_attribute(
    published: &[&str],
    asked: Option<String>,
) -> Result<String, ValidationException> {
    let sort_by = match asked {
        Some(asked) => asked,
        None => published.first().copied().unwrap_or_default().to_string(),
    };
    if !published.contains(&sort_by.as_str()) {
        return Err(invalid_sort_by(&sort_by));
    }
    Ok(sort_by)
}
