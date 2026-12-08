Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: aeac85eefb088e6c6a9ec192e46c49aa91f4e310

# The schema-layer map refusal states no member in its sentence but blames every violated member in fieldList, contradicting this crate's own stated dialect

_Filed: 2026-12-07T11:53:25Z_
_Operation: CreateEmailContact | Class: error-response_

> _Note: this issue was identified against the code base at commit `aeac85eefb088e6c6a9ec192e46c49aa91f4e310`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This service refuses a boundary (pre-handler) constraint failure through `service/validation.rs`. That module states the dialect it serves in two places:

1. a map carrying more entries than its modelled maximum is stated as the SCHEMA layer's property-count finding, asked FIRST, "because the members of a request whose shape that layer already refuses are never reported";
2. the modelled `ValidationException` it answers carries a `fieldList` built from "the SAME violations the message is built from ... so a caller reading the list and a caller reading the sentence are told about the same members".

The code under those two sentences cannot satisfy both. `refused()` returns `property_count_refusal(..)` FIRST and, when it fires, the message is the bracketed schema finding ALONE — it names no member path at all, and (per the shared renderer's own rule) it swallows every other clause the walk collected. `boundary_exception()` then builds `field_list` from ALL the violations, unfiltered. So one answer carries a sentence that names NO member and a `fieldList` that blames EVERY violated member — exactly the members the module says are "never reported".

It is visible with a single violation (message names no member, `fieldList` names `tags`) and it is worse with two: a `CreateEmailContact` (or `TagResource`) whose `tags` map is 201 entries AND carries a value past its modelled 256 `@length` is answered with the property-count sentence only, while `fieldList` blames both `tags` and `tags.<key>` — so the caller reading the sentence and the caller reading the list are told about different members, which is precisely what the module doc says cannot happen. A client that branches on `fieldList` sees constraints the message denies, and the two surfaces of one refusal can drift apart.

Either the stated dialect or the `fieldList` construction is wrong; today the crate ships both.

## Evidence

Side A — the dialect this crate states for itself, services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/service/validation.rs:13-16:
```
//! * a MAP carrying more entries than its modelled maximum is a refusal of the request's
//!   SHAPE against the schema, stated as that layer's property-count finding and asked
//!   FIRST, because the members of a request whose shape that layer already refuses are
//!   never reported;
```
and src/service/validation.rs:89-93:
```
/// Both are built from the SAME violations the message is built from, in their own order
/// and under the same ceiling, so a caller reading the list and a caller reading the
/// sentence are told about the same members — and each entry states the member path and
/// the requirement broken, exactly as the hand-applied `@pattern` refusals this service
/// builds itself do (`crate::state::refuse_pattern_violations`).
```

Side B — the code. The message short-circuits to the schema finding, src/service/validation.rs:71-79:
```
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    if let Some(refused) = service_common::validation_message::property_count_refusal(refusal) {
        return Some(refused);
    }
```
while the modelled shape's `fieldList` is built from every violation, src/service/validation.rs:103-109:
```
        field_list: Some(
            violations
                .iter()
                .take(service_common::validation::MAX_VIOLATIONS)
                .map(blamed_field)
                .collect(),
        ),
```

That the short-circuiting message really does drop the other members' clauses is the shared renderer's own documented rule, services/common/src/validation_message.rs:1513-1516:
```
/// A request that breaks a map's maximum AND another member's constraint is stated as the
/// schema findings ALONE: the schema layer answers before the per-member walk is reported,
/// so its findings are the whole message rather than clauses mixed into the other
/// envelope.
```

The crate's own unit tests pin both halves of the contradiction. The sentence names no member, src/service/validation.rs:338-349:
```
    fn a_map_over_its_entry_maximum_is_stated_by_the_schema_layer() {
        let over = violation("tags", ViolationKind::MaxLength(200), Some("201 entries"));
        ...
            "[object has too many properties (found 201 but schema requires at most 200)]",
```
and the same violation's `fieldList` names the member anyway, src/service/validation.rs:452-463:
```
            (
                "a map past its entry maximum, which the schema layer states",
                vec![violation(
                    "tags",
                    ViolationKind::MaxLength(200),
                    Some("201 entries"),
                )],
                vec![(
                    "tags",
                    "Member must have length less than or equal to 200".to_owned(),
                )],
            ),
```

Test coverage: the MESSAGE for an over-maximum `tags` map is pinned on the wire for both operations that carry one, tests/all/refusal_wording.rs:324-378 (`a_map_past_its_modelled_maximum_is_refused_in_the_schema_familys_words`, rows "a tag map of {count} entries on TagResource" and "a tag map of {count} entries on CreateEmailContact", asserting `too_many_properties(count, MAX_TAGS)`); no wire test asserts the `fieldList` of that answer, and no test at all drives a request that breaks the map maximum AND another member's constraint together.

## Steps to Reproduce

1. Read src/service/validation.rs:13-16: the module states that for a map past its modelled maximum, the members of the request are "never reported".
2. Read src/service/validation.rs:71-79 and :103-109: the message comes from `property_count_refusal` alone (no member path in it), while `field_list` is built from every violation collected.
3. POST /2022-09-19/emailcontacts with {"name":"over","emailAddress":"over@example.com","tags":{201 distinct pairs, one of whose VALUES is 257 characters}}.
4. Observe the 400 ValidationException body: `message` is "[object has too many properties (found 201 but schema requires at most 200)]" — naming no member and saying nothing about the over-length value — while `fieldList` carries an entry for `tags` ("Member must have length less than or equal to 200") AND one for `tags.<key>` ("Member must have length less than or equal to 256").
5. Compare with src/service/validation.rs:89-93, which states that a caller reading the list and a caller reading the sentence are told about the same members, and with :13-16, which states those members are never reported.
6. Repeat against POST /tags/{arn} (TagResource) with the same `tags` map: the same two-surface disagreement is answered.
