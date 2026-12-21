Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-domain-tls-policy-change-and-upgrade-eligibility
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-domain-tls-policy-change-and-upgrade-eligibility
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|DescribeDomains|2xx->2xx|$.DomainStatusList[*].OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours
Issue-Key: es|UpdateDomainConfig|2xx->2xx|$.DomainConfig.OffPeakWindowOptions.Options.OffPeakWindow.WindowStartTime.Hours
Issue-Key: es|DescribeDomainConfig|2xx->2xx|$.DomainConfig.OffPeakWindowOptions.Options.OffPeakWindow.WindowStartTime.Hours
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: ff2c8ef57c505391eee314e3e7325c4d64894a5a

# es: domain off-peak window start hour is served from a fixed emulator constant, not the domain's configured window

> _Note: this issue was identified against the code base at commit `ff2c8ef57c505391eee314e3e7325c4d64894a5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomains

## Description
3 net-new causes on the es (Amazon OpenSearch Service, endpoint prefix `es`) control plane, all one fault seen through three different projections of the same domain: the off-peak maintenance window's start hour that the emulator publishes is a single fixed value baked into the emulator, not the window that belongs to the domain under test. Every one of the three steps is a 200 response whose only diverging member is OffPeakWindow.WindowStartTime.Hours, and in all three the emulator reports 5 where the recording reports 6 — across a read of the domain list, a config write, and a read of the config. A fixer must close all three.

AWS: Smithy com.amazonaws.opensearch#OffPeakWindowOptions -> {Enabled: boolean, OffPeakWindow: OffPeakWindow}; com.amazonaws.opensearch#OffPeakWindow.WindowStartTime -> com.amazonaws.opensearch#WindowStartTime {Hours: StartTimeHours, required, default 0, @range 0..23, doc "The start hour of the window in Coordinated Universal Time (UTC), using 24-hour time"; Minutes: StartTimeMinutes, required, default 0, @range 0..59}. OffPeakWindow's doc states the window is "A custom 10-hour, low-traffic window during which OpenSearch Service can perform mandatory configuration changes on the domain" and WindowStartTime is "The desired start time" — i.e. the hour is per-domain state the service stores and reads back, not a service-wide constant. The model states no default start hour, so what the recording shows is recorded behavior only: for the domain exercised by fixture opensearch-domain-tls-policy-change-and-upgrade-eligibility, AWS reports WindowStartTime.Hours = 6 on the domain-list read, on the UpdateDomainConfig response and on the DescribeDomainConfig read — the same hour at all three points, because it is that domain's stored window.

Emulator: answers 200 at all three steps with WindowStartTime.Hours = 5 (Minutes is correct). Hypothesis: the handler serves a hard-coded default hour rather than the window held in the domain's state, so whatever the domain was created or updated with is discarded and the one constant is echoed by every projection. The already-open issue 20261213T222510Z-es-domain-responses-author-their-own-off-peak.md reported the mirror of this on the create path (it recorded the emulator serving 6 where the create-default recording carries 5); the emulator now serves 5 unconditionally, which is why these three steps — whose domain's window is 6 — diverge in the opposite direction. That open issue carries replay keys only for the esdef-create-domain-* fixtures and for domain-upgrade-eligibility-check-history, so it does not cover any of the three steps below; replay reports owned_by empty for all three.

Cause 1 of 3 — DescribeDomains reports the wrong off-peak start hour (fixture opensearch-domain-tls-policy-change-and-upgrade-eligibility, step task#2, DescribeDomains, 200 vs 200).
AWS: $.DomainStatusList[0].OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours = 6 for this domain (recorded behavior only; the model fixes no default).
Emulator: 200 with that member = 5.
Why: a client that enumerates its domains to render or audit their maintenance schedules is told every domain's mandatory-change window opens at the emulator's constant hour, so a domain whose window was configured to another hour reads back wrong and any assertion against the configured value fails.
Fix: the DomainStatus projection used by the DescribeDomains handler must read the domain's stored OffPeakWindowOptions instead of a literal default.

Cause 2 of 3 — UpdateDomainConfig echoes the constant instead of the domain's window (fixture opensearch-domain-tls-policy-change-and-upgrade-eligibility, step task#3, UpdateDomainConfig, 200 vs 200).
AWS: $.DomainConfig.OffPeakWindowOptions.Options.OffPeakWindow.WindowStartTime.Hours = 6 — the write response restates the domain's off-peak window unchanged, because this request changes a different part of the config (recorded behavior only).
Emulator: 200 with that member = 5, i.e. the write response reports an off-peak hour the domain does not have.
Why: the write response is what a client diffs to confirm what the service applied; reporting a different start hour than the stored one makes an unrelated config update look as though it silently moved the maintenance window.
Fix: the UpdateDomainConfig handler's DomainConfig projection — it must carry the stored off-peak window (and persist a client-supplied one) rather than re-deriving it from a default.

Cause 3 of 3 — DescribeDomainConfig repeats the constant on read-back (fixture opensearch-domain-tls-policy-change-and-upgrade-eligibility, step task#5, DescribeDomainConfig, 200 vs 200).
AWS: $.DomainConfig.OffPeakWindowOptions.Options.OffPeakWindow.WindowStartTime.Hours = 6 (recorded behavior only).
Emulator: 200 with that member = 5.
Why: DescribeDomainConfig is the authoritative read of a domain's configuration, so the wrong hour is durable rather than a write-time artifact: a client can never observe the window it configured.
Fix: the same stored off-peak window must back the DescribeDomainConfig projection; once the domain's OffPeakWindowOptions is real state written by create/update, this read needs no separate rule, only re-verification.

All three members fall inside the modeled @range 0..23, so this is not a constraint violation — it is the wrong value, and it is wrong identically in every projection, which is what identifies the fault as one constant standing in for per-domain state.

## Evidence
Replay of simparity-wire-aws-v1 against this checkout (emulator_up true, score 81.4%).
Cause 1 — opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#2, DescribeDomains, expected status 200 / actual 200: $.DomainStatusList[0].OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours: value_mismatch (expected 6, got 5). divergence_key service=es|DescribeDomains|status=200->200|keys=$.DomainStatusList[0].OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours; affected_count 1; owned_by empty; stub_path empty.
Cause 2 — opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#3, UpdateDomainConfig, 200 vs 200: $.DomainConfig.OffPeakWindowOptions.Options.OffPeakWindow.WindowStartTime.Hours: value_mismatch (expected 6, got 5). divergence_key service=es|UpdateDomainConfig|status=200->200|keys=$.DomainConfig.OffPeakWindowOptions.Options.OffPeakWindow.WindowStartTime.Hours; affected_count 1; owned_by empty.
Cause 3 — opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#5, DescribeDomainConfig, 200 vs 200: $.DomainConfig.OffPeakWindowOptions.Options.OffPeakWindow.WindowStartTime.Hours: value_mismatch (expected 6, got 5). divergence_key service=es|DescribeDomainConfig|status=200->200|keys=$.DomainConfig.OffPeakWindowOptions.Options.OffPeakWindow.WindowStartTime.Hours; affected_count 1; owned_by empty.
No status, error code or error message diverges in any of the three steps — the responses are 200 and structurally complete; the single diverging member is the off-peak window start hour, and it diverges by the same amount in all three.
Model cited: com.amazonaws.opensearch#WindowStartTime.Hours (required, default 0, @range 0..23) and com.amazonaws.opensearch#OffPeakWindowOptions.OffPeakWindow, from services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json.
Related open issue (does NOT cover these steps): 20261213T222510Z-es-domain-responses-author-their-own-off-peak.md, whose replay keys name only esdef-create-domain-gp2-server-defaults, esdef-create-domain-gp3-server-defaults and domain-upgrade-eligibility-check-history.

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture opensearch-domain-tls-policy-change-and-upgrade-eligibility up to step task#2 (DescribeDomains over the domain created earlier in the fixture) and read $.DomainStatusList[0].OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours in the 200 response — the emulator reports 5, the recording 6.
3. Cause 2: continue to step task#3 (UpdateDomainConfig on the same domain, changing the TLS security policy) and read $.DomainConfig.OffPeakWindowOptions.Options.OffPeakWindow.WindowStartTime.Hours in the 200 response — again 5 instead of 6, although the request does not touch the off-peak window.
4. Cause 3: continue to step task#5 (DescribeDomainConfig on the same domain) and read the same member — still 5 instead of 6, confirming the value is not read from the domain's state.
5. Cross-check that the value is a constant rather than per-domain state: the create-path fixtures esdef-create-domain-gp2-server-defaults / esdef-create-domain-gp3-server-defaults now pass on this member with 5, so every domain in the corpus is served the same hour.
