Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 3539cf96edcdd2de9b785a2a11b6aec03b92543b

# The Priority scoping of the lifecycle members is stated a second time inside ListOrganizationRecommendationAccounts instead of through the crate's one recommendation projection

_Filed: 2026-12-08T00:45:10Z_
_Operation: ListOrganizationRecommendationAccounts | Class: maintainability_

> _Note: this issue was identified against the code base at commit `3539cf96edcdd2de9b785a2a11b6aec03b92543b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` is the crate's declared single home for "the projection of a stored recommendation": `recommendation_summary` states the shared members (including the Priority scoping of `lifecycleStage` and the `lastUpdatedAt` stamp) and `recommendation_detail` states the detail members (including the Priority scoping of `updateReason`/`updateReasonCode` and the absent TAM attribution `updatedOnBehalfOf`/`updatedOnBehalfOfJobTitle`). Both read the entry through the `RecommendationReportable`/`ReportedRecommendation` seam that exists precisely so a view does not re-derive them.

`ListOrganizationRecommendationAccounts` is the one recommendation view that bypasses that seam. `account_lifecycle_summary` re-derives six of the eight members of `AccountRecommendationLifecycleSummary` directly off `RecommendationEntry`'s fields: the three `priority_scoped(...)` applications (`lifecycleStage`, `updateReason`, `updateReasonCode`), the `date_time(entry.last_updated_at_millis)` stamp, and the two TAM members pinned to `None`. Every one of those six is already computed, from the same stored fields and with the same rule, by `recommendation_summary`/`recommendation_detail`.

So the Priority-scoping rule now has two independent copies in this crate, and they can drift: a change to which members `priority_scoped` guards, or to how the `lastUpdatedAt` instant is rendered, lands in `crate::state` and silently leaves this handler on the old rule. The drift is also invisible to the suite: the seed only ever attaches an organization recommendation to a `priority` member recommendation (`src/state.rs:2649`), so no test ever observes this handler's three `priority_scoped` calls actually withholding a value.

The handler's own doc even asserts the two must agree ("exactly as the account-level read of that same recommendation does"), which is the property the shared projection exists to guarantee rather than to restate. Routing this view through `recommendation_detail` (plus the summary's `lifecycleStage`/`lastUpdatedAt`) and layering only the two members this shape states for itself — `accountId` and `accountRecommendationArn` — changes no response and no existing test: the values computed are byte-identical today.

## Evidence

The second copy — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/list_organization_recommendation_accounts.rs:130-139`:
```
    AccountRecommendationLifecycleSummary {
        account_id: crate::state::arn_account_id(&entry.arn),
        account_recommendation_arn: Some(entry.arn.clone()),
        lifecycle_stage: crate::state::priority_scoped(&entry.r#type, &entry.lifecycle_stage),
        updated_on_behalf_of: None,
        updated_on_behalf_of_job_title: None,
        update_reason: crate::state::priority_scoped(&entry.r#type, &entry.update_reason),
        update_reason_code: crate::state::priority_scoped(&entry.r#type, &entry.update_reason_code),
        last_updated_at: Some(crate::state::date_time(entry.last_updated_at_millis)),
    }
```

The first copy — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:985` and `:993` (inside `recommendation_summary`):
```
        lifecycle_stage: priority_scoped(reported.r#type, reported.lifecycle_stage),
...
        last_updated_at: Some(date_time(reported.last_updated_at_millis)),
```
and `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:1031-1039` (inside `recommendation_detail`):
```
    RecommendationDetail {
        description: reported.text.text(language).description.clone(),
        created_by: None,
        updated_on_behalf_of: None,
        updated_on_behalf_of_job_title: None,
        update_reason: priority_scoped(reported.r#type, reported.update_reason),
        update_reason_code: priority_scoped(reported.r#type, reported.update_reason_code),
        resolved_at: priority_scoped(reported.r#type, reported.resolved_at_millis).map(date_time),
    }
```

The rule the crate states about itself — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:946-959`:
```
/// This is the projection of a stored recommendation that ALL FOUR
/// recommendation views report ... so it is stated here ONCE,
...
/// Reporting the four views from one
/// projection is what makes them unable to disagree about a recommendation,
/// instead of agreeing only while four copies of the projection happen to be
/// written identically.
```
and `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:856-860`:
```
/// Handed out by [`RecommendationReportable::reported`] so
/// [`recommendation_summary`] and [`recommendation_detail`] project EITHER kind
/// of stored recommendation without naming either one
```

The handler asserting the two copies must agree — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/list_organization_recommendation_accounts.rs:115-119`:
```
/// `lifecycleStage`, `updateReason` and `updateReasonCode` go through
/// [`crate::state::priority_scoped`]: the model sources all three from Trusted
/// Advisor Priority, so a member account's recommendation the service produced
/// automatically reports none of them, exactly as the account-level read of that
/// same recommendation does.
```

Why the drift is untested — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:2649`:
```
            if row.recommendation_type == RECOMMENDATION_TYPE_PRIORITY {
```
so every seeded organization recommendation aggregates only `priority` member recommendations and the handler's scoping never withholds anything in a test.

Test coverage that must stay unchanged: `tests/all/organization_recommendation_accounts.rs` (pins each member row's `accountId`, `accountRecommendationArn`, `lifecycleStage`, `updateReason`, `updateReasonCode` and `lastUpdatedAt` against hand-written seed expectations, lines 1-79 state the rule and the `SEEDED` table), `tests/all/shared_lifecycle_write.rs` and `tests/all/priority_scoped_created_at.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs` and read `recommendation_summary` (lines 973-997) and `recommendation_detail` (lines 1026-1040): they are the crate's single statement of the stored-recommendation projection, including the `priority_scoped` guard on `lifecycleStage`, `updateReason` and `updateReasonCode`, the `date_time(last_updated_at_millis)` stamp, and `updatedOnBehalfOf`/`updatedOnBehalfOfJobTitle` pinned to `None`.
2. Open `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/ops/list_organization_recommendation_accounts.rs` and read `account_lifecycle_summary` (lines 127-140): the same six member computations are written out again off `RecommendationEntry`'s fields, without going through `RecommendationReportable::reported`.
3. Note that only `accountId` and `accountRecommendationArn` are members this shape states for itself; the other six duplicate the shared projection.
4. Change the Priority scoping in `crate::state` only (e.g. stop scoping `updateReasonCode`): `GetRecommendation`, `ListRecommendations`, `GetOrganizationRecommendation` and `ListOrganizationRecommendations` move, while `ListOrganizationRecommendationAccounts` keeps the old rule — the two copies have drifted with nothing failing.
5. Confirm no test catches the drift: `src/state.rs:2649` only seeds an organization recommendation for a `priority` recommendation, so `tests/all/organization_recommendation_accounts.rs` never exercises a member whose lifecycle members the scoping would withhold.
