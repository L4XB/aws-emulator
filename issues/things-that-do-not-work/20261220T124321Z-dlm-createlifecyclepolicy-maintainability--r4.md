Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: 804fc3610c307c7d6cf9e1e3f606c103eaa222c2

# The two-dimension admission composition (target judged before policy type) is written out in both write handlers instead of once in state.rs

_Filed: 2026-12-20T12:43:21Z_
_Operation: CreateLifecyclePolicy | Class: maintainability_

> _Note: this issue was identified against the code base at commit `804fc3610c307c7d6cf9e1e3f606c103eaa222c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate centralises every cross-member rule in `state.rs` and composes multi-part rules there: `DefaultPolicyOnlyRequest::violation` composes its two halves, `MultiAvailabilityZoneOnlyRequest::violation` composes its two, `schedule_rule_violation` composes nine nested-rule checks in one `or_else` chain, and a previous maintainability issue (20261028T121429Z-dlm-createlifecyclepolicy-maintainability) was fixed precisely by folding a duplicated `[Default policies only]` refusal composition out of the two handlers and into `state.rs`.

The `WrittenConfiguration` admission family is the remaining exception. Its two dimensions are declared in `state.rs` (`target_resource_type_violation` in `state/target_resource_type.rs`, `policy_type_violation` in `state/policy_type.rs`) and the ORDER they are asked in is documented there too, but no `state.rs` function composes them. Instead each write handler writes the composition out: build the `WrittenConfiguration`, then `target_resource_type_violation().or_else(|| policy_type_violation())`, then lift the refusal. The two copies are byte-for-byte identical apart from the error enum variant.

Because the ORDER lives in the handlers rather than beside the tables it sequences, the copies can drift: swapping which dimension is asked first, adding a third dimension, or changing when a refusal short-circuits has to be done twice, and a change made in one place silently makes the create and the update refuse DIFFERENT dimensions for the same request — which is exactly the divergence the crate's own `state.rs` docs say this family must not have (`target_resource_type.rs:83-85` and `policy_type.rs:30-33` both state the order as a property of the rules, not of a handler).

The fix is one `state.rs` method — `WrittenConfiguration::violation()` returning the composed `Option<InvalidRequestException>` — called from both handlers. The `WrittenConfiguration` struct literal itself stays per-handler (a create reads the facts off the request, an update off the stored policy), which is correct. No response, message, `Code`, `RequiredParameters` or `MutuallyExclusiveParameters` payload changes, and no existing test changes: the refusals are built by the same `parameters_invalid_for` builder in the same order either way.

## Evidence

The crate states the order as a property of the RULES, in `state.rs`, not of any handler —
`services/service-com-amazonaws-dlm-dlm-20180112/src/state/target_resource_type.rs:83-85`:
```
//! The type a policy manages is judged by
//! [`WrittenConfiguration::policy_type_violation`] (in [`super::policy_type`])
//! after this rule runs, and the members a policy of one KIND may not state at
```
and `src/state/policy_type.rs:30-33`:
```
//! [`DefaultPolicyOnlyRequest::violation`](super::DefaultPolicyOnlyRequest::violation)
//! before this rule runs. The type a policy MANAGES is a different fact from
//! what it TARGETS, so a member restricted on both counts is judged on both: a
```
and `src/state/configuration_members.rs:10-15`, which names the two dimensions as the two halves of one family:
```
//! policy that decides it, and each fact is one DIMENSION judged as a table of
//! [`RestrictedMember`]: the resource type the policy targets
//! ([`WrittenConfiguration::target_resource_type_violation`], in
//! [`super::target_resource_type`]) and the type it manages
//! ([`WrittenConfiguration::policy_type_violation`], in
//! [`super::policy_type`]).
```

Copy 1 of the composition — `src/ops/create_lifecycle_policy.rs:537-544`:
```
        if let Some(refusal) = configuration
            .target_resource_type_violation()
            .or_else(|| configuration.policy_type_violation())
        {
            return Err(
                CreateLifecyclePolicyErrorModeled::InvalidRequestException(refusal).into(),
            );
        }
```
with the order restated in prose just above it, `src/ops/create_lifecycle_policy.rs:521-524`:
```
        // resource type, one policy type — are refused for a policy that is the
        // other. ... The target is
        // judged first, since it is the narrower fact of the two, and both are refused before anything is
```

Copy 2, the same lines again — `src/ops/update_lifecycle_policy.rs:412-419`:
```
        if let Some(refusal) = configuration
            .target_resource_type_violation()
            .or_else(|| configuration.policy_type_violation())
        {
            return Err(
                UpdateLifecyclePolicyErrorModeled::InvalidRequestException(refusal).into(),
            );
        }
```
with the order restated again, `src/ops/update_lifecycle_policy.rs:391-392`:
```
        // `Exclusions` included. The target is
        // judged first, as at create. Judged before the first write, so a
```

No composed helper exists: `src/state/configuration_members.rs` declares `judged_details`, `held_resource_type`, `refused` and `judged` on `WrittenConfiguration` but no `violation()`; `target_resource_type_violation` (`src/state/target_resource_type.rs:206`) and `policy_type_violation` (`src/state/policy_type.rs:270`) are each defined alone, in separate `impl WrittenConfiguration` blocks.

Test coverage that must stay unchanged (both copies are pinned, on both operations): `tests/all/policy_type_configuration_members.rs:547` `a_create_refuses_a_member_the_policy_type_does_not_admit`, `:598` `an_update_refuses_a_member_the_policy_type_does_not_admit`, `:654` `the_refusal_names_every_member_the_policy_type_does_not_admit`; `tests/all/update_judges_the_stored_target.rs:414` `a_create_and_an_update_refuse_the_same_combination_alike`, `:460` `an_update_refuses_every_exclusion_the_stored_target_does_not_admit`, `:510` `a_policy_of_the_class_admits_every_member_its_held_target_takes`; plus `tests/all/member_admission_refusal_names.rs` and `tests/all/admission_refusal_parameter_names.rs`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-dlm-dlm-20180112/src/state/configuration_members.rs:10-15 and src/state/target_resource_type.rs:83-85 — the two admission dimensions and the order they are asked in are declared as a property of the rules in state.rs
2. Grep the crate for `violation()` on WrittenConfiguration: src/state/configuration_members.rs declares no composed method; only target_resource_type_violation (src/state/target_resource_type.rs:206) and policy_type_violation (src/state/policy_type.rs:270) exist, each alone
3. Read src/ops/create_lifecycle_policy.rs:537-544 and src/ops/update_lifecycle_policy.rs:412-419 — the composition `target_resource_type_violation().or_else(|| policy_type_violation())` and the refusal lift are written out twice, identical apart from the error enum variant, with the order restated in prose in each handler (create_lifecycle_policy.rs:521-524, update_lifecycle_policy.rs:391-392)
4. Observe that every other multi-part cross-member rule of this service is composed inside state.rs (DefaultPolicyOnlyRequest::violation at state.rs:2372, MultiAvailabilityZoneOnlyRequest::violation at src/state/policy_class_configuration.rs:99, schedule_rule_violation at state.rs:3421), so this family's order is the only one whose copies can drift between the create and the update
5. Confirm a fold into one `WrittenConfiguration::violation()` is behaviour-preserving by running cargo test -p service-com-amazonaws-dlm-dlm-20180112 (policy_type_configuration_members.rs and update_judges_the_stored_target.rs pin both copies, on both operations)
