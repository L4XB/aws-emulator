Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-run-task-started-by-accepts-long-and-mixed-charset-values
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-run-task-started-by-accepts-long-and-mixed-charset-values
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeTasks|2xx->2xx|$.tasks[*].containers[*].imageDigest
Issue-Commit: 7db31c36e4f94fcf5f069032f9ee2bde3f94fc36

# ECS DescribeTasks reports a container imageDigest other than the manifest digest its image pull resolved

> _Note: this issue was identified against the code base at commit `7db31c36e4f94fcf5f069032f9ee2bde3f94fc36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
Cause 1 of 1: a running task's container reports the wrong image manifest digest.

AWS: Smithy com.amazonaws.ecs#Container member `imageDigest` is documented as "The container image manifest digest" (model doc, DescribeTasks output shape Container), i.e. the sha256 digest of the manifest the pull of that container's `image` reference resolved to. It is a property of the image the registry served for that reference, so it is identical for every task that runs the same image reference and it agrees with the digest the registry itself publishes for that reference (ECR `DescribeImages`/`BatchGetImage` imageDigest for the same repository and tag). The model states no further constraint; otherwise recorded behavior only — the recording shows DescribeTasks, for a task whose containers have been pulled and started, reporting a single stable `sha256:<64 hex>` digest for the container's image, the same one across the successive reads of that task in the fixture. HTTP status is 200 in both the recording and the emulator; nothing about the error surface is involved.

Emulator: DescribeTasks answers 200 with the right shape but a different digest for the same container image. At `ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7` (and again at `#task#9`) `$.tasks[0].containers[0].imageDigest` is `sha256:70de3af0e1849182b820aa52a10e3351b049aad7e61d97d2cf27fee3a59c382f` where the recording has `sha256:a46257e06c82ad85242d0d38077d0a52d9896389ca60a1a59d3463db586e5fa4`. The digest the emulator serves is not the digest of the image the reference names: the value a container reports is taken from the image-pull verdict (`ImagePullVerdict::image_digests`, stored on `ContainerRecord::image_digest` and projected by `ContainerRecord::view`), and the digest in that verdict is a sha256 computed over a manifest document the emulator SYNTHESIZES for the release — see the public-gallery mirror's `release_manifest` / `published_image_digest` / `official_image_digest`, and the private-registry equivalent used for a pull-through-cached upstream reference. Any change in which of those paths serves the reference, in the manifest's `org.opencontainers.image.ref.name` annotation (registry alias / repository name / tag), or in the `Entrypoint` the catalogue states for that repository, moves the digest — so the digest tracks the emulator's manifest-synthesis inputs rather than the image identity the reference resolves to. Hypothesis: this fixture's image reference is resolved through a different one of those paths (or with a different ref-name/program in the synthesized manifest) than the one the recorded digest was taken over, which is why only this fixture's tasks disagree.

Why: imageDigest is the one field that tells a client WHICH image bytes a task is actually running, and it is the field clients compare — a deploy gate that reads the digest off a running task and checks it against the digest ECR reports for the tag it asked for, an audit/provenance record that pins what ran, a rollout that decides whether a task is on the new image by digest rather than by tag. Against this emulator that comparison answers "different image" for a task that is in fact running exactly the requested reference, so immutability and provenance checks fail on a correct deployment, and any record of what ran names content that does not exist.

Fix: the image-pull digest derivation behind the ECS launch path and the container record it is stored on — the digest must be the one the registry that served the reference reports for it, so that the value a container reports is identical for every task running that reference and equal to the registry's own digest for the same repository and tag, however the reference was spelled (gallery alias, mirrored registry spelling, or a pull-through cache repository). The ECS side is the container view's `imageDigest`; the value it reports comes from the registry pull it is handed.

Traces: ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7 and #task#9 (DescribeTasks after RunTask, both reads of the running task). Code read while diagnosing: services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/src/state/records.rs lines 44-58 and 131-161 (ContainerRecord::image_digest and its view), the same crate's src/state/image_pull.rs lines 1036-1233 (fetch path and the digest each registry answers), and services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/state/published_images.rs lines 284-391 (the synthesized release manifest the digest is taken over).

Related open issues that do NOT cover this divergence: 20261208T131502Z-cloudwatch-ecr-ecs-2-causes-a-registered-ecs.md (a task definition's container image rewritten to the emulator's loopback registry authority — a neighbouring cause on the same resolution path, filed against a behavioral check, with no replay key for this fixture step) and 20261117T115047Z-ec2-ecr-ecs-ecr-s-imagenotfoundexception-for-a.md (an ECR refusal echoing a placeholder digest). Neither names this DescribeTasks step.

## Evidence
Replay of fixture `ecs-run-task-started-by-accepted` cluster, divergence_key `service=ecs|DescribeTasks|status=200->200|keys=$.tasks[0].containers[0].imageDigest`:

Step ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7 (DescribeTasks), expected status 200, actual status 200:
  $.tasks[0].containers[0].imageDigest: value_mismatch
    expected: 'sha256:a46257e06c82ad85242d0d38077d0a52d9896389ca60a1a59d3463db586e5fa4'
    actual:   'sha256:70de3af0e1849182b820aa52a10e3351b049aad7e61d97d2cf27fee3a59c382f'
Same divergence at ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#9 (affected_count 2, no stub_path, no owned_by).

Every other field of the task and its container matches, including lastStatus, image, runtimeId and the HTTP status — the digest is the only diverging value. The two literal sha256 values above are this fixture's; the requirement is that the reported digest be the manifest digest the registry resolved for the container's image reference (and therefore the same value the registry reports for that repository and tag), not either of these particular strings.

## Steps to Reproduce
1. Replay the wire corpus against the emulator (replay_wire_corpus) and look at fixture `ecs-run-task-started-by-accepts-long-and-mixed-charset-values`.
2. Equivalently, by hand: create a cluster, register a task definition whose container image is one of the public-gallery/official images this emulator holds a release of, and ecs.run_task(... startedBy=<a long, mixed-charset value>).
3. Let the task reach RUNNING (the pull is settled at launch), then ecs.describe_tasks(cluster=C, tasks=[<task arn>]) — steps task#7 and task#9 of the fixture.
4. Read $.tasks[0].containers[0].imageDigest and compare it with the digest the registry reports for the same repository and tag (ecr/ecr-public describe for that reference), which is the digest the recording carries.
Expected: the two agree — DescribeTasks reports the manifest digest the pull resolved (recording: sha256:a46257e0…).
Actual: DescribeTasks reports a different sha256 (sha256:70de3af0…), computed over the emulator's synthesized manifest for the release.
