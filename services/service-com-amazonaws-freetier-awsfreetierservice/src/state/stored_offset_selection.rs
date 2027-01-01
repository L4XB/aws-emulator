// SPDX-License-Identifier: CC0-1.0

//! Which rows a RESUMED page can select, asserted on [`super::select_rows`] —
//! the one statement of the selection step — and then over the wire from both
//! of its call sites.
//!
//! RULE: the selection a page makes is taken over the stored rows from the
//! offset its token names ON, each paired with its position in the STORED
//! order, so the narrowing the resumed page carries decides only which of THOSE
//! rows it reports: a row stored below the offset is selected by no resumed
//! page, however the narrowing changed between pages, and what a token does
//! guarantee across a changed narrowing is only that a page does not resume in
//! the middle of a row it already reported.
//!
//! The rule is written out HERE — "at or after the offset, and kept by the
//! narrowing" over a collection of marked rows — rather than asked of the
//! function under test, so the function is held to the rule and not to itself.
//! The rows differ along what the rule generalises over: the size of the stored
//! collection (none, one, several, every row alike), where the offset falls
//! (before every row, on a kept row, on a dropped row, at the end, past it),
//! and how the narrowing relates to the rows below the offset (keeping none of
//! them, keeping some, keeping all — the widening a caller replays a token
//! with).
//!
//! Over the wire the same rule is driven from EACH call site, because a token
//! that was an offset into the FILTERED view would page one narrowing
//! consistently and only part company once the narrowing changes between pages:
//! every pair below replays a token issued under one narrowing against another.

use ::serde_json::{json, Value};
use ::smithy_server_runtime::MultiServiceRouter;

use super::test_harness::{harness, ok};
use super::{select_rows, ACTIVITIES_MAX_RESULTS_CEILING};

/// Stored collections for the rows asserted on the function itself: one
/// character per row, so a narrowing is a set of characters and a selection
/// reads at a glance.
const COLLECTIONS: [&str; 5] = ["", "a", "abcab", "aaaa", "abcdefghij"];

/// Whether a narrowing keeps one row, worded as both call sites word theirs: a
/// request expressing NO narrowing selects every row.
fn kept(narrowing: &str, row: char) -> bool {
    narrowing.is_empty() || narrowing.contains(row)
}

/// The narrowings to run over one collection: none at all, each single value it
/// holds, each pair of them, every value at once, and a value it does not hold.
fn narrowings(collection: &str) -> Vec<String> {
    let mut distinct: Vec<char> = Vec::new();
    for row in collection.chars() {
        if !distinct.contains(&row) {
            distinct.push(row);
        }
    }

    let mut cases: Vec<String> = vec![String::new(), "z".to_string()];
    for (index, row) in distinct.iter().enumerate() {
        cases.push(row.to_string());
        for other in &distinct[index + 1..] {
            cases.push(format!("{row}{other}"));
        }
    }
    if distinct.len() > 2 {
        cases.push(distinct.iter().collect());
    }
    cases
}

/// The rule on the function that states the selection step: for every stored
/// collection, every offset and every narrowing, the selection is exactly the
/// rows at positions `offset..` the narrowing keeps, paired with those stored
/// positions — and the rows the narrowing keeps BELOW the offset are in no
/// selection, which is the skip a widened narrowing is answered with.
#[test]
fn a_selection_is_the_rows_from_the_offset_on_that_the_narrowing_keeps() {
    let mut cases_with_kept_rows_below_the_offset = 0_usize;

    for collection in COLLECTIONS {
        let stored: Vec<char> = collection.chars().collect();
        for offset in 0..=stored.len() + 1 {
            for narrowing in narrowings(collection) {
                let case = format!("{collection:?} offset {offset} narrowing {narrowing:?}");

                // The rule, written out: a row is selected when it sits at or
                // after the offset AND the narrowing keeps it, and it is paired
                // with its position in the stored order.
                let expected: Vec<(usize, char)> = stored
                    .iter()
                    .copied()
                    .enumerate()
                    .filter(|&(position, row)| position >= offset && kept(&narrowing, row))
                    .collect();

                let got: Vec<(usize, char)> = select_rows(&stored, offset, |row| {
                    kept(&narrowing, *row)
                })
                .into_iter()
                .map(|(position, row)| (position, *row))
                .collect();

                assert_eq!(
                    got, expected,
                    "case {case}: expected the kept rows from the offset on, {expected:?}, got \
                     {got:?}"
                );
                assert!(
                    got.windows(2).all(|pair| pair[0].0 < pair[1].0),
                    "case {case}: a selection keeps the stored order and reports each position \
                     once, got {got:?}"
                );

                // The consequence the doc of the step states: the rows the
                // narrowing keeps below the offset — the ones a WIDENED
                // narrowing adds — are reported by no resumed page.
                let kept_below: Vec<usize> = (0..offset.min(stored.len()))
                    .filter(|&position| kept(&narrowing, stored[position]))
                    .collect();
                assert!(
                    kept_below
                        .iter()
                        .all(|below| !got.iter().any(|&(position, _)| position == *below)),
                    "case {case}: the offset is skipped over the stored rows, so no row below it \
                     is selected; {kept_below:?} against {got:?}"
                );
                if !kept_below.is_empty() {
                    cases_with_kept_rows_below_the_offset += 1;
                }
            }
        }
    }

    assert!(
        cases_with_kept_rows_below_the_offset > 0,
        "case setup: the table must hold narrowings that keep a row below the offset, got \
         {cases_with_kept_rows_below_the_offset}"
    );
}

/// This service's paginated operations, each with the output member carrying its
/// page — the two call sites of the selection step.
const PAGINATED: [(&str, &str); 2] = [
    ("ListAccountActivities", "activities"),
    ("GetFreeTierUsage", "freeTierUsages"),
];

/// The largest page `ListAccountActivities` serves
/// ([`ACTIVITIES_MAX_RESULTS_CEILING`]), which both listings accept, so a call
/// asking for it asks for every remaining row at once.
const CEILING: usize = ACTIVITIES_MAX_RESULTS_CEILING as usize;

/// One call of a paginated operation: the page it reported and the `nextToken`
/// it issued.
async fn page(
    router: &MultiServiceRouter,
    operation: &str,
    items_member: &str,
    narrowing: &Value,
    page_size: usize,
    token: Option<&str>,
) -> (Vec<Value>, Option<String>) {
    let mut body = narrowing.clone();
    body["maxResults"] = json!(page_size);
    if let Some(token) = token {
        body["nextToken"] = json!(token);
    }
    let payload = ok(router, operation, &body).await;
    let items = payload[items_member]
        .as_array()
        .unwrap_or_else(|| panic!("case {operation}: {items_member} must be a list, got {payload}"))
        .clone();
    (items, payload["nextToken"].as_str().map(str::to_string))
}

/// Every row one listing reports with no narrowing at all, asked for in one
/// page: the stored order every token below is an offset into.
async fn stored_rows(
    router: &MultiServiceRouter,
    operation: &str,
    items_member: &str,
) -> Vec<Value> {
    let (rows, token) = page(router, operation, items_member, &json!({}), CEILING, None).await;
    assert!(
        token.is_none(),
        "case {operation}: a page holding every stored row carries no nextToken, got {token:?}"
    );
    rows
}

/// The distinct values one reported member takes, in stored order, so a
/// narrowing is built from what the service itself reports instead of naming a
/// stored value here.
fn distinct(rows: &[Value], member: &str) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for row in rows {
        let value = row[member]
            .as_str()
            .unwrap_or_else(|| panic!("expected a string at {member}, got {row}"))
            .to_string();
        if !seen.contains(&value) {
            seen.push(value);
        }
    }
    seen
}

/// The narrowings to page one operation with: the empty one, which selects every
/// row, and the ones its own model gives it — a status list for the activity
/// catalog, a `Dimensions` equality for the usage records — over each value the
/// listing itself reports for the member a dimension reads.
fn wire_narrowings(operation: &str, stored: &[Value]) -> Vec<(String, Value)> {
    let mut cases: Vec<(String, Value)> = vec![("no narrowing".to_string(), json!({}))];
    if operation == "ListAccountActivities" {
        let statuses = distinct(stored, "status");
        for status in &statuses {
            cases.push((
                format!("status {status}"),
                json!({"filterActivityStatuses": [status]}),
            ));
        }
        if let [first, second, ..] = statuses.as_slice() {
            cases.push((
                format!("statuses {first} and {second}"),
                json!({"filterActivityStatuses": [first, second]}),
            ));
        }
    } else {
        // The reported member each `Dimension` compares against, from the
        // model's `Dimension` enum
        // (`smithy_query(query="shape",shape="Dimension")`) and the
        // `FreeTierUsage` members holding those values.
        for (member, key) in [("service", "SERVICE"), ("region", "REGION")] {
            for value in distinct(stored, member) {
                cases.push((
                    format!("{key} equals {value}"),
                    json!({"filter": {
                        "Dimensions": {
                            "Key": key,
                            "Values": [value],
                            "MatchOptions": ["EQUALS"],
                        }
                    }}),
                ));
            }
        }
    }
    cases
}

/// The stored position of `row`, searched from `cursor` on, so a walk over the
/// rows one narrowing selected reads off their positions in the stored order.
fn stored_position(case: &str, stored: &[Value], row: &Value, cursor: usize) -> usize {
    let found = stored
        .get(cursor..)
        .and_then(|tail| tail.iter().position(|stored| stored == row));
    match found {
        Some(found) => cursor + found,
        None => panic!(
            "case {case}: every reported row is a stored row, in the stored order; {row} is not \
             among the stored rows at or after {cursor}"
        ),
    }
}

/// Every `nextToken` a narrowed walk at page size one issues, each with the
/// stored offset it must name — the position after the row the page that issued
/// it reported.
async fn issued_tokens(
    router: &MultiServiceRouter,
    operation: &str,
    items_member: &str,
    case: &str,
    narrowing: &Value,
    stored: &[Value],
) -> Vec<(String, usize)> {
    let mut tokens: Vec<(String, usize)> = Vec::new();
    let mut token: Option<String> = None;
    let mut cursor = 0_usize;

    // A walk over a collection of `stored.len()` rows takes at most that many
    // pages of one row; anything past that is a walk that does not terminate.
    for _ in 0..stored.len() + 1 {
        let (items, issued) = page(
            router,
            operation,
            items_member,
            narrowing,
            1,
            token.as_deref(),
        )
        .await;
        let Some(issued) = issued else { break };
        let row = items.last().unwrap_or_else(|| {
            panic!("case {case}: a page issuing a nextToken reported a row, got {items:?}")
        });
        let position = stored_position(case, stored, row, cursor);
        cursor = position + 1;
        tokens.push((issued.clone(), cursor));
        token = Some(issued);
    }
    tokens
}

/// The same rule over the wire, from both call sites: a token issued under ONE
/// narrowing, replayed under ANOTHER, is answered with exactly the stored rows
/// from its offset on that the second narrowing selects — so a widened
/// narrowing is not served the rows it selects below that offset, and the rows
/// the resumed page does report follow the ones the first page reported without
/// repeating one.
#[tokio::test]
async fn a_token_replayed_under_another_narrowing_resumes_at_its_stored_offset() {
    let router = harness().0;
    let mut widenings_that_skip_a_selected_row = 0_usize;

    for (operation, items_member) in PAGINATED {
        let stored = stored_rows(&router, operation, items_member).await;
        assert!(
            stored.len() >= 3,
            "case {operation}: the account must hold at least three rows for a token to name an \
             offset with rows on both sides of it, got {}",
            stored.len()
        );

        let cases = wire_narrowings(operation, &stored);

        // What each narrowing selects out of the whole collection, asked for in
        // one page, so the resumed page below is compared against the rows the
        // rule names and not against another paginated answer.
        let mut selections: Vec<(String, Value, Vec<Value>)> = Vec::new();
        for (name, narrowing) in &cases {
            let (selected, token) =
                page(&router, operation, items_member, narrowing, CEILING, None).await;
            assert!(
                token.is_none(),
                "case {operation} {name}: a page holding every selected row carries no nextToken, \
                 got {token:?}"
            );
            assert!(
                !selected.is_empty(),
                "case {operation} {name}: the narrowing must select at least one row"
            );
            selections.push((name.clone(), narrowing.clone(), selected));
        }

        for (first_name, first, first_selected) in &selections {
            let case = format!("{operation} paged by {first_name}");
            let tokens =
                issued_tokens(&router, operation, items_member, &case, first, &stored).await;
            // A token is issued only while a selected row is still unreported,
            // so a walk of one-row pages issues one after every selected row
            // but the last.
            assert_eq!(
                tokens.len(),
                first_selected.len() - 1,
                "case {case}: a walk of one-row pages over {} selected rows issues {} tokens, got \
                 {tokens:?}",
                first_selected.len(),
                first_selected.len() - 1
            );

            for (token, offset) in &tokens {
                for (second_name, second, selected) in &selections {
                    let case = format!("{case} resumed at stored row {offset} by {second_name}");

                    // The rule: the resumed page selects among the stored rows
                    // from the offset on, and among those exactly the ones the
                    // second narrowing selects.
                    let expected: Vec<Value> = stored[*offset..]
                        .iter()
                        .filter(|row| selected.contains(row))
                        .cloned()
                        .collect();

                    let (tail, tail_token) = page(
                        &router,
                        operation,
                        items_member,
                        second,
                        CEILING,
                        Some(token),
                    )
                    .await;
                    assert!(
                        tail_token.is_none(),
                        "case {case}: a page asked for at the ceiling holding every remaining \
                         selected row carries no nextToken, got {tail_token:?}"
                    );
                    assert_eq!(
                        tail, expected,
                        "case {case}: expected the rows the narrowing selects from stored row \
                         {offset} on, {expected:?}, got {tail:?}"
                    );

                    // And the consequence: a row the second narrowing selects
                    // below the offset is reported by neither page. Counted, so
                    // the table is known to exercise a widening that skips one.
                    let skipped = stored[..*offset]
                        .iter()
                        .filter(|row| selected.contains(row))
                        .count();
                    assert!(
                        !tail.iter().any(|row| stored[..*offset].contains(row)),
                        "case {case}: the token is an offset into the stored collection, so no \
                         row below it is reported, got {tail:?}"
                    );
                    widenings_that_skip_a_selected_row += usize::from(skipped > 0);
                }
            }
        }
    }

    assert!(
        widenings_that_skip_a_selected_row > 0,
        "case setup: the pairs must include a narrowing that selects a row below the offset the \
         replayed token names, got {widenings_that_skip_a_selected_row}"
    );
}
