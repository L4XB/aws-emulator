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
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: a3e9c0493e9edd623fc4badff8bebb88e358f15b

# CreateMicrovmImage does not persist the requested baseImageVersion, so every read path reports 1.0

> _Note: this issue was identified against the code base at commit `a3e9c0493e9edd623fc4badff8bebb88e358f15b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMicrovmImage

## Description
Three divergences, one root cause: the base-image version a customer MicroVM image version was built against is not taken from the CreateMicrovmImage request. The emulator stores (and then echoes from every read path) a fixed/default base version of '1.0' instead of the value the caller pinned, so the create response and both version read projections all misreport which version of the base image the guest was built on. Only the `baseImageVersion` member differs; status codes, ARNs and every other member of the same payloads match.

Cause 1 of 3: CreateMicrovmImage (201) echoes the wrong baseImageVersion. Fixture lambdamicrovms-customer-image-lifecycle, step setup#2.
AWS: Smithy: CreateMicrovmImage input member `baseImageVersion` (target Version, @length min 1 max 2048, pattern ^[^\s]+$, optional) and CreateMicrovmImageResponse member `baseImageVersion` (same target and constraints); the operation is POST /2025-09-09/microvm-images with http code 201. AWS returns the base image version the request selected, i.e. the response member echoes the request member when the caller supplies one. Recorded behavior: the 201 response carries baseImageVersion '2.0'.
Emulator: returns 201 with baseImageVersion '1.0' — `$.baseImageVersion: value_mismatch (expected '2.0', got '1.0')`.
Why: a client that pins a specific base image version for reproducible builds reads the create response back and sees a different base version than the one it asked for; it cannot tell a successful pin from a silently ignored one, and any build-provenance record it derives from the response is wrong.
Fix: the CreateMicrovmImage handler / the image-version record it writes into state — the request's `baseImageVersion` must be stored on the new version rather than defaulting to the base image's first version. Not a serializer fault: the member is present and well-formed, only its value is wrong.
Traces: lambdamicrovms-customer-image-lifecycle#setup#2.

Cause 2 of 3: GetMicrovmImageVersion (200) reports the same wrong baseImageVersion. Fixture lambdamicrovms-customer-image-lifecycle, step task#6.
AWS: Smithy: GetMicrovmImageVersion, GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, code 200, readonly; output member `baseImageVersion` (target Version, @length min 1 max 2048, pattern ^[^\s]+$). The read returns the base version persisted on that image version at create time. Recorded behavior: baseImageVersion '2.0'.
Emulator: returns 200 with baseImageVersion '1.0' — `$.baseImageVersion: value_mismatch (expected '2.0', got '1.0')`.
Why: the mis-stored value is not confined to the create response — it is what the resource now reports forever, so a client that re-reads the version to confirm its pin is confirmed into the wrong answer.
Fix: follows from Cause 1 (state), but confirm the GetMicrovmImageVersion projection reads `baseImageVersion` from the version record and does not re-derive it from the base image.
Traces: lambdamicrovms-customer-image-lifecycle#task#6.

Cause 3 of 3: ListMicrovmImageVersions (200) rows carry the same wrong baseImageVersion. Fixture lambdamicrovms-customer-image-lifecycle, step task#7.
AWS: Smithy: ListMicrovmImageVersions, GET /2025-09-09/microvm-images/{imageIdentifier}/versions, code 200, readonly, paginated (items); each element of `items` (MicrovmImageVersionSummaryList) carries `baseImageVersion`. A summary row reports the same base version as the single-version read of the same version. Recorded behavior: items[0].baseImageVersion '2.0'.
Emulator: returns 200 with items[0].baseImageVersion '1.0' — `$.items[0].baseImageVersion: value_mismatch (expected '2.0', got '1.0')`.
Why: a client enumerating an image's versions to pick the one built on a given base version filters on a field that is wrong for every row, so it selects or skips the wrong version without any error being raised.
Fix: follows from Cause 1 (state); confirm the ListMicrovmImageVersions summary projection carries the version record's stored `baseImageVersion` through unchanged.
Traces: lambdamicrovms-customer-image-lifecycle#task#7.

Related but NOT covering this: the open issues 20261216T140804Z-lambda-microvms-version-projections-report-the-owning-image.md (version projections leaking the owning image's tags) and 20261212T061855Z-lambda-microvms-listing-rows-misreport-a-microvm-image-version-s.md (listing rows misreporting status/tags) touch the same projections, but neither mentions `baseImageVersion` and neither carries the replay keys above; the replay report attributes none of these three clusters to them.

## Evidence
Replay of trace set simparity-wire-aws-v1 (41 fixtures, 232 steps, 193 passed, 39 mismatched, 83.2%). Three unowned divergence clusters, all service=lambda-microvms, all verdict=mismatch with matching HTTP status and a single differing member:

1. fixture lambdamicrovms-customer-image-lifecycle, step setup#2, operation CreateMicrovmImage, expected_status 201 / actual_status 201.
   detail: $.baseImageVersion: value_mismatch (expected '2.0', got '1.0')
   divergence_key: service=lambda-microvms|CreateMicrovmImage|status=201->201|keys=$.baseImageVersion

2. fixture lambdamicrovms-customer-image-lifecycle, step task#6, operation GetMicrovmImageVersion, expected_status 200 / actual_status 200.
   detail: $.baseImageVersion: value_mismatch (expected '2.0', got '1.0')
   divergence_key: service=lambda-microvms|GetMicrovmImageVersion|status=200->200|keys=$.baseImageVersion

3. fixture lambdamicrovms-customer-image-lifecycle, step task#7, operation ListMicrovmImageVersions, expected_status 200 / actual_status 200.
   detail: $.items[0].baseImageVersion: value_mismatch (expected '2.0', got '1.0')
   divergence_key: service=lambda-microvms|ListMicrovmImageVersions|status=200->200|keys=$.items[0].baseImageVersion

Expected (AWS, per recording): the base image version selected by the create request is echoed by CreateMicrovmImage and reported identically by GetMicrovmImageVersion and by the matching ListMicrovmImageVersions summary row.
Actual (emulator): all three report '1.0' — the base image's lowest/default version — regardless of the version the create request pinned.
Note on values: '2.0' and '1.0' are this recording's values. The requirement is that the three responses agree with each other AND with the version the create request selected; the literal strings are not part of the requirement.
Model basis: CreateMicrovmImage input/output `baseImageVersion` (Version, @length 1..2048, pattern ^[^\s]+$); GetMicrovmImageVersion output `baseImageVersion`; ListMicrovmImageVersions `items` of MicrovmImageVersionSummaryList each carrying `baseImageVersion`.
No stub_path and no owned_by on any of the three clusters — not blocked by an unimplemented operation and not owned by an open issue.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. replay_wire_corpus() against trace set simparity-wire-aws-v1.
3. Replay fixture lambdamicrovms-customer-image-lifecycle:
   a. step setup#2 — POST /2025-09-09/microvm-images (CreateMicrovmImage) for a customer image whose request pins a non-default `baseImageVersion` on the managed base image (recording: base arn arn:aws:lambda:us-west-2:aws:microvm-image:al2023-1, pinned version '2.0'). Observe the 201 body's `baseImageVersion` is the base image's default '1.0', not the pinned version.
   b. step task#6 — GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} (GetMicrovmImageVersion) for the version just created. Observe the 200 body's `baseImageVersion` is likewise '1.0'.
   c. step task#7 — GET /2025-09-09/microvm-images/{imageIdentifier}/versions (ListMicrovmImageVersions) for the same image. Observe items[0].baseImageVersion is likewise '1.0'.
4. Compare each response member against the recorded response: all three diverge only in `baseImageVersion`, with every other member and the HTTP status matching.
5. After fixing, re-replay lambdamicrovms-customer-image-lifecycle steps setup#2, task#6 and task#7 — all three must pass.
