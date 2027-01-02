// SPDX-License-Identifier: CC0-1.0

//! The CURSOR a listing paged by `Marker`/`NextMarker` resumes at: which marker a listing
//! issues, and where the page a caller sends one back resumes.
//!
//! Every listing of this API that pages on that pair walks a store keyed by the listed
//! resource's own id, so the order is total and a marker names a RECORD of it. Two rules decide
//! what a caller sees, and both live here so no two listings can word them differently:
//!
//! * the marker a truncated page ISSUES is the id of the LAST record that page served, and the
//!   page fetched with it resumes STRICTLY AFTER that record — so a caller keeping a cursor of
//!   its own ("the last id I saw") resumes where the service does, and no record is served
//!   twice;
//! * a marker identifies a page of the listing only when the listing holds the record it names,
//!   so a value the listing never issued identifies no page of it and is REFUSED
//!   ([`invalid_marker`]) rather than answered with a page taken from somewhere else — an empty
//!   page is how a listing says it has ENDED, which is not what a stale, truncated or fabricated
//!   cursor means. A listing holding NO record at all is the one case that judges no marker:
//!   there are no records for a cursor to be judged against, so the request is served the empty
//!   final page it would be served without one ([`marked_page`]).
//!
//! That is the same rule the listings paged by an opaque `NextToken` follow — a cursor the
//! service never issued names no page and is refused ([`invalid_pagination_token`]) — and only
//! the sentence the two classes are refused in differs.
//!
//! A marker is judged against the SAME order the page is taken from, filters included: a
//! cursor positions a listing, and a listing scoped to a delegation set, to a health check
//! source or to anything else is a different order from the account-wide one, so a marker of
//! one of them is not a marker of another.

use std::cmp::Ordering;

use super::InvalidInput;

/// The modelled `InvalidInput` (HTTP 400) a listing paged by an opaque `NextToken` refuses a
/// token it never minted with.
///
/// MESSAGELESS, which is the other half of the cursor rule above: Route 53 reports a pagination
/// token that identifies no page of a listing as the error's identity alone — the `Error`
/// element carries `Type` and `Code` and no `Message` child — so this shape's optional `message`
/// member is left unset and the serializer emits no element for it. The `InvalidInput` SHAPE's
/// own documentation sentence documents the error CLASS, not a sentence the service sends, so it
/// is never promoted into the wire body.
///
/// The ONE place this service words that refusal, so the listings that page on a token cannot
/// word it differently.
#[must_use]
pub fn invalid_pagination_token() -> InvalidInput {
    InvalidInput { message: None }
}

/// The sentence a listing paged by `Marker`/`NextMarker` refuses a marker it never issued with.
///
/// FIXED TEXT for the class: it names neither the marker the request carried nor the listing it
/// was sent to, so every refused marker of every such listing earns byte-for-byte the same body.
const UNISSUED_MARKER_MESSAGE: &str = "The specified marker is not valid.";

/// The modelled `InvalidInput` (HTTP 400) a listing paged by `Marker`/`NextMarker` refuses a
/// marker that identifies no page of it with.
///
/// The ONE place this service words that refusal, so no two marker-paged listings can word it
/// differently.
#[must_use]
pub fn invalid_marker() -> InvalidInput {
    InvalidInput {
        message: Some(UNISSUED_MARKER_MESSAGE.to_string()),
    }
}

/// ONE page of a listing: the records it serves, and the marker the next page resumes after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkedPage<T> {
    /// The records this page serves, in the listing's own order.
    pub items: Vec<T>,
    /// The `NextMarker` this page issues — the id of the LAST record it served — for a page
    /// more records follow, and `None` for the final page of the listing, which has nothing
    /// to resume after.
    pub next_marker: Option<String>,
}

impl<T> MarkedPage<T> {
    /// Whether more records follow this page, which is the `IsTruncated` it reports: a page
    /// issues a marker exactly when there is something past it to resume at.
    #[must_use]
    pub fn is_truncated(&self) -> bool {
        self.next_marker.is_some()
    }
}

/// The page of `records` a request carrying `marker` is served, or the refusal a marker this
/// listing never issued earns.
///
/// `records` is the listing in its own order — the ASCENDING order of the id this listing's
/// markers are spelled in, which is the order the store is keyed by — each record paired with
/// that id; `marker` is the cursor as the request carried it, resolved to that id form by the
/// caller (an empty marker asks for the first page), and `page_size` the number of records the
/// response may carry.
///
/// The marker names a RECORD of that order: the page holds the records that follow it, so the
/// marker a truncated page issued resumes strictly after the record it named. A marker the
/// listing holds no record under identifies no page of it and is refused with
/// [`invalid_marker`], rather than served a page taken from where its value happens to sort.
///
/// The walk is bounded by the position of the marker plus one page: it stops at the first
/// record past the page, which is what tells a truncated page from the final one. Because the
/// order ascends, the record a marker names is met before any record past it, so the walk knows
/// the marker is not one of this listing's own as soon as it passes where it would sort.
///
/// A listing holding NO record at all is judged against nothing: there is no order for a cursor
/// to name a record of, so any marker resumes past the end of it and the empty final page is
/// served. RECORDED: a read of an account's health checks carrying a marker at the member's own
/// length maximum, over an account holding no health check, is answered 200 with that marker
/// echoed and no health check, where the same marker sent to a listing that DOES hold records is
/// refused.
pub fn marked_page<T>(
    records: impl IntoIterator<Item = (String, T)>,
    marker: &str,
    page_size: usize,
) -> Result<MarkedPage<T>, InvalidInput> {
    // A listing resumed at nothing starts at its first record; one resumed at a marker starts
    // past the record that marker names, and is refused if this listing holds none.
    let mut resumed = marker.is_empty();
    let mut items = Vec::new();
    let mut last_served = None;
    let mut more_follow = false;
    // Whether the listing holds any record at all, which is what tells a marker no record of a
    // POPULATED listing sorts at from a cursor sent to a listing that has no records to judge it
    // against.
    let mut any_record = false;
    for (id, record) in records {
        any_record = true;
        if !resumed {
            match id.as_str().cmp(marker) {
                // Still before the marker's own place in the order.
                Ordering::Less => continue,
                // The record the marker names: the page resumes STRICTLY after it.
                Ordering::Equal => {
                    resumed = true;
                    continue;
                }
                // Past where the marker would sort without having met it, so this listing
                // never issued it and it identifies no page of it.
                Ordering::Greater => return Err(invalid_marker()),
            }
        }
        if items.len() >= page_size {
            more_follow = true;
            break;
        }
        last_served = Some(id);
        items.push(record);
    }
    if !resumed {
        if !any_record {
            // A listing with no record at all has none for the marker to name, so the cursor
            // resumes past its end: the empty final page, exactly as a request carrying no
            // cursor is served.
            return Ok(MarkedPage {
                items,
                next_marker: None,
            });
        }
        // The whole listing sorts below the marker: a marker naming no record of it.
        return Err(invalid_marker());
    }
    Ok(MarkedPage {
        // The marker a truncated page issues names the last record IT served, so a caller
        // reconciling the cursor against the page it was handed finds it there.
        next_marker: more_follow.then_some(last_served).flatten(),
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A listing of `count` records whose ids are the letters `a`, `b`, `c`, … — one id per
    /// record, in order, which is the shape every listing hands this module.
    fn listing(count: usize) -> Vec<(String, usize)> {
        (0..count)
            .map(|index| {
                (
                    char::from(b'a' + u8::try_from(index).expect("a small listing")).to_string(),
                    index,
                )
            })
            .collect()
    }

    #[test]
    fn the_pages_of_a_listing_partition_it_exactly_once() {
        // The rule as an invariant: walking a listing by the marker each page issues serves
        // every record exactly once, in order, whatever the page size. The rows differ along
        // what the rule generalises over: the page size and the size of the listing.
        for records in 0..6usize {
            for page_size in 1..=records + 1 {
                let case = format!("{records} record(s) at {page_size} per page");
                let mut walked: Vec<usize> = Vec::new();
                let mut marker = String::new();
                let mut pages = 0;
                loop {
                    let page = marked_page(listing(records), &marker, page_size)
                        .unwrap_or_else(|_| panic!("case {case:?}: a marker this listing issued must be served"));
                    assert!(
                        page.items.len() <= page_size,
                        "case {case:?}: a page served {} record(s)",
                        page.items.len()
                    );
                    walked.extend(page.items.iter().copied());
                    pages += 1;
                    assert!(pages <= records + 2, "case {case:?}: paging did not terminate");
                    match page.next_marker {
                        Some(next) => marker = next,
                        None => break,
                    }
                }
                assert_eq!(
                    walked,
                    (0..records).collect::<Vec<usize>>(),
                    "case {case:?}: paging must cover the listing exactly once"
                );
            }
        }
    }

    #[test]
    fn a_truncated_page_issues_the_id_of_the_record_it_last_served() {
        // The marker names a record the caller HAS been shown — the last one on the page —
        // and the page resumes strictly after it. The rows span the page size and the
        // position in the listing.
        for page_size in 1..4usize {
            let case = format!("{page_size} record(s) per page");
            let page = marked_page(listing(5), "", page_size).expect("a first page is served");
            let expected = char::from(b'a' + u8::try_from(page_size - 1).expect("a small page"));
            assert_eq!(
                page.next_marker.as_deref(),
                Some(expected.to_string().as_str()),
                "case {case:?}: expected the last id served, got {:?}",
                page.next_marker
            );
            let resumed = marked_page(listing(5), &expected.to_string(), page_size)
                .expect("the marker the page issued is served");
            assert_eq!(
                resumed.items.first().copied(),
                Some(page_size),
                "case {case:?}: the next page must resume after the marker, got {:?}",
                resumed.items
            );
        }
    }

    #[test]
    fn a_marker_this_listing_holds_no_record_under_is_refused() {
        // A marker names a RECORD of the order rather than a position in it, so a value the
        // listing never issued identifies no page and is refused. The rows differ along WHERE
        // the marker would sort relative to the ids of the order — before every one of them,
        // between two, past every one, at a value no id resembles and at one of blanks — and
        // along the SIZE of the listing, the empty one included. The other half of the rule is
        // the ids the listing DOES hold, which resume after themselves.
        let unissued = [
            ("a marker below every id", "A"),
            ("a marker between two ids", "ab"),
            ("a marker past every id", "z"),
            ("a marker no id resembles", "not-a-marker"),
            ("a marker of blanks", " "),
        ];
        for records in 1..4usize {
            let served = listing(records);
            for (case, marker) in unissued {
                match marked_page(served.clone(), marker, 3) {
                    Ok(page) => panic!(
                        "case {case:?} over {records} record(s): expected a refusal, got {:?}",
                        page.items
                    ),
                    Err(refusal) => assert_eq!(
                        refusal.message.as_deref(),
                        Some(UNISSUED_MARKER_MESSAGE),
                        "case {case:?} over {records} record(s): expected the fixed sentence for \
                         the class, got {:?}",
                        refusal.message
                    ),
                }
            }
            for (id, index) in &served {
                let page = marked_page(served.clone(), id, 3)
                    .unwrap_or_else(|_| panic!("case {id:?}: a record's own id is a marker"));
                assert_eq!(
                    page.items,
                    (index + 1..served.len()).collect::<Vec<usize>>(),
                    "case {id:?}: the listing must resume after the marker"
                );
            }
        }
    }

    #[test]
    fn a_listing_that_holds_no_record_serves_the_empty_page_for_any_marker() {
        // A listing with nothing in it has no record for a marker to name, so there is no order
        // to judge the cursor against: every marker resumes past its end and is served the empty
        // final page, exactly as a request carrying no cursor is. The rows are the same spread of
        // cursors the populated listing refuses, plus the absent one, and every page size.
        // `PageMarker` is `@length 0..64` (`smithy_query(query="shape",shape="PageMarker")`), so
        // the widest marker a listing ever judges is 64 characters.
        let markers: [(&str, String); 5] = [
            ("no marker at all", String::new()),
            ("a marker below every id", "A".to_string()),
            ("a marker past every id", "z".to_string()),
            ("a marker no id resembles", "not-a-marker".to_string()),
            (
                "a marker at the member's own length maximum",
                "m".repeat(64),
            ),
        ];
        for (case, marker) in &markers {
            for page_size in 1..4usize {
                let page = marked_page(listing(0), marker, page_size).unwrap_or_else(|refusal| {
                    panic!(
                        "case {case:?} at {page_size} per page: expected the empty page, got \
                         {refusal:?}"
                    )
                });
                assert!(
                    page.items.is_empty() && page.next_marker.is_none() && !page.is_truncated(),
                    "case {case:?} at {page_size} per page: expected an empty final page, got \
                     {page:?}"
                );
            }
        }
    }

    #[test]
    fn the_final_page_of_a_listing_issues_no_marker() {
        // Nothing follows it, so there is nothing to resume after — including the page a
        // marker naming the last record of the listing serves, which is empty.
        let page = marked_page(listing(2), "", 2).expect("a first page is served");
        assert!(
            page.next_marker.is_none() && !page.is_truncated(),
            "case \"a page holding the whole listing\": expected no marker, got {:?}",
            page.next_marker
        );
        let tail = marked_page(listing(2), "b", 2).expect("the last record's id is a marker");
        assert!(
            tail.items.is_empty() && tail.next_marker.is_none(),
            "case \"resumed after the last record\": expected an empty final page, got {:?}",
            tail.items
        );
    }
}
