Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge bedrock-agentcore-control-gateway-rate-limit-get-id-length-edge bedrock-agentcore-control-gateway-rate-limit-update-length-edges configuration-bundle-get-branch-name-length-bound bedrock-agentcore-control-dataset-create-schema-type-enum-edge payment-manager-create-authorizer-type-enum-edge
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|DeleteGatewayRateLimit|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetGatewayRateLimit|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateGatewayRateLimit|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetConfigurationBundle|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreateDataset|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreatePaymentManager|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# ValidationException orders multiple errors and enum value sets differently from AWS

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGatewayRateLimit

## Description
Two ordering rules in the emulator's ValidationException message formatter disagree with AWS: (a) when one member violates several constraints, AWS lists the PATTERN clause before the LENGTH clause, while the emulator lists length first; (b) the enum value set AWS prints is the modelled declaration order, while the emulator prints its own (sorted or hash) order. Status 400 and error code ValidationException are correct in all 6 causes; only $.message ordering diverges. 6 causes, one formatter.

Cause 1 of 6 - DeleteGatewayRateLimit, rateLimitId violating both pattern and length.
AWS: Smithy: DeleteGatewayRateLimit.rateLimitId @length max 64 and @pattern [a-zA-Z0-9][a-zA-Z0-9\\-_\\.]{0,62}[a-zA-Z0-9]; error ValidationException (400). Recorded message: "2 validation errors detected: Value '<id>' at 'rateLimitId' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>; Value '<id>' at 'rateLimitId' failed to satisfy constraint: Member must have length less than or equal to 64". Fixed text is the two clauses joined by "; " with the count prefix; the variable parts are the rejected id (from the request), the member path, the pattern and the bound (from the model). The requirement here is the ORDER: pattern clause first, length clause second.
Emulator: emits the same two clauses with length first and pattern second.
Why: a client comparing or hashing the validation message, or reading only the first clause, gets a different diagnosis from AWS's.
Fix: the multi-error ordering in the request-validation message formatter (emit constraint clauses in AWS's order, not in the order the checks run).
Traces: bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge#task#1.

Cause 2 of 6 - GetGatewayRateLimit, same rateLimitId double violation, same inverted clause order.
AWS: as cause 1, for GetGatewayRateLimit.rateLimitId.
Emulator: length clause before pattern clause.
Why: as cause 1.
Fix: as cause 1.
Traces: bedrock-agentcore-control-gateway-rate-limit-get-id-length-edge#task#1.

Cause 3 of 6 - UpdateGatewayRateLimit, same rateLimitId double violation, same inverted clause order.
AWS: as cause 1, for UpdateGatewayRateLimit.rateLimitId.
Emulator: length clause before pattern clause.
Why: as cause 1.
Fix: as cause 1.
Traces: bedrock-agentcore-control-gateway-rate-limit-update-length-edges#task#1.

Cause 4 of 6 - GetConfigurationBundle, branchName violating both pattern and length.
AWS: Smithy: GetConfigurationBundle.branchName @length max 128 and @pattern [a-zA-Z][a-zA-Z0-9_/-]{0,127}; ValidationException (400). Recorded message "2 validation errors detected: Value at 'branchName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_/-]{0,127}; Value at 'branchName' failed to satisfy constraint: Member must have length less than or equal to 128" - pattern clause first.
Emulator: length clause first.
Why: as cause 1.
Fix: as cause 1.
Traces: configuration-bundle-get-branch-name-length-bound#task#3.

Cause 5 of 6 - CreateDataset, schemaType outside the modeled enum.
AWS: Smithy: CreateDataset.schemaType targets DatasetSchemaType. Recorded message prints the value set as "[AGENTCORE_EVALUATION_SIMULATED_V1, AGENTCORE_EVALUATION_PREDEFINED_V1, THIRD_PARTY_EVALUATION_V1]". The set contents are the modeled values; their ORDER in the message is the requirement.
Emulator: prints "[AGENTCORE_EVALUATION_PREDEFINED_V1, AGENTCORE_EVALUATION_SIMULATED_V1, THIRD_PARTY_EVALUATION_V1]" - re-sorted.
Why: as cause 1; a client that echoes the allowed-value list to a user shows a different list order from AWS.
Fix: the enum-constraint branch of the formatter - render the value set in model declaration order instead of sorting it.
Traces: bedrock-agentcore-control-dataset-create-schema-type-enum-edge#task#1.

Cause 6 of 6 - CreatePaymentManager, authorizerType outside the modeled enum.
AWS: recorded message "1 validation error detected: Value 'API_KEY' at 'authorizerType' failed to satisfy constraint: Member must satisfy enum value set: [AWS_IAM, CUSTOM_JWT]".
Emulator: same clause but value set rendered "[CUSTOM_JWT, AWS_IAM]".
Why: as cause 5.
Fix: as cause 5.
Traces: payment-manager-create-authorizer-type-enum-edge#task#1 (also task#2).

## Evidence
Cause 1 - DeleteGatewayRateLimit, bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge#task#1: expected "2 validation errors detected: Value 'r0123...abcdeq' at 'rateLimitId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9\\-_\\.]{0,62}[a-zA-Z0-9]; Value 'r0123...abcdeq' at 'rateLimitId' failed to satisfy constraint: Member must have length less than or equal to 64"; actual has the two clauses in the reverse order (length first).
Cause 2 - GetGatewayRateLimit, bedrock-agentcore-control-gateway-rate-limit-get-id-length-edge#task#1: identical inversion.
Cause 3 - UpdateGatewayRateLimit, bedrock-agentcore-control-gateway-rate-limit-update-length-edges#task#1: identical inversion.
Cause 4 - GetConfigurationBundle, configuration-bundle-get-branch-name-length-bound#task#3: expected pattern clause then length clause for 'branchName'; actual length clause then pattern clause.
Cause 5 - CreateDataset, bedrock-agentcore-control-dataset-create-schema-type-enum-edge#task#1: expected enum set "[AGENTCORE_EVALUATION_SIMULATED_V1, AGENTCORE_EVALUATION_PREDEFINED_V1, THIRD_PARTY_EVALUATION_V1]"; actual "[AGENTCORE_EVALUATION_PREDEFINED_V1, AGENTCORE_EVALUATION_SIMULATED_V1, THIRD_PARTY_EVALUATION_V1]".
Cause 6 - CreatePaymentManager, payment-manager-create-authorizer-type-enum-edge#task#1: expected "...enum value set: [AWS_IAM, CUSTOM_JWT]"; actual "...enum value set: [CUSTOM_JWT, AWS_IAM]".
All six return the correct 400 / ValidationException; only $.message ordering diverges.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Causes 1-3: call Delete/Get/UpdateGatewayRateLimit with a 65-character rateLimitId whose last character also breaks the pattern; read $.message and compare clause order.
3. Cause 4: GetConfigurationBundle with a branchName that is both over 128 chars and pattern-invalid.
4. Cause 5: CreateDataset with an unmodelled schemaType.
5. Cause 6: CreatePaymentManager with authorizerType=API_KEY.
Compare $.message to the recorded expectation character for character.
