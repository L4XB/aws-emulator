Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-create-distribution-origin-config-bounds-rejected
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-create-distribution-origin-config-bounds-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateDistribution|2xx->2xx|$.Distribution.DistributionConfig
Issue-Commit: c20ea590b5d8cafac06d56e7f4aa636cefcfb9cf
Issue-Resolution: DECLINED — the echoed configuration already is the stored one, member for member; the only element that differs is the ORDER of the two Origin items, which the recording discloses and no modelled member derives, so the replay key stays still_failing (see "Resolution" below)

# CloudFront CreateDistribution echoes a DistributionConfig that is not the configuration AWS reports

## Resolution — the one cause was DECLINED, and no handler changed

The rule this report formulates — the 201 carries "the submitted configuration AS THE SERVICE
RESOLVED IT ... the caller's members echoed unchanged and in the order submitted, plus every
member the service materialises on the way in" — is what the service already does, and the one
element of the subtree that still differs from the recording is the ORDER of the two `Origin`
items, nothing else.

That was established by experiment rather than by inference. With the two origins SWAPPED in the
stored and echoed configuration, every one of the fixture's 11 steps replays clean (the key is
reported `fixed`); with them in the order the request stated, the create's echo is the only
divergence the fixture reports. So every other element this report enumerates —
`Aliases{Quantity 0}`, `DefaultRootObject ''`, each origin's `OriginPath ''`,
`CustomHeaders{Quantity n}`, `ConnectionAttempts`, `ConnectionTimeout`,
`OriginShield{Enabled false}`, `OriginAccessControlId ''` and `CustomOriginConfig` with
`OriginSslProtocols{Quantity 3, TLSv1/TLSv1.1/TLSv1.2}` beside the submitted ports, protocol
policy and timeouts; the origin group's `FailoverCriteria` statuses, its two `Members` and the
supplied `SelectionCriteria 'default'`; and the default behaviour's `TrustedSigners`,
`TrustedKeyGroups` and emitted method order — already agrees with the recording.

The recorded REQUEST of that step states its origins as `primary` first (the origin carrying the
one `OriginCustomHeader` and the explicit connection and timeout members) and `secondary` second
(stating none of them); the recorded RESPONSE reports `secondary` first. The order AWS reported is
therefore neither the submitted one nor the ascending order of the origin ids or of their domain
names (`...origin-primary-...` sorts before `...origin-secondary-...`), and it follows from no
member the model defines: `Origins$Items` is a list with no stated reordering, and nothing in
`CreateDistribution`'s, `Origins`' or `Origin`'s documentation says the service permutes it. Only
a choice with no rule behind it — reversing the caller's list, or sorting it descending —
reproduces that order, on the evidence of this one two-element recording; the order carries no
semantics either, since a cache behaviour resolves its target by `TargetOriginId` and never by
position. Writing such a permutation in would be a rule fitted to the recorded instance, and it
would contradict the order every other projection and every existing suite asserts.

No refusal and no message is involved: both sides answer 201 with the member present and
well-formed, and the status, the `ETag` and the `Location` all match.

The replay key `cloudfront|CreateDistribution|2xx->2xx|$.Distribution.DistributionConfig`
therefore remains `still_failing`. The rule itself is pinned: the ORDER half now by
`services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/tests/all/echoed_list_order.rs`
(`the_reported_list_order_follows_the_submitted_one` — three and four origins submitted in an
order that is neither the one their ids sort in nor its reverse, plus two origins under an origin
group, asserted on the create's echo, on `GetDistribution`, on `GetDistributionConfig` and again
after an `UpdateDistribution` that submits the same elements rotated), and the per-member half by
`tests/all/origin_connection_members.rs` (RULE 2) and `tests/all/cache_behavior_target_origin.rs`
(RULE 2). A change that sorted, reversed or canonicalised a submitted list now fails those suites.

> _Note: this issue was identified against the code base at commit `c20ea590b5d8cafac06d56e7f4aa636cefcfb9cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
ONE cause.

Cause 1 of 1: the 201 a successful CreateDistribution answers with carries a `Distribution.DistributionConfig` that differs from the configuration AWS reports for the same submitted document, and the divergence is at the whole `$.Distribution.DistributionConfig` node rather than at one leaf — i.e. the echoed configuration subtree does not align with AWS's, not merely a single member's value.
AWS: 201 whose `Distribution.DistributionConfig` is the submitted configuration AS THE SERVICE RESOLVED IT — the caller's members echoed unchanged and in the order submitted, plus every member the service materialises on the way in (Smithy: CreateDistribution input DistributionConfig is the httpPayload, output Distribution is the httpPayload, http {method POST, uri /2020-05-31/distribution, code 201}; Distribution.DistributionConfig required). For the configuration this step submits (two custom origins plus one origin group, the default cache behaviour targeting the origin group) the recorded response reports, member for member: `Aliases{Quantity 0}`, `DefaultRootObject ''`, `Origins{Quantity 2}` with its two `Origin` items in the submitted order, each origin carrying `OriginPath ''`, `CustomHeaders{Quantity n}`, `ConnectionAttempts`, `ConnectionTimeout`, `OriginShield{Enabled false}`, `OriginAccessControlId ''` and, inside `CustomOriginConfig`, `OriginSslProtocols{Quantity 3, Items TLSv1/TLSv1.1/TLSv1.2}` beside the submitted `HTTPPort`/`HTTPSPort`/`OriginProtocolPolicy`/`OriginReadTimeout`/`OriginKeepaliveTimeout`; `OriginGroups{Quantity 1}` whose group carries its `FailoverCriteria` status codes, its two `Members`, and the service-supplied `SelectionCriteria 'default'`; and a `DefaultCacheBehavior` carrying `TrustedSigners{Enabled false, Quantity 0}`, `TrustedKeyGroups{Enabled false, Quantity 0}` and `AllowedMethods` emitted in CloudFront's own method order.
Emulator: the step answers 201 (the status and the rest of the response agree) but the replay reports `$.Distribution.DistributionConfig` value_mismatch against that recorded subtree, so the configuration the create echoes is not the one AWS reports for this document. The divergence is raised at the subtree, which is where a structural difference lands — a missing or extra element, or elements that no longer align — rather than at a single member's path.
Why: the create's echo is what a client stores as the distribution's configuration and what it round-trips into UpdateDistribution; an echo that is not the resolved configuration makes a read-modify-write of the distribution submit a document AWS never produced, and anything that diffs the echo against its own request (CDK/CloudFormation drift detection, config assertions) reports a difference that does not exist on AWS.
Fix: CreateDistribution's response projection together with the submitted-configuration resolution in cloudfront state (`resolve_distribution_config` and the per-member resolvers it calls for origins, origin groups and the cache behaviours) — it must report the configuration as stored, with every service-supplied member present and the submitted list order preserved. The method-order and origin-group `SelectionCriteria` resolutions already exist in this checkout, so the diverging element is elsewhere in that subtree: diff the whole echoed `DistributionConfig` against the recorded one for this step rather than hunting one member.
Traces: cloudfront-create-distribution-origin-config-bounds-rejected#task#6 (the accepted create that follows this fixture's rejected out-of-bounds origin configurations). Code: services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/state/configuration.rs lines 4707-4785 (resolve_distribution_config) and 4787-4802 (resolve_origin); src/state/origin_groups.rs lines 20-42; src/state/configuration.rs lines 45-59 (the emitted method order).

The generated distribution id, the probe's origin domain names and the caller reference in the recorded document are per-run values and are no part of the requirement; the requirement is that the echoed configuration be the resolved configuration for whatever document was submitted.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, /__admin/health 200; 1442 steps, 1390 passed, 52 mismatched, score 96.4%). One unowned mismatch cluster (stub_path empty, owned_by empty), expected_status 201 == actual_status 201:
- CreateDistribution 201->201 — cloudfront-create-distribution-origin-config-bounds-rejected#task#6, divergence key `service=cloudfront|CreateDistribution|status=201->201|keys=$.Distribution.DistributionConfig`, verdict value_mismatch on `$.Distribution.DistributionConfig` (1 affected step).
- The recorded (expected) subtree the replay quotes for that key is the resolved configuration described above: Aliases{Quantity 0}; DefaultRootObject ''; Origins{Quantity 2} with the 'secondary' origin item first and 'primary' second, each with OriginPath '', CustomHeaders (Quantity 0 on secondary, Quantity 1 with OriginCustomHeader{HeaderName 'X-Probe-Origin', HeaderValue 'primary'} on primary), CustomOriginConfig{HTTPPort 80, HTTPSPort 443, OriginProtocolPolicy 'https-only', OriginSslProtocols{Quantity 3, Items TLSv1/TLSv1.1/TLSv1.2}, OriginReadTimeout 30 resp. 45, OriginKeepaliveTimeout 5 resp. 10}, ConnectionAttempts 3 resp. 2, ConnectionTimeout 10 resp. 5, OriginShield{Enabled false}, OriginAccessControlId ''; OriginGroups{Quantity 1} with OriginGroup{Id 'origin-group-1', FailoverCriteria{StatusCodes{Quantity 2, Items 429/500}}, Members{Quantity 2, Items primary/secondary}, SelectionCriteria 'default'}; DefaultCacheBehavior{TargetOriginId 'origin-group-1', TrustedSigners{Enabled false, Quantity 0}, TrustedKeyGroups{Enabled false, Quantity 0}, ViewerProtocolPolicy 'allow-all', AllowedMethods{Quantity 2, Items beginning with HEAD}}.
- Code read in this checkout: the configuration resolution that feeds this echo is src/state/configuration.rs::resolve_distribution_config (lines 4707-4785), which maps the submitted origins in place (so list order is preserved there), src/state/origin_groups.rs::resolve_origin_group (SelectionCriteria 'default'), and src/state/configuration.rs::resolve_allowed_methods with EMITTED_METHOD_ORDER = [HEAD, DELETE, POST, GET, OPTIONS, PUT, PATCH] — none of which accounts for the divergence, so the failing element has to be identified by diffing the emitted subtree against the recorded one on this step.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Fixture cloudfront-create-distribution-origin-config-bounds-rejected, step task#6: POST /2020-05-31/distribution with that step's DistributionConfig (two custom origins, one origin group, the default cache behaviour targeting the origin group). The call answers 201.
3. Compare the response's whole Distribution.DistributionConfig subtree, element by element and in document order, with the recorded one for that step: the replay flags the subtree, not a single member, so look for an element that is missing, extra, or out of order.
4. Re-read the same distribution with GetDistribution and compare its DistributionConfig with the create's echo — both must report the one resolved configuration.
