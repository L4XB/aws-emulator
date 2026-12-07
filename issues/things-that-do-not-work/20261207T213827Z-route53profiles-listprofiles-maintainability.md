Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 7cf490605244d8c863363750ca51bc81483ab00a

# The list-paging rule (decode token → cut page → emit token) is implemented three times, once per list handler

_Filed: 2026-12-07T21:38:27Z_
_Operation: ListProfiles | Class: maintainability_

> _Note: this issue was identified against the code base at commit `7cf490605244d8c863363750ca51bc81483ab00a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three paginated operations of this crate — ListProfiles, ListProfileAssociations and ListProfileResourceAssociations — hand-roll the same paging computation in their own handler bodies instead of calling one shared helper, as the crate already does for the page SIZE (`crate::state::page_size`) and for the tag slice's ARN rule (`ComAmazonawsRoute53profilesRoute53profilesState::resolve_tagged_resource` + `TaggedResourceRefusal::lift`).

The duplicated logic is four distinct rules, copied verbatim three times:

1. token decode: `match input.next_token.as_deref() { None => None, Some(token) => Some(decode_next_token(TOKEN_MARKER, token).ok_or_else(|| ...InvalidNextTokenException(invalid_next_token(token)))?) }`;
2. the resume bound: `match resume_after.as_deref() { Some(after) => Bound::Excluded(after), None => Bound::Unbounded }`;
3. cutting the page: `remaining.by_ref().take(page_size).collect()`;
4. the "emit a token only when something is actually left" rule: `match page.last() { Some(last) if remaining.next().is_some() => Some(encode_next_token(TOKEN_MARKER, &last.id)), _ => None }`.

Only three things actually differ per operation: the `TOKEN_MARKER` constant, the map/filter over the store's `BTreeMap`, and which error enum the `InvalidNextTokenException` is named under. The third of those is the problem the crate ALREADY solved once for the tag operations, by returning the shared refusal body and letting the call site lift it into its own enum (`state.rs:994` `pub fn lift<E>(self, validation: ..., not_found: ...) -> E`), so the mechanism for a shared paging helper with a per-operation error enum exists in this crate today.

Because the four rules live in three places, a correction to any of them (for instance the exclusive-vs-inclusive resume bound, or the condition under which a `NextToken` is emitted) has to be made three times and can silently drift in one list operation while the other two stay right. The fix is to hoist the span into `crate::state` beside `page_size`/`encode_next_token`/`decode_next_token` and have each handler pass its marker, its iterator and its error constructor; every response and every existing test stays byte-for-byte unchanged.

## Evidence

Copy 1 — `src/ops/list_profiles.rs:169`:
```
        let resume_after = match input.next_token.as_deref() {
            None => None,
            Some(token) => Some(
                crate::state::decode_next_token(TOKEN_MARKER, token).ok_or_else(|| {
                    ListProfilesErrorModeled::InvalidNextTokenException(
                        crate::state::invalid_next_token(token),
                    )
                })?,
            ),
        };
```
and `src/ops/list_profiles.rs:187`:
```
        let start = match resume_after.as_deref() {
            Some(after) => ::std::ops::Bound::Excluded(after),
            None => ::std::ops::Bound::Unbounded,
        };
```
`src/ops/list_profiles.rs:196`:
```
        let page: Vec<&crate::state::Profile> = remaining.by_ref().take(page_size).collect();
        // A token is emitted only when something is actually left to return.
        let next_token = match page.last() {
            Some(last) if remaining.next().is_some() => {
                Some(crate::state::encode_next_token(TOKEN_MARKER, &last.id))
            }
            _ => None,
        };
```

Copy 2 — `src/ops/list_profile_associations.rs:178` (same five statements, `ListProfileAssociationsErrorModeled` substituted):
```
        let resume_after = match input.next_token.as_deref() {
            None => None,
            Some(token) => Some(
                crate::state::decode_next_token(TOKEN_MARKER, token).ok_or_else(|| {
                    ListProfileAssociationsErrorModeled::InvalidNextTokenException(
                        crate::state::invalid_next_token(token),
                    )
                })?,
            ),
        };
```
`src/ops/list_profile_associations.rs:203` and `:227`:
```
        let start = match resume_after.as_deref() {
            Some(after) => ::std::ops::Bound::Excluded(after),
            None => ::std::ops::Bound::Unbounded,
        };
...
        // A token is emitted only when something is actually left to return.
        let next_token = match page.last() {
            Some(last) if remaining.next().is_some() => {
                Some(crate::state::encode_next_token(TOKEN_MARKER, &last.id))
            }
            _ => None,
        };
```

Copy 3 — `src/ops/list_profile_resource_associations.rs:179`, `:215` and `:241`:
```
                crate::state::decode_next_token(TOKEN_MARKER, token).ok_or_else(|| {
                    ListProfileResourceAssociationsErrorModeled::InvalidNextTokenException(
                        crate::state::invalid_next_token(token),
                    )
                })?,
...
        let start = match resume_after.as_deref() {
            Some(after) => ::std::ops::Bound::Excluded(after),
            None => ::std::ops::Bound::Unbounded,
        };
...
        // A token is emitted only when something is actually left to return.
        let next_token = match page.last() {
            Some(last) if remaining.next().is_some() => {
                Some(crate::state::encode_next_token(TOKEN_MARKER, &last.id))
            }
            _ => None,
        };
```

The seam the crate already uses for exactly this "one rule, three per-operation error enums" shape — `src/state.rs:990`:
```
impl TaggedResourceRefusal {
    /// Lift this refusal into the calling operation's error enum, given that enum's
    /// two variant constructors — the only thing that differs between the tag
    /// operations.
    pub fn lift<E>(
```
(introduced by the already-fixed issue `20261206T192551Z-route53profiles-tagresource-maintainability.md`, "The tag slice's \"resolve the ARN, then check the store holds it\" rule is implemented three times, once per tag handler" — the same defect shape, in the tag slice instead of the list slice.)

Test coverage that must stay green and unchanged after the hoist:
- `tests/all/profile_lifecycle.rs:263` `list_profiles_pages_every_profile_exactly_once`
- `tests/all/profile_lifecycle.rs:338` `a_next_token_the_operation_did_not_issue_is_refused`
- `tests/all/profile_lifecycle.rs:423` `max_results_is_accepted_on_its_bounds_and_refused_outside_them`
- `tests/all/profile_lifecycle.rs:864` `list_profile_associations_narrows_by_filter_and_pages_every_record_once`
- `tests/all/resource_association_listing.rs:586` `the_listing_pages_in_a_stable_order_and_refuses_a_token_it_never_issued`
- `tests/all/resource_association_listing.rs:945` `resource_type_narrows_the_listing_before_the_page_is_cut`

## Steps to Reproduce

1. Open `services/service-com-amazonaws-route53profiles-route53profiles/src/ops/list_profiles.rs` and read lines 167-219.
2. Open `src/ops/list_profile_associations.rs` and read lines 176-249; the token decode, the `Bound::Excluded`/`Bound::Unbounded` resume bound, the `take(page_size)` cut and the `match page.last() { Some(last) if remaining.next().is_some() => ... }` token rule are the same statements, with only `TOKEN_MARKER`, the filter closure and the error-enum name changed.
3. Open `src/ops/list_profile_resource_associations.rs` and read lines 177-265 for the third copy of the same four rules.
4. Compare with `src/state.rs:846` `resolve_tagged_resource` and `src/state.rs:994` `TaggedResourceRefusal::lift`, where this crate already expresses one shared rule whose refusal each operation lifts into its own error enum — the seam the paging span is missing.
5. Confirm the drift risk: change the resume bound in one handler from `Bound::Excluded` to `Bound::Included` and observe that the other two list operations keep the old rule, so the three operations page differently while all three still compile.
