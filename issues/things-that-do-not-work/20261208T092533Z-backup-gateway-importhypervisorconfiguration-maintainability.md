Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 9623a3e2fadbf6eb248c40e6e28bf722c4a87b9a

# The `@sensitive` redaction rule is decided twice in service.rs: once off the framework's model-derived flag, once off a hand-written member-name list

_Filed: 2026-12-08T09:25:33Z_
_Operation: ImportHypervisorConfiguration | Class: maintainability_

> _Note: this issue was identified against the code base at commit `9623a3e2fadbf6eb248c40e6e28bf722c4a87b9a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service.rs` owns how this service words a constraint violation, and it decides "is this member @sensitive, so its value must not be echoed?" TWICE in the same `match`:

1. off `violation.sensitive` — the flag the framework's validating walk sets from the model's `@sensitive` trait, which the comment directly above that arm says is the authoritative signal; and
2. off `names_a_sensitive_member(&violation.path)`, which compares the last path segment against `SENSITIVE_MEMBERS`, a list of member spellings written out by hand in this crate (`["password", "username"]`).

Both arms produce the identical subject string `"Value"`, so the two copies are one rule stated twice. The hand-written list is the copy that can drift: it is a transcription of `smithy_query(query="shape",shape="Password,Username")` kept in sync by hand, so a member the model marks `@sensitive` later (or a member path segment the framework spells differently) is silently not covered by it, while the flag arm above it needs no edit at all. The crate's own comment on the flag arm already asserts that a sensitive member's value is dropped and the trait reported there, which is exactly what makes the second arm a restatement rather than a second rule.

The defect is the duplication, not any response: fold the decision into the one model-derived signal the comment names, keeping every rendered message — and every existing test — exactly as it is.

## Evidence

Copy 1 — the model-derived flag, with the comment stating it is where the trait is reported:

services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/service.rs:142-146
```
        // A `@sensitive` member names itself and nothing of what it held. Its value is
        // DROPPED from the violation by the framework's own walk, which reports the trait
        // there, so the two valueless cases are told apart by that flag rather than by the
        // missing value.
        _ if violation.sensitive => "Value".to_string(),
```

Copy 2 — the same decision taken again, from this crate's hand-written list, yielding the same string:

services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/service.rs:148-150
```
        // A `@sensitive` member this service recognises names itself and nothing of what
        // it held, for a value that reached here with the member still named.
        (_, Some(_)) if names_a_sensitive_member(&violation.path) => "Value".to_string(),
```

The hand-maintained census the second copy reads, a transcription of the model that must be re-edited by hand:

services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/service.rs:75-92
```
/// The members this service marks `@sensitive`, as a validation path spells them.
///
/// `smithy_query(query="shape",shape="Password,Username")`: the `Password` and
/// `Username` string shapes both carry `sensitive: true`, and they are the only
/// sensitive shapes in this model. They are reached as the `Password` / `Username`
/// members of `ImportHypervisorConfigurationInput`,
/// `TestHypervisorConfigurationInput` and `UpdateHypervisorInput`; a path segment is
/// lowerCamel, so a violation on one of them is reported at `password` / `username`.
const SENSITIVE_MEMBERS: &[&str] = &["password", "username"];

/// Whether `path` ends in a member this service marks `@sensitive`.
///
/// The LAST segment decides: the member a violation is reported on is the one whose
/// value would be echoed, wherever in a nested path it sits.
fn names_a_sensitive_member(path: &str) -> bool {
    let member = path.split('.').next_back().unwrap_or(path);
    SENSITIVE_MEMBERS.contains(&member)
}
```

Test coverage that pins the rendered messages the fold must not change:
- tests/all/negative_paths.rs:65 `a_constraint_violation_on_a_sensitive_member_never_echoes_the_value` (rows at lines 82, 91, 111, 120 cover `Password` on ImportHypervisorConfiguration, TestHypervisorConfiguration and UpdateHypervisor; assertions at lines 184-198 require a `@sensitive` member to be "reported by name alone" and a non-sensitive one to still report its value).
- tests/all/pattern_requirement_is_the_modelled_expression.rs:27 ("Six operations and both `@sensitive` members are covered"), line 137 ("The rejected value as the clause reproduces it, or `None` for a `@sensitive` member"), row at line 204.
- tests/all/hypervisor_configuration_test.rs:612 ("A `@sensitive` member names itself and nothing of what it held.") with the 101-character `Password` row at line 587-591.

## Steps to Reproduce

1. Open services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/service.rs and read `constraint_clause`'s `subject` match (lines 138-152).
2. Observe the arm at line 146 decides redaction from `violation.sensitive`, the flag the comment at lines 142-145 says the framework sets from the model's `@sensitive` trait.
3. Observe the arm at line 150 decides the SAME thing again from `names_a_sensitive_member(&violation.path)`, backed by the hand-written `SENSITIVE_MEMBERS` list at line 83, and yields the identical `"Value"` subject.
4. Note that the list is a hand transcription of `smithy_query(query="shape",shape="Password,Username")` (its own doc, lines 77-82), so a future `@sensitive` member in the model requires editing this crate for the second copy while the first needs no change — the two statements of one rule can drift.
5. Confirm the behaviour under test is already pinned by tests/all/negative_paths.rs:65, tests/all/pattern_requirement_is_the_modelled_expression.rs and tests/all/hypervisor_configuration_test.rs:612, so folding the two copies into the one model-derived signal must leave every response and every test unchanged.
