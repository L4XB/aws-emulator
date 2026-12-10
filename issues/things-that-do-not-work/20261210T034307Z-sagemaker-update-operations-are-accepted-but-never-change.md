Issue-Source: trace-sweep-divergence
Issue-Trace: hub-update-fields-and-keyword-case
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: hub-update-fields-and-keyword-case sagemaker-hub-update-and-name-filtered-listing sagemaker-image-update-properties sagemaker-image-version-update-metadata-and-aliases notebook-instance-stop-update-start-lifecycle sagemaker-space-settings-update user-profile-update-execution-role sagemaker-model-card-content-then-status-update notebook-instance-presigned-url-lifecycle sagemaker-notebook-instance-stop-then-delete-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeHub|2xx->2xx|$.HubDescription
Issue-Key: sagemaker|DescribeHub|2xx->2xx|$.HubDisplayName
Issue-Key: sagemaker|DescribeHub|2xx->2xx|$.HubSearchKeywords
Issue-Key: sagemaker|DescribeHub|2xx->2xx|$.HubSearchKeywords[*]
Issue-Key: sagemaker|DescribeImage|2xx->2xx|$.Description
Issue-Key: sagemaker|DescribeImage|2xx->2xx|$.DisplayName
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.ContainerImage
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.Horovod
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.JobType
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.MLFramework
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.OverrideAliasImageVersion
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.Processor
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.ProgrammingLang
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.ReleaseNotes
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.SociImage
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.VendorGuidance
Issue-Key: sagemaker|DescribeNotebookInstance|2xx->2xx|$.InstanceMetadataServiceConfiguration.MinimumInstanceMetadataServiceVersion
Issue-Key: sagemaker|DescribeNotebookInstance|2xx->2xx|$.RootAccess
Issue-Key: sagemaker|DescribeNotebookInstance|2xx->2xx|$.VolumeSizeInGB
Issue-Key: sagemaker|DescribeSpace|2xx->2xx|$.SpaceDisplayName
Issue-Key: sagemaker|DescribeSpace|2xx->2xx|$.SpaceSettings.SpaceStorageSettings.EbsStorageSettings.EbsVolumeSizeInGb
Issue-Key: sagemaker|DescribeSpace|2xx->2xx|$.Url
Issue-Key: sagemaker|DescribeUserProfile|2xx->2xx|$.HomeEfsFileSystemUid
Issue-Key: sagemaker|DescribeUserProfile|2xx->2xx|$.UserSettings
Issue-Key: sagemaker|UpdateModelCard|2xx->4xx|$.ModelCardArn
Issue-Key: sagemaker|UpdateModelCard|2xx->4xx|status
Issue-Key: sagemaker|DescribeModelCard|2xx->2xx|$.ModelCardStatus
Issue-Key: sagemaker|DescribeModelCard|2xx->2xx|$.ModelCardVersion
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# SageMaker Update operations are accepted but never change the stored resource

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateHub

## Description
Ten independent net-new root causes under the `sagemaker` service heading, one per resource family: the Update (or Create) call answers 200 and the following Describe still reports the pre-update values, so the write is silently dropped. This issue bundles TEN causes (Cause 1 of 10 ... Cause 10 of 10) and ALL TEN must be closed before submitting.

Cause 1 of 10: UpdateHub does not apply HubDescription, HubDisplayName or HubSearchKeywords.
AWS:      Smithy: UpdateHub takes HubDescription, HubDisplayName and HubSearchKeywords and DescribeHub's output declares all three (HubDisplayName @length 0..255, HubDescription @length 0..1023, HubSearchKeywords list 0..50). Recorded AWS answers 200 to the update and the next DescribeHub reports exactly the supplied values.
Emulator: DescribeHub keeps the creation-time description and reports HubDisplayName and HubSearchKeywords as absent after an update that set all three.
Why:      hub metadata is how a client finds and labels a hub; an accepted-but-dropped update means a caller believes its catalogue metadata is published while every reader still sees the old (or no) value, with no error to key off.
Fix:      UpdateHub's handler / hub state must assign the supplied members to the stored hub, and DescribeHub's serializer must emit them.
Traces:   hub-update-fields-and-keyword-case#task#4 (cluster also covers task#6 of that fixture).

Cause 2 of 10: the same UpdateHub write is dropped on the name-filtered-listing path, where the keyword list is also only partially stored.
AWS:      as Cause 1; recorded AWS reports the second description, the second display name and the full replacement keyword list ['beta','gamma'].
Emulator: DescribeHub reports the first description, the first display name, keyword[0] still 'alpha' and keyword[1] absent — so even the list length is the pre-update one.
Why:      a client that replaces a keyword set to re-target hub discovery keeps serving the old keywords and a shorter list, so keyword-filtered listings return the wrong hubs.
Fix:      hub state must REPLACE the stored HubSearchKeywords list with the supplied one (not merge or ignore it) and the describe must serialize the stored list.
Traces:   sagemaker-hub-update-and-name-filtered-listing#task#4.

Cause 3 of 10: UpdateImage does not apply Description or DisplayName.
AWS:      Smithy: UpdateImage takes Description, DisplayName and DeleteProperties, and DescribeImage's output declares Description and DisplayName. Recorded AWS answers 200 and DescribeImage then reports the revised values.
Emulator: DescribeImage still reports the initial description and display name after the update (and again after a second describe).
Why:      Studio surfaces an image by DisplayName; a dropped update leaves users picking the image by a stale label with no indication the rename failed.
Fix:      UpdateImage's handler / image state must assign the supplied members (and honour DeleteProperties) before answering 200.
Traces:   sagemaker-image-update-properties#task#5 (cluster also covers task#7).

Cause 4 of 10: UpdateImageVersion does not apply the version's metadata members.
AWS:      Smithy: UpdateImageVersion takes VendorGuidance, JobType, MLFramework, ProgrammingLang, Processor, Horovod and ReleaseNotes, and DescribeImageVersion's output declares every one of them. Recorded AWS answers 200 and the describe reports VendorGuidance=TO_BE_ARCHIVED together with the metadata set at create time.
Emulator: DescribeImageVersion reports VendorGuidance=NOT_PROVIDED and omits JobType, MLFramework, ProgrammingLang, Processor, Horovod, ReleaseNotes and ContainerImage entirely.
Why:      VendorGuidance is the lifecycle signal (STABLE / TO_BE_ARCHIVED / ARCHIVED) clients use to stop scheduling work on a version; stuck at NOT_PROVIDED, a deprecation never propagates.
Fix:      UpdateImageVersion's handler / image-version state must store the supplied metadata and DescribeImageVersion's serializer must emit all declared members.
Traces:   sagemaker-image-version-update-metadata-and-aliases#task#19.

Cause 5 of 10: UpdateNotebookInstance does not apply VolumeSizeInGB, RootAccess or the IMDS configuration.
AWS:      Smithy: UpdateNotebookInstance takes VolumeSizeInGB (@range 5..16384), RootAccess (enum) and InstanceMetadataServiceConfiguration; DescribeNotebookInstance declares all three. Recorded AWS answers 200 to an update of a Stopped instance and the describe then reports VolumeSizeInGB=6, RootAccess=Disabled and MinimumInstanceMetadataServiceVersion='2'.
Emulator: the describe still reports VolumeSizeInGB=5, RootAccess=Enabled and MinimumInstanceMetadataServiceVersion='1'.
Why:      RootAccess=Disabled and IMDSv2-only are security postures a client sets and then audits; the emulator reports the permissive values after accepting the hardening request, so an audit passes against AWS and fails here — or worse, reads as hardened when it is not.
Fix:      UpdateNotebookInstance's handler / notebook-instance state must assign these members to the stored instance.
Traces:   notebook-instance-stop-update-start-lifecycle#task#7 (cluster also covers task#13).

Cause 6 of 10: UpdateSpace does not apply SpaceDisplayName or the space's EBS storage size.
AWS:      Smithy: UpdateSpace takes SpaceSettings (whose SpaceStorageSettings.EbsStorageSettings.EbsVolumeSizeInGb is the space's volume size) and SpaceDisplayName (NonEmptyString64); DescribeSpace declares both. Recorded AWS reports the second display name and EbsVolumeSizeInGb=10 after the update.
Emulator: DescribeSpace still reports the first display name and EbsVolumeSizeInGb=5.
Why:      a client that grows a space's volume gets a 200 and no growth, so the space runs out of disk with the API claiming the resize was accepted.
Fix:      UpdateSpace's handler / space state must merge the supplied SpaceSettings (including SpaceStorageSettings) and assign SpaceDisplayName.
Traces:   sagemaker-space-settings-update#task#12 (cluster also covers task#14).

Cause 7 of 10: UpdateUserProfile does not apply UserSettings.
AWS:      Smithy: UpdateUserProfile takes UserSettings and DescribeUserProfile declares UserSettings in its output. Recorded AWS reports UserSettings={'ExecutionRole': '<the new role ARN>'} after the update.
Emulator: DescribeUserProfile reports UserSettings absent entirely, so neither the new nor the old execution role is visible.
Why:      the per-profile ExecutionRole determines what a Studio user can do; a client that re-points it cannot verify the change, and tooling that reads UserSettings to render effective permissions sees nothing.
Fix:      UpdateUserProfile's handler / user-profile state must store the supplied UserSettings and the describe serializer must emit the member.
Traces:   user-profile-update-execution-role#task#14 (cluster also covers task#16).

Cause 8 of 10: UpdateModelCard is refused with HTTP 400 for a model card that exists.
AWS:      Smithy: UpdateModelCard takes ModelCardName, Content and ModelCardStatus and models ResourceNotFound / ResourceLimitExceeded / ConflictException (HTTP 400); it returns ModelCardArn. Recorded AWS answers 200 with the card's ARN for a status-only update of an existing card.
Emulator: HTTP 400 with no ModelCardArn in the body.
Why:      the model-card approval workflow (PendingReview -> Approved) cannot advance at all: the update that carries the status transition is rejected, so no card can ever be approved.
Fix:      UpdateModelCard's handler — resolve the existing card and apply a Content-less, status-only update instead of refusing it.
Traces:   sagemaker-model-card-content-then-status-update#task#7.

Cause 9 of 10: because the update is refused, DescribeModelCard reports a stale status and version.
AWS:      Smithy: DescribeModelCard returns ModelCardStatus (enum) and ModelCardVersion (integer); recorded AWS reports ModelCardStatus=Approved and ModelCardVersion=3 after the content update and the status update.
Emulator: ModelCardStatus=PendingReview and ModelCardVersion=2 — the version counter also does not advance for the dropped update.
Why:      a gate that only deploys a model whose card is Approved never fires, and version-pinned consumers read a version that does not exist on AWS's timeline.
Fix:      model-card state must bump ModelCardVersion on every accepted update and the describe must report the stored status; this is state/serializer work distinct from Cause 8's handler refusal.
Traces:   sagemaker-model-card-content-then-status-update#task#8.

Cause 10 of 10: CreateNotebookInstance drops the InstanceMetadataServiceConfiguration supplied at create time.
AWS:      Smithy: InstanceMetadataServiceConfiguration.MinimumInstanceMetadataServiceVersion is a required member of the structure (@pattern ^(1|2)$) and its documentation states that when passed to CreateNotebookInstance an unset value defaults to IMDSv1 — i.e. a value that IS passed must be honoured. Recorded AWS reports MinimumInstanceMetadataServiceVersion='2' on every describe of an instance created with '2'.
Emulator: every DescribeNotebookInstance of such an instance reports '1' — the create-time value is replaced by the default.
Why:      the instance accepts IMDSv1 credentials queries that the caller explicitly disabled; a security baseline check that reads this member sees the instance as non-compliant (and, against the emulator, cannot be made compliant at all).
Fix:      CreateNotebookInstance's handler / notebook-instance state must persist the supplied InstanceMetadataServiceConfiguration rather than defaulting it.
Traces:   notebook-instance-presigned-url-lifecycle#task#3 (cluster also covers notebook-instance-presigned-url-lifecycle#task#8, notebook-instance-stop-update-start-lifecycle#task#3, notebook-instance-stop-update-start-lifecycle#task#5, sagemaker-notebook-instance-stop-then-delete-lifecycle#task#5 and #task#8).

## Evidence
Cause 1 — hub-update-fields-and-keyword-case#task#4, DescribeHub, 200 vs 200:
  $.HubDescription expected 'second description', got 'first description'; $.HubDisplayName expected 'Shared tabular assets', got None; $.HubSearchKeywords expected ['tabular','regression'], got None.

Cause 2 — sagemaker-hub-update-and-name-filtered-listing#task#4, DescribeHub, 200 vs 200:
  $.HubDescription expected 'Hub holding the second description', got 'Hub holding the first description'; $.HubDisplayName expected 'Second display name', got 'First display name'; $.HubSearchKeywords[0] expected 'beta', got 'alpha'; $.HubSearchKeywords[1] expected 'gamma', got None.

Cause 3 — sagemaker-image-update-properties#task#5 (and #task#7), DescribeImage, 200 vs 200:
  $.Description expected 'revised description', got 'initial description'; $.DisplayName expected 'Revised kernel image', got 'Initial kernel image'.

Cause 4 — sagemaker-image-version-update-metadata-and-aliases#task#19, DescribeImageVersion, 200 vs 200:
  $.VendorGuidance expected 'TO_BE_ARCHIVED', got 'NOT_PROVIDED'; ContainerImage, Horovod, JobType, MLFramework, OverrideAliasImageVersion, Processor, ProgrammingLang, ReleaseNotes and SociImage all expected present, got None.

Cause 5 — notebook-instance-stop-update-start-lifecycle#task#7 (and #task#13), DescribeNotebookInstance, 200 vs 200:
  $.InstanceMetadataServiceConfiguration.MinimumInstanceMetadataServiceVersion expected '2', got '1'; $.RootAccess expected 'Disabled', got 'Enabled'; $.VolumeSizeInGB expected 6, got 5.

Cause 6 — sagemaker-space-settings-update#task#12 (and #task#14), DescribeSpace, 200 vs 200:
  $.SpaceDisplayName expected 'analysis area two', got 'analysis area'; $.SpaceSettings.SpaceStorageSettings.EbsStorageSettings.EbsVolumeSizeInGb expected 10, got 5.

Cause 7 — user-profile-update-execution-role#task#14 (and #task#16), DescribeUserProfile, 200 vs 200:
  $.UserSettings expected {'ExecutionRole': 'arn:aws:iam::<account>:role/<role b>'}, got None.

Cause 8 — sagemaker-model-card-content-then-status-update#task#7, UpdateModelCard: status expected 200, got 400; $.ModelCardArn expected the card's ARN, got None.

Cause 9 — sagemaker-model-card-content-then-status-update#task#8, DescribeModelCard, 200 vs 200:
  $.ModelCardStatus expected 'Approved', got 'PendingReview'; $.ModelCardVersion expected 3, got 2.

Cause 10 — notebook-instance-presigned-url-lifecycle#task#3, DescribeNotebookInstance, 200 vs 200:
  $.InstanceMetadataServiceConfiguration.MinimumInstanceMetadataServiceVersion expected '2', got '1'. The same cluster reproduces on five further steps across three fixtures, all on instances created with '2'.

## Steps to Reproduce
Cause 1/2: CreateHub(HubName=H, HubDescription=d1, HubDisplayName=n1, HubSearchKeywords=[k1]); UpdateHub(HubName=H, HubDescription=d2, HubDisplayName=n2, HubSearchKeywords=[k2,k3]); DescribeHub(H) must report d2/n2/[k2,k3].
Cause 3: CreateImage, UpdateImage(Description='revised description', DisplayName='Revised kernel image'), DescribeImage must report the revised values.
Cause 4: CreateImageVersion with JobType/MLFramework/ProgrammingLang/Processor/ReleaseNotes, then UpdateImageVersion(VendorGuidance='TO_BE_ARCHIVED'); DescribeImageVersion must report TO_BE_ARCHIVED plus the create-time metadata.
Cause 5: CreateNotebookInstance, StopNotebookInstance, wait Stopped, UpdateNotebookInstance(VolumeSizeInGB=6, RootAccess='Disabled', InstanceMetadataServiceConfiguration={'MinimumInstanceMetadataServiceVersion':'2'}); DescribeNotebookInstance must report 6/Disabled/'2'.
Cause 6: CreateSpace with EbsVolumeSizeInGb=5, UpdateSpace(SpaceDisplayName='analysis area two', SpaceSettings={'SpaceStorageSettings':{'EbsStorageSettings':{'EbsVolumeSizeInGb':10}}}); DescribeSpace must report both.
Cause 7: CreateUserProfile, UpdateUserProfile(UserSettings={'ExecutionRole': <role B>}); DescribeUserProfile must report UserSettings with role B.
Cause 8/9: CreateModelCard (PendingReview), UpdateModelCard(Content=<new>), then UpdateModelCard(ModelCardStatus='Approved'); the second update must answer 200 with ModelCardArn and DescribeModelCard must report Approved at version 3.
Cause 10: CreateNotebookInstance(..., InstanceMetadataServiceConfiguration={'MinimumInstanceMetadataServiceVersion':'2'}); every DescribeNotebookInstance must report '2'.
