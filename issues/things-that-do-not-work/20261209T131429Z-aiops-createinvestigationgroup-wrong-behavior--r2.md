Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# A `name` the service's own reported character class admits is refused 400, with a message asserting the value satisfies the requirement

_Filed: 2026-12-09T13:14:29Z_
_Operation: CreateInvestigationGroup | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate declares that the character class the service APPLIES to `CreateInvestigationGroup$name` is `[\-_A-Za-z0-9\[\]\(\)\{\}\.:!?@; ]+` — the modelled class plus `!`, `?`, `@` and `;`, unanchored — and it reports exactly that expression in the `ValidationException` message a bad name is refused with (`state::APPLIED_PATTERNS` -> `state::applied_pattern` -> `state::requirement_text`, reached for every boundary refusal through `service.rs`'s `override_refusal`).

Enforcement, however, is still the model's narrower anchored class, and the crate's own comment admits the two disagree: "the emulator still refuses a name this expression admits and the model's does not".

The result is a single self-contradictory response. `POST /investigationGroups` with `name = "My Group!"` (every other member valid) is refused HTTP 400 `ValidationException` whose message states that the member had to satisfy `[\-_A-Za-z0-9\[\]\(\)\{\}\.:!?@; ]+` — an expression the submitted name DOES satisfy — and no group is minted. A client is told a requirement its value meets while being refused for not meeting it, and a client (or test) that parses the quoted expression out of the message derives a rule this emulator does not honour.

The reporting half and the enforcing half of one rule have to agree: either the class the refusal reports is the class the service applies (and a name carrying `!`, `?`, `@` or `;` is created), or the message must not report a class wider than what is checked. Today the crate ships both halves in contradiction, and nothing in the crate's tests covers the gap between them: every refused-name row in `tests/all/error_message_rules.rs` carries characters outside BOTH classes (`#`, `*`, `/`), so no test exercises a name that is valid under the reported class.

## Evidence

The admission, in this crate's own state module — `services/service-com-amazonaws-aiops-aiops/src/state.rs:528-533`:
```
/// REPORTED, not ENFORCED: the constraint walk at the request boundary applies the
/// member's own modelled trait, read off the operation's generated input schema, which
/// no service crate can widen — so for `name` the expression reported here is the
/// WIDER of the two and the emulator still refuses a name this expression admits and
/// the model's does not. The reported form is what a caller is told the service
/// enforces; do not read it as what was checked.
```

The class it reports — `src/state.rs:538-541`:
```
const APPLIED_PATTERNS: &[(&str, &str)] = &[(
    r"^[\-_A-Za-z0-9\[\]\(\)\{\}\.: ]+$",
    r"[\-_A-Za-z0-9\[\]\(\)\{\}\.:!?@; ]+",
)];
```
and the sentence that is built from it — `src/state.rs:584-590`:
```
pub fn requirement_text(kind: ViolationKind) -> String {
    let requirement = ::service_common::validation_message::requirement(kind);
    match requirement.strip_prefix(PATTERN_REQUIREMENT) {
        Some(pattern) => format!("{PATTERN_REQUIREMENT}{}", applied_pattern(pattern)),
        None => requirement,
    }
}
```
which every boundary refusal of this service is worded through — `src/service.rs:120-124`:
```
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: VALIDATION_EXCEPTION.to_string(),
                message: crate::state::validation_exception_message(violations)?,
            }),
```

What is actually enforced is the model's narrower class, which the walk reads off the generated input schema — `smithy_query(query="operation",operation="CreateInvestigationGroup")` / `OPERATIONS.md:53`:
```
- **Input:** `name` (string, len 1..512, pattern ^[\-_A-Za-z0-9\[\]\(\)\{\}\.: ]+$, required)
```

Expected vs actual for `name = "My Group!"`: expected either a 201 (the reported class admits the name) or a refusal stating a requirement the name violates; actual is 400 `ValidationException` with `... Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\-_A-Za-z0-9\[\]\(\)\{\}\.:!?@; ]+`, a pattern `My Group!` satisfies.

Test coverage of the gap: none. The only refused-name rows are `tests/all/error_message_rules.rs:313-328`:
```
            Some(json!({ "name": "invalid!name#with*bad*chars", "roleArn": ROLE_ARN })),
...
            Some(json!({ "name": "bad/name", "roleArn": ROLE_ARN })),
```
both of which carry `#`, `*` or `/` — characters outside the reported class too — so they are refused consistently and leave the contradiction untested. `tests/all/pattern_anchor_drop_is_shared.rs:282-285` and `tests/all/shared_constraint_wording.rs:371-373` assert only the mapping produced by `state::applied_pattern`, never that a name valid under the applied class is refused.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-aiops-aiops/src/state.rs:518-541`: the service reports the name class `[\-_A-Za-z0-9\[\]\(\)\{\}\.:!?@; ]+`, and `src/state.rs:528-533` admits that class is "REPORTED, not ENFORCED" while "the emulator still refuses a name this expression admits"
2. Boot the emulator and call `POST /investigationGroups` with body `{"name": "My Group!", "roleArn": "<an assumable role ARN of this account>"}`
3. Observe HTTP 400 `ValidationException` with message `1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\-_A-Za-z0-9\[\]\(\)\{\}\.:!?@; ]+`, and no investigation group created (a following `GET /investigationGroups` reports none)
4. Check the submitted name against the pattern the message quotes: `My Group!` satisfies it, so the refusal states a requirement the refused value meets — the reporting half (`state::APPLIED_PATTERNS`) and the enforcing half (the modelled `@pattern` on the generated input schema) disagree
5. Repeat with `?`, `@` and `;` in the name for the same contradiction; note no test in `tests/all/` submits a name that is valid under the reported class (`tests/all/error_message_rules.rs:313-328` uses `#`, `*`, `/`), so the gap is uncovered
