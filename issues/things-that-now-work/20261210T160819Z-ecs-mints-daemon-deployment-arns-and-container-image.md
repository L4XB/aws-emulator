Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-daemon-describe-revisions-delete
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-daemon-describe-revisions-delete ecs-run-task-started-by-accepts-long-and-mixed-charset-values
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|CreateDaemon|2xx->2xx|$.deploymentArn
Issue-Key: ecs|DeleteDaemon|2xx->2xx|$.deploymentArn
Issue-Key: ecs|DescribeTasks|2xx->2xx|$.tasks[*].containers[*].imageDigest
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 62346da46d079d16bf592f8c56cc95b44d8cfb44

# ECS mints daemon-deployment ARNs and container image digests that diverge from AWS

> _Note: this issue was identified against the code base at commit `62346da46d079d16bf592f8c56cc95b44d8cfb44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDaemon

## Description
THREE net-new ECS causes found by the wire replay of this checkout. They are bundled because they are all the same class of defect — the emulator synthesizes an identity value (a daemon-deployment ARN id, a container image manifest digest) from an internal counter/constant instead of the identifier AWS returns for that resource — but they are THREE independent root causes and all three must be closed before this issue is submitted.

Cause 1 of 3: CreateDaemon mints a brand-new daemon-deployment ARN instead of returning the deployment the daemon already has.
AWS: Smithy com.amazonaws.ecs#CreateDaemon -> CreateDaemonResponse.deploymentArn (String), alongside daemonArn/status/createdAt; the input models a `clientToken`. The fixture asserts this step's deploymentArn against the deployment ARN the flow is already holding for this daemon (the fixture's expected value is the bound variable `{{deployment_arn}}`, i.e. the ARN an earlier step of the same flow captured for this daemon), so AWS answers this request with the SAME deployment ARN it had already returned for that daemon rather than a second deployment. The emulator does echo a matching daemonArn, so only the deployment identity diverges. Hypothesis: AWS is treating the repeat request as idempotent on `clientToken`/daemon identity and returning the in-flight deployment; the recording states only that the ARN is the one already bound, not the mechanism.
Emulator: answers 200 with a freshly minted deploymentArn of the form arn:aws:ecs:<region>:<account>:daemon-deployment/<clusterName>/<daemonName>/<id>, where <id> is a zero-padded sequential counter rendered in UUID layout (first call gets ...0001-0000-0000-0000-...0001), so the ARN never equals the deployment ARN the flow already holds.
Why: deploymentArn is the client's handle for polling the rollout (DescribeDaemonDeployments, ListDaemonDeployments). A caller that retries CreateDaemon — the normal client-token retry path — is handed a second deployment handle, so it polls a deployment that is not the one actually rolling out, and a retry silently doubles the deployments it believes exist.
Fix: the CreateDaemon handler in the ecs crate and the daemon/daemon-deployment records in its state — resolve an existing in-flight deployment for the daemon (keyed on the request's clientToken / daemon identity) and return its ARN instead of allocating a new deployment on every call.
Traces: ecs-daemon-describe-revisions-delete#task#14.

Cause 2 of 3: daemon-deployment ids are a sequential UUID-shaped counter, not an AWS-form opaque deployment id.
AWS: Smithy com.amazonaws.ecs#DeleteDaemon -> DeleteDaemonResponse.deploymentArn, documented only as an ARN, so recorded behavior only: the last segment of a daemon-deployment ARN is an opaque, service-minted deployment id of ~21 characters drawn from a mixed-case alphanumeric-plus-hyphen alphabet (the recording shows arn:aws:ecs:<region>:<account>:daemon-deployment/<clusterName>/<daemonName>/<21-char opaque id>). The id VALUE in the recording is a per-run token and is not a requirement; the ARN's shape — the id segment's form — is.
Emulator: answers 200 with the same ARN prefix but an id of the form 00000002-0000-0000-0000-000000000002, i.e. a global zero-padded counter formatted to look like a UUID, and it increments across unrelated daemon writes.
Why: anything that parses the ARN's trailing id, matches it against the id form AWS documents, or treats deployment ids as unguessable gets a value AWS would never emit; and because the counter is global, ids are predictable and collide in meaning across daemons rather than identifying one deployment.
Fix: daemon-deployment id minting in the ecs crate's state (the helper CreateDaemon/DeleteDaemon call to allocate a deployment, and the stored deployment record every reader serializes) — generate an opaque id of AWS's form per deployment instead of formatting a counter.
Traces: ecs-daemon-describe-revisions-delete#task#19 (DeleteDaemon).

Cause 3 of 3: DescribeTasks reports a container imageDigest unrelated to the image the task definition names.
AWS: Smithy com.amazonaws.ecs#Container.imageDigest — 'The container image manifest digest.' The model constrains nothing further, so recorded behavior only: the digest is a sha256 manifest digest of the image the container actually ran, so it is a function of that container definition's image reference and is reported identically on every read of that task. The corpus asserts it literally here, unlike the genuinely per-run fields in the same bodies, which it records as '<shaped-not-asserted>'.
Emulator: answers 200 with a different sha256 digest for the same container — the same value on every read and unrelated to the container definition's image reference, i.e. a constant stand-in rather than a digest derived from the image.
Why: imageDigest is what a client pins or compares to decide WHICH image build a running task is on (drift detection, rollback gating, provenance checks). A digest that does not derive from the image reference makes every such comparison answer wrongly, and because it is constant, two tasks running different images report the same digest.
Fix: imageDigest derivation in the ecs crate's task/container record and the DescribeTasks serializer — derive the digest deterministically from the container definition's image reference (so distinct images get distinct digests and re-reads are stable) instead of emitting a fixed constant.
Traces: ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7 (and #task#9, same cluster).

Related: the open issue 20261210T053416Z-ecs-daemon-deployment-and-task-definition-reads-omit.md reports other short/underspecified ECS ARNs and omitted daemon-deployment fields, but it carries none of these three clusters' replay keys, so none of them is covered by it and all three steps must be re-replayed.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 1804/1920 steps passed, 45 divergence clusters. These are the only three clusters that are neither blocked by an unimplemented-operation stub (stub_path empty) nor owned by an open issue's replay key (owned_by empty). All three answered 200 on both sides; only the body diverges.

Cause 1 — ecs-daemon-describe-revisions-delete#task#14, CreateDaemon, expected status 200 / actual 200:
  $.deploymentArn: value_mismatch — expected the deployment ARN already bound by the flow for this daemon (fixture variable {{deployment_arn}}), got a newly minted arn:aws:ecs:us-west-2:<account>:daemon-deployment/<clusterName>/<daemonName>/00000001-0000-0000-0000-000000000001.
  divergence_key: service=ecs|CreateDaemon|status=200->200|keys=$.deploymentArn

Cause 2 — ecs-daemon-describe-revisions-delete#task#19, DeleteDaemon, expected status 200 / actual 200:
  $.deploymentArn: value_mismatch — expected arn:aws:ecs:us-west-2:<account>:daemon-deployment/<clusterName>/<daemonName>/<21-char opaque id> (the recording's id is a per-run token; the id FORM is the requirement), got .../00000002-0000-0000-0000-000000000002.
  divergence_key: service=ecs|DeleteDaemon|status=200->200|keys=$.deploymentArn

Cause 3 — ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7 (also #task#9, same cluster), DescribeTasks, expected status 200 / actual 200:
  $.tasks[0].containers[0].imageDigest: value_mismatch — expected the sha256 manifest digest of the image the container definition names (recorded as sha256:a46257e06c82ad85242d0d38077d0a52d9896389ca60a1a59d3463db586e5fa4), got sha256:70de3af0e1849182b820aa52a10e3351b049aad7e61d97d2cf27fee3a59c382f on both reads — a constant, not a value derived from the image reference.
  divergence_key: service=ecs|DescribeTasks|status=200->200|keys=$.tasks[0].containers[0].imageDigest

No status code or error code diverged in any of the three clusters, and no error message is involved.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1 (the whole corpus, no arguments).
2. Cause 1: replay fixture ecs-daemon-describe-revisions-delete up to step task#14 — a daemon is created in the setup phase and its deploymentArn is bound by the flow; then issue the task#14 ecs CreateDaemon (same daemon identity / clientToken) and compare the returned $.deploymentArn with the bound deployment ARN. The emulator returns a new .../00000001-0000-0000-0000-000000000001 ARN instead.
3. Cause 2: continue the same fixture to step task#19 — ecs DeleteDaemon(daemonArn=<arn>) — and read $.deploymentArn. Check the last ARN segment's FORM: AWS emits a ~21-character opaque mixed-case id, the emulator emits a zero-padded counter in UUID layout.
4. Cause 3: replay fixture ecs-run-task-started-by-accepts-long-and-mixed-charset-values to step task#7 — ecs RunTask then ecs DescribeTasks(cluster=<cluster>, tasks=[<taskArn>]) — and read $.tasks[0].containers[0].imageDigest. It is a fixed sha256 constant unrelated to the container definition's image reference, and step task#9 re-reads the same task and returns the same constant.
5. Re-replay each fixture/step named in the Traces of each cause to confirm the fix.
