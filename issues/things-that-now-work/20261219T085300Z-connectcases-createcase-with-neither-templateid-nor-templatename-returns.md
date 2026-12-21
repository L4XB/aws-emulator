Issue-Source: trace-sweep-divergence
Issue-Trace: connectcases-malformed-requests-raw-wire
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connectcases-malformed-requests-raw-wire
Issue-Shape-Id: com.amazonaws.connectcases#AmazonConnectCases
Issue-Key: connectcases|CreateCase|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.connectcases#AmazonConnectCases
Issue-Trace-Services: com.amazonaws.connectcases#AmazonConnectCases
Issue-Commit: 5bc67fd9ecf25f33e156697ce783b78cfcdf5c84

# connectcases: CreateCase with neither templateId nor templateName returns a hand-written message instead of AWS's validation-framework wording

> _Note: this issue was identified against the code base at commit `5bc67fd9ecf25f33e156697ce783b78cfcdf5c84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCase

## Description
Cause 1 of 1: the ValidationException message for a CreateCase body that names no template is the emulator's own sentence rather than the message AWS's request-validation framework emits.

AWS: Smithy: CreateCase.templateId is modeled with an added default of NULL (`smithy_query(query="operation",operation="CreateCase")`), and CreateCase declares ValidationException (HTTP 400, `smithy_query(query="shape",shape="ValidationException")` — a single required `message` member). The recorded response for a body carrying neither `templateId` nor `templateName` is HTTP 400 ValidationException with message "1 validation error detected: Value null at 'templateId' failed to satisfy constraint: Member must not be null". The fixed text of that message class is "<n> validation error(s) detected: Value null at '<member>' failed to satisfy constraint: Member must not be null"; the variable parts are the error count and the member path taken from the request (here the count 1 and the member `templateId`). AWS reports the absent member as a null constraint violation on `templateId`, not as a choice between two identifier forms.
Emulator: answers HTTP 400 with the right error shape but the message "the request carries neither templateId nor templateName; provide templateId or templateName." — produced by the shared `crate::state::addressed_by` identifier-form helper rather than by null-member validation. Status and error code matched; only $.message diverged.
Why: the error message is part of the contract. A client (or a test, or a log-scraping operator) that matches AWS's "1 validation error detected: ... Member must not be null" wording — the wording every AWS SDK surfaces for a missing required member — sees an unrecognized string and cannot classify the failure or point the user at the offending member path; conversely a client built against the emulator's wording breaks against AWS.
Fix: CreateCase's input validation — the missing-template case must be reported as a null-member validation error on `templateId` in the service's standard validation-framework wording, instead of the generic identifier-form helper's sentence.
Traces: connectcases-malformed-requests-raw-wire#task#6.

No open connectcases issue owns this step (the replay reports owned_by empty).

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture connectcases-malformed-requests-raw-wire, step task#6, operation CreateCase:
  expected HTTP 400, actual HTTP 400 (error shape/code match)
  $.message: value_mismatch
    expected: "1 validation error detected: Value null at 'templateId' failed to satisfy constraint: Member must not be null"
    actual:   "the request carries neither templateId nor templateName; provide templateId or templateName."

Source: services/service-com-amazonaws-connectcases-amazonconnectcases/src/ops/create_case.rs:281-293 resolves the template through `crate::state::addressed_by("the request", crate::state::TEMPLATE_IDENTIFIER_FORMS, input.template_id, input.template_name)` and maps that helper's sentence into ValidationException.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay connectcases-malformed-requests-raw-wire, step task#6: POST /domains/{domainId}/cases against an existing domain with a body that omits both `templateId` and `templateName`.
3. Observe the 400 ValidationException body: its `message` is the emulator's identifier-form sentence instead of "1 validation error detected: Value null at 'templateId' failed to satisfy constraint: Member must not be null".
