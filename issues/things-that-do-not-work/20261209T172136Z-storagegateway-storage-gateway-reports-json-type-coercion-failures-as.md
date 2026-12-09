Issue-Source: trace-sweep-divergence
Issue-Trace: storagegateway-delete-file-share-refusals
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: storagegateway-delete-file-share-refusals storagegateway-describe-maintenance-start-time-unknown-gateway
Issue-Shape-Id: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Key: storagegateway|DeleteFileShare|4xx->4xx|$.Message
Issue-Key: storagegateway|DeleteFileShare|4xx->4xx|$.__type
Issue-Key: storagegateway|DescribeMaintenanceStartTime|4xx->4xx|$.Message
Issue-Key: storagegateway|DescribeMaintenanceStartTime|4xx->4xx|$.__type
Issue-Commit: 0eacd9234c9fdde7e1a8056a64190935ccf138e7

# Storage Gateway reports JSON type-coercion failures as ValidationException

> _Note: this issue was identified against the code base at commit `0eacd9234c9fdde7e1a8056a64190935ccf138e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteFileShare

## Description
Storage Gateway speaks awsJson1_1 (API version 2013-06-30). When a JSON member in the request body carries a value that cannot be coerced to the modelled type, the failure happens in the PROTOCOL DESERIALIZER, before operation input validation, and AWS answers with the protocol-level SerializationException shape: HTTP 400, `__type` = 'SerializationException', and a CAPITALISED `Message` member (not the lower-case `message` used by Storage Gateway's modelled errors). The emulator instead routes every coercion failure into its generic modelled-validation path, answering `__type` = 'ValidationException' with an internal, non-AWS message. This is one defect in the shared Storage Gateway request deserializer, observed on two different member types below. 2 causes.

Cause 1 of 2: a boolean member carrying a JSON string is reported as ValidationException instead of SerializationException (fixture storagegateway-delete-file-share-refusals, step task#4).
AWS: Smithy: storagegateway#DeleteFileShare input is DeleteFileShareInput{FileShareARN (required, @length 50..500), ForceDelete -> Boolean2, type boolean, default false}; the operation's only client error is InvalidGatewayRequestException (httpError 400) and ValidationException is NOT in its modelled error set. The recorded response for a ForceDelete sent as a JSON string is HTTP 400 with `__type` = 'SerializationException' and `Message` = '<value> can not be converted to an Boolean'. Fixed text of that message class: ' can not be converted to an Boolean' (AWS's own wording, including the non-grammatical 'an Boolean'). Variable part: the offending JSON value, taken verbatim from the request body - the recorded run happens to have sent the literal string STRING_VALUE, which is a request value and not part of the template.
Emulator: answers HTTP 400 with `__type` = 'ValidationException' and `Message` = 'expected boolean, got string' - a different exception type and an internal type-mismatch phrasing that AWS never emits.
Why: SerializationException signals a malformed wire payload, so an SDK classifies it as a non-retryable framing/serialization fault distinct from modelled service errors; ValidationException is not even modelled on this operation, so SDK error unmarshalling falls through to a generic/unknown error, error-mapping and retry logic keyed on `__type` takes the wrong branch, and a client reading `Message` to learn WHICH value was unparseable gets a type-name pair instead of the offending value.
Fix: the awsJson1_1 request deserializer for the Storage Gateway service - when a body value cannot be coerced to the modelled member shape, raise SerializationException with the capitalised `Message` member echoing the offending value, before the input ever reaches operation validation.
Traces: storagegateway-delete-file-share-refusals#task#4.

Cause 2 of 2: a string member carrying a JSON number is reported as ValidationException instead of SerializationException (fixture storagegateway-describe-maintenance-start-time-unknown-gateway, step task#3).
AWS: Smithy: storagegateway#DescribeMaintenanceStartTime input is DescribeMaintenanceStartTimeInput{GatewayARN (required, target GatewayARN, @length 50..500)} - a string member - and the operation's only client error is InvalidGatewayRequestException (httpError 400). The recorded response for a GatewayARN sent as a JSON number is HTTP 400 with `__type` = 'SerializationException' and `Message` = '<value> can not be converted to a String'. Fixed text: ' can not be converted to a String'; variable part: the offending JSON value from the request body (the recorded run carries the literal NUMBER_VALUE). Note the article differs per target type ('a String' vs 'an Boolean'/'an Integer'), i.e. the template is per-target, not one generic sentence.
Emulator: answers HTTP 400 with `__type` = 'ValidationException' and `Message` = 'expected string, got number'.
Why: same as cause 1 - the client cannot distinguish a malformed body from a modelled validation refusal, and the message carries no indication of which value was rejected.
Fix: same component - the shared awsJson1_1 deserializer coercion path; the per-target article and type name must come from the modelled target shape so String/Boolean/Integer each render AWS's wording.
Traces: storagegateway-describe-maintenance-start-time-unknown-gateway#task#3.

Related but NOT covering these: open issue 20261110T034016Z-storagegateway-storage-gateway-error-replies-use-non-aws-exception.md describes the same deserializer defect for CreateTapePool's Integer member (its cause 2) and carries only that fixture/step as its replay key; replay reports these two clusters as unowned, and they exercise the Boolean and String coercion paths, so they must be closed separately.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, /__admin/health 200, data listener :33331 accepting). Both clusters service=storagegateway, verdict=mismatch, expected 400 / actual 400.

Cause 1 - DeleteFileShare, divergence_key service=storagegateway|DeleteFileShare|status=400->400|keys=$.Message,$.__type:
  $.__type:  expected 'SerializationException', actual 'ValidationException'
  $.Message: expected '<value> can not be converted to an Boolean' (recorded run: 'STRING_VALUE can not be converted to an Boolean'), actual 'expected boolean, got string'
  cluster member: storagegateway-delete-file-share-refusals#task#4

Cause 2 - DescribeMaintenanceStartTime, divergence_key service=storagegateway|DescribeMaintenanceStartTime|status=400->400|keys=$.Message,$.__type:
  $.__type:  expected 'SerializationException', actual 'ValidationException'
  $.Message: expected '<value> can not be converted to a String' (recorded run: 'NUMBER_VALUE can not be converted to a String'), actual 'expected string, got number'
  cluster member: storagegateway-describe-maintenance-start-time-unknown-gateway#task#3

Model basis: services/service-com-amazonaws-storagegateway-storagegateway-20130630/smithy-model - protocol awsJson1_1; DeleteFileShare input {FileShareARN required @length 50..500, ForceDelete boolean default false}, DescribeMaintenanceStartTime input {GatewayARN required @length 50..500}; both operations' client error set is exactly [InvalidGatewayRequestException httpError 400] (plus InternalServerError 500) - no ValidationException.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: POST to the Storage Gateway endpoint with X-Amz-Target StorageGateway_20130630.DeleteFileShare and a body whose ForceDelete member is a JSON string rather than a boolean (fixture storagegateway-delete-file-share-refusals, step task#4). Observe HTTP 400 with __type 'ValidationException' and Message 'expected boolean, got string' instead of __type 'SerializationException' with Message '<value> can not be converted to an Boolean'.
3. Cause 2: POST with X-Amz-Target StorageGateway_20130630.DescribeMaintenanceStartTime and a body whose GatewayARN member is a JSON number rather than a string (fixture storagegateway-describe-maintenance-start-time-unknown-gateway, step task#3). Observe __type 'ValidationException' and Message 'expected string, got number' instead of __type 'SerializationException' with Message '<value> can not be converted to a String'.
