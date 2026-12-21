Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__iotsitewise.batch-put-by-alias-denied-to-asset-scoped-role-stored-for-time-series-scoped-role iam__iotsitewise.batch-put-entry-outside-role-policy-denied-beside-ingested-entry iam__iotsitewise.get-asset-property-value-outside-role-policy-denied-while-granted-asset-reads-double
Issue-Key: iam__iotsitewise.batch-put-by-alias-denied-to-asset-scoped-role-stored-for-time-series-scoped-role|run#42|AssertionError|assert [e["entryId"] for e in errors] == ["by-alias"], (
Issue-Key: iam__iotsitewise.batch-put-entry-outside-role-policy-denied-beside-ingested-entry|run#31|AssertionError|assert [e["entryId"] for e in errors] == ["refused"], (
Issue-Key: iam__iotsitewise.get-asset-property-value-outside-role-policy-denied-while-granted-asset-reads-double|_refusal#33|AssertionError|raise AssertionError(f"expected the read to be refused, but it returned {result!r}")
Issue-Finder-Service: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Commit: b8a141416efd2dfbe5066a53ab27fe0d8c5a13de

# iam + iotsitewise: identity-based policy is never evaluated for IoT SiteWise data-plane calls — writes and reads outside the assumed role's policy succeed

> _Note: this issue was identified against the code base at commit `b8a141416efd2dfbe5066a53ab27fe0d8c5a13de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchPutAssetPropertyValue

## Description
This issue bundles 2 distinct root causes in the IAM authorization of the IoT SiteWise data plane. A fixer must close BOTH before submitting; each cause names its own failing checks.

Cause 1 of 2: BatchPutAssetPropertyValue does not authorize entries against the caller's identity-based policy, so an entry for a resource the role's policy does not cover is stored.
AWS: each entry of BatchPutAssetPropertyValue is authorized on its own against the caller's identity-based policy for the action iotsitewise:BatchPutAssetPropertyValue on the entry's resource (the asset ARN arn:<partition>:iotsitewise:<region>:<account>:asset/<assetId>, or the time-series ARN when the entry addresses a propertyAlias). An entry outside the policy is refused IN the response, per entry: errorEntries carries exactly that entryId with one error whose errorCode is "AccessDeniedException" and whose errorMessage is "User: <caller-arn> is not authorized to perform: iotsitewise:BatchPutAssetPropertyValue on resource: <resource-arn> because no identity-based policy allows the iotsitewise:BatchPutAssetPropertyValue action" — fixed text "User: ", " is not authorized to perform: ", " on resource: ", " because no identity-based policy allows the ", " action", with the caller's assumed-role ARN, the action, and the resource ARN all taken from the request and the signing identity; timestamps lists the refused entry's timestamps. Sibling entries the policy DOES allow are stored in the same request, and nothing from the refused entry reaches the withheld resource (Smithy: BatchPutAssetPropertyValue output errorEntries required; the per-entry AccessDenied reporting and the message are recorded behavior).
Emulator: answers errorEntries = [] for both the asset-scoped mix and the alias-addressed entry — every entry is accepted and stored regardless of the role's policy.
Why: an authorization boundary a client depends on is absent. Data written by a narrowly scoped ingestion role lands on assets that role must not touch, and a client that reads errorEntries to find out which entries were denied is told all of them succeeded. The least-privilege design that these roles exist to express has no effect at all.
Fix: the authorization step of the BatchPutAssetPropertyValue handler — resolve each entry's resource ARN (asset or time series) and evaluate the caller's identity-based policy per entry, emitting the per-entry AccessDeniedException above instead of storing.
Traces: iam__iotsitewise.batch-put-entry-outside-role-policy-denied-beside-ingested-entry, iam__iotsitewise.batch-put-by-alias-denied-to-asset-scoped-role-stored-for-time-series-scoped-role.

Cause 2 of 2: GetAssetPropertyValue does not authorize the read against the caller's identity-based policy.
AWS: a GetAssetPropertyValue signed by a role whose policy does not allow iotsitewise:GetAssetPropertyValue on that asset's ARN is refused whole with AccessDeniedException (HTTP 403) and the same "User: <caller-arn> is not authorized to perform: iotsitewise:GetAssetPropertyValue on resource: <asset-arn> because no identity-based policy allows the iotsitewise:GetAssetPropertyValue action" sentence; a read of an asset the policy DOES name answers 200 with the stored propertyValue (Smithy: GetAssetPropertyValue GET /properties/latest; the authorization refusal is recorded behavior — AccessDeniedException is not in the operation's modeled error list, it is the service-common authorization failure).
Emulator: answers HTTP 200 with the propertyValue (a doubleValue reading) for the asset outside the role's policy.
Why: the read side of the same boundary is also unguarded: a role granted reads on one asset can read every asset in the account, so no tenant or site isolation built on IoT SiteWise resource-scoped policies holds.
Fix: the authorization gate of the GetAssetPropertyValue handler (and the shared resource-ARN resolution the single-read handlers use), evaluated before the value is served.
Traces: iam__iotsitewise.get-asset-property-value-outside-role-policy-denied-while-granted-asset-reads-double.

## Evidence
Cause 1 — BatchPutAssetPropertyValue signed by a role whose inline policy names only the granted asset, with entries ['allowed' -> granted asset, 'refused' -> withheld asset], answered errorEntries []; expected [{'entryId': 'refused', 'errors': [{'errorCode': 'AccessDeniedException', 'errorMessage': 'User: arn:<partition>:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: iotsitewise:BatchPutAssetPropertyValue on resource: arn:<partition>:iotsitewise:<region>:<account>:asset/<withheldAssetId> because no identity-based policy allows the iotsitewise:BatchPutAssetPropertyValue action', 'timestamps': [the entry's timestamp]}]}]. The same empty errorEntries came back for the alias-addressed entry denied to an asset-scoped role (assertion: "expected only the alias-addressed entry to fail, got []"). The role, session, account and asset ids are per-run values filling the template.
Cause 2 — GetAssetPropertyValue(assetId=<asset outside the role's policy>) answered HTTP 200 {'propertyValue': {'value': {'doubleValue': 87.5}, 'timestamp': {...}, 'quality': 'GOOD'}}; expected a ClientError with code AccessDeniedException. The read of the granted asset in the same check answered correctly, so the credentials and the policy were in force for everything except the authorization decision.

## Steps to Reproduce
1. CreateRole with a trust policy for the test principal and an inline policy allowing iotsitewise:BatchPutAssetPropertyValue (and GetAssetPropertyValue) on ONE asset ARN only; assume it.
2. Create an asset model with DOUBLE measurement properties and two assets ('granted' and 'withheld'); wait ACTIVE.
3. Cause 1: with the narrow role's credentials call BatchPutAssetPropertyValue with one entry for the granted asset and one for the withheld asset; inspect errorEntries, then read GetAssetPropertyValueHistory on the withheld asset to see whether the refused point was stored. Repeat with an entry addressing a propertyAlias bound to a time series the role's policy does not cover.
4. Cause 2: with the same narrow role call GetAssetPropertyValue on the withheld asset (control: the same call on the granted asset must answer 200).
