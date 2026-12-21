Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.route53-tlsa-record-with-non-hex-association-data-rejected-and-a-hex-one-is-served-byte-for-byte route53.route53-thirty-first-geoproximity-record-at-one-name-and-type-rejected route53.route53-ip-based-sibling-naming-a-second-cidr-collection-rejected route53.route53-client-subnet-outside-every-cidr-location-rejected-with-nodata-until-a-default-record-exists route53.route53-ip-based-client-subnet-shorter-than-the-location-block-is-answered-with-the-default route53.route53-ip-based-query-from-a-subnet-in-no-location-without-a-default-rejected-with-nodata route53.route53-ip-based-records-answer-the-location-whose-cidr-block-holds-the-client-subnet route53.list-hosted-zones-entry-matches-get-hosted-zone-for-public-and-private-zones
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.route53-tlsa-record-with-non-hex-association-data-rejected-and-a-hex-one-is-served-byte-for-byte|_refusal#14|AssertionError|raise AssertionError(f"the malformed change was accepted: {answer!r}")
Issue-Key: route53.route53-thirty-first-geoproximity-record-at-one-name-and-type-rejected|_refusal#9|AssertionError|raise AssertionError(f"the change batch was accepted where a refusal was due: {accepted!r}")
Issue-Key: route53.route53-ip-based-sibling-naming-a-second-cidr-collection-rejected|_refusal#13|AssertionError|raise AssertionError(f"the change batch was accepted where a refusal was due: {accepted!r}")
Issue-Key: route53.route53-client-subnet-outside-every-cidr-location-rejected-with-nodata-until-a-default-record-exists|ask#15|Timeout|return _decode(reply)
Issue-Key: route53.route53-ip-based-client-subnet-shorter-than-the-location-block-is-answered-with-the-default|_ask#9|Timeout|return _decode(reply)
Issue-Key: route53.route53-ip-based-query-from-a-subnet-in-no-location-without-a-default-rejected-with-nodata|_wait_for#9|Timeout|seen = read()
Issue-Key: route53.route53-ip-based-records-answer-the-location-whose-cidr-block-holds-the-client-subnet|_wait_for#9|Timeout|seen = read()
Issue-Key: route53.list-hosted-zones-entry-matches-get-hosted-zone-for-public-and-private-zones|_settle#25|Timeout|time.sleep(2.0)
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8e81846a28a05691222aa1525cff8231fe278632

# route53: 5 net-new causes — TLSA/geoproximity/CIDR-collection record validations are not enforced, and the IP-based routing data plane plus the hosted-zone read-parity check never reach a verdict

> _Note: this issue was identified against the code base at commit `8e81846a28a05691222aa1525cff8231fe278632`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
Five net-new root causes in service route53 on record-data validation and the IP-based-routing data plane. Each cause is numbered with its own failing check ids; all five must be closed before submitting.

Cause 1 of 5: a TLSA record whose certificate association data is not hexadecimal is accepted and published.
AWS: per the ResourceRecordTypes documentation the TLSA RDATA's fourth field is hex; a change batch carrying non-hex association data is refused 400 InvalidChangeBatch with "[Invalid Resource Record: 'FATAL problem: TLSAInvalidValue (Invalid value for field \"Certificate Association Data\") encountered with 'Invalid hex string found: <the offending data>'']" (fixed text apart from the offending value), nothing is published, and the name answers an authoritative NXDOMAIN; the same record with hex data is served byte for byte.
Emulator: the malformed change is accepted — 200 with a PENDING ChangeInfo — so a record real Route 53 refuses is stored and served.
Why: a client relying on the service to reject malformed RDATA publishes a TLSA record resolvers will treat as garbage, and the refusal it tests for never happens.
Fix: the ChangeResourceRecordSets record-data validation stage — the TLSA field parser and its InvalidChangeBatch message.
Traces: route53.route53-tlsa-record-with-non-hex-association-data-rejected-and-a-hex-one-is-served-byte-for-byte.

Cause 2 of 5: the 30-record cap on geoproximity record sets sharing a name and type is not enforced.
AWS: documented Route 53 limit (DNSLimitations): at most 30 geoproximity records may share a name and type. 31 in one batch, or a 31st added later, is refused and nothing is written; 30 are accepted, and freeing a slot admits the 31st.
Emulator: the over-limit batch is accepted — 200 with a PENDING ChangeInfo ("the change batch was accepted where a refusal was due").
Why: the cap is what keeps a geoproximity set resolvable; a client can build a set AWS would never hold and gets no signal at the boundary it is meant to design around.
Fix: the ChangeResourceRecordSets validation stage — the per-(name,type) geoproximity set-size accounting.
Traces: route53.route53-thirty-first-geoproximity-record-at-one-name-and-type-rejected.

Cause 3 of 5: IP-based record sets sharing a name and type are allowed to reference different CIDR collections.
AWS: per the routing-policy-ipbased documentation every IP-based record set at one name and type must reference ONE CIDR collection; a sibling naming a second collection is refused and not written, while the same sibling on the first collection is accepted.
Emulator: the sibling naming a second collection is accepted — 200 with a PENDING ChangeInfo.
Why: a name whose siblings point at different collections has no well-defined location mapping; the client builds an answer set Route 53 cannot serve and never learns the constraint.
Fix: the ChangeResourceRecordSets validation stage — the CidrRoutingConfig.CollectionId consistency check across the existing set at that name and type.
Traces: route53.route53-ip-based-sibling-naming-a-second-cidr-collection-rejected.

Cause 4 of 5: the IP-based routing data plane produces no verdict at all — all four EDNS0-client-subnet checks consume their entire budget.
AWS: per routing-policy-ipbased and the CidrRoutingConfig reference, a query carrying an EDNS0 client subnet is answered with the record whose CIDR location contains that subnet; a subnet in no location is answered with the '*' default record, or, with no default, NODATA (NOERROR, no A record, the apex SOA in authority); a client subnet longer than a location's block matches it while a shorter one does not.
Emulator: recorded behavior only — each of the four checks is killed by the 60 s budget ("Check timed out after 60.0s") without the emulator producing the answers the check grades, so no IP-based answer is ever observed.
Why: every IP-based routing policy is unobservable: a client cannot confirm that any location mapping, default fallback or NODATA answer is served, which is the whole behaviour the feature exists for.
Fix: the authoritative DNS answer-synthesis path for CidrRoutingConfig record sets, and whatever in that path (or in the control-plane setup it depends on) does not settle inside the check budget.
Traces: route53.route53-client-subnet-outside-every-cidr-location-rejected-with-nodata-until-a-default-record-exists, route53.route53-ip-based-client-subnet-shorter-than-the-location-block-is-answered-with-the-default, route53.route53-ip-based-query-from-a-subnet-in-no-location-without-a-default-rejected-with-nodata, route53.route53-ip-based-records-answer-the-location-whose-cidr-block-holds-the-client-subnet.

Cause 5 of 5: the ListHostedZones / GetHostedZone read-parity scenario never reaches a verdict.
AWS: Smithy: ListHostedZones returns HostedZone entries and GetHostedZone returns one HostedZone; for a public zone holding one added record and for a private zone, the ListHostedZones entry equals GetHostedZone's HostedZone on every shared field, including ResourceRecordSetCount.
Emulator: recorded behavior only — the check is consumed by the whole 60 s budget ("Check timed out after 60.0s"), so the two projections are never compared.
Why: a client that lists zones and then reads one cannot rely on the two views agreeing, and the divergence (if any) stays hidden behind a call that does not return in time.
Fix: the ListHostedZones / GetHostedZone read path and the hosted-zone projection they share — one of the calls in this sequence (zone creation with a VPC, the record add, or either read) does not complete inside the budget.
Traces: route53.list-hosted-zones-entry-matches-get-hosted-zone-for-public-and-private-zones.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (242/352 passed, 80 mismatched, 30 errored, bootstrap_signal=false). Service route53: 53 failing checks, 4 OWNED, 49 net-new; these 8 checks cluster into the five causes.

Cause 1 — "the malformed change was accepted: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '254'...}}, 'ChangeInfo': {'Id': '/change/CGI2L56QGL5CSAE', 'Status': 'PENDING'...}}"; the check grades ('InvalidChangeBatch', "[Invalid Resource Record: 'FATAL problem: TLSAInvalidValue (Invalid value for field \"Certificate Association Data\") encountered with 'Invalid hex string found: <data>'']").
Cause 2 — "the change batch was accepted where a refusal was due: {... 'ChangeInfo': {'Id': '/change/CJKPFQO1YBU38VG', 'Status': 'PENDING' ...}}".
Cause 3 — "the change batch was accepted where a refusal was due: {... 'ChangeInfo': {'Id': '/change/CYVHJ6U16696VRI', 'Status': 'PENDING' ...}}".
Cause 4 — four checks, each "Error: Check timed out after 60.0s" with no response recorded; they are the only IP-based data-plane checks in the suite, and they are tagged dp:native / dp:endpoint, i.e. they grade the DNS answers themselves.
Cause 5 — "Error: Check timed out after 60.0s" on the public+private hosted-zone read-parity check.

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and look under '### route53'.
3. Cause 1: CREATE a TLSA record whose fourth RDATA field is not hex (e.g. '3 1 1 zz..'), expect 400 InvalidChangeBatch with the TLSAInvalidValue message and no record published; then publish the same record with hex data and confirm the served RDATA byte for byte.
4. Cause 2: create 30 geoproximity record sets at one name and type (accepted), then a 31st, and a 31-entry batch — both must be refused with nothing written.
5. Cause 3: create an IP-based record set referencing CIDR collection A, then a sibling at the same name and type referencing collection B — must be refused and not written; the same sibling on collection A must be accepted.
6. Cause 4: build an IP-based record set over a CIDR collection and query the zone's name servers with EDNS0 client subnets inside a location, outside every location with and without a '*' default, and with prefixes longer/shorter than the location block; each must return the documented answer well inside the check budget.
7. Cause 5: create a public zone with one added record and a private zone, then compare the ListHostedZones entry with GetHostedZone's HostedZone field by field, including ResourceRecordSetCount.
