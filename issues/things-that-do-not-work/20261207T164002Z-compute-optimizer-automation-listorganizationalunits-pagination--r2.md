Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Commit: 06395497ab9fcd1f54d4e19256660b1c83808f46

# The paginated-operation census counts nine where the model marks eleven, so ListOrganizationalUnits and ListOrganizationEnrollmentConfigurations are driven through none of the shared page-token suites

_Filed: 2026-12-07T16:40:02Z_
_Operation: ListOrganizationalUnits | Class: pagination_

> _Note: this issue was identified against the code base at commit `06395497ab9fcd1f54d4e19256660b1c83808f46`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/page_token_refusals.rs::paginated_operations()` is this crate's single census of paginated operations: its doc says it is "Every paginated operation of this service" and that "The operations are the ones the model marks `@paginated`". Five suites iterate exactly that one table — page_token_refusals, cross_operation_page_tokens, page_cursor_spellings, membership_page_token_spellings and compared_filter_value_page_token_spellings — and `tests/all/shared_page_walk.rs` keeps a second, parallel nine-row table under the same claim ("through EVERY paginated operation of this service").

The model marks ELEVEN operations `@paginated`. The census holds nine: `ListOrganizationalUnits` and `ListOrganizationEnrollmentConfigurations` are absent from both tables, and `cross_operation_page_tokens.rs` even writes the wrong number into its module doc ("marks nine of them `@paginated`").

Both omitted operations are fully implemented paginated listings with their OWN page-token behaviour: each binds its operation name plus its own query member into the page fingerprint, and each words two refusals of its own. Those four requirement strings — "Member must be a token returned by a previous ListOrganizationalUnits call", "Member must be a token returned for the same organizational unit ids", "Member must be a token returned by a previous ListOrganizationEnrollmentConfigurations call" and "Member must be a token returned for the same target type" — are asserted by no test in the crate (grep returns no matches). So for these two listings nothing pins: the refusal body for a token this service never minted, that the rejected token is not echoed back, that a cursor taken for another query is refused with the operation's own requirement, that a sibling listing's token cannot resume the walk, or that a cursor re-spelled a way `encode_page_token` cannot write is refused.

The guard test that is supposed to stop a listing from escaping the table is circular: `the_fingerprint_table_names_every_paginated_operation` iterates `paginated_operations(...)` itself, so it can only ever check the nine the census already names. Consequence: if either handler dropped `Self::NAME` from its `page_fingerprint` call — the one thing that keeps eleven walks apart — or echoed the rejected token into its message, the whole suite would keep passing.

The membership census is false for the same reason: `membership_page_token_spellings.rs` says its rows span "every paginated listing that takes such a member", and `ListOrganizationalUnits` reads `organizationalUnitIds` by membership through `crate::state::canonical_membership` for exactly that rule, yet it is not a row.

## Evidence

The census and its completeness claim — tests/all/page_token_refusals.rs:126-137:
```
/// Every paginated operation of this service, as `(operation, a request with
/// every required member and nothing else, the requirement reported for a token
/// taken for a DIFFERENT query)`.
///
/// The operations are the ones the model marks `@paginated`
/// (`smithy_query(query="digest")`); `ListAccounts` takes no query at all, so a
/// token not taken for its own walk is the same refusal as one it never issued.
pub(crate) fn paginated_operations(event_id: &str) -> Vec<(&'static str, Value, &'static str)> {
```
The nine rows it then returns (tests/all/page_token_refusals.rs:138-184): ListAccounts, ListAutomationEvents, ListAutomationEventSteps, ListAutomationEventSummaries, ListAutomationRules, ListAutomationRulePreview, ListAutomationRulePreviewSummaries, ListRecommendedActions, ListRecommendedActionSummaries.

The model marks ELEVEN — OPERATIONS.md:132 and OPERATIONS.md:139:
```
## ListOrganizationalUnits

- **Traits:** @paginated(inputToken=nextToken, outputToken=nextToken, items=organizationalUnits), @readonly
```
```
## ListOrganizationEnrollmentConfigurations

- **Traits:** @paginated(inputToken=nextToken, outputToken=nextToken, items=organizationEnrollmentConfigurations), @readonly
```
(confirmed by `smithy_query(query="operation",operation="ListOrganizationalUnits,ListOrganizationEnrollmentConfigurations")`, both of which report `"paginated": {"inputToken": "nextToken", "outputToken": "nextToken", "pageSize": "maxResults", "items": ...}`.)

The wrong count written into a second claim — tests/all/cross_operation_page_tokens.rs:6-8:
```
//! Every paginated operation of this service
//! (`smithy_query(query="digest")` marks nine of them `@paginated`) mints an
//! opaque `nextToken` that carries a fingerprint of the walk it resumes, and
```
and its circular guard — tests/all/cross_operation_page_tokens.rs:443-461:
```
/// The fingerprint table above names every paginated operation of this service,
/// so each one's token check is asserted to need the issuing operation in the
/// fingerprint — a listing added later, or one that went back to binding its
/// query alone, cannot escape the cases above by being absent from the table.
#[test]
fn the_fingerprint_table_names_every_paginated_operation() {
...
    for (operation, _, _) in paginated_operations(AN_EVENT_ID) {
```

The third claim — tests/all/shared_page_walk.rs:14-19:
```
//! directly, over a table of sequence lengths, offsets and page sizes — including
//! the boundaries an operation cannot be asked for over the wire (an offset at
//! and past the end of the sequence) — and then through EVERY paginated
//! operation of this service, each the way a client drives it: an awsJson1_0
//! `POST /` through the same [`MultiServiceRouter`] the emulator binary mounts.
```
whose rows (tests/all/shared_page_walk.rs:153-193) are the same nine operations — no `operation: "ListOrganizationalUnits"` and no `operation: "ListOrganizationEnrollmentConfigurations"`.

The membership claim — tests/all/membership_page_token_spellings.rs:22-24:
```
//! operation it is driven through — every paginated listing that takes such a
//! member, the ones whose pages are the selected items and the ones that reduce
//! them to one summary row alike.
```
against the handler that reads its membership member that way — src/ops/list_organizational_units.rs:181-196:
```
        // The ids the request selects, read by MEMBERSHIP — the listing reports
        // the nodes whose id is among them, in the hierarchy's own order — so
        // two spellings of one selection continue ONE page walk
        // (`crate::state::canonical_membership`). A request naming none selects
        // every node.
        let selected = input
            .organizational_unit_ids
            .as_deref()
            .map(crate::state::canonical_membership);
...
        let query_fingerprint = crate::state::page_fingerprint(Self::NAME, &selected);
```

The refusal wordings the two omitted handlers own, which the census is what would drive — src/ops/list_organizational_units.rs:201-211 and 291-300:
```
        let cursor =
            crate::state::page_entry_cursor(input.next_token.as_deref(), &query_fingerprint)
                .map_err(|refusal| match refusal {
                    crate::state::PageEntryRefusal::Unissued => unissued_token(),
                    crate::state::PageEntryRefusal::OtherQuery => {
                        invalid_parameter(crate::state::constraint_report(
                            "nextToken",
                            "Member must be a token returned for the same organizational unit ids",
                        ))
                    }
                })?;
```
```
fn unissued_token() -> ListOrganizationalUnitsError {
    invalid_parameter(crate::state::constraint_report(
        "nextToken",
        "Member must be a token returned by a previous ListOrganizationalUnits call",
    ))
}
```
and src/ops/list_organization_enrollment_configurations.rs:195-203 and 290-295:
```
        .map_err(|refusal| match refusal {
            crate::state::PageEntryRefusal::Unissued => unissued_token(),
            crate::state::PageEntryRefusal::OtherQuery => {
                invalid_parameter(crate::state::constraint_report(
                    "nextToken",
                    "Member must be a token returned for the same target type",
                ))
            }
        })?;
```
```
fn unissued_token() -> ListOrganizationEnrollmentConfigurationsError {
    invalid_parameter(crate::state::constraint_report(
        "nextToken",
        "Member must be a token returned by a previous ListOrganizationEnrollmentConfigurations \
         call",
    ))
}
```

Test coverage: none. `grep -rn 'a token returned by a previous ListOrganizationalUnits|a token returned by a previous ListOrganizationEnrollmentConfigurations|same organizational unit ids|same target type' services/.../tests/` -> "No matches." `grep -n 'assert_token_refused|unissued|never issued|InvalidParameterValueException' tests/all/organizational_unit_page_walk_across_writes.rs` -> "No matches." The only suites that DO account for these two listings are the page-size ones, which name them explicitly and delegate them to a dedicated suite (tests/all/page_size_rule.rs:23-27: "The two listings whose members document a default of their own — `ListOrganizationalUnits` and `ListOrganizationEnrollmentConfigurations`, both documenting 1,000 — are driven in [`crate::documented_default_page_size`]") — so the omission from the token census is not a deliberate, stated exclusion anywhere.

## Steps to Reproduce

1. Count the rows of `paginated_operations()` in services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/all/page_token_refusals.rs:138-184 — nine — against its doc at :126-137, which says it is every operation the model marks @paginated.
2. Count the @paginated operations in the model: `smithy_query(query="digest")` / OPERATIONS.md -> eleven (the nine above plus ListOrganizationalUnits and ListOrganizationEnrollmentConfigurations).
3. grep -rn 'a token returned by a previous ListOrganizationalUnits|same organizational unit ids|a token returned by a previous ListOrganizationEnrollmentConfigurations|same target type' services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/ -> no matches: the four refusal requirements those two handlers word are asserted nowhere.
4. Delete `Self::NAME` from the `page_fingerprint` call in src/ops/list_organizational_units.rs:196 (so the listing binds its query alone and a sibling's token can resume its walk) and run the `all` test suite: it still passes, because `the_fingerprint_table_names_every_paginated_operation` (tests/all/cross_operation_page_tokens.rs:447-461) only iterates the nine-row census it is checking.
5. Do the same for src/ops/list_organization_enrollment_configurations.rs:186, or make either `unissued_token()` echo the rejected token into its message: the suite still passes.
