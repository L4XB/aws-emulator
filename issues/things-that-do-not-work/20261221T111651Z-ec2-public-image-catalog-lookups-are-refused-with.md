Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-images-amazon-linux-2
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-images-amazon-linux-2 ec2-catalog-describe-images-amazon-linux-2023 ec2-catalog-describe-images-amazon-linux-2023-minimal ec2-catalog-describe-images-debian ec2-catalog-describe-images-deep-learning ec2-catalog-describe-images-ecs-optimized ec2-catalog-describe-images-eks-optimized ec2-catalog-describe-images-ubuntu ec2-catalog-describe-images-windows-server-2019-base ec2-catalog-describe-images-windows-server-2025-base ec2-catalog-describe-images-windows-server-base ec2-catalog-get-image-ancestry
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeImages|2xx->4xx|$.DescribeImagesResponse
Issue-Key: ec2|DescribeImages|2xx->4xx|status
Issue-Key: ec2|GetImageAncestry|2xx->4xx|$.GetImageAncestryResponse
Issue-Key: ec2|GetImageAncestry|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: e4b7c660ca8d437c7bcdc6b35335bc4124dbc52e

# ec2 public image catalog lookups are refused with 400

> _Note: this issue was identified against the code base at commit `e4b7c660ca8d437c7bcdc6b35335bc4124dbc52e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImages

## Description
The emulator cannot answer read-only lookups against the public (amazon-owned) AMI catalog at all: both image-catalog read operations refuse the request with HTTP 400 where AWS answers 200 with catalog rows. Two causes, both net-new (the replay reports them with no owning issue and no stub).

Cause 1 of 2: DescribeImages refuses public-AMI queries instead of returning the image set.
AWS: Smithy com.amazonaws.ec2#AmazonEC2 DescribeImages (ec2Query protocol, no modeled errors) answers 200 with DescribeImagesResponse/imagesSet containing one <item> per matching image, each carrying imageId, imageLocation, imageState, imageOwnerId, creationDate, isPublic, architecture, imageType, sriovNetSupport, imageOwnerAlias, name, description, rootDeviceType, rootDeviceName, blockDeviceMapping (with ebs snapshotId/volumeSize/deleteOnTermination/volumeType/encrypted), virtualizationType, hypervisor, enaSupport, platformDetails, usageOperation, deprecationTime, freeTierEligible and publicSsmParameterName. A query that matches an existing public AMI is never an error; a query that matches nothing is an empty imagesSet with 200, not a 4xx. Recorded behavior only for the catalog contents themselves (the corpus records the amazon-owned Amazon Linux 2, Amazon Linux 2023, Amazon Linux 2023-minimal, Debian and Deep Learning AMI rows).
Emulator: status 400 and no DescribeImagesResponse body element at all ($.DescribeImagesResponse missing). The whole cluster is 57 recorded steps across the ec2-catalog-describe-images-* fixtures.
Why: every client that resolves a launch AMI by owner/name/filter before RunInstances (the standard `describe-images --owners amazon --filters name=...` step, and any SDK/Terraform data source doing the same) fails outright with a client error instead of getting the catalog, so no launch flow that starts from an AMI lookup can run.
Fix: the DescribeImages handler and the public-AMI reference catalog it reads (services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_images.rs plus the image catalog/state it queries) — it must serve the amazon-owned image rows and return 200 with an imagesSet (empty when nothing matches) rather than refusing the request.
Traces: ec2-catalog-describe-images-amazon-linux-2#task#1 (representative; 57 affected steps, incl. ec2-catalog-describe-images-amazon-linux-2023#task#1..6, ec2-catalog-describe-images-amazon-linux-2023-minimal#task#1..6, ec2-catalog-describe-images-debian#task#1..6, ec2-catalog-describe-images-deep-learning#task#1).

Cause 2 of 2: GetImageAncestry refuses the request instead of returning the ancestry entries.
AWS: Smithy GetImageAncestry takes a required ImageId and answers 200 with GetImageAncestryResponse/imageAncestryEntrySet, one <item> per ancestor carrying imageId, imageOwnerAlias and creationDate. No errors are modeled on the operation; an image with no recorded ancestry yields an empty set with 200.
Emulator: status 400 with no GetImageAncestryResponse element ($.GetImageAncestryResponse missing), for all 11 recorded steps of the fixture.
Why: a client tracing where an AMI came from (image provenance checks before a launch or a compliance report) gets a client error instead of the ancestry list, and cannot distinguish 'no ancestry' from 'request rejected'.
Fix: the GetImageAncestry handler (services/service-com-amazonaws-ec2-amazonec2/src/ops/get_image_ancestry.rs) and the image catalog it must resolve the ImageId against.
Traces: ec2-catalog-get-image-ancestry#task#1 (representative; 11 affected steps, task#1..task#11).

## Evidence
Cause 1 — DescribeImages, fixture ec2-catalog-describe-images-amazon-linux-2 step task#1: expected status 200, got 400; `$.DescribeImagesResponse: missing (expected {'requestId': '<shaped-not-asserted>', 'imagesSet': {'item': {'imageId': 'ami-...', 'imageState': 'available', 'imageOwnerId': '137112412989', 'imageOwnerAlias': 'amazon', ...}}}, got None)`. affected_count 57.
Cause 2 — GetImageAncestry, fixture ec2-catalog-get-image-ancestry step task#1: expected status 200, got 400; `$.GetImageAncestryResponse: missing (expected {'requestId': '<shaped-not-asserted>', 'imageAncestryEntrySet': {'item': {'creationDate': ..., 'imageId': 'ami-...', 'imageOwnerAlias': 'amazon'}}}, got None)`. affected_count 11.
Both clusters came back from the replay with owned_by=[] and stub_path="" — neither is covered by an existing issue nor blocked by an unimplemented operation.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture `ec2-catalog-describe-images-amazon-linux-2`, step `task#1` (DescribeImages over the amazon-owned catalog): the emulator answers 400 with no DescribeImagesResponse instead of 200 with imagesSet.
3. Replay fixture `ec2-catalog-get-image-ancestry`, step `task#1` (GetImageAncestry for a catalog AMI): the emulator answers 400 with no GetImageAncestryResponse instead of 200 with imageAncestryEntrySet.
4. Re-replay the whole `ec2-catalog-describe-images-*` family and `ec2-catalog-get-image-ancestry` to confirm both causes are closed.
