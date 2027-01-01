Issue-Source: trace-sweep-divergence
Issue-Trace: mailmanager-ingress-point-read-reflects-create-members
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mailmanager-ingress-point-read-reflects-create-members mailmanager-public-auth-ingress-point-tls-policy-is-fixed mailmanager-rule-set-update-replaces-rules-and-keeps-omitted-ones mailmanager-traffic-policy-update-changes-only-the-members-it-names mailmanager-relay-in-use-by-rule-set-delete-refused mailmanager-relay-name-pattern-refuses-a-dot mailmanager-archive-in-use-by-rule-set-delete
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager|CreateRuleSet|2xx->2xx|$.RuleSetId
Issue-Key: mailmanager|CreateTrafficPolicy|2xx->2xx|$.TrafficPolicyId
Issue-Key: mailmanager|CreateIngressPoint|2xx->2xx|$.IngressPointId
Issue-Key: mailmanager|GetRelay|2xx->2xx|$.RelayArn
Issue-Related: 20261229T163756Z-mailmanager-delete-does-not-refuse-a-resource-still.md
Issue-Related: 20261229T163756Z-mailmanager-mutations-do-not-reach-stored-state-update.md
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: e94606dc946d6fb803e5904f2ab98121e895f6f7

# mailmanager resource projections diverge: unprefixed ids, wrong relay ARN resource type, constant SMTP password version, unpersisted archive retention

> _Note: this issue was identified against the code base at commit `e94606dc946d6fb803e5904f2ab98121e895f6f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRuleSet

## Description
Four defects in the values the Mail Manager emulator projects onto successful responses — all are 200s whose payload differs from what AWS serves. A fixer must close ALL FOUR before submitting.

Cause 1 of 4: CreateRuleSet, CreateTrafficPolicy and CreateIngressPoint mint identifiers with no resource-type prefix.
AWS: recorded behavior only — the Smithy model constrains RuleSetId / TrafficPolicyId / IngressPointId only by @length min 1 max 100 (com.amazonaws.mailmanager#RuleSetId, #TrafficPolicyId, #IngressPointId), so the form is not modelled, but every recording returns `<type-prefix>-<generated lower-case alphanumerics>`: `rs-` for a rule set, `tp-` for a traffic policy, `inp-` for an ingress point. The prefix is fixed text determined by the resource kind; the suffix is freshly generated per resource and is never a literal from any one recording.
Emulator: each Create* answers a bare 32-character lower-case hex string with no prefix.
Why: a client that tells Mail Manager resource kinds apart by their id prefix (console, CLI, CloudFormation and any client-side id validation) cannot classify an id the emulator just minted, and ids of the three kinds become interchangeable.
Fix: the id generator used by the create handlers in services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/create_rule_set.rs, create_traffic_policy.rs and create_ingress_point.rs (and the state that stores them, src/state.rs).
Related: open issue 20261229T143510Z-mailmanager-5-net-new-causes-rule-set-traffic.md describes the same minting defect from the behavioral suite, but it carries no wire-fixture replay key, so these three clusters are filed here and should be re-replayed with that fix.
Traces: mailmanager-ingress-point-read-reflects-create-members#setup#1 (CreateRuleSet), #setup#2 (CreateTrafficPolicy), #task#3 (CreateIngressPoint); the same clusters cover mailmanager-public-auth-ingress-point-tls-policy-is-fixed#setup#1..3, mailmanager-rule-set-update-replaces-rules-and-keeps-omitted-ones#task#1 and mailmanager-traffic-policy-update-changes-only-the-members-it-names#task#1.

Cause 2 of 4: a relay's ARN uses the wrong resource type.
AWS: the relay ARN's resource segment is `mailmanager-smtp-relay/<relayId>`, i.e. `arn:<partition>:ses:<region>:<account>:mailmanager-smtp-relay/<relayId>` (Smithy: com.amazonaws.mailmanager#RelayArn is an @arnReference string, so the resource type is recorded behavior only; partition, region, account and relay id are environment/per-run values, the literal `mailmanager-smtp-relay/` is fixed text).
Emulator: GetRelay (and the create/list paths that build the same ARN) answers `...:mailmanager-relay/<relayId>`.
Why: any client that constructs or matches a relay ARN — IAM resource conditions, tagging, cross-service references — builds an ARN that does not name the resource, and policy matching against `mailmanager-smtp-relay/*` fails.
Fix: the relay ARN formatter in src/ops/get_relay.rs / the shared ARN builder in src/state.rs.
Traces: mailmanager-relay-in-use-by-rule-set-delete-refused#task#2 (also mailmanager-relay-name-pattern-refuses-a-dot#task#3).

Cause 3 of 4: an AUTH ingress point's SmtpPasswordVersion is the constant `v1`.
AWS: GetIngressPoint projects IngressPointAuthConfiguration.IngressPointPasswordConfiguration.SmtpPasswordVersion as a generated per-endpoint version value (Smithy: com.amazonaws.mailmanager#IngressPointPasswordConfiguration.SmtpPasswordVersion is a String documented as the endpoint's current password version/expiry marker); the recording asserts its shape, not a literal, and the recorded shape is not the two-character literal `v1`.
Emulator: answers the hard-coded string `v1` for every ingress point and never changes it.
Why: a client that detects a password rotation by comparing the version it last saw cannot ever observe a change, so credential-rotation flows never progress.
Fix: the auth-configuration projection in src/ops/get_ingress_point.rs plus the ingress-point state that should hold a generated version value.
Traces: mailmanager-public-auth-ingress-point-tls-policy-is-fixed#task#4 (and #task#8).

Cause 4 of 4: an archive's retention period is not persisted from CreateArchive.
AWS: GetArchive answers the Retention union the archive was created with — `{'RetentionPeriod': 'SIX_MONTHS'}` when CreateArchive named SIX_MONTHS (Smithy: com.amazonaws.mailmanager#ArchiveRetention is a union with member RetentionPeriod -> #RetentionPeriod, values THREE_MONTHS, SIX_MONTHS, ..., PERMANENT).
Emulator: GetArchive answers Retention.RetentionPeriod = PERMANENT regardless of what the create requested — i.e. the create's retention is dropped and a default substituted.
Why: a client reading back its archive sees a retention policy it never asked for; an archive created with a finite retention appears to keep mail forever, which is a compliance-relevant difference.
Fix: carry Retention from src/ops/create_archive.rs into the archive state and project it in src/ops/get_archive.rs (and the update path) instead of defaulting to PERMANENT.
Traces: mailmanager-archive-in-use-by-rule-set-delete#task#9 and #task#4.

## Evidence
Cause 1 — CreateRuleSet: expected a RuleSetId of the recorded `rs-<generated>` shape, actual '3a3a6fa23e7ab8be910a2dec89025cc1'; CreateTrafficPolicy: expected `tp-<generated>`, actual '2313b0abc7a72b5f910a2dec89025cc1'; CreateIngressPoint: expected `inp-<generated>`, actual '32e686bc347d3379910a2dec89025cc1'. (The hex strings are per-run values; the missing prefix is the divergence.)

Cause 2 — GetRelay: expected RelayArn 'arn:aws:ses:<region>:<account>:mailmanager-smtp-relay/<relayId>', actual 'arn:aws:ses:<region>:<account>:mailmanager-relay/<relayId>' (status 200 both sides; only the resource-type literal differs).

Cause 3 — GetIngressPoint: expected IngressPointAuthConfiguration.IngressPointPasswordConfiguration.SmtpPasswordVersion of the recorded shape, actual the literal 'v1'.

Cause 4 — GetArchive: expected Retention.RetentionPeriod 'SIX_MONTHS' (the value CreateArchive was given), actual 'PERMANENT'; status 200 both sides.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a botocore `mailmanager` client at it.
2. Cause 1: create_rule_set, create_traffic_policy and create_ingress_point, and inspect the three returned ids — each is a bare 32-char hex with no rs-/tp-/inp- prefix.
3. Cause 2: create_relay(...), then get_relay(RelayId=<id>) and inspect RelayArn's resource segment.
4. Cause 3: create an AUTH ingress point, poll get_ingress_point until ACTIVE and inspect IngressPointAuthConfiguration.IngressPointPasswordConfiguration.SmtpPasswordVersion.
5. Cause 4: create_archive(ArchiveName=..., Retention={'RetentionPeriod': 'SIX_MONTHS'}), then get_archive(ArchiveId=<id>) and inspect Retention.
6. Re-replay the fixture steps listed in trace_ids to confirm.
