Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: d6b79342021b0963a6f8431c5124b35c616838c3

# The tag-key admission composition (reserved prefix, then the rest of the TagKey shape) is open-coded once per tag-key-carrying operation

_Filed: 2026-12-25T11:02:50Z_
_Operation: TagResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `d6b79342021b0963a6f8431c5124b35c616838c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every operation whose input carries `TagKey`-constrained keys judges those keys by the SAME two-step composition, in the same order, and that composition is written out in each handler instead of once in `crate::state`:

1. the reserved `aws:` prefix clause, answered in its own class (`crate::state::reserved_tag_key` -> `crate::state::reserved_tag_key_refused()`), and
2. the rest of what the shape admits (its `@length` and the character class of its `@pattern`), answered in the operation's own `InvalidRequestException` (`crate::state::tag_keys_set_violation` / `tag_keys_removed_violation`).

The two leaf rules already live in `state.rs` once each, but the ORDER they are asked in and WHICH class each is answered in — the part a caller observes — is duplicated three times: `CreateLifecyclePolicy`, `TagResource` and `UntagResource`. The copies can drift: changing which of the two is asked first, or which error channel either is lifted into, in one handler silently changes that operation's answer while the other two keep the old one, and nothing in the crate holds them together. `CreateLifecyclePolicy` additionally repeats the key-iterator expression verbatim twice inside its own handler, once per step.

The crate has already folded exactly this shape of duplication into `state.rs` for the sibling tagging rule — see the FIXED issue `20261026T232129Z-dlm-listtagsforresource-maintainability.md`, "The 'resolve a policy by its ARN in this region, else ResourceNotFoundException' rule is hand-rolled in all three tag handlers", whose fix produced `ComAmazonawsDlmDlm20180112State::policy_by_arn` / `policy_mut_by_arn`. The same treatment applies here: one `state.rs` entry point that asks the two clauses in order and hands back either the prefix refusal as it stands or the modelled `InvalidRequestException` for the operation to lift, with the map/list element-naming difference kept where it already is (`tag_keys_set_violation` vs `tag_keys_removed_violation`). Every response and every existing test stays byte-identical.

## Evidence

Copy 1 — services/service-com-amazonaws-dlm-dlm-20180112/src/ops/create_lifecycle_policy.rs:601-630:
```
        // A caller may not SET a tag key under the reserved `aws:` prefix, here
        // or through `TagResource`, and the refusal is the same class, status and
        // prose on both paths (`crate::state::reserved_tag_key_refused`).
        if crate::state::reserved_tag_key(
            input
                .tags
                .iter()
                .flat_map(|tags| tags.keys().map(String::as_str)),
        )
        .is_some()
        {
            return Err(crate::state::reserved_tag_key_refused());
        }

        // And a key outside the rest of what that shape admits — its `@length`
        // and the character class of its `@pattern` — is refused here exactly as
        // `TagResource` refuses one, in this operation's own
        // `InvalidRequestException`: the same shape carries the keys, so the same
        // rule decides them, ...
        if let Some(refusal) = crate::state::tag_keys_set_violation(
            input
                .tags
                .iter()
                .flat_map(|tags| tags.keys().map(String::as_str)),
        ) {
            return Err(
                CreateLifecyclePolicyErrorModeled::InvalidRequestException(refusal).into(),
            );
        }
```
The comment itself states the rule is one rule written in two places: "is refused here exactly as `TagResource` refuses one" (create_lifecycle_policy.rs:616-617) and "the same shape carries the keys, so the same rule decides them" (create_lifecycle_policy.rs:618-619).

Copy 2 — services/service-com-amazonaws-dlm-dlm-20180112/src/ops/tag_resource.rs:150-167:
```
        if crate::state::reserved_tag_key(input.tags.keys().map(String::as_str)).is_some() {
            return Err(crate::state::reserved_tag_key_refused());
        }
        ...
        if let Some(refusal) =
            crate::state::tag_keys_set_violation(input.tags.keys().map(String::as_str))
        {
            return Err(TagResourceErrorModeled::InvalidRequestException(refusal).into());
        }
```

Copy 3 — services/service-com-amazonaws-dlm-dlm-20180112/src/ops/untag_resource.rs:148-164:
```
        if crate::state::reserved_tag_key(input.tag_keys.iter().map(String::as_str)).is_some() {
            return Err(crate::state::reserved_tag_key_refused());
        }
        ...
        if let Some(refusal) =
            crate::state::tag_keys_removed_violation(input.tag_keys.iter().map(String::as_str))
        {
            return Err(UntagResourceErrorModeled::InvalidRequestException(refusal).into());
        }
```
Its comment names the same one rule across the three surfaces: "it is the class, status and prose both tag-setting paths answer (`crate::state::reserved_tag_key_refused`)" (untag_resource.rs:146-147) and "is the same refusal here as on the paths that SET a tag, because it is the same shape" (untag_resource.rs:153-155).

The accepted precedent in this same crate, same tagging surface: FIXED issue `20261026T232129Z-dlm-listtagsforresource-maintainability.md` — "The 'resolve a policy by its ARN in this region, else ResourceNotFoundException' rule is hand-rolled in all three tag handlers" — whose resulting one-place helper is documented at services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1857-1871 ("Resolving an ARN is one rule, so it lives here once").

Test coverage that must stay unchanged: tests/all/tag_key_shape_constraint.rs, tests/all/reserved_tag_key_refusal_class.rs, tests/all/untag_resource_reserved_tag_key.rs, tests/all/member_admission_refusal_names.rs, tests/all/error_payload_codes.rs.

## Steps to Reproduce

1. Open services/service-com-amazonaws-dlm-dlm-20180112/src/ops/tag_resource.rs and read lines 146-167: the reserved-prefix clause is asked first and answered with `crate::state::reserved_tag_key_refused()`, then `tag_keys_set_violation` is asked and lifted into `TagResourceErrorModeled::InvalidRequestException`.
2. Open services/service-com-amazonaws-dlm-dlm-20180112/src/ops/create_lifecycle_policy.rs lines 601-630 and observe the identical two-step composition over the same `TagMap` keys, with the key iterator expression written out twice.
3. Open services/service-com-amazonaws-dlm-dlm-20180112/src/ops/untag_resource.rs lines 141-164 and observe the third copy, differing only in the second helper (`tag_keys_removed_violation`, for list-element naming).
4. Compare with services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1857-1892, where the sibling tagging rule (ARN resolution) is stated once for all three handlers after the fixed issue 20261026T232129Z-dlm-listtagsforresource-maintainability.md.
5. Confirm the drift risk: reversing the two clauses, or lifting the prefix clause into `InvalidRequestException`, in only one of the three handlers changes that operation's observable error type while the other two keep the current one, and no shared code prevents it.
