// SPDX-License-Identifier: CC0-1.0

//! Pagination over one of this service's ARN-keyed registries: the opaque cursor codec,
//! the page size a request asks for, and the page walk itself.
//!
//! Every paginated read here answers over a `BTreeMap` keyed on the resource ARN, so they
//! all page the same way — one stable total order, a cursor naming the ARN the next page
//! resumes at, and a page cut at the caller's `MaxResults`. That walk lives here once so
//! two reads cannot drift apart on where a page starts or when a cursor is issued.

use std::collections::BTreeMap;
use std::ops::Bound;

/// The page a request that names no `MaxResults` gets: every record the filters admit.
///
/// `PageSize` carries no modelled range and the paginated operations document no default
/// page size, so a request that asks for no page size is answered with the whole result in
/// one page rather than cut at a size this emulator invented.
pub const UNPAGED: usize = usize::MAX;

/// Encode the ARN a page resumes at as an opaque `NextToken`.
///
/// The cursor is SELF-CONTAINED rather than a key into server-side state: minting it is
/// part of answering a read, and a read must not change what a later caller sees. Hex of
/// the ARN is opaque to a client and survives records being added or deleted between
/// pages, because the next page is resolved by ARN order, not by a saved offset.
pub fn encode_next_token(resume_at: &str) -> String {
    ::hex::encode(resume_at.as_bytes())
}

/// Decode a `NextToken` back into the ARN its page resumes at.
///
/// `None` for anything that is not a well-formed cursor (not hex, or not UTF-8) — refused by
/// the read that asked, with the sentence that read's own plane words it in
/// ([`INVALID_NEXT_TOKEN_REFUSAL`] or [`invalid_report_cursor_refusal`]). A well-formed
/// cursor naming no stored ARN simply resumes at the first ARN after it, which is an empty
/// page when none follows.
pub fn decode_next_token(token: &str) -> Option<String> {
    let bytes = ::hex::decode(token).ok()?;
    String::from_utf8(bytes).ok()
}

/// The refusal a REGISTRY read — one the model marks `@paginated`, reporting a page of the
/// records a registry holds — answers a pagination token it cannot read with.
///
/// RECORDED, and wholly FIXED text: it names neither the member that carried the token nor
/// the token itself, so every such read answers the same sentence whichever member its
/// cursor arrives in. One constant for all of them, so two cannot drift apart on it.
///
/// The REPORT reads word the same condition differently — see
/// [`invalid_report_cursor_refusal`].
pub const INVALID_NEXT_TOKEN_REFUSAL: &str = "Provided token is invalid";

/// The refusal a cost and usage REPORT read answers a pagination cursor it cannot read with.
///
/// RECORDED, and worded per PLANE rather than per service: a report read — one the model
/// leaves outside `@paginated`, cutting its own page and reporting it with `ReturnSize` and
/// `TotalSize` beside the cursor member — NAMES the input member the cursor arrived in,
/// where a registry read answers [`INVALID_NEXT_TOKEN_REFUSAL`].
///
/// `cursor_member` is the name the MODEL gives that operation's cursor member, so the
/// sentence is fixed for the operation and carries nothing from the request: neither the
/// rejected token nor any value the caller sent appears in it.
pub fn invalid_report_cursor_refusal(cursor_member: &str) -> String {
    format!("{cursor_member} is invalid")
}

/// The page size a request asks for: the caller's `MaxResults`, or [`UNPAGED`] when they
/// named none.
///
/// `Err` carries the refusal text for a page size that is not one — a count below one, or
/// one that is not a count at all. The member is a plain integer in the model, so the
/// bound is not expressible there and the refusal is the caller's to read.
///
/// That text is [`page_size_below_minimum`], the FIXED sentence Cost Explorer refuses a
/// page size under its minimum with: the minimum is the rule's own, and the rejected value
/// is NOT echoed, so every refused page size reads the same.
pub fn requested_page_size(max_results: Option<i32>) -> Result<usize, String> {
    match max_results {
        None => Ok(UNPAGED),
        Some(requested) => usize::try_from(requested)
            .ok()
            .filter(|size| *size >= MIN_PAGE_SIZE)
            .ok_or_else(page_size_below_minimum),
    }
}

/// The smallest page size a paginated read here is answered for: a page reports at least
/// one record, so a `PageSize` under one names no page at all.
pub const MIN_PAGE_SIZE: usize = 1;

/// The refusal every paginated read in this service answers a page size below
/// [`MIN_PAGE_SIZE`] with.
///
/// One sentence for every such read, so two of them cannot drift apart on it. Its only
/// number is [`MIN_PAGE_SIZE`], the rule's own limit — the rejected page size is not part
/// of it, so the text does not vary per request.
pub fn page_size_below_minimum() -> String {
    format!("Number of results per page cannot be smaller than {MIN_PAGE_SIZE}")
}

/// The refusal a report read whose `MaxResults` member is COUPLED to `SortBy` answers a
/// nonzero page size that arrived without one with.
///
/// RECORDED, and wholly FIXED text for the error class: it names neither the member nor the
/// page size the request carried, so every such refusal reads the same sentence — AWS's own
/// singular "MaxResult" and its comma splice included.
pub const MAX_RESULTS_WITHOUT_SORT_BY_REFUSAL: &str = "MaxResult parameter is not supported if you don't want to get sorted result, it will return all the results by default.";

/// Whether a request that asked for `max_results` while carrying `sort_definitions` sort
/// definitions breaks the `MaxResults`/`SortBy` coupling, and the sentence it is refused
/// with when it does.
///
/// The RULE is the `MaxResults` member's own, for the report reads whose documentation
/// states it (`smithy_query(query="doc", shape="GetCostCategoriesRequest",
/// member="MaxResults")` and the same member of `GetTagsRequest`): "You can use this field
/// only when you specify the SortBy value in the request. If you specify a nonzero
/// MaxResults without SortBy, the request fails with a ValidationException." A page size
/// is therefore meaningful only beside an ordering to cut the page out of, and a request
/// that asks for one without naming that ordering is refused rather than answered with an
/// arbitrarily ordered page.
///
/// `sort_definitions` is how many entries the request's `SortBy` list carried — zero both
/// for an absent member and for an empty list, neither of which names an ordering. It is a
/// count rather than the list itself so every operation that takes this member, whichever
/// shape its own `SortBy` is modelled as, is judged here by the one body.
///
/// It applies ONLY where the member documents this coupling: `GetDimensionValues` documents
/// the same pair the other way — "If you don't specify SortBy, Cost Explorer ignores
/// MaxResults" — so a read of that plane must not be put through this.
pub fn max_results_without_sort_by_refusal(
    max_results: Option<i32>,
    sort_definitions: usize,
) -> Option<&'static str> {
    let asked_for_a_page = max_results.is_some_and(|requested| requested != 0);
    (asked_for_a_page && sort_definitions == 0).then_some(MAX_RESULTS_WITHOUT_SORT_BY_REFUSAL)
}

/// One page of a registry: the records it reports, and the cursor that resumes after them.
#[derive(Debug)]
pub struct Page<'a, T> {
    /// The records on this page, in the registry's ARN order.
    pub records: Vec<&'a T>,
    /// The cursor the next page resumes at, present only when a record the filters admit
    /// is left over — so the last page of a result carries none.
    pub next_token: Option<String>,
}

/// One page of VALUES: the strings it reports, and the cursor that resumes after them.
///
/// The second thing a read here pages over: a registry's records ([`Page`]) when the read
/// reports resources, and a list of values when it reports the strings derived from them
/// (the cost category names and values a report answers with).
#[derive(Debug)]
pub struct ValuePage {
    /// The values on this page, in the order `values` was given in.
    pub values: Vec<String>,
    /// The cursor the next page resumes at, present only when a value is left over — so
    /// the last page of a result carries none.
    pub next_token: Option<String>,
}

/// Cut `values` into the page `resume_at` and `page_size` name.
///
/// `values` must be ASCENDING and free of duplicates, which is what makes the cursor
/// resolvable: the next page is "every value at or after this one", exactly as a
/// registry's page is "every record at or after this ARN", so a value added or removed
/// between pages neither duplicates nor skips the rest. The cursor codec is the shared
/// one, so a token issued by any read here is read back by the same reader.
pub fn page_values(values: &[String], resume_at: Option<&str>, page_size: usize) -> ValuePage {
    let mut remaining = values
        .iter()
        .filter(|value| resume_at.is_none_or(|from| value.as_str() >= from));
    let page: Vec<String> = remaining.by_ref().take(page_size).cloned().collect();
    let next_token = remaining.next().map(|value| encode_next_token(value.as_str()));

    ValuePage {
        values: page,
        next_token,
    }
}

/// Walk `registry` from the ARN `resume_at` names, reporting at most `page_size` of the
/// records `admits` accepts.
///
/// One stable total order (the ARN ordering the registry is keyed on) is what makes the
/// cursor resolvable: the next page is "everything at or after this ARN", so a record
/// created or deleted between pages neither duplicates nor skips the rest.
pub fn page<'a, T>(
    registry: &'a BTreeMap<String, T>,
    resume_at: Option<&String>,
    page_size: usize,
    admits: impl Fn(&T) -> bool,
) -> Page<'a, T> {
    let mut selected = registry
        .range::<String, _>(resume_at.map_or((Bound::Unbounded, Bound::Unbounded), |from| {
            (Bound::Included(from), Bound::Unbounded)
        }))
        .filter(|(_, record)| admits(record));

    let mut records = Vec::new();
    for (_, record) in selected.by_ref().take(page_size) {
        records.push(record);
    }
    let next_token = selected.next().map(|(arn, _)| encode_next_token(arn));

    Page {
        records,
        next_token,
    }
}
