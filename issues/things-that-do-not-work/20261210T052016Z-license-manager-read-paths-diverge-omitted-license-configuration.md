Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-license-configuration-create-read-delete
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-license-configuration-create-read-delete license-manager-license-configuration-update-changes-count-and-status license-manager-create-license-validity-begin-grammar license-manager-create-license-validity-end-length license-manager-license-listed-by-arn-and-sku-filter license-manager-license-tag-lifecycle license-manager-received-licenses-of-own-license
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|GetLicenseConfiguration|2xx->2xx|$.ConsumedLicenseSummaryList[*]
Issue-Key: license-manager|GetLicenseConfiguration|2xx->2xx|$.ConsumedLicensesByStoppedInstances
Issue-Key: license-manager|GetLicenseConfiguration|2xx->2xx|$.DisassociateWhenNotFound
Issue-Key: license-manager|GetLicenseConfiguration|2xx->2xx|$.ManagedResourceSummaryList[*]
Issue-Key: license-manager|ListLicenseConfigurations|2xx->2xx|$.LicenseConfigurations[*].ConsumedLicenseSummaryList[*]
Issue-Key: license-manager|ListLicenseConfigurations|2xx->2xx|$.LicenseConfigurations[*].ConsumedLicensesByStoppedInstances
Issue-Key: license-manager|ListLicenseConfigurations|2xx->2xx|$.LicenseConfigurations[*].DisassociateWhenNotFound
Issue-Key: license-manager|ListLicenseConfigurations|2xx->2xx|$.LicenseConfigurations[*].ManagedResourceSummaryList[*]
Issue-Key: license-manager|CreateLicense|2xx->2xx|$.LicenseArn
Issue-Key: license-manager|GetLicense|2xx->2xx|$.License.Validity.Begin
Issue-Key: license-manager|GetLicense|2xx->2xx|$.License.Validity.End
Issue-Key: license-manager|GetLicense|2xx->2xx|$.License.Status
Issue-Key: license-manager|GetLicense|2xx->2xx|$.License.Version
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: 11bc737b3d99e003e8a0aa7eb543e382d49c306e

# license-manager read paths diverge: omitted license-configuration defaults, non-AWS license ARN, timestamp precision, and a delete never reflected (5 causes)

> _Note: this issue was identified against the code base at commit `11bc737b3d99e003e8a0aa7eb543e382d49c306e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLicenseConfiguration

## Description
Five causes, one family: accepted calls answer 200 but the projection of the resource diverges — modeled summary members are omitted entirely, the license identity is minted in a non-AWS ARN form, validity timestamps are rendered at the wrong precision, and a license's deletion is never reflected in the record a read serves. This issue bundles FIVE causes — a fixer must close all five before submitting.

Cause 1 of 5 — GetLicenseConfiguration omits the configuration's summary scaffolding (fixture license-manager-license-configuration-create-read-delete, step task#2).
AWS: Smithy: GetLicenseConfigurationResponse models `ConsumedLicenseSummaryList` (ConsumedLicenseSummary = {ResourceType: ResourceType enum, ConsumedLicenses: BoxLong}), `ManagedResourceSummaryList` (ManagedResourceSummary = {ResourceType, AssociationCount: BoxLong}) and `DisassociateWhenNotFound` (BoxBoolean). AWS returns these for a freshly created configuration with one entry per counted/managed resource type and zero counts, plus `DisassociateWhenNotFound` false; the recording also carries `ConsumedLicensesByStoppedInstances` = 0, a member this model revision does not declare (recorded behavior only). The recorded consumed summary covers EC2_INSTANCE, RDS, EC2_HOST and SYSTEMS_MANAGER_MANAGED_INSTANCE and the managed summary additionally EC2_AMI; the two recordings in this corpus list them in DIFFERENT orders, so the requirement is the SET of entries (one per resource type, count 0), not their order.
Emulator: all of `ConsumedLicenseSummaryList`, `ManagedResourceSummaryList`, `ConsumedLicensesByStoppedInstances` and `DisassociateWhenNotFound` are absent from the 200 response.
Why: a client reading consumption/association counts gets None instead of zeroed summaries and either crashes or reports 'unknown' where AWS reports 'nothing consumed yet'; `DisassociateWhenNotFound` reads as unset where AWS states the configuration's actual setting.
Fix: the license-configuration record -> response projection used by GetLicenseConfiguration (the summary lists must be synthesised per resource type with zero counts and the boolean/counter defaults emitted).
Traces: license-manager-license-configuration-create-read-delete#task#2.

Cause 2 of 5 — ListLicenseConfigurations omits the same members from each listed element (fixture license-manager-license-configuration-create-read-delete, step task#3).
AWS: Smithy: ListLicenseConfigurationsResponse.LicenseConfigurations targets `LicenseConfigurations`, whose element carries the same ConsumedLicenseSummaryList / ManagedResourceSummaryList / DisassociateWhenNotFound members as the Get projection; the recording shows the same zeroed summaries (and ConsumedLicensesByStoppedInstances 0) on the listed element, again in a different entry order than the Get recording.
Emulator: `$.LicenseConfigurations[0]` is missing all four.
Why: list-then-read clients see a different shape from each path, and a dashboard built on the list projection loses consumption/association counts entirely.
Fix: same projection as cause 1, applied by the list path; it has its own replay step and must be re-replayed separately.
Traces: license-manager-license-configuration-create-read-delete#task#3.

Cause 3 of 5 — CreateLicense returns a license ARN whose Region segment is populated (fixture license-manager-create-license-validity-begin-grammar, step task#2; the cluster also covers license-manager-create-license-validity-end-length#task#3, license-manager-license-listed-by-arn-and-sku-filter#task#1/#task#2, license-manager-license-tag-lifecycle#setup#2 and license-manager-received-licenses-of-own-license#setup#2).
AWS: Smithy: CreateLicenseResponse.LicenseArn targets `Arn` whose @pattern leaves the Region field `{0,63}` — explicitly allowed to be EMPTY — while `CreateLicense.HomeRegion` is the separate @required member that carries the Region. Every other license ARN in this corpus is recorded in the form `arn:aws:license-manager::<account id>:license:l-<id>`: six colon-delimited fields with the Region field EMPTY (see the recorded refusal messages for license resource ARNs in the tag-lifecycle fixture). The license-configuration ARN is NOT the same resource and legitimately carries the Region.
Emulator: the returned ARN puts the request's HomeRegion in the Region field (`arn:aws:license-manager:<region>:<account>:license:l-<id>`), shifting account and resource one field right relative to the AWS form.
Why: the license ARN is the handle every follow-on call takes (GetLicense, DeleteLicense, CreateGrant, TagResource, ListTokens filters). A client that builds the documented AWS form is answered not-found; a client that round-trips the emulator's form writes a Region-bearing ARN into its records and IAM resource conditions that real AWS never matches; positional parsers read the account out of the Region field.
Fix: the shared license-ARN builder in this service's state (the existing open issue cites `license_arn` in the service crate's state.rs passing the region to the ARN helper) — the Region segment must be emitted empty for a license, with HomeRegion carried only on the license body; the license-configuration ARN builder must not change. NOTE: the open behavioral issue 20261209T133430Z-license-manager-createlicense-returns-a-license-arn-carrying-the-home.md describes the same root cause but is grounded in a behavioral check id and carries NO wire replay key, so this fixture step is not covered by it and is filed here.
Traces: license-manager-create-license-validity-begin-grammar#task#2 (plus the five sibling CreateLicense steps listed above).

Cause 4 of 5 — GetLicense renders License.Validity at second precision (fixture license-manager-create-license-validity-begin-grammar, step task#3; the cluster also covers license-manager-create-license-validity-end-length#task#4).
AWS: Smithy: License.Validity targets `DatetimeRange` ('Describes a time range, in ISO8601-UTC format'), whose members target `ISO8601DateTime` with an optional fraction. AWS normalises the stored range and reports it with exactly three fractional digits — `<yyyy-mm-dd>T<hh:mm:ss>.000Z` — regardless of the precision the CreateLicense request used (recorded behavior; the model permits but does not pin the fraction).
Emulator: emits the values with no fractional part at all (`...T00:00:00Z`).
Why: clients that compare the validity range byte-for-byte against what AWS stores, or that parse with a fixed-precision format, diverge on every license read. Careful: this is NOT a global precision switch — the already-fixed issue 'GetLicense still serves a fractional-second License.CreateTime the recorded shape rejects' establishes that License.CreateTime is recorded WITHOUT a fraction, so the fix must be per-member or it regresses that one.
Fix: the License -> response serializer for the Validity members (ISO8601 rendering of the stored DatetimeRange).
Traces: license-manager-create-license-validity-begin-grammar#task#3, license-manager-create-license-validity-end-length#task#4.

Cause 5 of 5 — a deleted license is still read back as live (fixture license-manager-license-tag-lifecycle, step task#17).
AWS: Smithy: `LicenseStatus` includes PENDING_DELETE and DELETED, DeleteLicense returns `LicenseDeletionStatus` + `DeletionDate`, and License.Version carries the record's version. After the fixture's delete, AWS's GetLicense reports `License.Status` = `DELETED` at a version later than the one CreateLicense minted (the recording shows 3; the number is that run's version counter, the requirement is that the mutations advance it and the terminal status is DELETED).
Emulator: GetLicense keeps reporting `Status` = `AVAILABLE` and `Version` = `1`, and the replay's poll never observes DELETED (not in ['DELETED'] after 24 attempts), so the deletion is never reflected in the record at all and the version counter never moves.
Why: a client that deletes a license and then confirms the deletion loops forever or concludes the delete failed; worse, the license stays checkout-able and listable as AVAILABLE, so quota/consumption logic built on status is wrong. Note: if this fixture's delete step is served by an unimplemented handler, that stub's own issue is the upstream cause — the requirement recorded here is the post-delete read.
Fix: DeleteLicense's state transition (set the terminal status and advance the license's version, with the version visible to GetLicense) and the License projection that reports Status/Version.
Traces: license-manager-license-tag-lifecycle#task#17.

## Evidence
Cause 1 — GetLicenseConfiguration (license-manager-license-configuration-create-read-delete#task#2), status 200 both sides; missing from the emulator's body: $.ConsumedLicenseSummaryList[0..3] (expected one {ConsumedLicenses: 0, ResourceType: <type>} per EC2_INSTANCE/RDS/EC2_HOST/SYSTEMS_MANAGER_MANAGED_INSTANCE), $.ManagedResourceSummaryList[0..4] (expected one {AssociationCount: 0, ResourceType: <type>} per EC2_INSTANCE/EC2_HOST/RDS/EC2_AMI/SYSTEMS_MANAGER_MANAGED_INSTANCE), $.ConsumedLicensesByStoppedInstances (expected 0), $.DisassociateWhenNotFound (expected False). All got None. The same cluster covers license-manager-license-configuration-update-changes-count-and-status#task#3 and #task#6.

Cause 2 — ListLicenseConfigurations (license-manager-license-configuration-create-read-delete#task#3), status 200 both sides: $.LicenseConfigurations[0].ConsumedLicenseSummaryList[0..3], .ManagedResourceSummaryList[0..4], .ConsumedLicensesByStoppedInstances (0) and .DisassociateWhenNotFound (False) all missing (None). Entry order differs from cause 1's recording, so order is not the requirement.

Cause 3 — CreateLicense (license-manager-create-license-validity-begin-grammar#task#2), status 200 both sides: expected a LicenseArn of the recorded license form 'arn:aws:license-manager::<account>:license:l-<id>' (Region field EMPTY); actual 'arn:aws:license-manager:us-west-2:000000000000:license:l-a47175be57a214a75f3be40799c1930a' — us-west-2/000000000000/the id are that run's values; the defect is the non-empty Region field.

Cause 4 — GetLicense (license-manager-create-license-validity-begin-grammar#task#3), status 200 both sides: $.License.Validity.Begin expected '<...>T00:00:00.000Z', got '<...>T00:00:00Z'; $.License.Validity.End likewise ('.000Z' vs no fraction). The recorded dates are the fixture's; the requirement is the three-digit fraction.

Cause 5 — GetLicense (license-manager-license-tag-lifecycle#task#17), status 200 both sides: $.License.Status expected 'DELETED', got 'AVAILABLE' (poll: not in ['DELETED'] after 24 attempts); $.License.Version expected a version advanced past the minted one (recording: '3'), got '1'.

## Steps to Reproduce
1. Boot the emulator and point a license-manager client at it.
2. Causes 1 and 2: CreateLicenseConfiguration (e.g. LicenseCountingType=vCPU), then GetLicenseConfiguration on the returned ARN and ListLicenseConfigurations. Both 200 responses omit ConsumedLicenseSummaryList, ManagedResourceSummaryList, ConsumedLicensesByStoppedInstances and DisassociateWhenNotFound; AWS returns one zeroed summary entry per resource type on both paths plus the counter and the boolean.
3. Cause 3: call CreateLicense with all required members and HomeRegion=<the client's region>; split the returned LicenseArn on ':'. The emulator yields ['arn','aws','license-manager','<region>','<account>','license','l-<id>']; AWS yields ['arn','aws','license-manager','','<account>','license','l-<id>'].
4. Cause 4: GetLicense on that ARN and inspect License.Validity.Begin/End — the emulator emits second precision, AWS emits exactly three fractional digits ('.000Z'). Check License.CreateTime at the same time: it must stay fraction-free (an earlier fixed issue covers that), so do not flip a global precision switch.
5. Cause 5: run the license tag lifecycle to its delete step, then poll GetLicense. The emulator keeps reporting Status AVAILABLE at Version 1; AWS reports Status DELETED at an advanced Version.
6. Re-replay license-manager-license-configuration-create-read-delete (task#2, task#3), license-manager-create-license-validity-begin-grammar (task#2, task#3) and license-manager-license-tag-lifecycle (task#17).
