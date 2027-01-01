Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ds__ec2.e2e-managed-ad-with-ldaps-and-resets-lifecycle
Issue-Key: ds__ec2.e2e-managed-ad-with-ldaps-and-resets-lifecycle|phase#6|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Trace-Services: com.amazonaws.directoryservice#DirectoryService_20150416 com.amazonaws.ec2#AmazonEC2
Issue-Commit: 75c95228cb947c32d5f3d1e943817cf78f80426f

# ds__ec2: a Managed Microsoft AD's create chain ends on Stage='Created' instead of 'Active', so the LDAPS/certificate lifecycle behind the Active gate never runs

> _Note: this issue was identified against the code base at commit `75c95228cb947c32d5f3d1e943817cf78f80426f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDirectories

## Description
Cause 1 of 1: in the end-to-end Managed-Microsoft-AD-on-a-CloudFormation-VPC scenario, the directory created by CreateMicrosoftAD leaves the transient Requested/Creating values within seconds and then rests on Stage='Created' with StageReason null; it never reaches 'Active'. A client that polls DescribeDirectories until the stage leaves Requested/Creating — the documented way to wait out a create — therefore reads 'Created' and concludes the directory did not come up, and the whole LDAPS/certificate lifecycle behind the Active gate is unreachable (failing check id: ds__ec2.e2e-managed-ad-with-ldaps-and-resets-lifecycle, killed in phase 2/4 with "directory d-003ba5fe5a ended 'Created': None").

Related OPEN issue that this replay did NOT mark as owning this check, and which therefore does not cover it: 20261102T102235Z-ds-ec2-seven-net-new-root-causes-createmicrosoftad.md (it owns the sibling ds__ec2 short-name/description check and names other CreateMicrosoftAD defects, not the stage chain's resting value). The same defect is grounded for service 'ds' in this same sweep (check ids ds.conditional-forwarder-dns-ip-order-preserved, ds.simple-ad-small-lifecycle-to-active-then-deleted, both killed at the 60 s budget polling for a terminal stage); that issue is filed separately because it carries a different service token, and the two should be closed together. Note also the FIXED issue 20261108T155909Z-ds-ec2-a-fresh-managed-microsoft-ad-leaves.md, which moved the chain off 'Requested -> Active': the walk it added now stops one value short of 'Active'. This is not a refusal reopen — nothing is refused here and the replay reports no status, error-code, message or shape divergence, only the failed Active assertion.

AWS: Smithy (services/service-com-amazonaws-directoryservice-directoryservice-20150416/smithy-model/com-amazonaws-directoryservice-directoryservice-20150416.json) — CreateMicrosoftAD output is {DirectoryId @pattern ^d-[0-9a-f]{10}$} and nothing else, so readiness is observable only through DescribeDirectories -> DirectoryDescriptions[].Stage (enum DirectoryStage = [Requested, Creating, Created, Active, Inoperable, Impaired, Restoring, RestoreFailed, Deleting, Deleted, Failed, Updating]); DirectoryDescription also carries StageReason, LaunchTime and StageLastUpdatedDateTime. Recorded behavior only for the walk's shape: a real Managed Microsoft AD passes through the transient create values and SETTLES on 'Active' — 'Created' is a value the chain passes through, never the value it ends on, and the recording the check was cut from shows 'Active' as the first stage observed once the directory has left 'Creating'. Behind that gate the model also specifies the lifecycle this scenario grades: RegisterCertificate -> CertificateState 'Registered', EnableLDAPS/DescribeLDAPSSettings -> LDAPSStatus 'Enabled', DisableLDAPS -> 'Disabled', DeregisterCertificate -> CertificateDoesNotExistException, DeleteDirectory -> the directory leaves DescribeDirectories and a second DeleteDirectory is refused EntityDoesNotExistException (client, httpError 400, members Message + RequestId).

Emulator: CreateMicrosoftAD answers HTTP 200 with a well-formed d-<10 hex> id; a 2 s-interval DescribeDirectories poll whose predicate is `Stage not in ('Requested','Creating')` returns almost at once with Stage='Created' and StageReason None, and the following assertion `Stage == 'Active'` fails — AssertionError: [phase 2/4 solve] directory d-003ba5fe5a ended 'Created': None. No later probe moves it: the ds-service checks in the same replay poll the same gate for 20-30 s each and are killed at their 60 s budget without ever seeing a terminal stage.

Why: a client cannot complete the standard provisioning recipe (create, wait for the stage to leave Creating, then configure LDAPS). Everything the scenario exists to pin goes unverified: that an Active directory echoes Name/ShortName/Edition='Standard'/Type='MicrosoftAD' and serves two DnsIpAddrs inside the requested subnets' CIDRs; that RegisterCertificate(Type='ClientLDAPS') reaches State 'Registered' and EnableLDAPS(Type='Client') reaches LDAPSStatus 'Enabled'; that DisableLDAPS returns it to 'Disabled' and DeregisterCertificate makes the certificate read back as HTTP 400 CertificateDoesNotExistException with ListCertificates then empty; and that DeleteDirectory releases the directory's ENIs and controllers security group from the VPC, after which a second DeleteDirectory is refused HTTP 400 / Error.Code 'EntityDoesNotExistException' with AWS's wording for that class — fixed text "Directory: '<directoryId>' does not exist. : RequestId: <requestId>", the directory id taken from the request and the RequestId from the response (no run's literal id or request id is part of the template).

Fix: the ds directory-lifecycle state that owns the create chain and the materialisation step the reporting handlers call before DescribeDirectories projects Stage/StageReason/StageLastUpdatedDateTime. The chain must terminate on 'Active', not on 'Created'; keep Requested/Creating observable so the stage-gated refusals still grade, and advance StageLastUpdatedDateTime at each transition.

Traces: ds__ec2.e2e-managed-ad-with-ldaps-and-resets-lifecycle (verdict 'mismatch', phase 2/4 'solve'), not marked ALREADY FILED or OWNED in this replay; corroborated by ds.conditional-forwarder-dns-ip-order-preserved and ds.simple-ad-small-lifecycle-to-active-then-deleted in the same run.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against this checkout: 185/198 passed (93.4%); mismatched 13, errored 0, skipped 0, unloadable 0. Per-service: ds 157/164 (96%) 7 failed, ds__ec2 19/21 (90%) 2 failed, ds__logs 0/1 1 failed, ds__secretsmanager 4/7 3 failed, ds__iam__rds / ds__rds / ds__sns ✓. The other ds__ec2 failure is marked OWNED and skipped; this one is not.

Failing check (under service heading '### ds__ec2'):

  [mismatch] ds__ec2.e2e-managed-ad-with-ldaps-and-resets-lifecycle
    File "check_ds__ec2_e2e_managed_ad_with_ldaps_and_resets_lifecycle.py", line 265, in phase
    AssertionError: [phase 2/4 solve] directory d-003ba5fe5a ended 'Created': None

The failing assertion in the scenario's solve step is:

  d = _poll(lambda: _describe(ds, directory_id),
            lambda x: x['Stage'] not in ('Requested', 'Creating'),
            interval_s=2.0, ...)
  assert d['Stage'] == 'Active', f"directory {directory_id} ended {d['Stage']!r}: {d.get('StageReason')}"

Expected (AWS / the check): the create chain passes through the transient values and the FIRST stage observed once the directory has left 'Requested'/'Creating' is 'Active'; the directory then reports Name/ShortName as submitted, Edition='Standard', Type='MicrosoftAD', VpcSettings.SubnetIds equal to the two derived subnets, and exactly two DnsIpAddrs lying inside those subnets' CIDR blocks. The graded lifecycle then follows: RegisterCertificate(Type='ClientLDAPS') -> ListCertificates State 'Registered'; EnableLDAPS(Type='Client') -> DescribeLDAPSSettings LDAPSStatus 'Enabled'; DisableLDAPS -> 'Disabled'; DeregisterCertificate -> the certificate reads back HTTP 400 'CertificateDoesNotExistException' and ListCertificates is empty; DeleteDirectory -> the directory's ENIs and controllers security group leave the VPC and a second DeleteDirectory is refused HTTP 400 / 'EntityDoesNotExistException' with message "Directory: '<directoryId>' does not exist. : RequestId: <requestId>".

Actual (emulator): the poll returns on its first or second probe (2 s interval) with Stage='Created' and StageReason None, and the Active assertion fails, aborting phases 2-4. No response-level divergence is reported — no wrong status, error code, message or shape; the directory's stage simply never advances past 'Created'. In the same replay, two ds-service checks polling the same gate with terminal sets {'Active'} (20 s interval) and {Active, Inoperable, Impaired, Failed, Deleted} (30 s interval) are both killed at the 60 s per-check budget without ever observing a terminal stage, which shows the value is a resting state rather than a transient the poll merely caught early.

Smithy consulted (services/service-com-amazonaws-directoryservice-directoryservice-20150416/smithy-model/com-amazonaws-directoryservice-directoryservice-20150416.json):
  CreateMicrosoftAD: output {DirectoryId @pattern ^d-[0-9a-f]{10}$} only; errors ClientException(400), DirectoryLimitExceededException(400), InvalidParameterException(400), UnsupportedOperationException(400), ServiceException(500).
  DescribeDirectories: input {DirectoryIds, NextToken, Limit @range min 0}; output {DirectoryDescriptions, NextToken}.
  DirectoryStage = [Requested, Creating, Created, Active, Inoperable, Impaired, Restoring, RestoreFailed, Deleting, Deleted, Failed, Updating]; DirectoryDescription.Stage/StageReason/LaunchTime/StageLastUpdatedDateTime.

Per-run values — the directory id d-003ba5fe5a, the generated domain and short name, the stack/VPC/subnet ids, timestamps and request ids — are not requirements; the requirement is that the create chain ends on 'Active'.

## Steps to Reproduce
1. Boot the emulator and create botocore clients for 'sts', 'cloudformation', 'ec2' and 'ds' against it.
2. Deploy the scenario's three-subnet VPC stack (or build a VPC with three subnets in three AZs with ec2.create_vpc/create_subnet) and derive two subnets in different AZs with ec2.describe_subnets(Filters=[{'Name':'vpc-id','Values':[<vpc>]}]).
3. ds.create_microsoft_ad(Name='<label>.test', ShortName='<SHORT>', Password='<strong password>', Edition='Standard', Description='<text>', VpcSettings={'VpcId': <vpc>, 'SubnetIds': [<subnet A>, <subnet B>]}). Confirm HTTP 200 and a DirectoryId matching ^d-[0-9a-f]{10}$.
4. Poll ds.describe_directories(DirectoryIds=[<id>]) every 2 s until DirectoryDescriptions[0]['Stage'] is not in ('Requested','Creating'), then read the stage. Observed: 'Created' with StageReason None. Expected: 'Active'. Keep polling for several minutes: the stage does not advance.
5. Confirm the gated lifecycle is not itself the defect by forcing the directory Active and walking it: register_certificate(Type='ClientLDAPS') -> list_certificates State 'Registered'; enable_ldaps(Type='Client') -> describe_ldaps_settings LDAPSStatus 'Enabled'; disable_ldaps -> 'Disabled'; deregister_certificate -> the certificate read answers HTTP 400 'CertificateDoesNotExistException' and list_certificates is empty; delete_directory -> the directory's ENIs and controllers security group leave the VPC, and a second delete_directory answers HTTP 400, Code 'EntityDoesNotExistException', Message "Directory: '<directoryId>' does not exist. : RequestId: <requestId>".
6. Fix in the ds directory-lifecycle state / stage materialisation so the create chain terminates on 'Active' (with Requested/Creating still observable and StageLastUpdatedDateTime advancing at each transition), not on 'Created'.
7. Re-replay ds__ec2.e2e-managed-ad-with-ldaps-and-resets-lifecycle and confirm phase 2/4 passes its Active assertion and phases 3-4 grade; close together with the ds-service issue filed in the same sweep for the same stage chain.
