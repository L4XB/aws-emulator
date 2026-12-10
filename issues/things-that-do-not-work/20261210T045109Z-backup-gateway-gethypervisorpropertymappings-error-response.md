Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 5a8695d49a6bb70997c5dac679a6073be7c0fb8b

# fixed_refusal_sentences.rs claims this service states exactly TWO fixed refusal sentences, while state.rs documents a dozen constants as entirely fixed text

_Filed: 2026-12-10T04:51:09Z_
_Operation: GetHypervisorPropertyMappings | Class: error-response_

> _Note: this issue was identified against the code base at commit `5a8695d49a6bb70997c5dac679a6073be7c0fb8b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/fixed_refusal_sentences.rs` opens with a service-wide census claim: that the service states exactly two refusal sentences as fixed text, naming `GetHypervisorPropertyMappings`' missing-mappings sentence and `StartVirtualMachinesMetadataSync`' mappings-not-configured sentence. `crate::state` contradicts that count directly: at least ten other refusal-message constants in the same module are each documented as "entirely fixed text" / "the sentence AWS states for that refusal" with "no part taken from the request", and they are what the handlers of the other operations answer with.

The suite's real scope is the two sentences the property-mappings plane states (which is what `state.rs` points at it for), and the other fixed sentences are pinned by other suites. What is wrong is the counting sentence: a maintainer who trusts it concludes that the missing-gateway, missing-hypervisor, missing-virtual-machine, invalid-parameter, invalid-resource-ARN, unexpected-resource-type, gateway-not-associated, activation-key-not-found, outdated-gateway and pagination-token sentences are NOT fixed text — i.e. that they may vary with the request — which is the opposite of what each constant's own doc states and of what the crate's other suites assert.

## Evidence

The counting claim — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/fixed_refusal_sentences.rs:3-6`:
```
//! End-to-end tests for the two refusal SENTENCES this service states as fixed text: the
//! one `GetHypervisorPropertyMappings` states for a hypervisor carrying no property
//! mappings, and the one `StartVirtualMachinesMetadataSync` states for a `HypervisorArn`
//! whose property mappings are not configured.
```

The other side — `crate::state` documenting further sentences as entirely fixed text. `src/state.rs:310-313`:
```
/// See [`GATEWAY_NOT_FOUND`]: the sentence AWS states for that refusal, entirely fixed
/// text. No part of it comes from the request — the ARN that resolved to nothing is a
/// request value, so it is not echoed back.
pub const GATEWAY_NOT_FOUND_MESSAGE: &str = "The specified gateway was not found.";
```
`src/state.rs:325-327`:
```
/// See [`VIRTUAL_MACHINE_NOT_FOUND`]: the sentence AWS states for that refusal, entirely
/// fixed text with no part taken from the request.
pub const VIRTUAL_MACHINE_NOT_FOUND_MESSAGE: &str = "The virtual machine is not found.";
```
`src/state.rs:349-351`:
```
/// See [`INVALID_PARAMETER`]: the sentence AWS states for that refusal, entirely fixed
/// text — it names no member and echoes no value, so nothing of the request reaches it.
pub const INVALID_PARAMETER_MESSAGE: &str = "The specified request contains invalid parameters.";
```
`src/state.rs:370-374`:
```
/// See [`INVALID_RESOURCE_ARN`]: the sentence AWS is recorded stating for an ARN of another
/// region, entirely fixed text with no part taken from the request or the store — it names
/// no resource kind and no region, which is why ONE sentence answers the condition for every
/// resource and every operation of this service.
pub const INVALID_RESOURCE_ARN_MESSAGE: &str = "The resource does not belong to the region.";
```
`src/state.rs:380-385` (`UNEXPECTED_RESOURCE_TYPE_MESSAGE`, "Fixed text like its sibling above"), `src/state.rs:735-738` (`ACTIVATION_KEY_NOT_FOUND_MESSAGE`, "the sentence AWS is recorded stating for that refusal"), `src/state.rs:509-512` (`GATEWAY_OUT_OF_DATE_MESSAGE`, "the sentence AWS is recorded stating for that refusal"), `src/state.rs:291-292` (`HYPERVISOR_NOT_FOUND_MESSAGE`) and `src/state.rs:1032-1036`:
```
/// — is what fails. AWS states that condition in one FIXED sentence: no part of it is taken
/// from the request or from state, so the token is never echoed, nor is the member path or
/// the expression it satisfied.
...
pub const PAGE_TOKEN_INVALID_MESSAGE: &str = "The pagination token is invalid and cannot be processed.";
```

What `state.rs` really delegates to this suite — only its own two constants. `src/state.rs:437-442`:
```
/// See [`MAPPINGS_NOT_FOUND`]: the sentence AWS states for that refusal, entirely fixed
/// text — including its number disagreement, which is part of the fixed string — with no
/// part taken from the request. The wording is a REQUIREMENT of the error class and not
/// this crate's choice, so `tests/all/fixed_refusal_sentences.rs` pins it written out,
/// rather than read off this constant.
```
and `src/state.rs:467-472` for `MAPPINGS_NOT_CONFIGURED_MESSAGE` ("`tests/all/fixed_refusal_sentences.rs` pins it written out").

That the other sentences ARE pinned elsewhere (so the claim is only mis-counted, not a behavioural hole): `tests/all/missing_resource_refusal_has_one_constructor.rs:73-89` writes the missing-resource sentences and `status: 400` out as literals; `tests/all/page_token_refusal_wording.rs` pins the pagination sentence; `tests/all/gateway_arn_refusal_depends_on_what_it_names.rs:57-62` writes out `GATEWAY_NOT_FOUND_MESSAGE`, `INVALID_PARAMETER_MESSAGE` and `HYPERVISOR_NOT_FOUND_MESSAGE` as literals.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/fixed_refusal_sentences.rs:3-6` and read the opening sentence: it asserts the service has "the two refusal SENTENCES ... this service states as fixed text" and names them.
2. Open `src/state.rs:310-313`, `:325-327`, `:349-351`, `:370-374`, `:380-385`, `:735-738`, `:509-512`, `:291-292` and `:1032-1036`: each of those refusal-message constants is documented as the sentence AWS states for its condition, "entirely fixed text" with "no part taken from the request" — at least ten more than two.
3. Confirm the suite is only pointed at from the two property-mappings constants: `src/state.rs:437-442` and `:467-472` each say `tests/all/fixed_refusal_sentences.rs` pins that constant written out; `grep -rn 'fixed_refusal_sentences' src/` returns only those two doc references.
4. Confirm the other sentences are pinned by other suites (so only the count is wrong): `tests/all/missing_resource_refusal_has_one_constructor.rs:73-89`, `tests/all/page_token_refusal_wording.rs`, `tests/all/gateway_arn_refusal_depends_on_what_it_names.rs:57-62`.
5. Conclude the opening sentence is the stale half: it should state the two sentences THIS suite pins (and why they are pinned here rather than read off the constants) instead of counting the service's fixed refusal sentences at two, which `state.rs` contradicts a dozen times over.
