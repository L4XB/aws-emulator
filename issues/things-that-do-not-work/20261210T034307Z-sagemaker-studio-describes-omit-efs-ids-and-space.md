Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-space-describe-list-delete
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-space-describe-list-delete sagemaker-space-settings-update sagemaker-studio-user-profile-create-describe-delete sagemaker-studio-user-profile-listing-by-domain studio-domain-user-presigned-url-lifecycle user-profile-update-execution-role
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeSpace|2xx->2xx|$.SpaceSettings.SpaceStorageSettings
Issue-Key: sagemaker|ListSpaces|2xx->2xx|$.Spaces[*].SpaceSettingsSummary.SpaceStorageSettings
Issue-Key: sagemaker|DescribeDomain|2xx->2xx|$.HomeEfsFileSystemId
Issue-Key: sagemaker|DescribeUserProfile|2xx->2xx|$.UserSettings.AutoMountHomeEFS
Issue-Related: 20261210T034307Z-sagemaker-update-operations-are-accepted-but-never-change.md
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# SageMaker Studio describes omit EFS ids and space storage settings

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSpace

## Description
Five independent net-new root causes under the `sagemaker` service heading: Studio describe/list responses omit members the model declares, all in the domain/space/user-profile storage-identity area. This issue bundles FIVE causes (Cause 1 of 5 ... Cause 5 of 5) and ALL FIVE must be closed before submitting.

Cause 1 of 5: DescribeSpace omits SpaceSettings.SpaceStorageSettings.
AWS:      Smithy: DescribeSpace's output declares SpaceSettings, and SpaceStorageSettings is a structure carrying EbsStorageSettings (the space's EBS volume size). Recorded AWS reports SpaceSettings.SpaceStorageSettings = {'EbsStorageSettings': {'EbsVolumeSizeInGb': <the size the space was created with>}}.
Emulator: the member is absent from the describe although the space was created with an explicit EBS size.
Why:      a client cannot read back the volume size it provisioned, so capacity reporting and a resize's read-modify-write cycle have nothing to read; the value only exists in the caller's own request.
Fix:      DescribeSpace's serializer / space state must store and emit SpaceStorageSettings inside SpaceSettings.
Traces:   sagemaker-space-describe-list-delete#task#9.

Cause 2 of 5: ListSpaces omits the same storage settings from its summaries.
AWS:      Smithy: ListSpaces' SpaceDetails summaries carry SpaceSettingsSummary, which declares SpaceStorageSettings. Recorded AWS reports Spaces[].SpaceSettingsSummary.SpaceStorageSettings = {'EbsStorageSettings': {'EbsVolumeSizeInGb': <size>}}.
Emulator: the member is absent from every summary.
Why:      the listing is how a client inventories storage across a domain's spaces without one describe per space; with the member missing the inventory is impossible and clients must fall back to N describes (which also omit it, per Cause 1).
Fix:      ListSpaces' summary serializer must project the stored SpaceStorageSettings into SpaceSettingsSummary. It is a separate serializer from Cause 1's and must be fixed and re-replayed on its own.
Traces:   sagemaker-space-describe-list-delete#task#10.

Cause 3 of 5: DescribeDomain omits HomeEfsFileSystemId.
AWS:      Smithy: DescribeDomain's output declares HomeEfsFileSystemId — the EFS file system SageMaker provisions for the domain. Recorded AWS reports a concrete file-system id for a domain in service.
Emulator: the member is absent.
Why:      HomeEfsFileSystemId is how a client finds the domain's EFS file system to back it up, mount it elsewhere, apply a policy to it or delete it during teardown; without it those flows have no handle at all.
Fix:      domain state must mint and store a home EFS file-system id at CreateDomain and DescribeDomain's serializer must emit it.
Traces:   sagemaker-space-settings-update#setup#5.

Cause 4 of 5: DescribeUserProfile omits HomeEfsFileSystemUid and UserSettings.AutoMountHomeEFS.
AWS:      Smithy: DescribeUserProfile's output declares HomeEfsFileSystemUid (EfsUid, @length 0..10, @pattern ^\\d+$) and UserSettings; AutoMountHomeEFS is a UserSettings member whose recorded value for a profile that inherits the domain setting is 'DefaultAsDomain'. Recorded AWS reports a numeric uid and that setting.
Emulator: both are absent.
Why:      the POSIX uid is what identifies the user's files on the domain's EFS volume — tooling that sets ownership, computes quotas or audits home directories needs it; and a client cannot tell whether the home directory is auto-mounted.
Fix:      user-profile state must allocate a numeric EFS uid per profile and default AutoMountHomeEFS to DefaultAsDomain, and the describe serializer must emit both.
Traces:   sagemaker-studio-user-profile-create-describe-delete#task#7.

Cause 5 of 5: the missing HomeEfsFileSystemUid also reproduces on the domain-listing and presigned-URL profiles, where UserSettings is present but the uid is not.
AWS:      as Cause 4: HomeEfsFileSystemUid is always reported for an InService profile.
Emulator: absent on three further fixtures' profiles.
Why:      as Cause 4; this cluster shows the gap is in the profile record itself and not specific to one creation path.
Fix:      the same uid allocation as Cause 4, verified on profiles created through the listing and presigned-URL flows.
Traces:   sagemaker-studio-user-profile-listing-by-domain#task#8 (cluster also covers studio-domain-user-presigned-url-lifecycle#task#7 and user-profile-update-execution-role#task#12).

## Evidence
Cause 1 — sagemaker-space-describe-list-delete#task#9, DescribeSpace, 200 vs 200:
  $.SpaceSettings.SpaceStorageSettings expected {'EbsStorageSettings': {'EbsVolumeSizeInGb': 5}}, got None.
  (the same step also reported $.Url; the emulator's Url names the host and port it is reached on, which is a per-environment value and is NOT part of this finding.)

Cause 2 — sagemaker-space-describe-list-delete#task#10, ListSpaces, 200 vs 200:
  $.Spaces[0].SpaceSettingsSummary.SpaceStorageSettings expected {'EbsStorageSettings': {'EbsVolumeSizeInGb': 5}}, got None.

Cause 3 — sagemaker-space-settings-update#setup#5, DescribeDomain, 200 vs 200:
  $.HomeEfsFileSystemId expected present (shaped), got None.

Cause 4 — sagemaker-studio-user-profile-create-describe-delete#task#7, DescribeUserProfile, 200 vs 200:
  $.HomeEfsFileSystemUid expected present (shaped), got None; $.UserSettings.AutoMountHomeEFS expected 'DefaultAsDomain', got None.

Cause 5 — sagemaker-studio-user-profile-listing-by-domain#task#8, DescribeUserProfile, 200 vs 200:
  $.HomeEfsFileSystemUid expected present (shaped), got None; reproduced on studio-domain-user-presigned-url-lifecycle#task#7 and user-profile-update-execution-role#task#12.

## Steps to Reproduce
Cause 1/2: CreateDomain, CreateSpace with SpaceSettings.SpaceStorageSettings.EbsStorageSettings.EbsVolumeSizeInGb=5, wait InService; DescribeSpace must report SpaceStorageSettings and ListSpaces must report it inside Spaces[].SpaceSettingsSummary.
Cause 3: CreateDomain, wait InService, DescribeDomain — HomeEfsFileSystemId must be present.
Cause 4/5: CreateUserProfile in that domain, wait InService, DescribeUserProfile — HomeEfsFileSystemUid must be a numeric string and UserSettings.AutoMountHomeEFS must be 'DefaultAsDomain'; repeat for profiles created in the listing and presigned-URL flows.
