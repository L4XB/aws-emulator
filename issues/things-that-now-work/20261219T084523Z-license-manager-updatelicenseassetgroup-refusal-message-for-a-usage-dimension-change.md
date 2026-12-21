Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|UpdateLicenseAssetGroup|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: fcfbe227ac3f126bf6898d4771c845ab243a5467

# UpdateLicenseAssetGroup refusal message for a usage-dimension change is emulator-authored, not AWS's 'Not allowed to change Usage Dimension for existing Product.'

> _Note: this issue was identified against the code base at commit `fcfbe227ac3f126bf6898d4771c845ab243a5467`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateLicenseAssetGroup

## Description
Cause 1 of 1: the message body of the 400 that UpdateLicenseAssetGroup returns when the request names usage dimensions other than the ones the stored license asset group was created against.

AWS: recorded behavior only — the Smithy model documents the operation (`UpdateLicenseAssetGroup`, input `LicenseAssetGroupConfigurations` of `LicenseAssetGroupConfigurationList`, whose only member is `UsageDimension`) and the client errors it may answer with (`InvalidParameterValueException` httpError 400, `ValidationException` httpError 400), but states no text for this refusal. The recording shows AWS answering HTTP 400 with the same error code the emulator already returns (only `$.Message` diverged in the replay; status and error code matched) and the message body `Not allowed to change Usage Dimension for existing Product. Only allowed dimensions: <dimensions>`. Its FIXED text is the two sentences `Not allowed to change Usage Dimension for existing Product. Only allowed dimensions: ` — AWS phrases the rule around the existing *Product* and then enumerates what is permitted. Its VARIABLE part is the trailing dimension list, which comes from the stored group's own `LicenseAssetGroupConfigurations[].UsageDimension` values (the one recorded run shows the single dimension `vCPU`, which is a value from that run's state filling the template, not part of the template).

Emulator: answers 400 with the message `LicenseAssetGroup UsageDimension cannot be updated.` — a sentence of its own wording that names the resource type and the member instead of the product, and that deliberately interpolates nothing, so it never tells the caller which dimensions the stored group does allow. The constant is `ASSET_GROUP_USAGE_DIMENSION_MESSAGE` and its doc comment states the interpolation-free intent explicitly.

Why: a client that keys on the refusal text — a retry/repair path that parses the permitted dimensions out of the message so it can resubmit the update with the dimensions the group actually holds, or a test asserting the documented refusal — gets a message it cannot match and cannot extract the allowed dimension set from. The request is correctly refused with the right status and code, so the failure is silent: the caller sees a 400 it cannot interpret and cannot self-correct.

Fix: the refusal path of the UpdateLicenseAssetGroup handler and the message constant it raises — the message must be assembled from AWS's fixed text plus the usage dimensions read from the stored group, rather than being a fixed emulator-authored sentence. It is NOT a validation or serializer change: validation already detects the dimension change and the status and error code are already correct.

Traces: license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change#task#4 (representative) and #task#8 — the same cluster, both the dimension-change refusal in that fixture.

Related but not covering this: the open issue 20261217T022435Z-license-manager-listtagsforresource-refusal-message-is-emulator-authored.md reports the same class of defect (emulator-authored refusal text) for ListTagsForResource's invalid-ARN message; it carries that operation's replay key and does not cover UpdateLicenseAssetGroup.

## Evidence
Replay of fixture `license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change`, step `task#4` (cluster also covers `task#8`), operation UpdateLicenseAssetGroup, verdict `mismatch`.

Expected status 400, actual status 400 (status and error code agree).
$.Message: value_mismatch
  expected: 'Not allowed to change Usage Dimension for existing Product. Only allowed dimensions: vCPU'
  actual:   'LicenseAssetGroup UsageDimension cannot be updated.'

In the expected message, `Not allowed to change Usage Dimension for existing Product. Only allowed dimensions: ` is fixed text and `vCPU` is the variable part, taken from the stored group's LicenseAssetGroupConfigurations[].UsageDimension.

Source of the emulator's text: services/service-com-amazonaws-licensemanager-awslicensemanager/src/state/asset_groups.rs:93-94 (`ASSET_GROUP_USAGE_DIMENSION_MESSAGE`), raised from the refusal path of services/service-com-amazonaws-licensemanager-awslicensemanager/src/ops/update_license_asset_group.rs. Dimension comparison: `usage_dimensions_differ`, same file, lines 296-301.

Model consulted: smithy_query(query="operation", operation="UpdateLicenseAssetGroup") — input LicenseAssetGroupConfigurations (LicenseAssetGroupConfigurationList), errors InvalidParameterValueException (400) and ValidationException (400); no documented message text for this refusal.

## Steps to Reproduce
1. CreateLicenseAssetGroup with a LicenseAssetGroupConfigurations list naming one usage dimension (the recorded fixture uses a single dimension) and at least one associated license asset ruleset ARN.
2. Call UpdateLicenseAssetGroup for the returned LicenseAssetGroupArn, repeating AssociatedLicenseAssetRulesetARNs unchanged, but with LicenseAssetGroupConfigurations naming a DIFFERENT usage dimension than the stored group holds.
3. Observe the 400 response body: the emulator returns Message 'LicenseAssetGroup UsageDimension cannot be updated.' where AWS returns 'Not allowed to change Usage Dimension for existing Product. Only allowed dimensions: <the stored group's usage dimensions>'.
4. Equivalently: replay fixture license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change, steps task#4 and task#8.
