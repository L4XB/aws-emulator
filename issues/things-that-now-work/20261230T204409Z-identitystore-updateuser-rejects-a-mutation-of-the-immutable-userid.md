Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: identitystore.update-user-immutable-userid-attribute-rejected
Issue-Shape-Id: com.amazonaws.identitystore#AWSIdentityStore
Issue-Key: identitystore.update-user-immutable-userid-attribute-rejected|run#10|AssertionError|assert message == expected_message, f"expected message {expected_message!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.identitystore#AWSIdentityStore
Issue-Trace-Services: com.amazonaws.identitystore#AWSIdentityStore
Issue-Commit: 9efc11dd27ae64b049d24029239f7e728b765944

# UpdateUser rejects a mutation of the immutable userId attribute path with the wrong ValidationException message

> _Note: this issue was identified against the code base at commit `9efc11dd27ae64b049d24029239f7e728b765944`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateUser

## Description
Cause 1 of 1: UpdateUser's refusal of an immutable attribute path carries a message that is not AWS's wording for that error class. Failing check: identitystore.update-user-immutable-userid-attribute-rejected.

AWS: IdentityStore UpdateUser models ValidationException (Smithy: UpdateUser errors include ValidationException, errorKind client, httpError 400; input member Operations targets AttributeOperations, @length min 1 max 100). When an AttributeOperation names an attribute path the resource does not allow to be mutated — userId is the resource's own immutable identifier — AWS refuses the whole call with HTTP 400 / ValidationException and the message 'Updates for AttributePath: userId is not supported'. The fixed text of that message is 'Updates for AttributePath: ' + ' is not supported'; the only variable part is the attribute path, taken verbatim from the request's Operations[].AttributePath (here 'userId'). The model does not document the message text, so this wording is recorded behavior only; the code and status are modeled.

Emulator: the call is refused with code ValidationException (correct) but the message is 'Invalid Attribute Path: userId does not support in schema' — different fixed text, and a different template shape ('Invalid Attribute Path: <path> does not support in schema'). Replay assertion: expected message 'Updates for AttributePath: userId is not supported', got 'Invalid Attribute Path: userId does not support in schema'.

Why: a client that distinguishes an unsupported-update refusal from a malformed/unknown attribute path — by matching the message, logging it, or surfacing it to an operator, since both conditions share the single ValidationException code — reads the emulator's answer as 'this attribute path is not in the schema' rather than 'this path exists but cannot be updated'. Remediation branches and message assertions in tests written against AWS do not fire.

Fix: the UpdateUser handler's attribute-path validation in the identitystore service — the branch that classifies an attribute path as non-mutable must emit AWS's unsupported-update message (fixed text above, attribute path interpolated from the request) rather than reusing the unknown-attribute-path/schema message. The surrounding behavior the check also exercises (effect absent, mutable nickName still updates, ResourceNotFoundException 'User not found' after delete) already matches and must stay unchanged.

Traces: identitystore.update-user-immutable-userid-attribute-rejected (assertion at check line 35: message mismatch after code == 'ValidationException' passed).

## Evidence
Expected (AWS): code 'ValidationException', HTTP 400, message 'Updates for AttributePath: userId is not supported'.
Actual (emulator): code 'ValidationException', message 'Invalid Attribute Path: userId does not support in schema'.
Replay output: AssertionError: expected message 'Updates for AttributePath: userId is not supported', got 'Invalid Attribute Path: userId does not support in schema' (check_identitystore_update_user_immutable_userid_attribute_rejected.py line 35).
Fixed text vs values: fixed = 'Updates for AttributePath: ' ... ' is not supported'; variable = the AttributePath from the request (userId in this run).

## Steps to Reproduce
1. Obtain the Identity Center instance's IdentityStoreId via sso-admin ListInstances (creating the instance if absent).
2. identitystore CreateUser(IdentityStoreId=<store>, UserName=<unique>, DisplayName=<unique>, Name={GivenName, FamilyName}) and capture UserId.
3. Call identitystore UpdateUser(IdentityStoreId=<store>, UserId=<userId>, Operations=[{AttributePath: 'userId', AttributeValue: '11111111-2222-3333-4444-555555555555'}]).
4. Inspect the ClientError: the code is ValidationException as AWS returns, but Error.Message is 'Invalid Attribute Path: userId does not support in schema' instead of 'Updates for AttributePath: userId is not supported'.
