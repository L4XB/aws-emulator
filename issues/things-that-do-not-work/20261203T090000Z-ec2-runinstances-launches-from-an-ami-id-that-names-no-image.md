Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.run-instances-refuses-a-nonexistent-image-and-launches-nothing ec2.run-instances-refuses-an-eight-hex-image-id-as-not-found
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.run-instances-refuses-a-nonexistent-image-and-launches-nothing|_client_error#9|AssertionError|raise AssertionError(f"the call succeeded; real AWS rejects it. Result: {result!r}")
Issue-Key: ec2.run-instances-refuses-an-eight-hex-image-id-as-not-found|run#10|AssertionError|assert got == _ABSENT, (
Issue-Commit: ffc9519ba35ae474158cb1300960bfc0fdc8c7a4

# ec2: RunInstances launches an instance from an AMI id that names no image, instead of refusing it InvalidAMIID.NotFound

> _Note: this cause was identified against the code base at commit `ffc9519ba35ae474158cb1300960bfc0fdc8c7a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Provenance: this was cause 3 of 6 of `20261111T133150Z-ec2-6-net-new-refusal-classification-causes-createfleet.md`. Causes 1, 2, 4, 5 and 6 of that issue (the `CreateFleet` override code and wording, the cross-Region `CreateStoreImageTask` bucket, the fast-launch platform class, `ExportImage`'s `ImageId` class and the `ListImagesInRecycleBin` dry run) are fixed and that report now sits under `issues/things-that-now-work/`; this cause is unfixed and is re-filed here so its two checks are not recorded as working. Its two `Issue-Key` lines and its two `Issue-Trace-Ids` moved with it._

## Operation
RunInstances

## Description
AWS: a `RunInstances` whose `ImageId` names no image the account can see launches NOTHING. A
well-formed 17-hex AMI id no account owns is refused with code `InvalidAMIID.NotFound` and the
message "The image id '[<ami-id>]' does not exist" — fixed text with the requested id
interpolated. A short (8-hex) `ami-` id is refused the SAME way, because AWS reads the
legacy-length form as an id it can resolve (it carries no obfuscated identifier to decode) and
so reports the image as absent rather than the value as malformed. The EC2 Smithy model declares
no modeled errors for `RunInstances`, so both are recorded behaviour.

Emulator: for the 17-hex absent id the launch SUCCEEDS and a `pending` instance is created and
answered in a full reservation; for the 8-hex id it answers `InvalidAMIID.Malformed` with
`Invalid id: "ami-12345678" (expecting "ami-...")`.

Why: a client launching against a mistyped or deregistered AMI gets a running, billable instance
built from nothing instead of a refusal, and id-length handling makes the absent case look like a
client format error.

Fix: `RunInstances` must RESOLVE the `ImageId` it was given — refusing a readable id the account
can see no image for with `InvalidAMIID.NotFound` and AWS's sentence, and reading the legacy
8-hex `ami-` form as a lookup rather than as a format error — in
`services/service-com-amazonaws-ec2-amazonec2/src/ops/run_instances.rs`, where the id's FORM is
screened today (`issued_image_id_is_well_formed`, then `invalid_ami_id_malformed_expecting_ami`)
and no image is ever looked up. The crate already has every piece the refusal needs:
`crate::state::require_visible_image` (the one reading of "the images this account can see" and
of the two classes), `crate::state::invalid_ami_id_not_found` (the sentence), and
`issued_id_is_well_formed(IMAGE_ID_PREFIX, …)` for the two published forms. The lookup belongs
under the first store guard of the handler, where the AMI's root block device is resolved, and
BEFORE the `DryRun` arm — the handler's own comment there already says the probe is answered
"now that the request's values have been read and every resource it NAMES resolved — the image,
the instance profile, the key pair …", which is the ordering this cause makes true.

The REASON this is its own issue rather than a few lines: the crate currently treats "a launch
from an image this store does not hold" as a supported shape, and that doctrine is load-bearing
across its state readers and its test corpus. Making the launch resolve its AMI was implemented
and measured during the fix of the bundle above: **585 of the crate's 5763 integration tests
fail**, because

* about 120 suites launch from `const AMI: &str = "ami-0123456789abcdef0"` with no image seeded
  ("`RunInstances` only needs one that resolves", e.g.
  `tests/all/associate_address.rs`), and that id names no image of the store, and
* three state readers define what a launch from an unheld image reports —
  `ComAmazonawsEc2Amazonec2State::launch_root_block_device`, `::image_imds_support` and
  `::image_kernel_and_ramdisk` — with suites asserting exactly those answers
  (`tests/all/instance_reports_its_launch_image.rs`,
  `tests/all/launch_root_block_device.rs`,
  `tests/all/describe_instance_image_metadata.rs`,
  `tests/all/instance_attribute_describe.rs`,
  `tests/all/launch_public_hostname_and_usage_operation.rs`).

So the change is: the lookup in `run_instances.rs`, the unheld-image branches of those three
readers (a launch can no longer reach them through `RunInstances`), and a migration of the launch
suites onto an AMI the store HOLDS — a seeded `ImageSpec` or one of the published catalog images
`ComAmazonawsEc2Amazonec2State::insert_published_images` already gives every fresh store. Do NOT
close it by refusing only the 8-hex form: that leaves the headline symptom (the 17-hex absent id
still launches) and is a case keyed to the id's length rather than the rule.

Traces: ec2.run-instances-refuses-a-nonexistent-image-and-launches-nothing,
ec2.run-instances-refuses-an-eight-hex-image-id-as-not-found.

## Evidence
Expected ('InvalidAMIID.NotFound', "The image id '[ami-0b7d1c2e3f4a5b6c7]' does not exist") and
no instance launched. Actual: HTTP 200 with a full `RunInstances` reservation — "the call
succeeded; real AWS rejects it. Result: {'ReservationId': 'r-00000000000000001', ...
'Instances': [...]}".

For the 8-hex form: "RunInstances with the absent image 'ami-12345678' returned
('InvalidAMIID.Malformed', 'Invalid id: \"ami-12345678\" (expecting \"ami-...\")'), expected
('InvalidAMIID.NotFound', \"The image id '[ami-12345678]' does not exist\")".

## Steps to Reproduce
1. `RunInstances(ImageId="ami-0b7d1c2e3f4a5b6c7", InstanceType="t3.micro", MinCount=1, MaxCount=1, SubnetId=<subnet>)` and observe a 200 with a reservation and a `pending` instance.
2. `RunInstances(ImageId="ami-12345678", ...)` and observe `InvalidAMIID.Malformed` instead of `InvalidAMIID.NotFound`.
3. `DescribeImages(ImageIds=["ami-0b7d1c2e3f4a5b6c7"])` answers `InvalidAMIID.NotFound` for the same id, so the two surfaces disagree about whether that AMI exists.
