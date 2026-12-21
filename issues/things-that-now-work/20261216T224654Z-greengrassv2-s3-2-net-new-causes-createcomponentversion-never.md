Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: greengrassv2__s3.missing-s3-artifact-object-refuses-component-version greengrassv2__s3.bucket-policy-denying-artifact-read-refuses-component-version greengrassv2__s3.s3-artifact-digest-computed-from-object-bytes-at-create
Issue-Key: greengrassv2__s3.missing-s3-artifact-object-refuses-component-version|_refusal#14|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: greengrassv2__s3.bucket-policy-denying-artifact-read-refuses-component-version|_refusal#18|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: greengrassv2__s3.s3-artifact-digest-computed-from-object-bytes-at-create|run#21|AssertionError|assert v1_artifact.get("Digest") == _sha256_b64(first_bytes), (
Issue-Finder-Service: com.amazonaws.greengrassv2#GreengrassV2
Issue-Trace-Services: com.amazonaws.greengrassv2#GreengrassV2 com.amazonaws.s3#AmazonS3
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# greengrassv2__s3: 2 net-new causes — CreateComponentVersion never validates a recipe's S3 artifact (a missing object and a policy-denied read are both accepted), and the stored artifact Digest is the caller's claimed value instead of the SHA-256 of the object's bytes

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponentVersion

## Description
Two net-new root causes under the report heading `### greengrassv2__s3`. Neither check is marked ALREADY FILED or OWNED.

Cause 1 of 2: CreateComponentVersion does not read the S3 artifacts a recipe names, so a recipe whose artifact object does not exist, and one whose bucket policy denies Greengrass the read, are both accepted and published.
AWS: Smithy com.amazonaws.greengrassv2#CreateComponentVersion — POST /greengrass/v2/createComponentVersion, success code 201, models ValidationException (client error, HTTP 400). Greengrass validates the recipe at create time by fetching each Manifests[].Artifacts[].Uri from S3; if an artifact cannot be read — the object does not exist, or a bucket policy denies the read — the call is refused with HTTP 400 ValidationException whose Message is "Invalid Input: Encountered validation error(s) when validating the provided recipe: {<uri> = Specified artifact resource cannot be accessed}". The fixed text is "Invalid Input: Encountered validation error(s) when validating the provided recipe: {", " = Specified artifact resource cannot be accessed}", and <uri> is the s3://<bucket>/<key> URI taken from the recipe in the request. The refusal publishes nothing: ListComponentVersions for the component ARN is empty. Once the object is put (or the denying bucket policy deleted) the identical recipe is accepted and the version settles DEPLOYABLE.
Emulator: the artifact is never fetched and the recipe is published regardless. Observed, verbatim: `AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'arn': 'arn:aws:greengrass:us-west-2:000000000000:components:<name>:versions:2.0.0', 'componentName': '<name>', 'componentVersion': '2.0.0', 'creationTimestamp': ..., 'status': {'componentState': 'REQUESTED', ...}}` for the missing object, and the same 201 at version 3.1.0 for the policy-denied read. The bucket/key/component names, version and ARN account/region are per-run values; the divergence is HTTP 201 with a published version where AWS gives HTTP 400 ValidationException with the message above, and the component left with no versions.
Why: this validation is the only point at which a client learns its artifact is unreachable BEFORE devices try to download it. Accepted here, a recipe with a typo'd key or a bucket the service cannot read becomes a DEPLOYABLE component version that fails at every device instead of failing once at the API; a client's "publish then deploy" pipeline reports success and the breakage surfaces in the field. It also means S3 permissions around component artifacts are untestable against the emulator.
Fix: the greengrassv2 CreateComponentVersion handler's recipe validation — resolve each artifact Uri against the S3 state (existence and read authorization, including bucket policy) before the version is written, and on any unreadable artifact answer the modeled ValidationException (400) with the message above, publishing no version.
Traces: greengrassv2__s3.missing-s3-artifact-object-refuses-component-version, greengrassv2__s3.bucket-policy-denying-artifact-read-refuses-component-version.

Cause 2 of 2: the artifact Digest stored in the recipe is the caller's claimed value, not the SHA-256 of the object's bytes.
AWS: recorded behavior, per the component recipe reference and the Greengrass code-integrity documentation. At CreateComponentVersion, Greengrass hashes the artifact object it fetched from S3 and stores that hash as the artifact's Digest with Algorithm "SHA-256" — it REPLACES any Digest the caller supplied in the recipe, so a deliberately bogus claimed digest does not survive into the stored recipe. The stored value is the base64 of the SHA-256 of the object's bytes as they were at create time; a later version published over REWRITTEN object bytes stores the new bytes' hash, and the earlier version's Digest stays frozen at the original bytes' hash.
Emulator: the claimed digest is echoed into the stored recipe. Observed, verbatim: `AssertionError: stored Digest 'XlIKm2+gkt+ZbH+CViwh27zx2YhFldaadE3/Az2VL7Y=' is not the SHA-256 of the object's bytes 'Q7fP96aGWm7oTMCwQXSMt8HiHUT1h4Knjn9Mkn3j80c=' (caller-supplied 'XlIKm2+gkt+ZbH+CViwh27zx2YhFldaadE3/Az2VL7Y=')` — the stored Digest is byte-identical to the bogus value the recipe claimed. Those base64 strings are this run's values; the requirement is that the stored Digest equals the base64 SHA-256 of the artifact object's bytes, whatever the caller claimed.
Why: the Digest is the integrity control a core device uses to verify an artifact it downloaded. Taking it from the caller rather than from the bytes means the emulator will happily store a digest that matches nothing, so a device verifying a download would reject every artifact — and, inversely, an integrity regression in the artifact pipeline cannot be detected, because the recorded digest can never disagree with what was claimed. It also breaks the frozen-per-version guarantee that lets a client tell two versions over rewritten bytes apart.
Fix: the greengrassv2 CreateComponentVersion handler's artifact processing and the recipe it stores — compute base64(SHA-256(object bytes)) from the fetched artifact, store it as the artifact's Digest with Algorithm "SHA-256" overriding any caller-supplied value, and keep each published version's digest fixed to the bytes seen when that version was created.
Traces: greengrassv2__s3.s3-artifact-digest-computed-from-object-bytes-at-create.

## Evidence
Suite: 79/132 passed (59.8%). Per-service: greengrassv2__s3 0/3 (0%), 3 failed.

Cause 1:
[mismatch] greengrassv2__s3.missing-s3-artifact-object-refuses-component-version
  AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'arn': 'arn:aws:greengrass:us-west-2:000000000000:components:sim2real-xsvc-ggmissing-48ecba4bb531:versions:2.0.0', 'componentName': 'sim2real-xsvc-ggmissing-48ecba4bb531', 'componentVersion': '2.0.0', 'creationTimestamp': ..., 'status': {'componentState': 'REQUESTED', 'message': 'NONE', 'errors': {}, 'vendorGuidance': 'ACTIVE', 'vendorGuidanceMessage': 'NONE'}}
[mismatch] greengrassv2__s3.bucket-policy-denying-artifact-read-refuses-component-version
  AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'arn': 'arn:aws:greengrass:us-west-2:000000000000:components:sim2real-xsvc-ggdenied-995feb220371:versions:3.1.0', ... 'status': {'componentState': 'REQUESTED', ...}}
  Expected (both): HTTP 400 ValidationException with Message exactly "Invalid Input: Encountered validation error(s) when validating the provided recipe: {s3://<bucket>/<key> = Specified artifact resource cannot be accessed}", and ListComponentVersions(arn=<componentArn>) == [] after the refusal; then, once the object is put / the denying bucket policy deleted, the identical recipe is accepted and settles DEPLOYABLE.
  Actual: HTTP 201 with a published version. The bucket/key/component names, the version and the ARN's account/region are per-run values; the divergence is the 201 and the missing error code and message.

Cause 2:
[mismatch] greengrassv2__s3.s3-artifact-digest-computed-from-object-bytes-at-create
  AssertionError: stored Digest 'XlIKm2+gkt+ZbH+CViwh27zx2YhFldaadE3/Az2VL7Y=' is not the SHA-256 of the object's bytes 'Q7fP96aGWm7oTMCwQXSMt8HiHUT1h4Knjn9Mkn3j80c=' (caller-supplied 'XlIKm2+gkt+ZbH+CViwh27zx2YhFldaadE3/Az2VL7Y=')
  Expected: the stored artifact has Algorithm 'SHA-256' and Digest == base64(SHA-256(<object bytes at create>)), replacing the caller's claimed Digest; a second version published after the object's bytes are rewritten stores the NEW bytes' hash while the first version's Digest stays at the original bytes' hash.
  Actual: the stored Digest is byte-identical to the bogus caller-supplied value. The two base64 strings are this run's values; the rule is stored-Digest == hash-of-bytes.

## Steps to Reproduce
Cause 1 (missing object):
1. s3 CreateBucket(<bucket>) in the emulator's region; do NOT put <key>.
2. greengrassv2 CreateComponentVersion with an inline recipe (RecipeFormatVersion 2020-01-25, version 2.0.0) whose Manifests[0].Artifacts == [{"Uri": "s3://<bucket>/<key>"}].
3. Observe HTTP 201 with a published version instead of HTTP 400 ValidationException "Invalid Input: Encountered validation error(s) when validating the provided recipe: {s3://<bucket>/<key> = Specified artifact resource cannot be accessed}"; ListComponentVersions for the component ARN should be empty.
4. s3 PutObject(<bucket>, <key>, <bytes>) and repeat the identical call: it must now be accepted and settle DEPLOYABLE.
5. Re-replay greengrassv2__s3.missing-s3-artifact-object-refuses-component-version.

Cause 1 (denied read):
1. s3 CreateBucket(<bucket>), PutObject(<bucket>, <key>, <bytes>), then PutBucketPolicy denying the artifact read; poll GetObject until the deny is in force.
2. greengrassv2 CreateComponentVersion with a recipe at version 3.1.0 naming "s3://<bucket>/<key>": observe HTTP 201 instead of the same HTTP 400 ValidationException, and no version left behind.
3. s3 DeleteBucketPolicy and repeat: the call must now be accepted.
4. Re-replay greengrassv2__s3.bucket-policy-denying-artifact-read-refuses-component-version.

Cause 2:
1. s3 CreateBucket(<bucket>) and PutObject(<bucket>, <key>, <firstBytes>).
2. greengrassv2 CreateComponentVersion at 1.0.0 with the artifact carrying Algorithm 'SHA-256' and a deliberately WRONG Digest; wait for DEPLOYABLE.
3. GetComponentVersionArtifact/read the stored recipe for 1.0.0: observe Digest equal to the bogus claimed value instead of base64(SHA-256(<firstBytes>)).
4. s3 PutObject(<bucket>, <key>, <secondBytes>) and publish 1.0.1 from a recipe with NO Digest: its stored Digest must be base64(SHA-256(<secondBytes>)) while 1.0.0's stays base64(SHA-256(<firstBytes>)).
5. Re-replay greengrassv2__s3.s3-artifact-digest-computed-from-object-bytes-at-create.
