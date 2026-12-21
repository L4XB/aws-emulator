Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-image-version-delete
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-image-version-delete
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|GetMicrovmImageVersion|2xx->2xx|$.tags
Issue-Key: lambda-microvms|ListMicrovmImageVersions|2xx->2xx|$.items[*].tags
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 4a0af041e08542af60300e46fad888546a5020c5

# lambda-microvms version projections report the owning image's tags

> _Note: this issue was identified against the code base at commit `4a0af041e08542af60300e46fad888546a5020c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMicrovmImageVersion

## Description
Shared fault: every projection of a MicroVM image VERSION resolves its `tags` member from the live tag set of the IMAGE resource holding it, instead of from the pairs recorded for that version. A version that was never given tags of its own — one minted by a later update of an image that was created with tags — therefore reports the image's whole tag map on every read and in every listing row. The emulator answers 200 with the wrong ownership data, on both the single-version read and the listing. Two causes, one per operation that projects a version, observed in two replayed steps of one fixture.

Cause 1 of 2: GetMicrovmImageVersion writes a `tags` member for a version that carries no pairs.
  AWS: Smithy: GetMicrovmImageVersion (GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, @readonly, success 200); output member `tags` (target `Tags`, map of `TagKey` to `TagValue`, OPTIONAL) documented only as "Key-value pairs associated with the version." The model does not say where a version's pairs come from, and the tagging surface addresses images only — TagResource's `Resource` is a `TaggableResource` whose pattern admits `microvm-image:<name>` (an image ARN) and no version address — so for the sourcing rule this is recorded behavior only. The recording shows the rule: the pairs a version reports are the ones recorded for THAT version when it was minted (CreateMicrovmImage's own `tags` input, for the initial version), and a version minted afterwards by an update of the image carries none, so its 200 omits the `tags` member entirely even though the image it belongs to is tagged. The same fixture's earlier version of the same image does report a non-empty map, so this is not "versions never report tags" — it is per-version ownership.
  Emulator: answers 200 and writes `tags` as the image's current tag map for that same version (replay detail: `$.tags: type_mismatch (expected None, got {...})`, expected status 200, actual status 200). The handler's `payload_of` sets `tags: image.reported_version_tags()`, and that projection returns the image record's own `tags` map for whatever version is being rendered, by design ("its tag set IS the version's").
  Why: a client reading one version to decide ownership, cost allocation or tag-based access reads tags that AWS does not associate with that version. A "version must be tagged before promotion" gate passes against the emulator and fails against AWS; an inventory keyed on version tags attributes an untagged version to the image's owner/environment pairs; and a client diffing tags to decide whether to tag a new version concludes it is already tagged and never tags it.
  Fix: this service's state — the rule that resolves a version's tag set (`MicrovmImage::reported_version_tags`, which hands back the image's map for every version). A version's pairs must come from what was recorded for that version at mint time, with a version minted by an update starting with none; the handlers' serializers already omit the member for an empty map and need no change.
  Traces: lambda-microvms-image-version-delete#task#9. Code: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs lines 1824-1838 (`reported_version_tags`) and 1785-1806 (`MicrovmImage::tags`; `MicrovmImageVersion`, lines 1658-1713, holds no tag field at all); services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/get_microvm_image_version.rs lines 343-347.

Cause 2 of 2: ListMicrovmImageVersions writes the same borrowed map on each row.
  AWS: Smithy: ListMicrovmImageVersions (GET /2025-09-09/microvm-images/{imageIdentifier}/versions, @readonly, @paginated items=items, success 200); each `items` entry is a `MicrovmImageVersionSummary` whose `tags` member (target `Tags`, OPTIONAL) is documented "Key-value pairs associated with the version." Sourcing rule: recorded behavior only, as above. The recording shows a row for a version that carries no pairs omitting `tags` altogether, while a row for a version that was given pairs at mint carries them — rows differ from one another within the same listing of the same image.
  Emulator: answers 200 and writes the image's tag map onto the row for the untagged version (replay detail: `$.items[0].tags: type_mismatch (expected None, got {...})`, expected status 200, actual status 200). The row builder sets `tags: image.reported_version_tags()`, the same borrowed projection as Cause 1, so EVERY row of a tagged image's listing carries identical tags regardless of which version it describes.
  Why: a client enumerating versions to find the tagged ones, or to build a per-version tag inventory, sees a uniform tag map across all rows and cannot distinguish a version that is actually tagged from one that is not; tag-filtered selection over the listing returns every version of the image instead of the tagged subset.
  Fix: same component as Cause 1 — this service's state, the version tag-set resolution; the listing handler faithfully projects whatever that rule returns.
  Traces: lambda-microvms-image-version-delete#task#14. Code: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/list_microvm_image_versions.rs lines 409-413; services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs lines 1824-1838.

Both causes must be closed before this issue is submitted; they are two distinct replay units — task#9 (the single-version read) and task#14 (the listing) — and a fix that only touches one handler leaves the other diverging.

Relationship to the open issues: 20261212T061855Z-lambda-microvms-listing-rows-misreport-a-microvm-image-version-s.md (open) carries the OPPOSITE direction of the same member on a DIFFERENT row — a tagged version whose row omitted `tags` — on step task#10, and it does not carry task#9 or task#14. Resolving a version's tags from the image, as the checkout now does, satisfies that row and breaks every untagged version's row, which is this issue: the correct rule is per-version pairs, not the image's live map, and closing this issue must keep that tagged version's row correct too. 20261215T153010Z (baseImageVersion pinned to 1.0), 20261107T201003Z (endpoint TLS) and 20261109T152104Z (CloudFormation resource type) are unrelated and do not cover these keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 150 steps, 144 passed, 6 mismatched, score 96.0%, emulator up (/__admin/health 200). Fixture `lambda-microvms-image-version-delete`:

- Step task#9, GetMicrovmImageVersion — verdict mismatch, expected status 200, actual status 200. Detail: `$.tags: type_mismatch (expected None, got {'sim2real': 'image-version-delete'})`. Expected (AWS, recorded): no `tags` member on the version's 200 body. Actual (emulator): a `tags` object equal to the owning image's tag map.
- Step task#14, ListMicrovmImageVersions — verdict mismatch, expected status 200, actual status 200. Detail: `$.items[0].tags: type_mismatch (expected None, got {'sim2real': 'image-version-delete'})`. Expected: the row for that version carries no `tags` member. Actual: the row carries the owning image's tag map.

Cross-check within the same fixture: the ListMicrovmImageVersions body at task#10 records `$.items[0]` (the version described as the "second build of the idling guest", imageVersion '2.0') with `tags` absent, while the other row of the same listing — for the version minted by the image's create — does carry a non-empty map. So the recorded rule is per-version ownership, not "a version reports its image's tags" and not "a version never reports tags".

Status-line evidence: HTTP 200 on both sides for both steps; no error code and no error message is involved, so nothing about the error envelope diverges. The divergence is one member of a success body. The particular key/value pair in the recording ('sim2real' = the fixture's own label) and the version labels are this run's data and are not part of the requirement; the requirement is that a version's `tags` member reports only the pairs recorded for that version, and is omitted entirely for a version that has none, even when the image holding it is tagged.

Corroboration in the checkout: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs lines 1824-1838 state the invented rule verbatim — a version's tags are "the tag set associated with the IMAGE resource that holds the version, read at the moment of the answer" — and `MicrovmImageVersion` (lines 1658-1713) carries no tag field, so no per-version pairs are stored at all. Both projections (get_microvm_image_version.rs:347, list_microvm_image_versions.rs:413) call that one projection.

## Steps to Reproduce
1. Clone the repo, boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Fixture `lambda-microvms-image-version-delete`, step task#9: GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} for the version the image's later update minted. The emulator's 200 body carries a `tags` object; the recording's carries no `tags` member.
3. Same fixture, step task#14: GET /2025-09-09/microvm-images/{imageIdentifier}/versions. Inspect `$.items[0]` — the emulator's row carries the same `tags` object; the recording's row carries none.
4. Equivalently by hand: CreateMicrovmImage with a non-empty `tags` map, let the first version's build settle, then update the image so a second version is minted (supplying no tags for it) and let that build settle. Read the second version (GetMicrovmImageVersion) and list the image's versions: both report the image's tag map for a version that was never tagged, and every row of the listing reports an identical map.
5. After the fix, re-replay lambda-microvms-image-version-delete#task#9 and lambda-microvms-image-version-delete#task#14: neither the version's 200 body nor its listing row may carry a `tags` member, while the version that was given pairs at mint must still report them.
