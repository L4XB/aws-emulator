Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Commit: 69387f7b1e94ef975f9765217af70a79fb49dd8e

# CreateEmailContact's hand-applied-pattern doc says the walk "cannot apply" the emailAddress expression, which the crate's own applier says the walk compiles and applies

_Filed: 2026-12-10T22:33:37Z_
_Operation: CreateEmailContact | Class: validation_

> _Note: this issue was identified against the code base at commit `69387f7b1e94ef975f9765217af70a79fb49dd8e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateEmailContact` registers three hand-applied `@pattern` judges (`name`, `emailAddress`, the keys of `tags`) and documents the CRITERION they share as "the framework's centralized walk cannot reproduce" / "Each applier states why the walk cannot apply its expression", repeating it in the handler body as "Every modelled `@pattern` in this input is one that walk's engine does not reproduce".

That criterion is contradicted by the applier the doc points at. `crate::state::satisfies_email_contact_address_pattern` — one of the three the sentence names — states the opposite in its own doc: the walk DOES compile and apply `^(.+)@(.+)$`; it is applied by hand only because the `regex` crate's `.` is LOOSER than the modelled ECMA-262 `.` (a CR / U+2028 / U+2029 passes the compiled expression). The crate's validation front says the same thing in general terms ("a service applies an expression ITSELF wherever the walk's reading of it is looser than the model's — not only where the walk cannot read that expression at all"), and the suite that owns these refusals describes the address case correctly too ("which that engine compiles but reads with a `.` excluding a line FEED alone").

So the one place a maintainer looks first — the operation's own doc for the function that decides WHICH patterns this operation judges by hand — states a rule (hand-applied == the walk cannot apply it) that three other places in the same crate contradict. Acting on it is a live hazard: under the handler's rule the address applier looks removable (if the walk "cannot apply" the expression, the walk-applied half that `ModelledValidation::hand_applied_violations` dedups against does not exist), and a future `@pattern` the walk applies only loosely would be read as out of scope for a hand applier — which is precisely the divergence that produced the already-fixed "persists an emailAddress carrying a CR / U+2028 / U+2029" defect. No response changes; this is a stated-rule inconsistency inside the crate.

## Evidence

Side A — the rule the operation's doc states, services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/ops/create_email_contact.rs:118-125:
```
/// Every violation of a modelled `@pattern` of this operation's input the framework's
/// centralized walk cannot reproduce, in the order the input shape declares the members
/// they belong to: `name` against `EmailContactName`'s character class, `emailAddress`
/// against `EmailContactAddress`' expression read with the ECMA-262 `.` the model means,
/// and the KEYS of `tags` against `TagKey`'s expression. Each applier states why the walk
/// cannot apply its expression (`crate::state::satisfies_email_contact_name_pattern`,
/// `crate::state::satisfies_email_contact_address_pattern`,
/// `crate::state::satisfies_tag_key_pattern`).
```
and restated in the handler body, src/ops/create_email_contact.rs:186-191:
```
        // `name`'s 1..64 length, `emailAddress`'s 6..254 length and the `tags` map's
        // 0..200 length and value length are modelled in a form the centralized walk
        // applies. Every modelled `@pattern` in this input is one that walk's engine does
        // not reproduce, so this operation states all three itself
        // ([`hand_applied_pattern_violations`]).
```

Side B — the applier that sentence names, saying the walk DOES apply it, src/state.rs:421-430:
```
/// Whether `address` satisfies the modelled `EmailContactAddress` `@pattern`
/// ([`EMAIL_CONTACT_ADDRESS_PATTERN`]).
///
/// The framework's centralized constraint walk compiles this expression and applies it,
/// but it compiles it with the `regex` crate, whose `.` excludes a line FEED alone —
/// where the modelled ECMA-262 expression's `.` excludes every one of the
/// [`PATTERN_DOT_EXCLUDED_CHARS`]. So a value carrying a carriage return, a line
/// separator or a paragraph separator satisfies the compiled expression while the
/// modelled one excludes it
```

Side B2 — the crate's validation front, stating the correct criterion for the whole service, src/service/validation.rs:289-291:
```
    /// Two appliers can notice one value, because a service applies an expression ITSELF
    /// wherever the walk's reading of it is looser than the model's — not only where the
    /// walk cannot read that expression at all.
```

Side B3 — the suite that owns these refusals, which words the address case correctly, tests/all/hand_applied_pattern_refusals.rs:30-37:
```
//! THREE modelled patterns reach this service by hand, for reasons that are the
//! framework's rather than the model's: `EmailContactName`'s `[\w-.~]+`, whose character
//! class the walk's regex engine refuses; `TagKey`'s `^(?!aws:).{1,128}$`, a map-key
//! constraint the walk does not visit and a look-ahead it cannot compile; and
//! `EmailContactAddress`'s `^(.+)@(.+)$`, which that engine compiles but reads with a `.`
//! excluding a line FEED alone, where the modelled ECMA-262 `.` excludes every line
//! terminator
```

Test coverage: tests/all/hand_applied_pattern_refusals.rs (the span `HAND_APPLIED_SITES` and `the_table_spans_every_pattern_this_service_applies_by_hand`) and tests/all/email_contact_address_pattern.rs exercise all three appliers; no test asserts the wording of the handler doc, so correcting it leaves every response and every assertion unchanged.

## Steps to Reproduce

1. Read services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/ops/create_email_contact.rs:118-125 and :186-191 — both state that every `@pattern` of this input is one the centralized walk cannot apply / cannot reproduce, and that each named applier states why the walk cannot apply its expression.
2. Open the second applier the sentence names, src/state.rs:421-430 — it states that the walk DOES compile and apply `^(.+)@(.+)$`, and that the hand applier exists only because the `regex` crate's `.` is looser than the modelled ECMA-262 `.`.
3. Compare with src/service/validation.rs:289-291 and tests/all/hand_applied_pattern_refusals.rs:30-37, which both state the criterion as "the walk cannot apply it OR the walk's reading is looser" — the third place the handler's absolute rule is contradicted.
4. Note the hazard the disagreement creates: under the handler's rule the address applier would look redundant and a future `@pattern` the walk applies only loosely would be read as needing no hand applier, which is the condition the already-fixed issue 20261029T004949Z (an `emailAddress` carrying CR / U+2028 / U+2029 persisted) arose from.
