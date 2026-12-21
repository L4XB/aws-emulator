Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: b18eaf52cd216ca0b2dd14b5820732c4f42570a6

# The "every list this service's inputs declare holds SCALARS" census justifying MAX_ELEMENT_DEPTH names three lists and omits the three input lists that hold structures

_Filed: 2026-12-17T22:15:48Z_
_Operation: ListApplications | Class: validation_

> _Note: this issue was identified against the code base at commit `b18eaf52cd216ca0b2dd14b5820732c4f42570a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service.rs` collapses a constraint broken by an ELEMENT of a list onto the list member (`collapsed` / `ELEMENT_CONSTRAINT_OPEN`), and bounds how many collection steps one clause walks out of with `MAX_ELEMENT_DEPTH`. The doc that justifies the value of that constant asserts a census of this crate's input lists: "Every list this service's inputs declare holds SCALARS (`ConfigurationCheckTypeList`, `TagKeyList`, `InstanceList`), so one step is all they can produce".

That sentence is false as written. This service's model declares three MORE lists on its inputs, and all three hold STRUCTURES rather than scalars: `ApplicationCredentialList` (`RegisterApplication$Credentials`, `UpdateApplicationSettings$CredentialsToAddOrUpdate`, `$CredentialsToRemove`), `ComponentInfoList` (`RegisterApplication$ComponentsInfo`), and `FilterList` (`ListApplications$Filters`, `ListOperations$Filters`, `ListOperationEvents$Filters`, `ListConfigurationCheckOperations$Filters`). So the census names three of six input lists while claiming to name all of them, and claims a property of all six that only the three it names have.

The same crate states the census CORRECTLY, with the missing qualifier, one directory over: `tests/all/list_element_validation_messages.rs` opens with "Two of the three SCALAR lists this service's inputs declare are driven here" and lists exactly the same three. So the crate holds two censuses of one set and they disagree about what the set is; the one that claims completeness is the one that is wrong, and it is the one a reader checking whether `MAX_ELEMENT_DEPTH` is still big enough is pointed at.

The framework helper this rendering is built on already contemplates the case the census says cannot arise — `service_common::validation::list_of_element` is documented as recognising "The list path a leaf is a SCALAR ELEMENT of", and `submitted_lists` says "A list whose elements have no string rendering (a list of structures, a list of blobs) contributes no entry either" — so the constant's real justification is the element-path spelling, not a property of this service's input lists. As written, the constant rests on a premise the model contradicts: either the sentence has to be narrowed to the scalar lists (the way the test's own sentence is), or the three structure lists have to be named with the reason they produce no element step.

## Evidence

The completeness claim and the constant it justifies, `services/service-com-amazonaws-ssmsap-ssmsap/src/service.rs:153-162`:
```rust
/// The deepest collection nesting one clause walks out of.
///
/// A step out of a collection is spelled `<position>.member`, and the step a MAP entry
/// carries is the key the CALLER chose, so a key spelled `<digits>.member` is
/// indistinguishable from a list position by the path alone: without a ceiling, the nesting
/// a request could ask for would grow with the length of such a key. Every list this
/// service's inputs declare holds SCALARS (`ConfigurationCheckTypeList`, `TagKeyList`,
/// `InstanceList`), so one step is all they can produce; the ceiling is one past that,
/// enough to state a list of lists were the model to grow one.
const MAX_ELEMENT_DEPTH: usize = 2;
```

The SAME census, stated with the qualifier the sentence above drops, `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/list_element_validation_messages.rs:18-23`:
```rust
//! Two of the three scalar lists this service's inputs declare are driven here
//! (`smithy_query(query="shape", shape="ConfigurationCheckTypeList,InstanceList,TagKeyList")`):
//! `ConfigurationCheckTypeList` and `InstanceList`. The third, `TagKeyList`, declares on its
//! element only `TagKey`'s `@pattern`; ...
```

The input lists the census omits — `smithy_query(query="shape", shape="ApplicationCredentialList,ComponentInfoList,FilterList")`:
```
"ApplicationCredentialList": {"type": "list", "length": {"min": 0, "max": 20}, "member": "ApplicationCredential"}
"ComponentInfoList":        {"type": "list", "length": {"min": 0, "max": 5},  "member": "ComponentInfo"}
"FilterList":               {"type": "list", "length": {"min": 1, "max": 10}, "member": "Filter"}
```
and `ApplicationCredential`, `ComponentInfo` and `Filter` are all `"type": "structure"` per `smithy_query(query="shape", shape="ApplicationCredential,ComponentInfo,Filter")`. They are reached on the wire as INPUT members: `OPERATIONS.md:91` (`ListApplications` — `Filters` (list<Filter>, len 1..10)), `OPERATIONS.md:177` (`RegisterApplication` — `Credentials` (list<ApplicationCredential>, len 0..20), `ComponentsInfo` (list<ComponentInfo>, len 0..5)), `OPERATIONS.md:227` (`UpdateApplicationSettings` — `CredentialsToAddOrUpdate`/`CredentialsToRemove`), plus `OPERATIONS.md:115`, `:131`, `:139` for the other three `Filters` members.

The framework contract the census reasons about, which already names the structure-list case: `services/common/src/validation.rs:3413-3418`:
```rust
/// The list path a leaf is a SCALAR ELEMENT of, if it is one.
///
/// A list element's path is `<list>.<1-based position>.member`
/// ([`aws_smithy_schema_server::constraints::path::element`]), so the list is that path
/// minus those two segments. Anything else — a struct member, a map entry value — belongs
/// to no list's uniqueness check.
```
and `services/common/src/validation.rs:3524-3525`:
```rust
/// A list whose elements have no string rendering (a list of structures, a list of blobs)
/// contributes no entry either, for the same reason: its elements are not recorded.
```

Test coverage: `tests/all/list_element_validation_messages.rs` drives only `ConfigurationCheckTypeList` and `InstanceList`; `tests/all/tag_key_form.rs` drives `TagKeyList`. No test in the crate drives an element-path clause for `ApplicationCredentialList`, `ComponentInfoList` or `FilterList`, and no comment states why those three are outside the census that claims to hold every one of them.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-ssmsap-ssmsap/src/service.rs:153-162`: the doc for `MAX_ELEMENT_DEPTH` asserts "Every list this service's inputs declare holds SCALARS" and names three — `ConfigurationCheckTypeList`, `TagKeyList`, `InstanceList`.
2. Run `smithy_query(query="shape", shape="ApplicationCredentialList,ComponentInfoList,FilterList", model_path="services/service-com-amazonaws-ssmsap-ssmsap/smithy-model/com-amazonaws-ssmsap-ssmsap.json")`: three further lists, whose members are `ApplicationCredential`, `ComponentInfo` and `Filter`.
3. Run `smithy_query(query="shape", shape="ApplicationCredential,ComponentInfo,Filter")`: each is `"type": "structure"`, so none of the three holds scalars.
4. Confirm all three are INPUT lists from `OPERATIONS.md:91` (`ListApplications$Filters`), `:177` (`RegisterApplication$Credentials`, `$ComponentsInfo`) and `:227` (`UpdateApplicationSettings$CredentialsToAddOrUpdate`, `$CredentialsToRemove`) — so "this service's inputs" declare six lists, not three.
5. Read `tests/all/list_element_validation_messages.rs:18-19`: the same crate states the census as "Two of the three SCALAR lists this service's inputs declare", i.e. with the qualifier the `MAX_ELEMENT_DEPTH` doc drops — the two sentences contradict each other about what the set is.
6. Read `services/common/src/validation.rs:3413-3418` and `:3524-3525`: the helpers the rendering is built on scope themselves to SCALAR elements and name the structure-list case explicitly, so the constant's justification does not need (and is not supported by) the claim that every input list of this service is scalar.
