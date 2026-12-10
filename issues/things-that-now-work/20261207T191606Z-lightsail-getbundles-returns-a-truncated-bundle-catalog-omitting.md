Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-catalog-get-bundles
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-catalog-get-bundles
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetBundles|2xx->2xx|$.bundles[*]
Issue-Commit: 813bb428f8a20b46a5023781363f3d69fd5e36ae

# Lightsail GetBundles returns a truncated bundle catalog, omitting the larger sizes and every WINDOWS bundle

> _Note: this issue was identified against the code base at commit `813bb428f8a20b46a5023781363f3d69fd5e36ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBundles

## Description
GetBundles answers HTTP 200 with a well-formed GetBundlesResult, but the published bundle catalog stops after the first 46 entries: every position from $.bundles[46] onward is absent from the response. 1 cause.

Cause 1 of 1 — the bundle catalog is truncated (fixture lightsail-catalog-get-bundles, step task#1).
AWS: Smithy GetBundles -> GetBundlesResult.bundles : BundleList of Bundle {bundleId (NonEmptyString), name, instanceType, power, price (float), cpuCount, ramSizeInGb (float), diskSizeInGb, transferPerMonthInGb, publicIpv4AddressCount, isActive, supportedPlatforms (InstancePlatformList)}; Bundle.supportedPlatforms is documented "You can only launch a WINDOWS bundle on a blueprint that supports the WINDOWS platform. LINUX_UNIX blueprints require a LINUX_UNIX bundle." Recorded behavior shows the real catalog continuing well past index 46 — the large LINUX_UNIX sizes (bundleIds of the m_<size>_1_0 family: 2xlarge/4xlarge/8xlarge/12xlarge/16xlarge, power 5000..8000) and then the WINDOWS-platform family (m_<size>_win_1_0, supportedPlatforms ['WINDOWS']), and output member nextPageToken exists precisely so a catalog longer than one page can still be enumerated in full.
Emulator: positions $.bundles[46] through $.bundles[99] are all absent (`got None`) — the response simply ends at 46 entries, and it does so without the nextPageToken that would let a client fetch the remainder, so the omitted bundles are unreachable rather than merely on a later page.
Why: the whole upper half of the catalog does not exist for a client of this emulator. Bundle selection is how a Lightsail client sizes an instance, so CreateInstances with any large bundleId (m_2xlarge_1_0 ... m_16xlarge_1_0) has no catalog entry to validate against, and — because every WINDOWS-platform bundle lives in the truncated tail — a client that filters bundles by supportedPlatforms contains 'WINDOWS' finds none and concludes Windows instances cannot be created at all. A client that pages with nextPageToken also terminates believing it has seen the complete catalog.
Fix: the static bundle catalog table in crate::state read by the GetBundles handler (services/service-com-amazonaws-lightsail-lightsail-20161128/src/ops/get_bundles.rs) must carry AWS's full published bundle set — the large LINUX_UNIX sizes and the WINDOWS bundles included — and, where the catalog exceeds the handler's page size, the handler must emit nextPageToken so the remainder is reachable. Status, body shape and the first 46 entries already match, so only the catalog data plus its paging tail is implicated.
Why this is net-new: no open lightsail issue mentions GetBundles or the published catalogs; the open lightsail items concern CreateKeyPair's publicKeyBase64, container-service endpoints answering 501, GetRelationalDatabaseLogEvents window validation, and CloudFormation/Config resource coverage.
Traces: fixture lightsail-catalog-get-bundles step task#1 (keys $.bundles[46] .. $.bundles[99]).

## Evidence
Expected 200 / actual 200; divergence_key service=lightsail|GetBundles|status=200->200|keys=$.bundles[46],$.bundles[47],...,$.bundles[99] — 54 consecutive positions reported `missing (..., got None)`.

Examples of entries AWS returns and the emulator omits:
- $.bundles[46] {'bundleId': 'm_2xlarge_1_0', 'instanceType': '2xlarge', 'power': 5000, 'cpuCount': 8, 'ramSizeInGb': 64.0, 'diskSizeInGb': 640, 'transferPerMonthInGb': 7168, 'publicIpv4AddressCount': 1, 'isActive': True, 'supportedPlatforms': ['LINUX_UNIX']}
- $.bundles[50] {'bundleId': 'm_16xlarge_1_0', 'instanceType': '16xlarge', 'power': 8000, 'cpuCount': 64, 'ramSizeInGb': 512.0, 'diskSizeInGb': 1280, 'supportedPlatforms': ['LINUX_UNIX']}
- $.bundles[51] {'bundleId': 'm_large_win_1_0', 'instanceType': 'large', 'power': 3000, 'cpuCount': 2, 'ramSizeInGb': 16.0, 'diskSizeInGb': 160, 'supportedPlatforms': ['WINDOWS']} — the first of the WINDOWS family, none of which the emulator publishes.

(Prices and byte-level sizes above are the recording's values for those bundles; the requirement is that the entries exist with AWS's published specs, not these literals.) No error code or status divergence: the body is a valid 200 GetBundlesResult that is simply short, and no nextPageToken is offered for the missing tail.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST GetBundles (X-Amz-Target Lightsail_20161128.GetBundles, body {}).
3. Count the bundles list: it ends after 46 entries and carries no nextPageToken, where AWS continues past index 46 with the m_2xlarge_1_0..m_16xlarge_1_0 LINUX_UNIX bundles and the m_*_win_1_0 WINDOWS bundles.
4. Filter the response for bundles whose supportedPlatforms contains 'WINDOWS' — the result is empty on the emulator, non-empty on AWS. Replay fixture lightsail-catalog-get-bundles step task#1 to see all 54 missing positions.
