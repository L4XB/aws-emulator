Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.rrset-protection-batch-with-one-failing-entry-rejected-and-applies-none route53.rrset-protection-rejects-changes-to-the-protected-name-and-type-until-it-is-deleted route53.rrset-protection-page-token-from-another-zone-rejected route53.rrset-protection-page-token-overrides-a-start-record-name route53.rrset-protection-request-over-one-hundred-entries-rejected route53.rrset-protections-list-returns-at-most-300-per-page route53.hosted-zone-delete-rejected-while-a-reserved-name-protection-remains route53.health-check-source-reused-caller-reference-with-other-settings-rejected route53.delete-health-check-source-while-creating-rejected route53.update-health-check-with-its-current-alarm-picks-up-changed-alarm-settings route53.reusable-delegation-set-from-a-private-zone-rejected
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.rrset-protection-batch-with-one-failing-entry-rejected-and-applies-none|run#19|AssertionError|assert _summary(resp) == ("InvalidResourceRecordSetProtectionBatch", one_failed), resp["Error"]
Issue-Key: route53.rrset-protection-rejects-changes-to-the-protected-name-and-type-until-it-is-deleted|run#22|AssertionError|assert got == ("InvalidChangeBatch", f"[{guarded_msg}]"), f"UPSERT of the protected set: {got!r}"
Issue-Key: route53.rrset-protection-page-token-from-another-zone-rejected|run#15|AssertionError|assert (code, message) == ("InvalidPaginationToken", "The nextToken provided is invalid."), (
Issue-Key: route-53|ListResourceRecordSetProtections|InvalidPaginationToken
Issue-Key: route53.rrset-protection-request-over-one-hundred-entries-rejected|run#14|AssertionError|assert (code, message) == ("InvalidInput", want), f"empty create: {code!r} {message!r}"
Issue-Key: route53.rrset-protections-list-returns-at-most-300-per-page|run#11|AssertionError|assert len(first) == _PAGE_CAP, f"MaxResults={asked!r} returned {len(first)} protections"
Issue-Key: route53.hosted-zone-delete-rejected-while-a-reserved-name-protection-remains|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: route53.health-check-source-reused-caller-reference-with-other-settings-rejected|run#9|AssertionError|assert (code, masked) == (
Issue-Key: route53.delete-health-check-source-while-creating-rejected|run#8|AssertionError|assert seen in _PENDING, f"the refusal names status {seen!r}, not a create in progress"
Issue-Key: route53.update-health-check-with-its-current-alarm-picks-up-changed-alarm-settings|run#23|AssertionError|assert _settings(kept) == {**original, **base}, (
Issue-Key: route53.reusable-delegation-set-from-a-private-zone-rejected|run#11|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8e81846a28a05691222aa1525cff8231fe278632

# route53: 10 net-new causes — record-set-protection refusal envelopes, messages, pagination and page cap all diverge, DeleteHostedZone ignores protections, and health-check source / alarm-copy semantics are wrong

> _Note: this issue was identified against the code base at commit `8e81846a28a05691222aa1525cff8231fe278632`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResourceRecordSetProtections

## Description
Ten net-new root causes in service route53 on the record-set-protection, health-check-source, health-check-alarm and reusable-delegation-set surfaces. Each cause is numbered with its own failing check ids; all ten must be closed before submitting.

Cause 1 of 10: the InvalidResourceRecordSetProtectionBatch refusal carries emulator-authored text and serializes its per-entry errors inside the Error element behind a 'member' wrapper.
AWS: Smithy: CreateResourceRecordSetProtections POST /2013-04-01/hostedzone/{HostedZoneId}/rrsetprotection, errors {InvalidInput 400, InvalidResourceRecordSetProtectionBatch 400, LimitsExceeded 400, NoSuchHostedZone 404, PriorRequestNotComplete 400, ProtectionAlreadyExists 409}. A batch with one failing entry is refused whole with Code InvalidResourceRecordSetProtectionBatch and the fixed message "<n> of the requested RRSet protection changes failed" (the count is the only variable part), and the response carries a top-level Errors LIST, one entry per failed protection, each with RecordName, RecordType, Code (ProtectionAlreadyExists / ProtectionNotFound) and the fixed per-entry message "A protection already exists for this record" or "No protection exists for this record"; none of the batch's entries apply.
Emulator: the code is right but the message is "1 of the 2 entries in the request couldn't be processed, so no protections were created."; the per-entry Code is right but its message is "A protection already exists for name one.<apex>. and type MX" (request values interpolated where AWS uses fixed text); and the entries are serialized as Error.Errors.member (a single mapping) rather than as a top-level Errors list, so an SDK reading response['Errors'] as a list of entries cannot read them at all.
Why: a client cannot tell which entries failed — the documented list is not where the SDK looks — and cannot match either message, so batch error handling (retry the failures, report the rest) is impossible.
Fix: the CreateResourceRecordSetProtections / DeleteResourceRecordSetProtections batch-refusal serializer and the message templates it renders.
Traces: route53.rrset-protection-batch-with-one-failing-entry-rejected-and-applies-none.

Cause 2 of 10: the InvalidChangeBatch refusal for a protected record set uses its own wording and drops the protection comment.
AWS: with a protection on a name and type, every ChangeResourceRecordSets change to that set is refused 400 InvalidChangeBatch with "[RRSet with DNS name <name>, type <type> is protected and cannot be changed. Protection comment: \"<comment>\". Call DeleteResourceRecordSetProtections for this record set before changing it.]", and with no comment the same sentence without the Protection comment clause. The fixed text is everything but <name>, <type> and <comment>, which come from the request and the stored protection.
Emulator: "[RRSet with DNS name <name> and type <type> is protected (held for the release window)]" — different fixed text, 'and type' instead of ', type', no protection comment and no remediation clause.
Why: the comment is how an operator learns WHY the set is pinned and the remediation clause names the call that lifts it; neither reaches the caller, and message-matching clients see an unknown refusal.
Fix: the ChangeResourceRecordSets protection gate's refusal construction.
Traces: route53.rrset-protection-rejects-changes-to-the-protected-name-and-type-until-it-is-deleted.

Cause 3 of 10: ListResourceRecordSetProtections pagination tokens are mishandled — a foreign token's refusal leaks the token's contents and a token combined with StartRecordName is rejected outright.
AWS: Smithy: ListResourceRecordSetProtections GET /2013-04-01/hostedzone/{HostedZoneId}/rrsetprotection with NextToken (PaginationToken, length 0..1024) and StartRecordName/StartRecordType query members, errors {InvalidInput 400, InvalidPaginationToken 400, NoSuchHostedZone 404}. A token replayed against another hosted zone is refused 400 InvalidPaginationToken with the fixed message "The nextToken provided is invalid."; and when NextToken and StartRecordName are both given the listing resumes from the token and ignores the start name.
Emulator: the cross-zone replay answers InvalidPaginationToken "Invalid pagination token: south.ptok-<id>.example.test.:TXT" — emulator-authored text that also echoes the record name and type encoded in the token; and NextToken given together with StartRecordName is refused InvalidPaginationToken "Invalid pagination token: cedar.<apex>.:A" where AWS returns the next page.
Why: paging code that passes both members (the normal shape of "resume from here") breaks with a 400 instead of listing, and the refusal message leaks internal token structure while not matching the sentence clients match on.
Fix: the ListResourceRecordSetProtections paging stage — token binding to its zone, precedence of NextToken over StartRecordName, and the InvalidPaginationToken message.
Traces: route53.rrset-protection-page-token-from-another-zone-rejected, route53.rrset-protection-page-token-overrides-a-start-record-name.

Cause 4 of 10: the empty-Protections refusal is an SDK-member validation message instead of AWS's refusal for the missing XML element.
AWS: Smithy: CreateResourceRecordSetProtections input Protections -> ResourceRecordSetProtectionConfigBatch @required @length min 1. A request whose protections element is empty is refused 400 InvalidInput with AWS's refusal for the incomplete XML document, which names the wire element (ResourceRecordSetProtectionConfig) that the body must contain; and a 101-entry request is refused InvalidInput "A request may contain at most 100 protections; 101 were provided."
Emulator: the empty batch answers InvalidInput "1 validation error detected: Value '0 items' at 'protections' failed to satisfy constraint: Member must have length greater than or equal to 1" — a generic SDK-member validation sentence naming the lowercase member rather than the XML element AWS names.
Why: a client that keys on the refusal text to distinguish "you sent no entries" from the other InvalidInput cases cannot, and the member token it is given does not exist on the wire.
Fix: the CreateResourceRecordSetProtections/DeleteResourceRecordSetProtections input validation — the empty-list refusal must be rendered from the request document, as the other over-limit refusal already is.
Traces: route53.rrset-protection-request-over-one-hundred-entries-rejected.

Cause 5 of 10: ListResourceRecordSetProtections pages at 100 entries instead of the documented 300.
AWS: ListResourceRecordSetProtections returns at most 300 protections per page — the documented MaxResults maximum — whether MaxResults is absent, 300 or 301, with the remainder on the next page; a MaxResults below 300 is honoured.
Emulator: with MaxResults absent the first page holds 100 protections ("MaxResults=None returned 100 protections").
Why: a client sizing its paging loop or its own buffers from the documented page cap makes three times as many round trips, and a client that asks for 300 silently gets a third of them.
Fix: the ListResourceRecordSetProtections handler's page-size defaulting and clamping.
Traces: route53.rrset-protections-list-returns-at-most-300-per-page.

Cause 6 of 10: DeleteHostedZone succeeds while a record-set protection on the zone remains.
AWS: Smithy: DeleteHostedZone DELETE /2013-04-01/hostedzone/{Id}, errors {HostedZoneNotEmpty 400, InvalidDomainName, InvalidInput, NoSuchHostedZone 404, PriorRequestNotComplete}. A zone that still holds a protection — even one on a reserved name with no record set — cannot be deleted: the call is refused and both the zone and the protection survive; once the protection is deleted the identical delete succeeds.
Emulator: the delete returns 200 with a PENDING ChangeInfo and the zone goes away with its protection.
Why: the protection is the safety interlock against losing a pinned name; a client (or a stack teardown) removes a zone AWS would have held back, and the refusal path it relies on never fires.
Fix: the DeleteHostedZone handler's emptiness gate — it must count record-set protections as well as record sets.
Traces: route53.hosted-zone-delete-rejected-while-a-reserved-name-protection-remains.

Cause 7 of 10: CreateHealthCheckSource's caller-reference semantics are inverted — an identical repeat is refused, and the conflict message is emulator-authored.
AWS: Smithy: CreateHealthCheckSource POST /2013-04-01/healthchecksource code 201, CallerReference @idempotencyToken length 1..64, errors {HealthCheckSourceAlreadyExists 409, InvalidInput, InvalidVPCId, TooManyHealthCheckSources}. Repeating the call with the SAME CallerReference and the same settings returns the same source (201/the existing id); the same CallerReference with DIFFERENT security groups is refused 409 HealthCheckSourceAlreadyExists with "A health check source with the same caller reference <reference> has already been created" — fixed text with the caller reference interpolated — and creates nothing.
Emulator: the repeat is refused with HealthCheckSourceAlreadyExists carrying "A health check source has already been created with the specified caller reference. To find the existing health check source, call ListHealthCheckSources." — the caller reference is not named, the sentence is different, and the idempotent repeat does not return the existing source.
Why: idempotency tokens exist so a retried create is safe; a client retrying after a timeout gets a 409 instead of its source, and cannot match the conflict message either.
Fix: the CreateHealthCheckSource handler's caller-reference lookup (same reference + same config = the existing source) and its HealthCheckSourceAlreadyExists message template.
Traces: route53.health-check-source-reused-caller-reference-with-other-settings-rejected.

Cause 8 of 10: DeleteHealthCheckSource's PriorRequestNotComplete refusal does not name the source's status.
AWS: Smithy: DeleteHealthCheckSource DELETE /2013-04-01/healthchecksource/{HealthCheckSourceId}, errors {InvalidInput, NoSuchHealthCheckSource 404, PriorRequestNotComplete 400}. Deleting a source that is still being created is refused 400 PriorRequestNotComplete with "DeleteHealthCheckSource is not allowed for health check source <id> in status <CREATE_PENDING|CREATE_IN_PROGRESS>." — fixed text with the source id and its current status interpolated — the create still completes, and the identical delete then removes it.
Emulator: the refusal's message ends in the word "again" and names no status, so the status the caller must wait out cannot be read from it.
Why: the status is the whole point of the refusal — it tells a client what it is waiting for; a message that omits it forces a separate GetHealthCheckSource poll and breaks message-matching callers.
Fix: the DeleteHealthCheckSource handler's PriorRequestNotComplete refusal construction.
Traces: route53.delete-health-check-source-while-creating-rejected.

Cause 9 of 10: a CloudWatch-metric health check's copied alarm settings track the live alarm instead of staying frozen until UpdateHealthCheck names the alarm again.
AWS: per the health-checks-updating-cloudwatch-alarm-settings documentation, a CLOUDWATCH_METRIC health check copies the alarm's ComparisonOperator, Threshold, EvaluationPeriods, Period, Statistic, MetricName and Namespace at the time it is configured and KEEPS that copy when the alarm changes; only an UpdateHealthCheck naming the same alarm again picks up the alarm's current settings (and bumps HealthCheckVersion).
Emulator: changing the alarm alone changes the health check's CloudWatchAlarmConfiguration — GetHealthCheck reports the alarm's new Threshold/EvaluationPeriods/ComparisonOperator/Period/Statistic immediately.
Why: the copy is what makes health-check behaviour stable while an alarm is being retuned; a client reading the health check cannot tell what the check is actually evaluating, and the re-copy semantics of UpdateHealthCheck become unobservable.
Fix: the health-check state — the alarm configuration must be stored as a snapshot on the health check and refreshed only in the UpdateHealthCheck path, not read through to the alarm.
Traces: route53.update-health-check-with-its-current-alarm-picks-up-changed-alarm-settings.

Cause 10 of 10: CreateReusableDelegationSet's private-zone refusal carries an emulator-authored message.
AWS: Smithy: CreateReusableDelegationSet POST /2013-04-01/delegationset code 201, input {CallerReference @required, HostedZoneId}, errors include InvalidArgument 400. Naming a PRIVATE hosted zone is refused 400 InvalidArgument with the fixed sentence "At least one of the fields specified is not valid." and no delegation set is created, while the same request naming a public zone succeeds with that zone's name servers.
Emulator: the code is right but the message is "Invalid parameter: HostedZoneId <zone id> is a private hosted zone, whose delegation set cannot be made reusable" — emulator-authored text with the zone id interpolated where AWS interpolates nothing.
Why: the message is part of the refusal contract; a client matching AWS's sentence sees an unknown error, and the zone id leaks into a message AWS keeps constant.
Fix: the CreateReusableDelegationSet handler's InvalidArgument refusal construction.
Traces: route53.reusable-delegation-set-from-a-private-zone-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (242/352 passed, bootstrap_signal=false). Service route53: 53 failing checks, 4 OWNED, 49 net-new; these 11 checks cluster into the ten causes.

Cause 1 — assertion on the parsed refusal: {'Message': "1 of the 2 entries in the request couldn't be processed, so no protections were created.", 'Code': 'InvalidResourceRecordSetProtectionBatch', 'Type': 'Sender', 'Errors': {'member': {'RecordName': 'one.<apex>.', 'RecordType': 'MX', 'Code': 'ProtectionAlreadyExists', 'Message': 'A protection already exists for name one.<apex>. and type MX'}}}; expected Code InvalidResourceRecordSetProtectionBatch with message '1 of the requested RRSet protection changes failed' and a top-level Errors list whose entry message is 'A protection already exists for this record' (and 'No protection exists for this record' on the delete side).
Cause 2 — got ('InvalidChangeBatch', '[RRSet with DNS name guarded.<apex>. and type TXT is protected (held for the release window)]'); expected '[RRSet with DNS name guarded.<apex>., type TXT is protected and cannot be changed. Protection comment: "<comment>". Call DeleteResourceRecordSetProtections for this record set before changing it.]'.
Cause 3 — cross-zone token: got ('InvalidPaginationToken', 'Invalid pagination token: south.ptok-abf493d4a02b0.example.test.:TXT'), expected ('InvalidPaginationToken', 'The nextToken provided is invalid.'). NextToken+StartRecordName: botocore.errorfactory.InvalidPaginationToken: An error occurred (InvalidPaginationToken) when calling the ListResourceRecordSetProtections operation: Invalid pagination token: cedar.pstart1c815cc6afcc.example.test.:A — where the next page is due.
Cause 4 — empty create: 'InvalidInput' "1 validation error detected: Value '0 items' at 'protections' failed to satisfy constraint: Member must have length greater than or equal to 1".
Cause 5 — "MaxResults=None returned 100 protections" (expected 300 on a zone holding 301).
Cause 6 — "the call was expected to be refused but succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200 ...}, 'ChangeInfo': {'Id': '/change/C1PCNT78FRD0QKF', 'Status': 'PENDING' ...}}" for DeleteHostedZone with a protection still held.
Cause 7 — "the reuse answered 'HealthCheckSourceAlreadyExists': 'A health check source has already been created with the specified caller reference. To find the existing health check source, call ListHealthCheckSources.'"; expected ('HealthCheckSourceAlreadyExists', 'A health check source with the same caller reference <reference> has already been created').
Cause 8 — "the refusal names status 'again', not a create in progress"; expected PriorRequestNotComplete with "DeleteHealthCheckSource is not allowed for health check source <id> in status CREATE_PENDING." (or CREATE_IN_PROGRESS).
Cause 9 — "changing the alarm alone must not change the health check's copy; got {'ComparisonOperator': 'GreaterThanOrEqualToThreshold', 'Threshold': 25.0, 'EvaluationPeriods': 2, 'Period': 300, 'Statistic': 'Maximum', ...}".
Cause 10 — "private zone answered 'InvalidArgument': 'Invalid parameter: HostedZoneId ZHR5IFLQ4ZTUA6W is a private hosted zone, whose delegation set cannot be made reusable'"; expected ('InvalidArgument', 'At least one of the fields specified is not valid.').

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateResourceRecordSetProtections POST /2013-04-01/hostedzone/{HostedZoneId}/rrsetprotection, Protections @required @length min 1, errors {InvalidInput 400, InvalidResourceRecordSetProtectionBatch 400, LimitsExceeded, NoSuchHostedZone 404, PriorRequestNotComplete, ProtectionAlreadyExists 409}; ListResourceRecordSetProtections GET .../rrsetprotection with MaxResults/NextToken (PaginationToken 0..1024) and errors {InvalidInput, InvalidPaginationToken, NoSuchHostedZone}, paginated {inputToken NextToken, outputToken NextToken, items ResourceRecordSetProtections, pageSize MaxResults}; DeleteHostedZone errors include HostedZoneNotEmpty 400; CreateHealthCheckSource CallerReference @idempotencyToken, errors include HealthCheckSourceAlreadyExists 409; DeleteHealthCheckSource errors {InvalidInput, NoSuchHealthCheckSource 404, PriorRequestNotComplete 400}; CreateReusableDelegationSet errors include InvalidArgument 400.

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and look under '### route53'.
3. Cause 1: create a protection for (name, MX), then CreateResourceRecordSetProtections with two entries, one of them that same key; inspect the parsed error — Code, Message and the top-level Errors list.
4. Cause 2: protect (name, TXT) with a Comment, then UPSERT that set and compare the InvalidChangeBatch message.
5. Cause 3: page zone A's protections with MaxResults=1, replay its NextToken against zone B (expect 'The nextToken provided is invalid.'), then call zone A again with both NextToken and StartRecordName (expect the next page).
6. Cause 4: with parameter validation off, send CreateResourceRecordSetProtections with an empty protections element; compare the InvalidInput message with AWS's incomplete-document refusal naming ResourceRecordSetProtectionConfig.
7. Cause 5: create 301 protections and call ListResourceRecordSetProtections with MaxResults absent, 300 and 301 — each page must hold 300.
8. Cause 6: create a zone, protect a reserved name with no records, call DeleteHostedZone — must be refused and leave zone and protection in place.
9. Cause 7: CreateHealthCheckSource twice with the same CallerReference and identical config (must return the same source), then once more with different security groups (must be 409 with the reference named).
10. Cause 8: CreateHealthCheckSource then DeleteHealthCheckSource immediately; read the PriorRequestNotComplete message for the source id and its CREATE_* status.
11. Cause 9: create a CLOUDWATCH_METRIC health check, change the alarm's threshold/periods/operator in CloudWatch, and GetHealthCheck — CloudWatchAlarmConfiguration must still show the copied values until UpdateHealthCheck names the alarm again.
12. Cause 10: CreateReusableDelegationSet(HostedZoneId=<a private zone>) and compare code and message with ('InvalidArgument', 'At least one of the fields specified is not valid.').
