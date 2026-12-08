Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 418aabba4572beaac065f9ad1fbdb145957b40d2

# The AdditionalFeatures gating rule is written out once per handler instead of once for the service

_Filed: 2026-12-08T17:08:10Z_
_Operation: GetPlace | Class: maintainability_

> _Note: this issue was identified against the code base at commit `418aabba4572beaac065f9ad1fbdb145957b40d2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Six of the seven handlers implement the same rule — "an additional feature is reported only when the request asks for it" — by hand: each one re-derives the requested-feature list, re-declares an identical `wants` closure, and then repeats the same `wants(FEATURE_X).then(|| place.X_modeled()).flatten()` branch per gated member. There are six copies of the lookup and (counting the three gated members) sixteen copies of the gating branch, so the rule can drift per operation: a seventh handler, or a newly gated output member, is gated correctly only if whoever writes it repeats the idiom exactly, and a change to the idiom has to be made in six places.

This contradicts the single-homing the crate applies to its other cross-operation rules, which live in `crate::state` precisely so they cannot diverge — `apply_search_area` states it outright: "The area members are modeled the same way wherever they appear, so every operation that declares them applies them through here: the field path a refusal names, the containment test, and the reference point `Distance` is measured from are decided once for the whole service" (state.rs:3746-3749). The same is true of `check_language`, `check_political_view`, `check_max_results`, `check_bias_position` and `non_empty`, each called from every handler that needs it.

The fix is a single helper in `crate::state` (e.g. a `RequestedFeatures` wrapper over the `AdditionalFeatures` slice with one `wants`/`gate` method, or a `place.optional_features(features)` projection) that each handler calls. Every response byte and every existing test stays unchanged: the per-operation enums differ only in which values they declare, which the framework already validates (service/validation.rs:49-96), so a shared helper answers `false` for a feature an operation's enum cannot carry exactly as the per-handler copies do today.

## Evidence

Copy 1 — services/service-com-amazonaws-geoplaces-placesservice/src/ops/get_place.rs:276-277 and 316-325:
  `let features = input.additional_features.as_deref().unwrap_or_default();`
  `let wants = |feature: &str| features.iter().any(|asked| asked == feature);`
  …
  `            // An additional feature is reported only when the request asks for it.`
  `            contacts: wants(crate::state::FEATURE_CONTACT)`
  `                .then(|| place.contacts_modeled())`
  `                .flatten(),`
  `            access_points: wants(crate::state::FEATURE_ACCESS)`
  `                .then(|| place.access_points_modeled())`
  `                .flatten(),`
  `            time_zone: wants(crate::state::FEATURE_TIME_ZONE)`
  `                .then(|| place.time_zone_modeled())`
  `                .flatten(),`

Copy 2 — src/ops/search_text.rs:509-510 and 563-573: the identical two lines and the identical three gated branches (`contacts`, `access_points`, `time_zone`).

Copy 3 — src/ops/search_nearby.rs:331-332 and 376-386 (same three).
Copy 4 — src/ops/reverse_geocode.rs:256-257 and 295-302 (`access_points`, `time_zone`).
Copy 5 — src/ops/geocode.rs:339-340 and 423-430 (`access_points`, `time_zone`).
Copy 6 — src/ops/suggest.rs:311-312 and 391-398 (`access_points`, `time_zone`).

The single-homing principle the crate states for the equivalent cross-operation rule, src/state.rs:3746-3749:
  "/// The area members are modeled the same way wherever they appear, so every"
  "/// operation that declares them applies them through here: the field path a"
  "/// refusal names, the containment test, and the reference point `Distance` is"
  "/// measured from are decided once for the whole service."

Tests that cover the behaviour and must stay green unchanged: tests/all/result_item_composition.rs (per-operation item composition), tests/all/address_names_mode.rs:397-401 (the `additional-features` ReverseGeocode row sending `{"AdditionalFeatures": ["TimeZone", "Access"]}`), tests/all/places_catalog.rs harness.

## Steps to Reproduce

1. Open src/ops/get_place.rs and src/ops/search_text.rs side by side: lines 276-277 and 509-510 declare the same `features`/`wants` pair, and lines 316-325 / 563-573 repeat the same three `wants(FEATURE_*).then(...).flatten()` branches.
2. Repeat for reverse_geocode.rs, geocode.rs, search_nearby.rs and suggest.rs — six copies of the lookup, sixteen copies of the branch.
3. Compare with src/state.rs:3746-3749, where the crate states that a rule modelled the same way on several operations is applied through one function and 'decided once for the whole service', and with the single-homed check_language / check_political_view / check_max_results / apply_search_area helpers every handler calls.
