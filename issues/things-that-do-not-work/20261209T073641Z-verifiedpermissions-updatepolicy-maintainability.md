Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: c85cfa45f5abed107ca26901d9b8dd4501e0d38e

# The scope-immutability rule (effect / principal / resource unchangeable) is implemented twice, once per Cedar-text updater

_Filed: 2026-12-09T07:36:41Z_
_Operation: UpdatePolicy | Class: maintainability_

> _Note: this issue was identified against the code base at commit `c85cfa45f5abed107ca26901d9b8dd4501e0d38e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states, and tests, the scope-immutability rule as ONE rule over the two operations that replace Cedar text — `UpdatePolicy` and `UpdatePolicyTemplate`. The implementation, however, is a private `fn immutable_changes` written out in full in each of the two handler files. Both copies are the same computation: compare the stored scope against the replacement's scope on exactly three elements (effect, principal, resource), in that order, and push one `crate::ops::InvalidInput` per element that differs, each naming the operation's statement member and carrying the sentence "You can't change the <element> ... of an existing <noun>."

The only things that differ between the copies are (a) the scope type (`cedar::StaticScope` vs `cedar::TemplateScope`), (b) the path constant (`paths::STATIC_STATEMENT` vs `paths::TEMPLATE_STATEMENT`), and (c) the noun in the sentence ("policy" vs "policy template"). WHICH elements are immutable, in WHICH order they are reported, and that each one is reported as its own `fieldList` entry rather than the first one short-circuiting, are decided independently in each copy, so the two can drift: a change to the element set or to the reporting shape has to be made twice, and a change made in one copy silently leaves the other behaving differently for the same rule.

This is the one duplication of this kind left in the crate — the sibling rules it resembles have all already been collapsed into a single decision each (`crate::ops::name_already_taken` for the unique-name conflict, `crate::ops::token_replay` for the `@idempotencyToken` replay, `crate::ops::page`/`PageCursor` for pagination, `crate::state::PolicyStore::schema_to_validate_against` for the STRICT-no-schema refusal, `crate::ops::add_token_identity_entities` for the token `entities` check), each with a doc comment saying so in the describe-once/lift-per-operation shape. The fix is the same shape: one decision that takes the three comparison outcomes plus the path and the noun, with each handler supplying its own scope type, leaving every response byte and every existing test unchanged.

## Evidence

Copy 1 — `services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/ops/update_policy.rs:479-503`:

    fn immutable_changes(
        stored: &crate::state::cedar::StaticScope,
        replacement: &crate::state::cedar::StaticScope,
    ) -> Vec<crate::ops::InvalidInput> {
        let mut changes = Vec::new();
        if stored.effect != replacement.effect {
            changes.push(crate::ops::InvalidInput::new(
                crate::ops::paths::STATIC_STATEMENT,
                "You can't change the effect of an existing policy.",
            ));
        }
        if stored.principal != replacement.principal {
            changes.push(crate::ops::InvalidInput::new(
                crate::ops::paths::STATIC_STATEMENT,
                "You can't change the principal referenced in the scope of an existing policy.",
            ));
        }
        if stored.resource != replacement.resource {
            changes.push(crate::ops::InvalidInput::new(
                crate::ops::paths::STATIC_STATEMENT,
                "You can't change the resource referenced in the scope of an existing policy.",
            ));
        }
        changes
    }

Copy 2 — `services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/ops/update_policy_template.rs:391-417`:

    fn immutable_changes(
        stored: &crate::state::cedar::TemplateScope,
        replacement: &crate::state::cedar::TemplateScope,
    ) -> Vec<crate::ops::InvalidInput> {
        let mut changes = Vec::new();
        if stored.effect != replacement.effect {
            changes.push(crate::ops::InvalidInput::new(
                crate::ops::paths::TEMPLATE_STATEMENT,
                "You can't change the effect of an existing policy template.",
            ));
        }
        if stored.principal != replacement.principal {
            changes.push(crate::ops::InvalidInput::new(
                crate::ops::paths::TEMPLATE_STATEMENT,
                "You can't change the principal referenced in the scope of an existing policy \
                 template.",
            ));
        }
        if stored.resource != replacement.resource {
            changes.push(crate::ops::InvalidInput::new(
                crate::ops::paths::TEMPLATE_STATEMENT,
                "You can't change the resource referenced in the scope of an existing policy \
                 template.",
            ));
        }
        changes
    }

The crate's own suite says this is ONE rule, not two — `services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/tests/all/scope_entity_type_immutability.rs:3-19`:

    //! End-to-end suite for ONE rule, over both operations that state it:
    //! `UpdatePolicy` ("You can't change these elements of a static policy: ... The
    //! principal referenced by a static policy. The resource referenced by a static
    //! policy.") and `UpdatePolicyTemplate` ("You can't change the following
    //! elements: ... The principal referenced by the policy template. The resource
    //! referenced by the policy template.").
    ...
    //! One table drives both operations: every row is written as TEMPLATE text, and
    //! the static-policy driver binds its `?principal` / `?resource` placeholders to
    //! concrete entities, so the same change is exercised on a static policy and on
    //! a policy template.

And the two copies' own doc comments restate the same reasoning independently, almost word for word — `src/ops/update_policy.rs:473-478`:

    /// A scope position is compared as the WHOLE reference Cedar reports for it
    /// ([`crate::state::cedar::ScopeReference`]): the entity type an `is T`
    /// constraint restricts the position to is part of the principal (or the
    /// resource) the policy references, so a replacement that keeps the form and
    /// changes the type changes that element and is refused like any other change to
    /// it.

`src/ops/update_policy_template.rs:385-390`:

    /// A scope position is compared as the WHOLE reference Cedar reports for it
    /// ([`crate::state::cedar::TemplateScopeReference`]): the entity type an `is T`
    /// constraint restricts the position to is part of the principal (or the
    /// resource) the template references, so a replacement that keeps the form and
    /// changes the type changes that element and is refused like any other change
    /// to it.

Contrast with the rules this crate already decides ONCE and lifts per operation — `src/ops/mod.rs:1061-1070`:

    /// The unique-name DECISION every writer of this crate that takes a `name`
    /// member reaches: ...
    /// It is decided HERE once, and each writer lifts the outcome into its own
    /// modelled error enum — the same describe-once/lift-per-operation split
    /// [`token_replay`] makes for the idempotency replay — so whether an empty
    /// `name` collides, whether a record is excluded from its own comparison, and
    /// what the conflict reports cannot drift from one writer to the next.

Test coverage that pins the behaviour and must stay unchanged by the fix:
* `tests/all/scope_entity_type_immutability.rs` — one 536-line table driven through BOTH `UpdatePolicy` and `UpdatePolicyTemplate`, asserting the refused element names read off each refusal's `fieldList`;
* `tests/all/policy_update.rs:380` — `an_update_that_changes_an_immutable_element_is_refused`;
* `tests/all/template_placeholder_immutability.rs` — the template-side rows (`//! own — "You can't change the following elements: The effect (permit or forbid) ...`).

## Steps to Reproduce

1. Open services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/ops/update_policy.rs and read `fn immutable_changes` at lines 479-503.
2. Open services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/ops/update_policy_template.rs and read `fn immutable_changes` at lines 391-417.
3. Compare the two: same three comparisons in the same order, same per-element `InvalidInput` push, same sentences apart from the noun; only the scope type and the path constant differ.
4. Read tests/all/scope_entity_type_immutability.rs:3-19, which drives ONE table through both operations because it is "ONE rule, over both operations that state it" — so the rule the suite treats as single is implemented twice.
5. Confirm the crate collapses every comparable rule into one decision lifted per operation (src/ops/mod.rs:1061-1070 for the unique-name conflict, src/ops/mod.rs:1136-1145 for the idempotency replay, src/state.rs:1330-1357 for the STRICT-no-schema refusal), so this is the remaining copy-pasted rule.
6. Note the drift surface: adding a fourth immutable element, changing the report order, or making the first difference short-circuit has to be edited in two places, and editing one leaves the other answering differently for the same rule.
