Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 3014aeb37c302bc88b2b0bcdecaa9f32f7503c46

# The batch's per-entry ConflictException is worded inline in the handler, although the crate declares that every refusal worded from the resource lives in state.rs and takes the entry's noun from NamedResource

_Filed: 2027-01-02T03:16:30Z_
_Operation: BatchUpdateRecommendationResourceExclusion | Class: error-response_

> _Note: this issue was identified against the code base at commit `3014aeb37c302bc88b2b0bcdecaa9f32f7503c46`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` declares, in its module header and again on the `NamedResource` trait, that the refusals this service words from the resource it was asked for live in `state.rs`, are worded from the noun `NamedResource` declares once per kind of stored entry, and are "stated once rather than once per handler". It names exactly TWO of them: `missing_resource`'s 404 and `lifecycle_update_conflict`'s 409.

But this crate words a THIRD refusal from the resource it was asked for, and it lives in the batch handler rather than in `state.rs`: the per-entry `ConflictException` an entry earns when the recommendation that owns the named resource is prioritized. Its sentence is built by an inline `format!` in `handle`, and it spells the entry's noun (`"recommendation resources"`) as a literal instead of reading `ResourceEntry::RESOURCE_NOUN`, the constant `state.rs` declares as the one place that noun is written. `state.rs` itself acknowledges that this third refusal exists — the doc on `is_priority` names "the per-entry refusal the exclusion batch operation answers" beside `lifecycle_update_conflict`'s — so the same file both asserts there are only two such refusals and names a third.

The consequence is the one the crate's own sentence warns about: the noun is now declared in two places, so renaming `ResourceEntry::RESOURCE_NOUN` re-words the batch's not-found entry (which DOES go through `missing_resource_message::<ResourceEntry>`, 15 lines earlier in the same loop) while leaving this conflict entry naming the old noun — the two entries of one response would then call the same kind of stored entry two different things. This is the same defect shape the already-fixed issue `20261224T073329Z-…-error-response--r2` removed from this handler's second 404 branch; the 409-equivalent branch beside it was left hand-worded.

## Evidence

The census, in the crate's state module header — services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:96-102:
```
//! Both refusals this service words from the resource it was asked for live
//! here for that same reason, beside the noun [`NamedResource`] declares once
//! per kind of stored entry: [`missing_resource`] is the 404 every operation
//! answers for an identifier the store holds no entry under, and
//! [`lifecycle_update_conflict`] the 409 beside it. Each is stated once rather
//! than once per handler, …
```

and again on the trait that owns the noun — state.rs:756-761:
```
/// The noun is declared ONCE per kind of stored entry, here, so every refusal
/// this service words from the resource — [`missing_resource`]'s 404 and
/// [`lifecycle_update_conflict`]'s 409 — words it from the ENTRY rather than
/// once per operation: two operations resolving the same identifier cannot name
/// one absent or inapplicable resource differently.
```
with the noun itself at state.rs:775-777:
```
impl NamedResource for ResourceEntry {
    const RESOURCE_NOUN: &'static str = "recommendation resource";
}
```
and the 409 that does read it — state.rs:903-914:
```
pub fn lifecycle_update_conflict<Entry: LifecycleWritable>(
    entry: &Entry,
) -> Option<ConflictException> {
    (!is_priority(entry.recommendation_type())).then(|| ConflictException {
        message: format!(
            "the lifecycle of the {} {} {} cannot be updated: this operation only supports \
             prioritized recommendations",
            entry.recommendation_type(),
            Entry::RESOURCE_NOUN,
            entry.arn(),
```

The third refusal, worded inline in the handler — src/ops/batch_update_recommendation_resource_exclusion.rs:370-381:
```
                Some(kind) if crate::state::is_priority(kind) => {
                    errors.push(entry_error(
                        &exclusion.arn,
                        "ConflictException",
                        format!(
                            "the exclusion status of {} cannot be updated: this operation does \
                             not support prioritized recommendation resources",
                            exclusion.arn
                        ),
                    ));
                    continue;
                }
```
while the branch 30 lines above it, in the same loop, goes through the crate's one home — batch_update_recommendation_resource_exclusion.rs:339-346:
```
            let Some(resource) = store.recommendation_resources.get_mut(&exclusion.arn) else {
                errors.push(entry_error(
                    &exclusion.arn,
                    "ResourceNotFoundException",
                    missing_resource_message::<ResourceEntry>(&exclusion.arn),
                ));
```

The same file names the third refusal it says does not exist — state.rs:498-501:
```
/// The one predicate behind the Priority scoping [`priority_created_at`] and
/// [`priority_scoped`] apply, the refusal [`lifecycle_update_conflict`]
/// answers and the per-entry refusal the exclusion batch operation answers, so
/// no surface of this service can decide it differently.
```

Test coverage: `tests/all/priority_predicate_one_home.rs:21-24` drives this very branch and pins only its error CODE ("refuses the entry of a Priority-produced recommendation's resource, per entry, with `ConflictException`"); `tests/all/missing_resource_one_builder.rs` pins that the absent-identifier sentence comes from one builder, and nothing pins where the inapplicable-resource sentence is built — which is why the two statements in state.rs can disagree.

## Steps to Reproduce

1. Read services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:96-102 and 756-761: the crate states that the refusals it words from the resource it was asked for are exactly two, live in state.rs, take the resource noun from `NamedResource::RESOURCE_NOUN`, and are "stated once rather than once per handler".
2. Read src/ops/batch_update_recommendation_resource_exclusion.rs:370-381: a third such refusal — the per-entry `ConflictException` for a resource whose owning recommendation is prioritized — is built by an inline `format!` in the handler and spells the noun `"recommendation resources"` as a literal.
3. Read state.rs:498-501: the same file names that third refusal ("the per-entry refusal the exclusion batch operation answers"), so the "Both refusals" census above it cannot be true.
4. Note the drift the crate's own sentence warns about: change `ResourceEntry::RESOURCE_NOUN` (state.rs:776) and the batch's not-found entry (which calls `missing_resource_message::<ResourceEntry>`, line 343) re-words while the conflict entry at line 375 keeps the old noun, so one response names the same kind of stored entry two different things.
