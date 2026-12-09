Issue-Source: trace-sweep-divergence
Issue-Trace: image-storage-class-update-validation
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: image-storage-class-update-validation scanning-configuration-lookup-name-bounds image-scan-findings-request-validation ecr-create-repository-tag-count-limit ecr-repository-creation-template-create-parameter-refusals ecr-repository-creation-template-kms-key-arn-form api-lifecycle-preview-request-bounds get-lifecycle-policy-preview-parameter-refusals
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|UpdateImageStorageClass|4xx->4xx|$.message
Issue-Key: ecr|BatchGetRepositoryScanningConfiguration|4xx->4xx|$.message
Issue-Key: ecr|DescribeImageScanFindings|4xx->4xx|$.__type
Issue-Key: ecr|CreateRepository|4xx->4xx|$.message
Issue-Key: ecr|CreateRepositoryCreationTemplate|4xx->4xx|$.message
Issue-Key: ecr|StartLifecyclePolicyPreview|4xx->4xx|$.message
Issue-Key: ecr|GetLifecyclePolicyPreview|4xx->4xx|$.__type
Issue-Key: ecr|GetLifecyclePolicyPreview|4xx->4xx|$.message
Issue-Key: ecr|BatchGetRepositoryScanningConfiguration|2xx->2xx|$.scanningConfigurations[*]
Issue-Related: 20261209T111205Z-ecr-invalidparameterexception-constraint-messages-diverge-from-aws-across.md
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# ecr: request refusals pick the wrong error type and emulator-authored messages, and a scanning lookup returns an extra entry (8 causes)

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateImageStorageClass

## Description
Eight net-new root causes in the ecr emulator. Unlike the pure message-wording family (filed separately in the "InvalidParameterException constraint messages diverge" bundle), these are refusals whose ERROR TYPE and/or whose semantic explanation are wrong, plus one response-content divergence on the same operation as cause 2. Each must be closed separately; re-replay every fixture#step named under Traces.

=== Cause 1 of 8: UpdateImageStorageClass refuses an empty imageId with an emulator-authored sentence ===
AWS: Smithy: UpdateImageStorageClass.imageId -> ImageIdentifier{imageDigest, imageTag}, required; modeled errors InvalidParameterException 400, ImageNotFoundException 400, RepositoryNotFoundException 400, ImageStorageClassUpdateNotSupportedException 400. Recorded message for an ImageIdentifier carrying neither member: "Invalid parameter at 'imageIdentifier' failed to satisfy constraint: 'must not be empty'" — the whole sentence is fixed text; the only request-derived part is the member name 'imageIdentifier' (AWS names the SHAPE-derived member, not the input member 'imageId').
Emulator: 400 InvalidParameterException with message 'an image identifier must carry an imageDigest, an imageTag, or both' — a hand-authored explanation that follows neither AWS's "Invalid parameter at '<member>' failed to satisfy constraint: '<clause>'" template nor its member name.
Why: a client that parses the refusal to learn WHICH member was rejected gets no member name at all, and message-matching clients see an unrecognised sentence for a correctly-refused request.
Fix: UpdateImageStorageClass's input validation — refuse the empty ImageIdentifier through ECR's shared constraint formatter with member 'imageIdentifier' and clause 'must not be empty'.
Traces: image-storage-class-update-validation#task#4 (same cluster: #task#5).

=== Cause 2 of 8: BatchGetRepositoryScanningConfiguration refuses an empty repositoryNames list with a length clause instead of AWS's emptiness clause ===
AWS: Smithy: BatchGetRepositoryScanningConfiguration.repositoryNames -> ScanningConfigurationRepositoryNameList, required, @length min 1 max 25; InvalidParameterException 400. Recorded message: "Invalid parameter at 'RepositoryNameList' failed to satisfy constraint: 'Must not be empty'" — AWS names the LIST SHAPE 'RepositoryNameList' (not the input member 'repositoryNames') and uses the capitalised clause 'Must not be empty'; both are fixed text.
Emulator: 400 InvalidParameterException with "Invalid parameter at 'repositoryNames' failed to satisfy constraint: 'Member must have length greater than or equal to 1'" — it renders the generic list-minimum clause against the member name.
Why: an empty-input guard in a client that branches on the 'Must not be empty' clause (to distinguish "you sent nothing" from "an element is malformed") cannot tell the two apart.
Fix: BatchGetRepositoryScanningConfiguration's input validation — special-case the empty list to AWS's shape-named 'Must not be empty' refusal rather than the generic @length-minimum clause.
Traces: scanning-configuration-lookup-name-bounds#task#3 (same cluster: #task#4, #task#7).

=== Cause 3 of 8: DescribeImageScanFindings answers InvalidParameterException where AWS answers ImageNotFoundException for an empty imageId ===
AWS: Smithy: DescribeImageScanFindings.imageId -> ImageIdentifier, required; modeled errors include BOTH ImageNotFoundException 400 and InvalidParameterException 400. Recorded behavior: an ImageIdentifier with neither imageDigest nor imageTag is not a parameter refusal — AWS resolves it as a lookup miss and answers __type ImageNotFoundException with "The image with imageId {imageDigest:'null', imageTag:'null'} does not exist within the repository with name '<repositoryName>' in the registry with id '<registryId>'". Fixed text: "The image with imageId {imageDigest:'", "', imageTag:'", "'} does not exist within the repository with name '", "' in the registry with id '"; the variables are the two identifier members (rendered as the literal null when absent), the repository name from the request and the registry id from the request/account.
Emulator: 400 with __type InvalidParameterException and the message 'an image identifier must carry an imageDigest, an imageTag, or both'.
Why: the error CODE is what SDKs and retry/branch logic dispatch on. A client catching ImageNotFoundException to treat "no such image" as a soft miss instead sees a hard parameter error and fails the call, and the diagnostic loses the repository and registry it looked in.
Fix: DescribeImageScanFindings' handler/lookup ordering — do not pre-validate the ImageIdentifier's emptiness; resolve it against repository state and raise ImageNotFoundException with AWS's sentence when nothing matches.
Traces: image-scan-findings-request-validation#task#7.

=== Cause 4 of 8: CreateRepository's over-the-limit tag refusal replaces AWS's fixed sentence with a computed one ===
AWS: Smithy: CreateRepository.tags -> TagList; InvalidParameterException 400 is modeled. Recorded message when the request carries more tags than a repository admits: 'The number of tags exceeds the limit' — the entire sentence is FIXED text; it contains no count and no limit.
Emulator: 400 with 'the request would leave 51 tags on the resource; the maximum number of tags that can be applied to a repository is 50' — a computed sentence embedding the submitted count and the limit, in the emulator's own words.
Why: a client matching AWS's fixed sentence (or logging it for an operator runbook) sees text AWS never emits, and the emulator's phrasing ("would leave ... on the resource") describes a tag-update semantic AWS's create-time refusal does not.
Fix: CreateRepository's tag validation — emit AWS's fixed 'The number of tags exceeds the limit' sentence for the tag-count refusal.
Traces: ecr-create-repository-tag-count-limit#task#1.

=== Cause 5 of 8: CreateRepositoryCreationTemplate's resourceTags refusal reuses CreateRepository's computed sentence ===
AWS: Smithy: CreateRepositoryCreationTemplate.resourceTags -> TagList; InvalidParameterException 400. Recorded message: "Invalid parameter at 'resourceTags' failed to satisfy constraint: 'must not exceed 50 resource tags'" — AWS uses its "Invalid parameter at '<member>' failed to satisfy constraint: '<clause>'" template here, with member 'resourceTags' and the fixed clause 'must not exceed 50 resource tags'.
Emulator: the same computed sentence as cause 4 — 'the request would leave 51 tags on the resource; the maximum number of tags that can be applied to a repository is 50' — i.e. the template path shares CreateRepository's tag guard instead of having its own.
Why: the refusal names neither the rejected member nor the template resource, so a client cannot tell which of a template's two tag-bearing concepts was over the limit.
Fix: CreateRepositoryCreationTemplate's resourceTags validation — refuse through the shared constraint formatter with member 'resourceTags' and AWS's clause, not via the repository tag guard.
Traces: ecr-repository-creation-template-create-parameter-refusals#task#2 (same cluster: #task#3, ecr-repository-creation-template-kms-key-arn-form#task#2).

=== Cause 6 of 8: StartLifecyclePolicyPreview's duplicate-rulePriority refusal is worded by the emulator ===
AWS: Smithy: StartLifecyclePolicyPreview.lifecyclePolicyText -> LifecyclePolicyText; InvalidParameterException 400. Recorded message: "Invalid parameter at 'LifecyclePolicyText' failed to satisfy constraint: 'Lifecycle policy validation failure: Duplicate priority in multiple rules'" — note the member is rendered with a capital L ('LifecyclePolicyText') and the clause is FIXED text that names no priority value.
Emulator: 400 with "Invalid parameter at 'LifecyclePolicyText' failed to satisfy constraint: 'Lifecycle policy validation failure: Duplicate rulePriority 3; a rulePriority is unique within a policy.'" — it substitutes its own sentence and interpolates the offending priority.
Why: a client that classifies lifecycle-policy validation failures by the clause after 'Lifecycle policy validation failure: ' (ECR publishes a closed set of these) cannot match the emulator's text, so a duplicate-priority policy is reported as an unknown policy error.
Fix: the lifecycle-policy validator used by StartLifecyclePolicyPreview (and PutLifecyclePolicy) — emit AWS's fixed 'Duplicate priority in multiple rules' clause.
Traces: api-lifecycle-preview-request-bounds#task#4.

=== Cause 7 of 8: GetLifecyclePolicyPreview answers LifecyclePolicyPreviewNotFoundException for an invalid nextToken instead of refusing the token ===
AWS: Smithy: GetLifecyclePolicyPreview.nextToken -> NextToken; modeled errors InvalidParameterException 400, LifecyclePolicyPreviewNotFoundException 400, RepositoryNotFoundException 400. Recorded behavior: an unparseable nextToken is rejected BEFORE preview existence is considered — __type InvalidParameterException with "Invalid parameter at 'NextToken' failed to satisfy constraint: 'Invalid next token provided'" (member rendered 'NextToken', clause fixed text).
Emulator: 400 with __type LifecyclePolicyPreviewNotFoundException and "Lifecycle policy preview does not exist for the repository with name '<repositoryName>' in the registry with id '<registryId>'" — it skips token validation and reports the preview as missing.
Why: the two codes mean opposite things to a paginating client: InvalidParameterException says "your token is corrupt, restart the page walk", while LifecyclePolicyPreviewNotFoundException says "the preview you were walking is gone". A client that drops its results and re-runs StartLifecyclePolicyPreview on the wrong one loses or duplicates work.
Fix: GetLifecyclePolicyPreview's handler — validate/decode nextToken first and raise InvalidParameterException with AWS's sentence, before the preview-existence lookup.
Traces: get-lifecycle-policy-preview-parameter-refusals#task#7.

=== Cause 8 of 8: BatchGetRepositoryScanningConfiguration returns one scanningConfigurations entry per request element instead of one per repository ===
AWS: Smithy: BatchGetRepositoryScanningConfiguration.repositoryNames -> ScanningConfigurationRepositoryNameList (required, @length 1..25); output scanningConfigurations -> RepositoryScanningConfigurationList plus failures. Recorded behavior only: for the recorded request the response carries exactly ONE scanningConfigurations entry, with no second element. Hypothesis: the request names the same repository more than once and AWS collapses repeated names to a single configuration entry.
Emulator: the same 200 response carries a SECOND entry ({repositoryArn, repositoryName, scanOnPush:false, scanFrequency:'MANUAL', appliedScanFilters:[]}) that the recording does not contain.
Why: a client that counts scanningConfigurations against the set of repositories it asked about, or that zips the two lists, mis-pairs configurations and can attribute one repository's scan settings to another.
Fix: the BatchGetRepositoryScanningConfiguration handler's result projection — emit one entry per distinct repository resolved, not one per requested list element. Note the related OPEN issue 20261103T040949Z-ecr-control-plane-representation-diverges-describerepositories-deduplicates-repeated.md, whose cause 1 covers the OPPOSITE projection defect on DescribeRepositories (duplicates dropped where AWS keeps them); it does not cover this operation, and the two projections must be reconciled against each operation's own recording.
Traces: scanning-configuration-lookup-name-bounds#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator: 103 fixtures, 778 steps, 677 passed, 101 mismatched, score 87.0%. All eight clusters are verdict=mismatch.

1) image-storage-class-update-validation#task#4 (UpdateImageStorageClass, 400->400, key $.message)
   Expected: "Invalid parameter at 'imageIdentifier' failed to satisfy constraint: 'must not be empty'"
   Actual:   'an image identifier must carry an imageDigest, an imageTag, or both'
   Also affected: #task#5.

2) scanning-configuration-lookup-name-bounds#task#3 (BatchGetRepositoryScanningConfiguration, 400->400, key $.message)
   Expected: "Invalid parameter at 'RepositoryNameList' failed to satisfy constraint: 'Must not be empty'"
   Actual:   "Invalid parameter at 'repositoryNames' failed to satisfy constraint: 'Member must have length greater than or equal to 1'"
   Also affected: #task#4, #task#7.

3) image-scan-findings-request-validation#task#7 (DescribeImageScanFindings, 400->400, keys $.__type,$.message)
   Expected: __type 'ImageNotFoundException'; message "The image with imageId {imageDigest:'null', imageTag:'null'} does not exist within the repository with name '<repo>' in the registry with id '<registryId>'"
   Actual:   __type 'InvalidParameterException'; message 'an image identifier must carry an imageDigest, an imageTag, or both'

4) ecr-create-repository-tag-count-limit#task#1 (CreateRepository, 400->400, key $.message)
   Expected: 'The number of tags exceeds the limit'
   Actual:   'the request would leave 51 tags on the resource; the maximum number of tags that can be applied to a repository is 50'

5) ecr-repository-creation-template-create-parameter-refusals#task#2 (CreateRepositoryCreationTemplate, 400->400, key $.message)
   Expected: "Invalid parameter at 'resourceTags' failed to satisfy constraint: 'must not exceed 50 resource tags'"
   Actual:   the same computed sentence as (4).
   Also affected: #task#3, ecr-repository-creation-template-kms-key-arn-form#task#2.

6) api-lifecycle-preview-request-bounds#task#4 (StartLifecyclePolicyPreview, 400->400, key $.message)
   Expected: "Invalid parameter at 'LifecyclePolicyText' failed to satisfy constraint: 'Lifecycle policy validation failure: Duplicate priority in multiple rules'"
   Actual:   "Invalid parameter at 'LifecyclePolicyText' failed to satisfy constraint: 'Lifecycle policy validation failure: Duplicate rulePriority 3; a rulePriority is unique within a policy.'"

7) get-lifecycle-policy-preview-parameter-refusals#task#7 (GetLifecyclePolicyPreview, 400->400, keys $.__type,$.message)
   Expected: __type 'InvalidParameterException'; message "Invalid parameter at 'NextToken' failed to satisfy constraint: 'Invalid next token provided'"
   Actual:   __type 'LifecyclePolicyPreviewNotFoundException'; message "Lifecycle policy preview does not exist for the repository with name '<repo>' in the registry with id '000000000000'"

8) scanning-configuration-lookup-name-bounds#task#9 (BatchGetRepositoryScanningConfiguration, 200->200, key $.scanningConfigurations[1])
   Expected: no scanningConfigurations[1] (exactly one entry)
   Actual:   an extra entry {'repositoryArn': 'arn:aws:ecr:us-west-2:000000000000:repository/<repo>', 'repositoryName': '<repo>', 'scanOnPush': False, 'scanFrequency': 'MANUAL', 'appliedScanFilters': []}

Smithy consulted: UpdateImageStorageClass / DescribeImageScanFindings both require imageId -> ImageIdentifier and both model ImageNotFoundException (400) alongside InvalidParameterException (400); BatchGetRepositoryScanningConfiguration.repositoryNames -> ScanningConfigurationRepositoryNameList @length 1..25; GetLifecyclePolicyPreview models InvalidParameterException AND LifecyclePolicyPreviewNotFoundException, both httpError 400; CreateRepositoryCreationTemplate.resourceTags -> TagList.

## Steps to Reproduce
Against the booted emulator, region us-west-2, with one repository R created first (aws ecr create-repository --repository-name R):

Cause 1: aws ecr update-image-storage-class --repository-name R --image-id '{}' --target-storage-class <class>
         -> 400; $.message must be "Invalid parameter at 'imageIdentifier' failed to satisfy constraint: 'must not be empty'".
Cause 2: aws ecr batch-get-repository-scanning-configuration --repository-names    (empty list)
         -> 400; $.message must be "Invalid parameter at 'RepositoryNameList' failed to satisfy constraint: 'Must not be empty'".
Cause 3: aws ecr describe-image-scan-findings --repository-name R --image-id '{}'
         -> 400 with __type ImageNotFoundException and AWS's "The image with imageId {imageDigest:'null', imageTag:'null'} does not exist within the repository with name 'R' in the registry with id '<account>'".
Cause 4: aws ecr create-repository --repository-name R2 --tags <51 Key=..,Value=.. pairs>
         -> 400; $.message must be exactly 'The number of tags exceeds the limit'.
Cause 5: aws ecr create-repository-creation-template --prefix p --applied-for CREATE_ON_PUSH --resource-tags <51 pairs>
         -> 400; $.message must be "Invalid parameter at 'resourceTags' failed to satisfy constraint: 'must not exceed 50 resource tags'".
Cause 6: aws ecr start-lifecycle-policy-preview --repository-name R --lifecycle-policy-text '<policy with two rules sharing rulePriority 3>'
         -> 400; the clause must be 'Lifecycle policy validation failure: Duplicate priority in multiple rules'.
Cause 7: aws ecr start-lifecycle-policy-preview --repository-name R --lifecycle-policy-text <valid policy>; then
         aws ecr get-lifecycle-policy-preview --repository-name R --next-token not-a-token
         -> 400 with __type InvalidParameterException and "Invalid parameter at 'NextToken' failed to satisfy constraint: 'Invalid next token provided'" (today: LifecyclePolicyPreviewNotFoundException).
Cause 8: aws ecr batch-get-repository-scanning-configuration --repository-names R R
         -> 200 with exactly ONE scanningConfigurations entry (today: two).
