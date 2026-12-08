Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: bcd7cc4c8233afdce7fed113aa041a1009fc1e8b

# The either-place configuration member→record-field mapping is implemented a second time, inline in UpdateLifecyclePolicy's body-member write block

_Filed: 2026-12-07T23:54:25Z_
_Operation: UpdateLifecyclePolicy | Class: maintainability_

> _Note: this issue was identified against the code base at commit `bcd7cc4c8233afdce7fed113aa041a1009fc1e8b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`EitherPlaceConfiguration` is documented as the ONE form in which a record keeps the configuration a request may state in either of its two places, and `LifecyclePolicyRecord::replace_either_place_configuration` is documented as "The ONE place that states which member of such a configuration lands on which field of a record, and how the destination list is normalised, so both write paths apply it the same way and a member the model adds to or removes from the set is wired for both at once".

`CreateLifecyclePolicy` honours that: it reads the body half into an `EitherPlaceConfiguration`, merges the structure half with `.or(...)`, and applies the result through that one method. `UpdateLifecyclePolicy` honours it only for the STRUCTURE half (`taken_from_policy_details` + `replace_either_place_configuration`); for the BODY half it re-implements the same member→field mapping inline, member by member, in `update_lifecycle_policy.rs:511-542` — `input.create_interval` → `policy.create_interval`, `input.retain_interval` → `policy.retain_interval`, `input.copy_tags`, `input.extend_deletion`, `input.cross_region_copy_targets`, `input.exclusions`, `input.cross_region_copy_configuration`, i.e. exactly the seven assignments the method performs.

So the mapping exists in two copies that can drift. Every one of these members is declared on BOTH request shapes and on `PolicyDetails`, and the set has grown before (`CrossRegionCopyConfiguration` is the newest member of it). A member added to `EitherPlaceConfiguration` is wired for the create and for the update's structure path automatically, but the update's body path would silently ignore it: a request stating that member in the request body would be validated and refused consistently (the predicate list is already single-place, via the `default_policy_only_body!` macro) and then never written to the record at all.

The collapse is mechanical — build an `EitherPlaceConfiguration` from the request body and apply only its stated members onto the record (the same "present member overwrites, absent member keeps" semantics the block has today, with the existing `wrote_a_member` stamp decision unchanged) — and leaves every response byte-identical and every existing assertion unchanged.

## Evidence

Copy 1 — the single-place method, `services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1023-1034`:
```
    pub fn replace_either_place_configuration(
        &mut self,
        configuration: EitherPlaceConfiguration,
    ) {
        self.create_interval = configuration.create_interval;
        self.retain_interval = configuration.retain_interval;
        self.copy_tags = configuration.copy_tags;
        self.extend_deletion = configuration.extend_deletion;
        self.cross_region_copy_targets = configuration.cross_region_copy_targets.unwrap_or_default();
        self.cross_region_copy_configuration = configuration.cross_region_copy_configuration;
        self.exclusions = configuration.exclusions;
    }
```
with the single-place intent it states, `src/state.rs:1001-1006`:
```
    /// The ONE place that states which member of such a configuration lands on
    /// which field of a record, and how the destination list is normalised, so
    /// both write paths apply it the same way and a member the model adds to or
    /// removes from the set is wired for both at once
```

Copy 2 — the same mapping written out again for the request body, `services/service-com-amazonaws-dlm-dlm-20180112/src/ops/update_lifecycle_policy.rs:511-542`:
```
        if let Some(create_interval) = input.create_interval {
            policy.create_interval = Some(create_interval);
            wrote_a_member = true;
        }
        if let Some(retain_interval) = input.retain_interval {
            policy.retain_interval = Some(retain_interval);
            wrote_a_member = true;
        }
        if let Some(copy_tags) = input.copy_tags {
            policy.copy_tags = Some(copy_tags);
            wrote_a_member = true;
        }
        if let Some(extend_deletion) = input.extend_deletion {
            policy.extend_deletion = Some(extend_deletion);
            wrote_a_member = true;
        }
        if let Some(cross_region_copy_targets) = input.cross_region_copy_targets {
            policy.cross_region_copy_targets = cross_region_copy_targets;
            wrote_a_member = true;
        }
        if let Some(exclusions) = input.exclusions {
            policy.exclusions = Some(exclusions);
            wrote_a_member = true;
        }
        ...
        if let Some(cross_region_copy_configuration) = input.cross_region_copy_configuration {
            policy.cross_region_copy_configuration = Some(cross_region_copy_configuration);
            wrote_a_member = true;
        }
```

The path that does use the method, in the SAME handler — `src/ops/update_lifecycle_policy.rs:505-508`:
```
            let configuration =
                crate::state::EitherPlaceConfiguration::taken_from_policy_details(&mut details);
            policy.replace_either_place_configuration(configuration);
```
and the create, which maps its body half through the structure instead of by hand — `src/ops/create_lifecycle_policy.rs:582-595` (`EitherPlaceConfiguration { create_interval: input.create_interval, retain_interval: input.retain_interval, copy_tags: input.copy_tags, extend_deletion: input.extend_deletion, cross_region_copy_targets: input.cross_region_copy_targets, cross_region_copy_configuration: input.cross_region_copy_configuration, exclusions: input.exclusions }.or(...)`) applied at `src/ops/create_lifecycle_policy.rs:644` (`record.replace_either_place_configuration(configuration);`). The member list itself is `src/state.rs:781-795`, and the predicate half of the same member set is already single-place (`src/state.rs:1707-1730`, the `default_policy_only_body!` macro).

The crate's own test states the one-mapping rule and covers only the two callers of the method, not the update's body copy — `tests/all/either_place_configuration_one_mapping.rs:6-19`:
```
//! The rule under test: the configuration a request may state in either of the
//! two places that declare it lands on the stored policy through ONE mapping —
//! which member of that configuration lands on which field of the record, and
//! how the destination list is normalised ...
//! Both former callers of that mapping drive it here: a create states the
//! configuration (in the request body, and inside the structure for the
//! `[MultiAvailabilityZone policies only]` member), and an update states the
//! same configuration inside the structure it replaces the policy's
//! configuration with.
```

Test coverage that must stay unchanged after the collapse: `tests/all/either_place_configuration_one_mapping.rs`, `tests/all/default_policy_configuration_one_place_each.rs`, `tests/all/default_policy_configuration_precedence.rs`, `tests/all/default_policy_only_body_parameter_set.rs`, `tests/all/update_replacement_policy_kind.rs`, `tests/all/lifecycle_policy_crud.rs` (the update's body-member rows and the `DateModified` stamp rule driven by `wrote_a_member`).

## Steps to Reproduce

1. Read services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1023-1034 — the one method that maps an `EitherPlaceConfiguration` onto a record's fields, documented at :1001-1006 as "The ONE place that states which member of such a configuration lands on which field of a record"
2. Read services/service-com-amazonaws-dlm-dlm-20180112/src/ops/update_lifecycle_policy.rs:511-542 — the same seven member→field assignments written out again for the request-body half, beside the structure half at :505-508 which does call the method
3. Compare with services/service-com-amazonaws-dlm-dlm-20180112/src/ops/create_lifecycle_policy.rs:582-595 and :644 — the create keeps no second copy: it reads its body half into `EitherPlaceConfiguration` and applies it through the method
4. Add a member to `EitherPlaceConfiguration` (src/state.rs:781-795), as the model's set has grown before with `CrossRegionCopyConfiguration`, and wire it only into `replace_either_place_configuration`: the create and the update's structure path store it, while an update stating it in the request body writes nothing for it
5. Collapse the update's body block onto the shared mapping and run tests/all/either_place_configuration_one_mapping.rs, tests/all/default_policy_configuration_one_place_each.rs, tests/all/default_policy_configuration_precedence.rs, tests/all/default_policy_only_body_parameter_set.rs, tests/all/update_replacement_policy_kind.rs and tests/all/lifecycle_policy_crud.rs: all must pass unchanged
