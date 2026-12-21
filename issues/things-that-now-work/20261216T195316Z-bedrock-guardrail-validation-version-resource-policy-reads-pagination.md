Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.create-guardrail-standard-grounding-tier-without-cross-region-rejected bedrock.create-guardrail-standard-grounding-tier-without-profile-rejected bedrock.guardrail-standard-content-tier-without-cross-region-rejected bedrock.guardrail-standard-topic-tier-without-cross-region-rejected bedrock.update-guardrail-to-standard-grounding-tier-without-cross-region-rejected bedrock.create-guardrail-prompt-attack-output-strength-above-none-rejected bedrock.prompt-attack-filter-with-output-strength-rejected bedrock.create-guardrail-prompt-attack-without-input-strength-rejected bedrock.prompt-optimization-job-without-output-config-rejected bedrock.create-guardrail-prompt-attack-input-strength-outside-enum-rejected bedrock.guardrail-topic-sixth-example-phrase-rejected bedrock.guardrail-version-description-kept-per-version bedrock.delete-guardrail-unpublished-version-rejected bedrock.resource-policy-of-deleted-guardrail-not-found-rejected bedrock.automated-reasoning-policy-list-unissued-token-rejected bedrock.list-guardrails-unissued-next-token-rejected bedrock.list-inference-profiles-forged-next-token-rejected bedrock.list-prompt-routers-unissued-next-token-rejected bedrock.get-foundation-model-with-unknown-project-rejected
Issue-Key: bedrock.create-guardrail-standard-grounding-tier-without-cross-region-rejected|_refusal#9|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {result!r}")
Issue-Key: bedrock.create-guardrail-standard-grounding-tier-without-profile-rejected|run#4|AssertionError|raise AssertionError(f"STANDARD tier with no profile created {unexpected['guardrailId']!r}")
Issue-Key: bedrock.guardrail-standard-content-tier-without-cross-region-rejected|_refused#11|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {out!r}")
Issue-Key: bedrock.guardrail-standard-topic-tier-without-cross-region-rejected|_expect_refusal#12|AssertionError|raise AssertionError(f"the call should have been refused, AWS answered {answer!r}")
Issue-Key: bedrock.update-guardrail-to-standard-grounding-tier-without-cross-region-rejected|_refused#11|AssertionError|raise AssertionError(f"the update was expected to be refused but succeeded: {answer!r}")
Issue-Key: bedrock.create-guardrail-prompt-attack-output-strength-above-none-rejected|run#4|AssertionError|raise AssertionError(
Issue-Key: bedrock.prompt-attack-filter-with-output-strength-rejected|_refusal#7|AssertionError|raise AssertionError(f"the request was expected to be refused, but it returned {answer!r}")
Issue-Key: bedrock.create-guardrail-prompt-attack-without-input-strength-rejected|run#8|AssertionError|assert got == ("ValidationException", expected), f"omitting inputStrength gave {got!r}"
Issue-Key: bedrock.prompt-optimization-job-without-output-config-rejected|run#11|AssertionError|assert got == expected, (
Issue-Key: bedrock.create-guardrail-prompt-attack-input-strength-outside-enum-rejected|run#7|AssertionError|assert (code, message) == ("ValidationException", expected), (
Issue-Key: bedrock.guardrail-topic-sixth-example-phrase-rejected|run#14|AssertionError|assert refused[2] == _OVER_LIMIT, f"six phrases on create gave the message {refused[2]!r}"
Issue-Key: bedrock.guardrail-version-description-kept-per-version|run#14|AssertionError|assert got == want, f"GetGuardrail descriptions {got!r}, expected {want!r}"
Issue-Key: bedrock.delete-guardrail-unpublished-version-rejected|run#10|AssertionError|assert got == want, f"deleting never-published version 2 gave {got!r}, expected {want!r}"
Issue-Key: bedrock.resource-policy-of-deleted-guardrail-not-found-rejected|run#19|AssertionError|assert got == expected, f"GetResourcePolicy on the deleted guardrail gave {got!r}, expected {expected!r}"
Issue-Key: bedrock.automated-reasoning-policy-list-unissued-token-rejected|run#10|AssertionError|assert got == ("ValidationException", "This pagination token is invalid."), (
Issue-Key: bedrock.list-guardrails-unissued-next-token-rejected|run#6|AssertionError|assert (code, message) == ("ValidationException", "This pagination token is invalid."), (
Issue-Key: bedrock.list-inference-profiles-forged-next-token-rejected|run#18|AssertionError|assert got == want, f"a forged nextToken gave {got!r}, expected {want!r}"
Issue-Key: bedrock.list-prompt-routers-unissued-next-token-rejected|run#16|AssertionError|assert got == expected, f"an unissued token answered {got!r}"
Issue-Key: bedrock.get-foundation-model-with-unknown-project-rejected|_refused#5|AssertionError|raise AssertionError(f"the read was expected to be refused, got {answer!r}")
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Bedrock guardrail validation, version/resource-policy reads, pagination tokens and project scoping diverge (10 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGuardrail

## Description
Ten net-new root causes in the Bedrock control plane, all grounded in failing behavioral checks. A fixer must close all ten before submitting.

Cause 1 of 10: a STANDARD policy tier is accepted without cross-Region inference.
AWS: CreateGuardrail/UpdateGuardrail with contentPolicyConfig.tierConfig, topicPolicyConfig.tierConfig or contextualGroundingPolicyConfig.tierConfig set to STANDARD and no crossRegionConfig.guardrailProfileIdentifier is refused with ValidationException and the message "Can't configure guardrail policy tier. Enable cross-Region inference for your guardrail to use Standard tier. For more information, see the Amazon Bedrock documentation." (fixed text; no variable parts). The refused name must not appear in ListGuardrails.
Emulator: HTTP 202 with a guardrailId/guardrailArn/version DRAFT for every one of those requests, and the same on UpdateGuardrail.
Why: a client that relies on AWS refusing STANDARD-without-profile ships a guardrail that real AWS will not create, and discovers it only in production.
Fix: CreateGuardrail/UpdateGuardrail request validation (tier vs crossRegionConfig).
Traces: bedrock.create-guardrail-standard-grounding-tier-without-cross-region-rejected, bedrock.create-guardrail-standard-grounding-tier-without-profile-rejected, bedrock.guardrail-standard-content-tier-without-cross-region-rejected, bedrock.guardrail-standard-topic-tier-without-cross-region-rejected, bedrock.update-guardrail-to-standard-grounding-tier-without-cross-region-rejected

Cause 2 of 10: a PROMPT_ATTACK content filter with an outputStrength above NONE is accepted.
AWS: in contentPolicyConfig.filtersConfig, a filter of type PROMPT_ATTACK must carry outputStrength NONE; any other value is refused with ValidationException and no guardrail is created (recorded behavior only - the recording shows a refusal; Smithy: GuardrailContentFilterConfig.outputStrength is required, enum GuardrailFilterStrength [NONE, LOW, MEDIUM, HIGH], so the restriction is semantic, not modelled).
Emulator: HTTP 202 with a guardrailId for PROMPT_ATTACK + outputStrength LOW.
Why: a guardrail configuration the service rejects is silently created, so the client's filter set differs from what AWS would hold.
Fix: CreateGuardrail validation of contentPolicyConfig filters.
Traces: bedrock.create-guardrail-prompt-attack-output-strength-above-none-rejected, bedrock.prompt-attack-filter-with-output-strength-rejected

Cause 3 of 10: null-member validation messages carry an extra "null".
AWS: a missing required member is reported as "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must not be null" - fixed text with the member path taken from the request.
Emulator: "1 validation error detected: Value null at '<memberPath>' failed to satisfy constraint: Member must not be null" (observed for contentPolicyConfig.filtersConfig.1.member.inputStrength and for outputConfig).
Why: clients that match on the validation text (log scrapers, retry classifiers, assertions) see a message AWS never emits.
Fix: the shared request-validation message formatter.
Traces: bedrock.create-guardrail-prompt-attack-without-input-strength-rejected, bedrock.prompt-optimization-job-without-output-config-rejected

Cause 4 of 10: enum-constraint messages list the enum in declaration order.
AWS: "1 validation error detected: Value at 'contentPolicyConfig.filtersConfig.1.member.inputStrength' failed to satisfy constraint: Member must satisfy enum value set: [HIGH, LOW, MEDIUM, NONE]" - the value set is rendered sorted ascending, not in model order.
Emulator: "... Member must satisfy enum value set: [NONE, LOW, MEDIUM, HIGH]" (Smithy GuardrailFilterStrength declaration order).
Why: the same message-matching breakage as cause 3, for every enum member in the service.
Fix: the shared request-validation message formatter (enum value-set rendering).
Traces: bedrock.create-guardrail-prompt-attack-input-strength-outside-enum-rejected

Cause 5 of 10: the topic example-phrase quota is reported as a Smithy length constraint.
AWS: a topicsConfig entry with six example phrases is refused with ValidationException and the message "Number of examples in topic policy exceeds quota limit." (fixed text, no variable parts).
Emulator: "1 validation error detected: Value at 'topicPolicyConfig.topicsConfig.1.member.examples' failed to satisfy constraint: Member must have length less than or equal to 5" (Smithy: GuardrailTopicExamples @length max 5).
Why: the refusal is correct but unrecognisable; clients keying on the quota message cannot tell a quota breach from a shape error.
Fix: CreateGuardrail/UpdateGuardrail topic-policy validation.
Traces: bedrock.guardrail-topic-sixth-example-phrase-rejected

Cause 6 of 10: a published guardrail version inherits the DRAFT description.
AWS: CreateGuardrailVersion stores the description given on that call (or none); GetGuardrail on the version reads back that per-version description, and later edits to DRAFT do not reach it.
Emulator: GetGuardrail on a version published without a description returns the DRAFT's current description (observed {'DRAFT': <draft text>, '1': <v1 text>, '2': <draft text>} where AWS held {'DRAFT': <draft text>, '1': <v1 text>, '2': None}).
Why: a client reading a pinned version sees a description that belongs to the working copy, so version metadata is not immutable as AWS guarantees.
Fix: guardrail version state (snapshot of the version's own description).
Traces: bedrock.guardrail-version-description-kept-per-version

Cause 7 of 10: DeleteGuardrail on a never-published version blames the guardrail.
AWS: ResourceNotFoundException with "This guardrail version does not exist." when guardrailVersion names a version that was never published on an existing guardrail.
Emulator: ResourceNotFoundException with "This guardrail does not exist."
Why: a client cannot distinguish a deleted guardrail from a bad version and may re-create the guardrail unnecessarily.
Fix: DeleteGuardrail lookup/error selection.
Traces: bedrock.delete-guardrail-unpublished-version-rejected

Cause 8 of 10: GetResourcePolicy on a deleted guardrail returns the generic ARN message.
AWS: ResourceNotFoundException with "This guardrail does not exist."
Emulator: ResourceNotFoundException with "The specified resource Amazon Resource Name (ARN) was not found. Check the Amazon Resource Name (ARN) and try your request again."
Why: callers matching the guardrail-specific text treat the resource as present-but-unauthorised.
Fix: GetResourcePolicy handler error mapping for guardrail ARNs.
Traces: bedrock.resource-policy-of-deleted-guardrail-not-found-rejected

Cause 9 of 10: every list operation rejects an unissued nextToken with one generic message.
AWS: the invalid-token text is per API - ListAutomatedReasoningPolicies and ListGuardrails answer ValidationException "This pagination token is invalid.", ListInferenceProfiles answers "The provided next token is invalid", ListPromptRouters answers "The request contains an invalid next token". All are fixed text with no variable parts, and the refusal must leave a legitimately issued token usable.
Emulator: all four answer ValidationException "nextToken is not a pagination token this service issued".
Why: paginating clients that classify token errors by message cannot recognise the refusal on any Bedrock list API.
Fix: the pagination-token validation shared by the list handlers (per-operation message).
Traces: bedrock.automated-reasoning-policy-list-unissued-token-rejected, bedrock.list-guardrails-unissued-next-token-rejected, bedrock.list-inference-profiles-forged-next-token-rejected, bedrock.list-prompt-routers-unissued-next-token-rejected

Cause 10 of 10: project-scoped reads ignore projectIdentifier.
AWS: GetFoundationModel with a well-formed projectIdentifier the caller never created is refused with ValidationException "The requested project was not found.", and GetProject on the same id with ResourceNotFoundException "The requested project was not found." (fixed text; the project id is only in the request). GetFoundationModel with projectIdentifier "default" succeeds.
Emulator: HTTP 200 with the full modelDetails for the unknown project id - the scope is not consulted.
Why: a client can read catalogue data through a project it does not own, so project isolation is unverifiable.
Fix: GetFoundationModel handler (project scope resolution) and GetProject lookup.
Traces: bedrock.get-foundation-model-with-unknown-project-rejected

## Evidence
Cause 1: create-guardrail-standard-grounding-tier-without-profile-rejected - "STANDARD tier with no profile created '0000011a54s8'"; create-guardrail-standard-grounding-tier-without-cross-region-rejected - HTTP 202 guardrailId 0000022glbdw; guardrail-standard-content-tier-without-cross-region-rejected - HTTP 202 guardrailId 000002diz5wq; guardrail-standard-topic-tier-without-cross-region-rejected - HTTP 202 guardrailId 0000021yo0vz; update-guardrail-to-standard-grounding-tier-without-cross-region-rejected - HTTP 202 updatedAt returned. Expected ('ValidationException', "Can't configure guardrail policy tier. Enable cross-Region inference for your guardrail to use Standard tier. For more information, see the Amazon Bedrock documentation.").
Cause 2: create-guardrail-prompt-attack-output-strength-above-none-rejected - "outputStrength LOW on PROMPT_ATTACK was accepted" (HTTP 202, guardrailId 000001bvoqif); prompt-attack-filter-with-output-strength-rejected - HTTP 202 guardrailId 000001a6egx8.
Cause 3: got "1 validation error detected: Value null at 'contentPolicyConfig.filtersConfig.1.member.inputStrength' failed to satisfy constraint: Member must not be null" and "Value null at 'outputConfig' ..."; expected the same strings without "null" after "Value".
Cause 4: got "... enum value set: [NONE, LOW, MEDIUM, HIGH]", expected "... enum value set: [HIGH, LOW, MEDIUM, NONE]".
Cause 5: got "1 validation error detected: Value at 'topicPolicyConfig.topicsConfig.1.member.examples' failed to satisfy constraint: Member must have length less than or equal to 5", expected "Number of examples in topic policy exceeds quota limit."
Cause 6: GetGuardrail descriptions {'DRAFT': 'working copy for the kiosk', '1': 'kiosk release one', '2': 'working copy for the kiosk'}, expected {'DRAFT': 'working copy for the kiosk', '1': 'kiosk release one', '2': None}.
Cause 7: got ('ResourceNotFoundException', 'This guardrail does not exist.'), expected ('ResourceNotFoundException', 'This guardrail version does not exist.').
Cause 8: got ('ResourceNotFoundException', 'The specified resource Amazon Resource Name (ARN) was not found. Check the Amazon Resource Name (ARN) and try your request again.'), expected ('ResourceNotFoundException', 'This guardrail does not exist.').
Cause 9: all four lists answered ('ValidationException', 'nextToken is not a pagination token this service issued'); expected 'This pagination token is invalid.' (policies, guardrails), 'The provided next token is invalid' (inference profiles), 'The request contains an invalid next token' (prompt routers).
Cause 10: GetFoundationModel(projectIdentifier='proj_<uuid4hex>') returned HTTP 200 with modelDetails for amazon.nova-lite-v1:0; expected ('ValidationException', 'The requested project was not found.').

## Steps to Reproduce
Cause 1: CreateGuardrail with contextualGroundingPolicyConfig/contentPolicyConfig/topicPolicyConfig tierConfig={'tierName':'STANDARD'} and no crossRegionConfig; repeat as UpdateGuardrail on a guardrail created in CLASSIC tier.
Cause 2: CreateGuardrail with contentPolicyConfig.filtersConfig containing {'type':'PROMPT_ATTACK','inputStrength':'HIGH','outputStrength':'LOW'}.
Cause 3: CreateGuardrail with a PROMPT_ATTACK filter and no inputStrength; CreateAdvancedPromptOptimizationJob with no outputConfig.
Cause 4: CreateGuardrail with inputStrength 'EXTREME'.
Cause 5: CreateGuardrail with a topicsConfig entry carrying six examples.
Cause 6: CreateGuardrail with a description, CreateGuardrailVersion with a description, UpdateGuardrail changing the DRAFT description, CreateGuardrailVersion again with NO description, then GetGuardrail at DRAFT, 1 and 2.
Cause 7: CreateGuardrail, publish version 1, then DeleteGuardrail(guardrailIdentifier=<arn>, guardrailVersion='2').
Cause 8: CreateGuardrail, DeleteGuardrail, then GetResourcePolicy(resourceArn=<guardrail arn>).
Cause 9: call ListAutomatedReasoningPolicies / ListGuardrails / ListInferenceProfiles / ListPromptRouters with a base64 nextToken the service never issued.
Cause 10: GetFoundationModel(modelIdentifier='amazon.nova-lite-v1:0', projectIdentifier='proj_<random hex>') and GetProject(projectIdentifier=<same>).
