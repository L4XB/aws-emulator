Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: a4b06cec27d9413444dcedb79871bb1a54b0a9ca

# The "is this probe a value the modelled Value bounds admit" predicate is written five times in this crate, and the copies have drifted (bytes vs characters, pattern dropped, minimum dropped)

_Filed: 2027-01-01T17:29:57Z_
_Operation: GetFreeTierUsage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a4b06cec27d9413444dcedb79871bb1a54b0a9ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The filter values `GetFreeTierUsage` compares records against are `Values` elements, whose element shape `Value` the model bounds with `@length(min: 1, max: 20)` and `@pattern("^[ a-zA-Z0-9\\-\\:\\.\\_\\/\\,\\$\\(\\)]*$")`. Every suite that builds a probe for that member has to answer one question — "is this probe a value the service will accept, so that what the row observes is the DECODE and not a constraint refusal?" — and this crate states the answer once, as `crate::free_tier::admitted_value`, documented as "The one reading of that question".

The same question is then hand-written four more times in `tests/all/dimension_decode.rs` — the very file whose own comment names `crate::free_tier::MAX_VALUE_LENGTH` as "the test tree's one statement of them" and which imports `admitted_value` and does call it once, at :664. The hand-written copies have already drifted from the statement they duplicate:

* they count BYTES (`spelling.len()`, `value.len()`, `row.len()`, `padded.len()`) where the one reading counts CHARACTERS (`probe.chars().count()`), which is the unit the model's `@length` counts — while their own assertion messages report the byte count as "characters";
* they check only the length half, never the pattern half the one reading also checks, so a probe spelled with a character `Value` does not admit would be asserted as admitted;
* the copy at :498 drops the minimum as well (`padded.len() <= MAX_VALUE_LENGTH`), so the empty string passes it while `Value`'s `@length(min: 1)` refuses it.

A fifth copy lives in `src/state/magnitude_comparison.rs`, which restates the length bound AND the pattern's character set in constants of its own (`MAX_VALUE_LENGTH`, `VALUE_PUNCTUATION`) and re-implements the predicate as `usable_spelling`.

Nothing on the wire changes and no assertion flips today (every probe in these tables is ASCII, so bytes and characters agree, and every one happens to satisfy the pattern). The defect is that one rule about one modelled member now has five statements in this crate that already disagree about the unit they count and about which half of the bound they check, so the next probe added to any of these tables can be asserted "a value the model admits" by a copy that does not implement the bound.

## Evidence

The crate's stated one reading, services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/free_tier.rs:1001-1021:
```
/// The modelled bounds of one filter value: `Value` is 1..20 characters and
/// matches `^[ a-zA-Z0-9\-\:\.\_\/\,\$\(\)]*$`
/// (`smithy_query(query="shape",shape="Value")`).
///
/// The test tree's ONE statement of that length bound, so a suite that cuts a
/// probe to fit it, or that spells the clause a refusal lists it in, reads it
/// here instead of restating it.
pub(crate) const MAX_VALUE_LENGTH: usize = 20;

/// Whether `probe` is a value the model admits: inside [`MAX_VALUE_LENGTH`]
/// characters, not empty, and written in the characters the pattern above
/// allows.
///
/// The one reading of that question, for a suite that cuts its probe out of
/// what the service itself reported rather than spelling it by hand.
pub(crate) fn admitted_value(probe: &str) -> bool {
    (1..=MAX_VALUE_LENGTH).contains(&probe.chars().count())
        && probe
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || " -:._/,$()".contains(character))
}
```

The file that claims that statement and then restates it, tests/all/dimension_decode.rs:140-145:
```
// The modelled bounds of one filter value — `Value` is 1..20 characters and
// matches a pattern that admits the space but no other whitespace and no
// leading `+` (`smithy_query(query="shape",shape="Value")`) — are the test
// tree's one statement of them (`crate::free_tier::MAX_VALUE_LENGTH`). Every
// probe below stays inside them, so each row is a value the service accepts and
// then has to read.
```
while importing both halves at :40-43 (`use crate::free_tier::{admitted_value, call, error_code, expected_for_dimension, harness, ok, reported_record, text, MAX_VALUE_LENGTH};`) and asking the one reading for exactly this question at :659-666:
```
        // Every probe stays inside the modelled bounds of one `Value`
        // (`crate::free_tier::admitted_value`), so each row is a value the
        // service accepts and then has to compare.
        for value in &values {
            assert!(
                admitted_value(value),
```

The four hand-written copies in that same file — dimension_decode.rs:163:
```
        .filter(|spelling| (1..=MAX_VALUE_LENGTH).contains(&spelling.len()))
```
dimension_decode.rs:290-294:
```
            assert!(
                (1..=MAX_VALUE_LENGTH).contains(&value.len()),
                "case {value:?}: the probe must be a value the model admits, got {} characters",
                value.len()
```
dimension_decode.rs:360-364:
```
        assert!(
            (1..=MAX_VALUE_LENGTH).contains(&row.len()),
            "case {row:?}: the probe must be a value the model admits, got {} characters",
            row.len()
```
and dimension_decode.rs:497-501, which drops the minimum as well:
```
        assert!(
            padded.len() <= MAX_VALUE_LENGTH,
            "case {padded:?}: the probe must be a value the model admits, got {} characters",
            padded.len()
```

The fifth copy, src/state/magnitude_comparison.rs:39-45:
```
/// The longest `Value` a filter may carry — `Values`' member is
/// `@length(min: 1, max: 20)`
/// (`smithy_query(query="shape",shape="Values")`) — and the characters its
/// pattern `^[ a-zA-Z0-9\-\:\.\_\/\,\$\(\)]*$` admits, which a probe spelling
/// has to fit to be a value this service compares at all.
const MAX_VALUE_LENGTH: usize = 20;
const VALUE_PUNCTUATION: &str = " -:._/,$()";
```
and src/state/magnitude_comparison.rs:165-177:
```
/// Whether `spelling` is a value a filter may carry, and one that names exactly
/// the magnitude it was spelled from — the probes a row can be compared with at
/// all.
fn usable_spelling(spelling: &str, magnitude: f64) -> bool {
    let admitted = (1..=MAX_VALUE_LENGTH).contains(&spelling.chars().count())
        && spelling
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || VALUE_PUNCTUATION.contains(c));
```

The model fact all five state, `smithy_query(query="shape",shape="Values")`: `"member": {"target": "Value", "length": {"min": 1, "max": 20}, "pattern": "^[ a-zA-Z0-9\\-\\:\\.\\_\\/\\,\\$\\(\\)]*$"}`.

Test coverage that must stay unchanged: `tests/all/dimension_decode.rs::one_magnitude_selects_the_same_records_however_it_is_spelled` (:186, whose probes come from `spellings()` at :150-180), the non-finite table at :350-372, the padded-text rows at :492-509, the row table at :658-674, `src/state/magnitude_comparison.rs::a_magnitude_filter_selects_the_records_the_two_options_name` (:255) and `tests/all/shared_rules.rs::every_dimension_filters_by_the_value_the_crate_states_for_it` (:348, which already filters its cuts through `admitted_value`). Every probe in those tables is ASCII and pattern-clean, so routing all five sites through the one reading changes no assertion and no response.

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/free_tier.rs:1001-1021 — `MAX_VALUE_LENGTH` is documented as "The test tree's ONE statement of that length bound" and `admitted_value` as "The one reading of that question", checking the length in CHARACTERS and the pattern's character set.
2. Read tests/all/dimension_decode.rs:140-145 — the same claim is repeated ("are the test tree's one statement of them") — and :40-43, where the file imports both `admitted_value` and `MAX_VALUE_LENGTH`.
3. Read dimension_decode.rs:659-666: the file asks `admitted_value(value)` for exactly the question "is this probe a value the model admits".
4. Read dimension_decode.rs:163, :290-294, :360-364 and :497-501: the same question is hand-written four more times, counting `.len()` (bytes) instead of `chars().count()`, never checking the pattern, and at :498 dropping the `min: 1` half — while each message reports the byte count as "characters".
5. Read src/state/magnitude_comparison.rs:39-45 and :165-177: a fifth copy, with its own `MAX_VALUE_LENGTH` and `VALUE_PUNCTUATION` constants and its own re-implementation (`usable_spelling`) of the same predicate.
6. Observe that the five copies disagree about the unit counted and about which half of the modelled bound they check, so a non-ASCII or pattern-breaking probe added to any of the four inline sites would be asserted as "a value the model admits" by a check that does not implement the bound.
