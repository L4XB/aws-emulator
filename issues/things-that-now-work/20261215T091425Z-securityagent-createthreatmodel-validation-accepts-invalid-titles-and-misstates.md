Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-threat-model-batch-delete
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-threat-model-batch-delete securityagent-threat-model-lifecycle securityagent-threat-model-batch-reads
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|CreateThreatModel|4xx->2xx|$.message
Issue-Key: securityagent|CreateThreatModel|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: securityagent|CreateThreatModel|4xx->2xx|status
Issue-Key: securityagent|CreateThreatModel|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: bd6c859f6de994bb9d4ce07e8aa8b29a1d432cba

# securityagent CreateThreatModel validation accepts invalid titles and misstates the no-input rule

> _Note: this issue was identified against the code base at commit `bd6c859f6de994bb9d4ce07e8aa8b29a1d432cba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateThreatModel

## Description
CreateThreatModel's input validation is incomplete: one rule AWS enforces is not enforced at all (the request is accepted with 200 and a threat model is created), and another is enforced with the wrong message.

Cause 1 of 2: a title that violates the title character/length rule is accepted instead of refused with HTTP 400 ValidationException.
AWS: CreateThreatModel (Smithy: services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json; CreateThreatModelInput.title @required, target String — the model carries no @pattern or @length on it, so the rule itself is recorded behavior only). The recorded response for a title that breaks the rule is HTTP 400 with the x-amzn-errortype header set to the error shape and the body message `Title must start with a letter or number and can only contain letters, numbers, hyphens, underscores, and forward slashes. Maximum 100 characters allowed.` That whole sentence is FIXED text — it interpolates nothing from the request or from state (no title, member name, count or id appears in it), so it is reproduced verbatim. The rule it states is the requirement: the title must begin with a letter or digit, may contain only letters, digits, hyphens, underscores and forward slashes, and is at most 100 characters (a title such as `invoice/export-job` is therefore valid, which the corpus confirms by creating it successfully in a later step).
Emulator: answers HTTP 200 and creates the threat model. `$.message` is missing (expected the sentence above, got None) and the `x-amzn-errortype` header is absent, because no error was produced at all.
Why: a client gets a threat model whose title AWS would never have accepted, so the same code succeeds against the emulator and fails in production with a 400 the caller never exercised; test suites that assert the refusal pass vacuously, and downstream names derived from the title (log groups, report paths) are built from characters the service rejects.
Fix: the CreateThreatModel handler's input validation — the title check belongs beside the existing refusal branches in services/service-com-amazonaws-securityagent-securityagent/src/ops/create_threat_model.rs, emitting the same 400 ValidationException shape the other refusals use. UpdateThreatModel must apply the identical rule if it accepts a title.
Traces: securityagent-threat-model-batch-delete#task#5 (also securityagent-threat-model-lifecycle#task#8).

Cause 2 of 2: the refusal for a request that configures no analysable input states the wrong rule.
AWS: as above; a request naming none of the inputs the analysis can read is refused with HTTP 400 ValidationException whose message is the fixed sentence `At least one of scopeDocs, assets.sourceCode, or assets.integratedRepositories must be provided`. The sentence names the three accepted input paths literally and interpolates nothing. Smithy support: `Assets` is a structure of seven list members (endpoints, actors, documents, sourceCode, integratedRepositories, trustedCaCertificates, clientCertificates), so "assets" is not one input but a bag of several, and only two of its members satisfy the rule.
Emulator: correct status 400 and correct error code, but the message is `At least one of scopeDocs or assets must be provided`, collapsing the three accepted paths into the single word "assets" and thereby stating a rule the service does not have.
Why: a caller parsing or matching the refusal is told any `assets` member (e.g. assets.endpoints or assets.documents) would satisfy the rule; it does not, so the caller retries with a payload AWS still refuses. The predicate behind the message must enforce exactly the rule the corrected sentence states.
Fix: the message constant behind the input-less refusal in the CreateThreatModel handler (the `threat_model_inputs_violation` text passed to `invalid()`), and the predicate that decides which inputs count. NOTE: an open behavioral issue already describes this same message — 20261214T233712Z-securityagent-createthreatmodel-input-less-refusal-states-the-wrong-rule.md — but it carries no wire replay key, so this wire step is filed here and must be re-replayed to confirm the fix.
Traces: securityagent-threat-model-batch-reads#task#3.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 — securityagent-threat-model-batch-delete#task#5, CreateThreatModel (cluster also covers securityagent-threat-model-lifecycle#task#8):
  status: expected 400, got 200
  $.message: missing (expected 'Title must start with a letter or number and can only contain letters, numbers, hyphens, underscores, and forward slashes. Maximum 100 characters allowed.', got None)
  $headers.x-amzn-errortype: missing (expected the error type header, got None)
The entire expected message is fixed text — there is no request- or state-derived substring in it, and no per-run id or timestamp.

Cause 2 — securityagent-threat-model-batch-reads#task#3, CreateThreatModel:
  status 400 -> 400 (correct)
  $.message: value_mismatch (expected 'At least one of scopeDocs, assets.sourceCode, or assets.integratedRepositories must be provided', got 'At least one of scopeDocs or assets must be provided')
Again fully fixed text on both sides; the divergence is the rule the sentence states, not a formatted value.

Smithy citations: CreateThreatModelInput.title @required (no pattern/length modelled -> rule is recorded behavior only); Assets with seven list members endpoints/actors/documents/sourceCode/integratedRepositories/trustedCaCertificates/clientCertificates; the operation declares no per-operation errors, so the 400 ValidationException comes from the service-wide error shape.

## Steps to Reproduce
1. Boot the emulator and point a securityagent client at it.
2. iam.create_role(...) -> role_arn; securityagent.create_agent_space(name=..., awsResources={"iamRoles": [role_arn]}) -> agentSpaceId.
3. securityagent.add_artifact(agentSpaceId=..., artifactContent=b"# notes", artifactType="MD", fileName="scope.md") -> artifactId.
4. Cause 1: securityagent.create_threat_model(agentSpaceId=..., title=<a title that breaks the rule, e.g. one starting with a non-alphanumeric character, containing a space or longer than 100 characters>, serviceRole=role_arn, scopeDocs=[{"artifactId": artifactId}]). The emulator returns 200 and a threatModelId; AWS returns HTTP 400 ValidationException with message 'Title must start with a letter or number and can only contain letters, numbers, hyphens, underscores, and forward slashes. Maximum 100 characters allowed.' and an x-amzn-errortype header.
5. Control: the same call with title 'invoice/export-job' must still succeed (forward slashes are allowed).
6. Cause 2: securityagent.create_threat_model(agentSpaceId=..., title=<valid>, serviceRole=role_arn) with NO scopeDocs and NO assets. Status and code are right; the message reads 'At least one of scopeDocs or assets must be provided' instead of 'At least one of scopeDocs, assets.sourceCode, or assets.integratedRepositories must be provided'. Also verify assets={"endpoints": [...]} alone is still refused with that same sentence.
7. Re-replay securityagent-threat-model-batch-delete#task#5 and securityagent-threat-model-batch-reads#task#3 to confirm both causes are closed.
