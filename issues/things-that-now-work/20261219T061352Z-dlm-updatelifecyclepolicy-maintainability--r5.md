Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: 4be05b7b2aa46f05362032b781097438918bade5

# The "does this request's PolicyDetails replace the either-place configuration wholesale?" question is derived twice in UpdateLifecyclePolicy, and the two copies already disagree for a MultiAvailabilityZone policy

_Filed: 2026-12-19T06:13:52Z_
_Operation: UpdateLifecyclePolicy | Class: maintainability_

> _Note: this issue was identified against the code base at commit `4be05b7b2aa46f05362032b781097438918bade5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateLifecyclePolicy::handle` answers one and the same question twice, with two different expressions.

The cadence check (the `Cadence` struct's `stored_*` members) needs to know whether the stored `[Default policies only]` configuration survives this request, so that an update stating only one of the two intervals can be ordered against the other. It derives that as `input.policy_details.as_ref().is_none()` — "this request states no replacement structure".

Ninety lines later the write block asks the SAME question — does the replacement structure replace that configuration wholesale, or does it only speak for the members it states? — and answers it through the crate's own one-place helper, `PolicyKind::configuration_structure_holds_either_place_members()`, whose doc says the structure replaces the configuration wholesale only for a DEFAULT policy and that "For every other kind it is not, so a replacement structure speaks for the members it STATES and for no other, and every member it omits keeps the value the create or an earlier update stored." The handler's own comment right above that call states the rule is asked once: "The question is asked once, of the kind ([`crate::state::PolicyKind::configuration_structure_holds_either_place_members`])."

The two derivations disagree: for a MultiAvailabilityZone policy (and a classless custom policy) `configuration_structure_holds_either_place_members()` is `false`, so the stored either-place members are KEPT — yet `keeps_stored_configuration` is `false` for the same request, so the cadence check treats the stored values as discarded and compares against the members' documented defaults instead.

There is no observable divergence TODAY only because `CreateInterval` and `RetainInterval` are not in `DefaultPolicyOnlyParameters::MULTI_AVAILABILITY_ZONE_ADMITTED`, so a non-default policy can never hold either value and both branches read `None`. That is a coincidence of the admission table, not of this rule: the moment the admission table admits an interval for another kind of policy (as it already does for `CopyTags`, `Exclusions` and `ResourceType`), the two copies silently judge different configurations — the cadence ordering would be checked against defaults while the write keeps the stored values.

Folding the cadence derivation onto the same helper the write block already calls leaves every response and every existing test byte-for-byte unchanged, because the two expressions compute the same value for every policy kind that can hold an interval today (a default policy, for which the helper returns `true`).

## Evidence

Copy 1 — the cadence derivation, `services/service-com-amazonaws-dlm-dlm-20180112/src/ops/update_lifecycle_policy.rs:476-494`:
```
        // against — unless THIS request states the configuration structure, which
        // replaces that configuration wholesale and so leaves nothing of it to
        // compare against, in which case the omitted member's documented default
        // is what the policy would run on and what the ordering is judged against.
        ...
        let replaced_details = input.policy_details.as_ref();
        let keeps_stored_configuration = replaced_details.is_none();
        if let Some(refusal) = (crate::state::Cadence {
            ...
            stored_create_interval: keeps_stored_configuration
                .then_some(policy.create_interval)
                .flatten(),
            stored_retain_interval: keeps_stored_configuration
                .then_some(policy.retain_interval)
                .flatten(),
```

Copy 2 — the same question, answered through the helper, `src/ops/update_lifecycle_policy.rs:569-582` (with the handler's own comment at :543-551):
```
            // kind: it states the members of the set its class takes in the
            // request BODY, the one place a create of one has, and a replacement
            // structure for it is complete stating none of them, so a wholesale
            // reset would delete settings the request never named. ...
            // nothing either way. The question is asked once, of the kind
            // ([`crate::state::PolicyKind::
            // configuration_structure_holds_either_place_members`]).
            ...
            let kind = policy.replacement_configuration_kind(stated_resource_type.as_deref());
            let replaces_the_configuration =
                kind.configuration_structure_holds_either_place_members();
            ...
            if replaces_the_configuration {
                policy.replace_either_place_configuration(configuration);
            } else {
                policy.apply_stated_either_place_configuration(configuration);
            }
```

The helper the comment points at, `src/state.rs:675-691`:
```
    /// For every other kind it is not, so a replacement structure speaks for the
    /// members it STATES and for no other, and every member it omits keeps the
    /// value the create or an earlier update stored. A MultiAvailabilityZone
    /// policy states the members of that set its class takes ... at
    /// the REQUEST-BODY level ...
    pub fn configuration_structure_holds_either_place_members(&self) -> bool {
        matches!(self, PolicyKind::Default { .. })
    }
```
So for `PolicyKind::Custom { multi_availability_zone: true }` the helper answers `false` (the stored members are kept) while `keeps_stored_configuration` answers `false` as well (the stored members are treated as gone) — the two readings of one rule are opposites for that kind.

Why nothing diverges today, `src/state.rs:2127-2135`:
```
    pub const MULTI_AVAILABILITY_ZONE_ADMITTED: Self = Self {
        resource_type: true,
        create_interval: false,
        retain_interval: false,
        copy_tags: true,
        cross_region_copy_targets: false,
        extend_deletion: false,
        exclusions: true,
    };
```

Test coverage that must stay unchanged: `tests/all/effective_cadence_ordering.rs::an_update_judges_the_ordering_against_the_omitted_member_default` and `::a_cadence_a_read_reports_is_one_a_create_stating_it_in_full_accepts` (whose header states the tables cover "the update whose `PolicyDetails` replaces the stored configuration wholesale, so the member it omits goes back to its default" — i.e. default policies, for which the helper already returns `true`), plus `tests/all/interval_validation.rs`, `tests/all/update_replacement_structure_and_body_level_parameters.rs`, `tests/all/either_place_configuration_one_mapping.rs` and `tests/all/policy_class_states_its_parameters_in_the_request_body.rs`.

Distinct from the already-fixed `20261124T072917Z-dlm-updatelifecyclepolicy-maintainability--r2` (which folded the duplicated `PolicyKind`/default-resource-type derivation) and from `20261207T235425Z-dlm-updatelifecyclepolicy-maintainability--r3` (the member→record-field mapping): this one is the wholesale-versus-partial predicate itself.

## Steps to Reproduce

1. Open services/service-com-amazonaws-dlm-dlm-20180112/src/ops/update_lifecycle_policy.rs
2. Read lines 476-494: the handler decides whether the stored CreateInterval/RetainInterval still apply with `let keeps_stored_configuration = replaced_details.is_none();`
3. Read lines 543-582: the same handler decides whether the replacement structure replaces that same configuration with `kind.configuration_structure_holds_either_place_members()`, under a comment asserting "The question is asked once, of the kind"
4. Read src/state.rs:689-691: the helper returns `matches!(self, PolicyKind::Default { .. })`, so for a MultiAvailabilityZone policy it answers `false` (the stored either-place members are kept) while `keeps_stored_configuration` answers `false` (they are treated as discarded) — two opposite readings of one rule
5. Read src/state.rs:2127-2135: `create_interval`/`retain_interval` are not admitted for that class, which is the only reason the divergence is currently unobservable
