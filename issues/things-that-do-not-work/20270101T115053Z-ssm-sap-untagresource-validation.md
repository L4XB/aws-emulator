Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: db3807ec3bb3e53475b050bf86ccaf2817864f99

# The crate contradicts itself about which layer enforces TagKey's @pattern on UntagResource$tagKeys

_Filed: 2027-01-01T11:50:53Z_
_Operation: UntagResource | Class: validation_

> _Note: this issue was identified against the code base at commit `db3807ec3bb3e53475b050bf86ccaf2817864f99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Three places in this crate (and the model itself) say the boundary constraint walk applies the modelled `TagKey` @pattern to the elements of `UntagResource$tagKeys`, while the `UntagResource` handler states the opposite in the comment that justifies its own hand-applied check.

`TagKeyList`'s member carries the @pattern in the model, so it is a constrained LEAF the validating walk reaches — which is exactly what `crate::state`'s own doc says, and what `tests/all/list_element_validation_messages.rs` counts `TagKeyList` among. The handler comment asserting the opposite therefore states a rule the crate does not hold, and the handler-side reading it justifies (`named_tag_keys_within_modelled_form`, whose only caller is this handler) is a second reading of one modelled expression that can drift from the walk's: the crate asserts the two word the refusal identically, but nothing holds them in step.

Exactly one of the two statements is true, and a reader extending the rule (a further requirement on a key, a change to the clause wording) cannot tell from the crate which layer owns it.

## Evidence

Side A — `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:565-569`:
```
/// [`tag_key_within_modelled_form`] is the one reading of it. Where a tag key IS a
/// constrained leaf — the `TagKeyList` `UntagResource` binds to its query string — the
/// walk applies this expression itself, and states it in the same words
/// ([`crate::service::element_pattern_refusal`] is worded by the same renderer), so both
/// readings refuse the same keys with the same message.
```

Side B — `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/untag_resource.rs:181-183`:
```
// `ResourceArn` is modelled `@required` with a `@pattern`, and the keys this call
// names are read above — which the boundary walk does not do for a `TagKey` — so
// reaching here means the request is well formed.
```
(the "read above" is the handler's own call at `untag_resource.rs:163-164`: `crate::state::named_tag_keys_within_modelled_form(&input.tag_keys)`)

The model settles it — `smithy_query(query="shape", shape="TagKeyList")`:
```
"TagKeyList": {"type": "list", "member": {"target": "TagKey", "pattern": "^[a-zA-Z+-=._:/]+$"}}
```

And the crate's own suites agree with side A — `tests/all/list_element_validation_messages.rs:18-25`:
```
//! This service's inputs declare SIX lists, three over a scalar element and three over a
//! structure element (`smithy_query(query="shape", shape="ConfigurationCheckTypeList,
//! InstanceList,TagKeyList,FilterList,ApplicationCredentialList,ComponentInfoList")`). The
//! rule above is about the scalar three, because only an element that IS the failing leaf is
//! restated at its list member; ... while the third, `TagKeyList`, declares on its element only
//! `TagKey`'s `@pattern`
```
with that file's header stating the cases run through "the boundary constraint walk" (`list_element_validation_messages.rs:32-34`), and `tests/all/persisted_enum_handler_recheck.rs:12-14` stating the same division for the other constraint class: "an enum member is also walked by the boundary validator the model generates, which refuses an off-catalogue value before any handler runs, so a request over the wire can never reach the handler's own re-check."

Test coverage: `tests/all/tag_key_form.rs::untagging_is_refused_for_a_tag_key_outside_the_modelled_form` (tests/all/tag_key_form.rs:294-349) pins the refusal wording via `list_refusal` (tests/all/tag_key_form.rs:66-77); `tests/all/untag_resource.rs` drives the query-string binding. Neither distinguishes which layer produced the clause, so the contradiction is invisible to them.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:560-569` — the crate states that for `UntagResource`'s `TagKeyList` "the walk applies this expression itself".
2. Read `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/untag_resource.rs:157-164` and `:181-183` — the handler applies `named_tag_keys_within_modelled_form` and justifies it with "which the boundary walk does not do for a `TagKey`".
3. Run `smithy_query(query="shape", shape="TagKeyList")` — the list's member target `TagKey` carries `pattern: ^[a-zA-Z+-=._:/]+$`, i.e. a constrained leaf the walk reaches.
4. Read `tests/all/list_element_validation_messages.rs:18-25` — the crate's own census counts `TagKeyList` among the scalar-element input lists whose element constraint the boundary walk restates at the list member.
5. Observe that the two crate statements cannot both be true, and that nothing holds the handler-side reading in step with the walk's.
