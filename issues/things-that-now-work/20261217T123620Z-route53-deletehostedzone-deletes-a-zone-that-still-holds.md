Issue-Source: trace-sweep-divergence
Issue-Trace: route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|DeleteHostedZone|4xx->2xx|$.ErrorResponse
Issue-Key: route53|DeleteHostedZone|4xx->2xx|status
Issue-Key: route53|DeleteResourceRecordSetProtections|2xx->4xx|$.DeleteResourceRecordSetProtectionsResponse
Issue-Key: route53|DeleteResourceRecordSetProtections|2xx->4xx|status
Issue-Key: route53|ListResourceRecordSetProtections|2xx->4xx|$.ListResourceRecordSetProtectionsResponse
Issue-Key: route53|ListResourceRecordSetProtections|2xx->4xx|status
Issue-Key: route53|DeleteResourceRecordSetProtections|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: route53|DeleteResourceRecordSetProtections|4xx->4xx|$.ErrorResponse.Error.Errors
Issue-Key: route53|DeleteResourceRecordSetProtections|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|DeleteResourceRecordSetProtections|4xx->4xx|status
Issue-Key: route53|ChangeResourceRecordSets|2xx->4xx|$.ChangeResourceRecordSetsResponse
Issue-Key: route53|ChangeResourceRecordSets|2xx->4xx|status
Issue-Key: route53|DeleteHostedZone|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53 DeleteHostedZone deletes a zone that still holds record-set protections

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteHostedZone

## Description
Seven net-new causes in service route53: DeleteHostedZone ignores the record-set protections a zone holds, so the zone is destroyed where AWS refuses the delete, and every subsequent step in the fixture is then answered 404 against a zone that should still exist. Open issue 20261216T221208Z-route53-10-net-new-causes-record-set-protection.md reports the delete gate from the BEHAVIORAL suite, but it carries no wire replay key for any of these steps, so all seven are net-new here. Each cause is numbered with its own fixture/step; all seven must be closed before submitting.

Cause 1 of 7 (root): DeleteHostedZone succeeds while a protection remains.
AWS: Smithy: DeleteHostedZone DELETE /2013-04-01/hostedzone/{Id}, errors {HostedZoneNotEmpty 400, InvalidDomainName 400, InvalidInput 400, NoSuchHostedZone 404, PriorRequestNotComplete 400}. A zone that still holds a resource-record-set protection cannot be deleted: the call is refused 400 with Code HostedZoneInUse and Message 'Hosted Zone HostedZoneId:<zone id> has resource record set protections. All resource record set protections need to be deleted (DeleteResourceRecordSetProtections) before deleting hosted zone.' — fixed text with the zone id interpolated — and the zone and its protections survive.
Emulator: 200 with a ChangeInfo and no ErrorResponse at all; the zone is gone together with its protections.
Why: the protection is the interlock against losing a pinned name. A stack teardown or an operator script removes a zone AWS would have held back, the data is unrecoverable, and the refusal branch a client tests against never fires.
Fix: the DeleteHostedZone handler's emptiness/in-use gate — it must count record-set protections and raise HostedZoneInUse before any state change.
Traces: route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion#task#6.

Cause 2 of 7: DeleteResourceRecordSetProtections on the surviving zone answers 404 instead of 200.
AWS: with the zone still present, deleting the protection answers 200 with an empty DeleteResourceRecordSetProtectionsResponse.
Emulator: 404 — the zone was destroyed by cause 1, so the protection cannot be lifted.
Why: the documented remediation path (delete the protection, then the zone) is unreachable.
Fix: closes with cause 1; re-replay this step to confirm.
Traces: route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion#task#7.

Cause 3 of 7: ListResourceRecordSetProtections answers 404 instead of an empty listing.
AWS: 200 with an empty ResourceRecordSetProtections element once the protection is gone.
Emulator: 404.
Why: a client confirming the protection was lifted cannot read the zone at all.
Fix: closes with cause 1.
Traces: route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion#task#8.

Cause 4 of 7: deleting an already-deleted protection answers 404 NoSuchHostedZone instead of the batch refusal.
AWS: 400 InvalidResourceRecordSetProtectionBatch, Message '1 of the requested RRSet protection changes failed', with a top-level Errors list holding one ProtectionError {RecordName, RecordType, Code ProtectionNotFound, Message 'No protection exists for this record'}.
Emulator: 404 NoSuchHostedZone 'No hosted zone found with ID: <zone id>'.
Why: the per-entry batch refusal — the only way a client learns which entries failed and why — is unobservable.
Fix: closes with cause 1; the batch refusal envelope itself is the subject of the record-set-protection batch issue filed alongside this one.
Traces: route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion#task#9.

Cause 5 of 7: ChangeResourceRecordSets on the formerly protected set answers 404 instead of applying.
AWS: 200 with ChangeInfo {Id, Status PENDING, SubmittedAt} — with the protection lifted, the change AWS previously refused now applies.
Emulator: 404.
Why: the 'protection lifted, change now allowed' transition — the point of the whole lifecycle — never happens.
Fix: closes with cause 1.
Traces: route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion#task#10.

Cause 6 of 7: the teardown record deletion answers 404 instead of 200.
AWS: 200.
Emulator: 404 against the destroyed zone.
Why: teardown cannot complete, so a replay of the fixture starts from dirty state.
Fix: closes with cause 1.
Traces: route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion#teardown#12.

Cause 7 of 7: the teardown DeleteHostedZone answers 404 instead of 200.
AWS: 200 — the zone is deleted here, after its protections and records are gone.
Emulator: 404, because it was already deleted at cause 1.
Why: as cause 6; the only successful delete in the fixture is the one AWS refuses.
Fix: closes with cause 1.
Traces: route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion#teardown#13.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (780/894 steps passed, bootstrap_signal=false, 58 divergence clusters).

Cause 1 — route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion#task#6, DeleteHostedZone, expected 400 / actual 200: $.ErrorResponse missing — expected {'Error': {'Type': 'Sender', 'Code': 'HostedZoneInUse', 'Message': 'Hosted Zone HostedZoneId:ZT2AMN1KJ106TOT has resource record set protections. All resource record set protections need to be deleted (DeleteResourceRecordSetProtections) before deleting hosted zone.'}, 'RequestId': <shaped-not-asserted>}, got None.
Cause 2 — #task#7, DeleteResourceRecordSetProtections, expected 200 / actual 404 ($.DeleteResourceRecordSetProtectionsResponse missing).
Cause 3 — #task#8, ListResourceRecordSetProtections, expected 200 with {'ResourceRecordSetProtections': ''} / actual 404.
Cause 4 — #task#9, DeleteResourceRecordSetProtections, expected 400 / actual 404: Code expected 'InvalidResourceRecordSetProtectionBatch', got 'NoSuchHostedZone'; Message expected '1 of the requested RRSet protection changes failed', got 'No hosted zone found with ID: ZT2AMN1KJ106TOT'; Error.Errors expected {'ProtectionError': {'RecordName': 'www.<apex>.', 'RecordType': 'A', 'Code': 'ProtectionNotFound', 'Message': 'No protection exists for this record'}}, got None.
Cause 5 — #task#10, ChangeResourceRecordSets, expected 200 with ChangeInfo{Status PENDING} / actual 404.
Cause 6 — #teardown#12, ChangeResourceRecordSets, expected 200 / actual 404.
Cause 7 — #teardown#13, DeleteHostedZone, expected 200 / actual 404.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): DeleteHostedZone DELETE /2013-04-01/hostedzone/{Id} code 200, output ChangeInfo @required, errors {HostedZoneNotEmpty 400, InvalidDomainName 400, InvalidInput 400, NoSuchHostedZone 404, PriorRequestNotComplete 400}; ListResourceRecordSetProtections GET /2013-04-01/hostedzone/{HostedZoneId}/rrsetprotection, errors {InvalidInput 400, InvalidPaginationToken 400, NoSuchHostedZone 404}.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion, step task#6 — create a zone, create a record set, protect it with CreateResourceRecordSetProtections, then DELETE /2013-04-01/hostedzone/<id>; expect 400 with Code HostedZoneInUse and the protections sentence, and expect the zone and its protection to survive.
4. Causes 2-5: the same fixture's task#7..task#10 — delete the protection (200), list protections (200, empty), delete it again (400 InvalidResourceRecordSetProtectionBatch with a ProtectionError entry coded ProtectionNotFound), then change the formerly protected set (200 with ChangeInfo PENDING).
5. Causes 6-7: the same fixture's teardown#12 and teardown#13 — the record deletion and the zone deletion must both answer 200.
