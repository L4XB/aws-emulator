Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-staging-copy-and-realtime-log-listing
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-staging-copy-and-realtime-log-listing
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|ListDistributionsByRealtimeLogConfig|2xx->2xx|$.DistributionList.Items.DistributionSummary.AdminEnabled
Issue-Key: cloudfront|ListDistributionsByRealtimeLogConfig|2xx->2xx|$.DistributionList.Items.DistributionSummary.ConnectionMode
Issue-Key: cloudfront|ListDistributionsByRealtimeLogConfig|2xx->2xx|$.DistributionList.Items.DistributionSummary.Logging
Issue-Key: cloudfront|ListDistributionsByRealtimeLogConfig|2xx->2xx|$.DistributionList.Items.DistributionSummary[Id="E7IYCGPKTANSF3"].AdminEnabled
Issue-Key: cloudfront|ListDistributionsByRealtimeLogConfig|2xx->2xx|$.DistributionList.Items.DistributionSummary[Id="E7IYCGPKTANSF3"].ConnectionMode
Issue-Key: cloudfront|ListDistributionsByRealtimeLogConfig|2xx->2xx|$.DistributionList.Items.DistributionSummary[Id="E7IYCGPKTANSF3"].Logging
Issue-Key: cloudfront|ListDistributionsByRealtimeLogConfig|2xx->2xx|$.DistributionList.Items.DistributionSummary[Id="EJZ50Z92T9DP30"].AdminEnabled
Issue-Key: cloudfront|ListDistributionsByRealtimeLogConfig|2xx->2xx|$.DistributionList.Items.DistributionSummary[Id="EJZ50Z92T9DP30"].ConnectionMode
Issue-Key: cloudfront|ListDistributionsByRealtimeLogConfig|2xx->2xx|$.DistributionList.Items.DistributionSummary[Id="EJZ50Z92T9DP30"].Logging
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# CloudFront DistributionSummary omits Logging, AdminEnabled and ConnectionMode

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDistributionsByRealtimeLogConfig

## Description
The distribution summaries the emulator serializes in a distribution listing are missing three elements that AWS always includes, for every summary in the page. 2 net-new causes (the same serializer, exercised on a one-item and a two-item page).

Cause 1 of 2: ListDistributionsByRealtimeLogConfig, single-item page.
AWS: 200 and each `DistributionList.Items.DistributionSummary` carries `ConnectionMode`, `AdminEnabled` and a `Logging` block. Smithy: `DistributionSummary.ConnectionMode` -> enum `ConnectionMode` ("whether the connection mode is through a standard distribution (direct) or a multi-tenant distribution"); `Logging` and `AdminEnabled` are not members of the modelled `DistributionSummary`, so for those two it is recorded behavior only — the recording shows `Logging` serialized as the four-element block {Enabled, IncludeCookies, Bucket, Prefix} (Bucket/Prefix empty when logging is off) and `AdminEnabled` as a boolean. The values are those of the distribution being summarized, not constants.
Emulator: 200 with all three elements absent from the summary.
Why: a client that reads a listing instead of a per-distribution Get to learn whether access logging is on, whether the distribution is admin-enabled, or whether it is a direct or tenant-only distribution finds no element and must either fail or re-read every distribution individually; `Logging` in particular is a required-looking block whose absence breaks strict XML consumers.
Fix: the `DistributionSummary` serializer shared by the distribution-listing handlers — emit Logging, AdminEnabled and ConnectionMode from the distribution's stored config.
Traces: cloudfront-staging-copy-and-realtime-log-listing#task#9.

Cause 2 of 2: the same listing over a two-item page, after a staging copy.
AWS: 200 with Logging, AdminEnabled and ConnectionMode present on BOTH summaries (the primary and the staging copy).
Emulator: 200 with all three absent from both summaries.
Why/Fix: as Cause 1; recorded separately because it shows the omission is per-item and not a one-distribution artefact.
Traces: cloudfront-staging-copy-and-realtime-log-listing#task#14.

## Evidence
Replay of simparity-wire-aws-v1, fixture cloudfront-staging-copy-and-realtime-log-listing (status 200 matches in both):
- task#9: $.DistributionList.Items.DistributionSummary.Logging {'Enabled':'false','IncludeCookies':'false','Bucket':'','Prefix':''} -> None; .AdminEnabled 'true' -> None; .ConnectionMode 'direct' -> None.
- task#14: the same three elements missing from each of the two DistributionSummary entries in the page.
Smithy: DistributionSummary.ConnectionMode is a modelled enum member; Logging/AdminEnabled are recorded-only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Create a distribution attached to a realtime log config, then POST /2020-05-31/distributionsByRealtimeLogConfig naming that config.
3. Inspect each DistributionSummary in the returned DistributionList: Logging, AdminEnabled and ConnectionMode are absent.
4. Copy the distribution to staging and repeat: both summaries are still missing all three.
5. Re-replay the fixture steps under Traces.
