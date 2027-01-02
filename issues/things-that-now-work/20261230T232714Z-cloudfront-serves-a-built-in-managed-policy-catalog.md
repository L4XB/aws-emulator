Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-catalog-list-cache-policies
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-catalog-list-cache-policies cloudfront-catalog-list-origin-request-policies
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|ListCachePolicies|2xx->2xx|$.CachePolicyList.Items.CachePolicySummary[*]
Issue-Key: cloudfront|ListOriginRequestPolicies|2xx->2xx|$.OriginRequestPolicyList.Items.OriginRequestPolicySummary[*]
Issue-Key: cloudfront|ListOriginRequestPolicies|2xx->2xx|$.OriginRequestPolicyList.Quantity
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 000fdd7e5ec51f486183205ec50a306cea470bf8

# CloudFront serves a built-in managed policy catalog whose contents are not AWS's

> _Note: this issue was identified against the code base at commit `000fdd7e5ec51f486183205ec50a306cea470bf8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCachePolicies

## Description
Two causes, one shared fault: the emulator ships a hard-coded catalog of CloudFront MANAGED policies (Type='managed') whose entries do not carry AWS's configurations - wrong policy Name, wrong Comment, wrong forwarded-header sets and header-name casing, wrong cookie behavior - and whose origin-request-policy catalog is short one policy entirely. The managed catalog is not per-run state: these are fixed, AWS-published resources identified by fixed ids, so every one of their fields is a requirement, not a generated value.

No open issue carries either replay key; the adjacent open issues (20261227T134647Z-cloudfront-read-back-state-diverges-from-the-resources.md, 20261229T193128Z-cloudfront-8-net-new-control-plane-validation-causes.md) are about resources the emulator itself creates and about create-time validation, not about the contents of the managed catalog.

Cause 1 of 2: ListCachePolicies returns managed cache policies whose config is not the configuration AWS publishes for that id.
AWS: 200 whose CachePolicyList.Items contains one CachePolicySummary per managed cache policy, each with Type='managed' and the CachePolicyConfig AWS publishes for that policy id (Smithy: ListCachePolicies, GET /2020-05-31/cache-policy, output CachePolicyList with required Quantity, "The total number of cache policies returned in the response", and Items; CachePolicyType enum values 'managed'|'custom'. The catalog's per-id contents are not in the model - recorded behavior only, taken from the corpus recording of the real service). For id 83da9c7e-98b4-4e11-a168-04f0df8e2c65 the recording shows Name 'UseOriginCacheControlHeaders', Comment 'Policy for origins that return Cache-Control headers. Query strings are not included in the cache key.', HeadersConfig whitelist of 5 headers (x-method-override, origin, host, x-http-method, x-http-method-override), CookiesConfig 'all', QueryStringsConfig 'none'; id 4cc15a8a-d715-48a4-82b8-cc0b614638fe is 'UseOriginCacheControlHeaders-QueryStrings' with the matching query-string variant.
Emulator: 200 that returns, under those same two ids, a different policy altogether - Name 'Managed-UseOriginCacheControlHeaders' (an invented 'Managed-' prefix), Comment 'Policy for an origin that returns Cache-Control headers', a 3-header whitelist (origin, access-control-request-headers, access-control-request-method) and CookieBehavior 'none'. The entries at list positions 13 and 14 therefore diverge; the config the emulator serves for the UseOriginCacheControlHeaders id is a CORS-style header set that belongs to a different managed policy.
Why: managed cache policies are the ids customers attach to a cache behavior by id or select by name; a client that looks the policy up by name (the documented 'UseOriginCacheControlHeaders') finds no such policy, and one that attaches the id gets caching keyed on a header/cookie set AWS would not use, so cache-key behavior modelled against the emulator does not match production.
Fix: the managed cache-policy catalog seeded into cloudfront state (correct the per-id Name/Comment/ParametersInCacheKeyAndForwardedToOrigin), and ListCachePolicies' projection of it.
Traces: cloudfront-catalog-list-cache-policies#task#1.

Cause 2 of 2: ListOriginRequestPolicies is missing a managed policy and misreports the ones it has.
AWS: 200 whose OriginRequestPolicyList.Quantity is the number of managed origin request policies AWS publishes - 8 in the recording - with one summary each (Smithy: ListOriginRequestPolicies, GET /2020-05-31/origin-request-policy, output OriginRequestPolicyList with required Quantity and Items; contents recorded behavior only). For id 33f36d7e-f396-46d9-90e0-52428a34d9dc the recording shows Name 'Managed-AllViewerAndCloudFrontHeaders-2022-06', Comment 'Policy to forward all parameters in viewer requests and all CloudFront headers as of June 2022', and its 21 forwarded header names in CloudFront's canonical mixed-case form ('CloudFront-Viewer-Time-Zone', 'CloudFront-Is-Mobile-Viewer', ...).
Emulator: 200 with Quantity 7 - one managed origin request policy is absent from the catalog - and the entries at positions 5 and 7 carry wrong text: the 33f36d7e policy's Comment reads 'Policy to forward all parameters in viewer requests and all CloudFront headers added through 2022-06' and its 21 header names are emitted lower-cased ('cloudfront-forwarded-proto', 'cloudfront-is-android-viewer', ...).
Why: a client that enumerates managed origin request policies to pick one by name or to assert the catalog's size sees a catalog that is both short and differently named; the lower-cased header names change what a consumer reading HeadersConfig.Items believes CloudFront forwards, and a policy absent from the catalog cannot be attached by id at all.
Fix: the managed origin-request-policy catalog seeded into cloudfront state (add the missing managed policy, restore AWS's Comment text and the canonical CloudFront-* header-name casing) and ListOriginRequestPolicies' Quantity/Items projection.
Traces: cloudfront-catalog-list-origin-request-policies#task#1.

The LastModifiedTime values in these summaries are per-run and are not a requirement; the policy ids, names, comments, header sets and the catalog's size are.

## Evidence
Replay of simparity-wire-aws-v1 (emulator_up=true, /__admin/health 200; 1942 steps, 1889 passed, score 97.3%). Two mismatch clusters, both expected_status 200 == actual_status 200, neither with a stub_path and neither with an owned_by owner:
1. ListCachePolicies - cloudfront-catalog-list-cache-policies#task#1: keys $.CachePolicyList.Items.CachePolicySummary[13] and [14]. At [13], expected {'Type': 'managed', 'CachePolicy': {'Id': '83da9c7e-98b4-4e11-a168-04f0df8e2c65', 'CachePolicyConfig': {'Name': 'UseOriginCacheControlHeaders', 'Comment': 'Policy for origins that return Cache-Control headers. Query strings are not included in the cache key.', HeadersConfig whitelist Quantity 5 = [x-method-override, origin, host, x-http-method, x-http-method-override], CookiesConfig 'all', QueryStringsConfig 'none'}}}; got the same Id with {'Name': 'Managed-UseOriginCacheControlHeaders', 'Comment': 'Policy for an origin that returns Cache-Control headers', HeadersConfig whitelist Quantity 3 = [origin, access-control-request-headers, access-control-request-method], CookiesConfig 'none', QueryStringsConfig 'none'}. [14] is the same divergence for id 4cc15a8a-d715-48a4-82b8-cc0b614638fe ('UseOriginCacheControlHeaders-QueryStrings').
2. ListOriginRequestPolicies - cloudfront-catalog-list-origin-request-policies#task#1: keys $.OriginRequestPolicyList.Quantity ('8' expected, got '7'), $.OriginRequestPolicyList.Items.OriginRequestPolicySummary[5] and [7]. At [5], id 33f36d7e-f396-46d9-90e0-52428a34d9dc: expected Comment 'Policy to forward all parameters in viewer requests and all CloudFront headers as of June 2022' with 21 mixed-case header names ('CloudFront-Viewer-Time-Zone', 'CloudFront-Viewer-Address', 'CloudFront-Viewer-Country', ...); got Comment 'Policy to forward all parameters in viewer requests and all CloudFront headers added through 2022-06' with the same 21 names lower-cased ('cloudfront-forwarded-proto', 'cloudfront-is-android-viewer', 'cloudfront-is-desktop-viewer', 'cloudfront-is-ios-viewer', 'cloudfront-is-mobile-viewer', 'cloudfront-is-smarttv-v...').

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative step: fixture cloudfront-catalog-list-cache-policies, step task#1 - GET /2020-05-31/cache-policy and read the summaries for ids 83da9c7e-98b4-4e11-a168-04f0df8e2c65 and 4cc15a8a-d715-48a4-82b8-cc0b614638fe: their Name carries a 'Managed-' prefix AWS does not use and their Comment/HeadersConfig/CookiesConfig are a different policy's configuration.
3. cloudfront-catalog-list-origin-request-policies#task#1 - GET /2020-05-31/origin-request-policy and read OriginRequestPolicyList.Quantity: it is 7 where AWS returns 8, and the summary for id 33f36d7e-f396-46d9-90e0-52428a34d9dc has the wrong Comment text and lower-cased CloudFront-* header names.
4. Compare only the catalog fields (ids, names, comments, header sets, quantity); LastModifiedTime is per-run.

## Resolution

Fixed, in the published catalogues the cloudfront crate's `state.rs` holds:

- the two cache-policy entries for an origin that returns its own caching directives are served
  under the names the published catalogue states for their ids — without the `Managed-` qualifier
  this service had composed for them — keyed on the five cross-origin and method-override headers
  that catalogue states, on every cookie, and on the query string only in the `-QueryStrings`
  entry. The first entry's description is the published one; cache position 13 now replays clean;
- the published origin-request entry for all viewer parameters and CloudFront's own headers states
  the published description and every one of its 21 header names in the canonical form CloudFront
  writes its namespace in, so a read of that entry reports the spelling the published catalogue
  states rather than a normalised one. Origin-request position 5 now replays clean.

Still open, carried by this report rather than closed:

- the description of the `-QueryStrings` cache entry (cache position 14). The entry now states the
  published sibling's sentence with the negation dropped — the one thing that differs between the
  two — because the sentence the service publishes for that entry is quoted in no report and is in
  no model; every other field of it is the published one;
- the EIGHTH managed origin request policy, and with it `OriginRequestPolicyList.Quantity` 8. No
  report quotes that entry's identifier, name or configuration, and no rule of the service produces
  them, so adding it would mean minting a UUID and writing a guessed name and description into the
  catalogue as if they were AWS's.

Both are left as they are until the published values are available.
