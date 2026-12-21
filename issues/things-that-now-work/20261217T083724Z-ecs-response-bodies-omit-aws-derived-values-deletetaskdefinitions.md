Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-delete-task-definitions-ten-answered-eleven-rejected-revision-kept
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-delete-task-definitions-ten-answered-eleven-rejected-revision-kept ecs-run-task-started-by-accepts-long-and-mixed-charset-values
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-79d855e7:10"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-79d855e7:2"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-79d855e7:3"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-79d855e7:4"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-79d855e7:5"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-79d855e7:6"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-79d855e7:7"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-79d855e7:8"]
Issue-Key: ecs|DeleteTaskDefinitions|2xx->2xx|$.failures[arn="sim2real-probe-ecs-tdd-79d855e7:9"]
Issue-Key: ecs|DescribeTasks|2xx->2xx|$.tasks[*].containers[*].imageDigest
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 942b98dfc0f40e999d61621659ed6f0246a1311c

# ECS response bodies omit AWS-derived values: DeleteTaskDefinitions failures and DescribeTasks imageDigest

> _Note: this issue was identified against the code base at commit `942b98dfc0f40e999d61621659ed6f0246a1311c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteTaskDefinitions

## Description
TWO net-new ECS causes from the wire replay of this checkout. They are the only two divergence clusters in the corpus that are neither blocked by an unimplemented-operation stub (stub_path empty) nor owned by an open issue's replay key (owned_by empty); the other 64 clusters all carry a non-empty owned_by. Both are body-only divergences on a 200 response: the emulator answers the right status and envelope but omits or invents a member AWS derives from its own state, so a client reading the body is told something untrue.

Cause 1 of 2: DeleteTaskDefinitions reports no per-revision `failures` for requested revisions that no longer exist.
AWS: Smithy com.amazonaws.ecs#DeleteTaskDefinitions — output DeleteTaskDefinitionsResponse { taskDefinitions: TaskDefinitionList, failures: Failures }, where Failures is a list of com.amazonaws.ecs#Failure { arn, reason, detail } documented as 'A failed resource' / 'The reason for the failure'. The operation's own documentation states 'You must deregister a task definition revision before you delete it' and describes revisions leaving the namespace once deleted. Per-resource problems in this operation are NOT a modeled error: the call answers HTTP 200 and reports each unusable identifier under `failures`, which is why DeleteTaskDefinitions' modeled errors (AccessDeniedException, ClientException, InvalidParameterException 400, ServerException 500) are reserved for whole-request faults such as an over-length list. For the per-revision reason text this is recorded behavior only, and the recording shows the fixed text 'The specified task definition does not exist. Specify a valid account, family, revision and try again.' — that whole sentence is fixed; the only variable part of the failure entry is `arn`, which echoes the task-definition identifier EXACTLY as supplied in the request (here the family:revision form, e.g. <family>:<revision>), one entry per such requested revision. No HTTP status or error code diverges in this cause: both sides answer 200.
Emulator: answers 200 with those failure entries absent entirely — the requested revisions that no longer exist produce no `failures` member content at all, so the response presents a batch delete in which nothing failed. In this replay nine requested revisions (:2 through :10 of the fixture's family) were each expected to come back as a Failure with the reason sentence above, and the emulator returned none of them.
Why: `failures` is the ONLY channel this operation has for telling a client which members of the batch it could not act on — the status stays 200 either way. A client that deletes a batch of revisions and checks `failures` to decide what still needs work (cleanup loops, idempotent teardown, 'deregister then delete' reconciliation, CloudFormation-style delete retries) concludes every revision was deleted when none of them were acted on, and so never retries, never reports, and silently leaves state behind. A client that asserts a known-absent revision IS reported as a failure (negative-path tests, drift detection) never sees the failure at all.
Fix: the DeleteTaskDefinitions handler and its response serializer in the ecs service crate — resolve each requested identifier against task-definition state and emit a Failure carrying the request's own identifier string in `arn` plus the fixed reason sentence for every identifier that does not resolve, instead of returning an empty failures list.
Traces: ecs-delete-task-definitions-ten-answered-eleven-rejected-revision-kept#task#5.

Cause 2 of 2: DescribeTasks serves a container imageDigest that is not derived from the container definition's image reference.
AWS: Smithy com.amazonaws.ecs#Container.imageDigest, documented as 'The container image manifest digest.' The model sets no pattern, length or enum on it, so beyond that sentence this is recorded behavior only: the digest is the sha256 manifest digest of the image the container actually ran — a deterministic function of that container definition's `image` reference, identical on every read of the same task and DIFFERENT for genuinely different images. The corpus asserts this member literally, in contrast to the genuinely per-run members of the same response bodies (task and container ARNs, timestamps), which it records as '<shaped-not-asserted>' — so the harness treats the digest as a derived, reproducible value rather than a per-run artifact. Both sides answer HTTP 200; no error code or message is involved.
Emulator: answers 200 with a sha256-shaped digest that does not derive from the image reference — the same value comes back on both reads of the one task (task#7 and task#9, one cluster) and does not correspond to the image the task definition names.
Why: imageDigest is the member a client pins or compares to decide WHICH image build a running task is on — image-drift detection, rollback gating, deployment provenance, and admission checks that compare a running task's digest against the digest pushed to ECR. With a digest that is not a function of the image reference, two tasks on genuinely different images report indistinguishable digests, drift is never detected, a rollback cannot be verified, and a client comparing against the digest it pushed never matches.
Fix: imageDigest derivation in the ecs service crate — the container record written when a task is launched (RunTask/StartTask) and the DescribeTasks serializer that renders Container.imageDigest. Derive it deterministically from the container definition's `image` reference so distinct images yield distinct digests while repeated reads of one task stay stable.
Traces: ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7 (and #task#9, same cluster).

Related: the RESOLVED issue 20261212T170336Z-ecs-describetasks-reports-a-constant-container-imagedigest-unrelated.md described Cause 2 before, but it is closed and this replay still observes the identical emulator digest it recorded, so the cluster is unowned and is re-filed net-new here. The resolved issues 20261025T021305Z-ecs-deletetaskdefinitions-stub.md and 20261102T031439Z-ecs-deletetaskdefinitions-refuses-an-over-length-taskdefinitions-list.md cover DeleteTaskDefinitions' existence and its over-length-list refusal, not its per-revision failures list. No OPEN issue carries either cluster's replay key.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up=true (health 200, data listener accepting), bootstrap_signal=false, 193 fixtures replayed, 2003/2138 steps passed, score 93.7%, 66 divergence clusters. No cluster carries a stub_path; 64 carry a non-empty owned_by. These are the two clusters with owned_by empty.

Cause 1 — ecs-delete-task-definitions-ten-answered-eleven-rejected-revision-kept#task#5, ecs DeleteTaskDefinitions, expected status 200 / actual status 200 (status and envelope agree; only the body diverges):
  divergence_key: service=ecs|DeleteTaskDefinitions|status=200->200|keys=$.failures[arn="<family>:2"] ... $.failures[arn="<family>:10"]
  $.failures[arn="<family>:2"] through $.failures[arn="<family>:10"]: missing — expected, for EACH requested revision that no longer exists, {'arn': '<the identifier exactly as supplied in the request>', 'reason': 'The specified task definition does not exist. Specify a valid account, family, revision and try again.'}; got None (no failures entries at all).
  The family token and the revision numbers in the recording are that run's values filling the template; the requirement is one Failure per non-resolving requested identifier, with `arn` echoing the request's identifier and `reason` being the fixed sentence above verbatim.
  affected (1 step): ecs-delete-task-definitions-ten-answered-eleven-rejected-revision-kept#task#5.

Cause 2 — ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7, ecs DescribeTasks, expected status 200 / actual status 200:
  divergence_key: service=ecs|DescribeTasks|status=200->200|keys=$.tasks[0].containers[0].imageDigest
  $.tasks[0].containers[0].imageDigest: value_mismatch — expected the sha256 manifest digest of the image the container definition names (recorded as sha256:a46257e06c82ad85242d0d38077d0a52d9896389ca60a1a59d3463db586e5fa4), got sha256:70de3af0e1849182b820aa52a10e3351b049aad7e61d97d2cf27fee3a59c382f.
  affected (2 steps, one cluster): ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7 and #task#9 — the SAME emulator digest comes back on both reads, which is what identifies it as a value not derived from the image reference rather than a per-read artifact. Neither hex string is itself the requirement; the requirement is that the digest be a deterministic function of the container definition's `image`.

No HTTP status, error code or error envelope diverged in either cluster; both are body-only on 200 responses.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1 (whole corpus, no arguments).
2. Cause 1: replay fixture ecs-delete-task-definitions-ten-answered-eleven-rejected-revision-kept up to step task#5. The flow registers a batch of revisions of one task-definition family, deregisters them, deletes them with ecs DeleteTaskDefinitions, then at task#5 calls ecs DeleteTaskDefinitions again naming revisions that no longer exist.
3. Read $.failures from the task#5 response: the emulator returns no entries. AWS returns one entry per requested revision, with arn = the identifier as supplied and reason = 'The specified task definition does not exist. Specify a valid account, family, revision and try again.'
4. Equivalent by hand: RegisterTaskDefinition a family, DeregisterTaskDefinition the revision, DeleteTaskDefinitions it, then DeleteTaskDefinitions the SAME identifier again — the second call answers 200 with an empty failures list instead of reporting the identifier as failed.
5. Cause 2: replay fixture ecs-run-task-started-by-accepts-long-and-mixed-charset-values to step task#7 (RegisterTaskDefinition, RunTask, then DescribeTasks) and read $.tasks[0].containers[0].imageDigest — the digest does not correspond to the container definition's image reference. Continue to task#9, which re-reads the same task: the identical digest returns.
6. To see the digest does not vary with the image, run two tasks whose container definitions name different images and compare their imageDigest values.
7. Re-replay ecs-delete-task-definitions-ten-answered-eleven-rejected-revision-kept#task#5 and ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7 (and #task#9) to confirm the fix.
