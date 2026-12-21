Issue-Source: trace-sweep-divergence
Issue-Trace: network-firewall-next-generation-policy-dry-run-and-defaults
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: network-firewall-next-generation-policy-dry-run-and-defaults network-firewall-next-generation-policy-lifecycle network-firewall-next-generation-policy-listing-lifecycle
Issue-Shape-Id: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Key: network-firewall|CreateFirewallPolicyV2|2xx->2xx|$.FirewallPolicyV2Response.FirewallPolicyV2Arn
Issue-Key: network-firewall|CreateFirewallPolicyV2|2xx->2xx|$.FirewallPolicyV2Response.LastModifiedTime
Issue-Key: network-firewall|DescribeFirewallPolicyV2|2xx->2xx|$.FirewallPolicyV2Response.FirewallPolicyV2Arn
Issue-Key: network-firewall|DescribeFirewallPolicyV2|2xx->2xx|$.FirewallPolicyV2Response.LastModifiedTime
Issue-Key: network-firewall|DeleteFirewallPolicyV2|2xx->2xx|$.FirewallPolicyV2Response.FirewallPolicyV2Arn
Issue-Key: network-firewall|DeleteFirewallPolicyV2|2xx->2xx|$.FirewallPolicyV2Response.LastModifiedTime
Issue-Key: network-firewall|UpdateFirewallPolicyV2|2xx->2xx|$.FirewallPolicyV2Response.LastModifiedTime
Issue-Key: network-firewall|DeleteFirewallPolicyV2|2xx->2xx|$.FirewallPolicyV2Response.Tags[*]
Issue-Finder-Service: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Trace-Services: com.amazonaws.networkfirewall#NetworkFirewall_20201112
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# network-firewall: FirewallPolicyV2Response is built from the V1 policy record — wrong ARN resource type, raw clock LastModifiedTime, Tags echoed on delete

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFirewallPolicyV2

## Description
Every Next Generation (V2) firewall policy operation returns a FirewallPolicyV2Response that is assembled as if it were a V1 FirewallPolicyResponse: the ARN is minted with the V1 resource type, LastModifiedTime is emitted as the emulator's raw wall-clock value rather than the timestamp form AWS puts on the wire, and DeleteFirewallPolicyV2 echoes the deleted policy's Tags that AWS omits. 6 net-new causes, all in the network-firewall service, spanning Create/Describe/Update/DeleteFirewallPolicyV2.

Cause 1 of 6 — CreateFirewallPolicyV2 returns a firewall-policy ARN instead of a firewall-policy-v2 ARN (fixture network-firewall-next-generation-policy-dry-run-and-defaults, step task#1; same cluster also covers that fixture's task#3, network-firewall-next-generation-policy-lifecycle#task#1 and network-firewall-next-generation-policy-listing-lifecycle#task#1).
AWS: Smithy: CreateFirewallPolicyV2 output carries FirewallPolicyV2Response @required, whose FirewallPolicyV2Arn is @required (ResourceArn, length 1..256, pattern ^arn:aws) and is documented as "The Amazon Resource Name (ARN) of the Next Generation policy". A Next Generation policy is a distinct resource type from a V1 firewall policy, so its ARN uses the firewall-policy-v2 resource type: arn:aws:network-firewall:<region>:<account>:firewall-policy-v2/<FirewallPolicyV2Name>. Also LastModifiedTime targets LastUpdateTime (timestamp) and on the wire is the epoch-seconds timestamp of the last change, not an unrounded process clock reading.
Emulator: returns 200 but with FirewallPolicyV2Arn "arn:aws:network-firewall:us-west-2:000000000000:firewall-policy/<name>" — the V1 firewall-policy resource type — and LastModifiedTime as a raw float epoch with sub-second fraction, which fails the recorded timestamp shape. Hypothesis: the V2 handlers reuse the V1 ARN builder and serialize the stored instant directly.
Why: the ARN is the policy's identity. A client that stores the returned ARN and passes it back as FirewallPolicyV2Arn to Describe/Update/Delete, or that uses it in IAM policies, tags, or CloudFormation references, is naming a V1 resource type that no Next Generation policy has; cross-service references built from it point at the wrong resource class. A client parsing LastModifiedTime also sees a timestamp shape AWS never emits.
Fix: the CreateFirewallPolicyV2 handler's ARN construction and the shared FirewallPolicyV2Response serializer (services/service-com-amazonaws-networkfirewall-networkfirewall-20201112/src/ops/ + src/state.rs).
Traces: network-firewall-next-generation-policy-dry-run-and-defaults#task#1 (cluster also affects #task#3, network-firewall-next-generation-policy-lifecycle#task#1, network-firewall-next-generation-policy-listing-lifecycle#task#1).

Cause 2 of 6 — DescribeFirewallPolicyV2 reports the same wrong ARN resource type (fixture network-firewall-next-generation-policy-dry-run-and-defaults, step task#4).
AWS: Smithy: DescribeFirewallPolicyV2 output carries FirewallPolicyV2Response @required with FirewallPolicyV2Arn @required; the describe must report the policy's own firewall-policy-v2 ARN, identical to the one create returned.
Emulator: 200 with FirewallPolicyV2Arn under the firewall-policy resource type, plus the same raw-clock LastModifiedTime.
Why: a client that reconciles a described policy against its recorded ARN sees a mismatch against real AWS, and read-back validation of an IaC resource fails.
Fix: the DescribeFirewallPolicyV2 handler / the shared FirewallPolicyV2Response serializer.
Traces: network-firewall-next-generation-policy-dry-run-and-defaults#task#4.

Cause 3 of 6 — DeleteFirewallPolicyV2 reports the same wrong ARN resource type (fixture network-firewall-next-generation-policy-dry-run-and-defaults, step task#5).
AWS: Smithy: DeleteFirewallPolicyV2 output carries FirewallPolicyV2Response @required; the deleted policy is reported with its firewall-policy-v2 ARN.
Emulator: 200 with the firewall-policy ARN and the same raw-clock LastModifiedTime.
Why: a client confirming the deletion by matching the returned ARN against the one it holds cannot match it.
Fix: the DeleteFirewallPolicyV2 handler / the shared FirewallPolicyV2Response serializer.
Traces: network-firewall-next-generation-policy-dry-run-and-defaults#task#5.

Cause 4 of 6 — DescribeFirewallPolicyV2 emits LastModifiedTime in a form AWS does not put on the wire (fixture network-firewall-next-generation-policy-lifecycle, step task#3; same cluster also covers that fixture's task#7 and network-firewall-next-generation-policy-listing-lifecycle#task#2).
AWS: Smithy: FirewallPolicyV2Response.LastModifiedTime targets LastUpdateTime (timestamp) — "The last time that the Next Generation policy was changed." Recorded behavior: the response carries a timestamp whose shape the fixture asserts (its exact instant is per-run and not asserted).
Emulator: emits an unrounded floating-point epoch reading with a microsecond fraction, which does not match the recorded timestamp shape. This is a shape divergence, not a clock-value difference: the fixture does not assert the instant.
Why: a client or SDK that parses the member against the modeled timestamp form gets a value it cannot interpret consistently, and any consumer comparing the serialized form across the V1 and V2 surfaces sees two different encodings for the same modeled type.
Fix: the FirewallPolicyV2Response serializer's timestamp handling, so LastModifiedTime is emitted in the same form as the V1 FirewallPolicyResponse.LastModifiedTime that already replays clean.
Traces: network-firewall-next-generation-policy-lifecycle#task#3 (cluster also affects #task#7 and network-firewall-next-generation-policy-listing-lifecycle#task#2).

Cause 5 of 6 — UpdateFirewallPolicyV2 emits the same wrong LastModifiedTime form (fixture network-firewall-next-generation-policy-lifecycle, step task#5).
AWS: Smithy: UpdateFirewallPolicyV2 output carries UpdateToken @required and FirewallPolicyV2Response @required, whose LastModifiedTime (LastUpdateTime, timestamp) reflects the update.
Emulator: 200 with the same unrounded float epoch for $.FirewallPolicyV2Response.LastModifiedTime.
Why: the update path serializes the modeled timestamp in a form AWS never emits, so a client tracking modification times across updates cannot rely on it.
Fix: the same FirewallPolicyV2Response serializer, reached from the UpdateFirewallPolicyV2 handler.
Traces: network-firewall-next-generation-policy-lifecycle#task#5.

Cause 6 of 6 — DeleteFirewallPolicyV2 returns the deleted policy's Tags, which AWS omits (fixture network-firewall-next-generation-policy-lifecycle, step task#8; same cluster also covers network-firewall-next-generation-policy-listing-lifecycle#task#6).
AWS: Smithy: FirewallPolicyV2Response.Tags is an optional TagList (length 1..200). Recorded behavior only: the DeleteFirewallPolicyV2 response for a tagged Next Generation policy carries no Tags member at all — the delete response reports the policy's identity and status, not its tag set.
Emulator: includes $.FirewallPolicyV2Response.Tags with the policy's tag entries (extra, expected None), alongside the same wrong-form LastModifiedTime.
Why: a client that treats the presence of Tags in a delete response as meaningful — for example diffing the delete response against a describe response, or asserting that tags have been released — reads state from the emulator that AWS does not report.
Fix: the DeleteFirewallPolicyV2 handler's response projection, which must not populate Tags.
Traces: network-firewall-next-generation-policy-lifecycle#task#8 (cluster also affects network-firewall-next-generation-policy-listing-lifecycle#task#6).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. All six clusters report owned_by empty and no stub_path, so none is already filed.

Cause 1 — network-firewall-next-generation-policy-dry-run-and-defaults#task#1, CreateFirewallPolicyV2, status 200 vs 200: $.FirewallPolicyV2Response.FirewallPolicyV2Arn expected "arn:aws:network-firewall:us-west-2:000000000000:firewall-policy-v2/sim2real-probe-nfw-ngpdry-28048404", got "arn:aws:network-firewall:us-west-2:000000000000:firewall-policy/sim2real-probe-nfw-ngpdry-28048404"; $.FirewallPolicyV2Response.LastModifiedTime expected a shaped timestamp, got 1797473012.6900501. Cluster also affects #task#3, network-firewall-next-generation-policy-lifecycle#task#1, network-firewall-next-generation-policy-listing-lifecycle#task#1.

Cause 2 — network-firewall-next-generation-policy-dry-run-and-defaults#task#4, DescribeFirewallPolicyV2: same FirewallPolicyV2Arn resource-type mismatch (firewall-policy vs firewall-policy-v2); LastModifiedTime got 1797473012.7165086.

Cause 3 — network-firewall-next-generation-policy-dry-run-and-defaults#task#5, DeleteFirewallPolicyV2: same FirewallPolicyV2Arn resource-type mismatch; LastModifiedTime got 1797473012.7310236.

Cause 4 — network-firewall-next-generation-policy-lifecycle#task#3, DescribeFirewallPolicyV2: $.FirewallPolicyV2Response.LastModifiedTime expected a shaped timestamp, got 1797472995.7576985. Cluster also affects #task#7 and network-firewall-next-generation-policy-listing-lifecycle#task#2.

Cause 5 — network-firewall-next-generation-policy-lifecycle#task#5, UpdateFirewallPolicyV2: $.FirewallPolicyV2Response.LastModifiedTime expected a shaped timestamp, got 1797472995.8011642.

Cause 6 — network-firewall-next-generation-policy-lifecycle#task#8, DeleteFirewallPolicyV2: $.FirewallPolicyV2Response.Tags[0] extra (expected None, got {"Key": "stage", "Value": "initial"}); LastModifiedTime got 1797472995.8335624. Cluster also affects network-firewall-next-generation-policy-listing-lifecycle#task#6.

(The epoch numbers above are that run's clock readings; the requirement is the serialized form of the timestamp, not the instant. The ARN account id and policy name likewise come from the fixture's request — the requirement is the firewall-policy-v2 resource type.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Causes 1-3: replay fixture network-firewall-next-generation-policy-dry-run-and-defaults steps task#1 (CreateFirewallPolicyV2), task#4 (DescribeFirewallPolicyV2) and task#5 (DeleteFirewallPolicyV2); inspect $.FirewallPolicyV2Response.FirewallPolicyV2Arn — the resource type is firewall-policy, not firewall-policy-v2 — and $.FirewallPolicyV2Response.LastModifiedTime.
3. Causes 4-5: replay fixture network-firewall-next-generation-policy-lifecycle steps task#3 (DescribeFirewallPolicyV2) and task#5 (UpdateFirewallPolicyV2); inspect $.FirewallPolicyV2Response.LastModifiedTime, emitted as a raw fractional epoch rather than the recorded timestamp form.
4. Cause 6: create a Next Generation policy with tags and replay fixture network-firewall-next-generation-policy-lifecycle step task#8 (DeleteFirewallPolicyV2); the response carries $.FirewallPolicyV2Response.Tags, which the recording omits.
