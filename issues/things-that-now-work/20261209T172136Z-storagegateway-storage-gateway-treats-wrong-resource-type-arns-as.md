Issue-Source: trace-sweep-divergence
Issue-Trace: storagegateway-delete-file-share-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: storagegateway-delete-file-share-refusals storagegateway-delete-gateway-refusals
Issue-Shape-Id: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Key: storagegateway|DeleteFileShare|4xx->4xx|$.error.errorCode
Issue-Key: storagegateway|DeleteFileShare|4xx->4xx|$.message
Issue-Key: storagegateway|DeleteGateway|4xx->4xx|$.error.errorCode
Issue-Key: storagegateway|DeleteGateway|4xx->4xx|$.message
Issue-Commit: 0eacd9234c9fdde7e1a8056a64190935ccf138e7

# Storage Gateway treats wrong-resource-type ARNs as not-found errors

> _Note: this issue was identified against the code base at commit `0eacd9234c9fdde7e1a8056a64190935ccf138e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteFileShare

## Description
When a Storage Gateway ARN member is given a syntactically valid ARN whose RESOURCE TYPE is not the one the member expects (a gateway ARN where a file-share ARN is required, a tape-pool ARN where a gateway ARN is required), AWS rejects the request as a malformed parameter: HTTP 400 InvalidGatewayRequestException with `error.errorCode` = 'InvalidParameters' and `message` = 'Invalid resource <arn>'. The emulator instead takes the ARN at face value, performs a lookup in its own state, misses, and reports a not-found condition. One defect in the shared ARN-member handling: the resource-type check that must run BEFORE state lookup is missing. 2 causes.

Cause 1 of 2: a gateway ARN passed as FileShareARN is reported as a missing file share (fixture storagegateway-delete-file-share-refusals, step task#3).
AWS: Smithy: storagegateway#DeleteFileShare input is {FileShareARN (required, target FileShareARN, @length 50..500), ForceDelete boolean}; its only client error is InvalidGatewayRequestException (httpError 400) carrying `message` and `error` -> StorageGatewayError{errorCode (enum ErrorCode), errorDetails}. The ErrorCode enum includes 'InvalidParameters' and 'GatewayNotFound' but has NO 'FileShareNotFound' value at all. The recorded response for a FileShareARN that is actually a gateway ARN is HTTP 400 with errorCode 'InvalidParameters' and message 'Invalid resource <arn>'. Fixed text: 'Invalid resource ' followed by the ARN; the variable part is the ARN exactly as supplied in the request (region, account and resource id in the recording are that run's values, not part of the template).
Emulator: answers HTTP 400 but with `error.errorCode` = 'FileShareNotFound' - a value outside the modelled ErrorCode enum - and `message` = 'The specified file share was not found.'
Why: the two conditions are semantically different and clients branch on them. 'Invalid resource' is a caller-side parameter bug that must be fixed in code; a not-found is a benign idempotent-delete outcome that automation routinely swallows. Reported as not-found, a client that passed the wrong ARN sees the delete as already-done and proceeds, and because 'FileShareNotFound' is not a modelled ErrorCode value, code switching on the enum falls into its unknown-variant branch.
Fix: the DeleteFileShare handler's ARN handling (and the shared ARN parser/validator it calls) in the Storage Gateway service - validate that the ARN's resource type matches the member's expected type and raise InvalidGatewayRequestException{errorCode InvalidParameters, message 'Invalid resource <arn>'} before any state lookup; keep the not-found path for correctly-typed ARNs only.
Traces: storagegateway-delete-file-share-refusals#task#3.

Cause 2 of 2: a tape-pool ARN passed as GatewayARN is reported as a missing gateway (fixture storagegateway-delete-gateway-refusals, step task#3).
AWS: Smithy: storagegateway#DeleteGateway input is {GatewayARN (required, target GatewayARN, @length 50..500)} with the same single client error InvalidGatewayRequestException (httpError 400). The recorded response for a GatewayARN that is actually a tapepool ARN is HTTP 400 with errorCode 'InvalidParameters' and message 'Invalid resource <arn>' - same template, the ARN taken from the request.
Emulator: answers HTTP 400 with `error.errorCode` = 'GatewayNotFound' and `message` = 'The specified gateway was not found.' - i.e. it reaches its gateway-lookup miss path for an ARN that is not a gateway ARN at all.
Why: same consequence - a parameter bug is disguised as an idempotent not-found, so a caller deleting the wrong resource type believes the gateway is already gone.
Fix: same component - the shared ARN resource-type check must run ahead of the gateway lookup in DeleteGateway's handler.
Traces: storagegateway-delete-gateway-refusals#task#3.

Related but NOT covering these: open issue 20261110T034016Z-storagegateway-storage-gateway-error-replies-use-non-aws-exception.md (cause 3) concerns the WORDING of the gateway-not-found message for a well-formed but unknown gateway ARN in DescribeGatewayInformation. These two clusters are reported unowned and are about a different decision - a wrong-resource-type ARN must not reach the not-found path at all - so they must be closed separately.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true). Both clusters service=storagegateway, verdict=mismatch, expected 400 / actual 400, differing keys $.error.errorCode and $.message.

Cause 1 - DeleteFileShare, divergence_key service=storagegateway|DeleteFileShare|status=400->400|keys=$.error.errorCode,$.message:
  $.error.errorCode: expected 'InvalidParameters', actual 'FileShareNotFound'
  $.message: expected 'Invalid resource <arn>' (recorded run: 'Invalid resource arn:aws:storagegateway:<region>:<account>:gateway/<gatewayId>' - a GATEWAY ARN supplied for FileShareARN), actual 'The specified file share was not found.'
  cluster member: storagegateway-delete-file-share-refusals#task#3

Cause 2 - DeleteGateway, divergence_key service=storagegateway|DeleteGateway|status=400->400|keys=$.error.errorCode,$.message:
  $.error.errorCode: expected 'InvalidParameters', actual 'GatewayNotFound'
  $.message: expected 'Invalid resource <arn>' (recorded run: 'Invalid resource arn:aws:storagegateway:<region>:<account>:tapepool/<poolId>' - a TAPEPOOL ARN supplied for GatewayARN), actual 'The specified gateway was not found.'
  cluster member: storagegateway-delete-gateway-refusals#task#3

Model basis: services/service-com-amazonaws-storagegateway-storagegateway-20130630/smithy-model - DeleteFileShare input {FileShareARN required @length 50..500, ForceDelete boolean}, DeleteGateway input {GatewayARN required @length 50..500}; both client error sets are exactly [InvalidGatewayRequestException httpError 400], whose `error` member is StorageGatewayError{errorCode: ErrorCode enum, errorDetails}. The ErrorCode enum contains 'InvalidParameters' and 'GatewayNotFound'; it does NOT contain 'FileShareNotFound', so the emulator's cause-1 errorCode is off-model as well as semantically wrong.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: POST to the Storage Gateway endpoint with X-Amz-Target StorageGateway_20130630.DeleteFileShare and a FileShareARN that is a well-formed Storage Gateway ARN of resource type 'gateway/...' rather than 'share/...' (fixture storagegateway-delete-file-share-refusals, step task#3). Observe HTTP 400 with error.errorCode 'FileShareNotFound' and message 'The specified file share was not found.' instead of errorCode 'InvalidParameters' and message 'Invalid resource <arn>'.
3. Cause 2: POST with X-Amz-Target StorageGateway_20130630.DeleteGateway and a GatewayARN that is a well-formed ARN of resource type 'tapepool/...' (fixture storagegateway-delete-gateway-refusals, step task#3). Observe errorCode 'GatewayNotFound' and message 'The specified gateway was not found.' instead of errorCode 'InvalidParameters' and message 'Invalid resource <arn>'.
