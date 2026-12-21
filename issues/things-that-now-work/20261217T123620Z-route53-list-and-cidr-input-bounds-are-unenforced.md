Issue-Source: trace-sweep-divergence
Issue-Trace: cidr-collection-change-batch-size-bound
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cidr-collection-change-batch-size-bound list-resource-record-sets-zone-id-and-start-name-length-edges record-protection-list-zone-id-and-start-name-length-bounds route53-cidr-locations-next-token-length-bound route53-hosted-zone-tier-change-refusals-and-dry-run
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ChangeCidrCollection|4xx->2xx|$.ErrorResponse
Issue-Key: route53|ChangeCidrCollection|4xx->2xx|status
Issue-Key: route53|ListCidrLocations|2xx->2xx|$.ListCidrLocationsResponse.CidrLocations
Issue-Key: route53|ListResourceRecordSets|4xx->2xx|$.ErrorResponse
Issue-Key: route53|ListResourceRecordSets|4xx->2xx|status
Issue-Key: route53|ListResourceRecordSetProtections|4xx->2xx|$.ErrorResponse
Issue-Key: route53|ListResourceRecordSetProtections|4xx->2xx|status
Issue-Key: route53|ListCidrLocations|2xx->2xx|$.ListCidrLocationsResponse.NextToken
Issue-Key: route53|UpdateHostedZoneTier|4xx->2xx|$.ErrorResponse
Issue-Key: route53|UpdateHostedZoneTier|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53 list and CIDR input bounds are unenforced, so over-long and over-sized requests are accepted

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeCidrCollection

## Description
Six net-new causes in service route53: requests that exceed a modelled or documented bound are accepted with a 200 instead of refused, one accepted batch then corrupts a listing, and a pagination token is not opaque. Each cause is numbered with its own fixture/step; all six must be closed before submitting.

Cause 1 of 6: a ChangeCidrCollection batch over the list maximum is applied.
AWS: Smithy: ChangeCidrCollection POST /2013-04-01/cidrcollection/{Id}, Changes -> CidrCollectionChanges @required @length min 1 max 1000, errors include InvalidInput 400. A batch of more than 1000 Change elements is refused 400 InvalidInput (the recorded refusal is the XML schema-validation message quoting the request's Change list) and NOTHING in the batch is applied.
Emulator: 200 — the whole over-size batch is applied and the collection's locations are created.
Why: a client that relies on the service to bound batch size writes collection state real Route 53 would never hold, and the refusal path it tests never fires.
Fix: the ChangeCidrCollection handler's input validation — the Changes list bound must be enforced before any state change.
Traces: cidr-collection-change-batch-size-bound#task#3.

Cause 2 of 6: the CIDR-location listing then reports a location that should not exist.
AWS: after the refusal of cause 1 the collection holds no locations, so ListCidrLocations answers 200 with an EMPTY CidrLocations element.
Emulator: 200 with CidrLocations containing the location the over-size batch created.
Why: the caller sees state produced by a request AWS rejected; a reconciliation loop built on this listing diverges permanently.
Fix: closes with cause 1; re-replay this step to confirm.
Traces: cidr-collection-change-batch-size-bound#task#4.

Cause 3 of 6: ListResourceRecordSets accepts a StartRecordName that is not a valid domain name.
AWS: Smithy: ListResourceRecordSets GET /2013-04-01/hostedzone/{HostedZoneId}/rrset, StartRecordName -> DNSName @length 0..1024 (httpQuery 'name'), errors {InvalidInput 400, NoSuchHostedZone 404}. A name that is inside the 1024 facet but exceeds the DNS limit (255 octets total) is refused 400 InvalidInput "FATAL problem: DomainNameTooLong (Domain name is too long) encountered with '<name>'" — fixed text with the submitted name interpolated.
Emulator: 200 with a normal listing and no ErrorResponse.
Why: a client paging from a malformed start name gets a listing instead of a diagnosis, so the bad name silently becomes 'start from the beginning' and the client believes it enumerated from where it asked.
Fix: the ListResourceRecordSets query-parameter validation — DNS-name well-formedness (label and total length) on StartRecordName, not just the @length facet.
Traces: list-resource-record-sets-zone-id-and-start-name-length-edges#task#5.

Cause 4 of 6: ListResourceRecordSetProtections accepts the same malformed StartRecordName.
AWS: Smithy: ListResourceRecordSetProtections GET /2013-04-01/hostedzone/{HostedZoneId}/rrsetprotection, StartRecordName -> DNSName @length 0..1024, errors {InvalidInput 400, InvalidPaginationToken 400, NoSuchHostedZone 404}. The over-long DNS name is refused 400 InvalidInput 'Invalid DNS name: <name>' — fixed text with the submitted name interpolated (note this operation's wording differs from cause 3's).
Emulator: 200 with a listing and no ErrorResponse.
Why: as cause 3, on the protections listing.
Fix: the ListResourceRecordSetProtections query-parameter validation (same predicate as cause 3, different message).
Traces: record-protection-list-zone-id-and-start-name-length-bounds#task#5.

Cause 5 of 6: ListCidrLocations returns a raw location name as its NextToken.
AWS: Smithy: ListCidrLocations NextToken -> PaginationToken @length 0..1024, paginated {inputToken NextToken, outputToken NextToken, items CidrLocations}. The token AWS returns is an opaque continuation value, not a member of the data being paged.
Emulator: NextToken is the next location's LocationName ('site-b' in the recording) — the shape assertion on the token fails.
Why: the token's contents leak the collection's internals, and a client that logs or stores tokens (or that compares a token to a location name) couples to an encoding AWS does not promise; it also makes a token forgeable from data the caller already holds.
Fix: the ListCidrLocations paging stage — emit an opaque token rather than the raw cursor key.
Traces: route53-cidr-locations-next-token-length-bound#task#3.

Cause 6 of 6: UpdateHostedZoneTier to the tier the zone is already on is accepted.
AWS: Smithy: UpdateHostedZoneTier POST /2013-04-01/hostedzone/{HostedZoneId}/tier, errors {InvalidInput 400, NoSuchHostedZone 404, PriorRequestNotComplete 400}. Moving a zone to the tier it already holds is refused 400 InvalidInput 'Hosted zone <zone id> is already on tier <tier>' — fixed text with the zone id and tier name from the request and the zone's state.
Emulator: 200 with no ErrorResponse.
Why: a client that treats the call as a no-op-safe idempotent move cannot distinguish 'moved' from 'already there', and the refusal its error handling tests against never fires.
Fix: the UpdateHostedZoneTier handler's validation — compare the requested tier against the zone's stored tier before applying.
Traces: route53-hosted-zone-tier-change-refusals-and-dry-run#task#4.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (780/894 steps passed, bootstrap_signal=false, 58 divergence clusters).

Cause 1 — cidr-collection-change-batch-size-bound#task#3, ChangeCidrCollection, expected 400 / actual 200: $.ErrorResponse missing — expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': "1 validation error detected: Value '[Change(locationName=edge_a, action=PUT, cIDRList=[10.0.0.0/24]), ...]' ..."}}, got None.
Cause 2 — cidr-collection-change-batch-size-bound#task#4, ListCidrLocations, 200/200: $.ListCidrLocationsResponse.CidrLocations expected '' (empty), got {'member': {'LocationName': 'edge_a'}}.
Cause 3 — list-resource-record-sets-zone-id-and-start-name-length-edges#task#5, ListResourceRecordSets, expected 400 / actual 200: expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': "FATAL problem: DomainNameTooLong (Domain name is too long) encountered with '<16 63-character labels>'"}}, got None.
Cause 4 — record-protection-list-zone-id-and-start-name-length-bounds#task#5, ListResourceRecordSetProtections, expected 400 / actual 200: expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': 'Invalid DNS name: <15 63-character labels + a 64-character label>'}}, got None.
Cause 5 — route53-cidr-locations-next-token-length-bound#task#3, ListCidrLocations, 200/200: $.ListCidrLocationsResponse.NextToken expected an opaque token (<shaped-not-asserted>), got 'site-b'.
Cause 6 — route53-hosted-zone-tier-change-refusals-and-dry-run#task#4, UpdateHostedZoneTier, expected 400 / actual 200: expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': 'Hosted zone ZXUNY9Y3930V4CT is already on tier STANDARD'}}, got None.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): ChangeCidrCollection Changes @length 1..1000 @required; ListCidrLocations NextToken -> PaginationToken @length 0..1024, paginated {inputToken NextToken, outputToken NextToken, items CidrLocations}; ListResourceRecordSets StartRecordName -> DNSName @length 0..1024 @httpQuery name, errors {InvalidInput 400, NoSuchHostedZone 404}; ListResourceRecordSetProtections StartRecordName -> DNSName @length 0..1024, errors {InvalidInput 400, InvalidPaginationToken 400, NoSuchHostedZone 404}; UpdateHostedZoneTier errors {InvalidInput 400, NoSuchHostedZone 404, PriorRequestNotComplete 400}.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1/2: fixture cidr-collection-change-batch-size-bound, steps task#3 and task#4 — ChangeCidrCollection with 1001 Change elements must be refused 400 with nothing applied, and ListCidrLocations must then return an empty CidrLocations element.
4. Cause 3: fixture list-resource-record-sets-zone-id-and-start-name-length-edges, step task#5 — GET /2013-04-01/hostedzone/<id>/rrset?name=<name over 255 octets>; expect 400 InvalidInput 'FATAL problem: DomainNameTooLong (Domain name is too long) encountered with '<name>''.
5. Cause 4: fixture record-protection-list-zone-id-and-start-name-length-bounds, step task#5 — the same malformed name on .../rrsetprotection?name=...; expect 400 InvalidInput 'Invalid DNS name: <name>'.
6. Cause 5: fixture route53-cidr-locations-next-token-length-bound, step task#3 — page ListCidrLocations with maxresults=1 and inspect NextToken; it must not be a location name.
7. Cause 6: fixture route53-hosted-zone-tier-change-refusals-and-dry-run, step task#4 — UpdateHostedZoneTier to the zone's current tier; expect 400 InvalidInput 'Hosted zone <id> is already on tier <tier>'.

## Resolution — what the recorded steps actually answer (added by the fixer)

Replaying this issue's own units step by step (replay_issue_units) shows that the report's
account of cause 1 above CONFLATES TWO steps of
`cidr-collection-change-batch-size-bound`, which carry two different batches and are answered
in two different ways. Both answers are recorded, and the fix implements both:

* `#task#2` carries **1001** change items in ONE `Changes` element. It is answered
  `400 InvalidInput` with the request-schema parse failure
  `Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException;
  lineNumber: 1; columnNumber: <position>; cvc-complex-type.2.4.d: Invalid content was found
  starting with element '<item element>'. No child element is expected at this point.` — the
  modelled `@length max 1000` enforced as the content model of that element, by the parse,
  before any parameter of the request is read.
* `#task#3` carries **101** change items. It is answered `400 InvalidInput` with the
  parameter-validation clause quoting the submitted list and the count the API ACCEPTS:
  `1 validation error detected: Value '[Change(locationName=…, action=PUT, cIDRList=[…]), …]'
  at 'changes' failed to satisfy constraint: Member must have length less than or equal to
  100`. The Evidence section above quotes this message against task#3 while the Description
  attributes a 1001-element batch to it; the 1001-element batch is task#2's, with the parse
  failure above.
* The teardown of `route53-cidr-locations-next-token-length-bound` carries **100** change
  items and is answered `200` — so 100 is served and 101 is refused.

So this API accepts 100 changes per request, inside the model's wider `@length max 1000` for
the field, exactly as the CIDR collection listings accept a 256-character pagination token
inside their modelled `@length 0..1024`. Both numbers are enforced, each where its own
refusal is recorded; every one of this issue's ten keys replays as fixed only with both.
