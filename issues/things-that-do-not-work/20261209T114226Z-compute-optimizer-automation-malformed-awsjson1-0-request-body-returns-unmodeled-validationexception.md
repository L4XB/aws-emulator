Issue-Source: trace-sweep-divergence
Issue-Trace: org-account-membership-wrong-member-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: org-account-membership-wrong-member-types
Issue-Shape-Id: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Key: compute-optimizer-automation|ListAccounts|4xx->4xx|$.__type
Issue-Key: compute-optimizer-automation|ListAccounts|4xx->4xx|$.message
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# Malformed awsJson1_0 request body returns unmodeled ValidationException instead of InvalidParameterValueException

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAccounts

## Description
Cause 1 of 1: ComputeOptimizerAutomationService rejects a request whose JSON body carries a member of the wrong JSON type (here a string where the modeled member is a number) with an error type that the service does not model, and with the emulator's internal deserializer text as the error message.

AWS: ListAccounts is bound to the awsJson1_0 (and rpcv2Cbor) protocol of ComputeOptimizerAutomationService (Smithy: service ComputeOptimizerAutomationService, version 2025-09-22, protocols awsJson1_0/rpcv2Cbor, sigv4Name aco-automation). Its input is ListAccountsRequest with members maxResults (target Integer, @range min 1 max 1000) and nextToken (target NextToken, @pattern ^[A-Za-z0-9+/=]+$). The only client errors modeled for the operation are AccessDeniedException(403), ForbiddenException(403), InvalidParameterValueException(400), NotManagementAccountException(400), OptInRequiredException(403), ThrottlingException(429); ValidationException does not exist anywhere in the model (shape lookup: 'shape ValidationException not found'). InvalidParameterValueException is documented 'One or more parameter values are not valid.' and is the service's common 400 for bad input. The recording shows AWS answering a body whose member types do not match the model with HTTP 400, __type 'com.amazonaws.computeoptimizerautomation#InvalidParameterValueException', message 'The request cannot be serialized. Please check the documentation for valid request format.' That message is entirely fixed text for this error class - it interpolates nothing from the request, so it must be reproduced verbatim.

Emulator: answers HTTP 400 (status is correct) but serializes __type 'ValidationException' - a type the service does not model and which no generated client for this service can deserialize into a modeled error - with message 'expected number, got string', which is the emulator's generic JSON-deserializer complaint rather than any AWS wording.

Why: a client that catches the service's modeled InvalidParameterValueException never matches this response; the SDK surfaces it as an unknown/unmodeled service error instead, so retry-and-error-classification branches keyed on InvalidParameterValueException are skipped and the failure is reported as a generic 400. Any logic or test that asserts on the AWS error code or message text for a malformed request diverges.

Fix: the service's awsJson1_0 request-deserialization error mapping for this service (the layer that turns a body/shape type mismatch into an HTTP error before the ListAccounts handler runs). Deserialization failures of the request body must be mapped onto the service's modeled serialization error - __type 'com.amazonaws.computeoptimizerautomation#InvalidParameterValueException' with the fixed message 'The request cannot be serialized. Please check the documentation for valid request format.' - instead of synthesizing a 'ValidationException' carrying the internal parser message. The mapping is generic to this service, not to ListAccounts: every operation reached with a type-mismatched body is affected.

Traces: fixture org-account-membership-wrong-member-types, step task#1 (ListAccounts). Service crate: services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice (model at smithy-model/com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice.json, wired in src/lib.rs:19).

Note: the only other open issue in the repo (20261030T212213Z-sso-listaccounts-wrong-behavior.md) also concerns a ListAccounts operation, but it is an sso path-matching/404 routing defect and does not cover this error-type mapping in compute-optimizer-automation.

## Evidence
Replay of fixture org-account-membership-wrong-member-types, step task#1, operation ListAccounts (service compute-optimizer-automation), verdict mismatch.
Expected (recorded AWS): HTTP 400, $.__type = 'com.amazonaws.computeoptimizerautomation#InvalidParameterValueException', $.message = 'The request cannot be serialized. Please check the documentation for valid request format.'
Actual (emulator): HTTP 400, $.__type = 'ValidationException', $.message = 'expected number, got string'
Status matches; both the error code and the error message diverge. 'ValidationException' is absent from the service's Smithy model; InvalidParameterValueException (httpError 400, errorKind client) is the modeled 400 for invalid input. The expected message is fixed text with no variable parts; the emulator's message is the internal deserializer's type-mismatch string.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Observe fixture org-account-membership-wrong-member-types step task#1: a ComputeOptimizerAutomationService ListAccounts call (awsJson1_0, X-Amz-Target ComputeOptimizerAutomationService.ListAccounts) whose JSON body supplies a string for a numeric member (maxResults).
4. Emulator responds 400 {"__type":"ValidationException","message":"expected number, got string"}; AWS responds 400 {"__type":"com.amazonaws.computeoptimizerautomation#InvalidParameterValueException","message":"The request cannot be serialized. Please check the documentation for valid request format."}.
