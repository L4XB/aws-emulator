Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-catalog-get-blueprints
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-catalog-get-blueprints lightsail-catalog-and-operations-lifecycle
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetBlueprints|2xx->2xx|$.blueprints[*]
Issue-Commit: 813bb428f8a20b46a5023781363f3d69fd5e36ae

# Lightsail GetBlueprints publishes a blueprint catalog whose membership and order diverge from AWS

> _Note: this issue was identified against the code base at commit `813bb428f8a20b46a5023781363f3d69fd5e36ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBlueprints

## Description
GetBlueprints answers HTTP 200 with a well-formed GetBlueprintsResult, but the catalog it publishes is not AWS's instance-image catalog: entries AWS publishes are absent, entries AWS does not publish are present, and the entries that do appear carry different field values at the same list positions. The catalog is service-published data (identical for every account and therefore a wire requirement, not a per-run value), so a client that reads it to pick a blueprintId gets ids AWS would reject and never sees ids AWS would accept. 2 causes.

Cause 1 of 2 — the published list's membership/ordering and per-entry field values diverge (fixture lightsail-catalog-get-blueprints, step task#1).
AWS: Smithy GetBlueprints -> GetBlueprintsResult.blueprints : BlueprintList of Blueprint {blueprintId (NonEmptyString), name (ResourceName), group, type (BlueprintType os|app), description, isActive (boolean), minPower (integer), version, versionCode, productUrl, licenseUrl, platform (InstancePlatform LINUX_UNIX|WINDOWS)}; Blueprint.licenseUrl is documented as "The end-user license agreement URL for the image or blueprint", i.e. the EULA URL AWS actually publishes for that product. The recording shows the real catalog: 39 blueprints in a fixed published order, the entry at the Windows position being blueprintId windows_server_2019 / group windows_2019 / platform WINDOWS / minPower 500 with a licenseUrl under the d7umqicpi7263.cloudfront.net/eula/product/<product-guid>/<agreement-guid>.txt path that AWS publishes for that product.
Emulator: 36 of the 39 positions diverge ($.blueprints[2]..$.blueprints[38], all but one). The emulator's windows_server_2019 entry agrees on every identifying field but publishes a licenseUrl whose product/agreement GUID path is not the one AWS publishes for that image, and the surrounding positions hold different blueprints altogether, so the list read position-by-position does not line up with AWS's.
Why: a client that enumerates blueprints and picks by position, or that reads licenseUrl to present or record the EULA a customer must accept, gets data no AWS region serves — an invented EULA URL, and a blueprint at a position AWS gives to another image. Any client that cross-checks the catalog against AWS's published blueprint set (or drives CreateInstances from it) diverges from the real service.
Fix: the static blueprint catalog behind this operation — crate::state::blueprint_catalog, read by the GetBlueprints handler (see Traces for files) — must be populated with AWS's published blueprint set, in AWS's order, with each entry's real field values (licenseUrl included). The handler's paging/filtering logic itself is not implicated: status, shape and paging matched.
Traces: fixture lightsail-catalog-get-blueprints step task#1 (keys $.blueprints[2]..$.blueprints[38]); catalog data: services/service-com-amazonaws-lightsail-lightsail-20161128/src/state.rs (crate::state::blueprint_catalog), reader: services/service-com-amazonaws-lightsail-lightsail-20161128/src/ops/get_blueprints.rs lines 1-40.

Cause 2 of 2 — the catalog contains a blueprint AWS does not publish and omits one it does (fixture lightsail-catalog-and-operations-lifecycle, step task#4).
AWS: recorded behavior only for the exact catalog contents (the Smithy model constrains Blueprint's shape, not the published set). The recording shows AWS serving, at this list position, blueprintId centos_stream_9 / name "CentOS" / group centos_stream_9 / type os / platform LINUX_UNIX / minPower 0 / version CS9-20230110 / versionCode 1 with the aws.amazon.com/marketplace productUrl and licenseUrl for that product.
Emulator: the same position holds blueprintId opensuse_15 / name "Opensuse 15" / group opensuse_15 / type os / platform LINUX_UNIX, with a productUrl of https://aws.amazon.com/lightsail/features/#topic-0 and no licenseUrl — a blueprint that is not in AWS's published Lightsail catalog — while centos_stream_9 is absent from the answer entirely.
Why: CreateInstances with blueprintId centos_stream_9 (valid on AWS) has no backing catalog entry here, and a client that discovers opensuse_15 from the emulator and hard-codes it fails against the real service. Note also that Blueprint.name is modelled with pattern ^\w[\w\-]*\w$, which the space in "Opensuse 15" does not satisfy — the invented entry is not even a legal ResourceName.
Why this is net-new: no open lightsail issue covers the catalog contents; the nearest open items are the CreateKeyPair publicKeyBase64 issue (20261207T140511Z-...), the container-service 501 issues and the GetRelationalDatabaseLogEvents window-validation issue, none of which touch GetBlueprints.
Fix: same component — the blueprint catalog table in crate::state (replace invented entries with AWS's published ones; keep every value satisfying the modelled member constraints).
Traces: fixture lightsail-catalog-and-operations-lifecycle step task#4 (key $.blueprints[15]).

## Evidence
Cause 1 (lightsail-catalog-get-blueprints#task#1): expected 200 / actual 200, but 36 positions diverge. divergence_key service=lightsail|GetBlueprints|status=200->200|keys=$.blueprints[2],$.blueprints[3],$.blueprints[4],$.blueprints[5],$.blueprints[7]..$.blueprints[38]. At $.blueprints[2]: expected windows_server_2019 with licenseUrl https://d7umqicpi7263.cloudfront.net/eula/product/ef297a90-3ad0-4674-83b4-7f0ec07c39bb/8dcaef51-8e20-41b3-a622-57864d247f86.txt; actual same blueprintId but licenseUrl https://d7umqicpi7263.cloudfront.net/eula/product/b0e459f5-2c38-4939-ad2a-d9784ecab690/0e7c7387-f24a-45b5-9206-e5ab5ff5fd9c.txt (the GUID path is published data, not a per-run value).

Cause 2 (lightsail-catalog-and-operations-lifecycle#task#4): expected 200 / actual 200; $.blueprints[15] value_mismatch. Expected {'blueprintId': 'centos_stream_9', 'group': 'centos_stream_9', 'name': 'CentOS', 'type': 'os', 'platform': 'LINUX_UNIX', 'minPower': 0, 'version': 'CS9-20230110', 'versionCode': '1'}; actual {'blueprintId': 'opensuse_15', 'name': 'Opensuse 15', 'group': 'opensuse_15', 'type': 'os', 'platform': 'LINUX_UNIX', 'minPower': 0, 'version': '15', 'versionCode': '1'}.

No status or error-code divergence in either cause: both are 200 with a structurally valid body; the defect is entirely in the published catalog data.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST GetBlueprints (X-Amz-Target Lightsail_20161128.GetBlueprints, body {}) and compare the blueprints list element-by-element against AWS's published catalog: replay fixture lightsail-catalog-get-blueprints step task#1 — 36 of 39 positions diverge, including the licenseUrl of the windows_server_2019 entry.
3. Replay fixture lightsail-catalog-and-operations-lifecycle step task#4 — the entry at $.blueprints[15] is opensuse_15 (not published by AWS) where AWS returns centos_stream_9, and centos_stream_9 appears nowhere in the response.
