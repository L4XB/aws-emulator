Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__iam__imagebuilder.ibp-distributed-amis-are-region-scoped-and-outlive-the-deleted-image
Issue-Key: ec2__iam__imagebuilder.ibp-distributed-amis-are-region-scoped-and-outlive-the-deleted-image|_refusal#26|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {resp!r}")
Issue-Commit: 4dcd665c0e03da380d2fec7eb853d5559ae558d2

# ec2__iam__imagebuilder: a distributed AMI is not Region-scoped — DescribeImages in the build Region resolves the AMI that exists only in the distribution Region instead of refusing InvalidAMIID.NotFound

> _Note: this issue was identified against the code base at commit `4dcd665c0e03da380d2fec7eb853d5559ae558d2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImages

## Description
Cause 1 of 1: the EC2 image catalogue is one global store, so an AMI id that an Image Builder distribution configuration created in one Region is described successfully through another Region's EC2 endpoint. The e2e distribution check builds in us-east-1 and distributes to us-east-1 and us-east-2; it then asserts that each of the two output AMI ids is unknown to the other Region, in both directions. The first direction (the build Region asked for the distribution Region's AMI id) is answered with the image.

AWS: Smithy: ec2#DescribeImages declares errors: [] (EC2 models no errors), so the refusal is recorded behavior only. AMIs are Region-scoped resources: an AMI id resolves only through the endpoint of the Region that holds it, and an Image Builder distribution creates a SEPARATE AMI (distinct id, its own snapshot) in each destination Region. DescribeImages(ImageIds=[<an id belonging to another Region>]) is refused with error code `InvalidAMIID.NotFound` and message "The image id '[<ami-id>]' does not exist" — fixed text "The image id '[" ... "]' does not exist", with the AMI id taken verbatim from the request's ImageIds; no Images are returned. (The same scoping applies to the derived launch path: a us-east-1 RunInstances DryRun through a launch template naming the us-east-2 AMI must also be refused InvalidAMIID.NotFound with the same message.)
Emulator: the cross-Region DescribeImages answers HTTP 200 carrying the other Region's full Image structure — State 'available', the distribution-Region AMI name and ImageLocation, its snapshot in BlockDeviceMappings, and the Image Builder tags (CreatedBy=EC2 Image Builder, DistributionRegion=<other region>, Ec2ImageBuilderArn=<build-version ARN>) — so no error is raised and the region-isolation assertion fails with "expected a refusal, but the call succeeded".
Why: a client's multi-Region AMI topology collapses into one. An AMI id used in the wrong Region is accepted instead of refused, a distribution that should be visible only at its destination appears everywhere, and the refusal clients use to decide whether a copy/distribution is still needed never arrives — launch templates, Auto Scaling configurations and deployment tooling that rely on per-Region AMI resolution cannot be validated at all.
Fix: the EC2 service's image state and the DescribeImages handler (and the AMI-id resolution the RunInstances/launch-template path shares) — key the image catalogue by Region and resolve ImageIds only within the request's Region, refusing ids held by another Region with InvalidAMIID.NotFound and AWS's message template.
Related: open issue 20261116T091224Z-ec2-iam-imagebuilder-the-ec2-image-catalog-is.md describes the same global-catalogue root cause for Image Builder PARENT images, and 20261104T142958Z-ec2-regional-endpoints-share-one-store-cross-region.md / 20261111T133150Z-ec2-4-net-new-causes-resources-leak-across.md for other EC2 resource kinds; none of them carries this check's replay key or the distributed-AMI path, so this check stays unowned and is filed here.
Traces: ec2__iam__imagebuilder.ibp-distributed-amis-are-region-scoped-and-outlive-the-deleted-image.

## Evidence
Check: ec2__iam__imagebuilder.ibp-distributed-amis-are-region-scoped-and-outlive-the-deleted-image (verdict: mismatch), at the cross-Region loop `got = _refusal(lambda h=here, t=there: ec2[h].describe_images(ImageIds=[ids[t]]))`.

Expected (us-east-1 endpoint asked for the AMI id that only us-east-2 holds): a ClientError with code `InvalidAMIID.NotFound` and message "The image id '[<ami-id>]' does not exist" — the AMI id is the value from the request, the surrounding text is fixed.

Actual: HTTP 200 with the foreign Region's image:
"AssertionError: expected a refusal, but the call succeeded: {'Images': [{... 'Name': 'sim2real-ibx-<token>-us-east-2-<timestamp>', 'ImageId': 'ami-<id>', 'ImageLocation': '<account>/sim2real-ibx-<token>-us-east-2-<timestamp>', 'State': 'available', 'OwnerId': '<account>', 'SourceImageRegion': 'us-east-1', 'Tags': [{'Key': 'CreatedBy', 'Value': 'EC2 Image Builder'}, {'Key': 'DistributionRegion', 'Value': 'us-east-2'}, {'Key': 'Ec2ImageBuilderArn', 'Value': 'arn:aws:imagebuilder:us-east-1:<account>:image/sim2real-ibx-<token>-recipe/1.0.0/1'}, ...], 'BlockDeviceMappings': [{'Ebs': {'SnapshotId': 'snap-<id>', ...}, 'DeviceName': '/dev/xvda'}], ...}], 'ResponseMetadata': {...}}"
(The generated ami-/snap- ids, the unique name token, the account id and the timestamps are per-run values; the divergence is the 200-with-image where a refusal is required.)

Control steps that passed: each Region's own endpoint does resolve its own AMI id with the configured name/tags and a completed snapshot, and GetImage reports exactly two output AMIs, one per Region with distinct ids — so the defect is specifically one Region's endpoint answering for another Region's AMI id.

## Steps to Reproduce
Replay the behavioral suite and re-run ec2__iam__imagebuilder.ibp-distributed-amis-are-region-scoped-and-outlive-the-deleted-image. Individually:
1. In us-east-1 create an Image Builder component, image recipe, infrastructure configuration and a distribution configuration with distributions for us-east-1 AND us-east-2, then start the pipeline and wait for the image to reach AVAILABLE.
2. imagebuilder:GetImage(imageBuildVersionArn=<build version>) -> image.outputResources.amis has one entry per Region; take id_home (us-east-1) and id_dist (us-east-2).
3. ec2:DescribeImages(ImageIds=[id_dist]) against the us-east-2 endpoint -> returns that image (passes today).
4. ec2:DescribeImages(ImageIds=[id_dist]) against the us-east-1 endpoint -> expect a refusal ('InvalidAMIID.NotFound', "The image id '[<id_dist>]' does not exist"); the emulator answers HTTP 200 with the us-east-2 image.
5. Symmetrically, ec2:DescribeImages(ImageIds=[id_home]) against the us-east-2 endpoint must be refused the same way.
6. Also create a us-east-1 launch template whose ImageId is id_dist and call ec2:RunInstances(LaunchTemplate=..., DryRun=True) in us-east-1 -> expect ('InvalidAMIID.NotFound', "The image id '[<id_dist>]' does not exist") rather than DryRunOperation.
