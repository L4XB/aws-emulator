Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-threat-model-job-lifecycle
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-threat-model-job-lifecycle securityagent-threat-lifecycle securityagent-threat-model-job-tasks
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|UpdateThreatModel|4xx->2xx|$.message
Issue-Key: securityagent|UpdateThreatModel|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: securityagent|UpdateThreatModel|4xx->2xx|status
Issue-Key: securityagent|UpdateThreatModel|2xx->2xx|$.agentInstanceId
Issue-Key: securityagent|UpdateThreatModel|2xx->2xx|$.assets.actors
Issue-Key: securityagent|UpdateThreatModel|2xx->2xx|$.assets.allowedDomains
Issue-Key: securityagent|UpdateThreatModel|2xx->2xx|$.assets.clientCertificates
Issue-Key: securityagent|UpdateThreatModel|2xx->2xx|$.assets.documents
Issue-Key: securityagent|UpdateThreatModel|2xx->2xx|$.assets.endpoints
Issue-Key: securityagent|UpdateThreatModel|2xx->2xx|$.assets.excludePaths
Issue-Key: securityagent|UpdateThreatModel|2xx->2xx|$.assets.integratedRepositories
Issue-Key: securityagent|UpdateThreatModel|2xx->2xx|$.assets.sourceCode
Issue-Key: securityagent|UpdateThreatModel|2xx->2xx|$.assets.trustedCaCertificates
Issue-Key: securityagent|UpdateThreatModel|2xx->2xx|$.ownerId
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].scopeDocs[*].purpose
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: ffddfbcc0a4a5d380b93e9daa3401b6e810af242

# securityagent threat-model update path skips serviceRole validation and drops modeled fields

> _Note: this issue was identified against the code base at commit `ffddfbcc0a4a5d380b93e9daa3401b6e810af242`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateThreatModel

## Description
Three distinct defects on the securityagent threat-model update/read path. Each must be closed before this issue is submitted.

Cause 1 of 3: UpdateThreatModel accepts documents without a service role (fixture securityagent-threat-model-job-lifecycle, step task#8)
  AWS: recorded behavior only - UpdateThreatModel declares no operation-specific errors in the model (Smithy: UpdateThreatModel.errors = [], input members `assets` -> Assets and `serviceRole` -> ServiceRole, "ARN of an IAM role that the service can assume to access customer resources"). The recording shows AWS rejecting an UpdateThreatModel whose assets carry documents while no `serviceRole` is set, with HTTP 400, a shaped `x-amzn-errortype` header, and the message `Service role is required when documents are provided`. That message is entirely fixed text - it names no request value, no id and no limit - so it is reproduced verbatim. The service must read the role from the request's `serviceRole`, or, when the request omits it, from the serviceRole already stored on the threat model.
  Emulator: returns HTTP 200 and applies the update. No `x-amzn-errortype` header and no `$.message` are emitted.
  Why: a client learns from AWS that it must attach a service role before the agent can read the documents it pointed at. The emulator lets the misconfigured threat model through, so the error surfaces only later - against a real account the subsequent threat-model job fails to read the documents, and any emulator-based test of the "missing service role" branch passes while the real integration is broken.
  Fix: UpdateThreatModel's input validation in the securityagent service crate - reject with 400 and that error code/message whenever the effective assets contain documents and no serviceRole is in effect. (The open issue `20261214T233712Z-securityagent-updatethreatmodel-stub.md` names UpdateThreatModel as a scaffold stub; this step answers 200, so the handler does run, and that issue does not carry this step's replay key.)
  Traces: securityagent-threat-model-job-lifecycle#task#8.

Cause 2 of 3: UpdateThreatModel's 200 response omits ownerId, agentInstanceId and the empty asset lists (fixture securityagent-threat-model-job-lifecycle, step task#9)
  AWS: recorded behavior only for `ownerId` and `agentInstanceId` - neither is a member of UpdateThreatModelOutput in the on-disk model, but the recorded 200 response carries both: `ownerId` is the account id that owns the threat model, and `agentInstanceId` is the id of the agent instance the threat model is bound to (the `as-...` id created earlier in the same fixture). For `assets`, Smithy: UpdateThreatModel.output.assets -> Assets, whose list members (`endpoints`, `actors`, `documents`, `sourceCode`, `integratedRepositories`, `trustedCaCertificates`, `clientCertificates`) are each serialized as an empty list rather than dropped when the threat model has none; the recording additionally carries `excludePaths` and `allowedDomains` under `assets`.
  Emulator: returns HTTP 200 with `$.ownerId` absent, `$.agentInstanceId` absent, and every `$.assets.<list>` member absent.
  Why: a client that reads the owning account or the bound agent instance off the update response gets null and cannot build the threat model's ARN or correlate it to its agent instance; a client that iterates `assets.documents` to show what the model covers dereferences a null list instead of an empty one.
  Fix: the UpdateThreatModel response serializer / the shared threat-model projection in the securityagent service crate. The open issue `20261215T091425Z-securityagent-threat-model-responses-omit-ownerid-agentinstanceid-scopedocs.md` describes the same omission on CreateThreatModel and BatchGetThreatModels and carries those steps' replay keys; it does not carry UpdateThreatModel's, so this cause is net-new and must be closed here.
  Traces: securityagent-threat-model-job-lifecycle#task#9.

Cause 3 of 3: BatchGetThreatModelJobs drops scopeDocs[].purpose (fixture securityagent-threat-lifecycle, step setup#9)
  AWS: recorded behavior only - Smithy: BatchGetThreatModelJobs.output.threatModelJobs -> ThreatModelJobList, ThreatModelJob.scopeDocs -> DocumentList of DocumentInfo. `purpose` is not a modeled member of DocumentInfo, but the recorded 200 response carries a `purpose` on each scopeDocs entry; where the create/update request did not set one, the service fills it with its fixed server-side default string `TEMP_DEFAULT_VALUE`. The per-entry value otherwise comes from the request's scopeDocs entry.
  Emulator: returns HTTP 200 with `$.threatModelJobs[0].scopeDocs[0].purpose` absent.
  Why: a client reading back a job's scope documents to show why each document is in scope gets null for every entry, and a client that round-trips the job's scopeDocs into a later request silently drops the purpose it was given.
  Fix: the ThreatModelJob/DocumentInfo projection used by the BatchGetThreatModelJobs handler - carry `purpose` on each scopeDocs entry, defaulting it to the service default when the stored document has none.
  Traces: securityagent-threat-lifecycle#setup#9 (cluster also covers securityagent-threat-model-job-tasks#task#9).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator.

Cause 1 - UpdateThreatModel, securityagent-threat-model-job-lifecycle#task#8: expected status 400, actual 200. Diff: `status: expected 400, got 200`; `$.message: missing (expected 'Service role is required when documents are provided', got None)`; `$headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)`. 1 step affected, stub_path empty, owned_by empty.

Cause 2 - UpdateThreatModel, securityagent-threat-model-job-lifecycle#task#9: expected 200, actual 200. Diff: `$.ownerId: missing (expected '000000000000', got None)`; `$.assets.endpoints|actors|documents|sourceCode|integratedRepositories|excludePaths|allowedDomains|trustedCaCertificates|clientCertificates: missing (expected [], got None)`; `$.agentInstanceId: missing (expected 'as-40233d87-e2f7-41c4-8803-774a7ab2d90b', got None)`. The account id and the as-... id are this run's values filling the template; the requirement is that the members are present and carry the owning account and the bound agent instance.

Cause 3 - BatchGetThreatModelJobs, securityagent-threat-lifecycle#setup#9: expected 200, actual 200. Diff: `$.threatModelJobs[0].scopeDocs[0].purpose: missing (expected 'TEMP_DEFAULT_VALUE', got None)`. 2 steps affected, owned_by empty.

Model evidence: smithy_query operation UpdateThreatModel -> input {threatModelId*, agentSpaceId*, title, description, assets, scopeDocs, serviceRole, logConfig, reportDestination}, errors []; shape ServiceRole -> "ARN of an IAM role that the service can assume to access customer resources"; shape Assets -> seven list members; shape DocumentInfo -> {s3Location, artifactId, integratedDocument} (no `purpose`), hence the "recorded behavior only" label on purpose/ownerId/agentInstanceId.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `securityagent-threat-model-job-lifecycle`.
2. Step task#8 calls POST /UpdateThreatModel with assets.documents set and no serviceRole in effect; observe HTTP 200 instead of HTTP 400 with x-amzn-errortype and message `Service role is required when documents are provided`.
3. Step task#9 calls POST /UpdateThreatModel on the same threat model; observe the 200 body omits `ownerId`, `agentInstanceId` and every `assets.<list>` member.
4. Replay fixture `securityagent-threat-lifecycle`; step setup#9 calls POST /BatchGetThreatModelJobs and the 200 body omits `threatModelJobs[0].scopeDocs[0].purpose`.
5. Compare each against the recorded AWS responses.
