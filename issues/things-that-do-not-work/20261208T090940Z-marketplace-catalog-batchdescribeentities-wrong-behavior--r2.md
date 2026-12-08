Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: eb3ab83642a98aa1fdc888a718507efc3c002d92

# BatchDescribeEntities answers Errors map keys outside the modelled EntityId key shape

_Filed: 2026-12-08T09:09:40Z_
_Operation: BatchDescribeEntities | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `eb3ab83642a98aa1fdc888a718507efc3c002d92`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

For a batch entry whose `EntityId` is not an entity id, the handler reports the per-entry fault in the `Errors` map keyed by the submitted value verbatim — explicitly "Nothing is cut or rewritten to make a key of it". But the `Errors` map's KEY targets the `EntityId` shape, with `@length(min: 1, max: 255)` and `@pattern("^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$")`. The handler has just decided (via `is_entity_id`) that the value is NOT an entity id, and then writes exactly that value as the key of a map whose key must be one. So a request carrying `EntityId: ""` answers 200 with `"Errors": {"": {...}}` — a key the key shape's `min: 1` forbids — and a request carrying a 5100-character id or `ent_1`/`bad entity id!`/`ab` answers a key the key shape's `@length`/`@pattern` forbids. The response is out of contract: a client that deserializes the answer against the model sees a map key the model says cannot occur.

This also contradicts the rule this crate states and follows everywhere else it reports a value a member cannot hold: `AssessmentRecord::reported_delivery_option_id` drops such a value ("a value a reporting member cannot hold is reported by no projection of this record"), `EntityRecord::summary_name`/`summary_text` drop it, and `ListTagsForResource` omits the `Tags` member entirely rather than answering an empty list its `@length(min: 1)` excludes. Only the batch error channel writes the out-of-contract value.

The defect is the emitted key, not the choice to answer per entry: the same per-entry channel can carry the fault without putting a non-`EntityId` string in a member whose shape forbids it (the sibling single read, `DescribeEntity`, refuses the same value with the modelled `ValidationException` and quotes it inside the message, where `ExceptionMessageContent` admits it).

## Evidence

Model (smithy_query query="shape" shape="Errors"): `"Errors": {"type": "map", "key": {"target": "EntityId", "length": {"min": 1, "max": 255}, "pattern": "^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$"}, "value": "BatchDescribeErrorDetail"}` — and `EntityRequest$EntityId` carries the same shape, which the crate takes off the boundary (`services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/types/batch_describe_entities_types.rs:29`: `skip_validation = ["Catalog", "EntityId"]`).

Handler, `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/batch_describe_entities.rs:191-211`:
```
            // Every entry is reported under the id that was ASKED FOR, which is
            // the only key a caller could look its own entry up by. Nothing is
            // cut or rewritten to make a key of it.
            ...
            if !crate::state::is_entity_id(&request.entity_id) {
                errors.insert(
                    request.entity_id.clone(),
                    BatchDescribeErrorDetail { ... },
                );
```
So the key inserted is precisely a value the handler has just judged to be no entity id (`state.rs:4671`: `pub const ENTITY_ID_PATTERN: &str = "^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$";`, `state.rs:4678` `is_entity_id`, `state.rs:4699` `is_entity_id_length` enforcing `(1..=ENTITY_MEMBER_MAX)`).

The crate's own opposite rule, in the same crate:
- `src/state.rs:1981-1988`: "a value a reporting member cannot hold is reported by no projection of this record" — `DELIVERY_OPTION_ID.admits_text(&id).then_some(id)`.
- `src/ops/list_tags_for_resource.rs:189-192`: "`TagList` is `@length(min: 1 …)`, so a resource carrying no tags reports no `Tags` member rather than an empty list that bound excludes" — `tags: (!tags.is_empty()).then(|| tags.to_vec())`.

Test coverage proving the out-of-shape key is really served: `tests/all/batch_entry_id_key_bounds.rs:317-327` submits `String::new()` (empty), `entity_id(ENTITY_ID_MAX + 1)`, `entity_id(ENTITY_ID_MAX * 20)` (5100 characters), `"ent_1"`, `"-ab1"`, `"ab"`, and line 348 then reads the answer at `answer.entry("/Errors", &id)`, asserting "the entry must be reported under the id as submitted" — i.e. the suite pins keys the `Errors` key shape excludes. The sibling suite `the_resource_policy_operations_...`/`every_key_a_batch_read_answers_is_one_asked_for_and_inside_the_key_shape` (same file, line 237) asserts keys stay "inside the modelled key shape" only for ids the shape already admits.

## Steps to Reproduce

1. POST /BatchDescribeEntities with body {"EntityRequestList":[{"Catalog":"AWSMarketplace","EntityId":""}]}
2. Observe HTTP 200 with body {"EntityDetails":{},"Errors":{"":{"ErrorCode":"ValidationException","ErrorMessage":"Requested entity id '' is invalid. It should match with ^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$."}}} — the key "" violates the Errors key shape's @length(min: 1)
3. Repeat with "EntityId" set to a 5100-character string, or to "ent_1" / "bad entity id!" / "ab" — each is echoed back verbatim as an Errors map key, outside the key shape's @length(max: 255) / @pattern
4. Compare with the sibling single read GET /DescribeEntity?catalog=AWSMarketplace&entityId=ent_1, which refuses the same value with a modelled ValidationException and quotes it inside the message rather than in a member whose shape forbids it
