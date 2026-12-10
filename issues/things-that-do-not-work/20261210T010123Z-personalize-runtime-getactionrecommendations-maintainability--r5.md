Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 02077853f33c0b7ddb4d43fa13c3bda80d507d64

# Two of the three inference handlers hand the raw userId to the interaction reader instead of asking RequiredInput::personalizing_user, the predicate the crate says owns that question

_Filed: 2026-12-10T01:01:23Z_
_Operation: GetActionRecommendations | Class: maintainability_

> _Note: this issue was identified against the code base at commit `02077853f33c0b7ddb4d43fa13c3bda80d507d64`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states, in exactly one place, WHICH user's recorded interactions an inference call reads: `RequiredInput::personalizing_user`. Its doc calls itself "the user whose recorded interactions an inference call reads", and the two questions a handler asks of a resolved resource's `RequiredInput` are siblings — "was the input supplied?" (`missing_input`) and "whose interactions do we read?" (`personalizing_user`), both derived from the single `RequiredInput::personalization` match.

`GetRecommendations` asks both. `GetActionRecommendations` and `GetPersonalizedRanking` ask `missing_input` one statement earlier and then bypass `personalizing_user`, handing the raw `user_id` straight to `action_interactions_of` / `interactions_of`. So the branch "which personalization input does this resource actually use" is re-stated inline (by the handler knowing its own recipe type) in two handlers and asked of the registry in the third — the same shape as the already-fixed "the required personalization input gate is implemented three times, once exhaustively and twice by hand".

There is no behavioural difference today: `RecipeType::required_input` maps both `PERSONALIZED_ACTIONS` and `PERSONALIZED_RANKING` to `RequiredInput::User`, so `personalizing_user(user_id) == user_id` on both paths. That is precisely the drift risk: the two copies agree only because of a value in a `match` neither of them reads. A change to `RecipeType::required_input` for either of those two recipe types updates `GetRecommendations`' interaction reader through the compiler-checked predicate and silently leaves the other two reading the wrong user's rows — the very leak the fixed issue "A spurious userId still changes which items GetRecommendations returns, through the interaction-reading filter path the crate says it cannot reach" introduced `personalizing_user` to close, closed on one of the three operations only.

The fix is to route the two bypassing handlers' interaction reads through the same predicate (`campaign.required_input().personalizing_user(user_id)` and `RecipeType::PersonalizedRanking.required_input().personalizing_user(user_id)`, matching the `missing_input` call each already makes). Every response and every existing test stays byte-identical, because the two expressions evaluate to the same `&str` for both recipe types today.

## Evidence

The rule, stated once — `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state.rs:265-275`:
```
    /// The user a request against a resource that needs `self` personalizes FOR, out of
    /// a request's `userId`: the user whose recorded interactions an inference call reads
    /// (see [`ingested::Ingested::interactions_of`]).
    ///
    /// This is [`RequiredInput::personalization`] asked for the user input alone, so a
    /// resource that uses the ITEM input, or neither, personalizes for no user at all: a
    /// `userId` such a request carries anyway is not used, by a filter clause over an
    /// interaction dataset any more than by a score.
    pub fn personalizing_user(self, user_id: &str) -> &str {
        self.personalization(user_id, "")
    }
```

The path that ASKS it — `src/ops/get_recommendations.rs:300` and `:328`:
```
        if let Some(member) = resolved.required_input.missing_input(user_id, item_id) {
...
        let recorded = ingested.interactions_of(resolved.required_input.personalizing_user(user_id));
```

Bypass 1 — `src/ops/get_action_recommendations.rs:258` asks the sibling predicate, `:277` does not:
```
        if let Some(member) = campaign.required_input().missing_input(user_id, "") {
...
        let recorded = ingested.action_interactions_of(user_id);
```

Bypass 2 — `src/ops/get_personalized_ranking.rs:258-260` asks the sibling predicate, `:311` does not:
```
        if let Some(member) = RecipeType::PersonalizedRanking
            .required_input()
            .missing_input(user_id, "")
...
        let recorded = ingested.interactions_of(user_id);
```

Why the two copies agree today, and only today — `src/state.rs:226-232`:
```
    pub fn required_input(self) -> RequiredInput {
        match self {
            Self::UserPersonalization | Self::PersonalizedRanking => RequiredInput::User,
            Self::RelatedItems => RequiredInput::Item,
            Self::PersonalizedActions => RequiredInput::User,
        }
    }
```

Test coverage that must stay unchanged, and which shows the seam is pinned for one operation only:
- `tests/all/one_user_id_reading.rs:3-13` pins that one reading of `userId` feeds every consumer — "the gate that asks whether the personalization input the operation needs was supplied, the interaction rows a filter clause over an interaction dataset reads, and the seed of the prediction score" — across all three operations; the value handed in is unchanged by the fix.
- `tests/all/unused_personalization_input.rs:3` and `:23-28` drive the `personalizing_user` path ("a filter clause over an interaction dataset reads the interactions recorded by the user the request personalizes FOR") but are scoped to "Which request members may move a `GetRecommendations` response at all" — the two bypassing operations have no such rows.
- `tests/all/recorded_interaction_order.rs`, `tests/all/event_propagation.rs` and `tests/all/action_filter_value_forms.rs` exercise the interaction-reading filter path on the action and ranking routes and must keep passing byte-for-byte.

## Steps to Reproduce

1. Read `src/state.rs:265-275`: `RequiredInput::personalizing_user` declares itself the answer to "the user whose recorded interactions an inference call reads", and that a resource which does not use the user input "personalizes for no user at all".
2. Read `src/ops/get_recommendations.rs:328`: that handler asks the predicate — `ingested.interactions_of(resolved.required_input.personalizing_user(user_id))`.
3. Read `src/ops/get_action_recommendations.rs:258` then `:277`: the same handler asks `campaign.required_input().missing_input(user_id, "")` for the sibling question, then hands the RAW `user_id` to `ingested.action_interactions_of(user_id)` rather than `campaign.required_input().personalizing_user(user_id)`.
4. Read `src/ops/get_personalized_ranking.rs:258-260` then `:311`: same pattern — `RecipeType::PersonalizedRanking.required_input().missing_input(user_id, "")`, then `ingested.interactions_of(user_id)`.
5. Read `src/state.rs:226-232`: the three paths agree only because `PERSONALIZED_RANKING` and `PERSONALIZED_ACTIONS` both map to `RequiredInput::User` in a `match` the two bypassing handlers never read; change either arm and only `GetRecommendations` follows.
6. Route the two bypassing reads through the predicate each handler already calls one statement earlier and re-run `cargo test -p service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime`: every suite above must pass unchanged, since both expressions evaluate to the same `&str` for `RequiredInput::User`.
