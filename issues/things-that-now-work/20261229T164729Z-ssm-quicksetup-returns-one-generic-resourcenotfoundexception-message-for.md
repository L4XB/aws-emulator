Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-quicksetup-update-configuration-definition-parameter-key-length
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-quicksetup-update-configuration-definition-parameter-key-length ssm-quicksetup-update-definition-id-pattern-bounds ssm-quicksetup-update-manager-arn-path-shape ssm-quicksetup-update-manager-description-pattern-bounds
Issue-Shape-Id: com.amazonaws.ssmquicksetup#QuickSetup
Issue-Key: ssm-quicksetup|UpdateConfigurationDefinition|4xx->4xx|$.Message
Issue-Key: ssm-quicksetup|UpdateConfigurationManager|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.ssmquicksetup#QuickSetup
Issue-Trace-Services: com.amazonaws.ssmquicksetup#QuickSetup
Issue-Commit: 9beeae5c0cf5d0817f8674491b3ebd1503922019

# ssm-quicksetup returns one generic ResourceNotFoundException message for every operation

> _Note: this issue was identified against the code base at commit `9beeae5c0cf5d0817f8674491b3ebd1503922019`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConfigurationDefinition

## Description
ssm-quicksetup answers a missing resource with the right status (404) and the right error shape (ResourceNotFoundException), but with ONE shared message string for every operation. AWS words this error per operation, and neither wording matches the emulator's. Two causes; a fixer must close both before submitting.

Cause 1 of 2 — UpdateConfigurationDefinition's not-found message does not name the definition it could not find.
AWS: Smithy — UpdateConfigurationDefinition (PUT /configurationDefinition/{ManagerArn}/{Id}) models ResourceNotFoundException with httpError 404 and a single Message member; the wording is recorded behavior only (the model documents the shape as "The resource couldn't be found"). The recording shows Message "Provided quick setup definition id <Id> for a manager arn: <ManagerArn> could not be found." — fixed text "Provided quick setup definition id ", " for a manager arn: " and " could not be found."; the variable parts are the Id and the ManagerArn taken from the request path. AWS names the definition id even when it is the enclosing manager that is absent.
Emulator: answers 404 with Message "Quick setup manager with arn: <ManagerArn> could not be found." — manager-shaped wording that omits the definition id entirely.
Why: the message is the only place the caller learns WHICH of the two path identifiers failed to resolve; a caller given manager-only wording cannot tell a bad Id from a bad ManagerArn, and anything matching AWS's sentence does not match.
Fix: UpdateConfigurationDefinition's handler — build its own ResourceNotFoundException message from both path labels instead of delegating to the shared manager-lookup message.
Traces: ssm-quicksetup-update-configuration-definition-parameter-key-length#task#1, plus ssm-quicksetup-update-definition-id-pattern-bounds#task#2 and #task#4.

Cause 2 of 2 — UpdateConfigurationManager's not-found message uses different wording from AWS's.
AWS: Smithy — UpdateConfigurationManager (PUT /configurationManager/{ManagerArn}) models ResourceNotFoundException with httpError 404; wording is recorded behavior only. The recording shows Message "Configuration manager with specified arn: <ManagerArn> is not found." — fixed text "Configuration manager with specified arn: " and " is not found.", with the ManagerArn from the request path as the only variable part.
Emulator: answers 404 with the same shared string as cause 1, "Quick setup manager with arn: <ManagerArn> could not be found." — different nouns and a different closing clause from AWS's sentence.
Why: callers, logs and test assertions that key on AWS's sentence see text the real service never emits, and the single shared string makes every ssm-quicksetup 404 indistinguishable.
Fix: UpdateConfigurationManager's handler — emit this operation's own ResourceNotFoundException message rather than the crate-wide one.
Traces: ssm-quicksetup-update-manager-arn-path-shape#task#3, plus ssm-quicksetup-update-manager-description-pattern-bounds#task#2 and #task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true, bootstrap_signal=false, 19 mismatched steps of 68). Both clusters report status 404 expected and 404 actual — only the message diverges — and neither carries stub_path or owned_by.

Cause 1 — fixture ssm-quicksetup-update-configuration-definition-parameter-key-length, step task#1, operation UpdateConfigurationDefinition, divergence_key "service=ssm-quicksetup|UpdateConfigurationDefinition|status=404->404|keys=$.Message", affected_count 3 (also ssm-quicksetup-update-definition-id-pattern-bounds#task#2, #task#4). $.Message value_mismatch: expected 'Provided quick setup definition id sim2real-61f834a0 for a manager arn: arn:aws:ssm-quicksetup:us-west-2:000000000000:configuration-manager/7d3b9c1e-4f2a-4e6b-9a8d-0c5f1e2a3b4c could not be found.', got 'Quick setup manager with arn: arn:aws:ssm-quicksetup:us-west-2:000000000000:configuration-manager/7d3b9c1e-4f2a-4e6b-9a8d-0c5f1e2a3b4c could not be found.' (the id and arn shown are this run's values filling the template, not requirements).

Cause 2 — fixture ssm-quicksetup-update-manager-arn-path-shape, step task#3, operation UpdateConfigurationManager, divergence_key "service=ssm-quicksetup|UpdateConfigurationManager|status=404->404|keys=$.Message", affected_count 3 (also ssm-quicksetup-update-manager-description-pattern-bounds#task#2, #task#4). $.Message value_mismatch: expected 'Configuration manager with specified arn: arn:aws:ssm-quicksetup:us-west-2:000000000000:configuration-manager/5b5ce7d6-8242-4369-99cb-b176543f0eb0 is not found.', got 'Quick setup manager with arn: arn:aws:ssm-quicksetup:us-west-2:000000000000:configuration-manager/5b5ce7d6-8242-4369-99cb-b176543f0eb0 could not be found.'

The two emulator messages are byte-identical apart from the ARN, confirming one shared string is serving both operations.

Model evidence (services/service-com-amazonaws-ssmquicksetup-quicksetup/smithy-model/com-amazonaws-ssmquicksetup-quicksetup.json): smithy_query(query="operation", operation="UpdateConfigurationDefinition,UpdateConfigurationManager") -> both bind ResourceNotFoundException (errorKind client, httpError 404); smithy_query(query="shape", shape="ResourceNotFoundException") -> structure with a single Message member and no modelled message template, so the wording is taken from the recordings.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay ssm-quicksetup-update-configuration-definition-parameter-key-length step task#1 — PUT /configurationDefinition/{ManagerArn}/{Id} naming a manager ARN that does not exist; AWS answers 404 with "Provided quick setup definition id <Id> for a manager arn: <ManagerArn> could not be found.", the emulator answers 404 with "Quick setup manager with arn: <ManagerArn> could not be found.". Same divergence on ssm-quicksetup-update-definition-id-pattern-bounds steps task#2 and task#4.
4. Cause 2: replay ssm-quicksetup-update-manager-arn-path-shape step task#3 — PUT /configurationManager/{ManagerArn} for a manager ARN that matches the modelled pattern but does not exist; AWS answers 404 with "Configuration manager with specified arn: <ManagerArn> is not found.", the emulator repeats the same shared manager string. Same divergence on ssm-quicksetup-update-manager-description-pattern-bounds steps task#2 and task#4.
5. Compare the two emulator bodies: they differ only in the ARN, showing one message serves both operations.
