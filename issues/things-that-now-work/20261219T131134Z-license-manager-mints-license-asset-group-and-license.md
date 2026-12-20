Issue-Source: trace-sweep-divergence
Issue-Trace: license-asset-group-create-read-delete
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-asset-group-create-read-delete license-manager-asset-group-delete-arn-grammar license-manager-asset-group-report-generator-lifecycle license-manager-asset-group-ruleset-lifecycle license-manager-asset-ruleset-delete-while-grouped license-manager-license-asset-group-lifecycle license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change license-manager-asset-ruleset-delete-arn-length license-manager-license-asset-ruleset-update-replaces-rules
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|CreateLicenseAssetGroup|2xx->2xx|$.LicenseAssetGroupArn
Issue-Key: license-manager|CreateLicenseAssetRuleset|2xx->2xx|$.LicenseAssetRulesetArn
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: f04cc156721458f624a6ae46822ba3a22e0f7aa1

# license-manager mints license-asset-group and license-asset-ruleset ARNs in a non-recorded identifier form

> _Note: this issue was identified against the code base at commit `f04cc156721458f624a6ae46822ba3a22e0f7aa1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLicenseAssetGroup

## Description
Two causes, one fault: the identity this service MINTS for the two license-asset resources does not have the form the recorded responses carry, so the ARN each create hands back fails the corpus' shape assertion on that member. Both are the same defect in two sibling resources (the ruleset is minted by the same id/ARN helper pair as the group), which is why they are filed together; neither is a complaint about the literal ARN of one run (the account, the Region and the random id of any single run are per-run values and are not the requirement) — what diverges is the GRAMMAR of the resource segment the emulator composes.

Cause 1 of 2 — CreateLicenseAssetGroup.LicenseAssetGroupArn (fixture license-asset-group-create-read-delete, step task#2; 7 further steps in the cluster).
AWS: recorded behavior only. The model types the member as `String` with no pattern and documents it only as "Amazon Resource Name (ARN) of the license asset group" (Smithy: CreateLicenseAssetGroup output LicenseAssetGroupArn -> String @required; CreateLicenseAssetGroupResponse), and the one place the model spells ARN examples for this service — TagResourceRequest.ResourceArn — lists licenses (`arn:aws:license-manager::<account>:license:l-<id>`), grants (`...:grant:g-<id>`), license configurations (`arn:aws:license-manager:<region>:<account>:license-configuration:lic-<id>`) and report generators (`...:report-generator:r-<id>`) and says nothing about an asset group. So the requirement is the recording's: the corpus asserts this member by SHAPE (the replay reports the expected side as `<shaped-not-asserted>` because the recorded value is a per-run identity) and the emulator's value does not satisfy that shape. The recorded responses are HTTP 200 and the status and every other member of the body agree — only this member diverges.
Emulator: answers 200 with `LicenseAssetGroupArn` composed as `arn:aws:license-manager:<region>:<account>:license-asset-group:lag-<32 hex>` (the replayed value was `arn:aws:license-manager:us-west-2:000000000000:license-asset-group:lag-3b9802b35972f1313e20c341d70e6725`; host, Region, account and the hex digits are this run's values, the `license-asset-group:` resource word and the `lag-` + 32-hex id form are the template). Hypothesis: the diverging part is the id form rather than the resource word — the emulator's own `is_asset_group_arn` doc states the resource part is the prefix "followed by a canonical UUID" while the code and its test require `lag-` + 32 hex and explicitly reject a canonical UUID, so the recorded form is most likely the bare/UUID id that doc describes. The replay detail states only that the actual value fails the shape; it does not quote the recorded spelling.
Why: the ARN is the resource's only handle. A client that parses it — deriving the group id for a console link, a tag-policy or IAM resource pattern, a cross-service reference, or a test asserting AWS's ARN grammar for this resource type — gets an identifier of the wrong form. Nothing inside the emulator notices, because every later call chains the emulator's own ARN back in (the get/delete steps of these fixtures pass), so the divergence is silent until a client treats the ARN as the structured value it is.
Fix: the group's identity minting in state — `fresh_asset_group_id` / `asset_group_arn` and the `ASSET_GROUP_ID_PREFIX` / `ASSET_GROUP_ID_HEX_LEN` / `ASSET_GROUP_ARN_RESOURCE_PREFIX` constants they compose, together with the recognizer `is_asset_group_arn` that must keep agreeing with what is minted. It is NOT a serializer or validation change: the member is emitted correctly and the request is accepted correctly.
Traces: license-asset-group-create-read-delete#task#2 (representative), plus license-manager-asset-group-delete-arn-grammar#task#2, license-manager-asset-group-report-generator-lifecycle#task#2, license-manager-asset-group-ruleset-lifecycle#task#4, license-manager-asset-ruleset-delete-while-grouped#task#2, license-manager-license-asset-group-lifecycle#task#2, license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change#task#2.

Cause 2 of 2 — CreateLicenseAssetRuleset.LicenseAssetRulesetArn (fixture license-manager-asset-group-delete-arn-grammar, step task#1; 8 further steps in the cluster).
AWS: recorded behavior only, by the same reading — Smithy: CreateLicenseAssetRuleset output LicenseAssetRulesetArn -> String @required, documented only as "Amazon Resource Name (ARN) of the license asset ruleset"; the only modelled ARN grammar that touches a ruleset is the generic `Arn` pattern on LicenseAssetRulesetArnList's member and on DeleteLicenseAssetRulesetRequest.LicenseAssetRulesetArn (`^arn:aws[a-zA-Z-]*:...`, @length 0..2048), which the emulator's value satisfies and which therefore does not decide this. The corpus asserts the member by shape (expected side reported as `<shaped-not-asserted>`) and the emulator's value does not satisfy it; status 200 and the rest of the body agree.
Emulator: answers 200 with `LicenseAssetRulesetArn` composed as `arn:aws:license-manager:<region>:<account>:license-asset-ruleset:lar-<32 hex>` (replayed value `arn:aws:license-manager:us-west-2:000000000000:license-asset-ruleset:lar-89cb2f6d95b90f1b43d1591bf2fd6d5c`; the `license-asset-ruleset:` word and the `lar-` + 32-hex id form are the template, the rest is this run's values).
Why: same consequence as cause 1, and it compounds — a ruleset ARN is caller input to CreateLicenseAssetGroup/UpdateLicenseAssetGroup's AssociatedLicenseAssetRulesetARNs, so a client that constructs or canonicalizes a ruleset ARN from the id it parsed out (rather than echoing the emulator's string verbatim) builds an ARN this emulator then resolves to no ruleset and refuses with a 400.
Fix: the ruleset's identity minting in state — `fresh_asset_ruleset_id` / `asset_ruleset_arn` and the `ASSET_RULESET_ID_PREFIX` / `ASSET_RULESET_ID_HEX_LEN` / `ASSET_RULESET_ARN_RESOURCE_PREFIX` constants, with `is_asset_ruleset_arn` kept in step. Fix both resources in one pass: they share the helper shape and the corpus exercises them together.
Traces: license-manager-asset-group-delete-arn-grammar#task#1 (representative), plus license-manager-asset-group-report-generator-lifecycle#task#1, license-manager-asset-group-ruleset-lifecycle#task#1, license-manager-asset-ruleset-delete-arn-length#task#1, license-manager-asset-ruleset-delete-while-grouped#task#1, license-manager-license-asset-group-lifecycle#setup#1, license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change#task#1, license-manager-license-asset-ruleset-update-replaces-rules#task#1.

Related but not covering this: the open issues 20261217T022435Z-license-manager-listtagsforresource-refusal-message-is-emulator-authored.md and 20261219T084523Z-license-manager-updatelicenseassetgroup-refusal-message-for-a-usage-dimension-change.md both report refusal-MESSAGE wording for other operations and carry those operations' replay keys; neither touches the minted identity of these two resources.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 248 steps, 188 passed). Two net-new divergence clusters, both verdict `mismatch`, neither carrying a `stub_path` and neither `owned_by` an open issue:

Cluster 1 — service license-manager, operation CreateLicenseAssetGroup, divergence_key `service=license-manager|CreateLicenseAssetGroup|status=200->200|keys=$.LicenseAssetGroupArn`, representative fixture `license-asset-group-create-read-delete` step `task#2`, affected_count 7.
  expected status 200, actual status 200 (status agrees)
  $.LicenseAssetGroupArn: value_mismatch
    expected: '<shaped-not-asserted>'  (the corpus asserts this member by shape; the recorded literal is a per-run identity and is not quoted)
    actual:   'arn:aws:license-manager:us-west-2:000000000000:license-asset-group:lag-3b9802b35972f1313e20c341d70e6725'
  Of the actual value, `license-asset-group:` and the `lag-`+32-hex id form are the emulator's template; `us-west-2`, `000000000000` and the hex digits are this run's values and are not the requirement.

Cluster 2 — service license-manager, operation CreateLicenseAssetRuleset, divergence_key `service=license-manager|CreateLicenseAssetRuleset|status=200->200|keys=$.LicenseAssetRulesetArn`, representative fixture `license-manager-asset-group-delete-arn-grammar` step `task#1`, affected_count 8.
  expected status 200, actual status 200 (status agrees)
  $.LicenseAssetRulesetArn: value_mismatch
    expected: '<shaped-not-asserted>'
    actual:   'arn:aws:license-manager:us-west-2:000000000000:license-asset-ruleset:lar-89cb2f6d95b90f1b43d1591bf2fd6d5c'

Where the emulator composes these values:
  services/service-com-amazonaws-licensemanager-awslicensemanager/src/state/asset_groups.rs:43 (ASSET_GROUP_ARN_RESOURCE_PREFIX), :47 (ASSET_GROUP_ID_PREFIX = "lag-"), :51 (ASSET_GROUP_ID_HEX_LEN = 32), :182-188 (asset_group_arn), :198-204 (is_asset_group_arn), :440-448 (fresh_asset_group_id); minted at src/ops/create_license_asset_group.rs:205-208.
  services/service-com-amazonaws-licensemanager-awslicensemanager/src/state/asset_rulesets.rs:35 (ASSET_RULESET_ARN_RESOURCE_PREFIX), :50 (ASSET_RULESET_ID_PREFIX = "lar-"), :54 (ASSET_RULESET_ID_HEX_LEN = 32), :136-142 (asset_ruleset_arn), :262-268 (is_asset_ruleset_arn), :549-557 (fresh_asset_ruleset_id).
  The stale-doc evidence for the hypothesis about the recorded id form: asset_groups.rs:190-192 documents the resource part as the prefix "followed by a canonical UUID", while the code below it and its test (:464-514, case "a UUID instead of this service's prefixed resource id" => false) require `lag-`+32 hex and reject a UUID.

Model consulted: smithy_query(query="operation", operation="CreateLicenseAssetGroup,CreateLicenseAssetRuleset") — outputs LicenseAssetGroupArn/LicenseAssetRulesetArn target `String`, @required, no pattern; smithy_query(query="shape", shape="LicenseAssetRulesetArnList,DeleteLicenseAssetGroupRequest,DeleteLicenseAssetRulesetRequest") — generic `Arn` pattern ^arn:aws[a-zA-Z-]*:... @length 0..2048, which the emulator's values satisfy; smithy_query(query="doc", shape="TagResourceRequest", member="ResourceArn") — ARN examples for licenses, grants, license configurations and report generators only, none for an asset group or ruleset.

## Steps to Reproduce
1. Call CreateLicenseAssetRuleset with a Name, a ClientToken and a one-rule Rules list. Observe the returned LicenseAssetRulesetArn: the emulator composes `arn:aws:license-manager:<signed Region>:<account>:license-asset-ruleset:lar-<32 hex>`, which does not satisfy the shape the corpus records for that member.
2. Call CreateLicenseAssetGroup with that ruleset ARN in AssociatedLicenseAssetRulesetARNs, a Name, a one-entry LicenseAssetGroupConfigurations list and a ClientToken. Observe the returned LicenseAssetGroupArn: `arn:aws:license-manager:<signed Region>:<account>:license-asset-group:lag-<32 hex>`, likewise non-conforming. Status is 200 and every other member of both bodies agrees; only the two ARN members diverge.
3. Equivalently, replay the corpus: fixture license-asset-group-create-read-delete step task#2 (cause 1) and fixture license-manager-asset-group-delete-arn-grammar step task#1 (cause 2), plus the 15 further steps in the two clusters listed under Traces.
4. Note that the emulator stays self-consistent — the get/delete steps that chain the emulator's own ARN back in pass — so the divergence only shows up where a client parses the ARN rather than echoing it.
