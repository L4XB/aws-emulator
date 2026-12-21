Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__bedrock-agentcore-control.harness-bedrock-model-temperature-above-two-rejected bedrock__bedrock-agentcore-control.harness-without-a-model-resolves-to-an-active-bedrock-inference-profile
Issue-Key: bedrock__bedrock-agentcore-control.harness-bedrock-model-temperature-above-two-rejected|run#23|AssertionError|assert message == _EXPECTED_MESSAGE, (
Issue-Key: bedrock__bedrock-agentcore-control.harness-without-a-model-resolves-to-an-active-bedrock-inference-profile|run#19|AssertionError|assert list(model) == ["bedrockModelConfig"], (
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# agentcore-control harness model config: range message formats the bound as an integer and a defaulted model resolves to nothing (2 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEvaluationHarness

## Description
Two net-new root causes on the agentcore-control harness model configuration. Both must be closed before submitting.

Cause 1 of 2: a range-constraint message renders the bound without its fraction.
AWS: a temperature above the modelled maximum is refused with ValidationException "1 validation error detected: Value '<value>' at 'model.bedrockModelConfig.temperature' failed to satisfy constraint: Member must have value less than or equal to 2.0" - fixed text with the offending value from the request and the bound rendered as the modelled floating-point number (2.0).
Emulator: the same message but ending "less than or equal to 2" - the bound is rendered as an integer.
Why: clients matching the validation text, and humans comparing it to the model, see a bound AWS never prints; the same formatter affects every float range constraint in the service.
Fix: the request-validation message formatter's rendering of floating-point range bounds.
Traces: bedrock__bedrock-agentcore-control.harness-bedrock-model-temperature-above-two-rejected

Cause 2 of 2: a harness created without a model resolves to an empty model config.
AWS: when the create omits `model`, the service resolves one and the stored harness reads back with a model config holding exactly bedrockModelConfig (naming an ACTIVE Bedrock inference profile).
Emulator: the assigned model config has no members at all ([]).
Why: a client reading the harness back cannot discover which model will run, and code that switches on the model-config union member crashes on an empty union.
Fix: the harness create handler's model defaulting plus the member it stores/serializes.
Traces: bedrock__bedrock-agentcore-control.harness-without-a-model-resolves-to-an-active-bedrock-inference-profile

## Evidence
Cause 1: expected message "1 validation error detected: Value '2.5' at 'model.bedrockModelConfig.temperature' failed to satisfy constraint: Member must have value less than or equal to 2.0", got the same string ending "... less than or equal to 2".
Cause 2: "the assigned model config has members [], expected only bedrockModelConfig".

## Steps to Reproduce
Cause 1: create a harness with model.bedrockModelConfig.temperature = 2.5 and compare the ValidationException message.
Cause 2: create a harness with no `model` member, then read it back and inspect the stored model configuration union.
