Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-delete-extension-association-id-pattern-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-delete-extension-association-id-pattern-edges appconfig-extension-association-update-id-pattern-edge appconfig-extension-association-update-parameters-count-edge appconfig-get-extension-association-id-pattern-edges appconfig-list-extension-associations-resource-identifier-pattern-edges
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|DeleteExtensionAssociation|4xx->4xx|$.Message
Issue-Key: appconfig|UpdateExtensionAssociation|4xx->4xx|$.Message
Issue-Key: appconfig|GetExtensionAssociation|4xx->4xx|$.Message
Issue-Key: appconfig|ListExtensionAssociations|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# AppConfig validation messages keep the leading ^ anchor in pattern constraints

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteExtensionAssociation

## Description
Four net-new root causes, one per operation that refuses a member failing its @pattern constraint. Status (400) and error code agree with AWS; the Message's quoted regular expression does not. AWS strips BOTH regex anchors from the modeled pattern when it renders the constraint, so a model pattern of ^X$ is reported as X. The emulator strips only the trailing $ and leaves the leading ^ in place. The message's fixed text is "<n> validation error detected: Value '<supplied>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"; the supplied value and member name come from the request, and <pattern> is the modeled pattern with both anchors removed.

Cause 1 of 4: DeleteExtensionAssociation ExtensionAssociationId.
AWS: Smithy appconfig#Id has @pattern "^[a-z0-9]{4,7}$"; DeleteExtensionAssociation errors {BadRequestException 400, ResourceNotFoundException 404}. The recording reports the constraint as "Member must satisfy regular expression pattern: [a-z0-9]{4,7}".
Emulator: reports "... regular expression pattern: ^[a-z0-9]{4,7}" — trailing $ dropped, leading ^ retained.
Why: a caller that lifts the pattern out of the refusal to build a client-side check, or that asserts on the refusal text, gets a regex AWS never emits; the one-character difference is exactly the kind of thing a generated client's error-shape test pins.
Fix: the pattern-constraint message formatter in the shared input validator — strip the leading ^ as well as the trailing $ before interpolating the pattern.
Traces: appconfig-delete-extension-association-id-pattern-edges#task#2 (cluster also covers task#4 and task#5 of the same fixture).

Cause 2 of 4: UpdateExtensionAssociation ExtensionAssociationId.
AWS: same Id pattern, reported as "[a-z0-9]{4,7}".
Emulator: "^[a-z0-9]{4,7}".
Why: as Cause 1, on the update path.
Fix: same formatter, reached from UpdateExtensionAssociation's validation.
Traces: appconfig-extension-association-update-id-pattern-edge#task#1 (cluster also covers task#2, task#3 and appconfig-extension-association-update-parameters-count-edge task#1).

Cause 3 of 4: GetExtensionAssociation ExtensionAssociationId.
AWS: same Id pattern, reported as "[a-z0-9]{4,7}".
Emulator: "^[a-z0-9]{4,7}".
Why: as Cause 1, on the read path.
Fix: same formatter, reached from GetExtensionAssociation's validation.
Traces: appconfig-get-extension-association-id-pattern-edges#task#2 (cluster also covers task#4 and task#5).

Cause 4 of 4: ListExtensionAssociations ResourceIdentifier.
AWS: Smithy ListExtensionAssociations.ResourceIdentifier targets appconfig#Arn with @pattern "^arn:(aws[a-zA-Z-]*)?:[a-z]+:((eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\\d{1})?:(\\d{12})?:[a-zA-Z0-9-_/:.]+$"; the recording reports it with both anchors removed.
Emulator: retains the leading ^ on the same long ARN pattern.
Why: as Cause 1, and here the pattern is long enough that a client is especially likely to copy it from the error rather than retype it.
Fix: same formatter; the defect is anchor stripping, not the Arn pattern itself.
Traces: appconfig-list-extension-associations-resource-identifier-pattern-edges#task#2 (cluster also covers task#3).

## Evidence
All four: expected_status 400 == actual_status 400; only $.Message diverges, by exactly the leading '^'.
Causes 1-3: expected "1 validation error detected: Value '<id>' at 'extensionAssociationId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{4,7}"; got "... pattern: ^[a-z0-9]{4,7}".
Cause 4: expected "... at 'resourceIdentifier' ... pattern: arn:(aws[a-zA-Z-]*)?:[a-z]+:((eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\\d{1})?:(\\d{12})?:[a-zA-Z0-9-_/:.]+"; got the same string prefixed with '^'.
Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): Id @pattern ^[a-z0-9]{4,7}$; Arn @pattern ^arn:...+$ — both anchored in the model, both reported unanchored by AWS.

## Steps to Reproduce
1. DeleteExtensionAssociation / GetExtensionAssociation / UpdateExtensionAssociation with ExtensionAssociationId='zq0zq0zq' (8 chars, or containing an uppercase letter) -> inspect the Message's quoted pattern (Causes 1-3).
2. ListExtensionAssociations with ResourceIdentifier='arn:aws:AppConfig:::application/zq0zq0z' (uppercase service part) (Cause 4).
3. Replay the fixtures named under Traces.
