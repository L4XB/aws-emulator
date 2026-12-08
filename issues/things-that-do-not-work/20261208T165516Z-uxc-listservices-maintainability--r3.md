Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 8110be4ca9dee51774bf695ed603ff12027d0f05

# The @pattern anchor-stripping rule is implemented twice, in two test suites, instead of once in the crate's shared-expectation module

_Filed: 2026-12-08T16:55:16Z_
_Operation: ListServices | Class: maintainability_

> _Note: this issue was identified against the code base at commit `8110be4ca9dee51774bf695ed603ff12027d0f05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states its shared suite expectations in exactly one module by design (`tests/all/support.rs`), and the implementation side single-homes the "how a @pattern is advertised" rule by calling `service_common::validation::unanchored` (`src/service.rs:114`). But the TEST-side statement of that same rule — the computation that turns the modelled whole-value pattern into the expression a refusal must quote, plus the requirement-clause marker it is quoted after — is implemented TWICE, byte-for-byte, in two separate suites:

1. `fn advertised_pattern()` — strip the leading `^`, strip the trailing `$`, panic if the modelled pattern is not a whole-value pattern. Identical in `tests/all/pattern_refusal_rendering.rs:39-45` and `tests/all/shared_front_door_readings.rs:62-68`; the only textual difference is the name of the constant each reads (`MODEL_PATTERN` vs `NEXT_TOKEN_PATTERN`), and each suite declares its own copy of that constant too.
2. `const PATTERN_CLAUSE: &str = "Member must satisfy regular expression pattern: ";` — the marker both suites split the refusal message on to recover the quoted expression. Declared in `tests/all/pattern_refusal_rendering.rs:34` and again in `tests/all/shared_front_door_readings.rs:48`.

The two copies can drift: if the handler side's rendering of a `@pattern` changes (the `unanchored` reading at `src/service.rs:609`, whose own comment notes it drops the anchor pair "positionally" and leaves "an escaped `$` left alone" — a subtlety neither naive `strip_prefix`/`strip_suffix` copy expresses), one suite can be updated and the other left asserting the old rendering, so one of the two suites that exist to pin this rule would keep passing against a rule the service no longer applies.

This is a DIFFERENT duplicated pair than the already-fixed `assert_well_formed_token`/`pagination_token_message` duplication: that fix created the shared helpers in `tests/all/support.rs` for exactly this reason and left the pattern-rendering pair behind in two copies.

The fix is to state each of the two once, in the crate's existing shared module for suite expectations (`tests/all/support.rs`, beside `assert_well_formed_token` and `pagination_token_message`), and call it from both suites. No handler change, no response change, no assertion change: every row keeps the expectation it has today.

## Evidence

The crate states the rule this breaks, in its own shared-expectation module — services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/support.rs:3-9:

    //! What a suite EXPECTS, in one place: how a list setting reads back, how a page
    //! token a listing issues is shaped, and how a body this service refuses at its
    //! front door is answered.
    //!
    //! The harness that drives requests is `crate::wire`; this module holds only the
    //! expectation helpers the suites share, so none of them re-derives the rule it is
    //! asserting in its own words.

Copy 1 — services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/pattern_refusal_rendering.rs:25-45:

    /// The `NextToken` `@pattern` as the model writes it
    /// (`smithy_query(query="shape", shape="NextToken")`).
    const MODEL_PATTERN: &str = r"^[-A-Za-z0-9+/_]+=*$";
    ...
    /// The marker a requirement clause states a pattern after.
    const PATTERN_CLAUSE: &str = "Member must satisfy regular expression pattern: ";

    /// The expression a pattern refusal must quote: [`MODEL_PATTERN`] with the
    /// whole-value anchor pair dropped. Derived here rather than written out, so this
    /// states the RULE and not one expected string.
    fn advertised_pattern() -> String {
        MODEL_PATTERN
            .strip_prefix('^')
            .and_then(|body| body.strip_suffix('$'))
            .expect("the modelled pattern is a whole-value pattern")
            .to_string()
    }

Copy 2 — services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/shared_front_door_readings.rs:47-68 (the same constant and the same function body, only the constant renamed):

    /// The marker a requirement clause states a pattern after.
    const PATTERN_CLAUSE: &str = "Member must satisfy regular expression pattern: ";

    /// The `NextToken` `@pattern` as the MODEL writes it, anchors included
    /// (`smithy_query(query="shape", shape="NextToken")`).
    const NEXT_TOKEN_PATTERN: &str = r"^[-A-Za-z0-9+/_]+=*$";
    ...
    /// The expression a refusal must quote: [`NEXT_TOKEN_PATTERN`] with the whole-value
    /// anchor pair dropped. Derived here rather than written out, so the row states the
    /// rule and not one expected string.
    fn advertised_pattern() -> String {
        NEXT_TOKEN_PATTERN
            .strip_prefix('^')
            .and_then(|body| body.strip_suffix('$'))
            .expect("the modelled pattern is a whole-value pattern")
            .to_string()
    }

The implementation side single-homes the very same rule rather than copying it — services/service-com-amazonaws-uxc-awsaccountuxsetting/src/service.rs:112-114:

    // The one rendering of a `@pattern` as the expression a service advertises: the model's
    // whole-value anchor pair dropped positionally, an escaped `$` left alone.
    use service_common::validation::unanchored;

and applies it in one place — src/service.rs:607-609:

                ViolationKind::Pattern(pattern) => Violation {
                    path: violation.path.clone(),
                    kind: ViolationKind::Pattern(unanchored(pattern)),

The crate already shares expectations of exactly this kind rather than copying them: tests/all/support.rs:74 `pub fn pagination_token_message(operation: &str) -> String` and tests/all/support.rs:89 `pub fn assert_well_formed_token(case: &str, token: &str)`, both called from `account_customizations.rs:13` and `page_cursor_positions.rs:18`.

Test coverage the fix must leave unchanged: `tests/all/pattern_refusal_rendering.rs:106` `a_pattern_refusal_quotes_the_expression_without_the_models_anchors` (uses `advertised_pattern()` at :108 and `PATTERN_CLAUSE` at :109) and `tests/all/shared_front_door_readings.rs:225` `every_refusal_is_placed_by_the_models_binding_and_quotes_the_advertised_pattern` (uses `advertised_pattern()` at :226 and `PATTERN_CLAUSE` at :279, :291).

## Steps to Reproduce

1. Open services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/pattern_refusal_rendering.rs and read lines 25-45: `MODEL_PATTERN`, `PATTERN_CLAUSE` and `fn advertised_pattern()`.
2. Open services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/shared_front_door_readings.rs and read lines 47-68: the same `PATTERN_CLAUSE` constant and the same `advertised_pattern()` body, reading a renamed copy of the same pattern constant.
3. Read services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/support.rs:3-9, which states that the shared expectation helpers live in that one module "so none of them re-derives the rule it is asserting in its own words", and confirm neither `advertised_pattern` nor `PATTERN_CLAUSE` is there.
4. Confirm the crate's convention for a shared expectation of this kind: `grep -n 'pub fn assert_well_formed_token\|pub fn pagination_token_message' services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/support.rs` -> lines 74 and 89, both called from two suites.
5. Note the drift risk: change the anchor-stripping in one copy only (for example to honour the "an escaped `$` left alone" subtlety the implementation's own comment at src/service.rs:112-113 states); the other suite keeps asserting the old rendering and still passes.
