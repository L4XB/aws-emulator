Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: license-manager.create-token-with-four-token-properties-rejected
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager.create-token-with-four-token-properties-rejected|run#7|AssertionError|assert license_arn.startswith(f"arn:aws:license-manager::{ctx.account}:license:l-"), (
Issue-Commit: 0019dbc8671fec2411fc53333a8fd54fb5647725

# CreateLicense returns a license ARN carrying the home Region in its Region segment; AWS license ARNs have an empty Region segment

> _Note: this issue was identified against the code base at commit `0019dbc8671fec2411fc53333a8fd54fb5647725`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLicense

## Description
Cause 1 of 1: the ARN minted for a license puts a Region token in the ARN's Region segment, so every license identity this service hands back is one segment off from the AWS form. Failing check ids: license-manager.create-token-with-four-token-properties-rejected.

AWS: a License Manager *license* is a global resource whose Region is carried as the license body's `HomeRegion` member, not in its ARN. Its ARN is `arn:<partition>:license-manager::<account-id>:license:l-<id>` — six colon-delimited fields with the Region field EMPTY, the account id of the caller in the account field, and the resource `license:l-<id>`. Smithy (services/service-com-amazonaws-licensemanager-awslicensemanager/smithy-model/com-amazonaws-licensemanager-awslicensemanager.json): `CreateLicense.LicenseArn` targets `Arn` with pattern `^arn:aws[a-zA-Z-]*:[A-Za-z0-9][A-Za-z0-9_/.-]{0,62}:[A-Za-z0-9_/.-]{0,63}:[A-Za-z0-9_/.-]{0,63}:[A-Za-z0-9][A-Za-z0-9:_/+=,.@-]{0,1023}$` — the Region field is `{0,63}`, i.e. the model explicitly permits it to be empty; `CreateLicense.HomeRegion` is the separate @required member that carries the Region. The model does not pin the segment layout further, so for the layout itself this is recorded behavior only: the recording of this operation returns an ARN whose third field after the service is empty and whose next field is the caller's account id, and the replayed check asserts `arn:aws:license-manager::<account>:license:l-` as the prefix. (The sibling resource is NOT the same: a license *configuration* ARN does carry the Region, `arn:<partition>:license-manager:<region>:<account>:license-configuration:lic-<id>` — only the license ARN omits it.)

Emulator: CreateLicense returns an ARN whose fields are `['arn', 'aws', 'license-manager', '<region>', '<account>']` — the request's `HomeRegion` has been written into the Region segment, which shifts the account id and the resource into the wrong fields relative to the AWS form. The replay reports `AssertionError: CreateLicense returned an ARN of unexpected shape: ['arn', 'aws', 'license-manager', 'us-west-2', '000000000000']` (the region and account values there are this run's; the requirement is the empty Region field, not those values). The handler comments the choice deliberately ("A license belongs to the Region the request named as its home, so that is the Region segment of its ARN"), so it is not an accident of formatting, and the same helper backs every other license ARN the service emits, so GetLicense, ListLicenses, ListTokens, the grant operations and CloudFormation physical ids all report the same non-AWS form.

Why: the license ARN is the resource's identity and the handle every follow-on call takes (`GetLicense`, `CreateToken`, `DeleteLicense`, `CreateGrant`, `ListTokens` filters, `TagResource`). A client that builds or validates a license ARN from the AWS form — the documented `arn:aws:license-manager::<account>:license:l-...` — constructs an ARN this emulator has never stored and is answered not-found, while a client that round-trips the emulator's ARN writes a Region-bearing ARN into its own records and IAM resource conditions that real AWS will not match. Code that parses the ARN positionally reads the account id out of the Region field and the resource out of the account field.

Fix: the license ARN construction in this service's state, `license_arn` (and the constant documenting the form it builds), which every license-minting and license-reporting handler calls — the Region segment must be emitted empty for a license, with `HomeRegion` carried only on the license body; the license-configuration ARN builder, which legitimately carries the Region, must not change.

Traces: license-manager.create-token-with-four-token-properties-rejected (the CreateLicense step preceding the token work). Citations: services/service-com-amazonaws-licensemanager-awslicensemanager/src/state.rs:1993-2001 (`license_arn` passes `region` to `engine::emulator_arn`) and :74-76 (`LICENSE_ARN_RESOURCE_PREFIX` doc asserting `arn:aws:license-manager:<home region>:<account>:license:l-<32 hex>`); services/service-com-amazonaws-licensemanager-awslicensemanager/src/ops/create_license.rs:210-213. Note: the two already-filed CloudFormation License Manager checks (owned by 20261209T124555Z-cloudformation-license-manager-...md) assert the same empty-Region license ARN prefix, so this cause will also be exercised there once that issue's resource type is registered.

## Evidence
Expected (AWS, and what the replayed check asserts): CreateLicense's `LicenseArn` begins `arn:aws:license-manager::<caller account id>:license:l-` — the Region field EMPTY, account id in the account field, resource `license:l-<id>`; the Region the caller asked for is reported only as the license's `HomeRegion`.

Actual (emulator): the Region field is populated with the request's `HomeRegion`, so the ARN's first five fields are `['arn', 'aws', 'license-manager', '<home region>', '<account id>']` and the resource is pushed one field right. Replay output: `AssertionError: CreateLicense returned an ARN of unexpected shape: ['arn', 'aws', 'license-manager', 'us-west-2', '000000000000']` (us-west-2/000000000000 are this run's region and account; the defect is the non-empty Region field, not those values). Source: services/service-com-amazonaws-licensemanager-awslicensemanager/src/state.rs:1995 `pub fn license_arn(region: &str, id: &str) -> String { ::engine::emulator_arn(ARN_SERVICE, region, ...) }`.

No status or error-code divergence: the call succeeded with HTTP 200; only the returned ARN's shape diverges.

## Steps to Reproduce
1. Boot the emulator and point a botocore license-manager client at it.
2. Call CreateLicense with the required body: LicenseName, ProductName, ProductSKU, Issuer={Name:...}, HomeRegion=<the client's region>, Validity={Begin,End}, Entitlements=[{Name:'Seats',Unit:'Count',MaxCount:3,AllowCheckIn:true}], Beneficiary=<account id>, ConsumptionConfiguration={RenewType:'None',ProvisionalConfiguration:{MaxTimeToLiveInMinutes:60}}, ClientToken=<uuid>.
3. Inspect the returned `LicenseArn`: split it on ':'. The emulator yields ['arn','aws','license-manager','<home region>','<account>','license','l-<32 hex>']; AWS yields ['arn','aws','license-manager','','<account>','license','l-<32 hex>'].
4. Equivalently: `LicenseArn.startswith(f"arn:aws:license-manager::{account}:license:l-")` is True on AWS and False on the emulator.
5. Replay the behavioral check license-manager.create-token-with-four-token-properties-rejected; it fails at this assertion before reaching any CreateToken call.
