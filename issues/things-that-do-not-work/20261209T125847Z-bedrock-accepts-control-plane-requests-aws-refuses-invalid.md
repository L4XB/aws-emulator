Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-automated-reasoning-policy-update-validation
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-automated-reasoning-policy-update-validation bedrock-foundation-model-reads-and-application-profile-source bedrock-guardrail-own-account-resource-policy
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|UpdateAutomatedReasoningPolicy|4xx->2xx|$.message
Issue-Key: bedrock|UpdateAutomatedReasoningPolicy|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock|UpdateAutomatedReasoningPolicy|4xx->2xx|status
Issue-Key: bedrock|CreateInferenceProfile|4xx->2xx|$.message
Issue-Key: bedrock|CreateInferenceProfile|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock|CreateInferenceProfile|4xx->2xx|status
Issue-Key: bedrock|PutResourcePolicy|4xx->2xx|$.message
Issue-Key: bedrock|PutResourcePolicy|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock|PutResourcePolicy|4xx->2xx|status
Issue-Key: bedrock|GetResourcePolicy|2xx->2xx|$.resourcePolicy
Issue-Commit: f1d60474c2072b61103f7fea6522ffa00e2e9ff0

# bedrock accepts control-plane requests AWS refuses: invalid policy definitions, unknown model sources and malformed resource policies

> _Note: this issue was identified against the code base at commit `f1d60474c2072b61103f7fea6522ffa00e2e9ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAutomatedReasoningPolicy

## Description
Four net-new causes with one shape: a request AWS refuses is accepted with a success status, so the error never reaches the client and (cause 4) the rejected input mutates server state.

Cause 1 of 4 - UpdateAutomatedReasoningPolicy accepts an invalid policyDefinition.
AWS: Smithy UpdateAutomatedReasoningPolicy (PATCH /automated-reasoning-policies/{policyArn}) declares ValidationException (httpError 400); a policyDefinition that is structurally well formed but not a valid policy (e.g. a rule referring to an undeclared variable) is refused 400 with the message "Policy is not valid." — entirely fixed text, with x-amzn-errortype naming the modeled error.
Emulator: 200 with a normal UpdateAutomatedReasoningPolicy body (policyArn/name/definitionHash/updatedAt); no message, no x-amzn-errortype.
Why: the emulator stores a policy AWS would never accept, so every later step (build, test, read-back) runs against a definition that cannot exist on AWS, and a client's validation path is never exercised.
Fix: the UpdateAutomatedReasoningPolicy handler's semantic validation of policyDefinition in the bedrock control-plane crate — refuse with ValidationException 400 and AWS's fixed message before mutating state.
Traces: bedrock-automated-reasoning-policy-update-validation#task#3.

Cause 2 of 4 - CreateInferenceProfile accepts a modelSource naming a model that does not exist.
AWS: Smithy CreateInferenceProfile (POST /inference-profiles, success @http code 201) declares ResourceNotFoundException (httpError 404). When the request's modelSource copyFrom ARN names a foundation model that does not exist, AWS refuses 404 with the message "Model not found." — entirely fixed text.
Emulator: 201 Created with an inference-profile body, i.e. it mints an application inference profile over a non-existent model.
Why: a client's typo or wrong-region model ARN appears to succeed, and the resulting profile is unusable at invoke time rather than being rejected at create time.
Fix: the CreateInferenceProfile handler — resolve modelSource against the foundation-model catalog and raise ResourceNotFoundException 404 when it does not resolve.
Traces: bedrock-foundation-model-reads-and-application-profile-source#task#9.

Cause 3 of 4 - PutResourcePolicy accepts a document that is not a supported policy format.
AWS: Smithy PutResourcePolicy (POST /resource-policy, success @http code 201) declares ValidationException (400). A resourcePolicy document that passes the member's @length/@pattern but is not a supported resource-policy format is refused 400 with the message "The provided policy document does not conform to the supported policy formats. For more information about valid policy document formats, check out the Amazon Bedrock Guardrails documentation" — entirely fixed text.
Emulator: 201 Created; no message, no x-amzn-errortype.
Why: malformed authorization policy is accepted silently, so a client believes it has attached a policy whose contents AWS would have rejected — the worst class of permissiveness because it concerns access control.
Fix: the PutResourcePolicy handler's policy-document validation (structure of Version/Statement/Effect/Principal/Action/Resource) before the document is stored.
Traces: bedrock-guardrail-own-account-resource-policy#task#6.

Cause 4 of 4 - the rejected document overwrites the stored policy, so GetResourcePolicy serves the wrong policy.
AWS: Smithy GetResourcePolicy (GET /resource-policy/{resourceArn}) returns the resourcePolicy document that was last successfully put. Because AWS refuses the malformed put of cause 3, the read returns the previously stored policy, whose Statement grants the actions that policy was created with (recorded: Action ["bedrock:ApplyGuardrail", "bedrock:GetGuardrail"] on the guardrail's ARN).
Emulator: returns a document whose Statement carries the rejected put's action instead (Action ["bedrock:UpdateGuardrail"]) — the failed write took effect.
Why: a read-back shows an authorization policy the service should never have stored; a caller reconciling its intended policy against the service sees the wrong grants, and the previously granted actions silently disappear.
Fix: follows from cause 3 — validate before mutating resource-policy state so a refused PutResourcePolicy leaves the stored document untouched; verify the GetResourcePolicy read path returns the stored document verbatim.
Traces: bedrock-guardrail-own-account-resource-policy#task#7.

Related but not covering: open issue 20261029T172312Z-bedrock-control-plane-is-over-permissive-enforced-guardrail.md reports other over-permissive bedrock control-plane paths (guardrail deletion, unknown model sources for other operations, idempotency-token reuse, guardrail regexes); none of the four steps above are among its replay keys, so they are filed here.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout:

Cause 1 - bedrock-automated-reasoning-policy-update-validation#task#3, UpdateAutomatedReasoningPolicy: expected status 400, actual 200. expected $.message = "Policy is not valid." -> actual absent; expected $headers.x-amzn-errortype present -> actual absent.

Cause 2 - bedrock-foundation-model-reads-and-application-profile-source#task#9, CreateInferenceProfile: expected status 404, actual 201. expected $.message = "Model not found." -> actual absent; expected $headers.x-amzn-errortype present -> actual absent.

Cause 3 - bedrock-guardrail-own-account-resource-policy#task#6, PutResourcePolicy: expected status 400, actual 201. expected $.message = "The provided policy document does not conform to the supported policy formats. For more information about valid policy document formats, check out the Amazon Bedrock Guardrails documentation" -> actual absent; expected $headers.x-amzn-errortype present -> actual absent.

Cause 4 - bedrock-guardrail-own-account-resource-policy#task#7, GetResourcePolicy: 200 expected and actual, body diverges —
  expected $.resourcePolicy = {"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":["bedrock:ApplyGuardrail","bedrock:GetGuardrail"],"Resource":"arn:aws:bedrock:<region>:<account>:guardrail/<id>"}]}
  actual   the same envelope with "Action":["bedrock:UpdateGuardrail"] — the content of the put AWS refused at task#6.

Model citations: Smithy services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice — UpdateAutomatedReasoningPolicy errors ValidationException(400)/ConflictException(400)/ResourceNotFoundException(404); CreateInferenceProfile @http 201 with ResourceNotFoundException(404) and ValidationException(400); PutResourcePolicy @http 201 with ValidationException(400), resourcePolicy @required @length 1..20480; GetResourcePolicy output resourcePolicy. (ARNs, account ids and guardrail ids above are per-environment values, not requirements; the requirements are the statuses, the error codes and the quoted fixed message texts.)

## Steps to Reproduce
1. Clone the repo, boot the emulator built from it, replay simparity-wire-aws-v1.
2. Cause 1: create an automated reasoning policy, then PATCH /automated-reasoning-policies/{policyArn} with a policyDefinition that is not a valid policy; expect 400 ValidationException "Policy is not valid." (fixture bedrock-automated-reasoning-policy-update-validation, step task#3).
3. Cause 2: POST /inference-profiles with modelSource.copyFrom naming a foundation model that does not exist; expect 404 ResourceNotFoundException "Model not found." (fixture bedrock-foundation-model-reads-and-application-profile-source, step task#9).
4. Cause 3: POST /resource-policy for a guardrail ARN with a document that is not a supported policy format; expect 400 ValidationException with AWS's policy-format message (fixture bedrock-guardrail-own-account-resource-policy, step task#6).
5. Cause 4: immediately GET /resource-policy/{resourceArn} and confirm the document returned is still the last successfully stored policy, not the refused one (same fixture, step task#7).
