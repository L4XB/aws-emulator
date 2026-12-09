Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-delete-code-signing-config-arn-length-and-pattern-edges
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-delete-code-signing-config-arn-length-and-pattern-edges lambda-delete-layer-version-layer-name-length-bounds lambda-get-layer-version-name-length-edge lambda-get-layer-version-policy-name-length-edge lambda-update-function-url-config-auth-and-invoke-mode-enums lambda-list-event-source-mappings-filter-length-edges lambda-list-layer-versions-marker-and-region-refusals
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|DeleteCodeSigningConfig|4xx->4xx|$.message
Issue-Key: lambda|DeleteLayerVersion|4xx->4xx|$.message
Issue-Key: lambda|GetLayerVersion|4xx->4xx|$.message
Issue-Key: lambda|GetLayerVersionPolicy|4xx->4xx|$.message
Issue-Key: lambda|UpdateFunctionUrlConfig|4xx->4xx|$.message
Issue-Key: lambda|ListEventSourceMappings|4xx->4xx|$.message
Issue-Key: lambda|ListLayerVersions|4xx->4xx|$.message
Issue-Commit: b88c501d2e4ace193dcff54041fddbba70b62bdd

# Lambda ValidationException bodies diverge from AWS in order, wording and count (7 causes)

> _Note: this issue was identified against the code base at commit `b88c501d2e4ace193dcff54041fddbba70b62bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCodeSigningConfig

## Description
Seven net-new root causes. Each of these calls is correctly refused with HTTP 400, but the message body - which AWS builds to a fixed template - differs: the violations are listed in a different order, an enum value set is rendered in a different order, or the sentence is the emulator's own.

Cause 1 of 7: DeleteCodeSigningConfig lists its two constraint violations in the wrong order.
AWS: a codeSigningConfigArn that violates both the pattern and the length maximum is refused with "2 validation errors detected: Value '<value>' at 'codeSigningConfigArn' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>; Value '<value>' at 'codeSigningConfigArn' failed to satisfy constraint: Member must have length less than or equal to 200" - the pattern violation is reported FIRST, then the length. Fixed text is the "N validation errors detected: " prefix and the per-violation clauses; the variable parts are the member name, the offending value, the pattern and the bound (Smithy: DeleteCodeSigningConfig input CodeSigningConfigArn length max 200, pattern arn:(aws[a-zA-Z-]*)?:lambda:...:code-signing-config:csc-[a-z0-9]{17}).
Emulator: emits the same two clauses with the LENGTH violation first and the pattern second.
Why: the message is a documented, parsed artefact - clients and test suites that match on it, and humans reading the first reported violation, get a different answer than on AWS.
Fix: the ordering of constraint checks in the validation-message builder (pattern before length) shared by the lambda request validators.
Traces: lambda-delete-code-signing-config-arn-length-and-pattern-edges#task#4

Cause 2 of 7: DeleteLayerVersion's over-long layerName refusal does not match AWS's message.
AWS: refused 400 with the standard validation body whose fixed text is "<N> validation error(s) detected: " followed by "Value '<value>' at 'layerName' failed to satisfy constraint: Member must <...>" clauses; the recorded AWS response for a layerName past the maximum reports 2 validation errors for 'layerName' in AWS's order (Smithy: DeleteLayerVersion input LayerName target LayerNameOrArn, length min 1 max 2048, pattern ^(arn:...:layer:[a-zA-Z0-9-_]{1,140}|[a-zA-Z0-9-_]{1,140})$).
Emulator: a different message body for the same request (the replay reports a $.message value mismatch; the emulator's text is truncated in the replay detail).
Why: as Cause 1 - the refusal text is a requirement, and this one differs.
Fix: the validation-message builder for layerName in the DeleteLayerVersion handler. Hypothesis: the same ordering/violation-count defect as Cause 1.
Traces: lambda-delete-layer-version-layer-name-length-bounds#task#1

Cause 3 of 7: GetLayerVersion's over-long layerName refusal does not match AWS's message.
AWS: "1 validation error detected: Value '<value>' at 'layerName' failed to satisfy constraint: Member must <...>" - AWS reports exactly ONE violation for this input.
Emulator: a different body for the same request.
Why: as Cause 1.
Fix: the layerName validation in the GetLayerVersion handler. Hypothesis: the emulator reports both a pattern and a length violation where AWS reports one.
Traces: lambda-get-layer-version-name-length-edge#task#3 (2 steps clustered)

Cause 4 of 7: GetLayerVersionPolicy's over-long layerName refusal does not match AWS's message.
AWS: the "2 validation errors detected: Value '<value>' at 'layerName' ..." body as recorded.
Emulator: a different body for the same request.
Why: as Cause 1.
Fix: the layerName validation in the GetLayerVersionPolicy handler.
Traces: lambda-get-layer-version-policy-name-length-edge#task#5

Cause 5 of 7: UpdateFunctionUrlConfig renders the InvokeMode enum value set in the wrong order.
AWS: "1 validation error detected: Value 'STREAMING' at 'invokeMode' failed to satisfy constraint: Member must satisfy enum value set: [RESPONSE_STREAM, BUFFERED]" - the fixed text includes the bracketed value set in the model's declaration order, RESPONSE_STREAM first; the variable parts are the rejected value and the member name (Smithy: UpdateFunctionUrlConfig input InvokeMode target InvokeMode enum).
Emulator: "... enum value set: [BUFFERED, RESPONSE_STREAM]".
Why: the enumerated set is part of the message AWS returns; a client that echoes or matches it diverges.
Fix: the enum-violation renderer (preserve the model's member order rather than sorting).
Traces: lambda-update-function-url-config-auth-and-invoke-mode-enums#task#6

Cause 6 of 7: ListEventSourceMappings' over-long EventSourceArn refusal is the emulator's own sentence.
AWS: refused 400 with "Invalid event source uuid: ARNs must be at most 1600: <the supplied ARN>" - fixed text "Invalid event source uuid: ARNs must be at most 1600: " plus the caller's value (Smithy: ListEventSourceMappings errors InvalidParameterValueException httpError 400).
Emulator: a different message for the same request.
Why: as Cause 1; the caller also loses the stated 1600-character bound.
Fix: the EventSourceArn length refusal in the ListEventSourceMappings handler.
Traces: lambda-list-event-source-mappings-filter-length-edges#task#4 (2 steps clustered)

Cause 7 of 7: ListLayerVersions' bad-marker refusal is worded differently.
AWS: an unissued/corrupt Marker is refused 400 with the fixed message "Invalid pagination key." (Smithy: ListLayerVersions input Marker httpQuery; errors InvalidParameterValueException httpError 400).
Emulator: 400 with "Invalid marker value from user."
Why: as Cause 1 - the refusal is right, the text is not AWS's.
Fix: the pagination-token refusal message in the ListLayerVersions handler.
Traces: lambda-list-layer-versions-marker-and-region-refusals#task#5

## Evidence
Cause 1: $.message expected "2 validation errors detected: Value 'arn-qqq...' at 'codeSigningConfigArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*)?:lambda:...:code-signing-config:csc-[a-z0-9]{17}; Value 'arn-qqq...' at 'codeSigningConfigArn' failed to satisfy constraint: Member must have length less than or equal to 200"; got the same two clauses with the length clause first.
Causes 2-4: $.message value_mismatch against the recorded "<N> validation error(s) detected: Value '<long name>' at 'layerName' failed to satisfy constraint: ..." bodies (the emulator's text is cut off in the replay detail, which truncates very long strings).
Cause 5: $.message expected "... enum value set: [RESPONSE_STREAM, BUFFERED]", got "... enum value set: [BUFFERED, RESPONSE_STREAM]".
Cause 6: $.message expected 'Invalid event source uuid: ARNs must be at most 1600: arn:aws:s3:::<bucket><padding>'; got a different message.
Cause 7: $.message expected 'Invalid pagination key.', got 'Invalid marker value from user.'

## Steps to Reproduce
Replay simparity-wire-aws-v1 and inspect the listed steps. By hand:
1. DeleteCodeSigningConfig with a CodeSigningConfigArn that is both >200 chars and pattern-invalid -> compare the order of the two clauses with AWS.
2. DeleteLayerVersion / GetLayerVersion / GetLayerVersionPolicy with a layerName past its maximum -> compare the full message.
3. UpdateFunctionUrlConfig with InvokeMode='STREAMING' -> enum value set must read [RESPONSE_STREAM, BUFFERED].
4. ListEventSourceMappings with an EventSourceArn longer than 1600 characters -> 'Invalid event source uuid: ARNs must be at most 1600: <arn>'.
5. ListLayerVersions with Marker='<never issued>' -> 'Invalid pagination key.'
