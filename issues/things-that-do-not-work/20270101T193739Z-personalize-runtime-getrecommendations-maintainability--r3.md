Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 9d52ceab8075726a8fb1b9f64bf75b53bea4a47c

# The "a skip_validation filterValues map gets its entry COUNT clause then its KEY clause" pairing is written out four times instead of once

_Filed: 2027-01-01T19:37:39Z_
_Operation: GetRecommendations | Class: maintainability_

> _Note: this issue was identified against the code base at commit `9d52ceab8075726a8fb1b9f64bf75b53bea4a47c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`boundary.rs` states ONE rule for every `filterValues` map of this service — because each such member carries `skip_validation`, the boundary walk measures neither the map's own entry count nor its keys, so the operation that takes the map must measure BOTH, count clause first and key clause second, and hand them to `map_key_refusal`.

That pairing (which two clauses, and in which order) is implemented four times in this crate's own handler code — once per `filterValues` map the service takes:

1. `GetRecommendations`' own map (`key_clauses`),
2. the map carried by `GetRecommendations`' `promotions` entry (same function, further down),
3. `GetPersonalizedRanking`'s map (inline array),
4. `GetActionRecommendations`' map (inline array).

The wording and the constraints themselves are already centralised in `crate::state::boundary` — what is copied is the rule that BOTH clauses apply to such a map and that the count comes first. Four copies of one rule can drift: a fix applied to one site (for example a change to which clause is stated first, which is already the subject of an open issue against `key_clauses`) leaves the other three behind, and `GetActionRecommendations` — whose only map is a `filterValues` — would silently keep the old pairing.

The fix is a single registry helper that returns the two clauses for one `filterValues` member path (e.g. `registry::filter_values_clauses(member_path, map) -> [Option<String>; 2]`), called from all four sites. It emits exactly the same clauses in exactly the same order, so every response and every existing test stays byte-identical; only the number of places the pairing is written changes.

## Evidence

The rule, stated ONCE in prose — `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state/boundary.rs:32-35`:
```
//! What the model says about the map ITSELF is applied to every
//! one of them in the operation that takes it, ahead of anything it resolves: its KEYS against
//! the key shape ([`map_key_clause`]) and its ENTRY COUNT against the map shape
//! ([`filter_values_count_clause`]).
```
and the claim that the handler side carries no rule of its own — `src/ops/get_recommendations.rs:653-658`:
```
/// also the ones the boundary walk judges by nothing ([`crate::ops::types`] carries
/// `skip_validation` for them), so their own entry COUNT is measured here beside their keys. The
/// constraints and the wording are the registry's one statement of them
/// ([`crate::state::map_key_clause`], [`crate::state::filter_values_count_clause`]), so this
/// function decides only WHICH maps this operation carries.
```

Copy 1 — `src/ops/get_recommendations.rs:662-666`:
```
        registry::filter_values_count_clause(
            registry::FILTER_VALUES_PATH,
            input.filter_values.as_ref(),
        ),
        registry::map_key_clause(registry::FILTER_VALUES_PATH, input.filter_values.as_ref()),
```

Copy 2 — the promotion's map, `src/ops/get_recommendations.rs:684-687`:
```
                [
                    registry::filter_values_count_clause(&path, promotion.filter_values.as_ref()),
                    registry::map_key_clause(&path, promotion.filter_values.as_ref()),
                ]
```

Copy 3 — `src/ops/get_personalized_ranking.rs:247-251`:
```
            registry::filter_values_count_clause(
                registry::FILTER_VALUES_PATH,
                input.filter_values.as_ref(),
            ),
            registry::map_key_clause(registry::FILTER_VALUES_PATH, input.filter_values.as_ref()),
```

Copy 4 — `src/ops/get_action_recommendations.rs:219-223`:
```
            registry::filter_values_count_clause(
                registry::FILTER_VALUES_PATH,
                input.filter_values.as_ref(),
            ),
            registry::map_key_clause(registry::FILTER_VALUES_PATH, input.filter_values.as_ref()),
```

Test coverage that pins the observable output of all four copies (so a single-helper refactor is verifiable without changing any assertion):
- `tests/all/map_value_length_bounds.rs:307-417` — `a_promotion_filter_value_map_is_still_held_to_the_map_shape_and_its_keys`, asserting `Value at 'promotions.1.member.filterValues' failed to satisfy constraint: Member must have length less than or equal to 25` for the count clause and the key clause for the same member.
- `tests/all/map_value_length_bounds.rs:3-36` — the suite drives the request's own `filterValues` over `RECOMMENDATIONS`, `PERSONALIZE_RANKING` and `ACTION_RECOMMENDATIONS` (`tests/all/map_value_length_bounds.rs:44-46`).
- `tests/all/map_entry_constraint_refusals.rs:309` and `:351` — `a_map_key_outside_its_shape_is_refused_at_the_map_member_before_anything_resolves` and `two_maps_of_one_request_are_two_counted_validation_errors_in_one_envelope`, which pin the key half and the envelope ORDER the clauses are collected in.

## Steps to Reproduce

1. Read `src/state/boundary.rs:32-35`: the entry COUNT and the KEYS of every `filterValues` map are measured 'in the operation that takes it', as one rule.
2. Read `src/ops/get_recommendations.rs:659-691` and note the pairing appears twice in that one function: lines 662-666 for the request's own map and lines 684-687 for the promotion's.
3. Read `src/ops/get_personalized_ranking.rs:245-256` and `src/ops/get_action_recommendations.rs:218-224`: the same two calls, in the same order, written out again.
4. Count: one rule, four copies, none of which is reachable from the others — a change to which clause comes first has to be made four times.
5. Confirm the refactor is behaviour-preserving by running `tests/all/map_value_length_bounds.rs` and `tests/all/map_entry_constraint_refusals.rs`, which assert the exact clause text, the exact member paths (including `promotions.1.member.filterValues`) and the envelope ordering for every one of the four maps.
