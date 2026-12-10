Issue-Source: trace-sweep-divergence
Issue-Trace: pipeline-version-display-name-and-alias-move
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pipeline-version-display-name-and-alias-move sagemaker-image-version-alias-listing sagemaker-image-version-update-metadata-and-aliases
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.CreatedBy
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.CreationTime
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.LastModifiedBy
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.LastModifiedTime
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.PipelineArn
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.PipelineDefinition
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.PipelineDisplayName
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.PipelineName
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.PipelineStatus
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.PipelineVersionAliases
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.PipelineVersionDescription
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.PipelineVersionDisplayName
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|$.RoleArn
Issue-Key: sagemaker|DescribePipeline|2xx->4xx|status
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.BaseImage
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.ContainerImage
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.CreationTime
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.Horovod
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.ImageArn
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.ImageVersionArn
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.ImageVersionStatus
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.LastModifiedTime
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.OverrideAliasImageVersion
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.SociImage
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.Version
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|status
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.JobType
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.MLFramework
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.Processor
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.ProgrammingLang
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.ReleaseNotes
Issue-Key: sagemaker|DescribeImageVersion|2xx->4xx|$.VendorGuidance
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# SageMaker describes addressed by version id or alias are refused

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePipeline

## Description
Four independent net-new root causes under the `sagemaker` service heading: a describe that addresses a resource by version id or by alias — both modeled input members — is refused with HTTP 400 instead of returning the version. This issue bundles FOUR causes (Cause 1 of 4 ... Cause 4 of 4) and ALL FOUR must be closed before submitting.

Cause 1 of 4: DescribePipeline refuses a request that names a PipelineVersionId / PipelineVersionAlias.
AWS:      Smithy: DescribePipeline's input declares PipelineVersionId (long, @range min 1) and PipelineVersionAlias (@length 1..128) beside PipelineName, and its output declares PipelineVersionAliases, PipelineVersionDescription and PipelineVersionDisplayName — i.e. addressing a specific version is a first-class part of the operation. It models ResourceNotFound (HTTP 400). Recorded AWS answers 200 with the version's PipelineArn, PipelineDefinition, PipelineStatus=Active, RoleArn, CreatedBy/LastModifiedBy, the timestamps, the alias list and the version display name/description.
Emulator: HTTP 400 with an empty-of-content body — every one of those members is absent.
Why:      a client that pins a pipeline version (or resolves one through an alias such as `approved`) cannot read the definition it is about to run; the whole versioned-pipeline workflow is unusable and the failure arrives as a 400, which reads as a malformed request rather than an unsupported lookup.
Fix:      DescribePipeline's handler must resolve PipelineVersionId / PipelineVersionAlias against pipeline-version state and serialize that version's fields.
Traces:   pipeline-version-display-name-and-alias-move#task#6.

Cause 2 of 4: the same refusal on the post-alias-move describe, where the expected body is the SECOND version.
AWS:      as Cause 1: 200 with the second version's PipelineDefinition, PipelineVersionDisplayName ('V2' in the recording) and the alias list now pointing at it.
Emulator: HTTP 400, all members absent.
Why:      moving an alias between versions is how a client promotes a pipeline; if the describe through the alias fails, a promotion cannot be verified and the deploy gate has nothing to check.
Fix:      as Cause 1, with alias-to-version re-resolution after an alias move; separate replay key, must be re-run.
Traces:   pipeline-version-display-name-and-alias-move#task#10.

Cause 3 of 4: DescribeImageVersion refuses a request addressed by Version number.
AWS:      Smithy: DescribeImageVersion's input declares Version (integer @range min 0) and Alias (@length 1..128) beside the required ImageName, and models ResourceNotFound (HTTP 400). Recorded AWS answers 200 with BaseImage, ContainerImage, ImageArn, ImageVersionArn, ImageVersionStatus=CREATED, Version and the timestamps.
Emulator: HTTP 400 with all of those members absent.
Why:      pinning an image version by number is the normal way to reproduce a build; the refusal makes a pinned deploy impossible even though the version exists and is listed.
Fix:      DescribeImageVersion's handler must resolve the Version member against image-version state.
Traces:   sagemaker-image-version-alias-listing#task#23.

Cause 4 of 4: DescribeImageVersion refuses an alias that was created on the version, reporting it as not found.
AWS:      as Cause 3: an Alias set on a version resolves to it, and the recorded response is the full version body (including the version's metadata members).
Emulator: HTTP 400 with `__type` = `ResourceNotFound` and `Message` = `Could not find alias "<Alias>" of image "<image ARN>".`, for all polling attempts up to the 180s cap — the alias the fixture created is not registered.
Why:      aliases are how a client refers to "the current build" without tracking version numbers; an alias that was just created resolving to not-found breaks every alias-pinned deployment and the poll blocks for its full budget.
Fix:      the alias registration path (CreateImageVersion / UpdateImageVersion alias handling) must store the alias on the version, and DescribeImageVersion must resolve the Alias member against it.
Traces:   sagemaker-image-version-update-metadata-and-aliases#task#16.

## Evidence
Cause 1 — pipeline-version-display-name-and-alias-move#task#6, DescribePipeline: status expected 200, got 400. Missing from the body: PipelineArn, PipelineName, PipelineDisplayName, PipelineDefinition ('{"Version":"2020-12-01","Steps":[{"Name":"FirstGate","Type":"Condition",...}]}'), PipelineStatus 'Active', RoleArn, CreatedBy, LastModifiedBy, CreationTime, LastModifiedTime, PipelineVersionAliases ['approved'], PipelineVersionDescription 'the single Equals gate', PipelineVersionDisplayName 'first-graph'.

Cause 2 — pipeline-version-display-name-and-alias-move#task#10, DescribePipeline: status expected 200, got 400. Same members missing, with the second definition ('SecondGate' / GreaterThanOrEqualTo), PipelineVersionDisplayName 'V2' and PipelineVersionAliases ['approved'].

Cause 3 — sagemaker-image-version-alias-listing#task#23, DescribeImageVersion: status expected 200, got 400. Missing: BaseImage, ContainerImage, CreationTime, Horovod, ImageArn, ImageVersionArn, ImageVersionStatus 'CREATED', LastModifiedTime, OverrideAliasImageVersion, SociImage, Version 1.

Cause 4 — sagemaker-image-version-update-metadata-and-aliases#task#16, DescribeImageVersion: status expected 200, got 400 with {'__type': 'ResourceNotFound', 'Message': 'Could not find alias "<alias>" of image "arn:aws:sagemaker:<region>:<account>:image/<image>".'}; poll capped at 180s. Expected body carried BaseImage, ContainerImage, ImageVersionStatus 'CREATED', JobType 'TRAINING', MLFramework 'PyTorch 2.3', Processor 'CPU', ProgrammingLang 'Python 3.11', ReleaseNotes 'first tagged build', VendorGuidance 'STABLE', Version 1.

## Steps to Reproduce
Cause 1/2: CreatePipeline(P) with one Condition step and a version alias 'approved'; DescribePipeline(PipelineName=P, PipelineVersionAlias='approved') (and by PipelineVersionId) must answer 200 with that version's definition, alias list and version display name. UpdatePipeline to create a second version, move the alias, and repeat — the describe must return the second version.
Cause 3: CreateImage(I) + CreateImageVersion; DescribeImageVersion(ImageName=I, Version=1) must answer 200 with the version body.
Cause 4: create an alias on that version (CreateImageVersion with Aliases, or UpdateImageVersion AliasesToAdd), then DescribeImageVersion(ImageName=I, Alias=<alias>) — must answer 200, not ResourceNotFound.
