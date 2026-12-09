Issue-Source: trace-sweep-divergence
Issue-Trace: lambdamicrovms-customer-image-lifecycle
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambdamicrovms-customer-image-lifecycle
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|CreateMicrovmImage|2xx->2xx|$.baseImageVersion
Issue-Key: lambda-microvms|GetMicrovmImageVersion|2xx->2xx|$.baseImageVersion
Issue-Key: lambda-microvms|ListMicrovmImageVersions|2xx->2xx|$.items[*].baseImageVersion
Issue-Commit: 5677666b4930a6173fc4a16f59759b9cf9140dcd

# MicroVM image base-image pedigree resolves to a stale base-image release label (baseImageVersion)

> _Note: this issue was identified against the code base at commit `5677666b4930a6173fc4a16f59759b9cf9140dcd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMicrovmImage

## Description
Shared fault: the base-image PEDIGREE this service resolves for a MicroVM image version — the `baseImageVersion` label it records when the create does not pin one — is one release behind what AWS reports. The value is resolved once at create time and persisted on the version record, so every later projection of that version repeats the same wrong label. All three causes below are the same wrong stored value observed through three different operations of the same recorded image lifecycle; a fix must make all three agree with AWS.

Cause 1 of 3: CreateMicrovmImage response member `$.baseImageVersion`.
  AWS: Smithy: CreateMicrovmImage (POST /2025-09-09/microvm-images, success 201); input member `CreateMicrovmImageRequest$baseImageVersion` (target `Version`, @length 1..2048, pattern ^[^\s]+$, OPTIONAL) — "The specific version of the base MicroVM image to use"; output member `CreateMicrovmImageResponse$baseImageVersion` (same target) — "The specific version of the base MicroVM image to use". The model does not state what the service substitutes when the member is omitted, so for the substitution itself: recorded behavior only. The recording shows the create answering 201 and reporting the base image's CURRENT published release label for the named `baseImageArn` — in this fixture `2.0`.
  Emulator: answers 201 with the right shape but reports `baseImageVersion` `1.0` — the newest release its own hard-coded managed base-image catalogue knows about. The catalogue in service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs (`MANAGED_BASE_IMAGE_VERSIONS`) publishes only generation `1` (label `1.0`) and generation `0` (label `0.0`) for the Amazon Linux 2023 base image, and the unpinned resolution path (`managed_base_image_release_as_of` / `latest_managed_base_image_version_label`, read by `resolve_base_image_version` from the CreateMicrovmImage handler) therefore cannot produce any release newer than `1.0`.
  Hypothesis: AWS's catalogue publishes a further generation of that base image shipping release `2.0`, which this table is missing (equivalently, the generation->release label mapping is one generation behind). Either way the observable requirement is that an unpinned create report the base image's current published release label rather than a label frozen in the emulator's table.
  Why: `baseImageVersion` is the only place a client learns which base-image release its build actually sits on. A client that records it to pin a reproducible rebuild (`CreateMicrovmImage$baseImageVersion`), that diffs it to decide whether to rebuild onto a newer base image, or that asserts on it in a deployment gate, is told a release older than the one the build really used — so it pins or re-pins the wrong base image and its rebuild is not reproducible against AWS.
  Fix: the base-image catalogue and the unpinned-pedigree resolution in this service's state (the managed base-image version table and the release-as-of lookup it feeds), not the CreateMicrovmImage handler's echo path — the handler already honors a pinned `baseImageVersion`.
  Traces: lambdamicrovms-customer-image-lifecycle#setup#2 (expected `$.baseImageVersion` '2.0', got '1.0'; status 201 both sides). Code: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs lines 636-654 (`MANAGED_BASE_IMAGE_VERSIONS`), 759-789 (`latest_managed_base_image_version_label`, `managed_base_image_release_as_of`); services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/create_microvm_image.rs lines 388-390 and 411.

Cause 2 of 3: GetMicrovmImageVersion response member `$.baseImageVersion`.
  AWS: Smithy: GetMicrovmImageVersion (GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, @readonly, success 200); output member `GetMicrovmImageVersionOutput$baseImageVersion` (target `Version`, @length 1..2048, pattern ^[^\s]+$) — "The specific version of the base MicroVM image". A read reports the pedigree the version was built on; the recording shows 200 with `2.0` for the version created in the same fixture.
  Emulator: answers 200 and reports `baseImageVersion` `1.0` — it faithfully projects the stale value Cause 1 persisted on the version record.
  Why: a client that polls the version it just created (the documented way to observe the configuration the service accepted) reads a base-image release that never shipped this build, so any pin, cache key or drift check derived from a read is wrong in exactly the same way as from the create response.
  Fix: same component as Cause 1 — the resolved value stored on the version record; this operation's projection needs no change once the stored pedigree is right.
  Traces: lambdamicrovms-customer-image-lifecycle#task#6 (expected `$.baseImageVersion` '2.0', got '1.0'; status 200 both sides).

Cause 3 of 3: ListMicrovmImageVersions summary member `$.items[0].baseImageVersion`.
  AWS: Smithy: ListMicrovmImageVersions (GET /2025-09-09/microvm-images/{imageIdentifier}/versions, @readonly, @paginated items=items, success 200); each `items` entry is a MicroVM image version summary carrying the version's `baseImageVersion`. The recording shows 200 with the listed version's pedigree `2.0`.
  Emulator: answers 200 and lists `baseImageVersion` `1.0` for that same version.
  Why: a client that enumerates an image's versions to pick one to re-run or to report which base-image release each version sits on gets a uniformly stale pedigree column, so a fleet-wide "which images need rebasing" query returns the wrong answer.
  Fix: same component as Cause 1 — the version record's resolved pedigree, which this listing projects.
  Traces: lambdamicrovms-customer-image-lifecycle#task#7 (expected `$.items[0].baseImageVersion` '2.0', got '1.0'; status 200 both sides).

Not covered by the two open lambda-microvms issues: 20261107T201003Z-lambda-microvms-microvm-endpoint-listener-presents-an-untrusted.md (MicroVM endpoint TLS certificate) and 20261109T152104Z-cloudformation-iam-lambda-microvms-s3-aws-lambda-microvmimage.md (CloudFormation resource type registration) concern unrelated faults and carry neither of these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture `lambdamicrovms-customer-image-lifecycle` (3 mismatches, 101/104 steps passed overall):

1. setup#2 CreateMicrovmImage — verdict mismatch, expected status 201, actual 201; detail: `$.baseImageVersion: value_mismatch (expected '2.0', got '1.0')`.
2. task#6 GetMicrovmImageVersion — verdict mismatch, expected status 200, actual 200; detail: `$.baseImageVersion: value_mismatch (expected '2.0', got '1.0')`.
3. task#7 ListMicrovmImageVersions — verdict mismatch, expected status 200, actual 200; detail: `$.items[0].baseImageVersion: value_mismatch (expected '2.0', got '1.0')`.

Expected (AWS, recorded): the version's base-image pedigree is the base image's current published release label — `2.0` in this recording — reported identically by the create response, the version read and the version listing.
Actual (emulator): `1.0` in all three, which is the newest release present in the hard-coded catalogue table `MANAGED_BASE_IMAGE_VERSIONS` (generation `1` -> label `1.0`, generation `0` -> label `0.0`) in services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs. No status code, error code or error message diverges; only the resolved pedigree value does. ('2.0' / '1.0' are this recording's values of the label; the requirement is the base image's current published release label for the `baseImageArn` the request names, not these literals.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `lambdamicrovms-customer-image-lifecycle` of trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Step setup#2: POST /2025-09-09/microvm-images (CreateMicrovmImage) with the fixture's `name`, `baseImageArn` (the Amazon Linux 2023 managed base image), `buildRoleArn` and `codeArtifact`, and WITHOUT a `baseImageVersion` member, so the service resolves the pedigree itself. Observe `$.baseImageVersion` in the 201 body: the emulator reports `1.0` where the recording has the base image's current published release label (`2.0`).
3. Step task#6: GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} (GetMicrovmImageVersion) for the version just created. Observe `$.baseImageVersion` in the 200 body: same stale label.
4. Step task#7: GET /2025-09-09/microvm-images/{imageIdentifier}/versions (ListMicrovmImageVersions) for that image. Observe `$.items[0].baseImageVersion` in the 200 body: same stale label.
5. After the fix, re-replay all three steps (lambdamicrovms-customer-image-lifecycle#setup#2, #task#6, #task#7); all must report the same, current base-image release label.
