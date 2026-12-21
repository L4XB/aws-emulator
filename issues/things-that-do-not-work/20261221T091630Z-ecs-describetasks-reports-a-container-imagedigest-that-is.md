Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-run-task-started-by-accepts-long-and-mixed-charset-values
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-run-task-started-by-accepts-long-and-mixed-charset-values
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeTasks|2xx->2xx|$.tasks[*].containers[*].imageDigest
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f9268123d337766aee272bc5789959de9b73e21f

# ecs: DescribeTasks reports a container imageDigest that is not the resolved image's manifest digest

> _Note: this issue was identified against the code base at commit `f9268123d337766aee272bc5789959de9b73e21f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
One cause.

Cause 1 of 1: DescribeTasks answers 200 with the right task and the right container, but the container's `imageDigest` is not the manifest digest of the image the task's revision resolved to. Fixture `ecs-run-task-started-by-accepts-long-and-mixed-charset-values`, steps `task#7` and `task#9` (both DescribeTasks reads of the same task).

AWS: Smithy: ECS `Container$imageDigest` - "The container image manifest digest." The value is the content-addressed manifest digest of the image Amazon ECS actually pulled for that container, so it is a property of the RESOLVED IMAGE and not of the run: every task launched from the same resolved image reports the same digest, and the same task reports the same digest on every read. Recorded behavior confirms exactly that - both DescribeTasks reads of the one task in this fixture report one and the same digest, `sha256:` followed by the 64 lowercase hex characters of that image's manifest digest. Nothing about the digest is account-specific, clock-derived or request-specific; it is not a per-run value, which is why the corpus asserts it rather than shaping it out.

Emulator: returns a DIFFERENT digest for the same container of the same task, consistently across both reads. Replay reports `$.tasks[0].containers[0].imageDigest: value_mismatch (expected 'sha256:a46257e06c82ad85242d0d38077d0a52d9896389ca60a1a59d3463db586e5fa4', got 'sha256:70de3af0e1849182b820aa52a10e3351b049aad7e61d97d2cf27fee3a59c382f')`. Status is 200 on both sides and every other member of the task, the container and the surrounding steps matches - `imageDigest` is the only diverging key, so the launch, the placement and the container view are all correct apart from the digest the container record carries. The emulator is deterministic here: it answers the same wrong digest at task#7 and at task#9, so the value is being DERIVED from the wrong input rather than being randomly generated.

Why: `imageDigest` is the field a client uses to establish WHICH image ran. A deployment that pins to a digest, a release gate that compares the running task's digest against the digest the registry reports for the pushed tag, and any provenance or drift check all compare this value to a digest they already hold. Against the emulator every such comparison fails even though the correct image was launched, so the client concludes a task is running an image it never pushed - it rolls back, fails the gate, or reports image drift that does not exist. A client that forwards the digest into an attestation or SBOM record stores an identifier that resolves to no image at all.

Fix: the image-resolution step of the task launch in the ECS service's state - the digest a container record takes when its definition's `image` reference is resolved at launch, which the task's container view (read back by DescribeTasks, and by RunTask/DescribeServices for the same records) then serialises. The stored digest must be the manifest digest of the image the reference resolves to, carried unchanged for the life of the task, rather than a digest computed from some other input (the image reference text, the task or container identity, or the container's own runtime state). Reading it back is correct; only the value written at resolution time is wrong.

Traces: fixture `ecs-run-task-started-by-accepts-long-and-mixed-charset-values`, steps `task#7` and `task#9`, operation DescribeTasks, expected status 200 / actual status 200, diverging key `$.tasks[0].containers[0].imageDigest`. No open issue covers `imageDigest`: the open DescribeTasks issues in this repo (`20261216T161935Z-ecs-events-logs-sqs-a-container-over-its.md` and its four siblings) are all about an OOM-killed container's stop reason, a different field and a different code path.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Fixture: ecs-run-task-started-by-accepts-long-and-mixed-charset-values
Step: task#7 (DescribeTasks), repeated at task#9 (same task, same divergence cluster)
Verdict: mismatch. Expected status 200, actual status 200.

Diverging key - the only one in the cluster:
  $.tasks[0].containers[0].imageDigest: value_mismatch
    expected 'sha256:a46257e06c82ad85242d0d38077d0a52d9896389ca60a1a59d3463db586e5fa4'
    got      'sha256:70de3af0e1849182b820aa52a10e3351b049aad7e61d97d2cf27fee3a59c382f'

Message/shape breakdown: the response shape is correct and so is the status; `imageDigest` is a `sha256:` prefix (fixed text, part of the requirement) followed by the 64-hex-character manifest digest of the resolved image (a value taken from the resolved image, not from the request or the run). The emulator emits a well-formed value of that shape whose digest half does not identify the image that was launched. The divergence reproduces identically at both reads of the same task, so it is not a per-run value, a clock value or a request id.

Model citation: smithy_query(query="doc", shape="Container", member="imageDigest") -> "The container image manifest digest."

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Replay fixture `ecs-run-task-started-by-accepts-long-and-mixed-charset-values` from trace set simparity-wire-aws-v1.
3. Let the fixture register its task definition revision and RunTask a task from it, then let the clock bring the task to RUNNING.
4. At step `task#7`, call DescribeTasks for that task and read `$.tasks[0].containers[0].imageDigest`.
5. Observe a 200 whose `imageDigest` is a `sha256:`-prefixed digest that is not the manifest digest of the image the revision's container definition names; the recorded AWS response reports the resolved image's manifest digest instead.
6. Repeat the read at step `task#9`: the emulator returns the same incorrect digest, confirming the value is derived, not random.
