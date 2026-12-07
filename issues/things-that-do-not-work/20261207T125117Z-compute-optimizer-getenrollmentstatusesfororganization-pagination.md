Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Commit: 560cabdd29fa60dd384273895544f5dac46cc261

# The organization enrollment walk is paged by positional OFFSET over a roster re-read from AWS Organizations and a clock-derived Status filter, so a resumed page skips or repeats a member account

_Filed: 2026-12-07T12:51:17Z_
_Operation: GetEnrollmentStatusesForOrganization | Class: pagination_

> _Note: this issue was identified against the code base at commit `560cabdd29fa60dd384273895544f5dac46cc261`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetEnrollmentStatusesForOrganization` re-derives its sequence on every call — one row per member account AWS Organizations currently records, each carrying the status the CLOCK has made due — and then pages that sequence with `crate::state::resume_offset` / `crate::state::offset_page`, i.e. its `nextToken` names a POSITION in the sequence rather than the member account the page stopped before.

Two things move the positions of that sequence between two pages of one walk:

1. The roster is another service's state, read live per request (`crate::state::organization_membership`). Rows are in account-id order, so an account AWS Organizations adds to (or removes from) the organization between two pages inserts/removes a row in the MIDDLE of the sequence. The stored offset then names a different account: an added account with a smaller id makes the second page repeat the account the first page already reported, and a removed account makes the second page skip the account that followed it — silently, because the cursor's fingerprint covers only `(Self::NAME, &filters)` and still matches.
2. The `Status` the `EnrollmentFilter` selects on is not stored either: a member account reports the transient `Pending` for `MEMBER_ENROLLMENT_DELAY` after an `UpdateEnrollmentStatus` that includes the member accounts, and then the status that call asked for. A walk filtered on `Status=Pending` therefore shrinks under the walker's feet, so the offset the service itself minted becomes unreachable and the caller's own valid `nextToken` is refused with `InvalidParameterValueException`.

Every sibling reader of this crate whose selection is re-derived per call pages by the BOUNDARY record instead (`crate::state::boundary_page` / `encode_resource_page_token`), and `GetRDSDatabaseRecommendations` states the reason in so many words. This reader skips that existing helper, and the state module meanwhile asserts the opposite of what its offset cursor delivers ("so a page boundary a reader hands out stays where it was").

## Evidence

The selection is re-derived per call and then paged by POSITION —
`services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_enrollment_statuses_for_organization.rs:203-210`:
```
        let selection_fingerprint = crate::state::fingerprint(&(Self::NAME, &filters));
        let Some(offset) =
            crate::state::resume_offset(input.next_token.as_deref(), &selection_fingerprint)
        else {
            return Err(invalid_parameter(
                crate::state::INVALID_NEXT_TOKEN_MESSAGE.to_string(),
            ));
        };
```
`services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_enrollment_statuses_for_organization.rs:253-259`:
```
        let guard = state.lock();
        let selected: Vec<AccountEnrollmentStatus> = guard
            .organization_enrollment_statuses(&membership, now)
            .into_iter()
            .filter(|row| crate::state::account_enrollment_matches_filters(row, &filters))
            .collect();
        drop(guard);
```
`services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_enrollment_statuses_for_organization.rs:269-270`:
```
        let Some((page, next_token)) =
            crate::state::offset_page(selected, offset, page_size, selection_fingerprint)
```

The rows come from ANOTHER service's live store, in account-id order —
`services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/organization_inventory.rs:25-29`:
```
//! Reads only: the organization roster is another service's state, and nothing here writes to
//! it, nor to this service's own store.
```
`services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/organization_inventory.rs:192-200`:
```
    // The roster is keyed by account id in a sorted map, so taking the ids in iteration order
    // is account-id order; the ceiling stops the projection rather than growing with it.
    let member_account_ids: Vec<String> = roster
        .accounts
        .keys()
        .filter(|account_id| **account_id != management_account)
        .take(MAX_ORGANIZATION_MEMBER_ACCOUNTS)
        .cloned()
        .collect();
```

The claim the offset cursor breaks —
`services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/organization_inventory.rs:57-61`:
```
    /// The organization's member accounts other than the account this service answers for, in
    /// account-id order — which is also the order a page of them walks, so a page boundary a
    /// reader hands out stays where it was. At most [`MAX_ORGANIZATION_MEMBER_ACCOUNTS`] of
    /// them.
```
`services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:522-524`:
```
/// The ENROLLMENT this API has written for member accounts of the organization, keyed by
/// account id, which is also the order a page walks them in — so a page boundary a reader
/// hands out stays where it was.
```

The status the filter selects on is owed by the clock, not stored —
`services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:480-487`:
```
    /// The `Status` this member account reports at `now`.
    pub fn status_at(&self, now: f64) -> &str {
        if self.is_pending_at(now) {
            STATUS_PENDING
        } else {
            &self.status
        }
    }
```
`services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:652-656`:
```
        let member = match filter.name.as_deref() {
            Some(ENROLLMENT_FILTER_STATUS) => row.status.as_deref(),
            _ => None,
        };
        member.is_some_and(|member| values.iter().any(|value| value == member))
```
`services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:421`:
```
pub const MEMBER_ENROLLMENT_DELAY: Duration = Duration::from_millis(500);
```

The sibling rule this reader skips —
`services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_rds_database_recommendations.rs:316-324`:
```
        // WHERE a resumed walk starts: the DATABASE the token names, not a position in the
        // sequence. The selection below is re-derived from the account's live Amazon RDS
        // inventory on every call, so the positions of its members shift whenever that
        // inventory changes between two pages of one walk — and a position would then name a
        // different database, skipping one the walk never reported or reporting one twice.
        // Naming the boundary resource itself is what makes a page of this walk resume at
        // exactly the database it stopped before, which is how this service's other readers
        // over a live inventory — EC2 instances, EBS volumes, Lambda function versions, Amazon
        // ECS services — resume theirs ([`crate::state::decode_resource_page_token`]).
```

Test coverage: no test pages this reader across a change. `services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/tests/all/organization_enrollment_statuses.rs:638` (`pages_walk_every_member_account_exactly_once`) and `:685` (`a_page_never_exceeds_the_documented_maximum`) walk a FIXED, settled roster, and `tests/all/shared_paging_rules.rs:1508-1513` (`record_organization`) records the three member accounts once up front and never changes them mid-walk.

## Steps to Reproduce

1. Record an organization whose management account is the account this emulator presents, with the member accounts `200000000002` and `200000000003`, in the AWS Organizations store.
2. Opt in with `UpdateEnrollmentStatus {"status":"Active","includeMemberAccounts":true}`.
3. Call `GetEnrollmentStatusesForOrganization {"maxResults": 1}` — the page reports `200000000002` and carries a `nextToken` whose cursor is the offset `1`.
4. Through AWS Organizations, add the member account `200000000001` to the organization (an id that sorts before the two already held).
5. Call `GetEnrollmentStatusesForOrganization {"maxResults": 1, "nextToken": "<token>"}`: the second page reports `200000000002` again — the row that moved from position 0 to position 1 — so the walk repeats an account and never reports `200000000001`. Removing `200000000002` instead makes the resumed page skip `200000000003`.
6. For the clock-driven half: with the same organization, call `UpdateEnrollmentStatus {"status":"Active","includeMemberAccounts":true}` and immediately call `GetEnrollmentStatusesForOrganization {"maxResults": 1, "filters": [{"name": "Status", "values": ["Pending"]}]}`, keep the `nextToken`, wait out `MEMBER_ENROLLMENT_DELAY` (500 ms) and replay it: the selection is now empty, so the token the service itself minted is refused with `InvalidParameterValueException`.
