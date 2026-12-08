Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Commit: 7b47b075edf4dbac2671622b59d771e63de3d52d

# The three absent-promotion-member refusals are bespoke sentences, not the one constraint clause every other handler-checked requirement of this crate states

_Filed: 2026-12-08T09:21:52Z_
_Operation: GetRecommendations | Class: error-response_

> _Note: this issue was identified against the code base at commit `7b47b075edf4dbac2671622b59d771e63de3d52d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE dialect for a requirement a HANDLER measures a request member against: `Value at '<member path>' failed to satisfy constraint: <requirement>`, produced from one place (`Denied::constraint`), explicitly so that "a client that lifts the clause out of the message reads one dialect whichever side of the boundary refused its value". Every other request-only requirement this crate checks in a handler goes through it: `numResults` past its documented maximum (`num_results_outside` -> `Denied::constraint(NUM_RESULTS_PATH, ...)`, state.rs:1036), the documented `metadataColumns` map key (state.rs:1161), the documented 10-column cap (state.rs:1090), and (since the fix of the open/fixed `metadataColumns` "metadata not enabled" issue) the two resource-dependent `metadataColumns` rules (state.rs:1204, state.rs:1215).

The three `promotions` members `GetRecommendations` requires in the SAME step-1 block are the exception: `requested_promotion` answers them with free-text `invalid("promotions[0].name is required.")` / `"promotions[0].percentPromotedItems is required."` / `"promotions[0].filterArn is required."` — no `Value at '...' failed to satisfy constraint:` clause at all, two statements after the `metadataColumns` requirements of the same request-only pass that do carry it.

The divergence is not only the envelope: the member PATH is spelled differently from the one the boundary states for the very same member. A promotion whose `name` breaks the modelled `@pattern` is refused by the boundary naming `promotions.1.member.name` (pinned in `tests/all/refusal_wording.rs:217`), while the handler's absent-member refusal for that same member names `promotions[0].name`. So `Promotion$name` comes back two ways — one dialect and one path spelling when the value is wrong, another dialect and another path spelling when it is missing — which is exactly the drift `Denied::constraint`'s doc and the rule-owning suite say cannot happen.

No part of the crate states a reason for the exception. `requested_promotion`'s own doc says the refusal is "a refusal naming the member", and `Denied::constraint`'s doc already covers a requirement the model does not express ("for a documented rule no constraint class expresses, this service's own sentence for that rule" goes in the requirement half of the clause) — which is how the `metadataColumns` rules, which the model does not carry either, are stated. The rule-owning suite `constraint_clause_value_withholding.rs` has no row for any promotion member (a grep of it for `promotion` returns nothing), which is why the divergence survived the pass that converted the other handler-checked clauses.

## Evidence

The rule, from `Denied::constraint`'s own doc — `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state.rs:791-814`:
```
    /// The refusal for a value a HANDLER measured against a requirement — a documented
    /// bound the model does not carry, or a documented map key — stated as a
    /// constraint-violation clause: the member path and the requirement the value broke,
    /// and no byte of the value the request sent.
    ...
    /// A requirement checked in a handler is the same statement about the same request member,
    /// so it is stated the same way and from ONE place: a client that lifts the clause
    /// out of the message reads one dialect whichever side of the boundary refused its value,
    /// and the same member cannot come back quoting the value under one requirement and
    /// withholding it under another.
    ///
    /// `requirement` is the `Member must …` sentence the framework words for a modelled
    /// constraint class ([`::service_common::validation_message::requirement`]) or, for a
    /// documented rule no constraint class expresses, this service's own sentence for that
    /// rule.
    pub fn constraint(member_path: &str, requirement: &str) -> Self {
        Self::invalid(format!(
            "Value at '{member_path}' failed to satisfy constraint: {requirement}"
        ))
    }
```

The rule restated by the suite that owns it — `tests/all/constraint_clause_value_withholding.rs:6-18`:
```
//! The rule, over every constraint class and every member that carries one: a clause names
//! the offending MEMBER PATH and the requirement the value broke — `Value at '<path>'
//! failed to satisfy constraint: <requirement>` — and states no byte of the value the
//! request sent. ... and a requirement a HANDLER checks — a documented bound the model
//! does not carry, a documented map key, a column the resolved Items dataset has to carry —
//! is the same statement about the same request member, so it is stated the same way.
//!
//! So one member cannot come back two ways
```

The three refusals that do not — `src/ops/get_recommendations.rs:605-626`:
```
fn requested_promotion(
    promotions: Option<&[Promotion]>,
) -> Result<Option<RequestedPromotion<'_>>, GetRecommendationsError> {
    let Some(promotion) = promotions.and_then(<[Promotion]>::first) else {
        return Ok(None);
    };
    let Some(name) = registry::present(promotion.name.as_deref()) else {
        return Err(invalid("promotions[0].name is required."));
    };
    let Some(percent) = promotion.percent_promoted_items else {
        return Err(invalid("promotions[0].percentPromotedItems is required."));
    };
    let Some(filter_arn) = registry::present(promotion.filter_arn.as_deref()) else {
        return Err(invalid("promotions[0].filterArn is required."));
    };
```
(`invalid` is the plain-message channel, `get_recommendations.rs:679-684`; the same bespoke sentence is repeated at `get_recommendations.rs:652`.)

The sibling requirements of the SAME request-only pass, which do use the clause — `src/state.rs:1155-1165`:
```
        // ([`Denied::constraint`]), so it is the same clause whichever key broke the rule
        if metadata_columns.keys().any(|dataset| dataset != METADATA_DATASET_ITEMS) {
            return Err(Denied::constraint(
                METADATA_COLUMNS_PATH,
                &format!("the map key must be {METADATA_DATASET_ITEMS}"),
            ));
```
and `src/state.rs:1089-1094` (the 10-column cap) and `src/state.rs:1035-1040` (`numResults`). All three are reached from the same block of `GetRecommendations` step 1 as `requested_promotion`: `get_recommendations.rs:264-279`.

The two dialects side by side in ONE test table — `tests/all/request_only_refusal_order.rs:156-165` states the dialect for a handler-checked requirement:
```
/// The refusal for `numResults` past the maximum that applies to the request: the member
/// path and the bound it broke, and no byte of the value the caller sent — the one
/// constraint-clause dialect this service states, in a handler exactly as at its boundary
/// (`constraint_clause_value_withholding.rs` owns that rule).
fn num_results_past(max: usize) -> String {
    format!(
        "Value at 'numResults' failed to satisfy constraint: Member must have value \
         less than or equal to {max}"
    )
}
```
and fourteen lines of rows later the same table expects the promotion members in the other dialect — `tests/all/request_only_refusal_order.rs:324-338`:
```
                RequestOnly {
                    case: "a promotion with no name",
                    members: json!({ "promotions": promotion_without("name") }),
                    refusal: "promotions[0].name is required.".to_string(),
                },
                RequestOnly {
                    case: "a promotion with no percentPromotedItems",
                    members: json!({ "promotions": promotion_without("percentPromotedItems") }),
                    refusal: "promotions[0].percentPromotedItems is required.".to_string(),
                },
                RequestOnly {
                    case: "a promotion with no filterArn",
                    members: json!({ "promotions": promotion_without("filterArn") }),
                    refusal: "promotions[0].filterArn is required.".to_string(),
                },
```
That suite's stated rule is the ORDER of refusals (`:6-13`: "a refusal whose every input comes from the REQUEST … is settled BEFORE the request's campaign or recommender is resolved"); it states no reason for these three being worded outside the dialect its own helper doc at `:156-159` calls "the one constraint-clause dialect this service states, in a handler".

The boundary's path spelling for the SAME member — `tests/all/refusal_wording.rs:198-217` (a promotion `name` that breaks the modelled `@pattern`):
```
                    "promotions": [{
                        "name": value,
...
            pattern_clause("promotions.1.member.name", NAME_PATTERN_UNANCHORED),
```
with `pattern_clause` = `"1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: …"` (`tests/all/refusal_wording.rs:50-63`). So the boundary names `promotions.1.member.name` and the handler names `promotions[0].name` for one member.

Test coverage: the rule-owner `tests/all/constraint_clause_value_withholding.rs` carries NO promotion row (grep for `promotion` in that file: no match), so nothing pins these three in the dialect; only `tests/all/request_only_refusal_order.rs:327,332,337` pins the bespoke strings, incidentally, as the expected winner of the ordering assertion.

## Steps to Reproduce

1. Read `src/state.rs:791-814` and `tests/all/constraint_clause_value_withholding.rs:6-18`: a requirement this service's handler measures a request member against is stated as `Value at '<member path>' failed to satisfy constraint: <requirement>`, from one place, so one member cannot come back two ways.
2. Register an ACTIVE `USER_PERSONALIZATION` campaign through `registry::register_campaign` with metadata in recommendations enabled.
3. POST `/recommendations` with `{"campaignArn": "<that campaign>", "userId": "user-1", "numResults": 3, "metadataColumns": {"INTERACTIONS": ["GENRE"]}}`. Observe HTTP 400 `InvalidInputException` with `Value at 'metadataColumns' failed to satisfy constraint: the map key must be ITEMS` (`src/state.rs:1161-1165`).
4. POST the same request with the map key corrected and `"promotions": [{"percentPromotedItems": 50, "filterArn": "arn:aws:personalize:us-east-1:000000000000:filter/f"}]` (the promotion's `name` omitted). Observe HTTP 400 `InvalidInputException` with `promotions[0].name is required.` — no `Value at '...' failed to satisfy constraint:` clause (`src/ops/get_recommendations.rs:611-613`). Repeat omitting `percentPromotedItems`, then `filterArn`, for the other two.
5. POST the same request with the promotion's `name` PRESENT but breaking the modelled `@pattern` (e.g. `"-bad-name"`). Observe the boundary clause `1 validation error detected: Value at 'promotions.1.member.name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9\-_]*` (pinned at `tests/all/refusal_wording.rs:217`).
6. Compare steps 4 and 5: one member, one error channel, two envelopes and two member-path spellings — and compare step 3 with step 4: two requirements of the same request-only pass, one in the clause dialect and one outside it.
