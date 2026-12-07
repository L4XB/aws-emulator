Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 674317b97fc776176c916759a2ea6cd07dbd6b4a

# GetPersonalizedRanking reads userId two ways: through the crate's presence rule for the gate, raw for the score and the interaction lookup

_Filed: 2026-12-07T13:01:13Z_
_Operation: GetPersonalizedRanking | Class: maintainability_

> _Note: this issue was identified against the code base at commit `674317b97fc776176c916759a2ea6cd07dbd6b4a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE reading of a `UserID`/`ItemID` member — `crate::state::present`, which reads the empty string as the member not being supplied — and says every handler reads those members through it. `GetPersonalizedRanking` applies it once, at the top of its personalization-input step, and binds the result to `user_id`; it then NEVER uses that value again. The two places that actually consume the member — the interaction rows a filter clause over the `Interactions` dataset reads, and the scoring seed — take `&input.user_id` raw instead.

Both sibling handlers in the same crate pass the presence-normalized value at the equivalent lines: `GetActionRecommendations` passes `user_id` to `action_interactions_of` and to `Seed::without_context`, and `GetRecommendations` passes it through `RequiredInput::personalizing_user(user_id)` / `RequiredInput::personalization(user_id, item_id)`.

No response changes today: the `missing_input` gate three lines above refuses an empty `userId` for this operation (it serves `PERSONALIZED_RANKING` only, whose required input is the user), so by the time the raw member is read it is provably non-empty and `present` would return exactly it. That is why this is reported as a consistency defect and not as wrong behaviour: the same member is read two ways inside one handler, so the two readings can drift — any change to the presence rule, or to which input this operation's recipe type requires, silently stops applying to the score and to the filter's interaction rows while still applying to the gate. The fix (pass the already-computed `user_id`, as both siblings do) leaves every response and every existing test unchanged.

## Evidence

The rule, from `crate::state::present`'s own doc — `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state.rs:1249-1255`:
```
/// A request member that is present and not empty, as a `&str`.
///
/// `userId` and `itemId` are bounded only by a `@length` that starts at 0, so the
/// boundary validator accepts an empty string for either; an empty string identifies no
/// user and no item, so every handler reads it as the member not being supplied. The
/// entries of `GetPersonalizedRanking`'s `inputList` target that same `ItemID` shape, so
/// an entry that is the empty string is read the same way: it names no item.
```
restated by `RequiredInput::missing_input` — `src/state.rs:295-298`: "Each argument is the request's member as the caller already read it through this crate's one presence rule ([`present`]) — this applies no normalization of its own …"

The handler applies it and then drops it — `src/ops/get_personalized_ranking.rs:254`:
```
        let user_id = registry::present(Some(input.user_id.as_str())).unwrap_or_default();
```
and the two consumers read the member RAW — `src/ops/get_personalized_ranking.rs:306`:
```
        let recorded = ingested.interactions_of(&input.user_id);
```
`src/ops/get_personalized_ranking.rs:344-348`:
```
        let seed = scoring::Seed::with_context(
            &campaign.arn,
            &input.user_id,
            input.context.as_ref(),
        );
```

The sibling handlers of the SAME crate pass the normalized value at the same two points — `src/ops/get_action_recommendations.rs:257`, `:277`, `:293`:
```
        let user_id = registry::present(input.user_id.as_deref()).unwrap_or_default();
...
        let recorded = ingested.action_interactions_of(user_id);
...
        let seed = scoring::Seed::without_context(&campaign.arn, user_id);
```
and `src/ops/get_recommendations.rs:294`, `:324`, `:360-365`:
```
        let user_id = registry::present(input.user_id.as_deref()).unwrap_or_default();
...
        let recorded = ingested.interactions_of(resolved.required_input.personalizing_user(user_id));
...
        let personalization = resolved.required_input.personalization(user_id, item_id);
        let seed = scoring::Seed::with_context(
            &resolved.scope,
            personalization,
            input.context.as_ref(),
        );
```

Test coverage that pins the equivalence (and therefore that the fix is behaviour-preserving): `tests/all/empty_string_member_constraints.rs:18-20` — "`UserID` / `ItemID` — `length 0..256` and no pattern. The empty string satisfies every constraint they carry, so it reaches the handler, which reads it as the member not being supplied (`crate::state::present`) and refuses NAMING THE MEMBER" — the suite spans "every length-only personalization member of every operation" (`:22-24`), so an empty `userId` on `POST /personalize-ranking` is refused before line 306 or line 344 is reached; `tests/all/shared_score_seed.rs` and `tests/all/inference.rs` pin the scores and ordering that must not change.

## Steps to Reproduce

1. Read `src/state.rs:1249-1255`: this crate has ONE presence rule for `userId`/`itemId`, and `every handler reads it as the member not being supplied` through `present`.
2. Read `src/ops/get_personalized_ranking.rs:254`: the handler computes `user_id` through that rule.
3. Read `src/ops/get_personalized_ranking.rs:306` and `:344-348`: the interaction lookup and the scoring seed are handed `&input.user_id`, not `user_id` — the computed value is used only by the `missing_input` gate at `:255-263`.
4. Compare with `src/ops/get_action_recommendations.rs:277`/`:293` and `src/ops/get_recommendations.rs:324`/`:360`, where the same two consumers are handed the presence-normalized value.
5. Note that `tests/all/empty_string_member_constraints.rs:18-24` pins the empty-`userId` refusal for every operation, so the two readings coincide today: passing `user_id` at `:306` and `:346` changes no response and no test.
