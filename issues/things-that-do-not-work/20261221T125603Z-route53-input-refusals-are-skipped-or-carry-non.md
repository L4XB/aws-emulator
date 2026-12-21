Issue-Source: trace-sweep-divergence
Issue-Trace: record-change-list-record-name-length-bound
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: record-change-list-record-name-length-bound route53-record-change-list-unissued-page-token-refused route53-create-health-check-fields-foreign-to-type-rejected route53-record-geoproximity-location-refusals route53-record-routing-policy-change-batch-refusals route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ListResourceRecordSetChanges|4xx->2xx|$.ErrorResponse
Issue-Key: route53|ListResourceRecordSetChanges|4xx->2xx|status
Issue-Key: route53|ListResourceRecordSetChanges|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|CreateHealthCheck|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|ChangeResourceRecordSets|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|DeleteResourceRecordSetProtections|4xx->4xx|$.ErrorResponse.Error.Errors.ProtectionError
Issue-Related: 20261217T123620Z-route53-health-check-type-validation-and-caller-reference.md
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 6b46a19348791d08f3d00c168a088543df851d3b

# route53 input refusals are skipped or carry non-AWS messages on change-list, health-check and protection paths

> _Note: this issue was identified against the code base at commit `6b46a19348791d08f3d00c168a088543df851d3b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResourceRecordSetChanges

## Description
Five net-new causes in service route53, all on the refusal path: a request AWS refuses is either served as a success, refused with the wrong code, or refused with emulator-authored wording. Each cause is numbered below with its own fixture and step; ALL FIVE must be closed before submitting. The open issues 20261217T123620Z-route53-health-check-type-validation-and-caller-reference.md (health-check create/update/list) and 20261217T123620Z-route53-record-set-protection-batch-refusals-omit-the.md (CreateResourceRecordSetProtections) describe neighbouring faults, but neither carries a replay key for any of the steps below, so none of these are covered by them.

Cause 1 of 5: ListResourceRecordSetChanges accepts a RecordName that is not a valid DNS name.
AWS: Smithy: ListResourceRecordSetChanges GET /2013-04-01/hostedzone/{HostedZoneId}/rrsetchanges, RecordName -> DNSName @length max 1024 (httpQuery 'recordname'), errors {FeatureNotEnabled 403, InvalidInput 400, InvalidPaginationToken 400, NoSuchHostedZone 404}. Length is not the only rule: a name whose individual labels exceed the DNS limit is still refused 400 InvalidInput (Type 'Sender') with Message 'RecordName <value> is not a valid DNS name.' — the fixed text is 'RecordName ' ... ' is not a valid DNS name.' and the only variable part is the RecordName taken verbatim from the request.
Emulator: answers 200 with a normal ListResourceRecordSetChangesResponse page; no ErrorResponse at all.
Why: a client that relies on the refusal to validate names it is about to query silently gets an empty/unrelated page instead of the InvalidInput it must surface, so a malformed name reaches production code as 'no changes found'.
Fix: the ListResourceRecordSetChanges handler's input validation — the DNS-name well-formedness check on RecordName is missing (only the @length bound is applied).
Traces: record-change-list-record-name-length-bound#task#3 (cluster also covers route53-record-change-list-unissued-page-token-refused#task#4).

Cause 2 of 5: the ListResourceRecordSetChanges invalid-pagination refusal echoes the token instead of AWS's fixed sentence.
AWS: Smithy: InvalidPaginationToken (httpError 400), doc 'The value that you specified to get the second or subsequent page of results is invalid.' A NextToken the service did not issue is refused 400 with Message 'The nextToken provided is invalid.' — fixed text with NO variable part; the offending token is never echoed.
Emulator: same status and error code, but Message 'Invalid pagination token: <token>' (the recorded run shows the base64 token echoed back).
Why: the message is a requirement of the error class; a client matching AWS's sentence (or logging it) sees wording AWS never emits, and the echoed token leaks the caller's opaque cursor into the message body.
Fix: the ListResourceRecordSetChanges pagination-token validator's error construction (message template).
Traces: route53-record-change-list-unissued-page-token-refused#task#3.

Cause 3 of 5: CreateHealthCheck checks caller-reference uniqueness before validating fields foreign to the health-check Type, so a 400 InvalidInput becomes a 409 HealthCheckAlreadyExists.
AWS: Smithy: CreateHealthCheck POST /2013-04-01/healthcheck (201), CallerReference @required @length 1..64, HealthCheckConfig @required, errors {HealthCheckAlreadyExists 409, InvalidInput 400, TooManyHealthChecks 400}. HealthCheckConfig members are type-scoped (ResourcePath applies to HTTP/HTTPS/*_STR_MATCH, Port must not be set for CLOUDWATCH_METRIC/CALCULATED, etc.), and a config carrying a member foreign to its Type is refused 400 InvalidInput with a per-rule sentence, e.g. 'TCP health checks must not have a resource path specified.' — fixed text naming the Type and the offending member, no values from the request. That semantic validation happens BEFORE the CallerReference conflict check, so a malformed config is never reported as a duplicate.
Emulator: answers 409 with Error.Code 'HealthCheckAlreadyExists' and Message 'A different health check has already been created with the specified caller reference. If that health check has been deleted, Route 53 will still maintain the caller reference for a number of days.' — the type/member rule is never applied, and the request is instead collapsed onto the earlier probe that shares the caller reference.
Why: a client gets a retry-is-pointless 409 (status and code both wrong) for what is actually a fixable 400 in its own request, and never learns which member is foreign to the Type; conflict-handling code will go look for a health check that does not exist.
Fix: the CreateHealthCheck handler — add the HealthCheckConfig member/Type validation and run it ahead of the caller-reference uniqueness check.
Traces: route53-create-health-check-fields-foreign-to-type-rejected#task#5 (cluster of 6: that fixture's task#5 through task#10).

Cause 4 of 5: the geoproximity unknown-region change refusal is reworded.
AWS: Smithy: ChangeResourceRecordSets POST /2013-04-01/hostedzone/{HostedZoneId}/rrset, errors {InvalidChangeBatch 400, InvalidInput 400, NoSuchHealthCheck 404, NoSuchHostedZone 404, PriorRequestNotComplete 400}; GeoProximityLocation$AWSRegion @length 1..64. A change whose GeoProximityLocation names a Region Route 53 does not know is refused 400 with Message '[Cannot find GeoProximityLocation with AWSRegion = <region>. No changes made.]' — the bracketed list form, the words 'Cannot find GeoProximityLocation with AWSRegion = ' and the trailing ' No changes made.' are fixed text; only the Region is taken from the request.
Emulator: same status and code, Message "[Cannot find region '<region>'. No changes made.]" — it drops the GeoProximityLocation/AWSRegion naming and quotes the region instead.
Why: the message is the only place AWS says WHICH element of the change batch was rejected; a client matching on it (or showing it to an operator) cannot tell a geoproximity failure from any other unknown-region failure.
Fix: the ChangeResourceRecordSets change-batch validator's InvalidChangeBatch message template for GeoProximityLocation.
Traces: route53-record-geoproximity-location-refusals#task#5 (cluster of 5, also route53-record-routing-policy-change-batch-refusals#task#2, #4, #6, #8).

Cause 5 of 5: DeleteResourceRecordSetProtections omits the per-entry Errors list on its batch refusal.
AWS: Smithy: DeleteResourceRecordSetProtections POST /2013-04-01/hostedzone/{HostedZoneId}/rrsetprotection/delete, errors {InvalidInput 400, InvalidResourceRecordSetProtectionBatch 400, NoSuchHostedZone 404, PriorRequestNotComplete 400}; InvalidResourceRecordSetProtectionBatch carries Message plus Errors (@required, 'The entries that failed, with the reason that each one failed'). Deleting a protection that does not exist refuses the whole batch 400 and the body carries one ProtectionError per failed entry: {RecordName, RecordType (from the request entry), Code 'ProtectionNotFound', Message 'No protection exists for this record' (fixed text)}.
Emulator: 400 with the right code, but $.ErrorResponse.Error.Errors.ProtectionError is absent entirely.
Why: Errors is the only way a client learns which entries of its batch failed and with which code, so retry-the-failures logic cannot be written and the caller must re-list the zone's protections to find out.
Fix: the DeleteResourceRecordSetProtections batch-refusal serializer (the Errors/ProtectionError element), the delete-side counterpart of the create-side gap filed as 20261217T123620Z-route53-record-set-protection-batch-refusals-omit-the.md.
Traces: route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion#task#9.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 894 steps, 818 passed, 67 mismatched, bootstrap_signal=false, emulator_up=true, 29 divergence clusters. The five clusters below are the ones the report marks neither stub-blocked nor owned by an open issue.

Cause 1 — record-change-list-record-name-length-bound#task#3, ListResourceRecordSetChanges, expected 400 got 200: $.ErrorResponse missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': 'RecordName <name with a 64-octet label> is not a valid DNS name.'}, 'RequestId': <shaped>}, got None). affected_count 2 (also route53-record-change-list-unissued-page-token-refused#task#4).

Cause 2 — route53-record-change-list-unissued-page-token-refused#task#3, ListResourceRecordSetChanges, 400/400: $.ErrorResponse.Error.Message expected 'The nextToken provided is invalid.', got 'Invalid pagination token: bm90LWEtdG9rZW4tZnJvbS1yb3V0ZTUz'.

Cause 3 — route53-create-health-check-fields-foreign-to-type-rejected#task#5, CreateHealthCheck, expected 400 got 409: Error.Code expected 'InvalidInput', got 'HealthCheckAlreadyExists'; Error.Message expected 'TCP health checks must not have a resource path specified.', got 'A different health check has already been created with the specified caller reference. If that health check has been deleted, Route 53 will still maintain the caller reference for a number of days.' affected_count 6 (task#5..task#10 of that fixture).

Cause 4 — route53-record-geoproximity-location-refusals#task#5, ChangeResourceRecordSets, 400/400: Error.Message expected '[Cannot find GeoProximityLocation with AWSRegion = xx-fake-1. No changes made.]', got "[Cannot find region 'xx-fake-1'. No changes made.]". affected_count 5.

Cause 5 — route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion#task#9, DeleteResourceRecordSetProtections, 400/400: $.ErrorResponse.Error.Errors.ProtectionError missing (expected {'RecordName': '<record>.<apex>.', 'RecordType': 'A', 'Code': 'ProtectionNotFound', 'Message': 'No protection exists for this record'}, got None).

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): ListResourceRecordSetChanges errors {FeatureNotEnabled 403, InvalidInput 400, InvalidPaginationToken 400, NoSuchHostedZone 404}, RecordName -> DNSName @length 0..1024; InvalidPaginationToken httpError 400; CreateHealthCheck errors {HealthCheckAlreadyExists 409, InvalidInput 400, TooManyHealthChecks 400} with type-scoped HealthCheckConfig members (ResourcePath, Port, HealthThreshold, AlarmIdentifier, ...); ChangeResourceRecordSets errors {InvalidChangeBatch 400, InvalidInput 400, NoSuchHealthCheck 404, NoSuchHostedZone 404, PriorRequestNotComplete 400}; DeleteResourceRecordSetProtections error InvalidResourceRecordSetProtectionBatch with @required Errors list of ProtectionError.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture record-change-list-record-name-length-bound, step task#3 — GET /2013-04-01/hostedzone/{id}/rrsetchanges?recordname=<name containing a label longer than 63 octets>; expect 400 InvalidInput 'RecordName <value> is not a valid DNS name.', observe 200 with a page.
4. Cause 2: fixture route53-record-change-list-unissued-page-token-refused, step task#3 — the same list call with a nexttoken the emulator never issued; expect 400 with Message 'The nextToken provided is invalid.', observe the token echoed back.
5. Cause 3: fixture route53-create-health-check-fields-foreign-to-type-rejected, steps task#5..task#10 — CreateHealthCheck with a config member foreign to its Type (e.g. Type TCP plus ResourcePath); expect 400 InvalidInput naming the rule, observe 409 HealthCheckAlreadyExists.
6. Cause 4: fixture route53-record-geoproximity-location-refusals, step task#5 — ChangeResourceRecordSets with GeoProximityLocation.AWSRegion set to a Region that does not exist; expect '[Cannot find GeoProximityLocation with AWSRegion = <region>. No changes made.]'.
7. Cause 5: fixture route53-record-set-protection-lifecycle-guards-changes-and-zone-deletion, step task#9 — DeleteResourceRecordSetProtections for a (name, type) that has no protection; expect 400 InvalidResourceRecordSetProtectionBatch whose body carries an Errors/ProtectionError entry coded ProtectionNotFound with Message 'No protection exists for this record'.
