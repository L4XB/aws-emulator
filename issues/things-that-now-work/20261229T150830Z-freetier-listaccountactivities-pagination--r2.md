Issue-Severity: LOW
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: 43999cde755369b017dd94f6ad4a5e65e6d92fc3

# select_rows' doc claims a filter change between pages cannot make a page SKIP a row, while the crate's own suite asserts exactly that skip

_Filed: 2026-12-29T15:08:30Z_
_Operation: ListAccountActivities | Class: pagination_

> _Note: this issue was identified against the code base at commit `43999cde755369b017dd94f6ad4a5e65e6d92fc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::select_rows` is this crate's ONE statement of the selection step both paginated operations reach (`ListAccountActivities` and `GetFreeTierUsage`), and its doc closes with a guarantee strictly stronger than the one the code provides and than the one every other place in the crate states.

The code skips `offset` rows of the STORED collection and only then applies the request's narrowing (`stored.iter().enumerate().skip(offset).filter(...)`). A stored row sitting BEFORE `offset` is therefore never considered on the resumed page, whatever narrowing that page carries. So when a caller WIDENS the narrowing between pages, every row the new narrowing selects that sits before the token's offset is skipped — it is reported by neither page.

The doc denies this: "changing the filter between pages cannot make a page skip or repeat a row" (state.rs:804-805). The three other places in the crate that describe the same property state only the narrower, true claim — "cannot make a page resume in the middle of a row it already reported" (`cut_page`'s doc at state.rs:836-838, and the comment above each of the two call sites). The crate's own wire suite goes further and PINS the skip: `tests/all/stored_position_selection.rs` replays an issued token with the narrowing REMOVED and asserts the tail equals `&stored[resumes_at..]`, i.e. that the stored rows before `resumes_at` — all of which the empty narrowing selects — are NOT reported.

Nothing on the wire is wrong and no response or test needs to change: the offset-into-stored-rows design is the deliberate one, and the skip is its documented consequence everywhere except in this one sentence. The defect is that the census a later change to the pagination rule is made against claims an invariant the code does not hold and the suite asserts against, so a reader of `select_rows` concludes a widened filter is safe to replay a token with.

## Evidence

The over-claim, services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:800-808:
```
/// The step [`cut_page`] cuts, stated here ONCE beside it rather than
/// hand-written in each paginated operation, because it is what makes the token
/// `cut_page` issues an offset into the stored collection: the offset is skipped
/// over the STORED rows and the position paired with a kept row is its stored
/// one, so a page never resumes in the middle of the filtered view and changing
/// the filter between pages cannot make a page skip or repeat a row.
```
the code it documents, state.rs:809-820:
```
pub fn select_rows<T>(
    stored: &[T],
    offset: usize,
    mut selects: impl FnMut(&T) -> bool,
) -> Vec<(usize, &T)> {
    stored
        .iter()
        .enumerate()
        .skip(offset)
        .filter(|&(_, row)| selects(row))
        .collect()
}
```
(`skip(offset)` runs BEFORE `filter(selects)`, so a stored row at a position below `offset` cannot be selected however the narrowing changed.)

The sibling doc in the same file that states only the narrower claim — state.rs:833-838 (`cut_page`):
```
/// `rows` pairs each selected item with its position in the STORED order —
/// which is what [`select_rows`], the step before this one, is for — so the
/// token the page issues is an offset into the stored collection and not
/// into the filtered view: changing the filter between pages cannot make a page
/// resume in the middle of a row it already reported.
```
and the same narrower claim at both call sites — src/ops/list_account_activities.rs:220-227:
```
        // The rows the request selects, each with its catalog position, through
        // the one shared selection step: the token is an offset into the
        // catalog, not into the filtered view, so changing the filter between
        // pages cannot make a page resume in the middle of a row it already
        // reported.
        let selected = crate::state::select_rows(catalog, offset, |activity| {
            wanted.is_empty() || wanted.contains(&activity.status)
        });
```
and src/ops/get_free_tier_usage.rs:195-202:
```
        // The rows the request selects, each with its position in the stored
        // order, through the one shared selection step: the token is an offset
        // into the records and not into the filtered view.
        let selected = crate::state::select_rows(records, offset, |record| { ... });
```

The crate's own suite asserting the skip the doc denies — tests/all/stored_position_selection.rs:259-289:
```
                    // The token is an offset into the STORED collection: with
                    // the narrowing dropped, it resumes at the stored row just
                    // after the last row this page reported.
                    let resumes_at = positions[reported.len() - 1] + 1;
...
                    let (tail, tail_token) = page(
                        &router,
                        operation,
                        items_member,
                        &json!({}),
                        MAX_RESULTS_CEILING,
                        Some(&issued),
                    )
                    .await;
...
                    assert_eq!(
                        tail.as_slice(),
                        &stored[resumes_at..],
                        "case {case} size {page_size} page {page_index}: the token must resume at \
                         stored row {resumes_at}, got {tail:?}"
                    );
```
(`&stored[resumes_at..]` omits stored rows `0..resumes_at`, every one of which the dropped narrowing selects — the skip.)

Test coverage: `tests/all/stored_position_selection.rs::both_paginated_operations_select_rows_by_one_stored_position_rule` drives this from BOTH call sites and already pins the behaviour; its own header (lines 12-14) states the narrower claim too ("it would only go wrong once the narrowing changes between pages, which is what every row below replays"). Correcting state.rs:804-805 to the claim its three siblings state changes no response and no assertion.

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:804-805 — "changing the filter between pages cannot make a page skip or repeat a row".
2. Read the body it documents at state.rs:809-820: `skip(offset)` is applied to the STORED rows before `filter(selects)`, so no row at a stored position below `offset` can be selected on the resumed page.
3. Call ListAccountActivities with `{"filterActivityStatuses":["IN_PROGRESS","EXPIRING"],"maxResults":1}` against the seeded catalog (state.rs:1198-1610: positions 0 NOT_STARTED, 1 COMPLETED, 2 IN_PROGRESS, 3 NOT_STARTED, 4 EXPIRING). The page reports stored row 2 and issues a token carrying offset 3.
4. Replay that token with `{"filterActivityStatuses":["NOT_STARTED"],"maxResults":10,"nextToken":"<token>"}`: only stored row 3 is reported. Stored row 0 is NOT_STARTED and was reported by neither page — a row skipped by changing the filter between pages.
5. Compare with state.rs:836-838, src/ops/list_account_activities.rs:220-224 and src/ops/get_free_tier_usage.rs:195-197, which all state only "cannot make a page resume in the middle of a row it already reported".
6. Read tests/all/stored_position_selection.rs:284-289, which asserts the resumed tail is `&stored[resumes_at..]` — the suite pins the skip the state.rs sentence denies.
