Issue-Source: trace-sweep-divergence
Issue-Trace: workspaces-instances-catalog-list-instance-types
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-instances-catalog-list-instance-types
Issue-Shape-Id: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Key: workspaces-instances|ListInstanceTypes|2xx->2xx|$.InstanceTypes[*]
Issue-Commit: 813bb428f8a20b46a5023781363f3d69fd5e36ae

# workspaces-instances ListInstanceTypes serves an empty instance-type catalog

> _Note: this issue was identified against the code base at commit `813bb428f8a20b46a5023781363f3d69fd5e36ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceTypes

## Description
Cause 1 of 1: ListInstanceTypes answers HTTP 200 but reports none of the instance types the service's catalog holds, so the operation's whole payload is absent while the status says success.

AWS: ListInstanceTypes (Smithy: com.amazonaws.workspacesinstances#ListInstanceTypes, @readonly, @paginated{inputToken=NextToken, outputToken=NextToken, pageSize=MaxResults, items=InstanceTypes}) returns ListInstanceTypesResponse whose member InstanceTypes (target InstanceTypes, list of InstanceTypeInfo) is @required — "Collection of supported instance types for WorkSpaces Instances". Each InstanceTypeInfo carries InstanceType (@length 1..64, @pattern ^([a-z0-9-]+)\.([a-z0-9]+)$) and SupportedInstanceConfigurations, documented as "the complete set of configuration options available for this instance type" — the cross product of BillingMode (MONTHLY|HOURLY), PlatformTypeEnum (Windows, Windows BYOL, Linux/UNIX, Ubuntu Pro Linux, Red Hat Enterprise Linux, Red Hat BYOL Linux, SUSE Linux) and InstanceConfigurationTenancyEnum (SHARED|DEDICATED) that the type supports. The modeled page size is ListInstanceTypesMaxResults @range 1..600, so one unfiltered call returns up to 600 rows. Recorded behavior: the fixture's single call is answered 200 with a fully populated catalog — 597 InstanceTypeInfo rows ordered by instance-type name, the first being an entry whose InstanceType is a <family>.<size> name carrying its complete 28-combination SupportedInstanceConfigurations set.

Emulator: the reply is HTTP 200, as expected, but the InstanceTypes list it serializes carries no element at any index — the replay reports every recorded row, $.InstanceTypes[0] through $.InstanceTypes[596], as `missing`, and reports no element the recording did not expect. The emulator therefore answers the success status with an empty @required catalog rather than the catalog rows. Hypothesis: the catalog the handler projects (crate::state::instance_type_catalog(), built by expanding INSTANCE_TYPE_FAMILIES through published_sizes() over the EC2 crate's INSTANCE_TYPE_VALUES) yields no rows, or the filter/page bound that the handler applies to it drops them all, so crate::state::paginate returns an empty page.

Why: a client enumerating the WorkSpaces Instances catalog — the AWS CLI/SDK paginator, or any workflow that picks an instance type before CreateWorkspaceInstance — sees a successful call with zero supported instance types. There is no error to retry or branch on, so the client concludes the service supports nothing: instance-type selection, filtering by billing mode / platform type / tenancy, and every create that validates its requested instance type against this catalog become unreachable. A paginator also terminates immediately (no NextToken, no items), hiding the defect as a legitimately empty result.

Fix: the ListInstanceTypes handler and the catalog it reports — services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/src/ops/list_instance_types.rs (the handle body: resume point, page size, InstanceConfigurationFilter narrowing and the crate::state::paginate call) together with the catalog data and its expansion in that crate's src/state.rs (instance_type_catalog / published_sizes / INSTANCE_TYPE_FAMILIES and InstanceTypeSpec::info). The operation must project every catalogued instance type, in name order, each with its complete SupportedInstanceConfigurations set, and must never answer 200 with an empty @required InstanceTypes list.

Traces: workspaces-instances-catalog-list-instance-types#task#1 (ListInstanceTypes, expected 200 / actual 200, every expected InstanceTypes row missing). No open issue covers this operation; the existing open issues naming an instance-type catalog are all ec2 DescribeInstanceTypes (for example 20261207T145149Z-ec2-describeinstancetypes-serves-wrong-instance-type-catalog-attributes.md), a different service and operation.

## Evidence
Fixture workspaces-instances-catalog-list-instance-types, step task#1, operation ListInstanceTypes, verdict mismatch.

Expected (recorded AWS response): HTTP 200 with $.InstanceTypes populated — 597 InstanceTypeInfo entries ordered by instance-type name. Entry [0] is {"InstanceType": "<family>.<size>", "SupportedInstanceConfigurations": [ ... 28 {BillingMode, PlatformType, Tenancy} combinations: both BillingMode values x all seven PlatformTypeEnum values x both InstanceConfigurationTenancyEnum values ... ]} (the recording's concrete name/values are one run's data; the requirement is that the full catalog, with each row's complete combination set, is reported).

Actual (emulator): HTTP 200, but $.InstanceTypes[0] .. $.InstanceTypes[596] are all reported `missing` — the list carries no entries at all. Replay detail: "$.InstanceTypes[0]: missing (expected {'InstanceType': 'c5.12xlarge', 'SupportedInstanceConfigurations': [{'BillingMode': 'MONTHLY', 'PlatformType': 'Red Hat Enterprise Linux', 'Tenancy': 'DEDICATED'}, ...]})", repeated for every index through $.InstanceTypes[596]; no unexpected ('extra') entries were reported.

Status and error code do not diverge (200 vs 200) — the divergence is entirely the absent contents of the @required InstanceTypes member.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay fixture workspaces-instances-catalog-list-instance-types, step task#1.
2. Equivalently, call the workspaces-instances ListInstanceTypes operation with no InstanceConfigurationFilter and no NextToken (AWS JSON over the service endpoint; e.g. aws workspaces-instances list-instance-types --endpoint-url <emulator>).
3. Observe HTTP 200 whose body carries an InstanceTypes list with no entries.
4. Expected: 200 with the full supported-instance-type catalog (597 rows in the recording), ordered by instance-type name, each row carrying its InstanceType name and the complete SupportedInstanceConfigurations cross product of BillingMode x PlatformType x Tenancy it supports, with NextToken minted only when more rows remain past MaxResults (modeled range 1..600).
