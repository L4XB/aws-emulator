Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.list-hosted-zones-single-item-pages-of-a-delegation-set-join-to-its-full-list route53.list-health-checks-single-item-pages-return-each-created-check-once route53.list-hosted-zones-unissued-marker-rejected route53.list-cidr-collections-unissued-next-token-rejected route53.route53-record-below-a-delegated-subdomain-rejected-with-a-referral-until-the-delegation-is-removed route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.list-hosted-zones-single-item-pages-of-a-delegation-set-join-to-its-full-list|run#22|AssertionError|assert page["NextMarker"] == paged[index][-1].split("/")[-1], (
Issue-Key: route53.list-health-checks-single-item-pages-return-each-created-check-once|run#17|AssertionError|assert before["NextMarker"] == before["HealthChecks"][-1]["Id"], (
Issue-Key: route53.list-hosted-zones-unissued-marker-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, but the call returned {len(result.get('HostedZones', []))} zone(s)")
Issue-Key: route53.list-cidr-collections-unissued-next-token-rejected|run#6|AssertionError|assert refusal == ("InvalidInput", "", 400), f"an unissued NextToken was refused with {refusal!r}"
Issue-Key: route53.route53-record-below-a-delegated-subdomain-rejected-with-a-referral-until-the-delegation-is-removed|run#24|AssertionError|assert referral["rcode"] == NOERROR and not referral["aa"], (
Issue-Key: route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url|_poll_refused#12|Timeout|time.sleep(2)
Issue-Key: route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served|_child_failures#11|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 19b91fa0864f0e69d26d5ff03b73a3c9c2f3d644

# route53: 6 net-new causes — ListHostedZones/ListHealthChecks markers are the next page's first id and an unissued Marker is accepted, ListCidrCollections' bad-token refusal invents a Message, no referral is served at a delegation cut, and an endpoint health check never reports its checker failures

> _Note: this issue was identified against the code base at commit `19b91fa0864f0e69d26d5ff03b73a3c9c2f3d644`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListHostedZones

## Description
Six net-new root causes, all in service route53, found by replaying the behavioral suite. Cause 1 of 6 and Cause 2 of 6 are the same marker bug in two list handlers, Cause 3 is a marker that is never validated, Cause 4 a refusal body, Cause 5 the authoritative DNS zone-cut handling and Cause 6 the checker observations an endpoint health check must publish. A fixer must close all six before submitting.

Cause 1 of 6: ListHostedZones issues a NextMarker naming the FIRST hosted zone of the next page and resumes INCLUSIVELY at it, where AWS issues the id of the LAST zone on the page just served and resumes after it.
AWS: Smithy: ListHostedZones (GET /2013-04-01/hostedzone) input Marker is @httpQuery("marker") targeting PageMarker (@length 0..64); output carries Marker (required), IsTruncated (required), NextMarker and MaxItems, @paginated(inputToken: Marker, outputToken: NextMarker). The model's prose says NextMarker "identifies the first hosted zone in the next group", but the recorded behavior is the opposite and is what a client sees: read one zone per page and each truncated page's NextMarker is the BARE id (Z...) of the zone that page itself returned, and the page fetched with that Marker holds the NEXT zone, i.e. the resume is exclusive of the marker. Recorded behavior only for the exclusivity; no error is involved.
Emulator: for a page of one it returns NextMarker = the id of the zone it has NOT yet returned (the first of the next page), and the resume filter is `zone.id >= marker` (inclusive). The replay asserts `page 1's NextMarker did not name the last zone on that page`.
Why: a client that keeps a cursor of its own — "the last id I saw" — and resumes from it, or that de-duplicates by comparing NextMarker against the ids on the page it just read, is wrong in both directions against the emulator: the marker it is handed names a row it has never been shown, and a marker it builds from the last row it HAS been shown is re-served, so the row is delivered twice. Snapshot/diff tooling that stores the marker as a resume point across runs drifts.
Fix: the ListHostedZones handler's pagination — emit the last emitted zone's bare id as NextMarker and resume strictly AFTER the marker (exclusive), keeping the echoed Marker verbatim.
Traces: route53.list-hosted-zones-single-item-pages-of-a-delegation-set-join-to-its-full-list. Handler: services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/list_hosted_zones.rs lines 239-256.

Cause 2 of 6: ListHealthChecks has the identical marker defect.
AWS: Smithy: ListHealthChecks (GET /2013-04-01/healthcheck), Marker @httpQuery("marker") -> PageMarker @length 0..64, output Marker/IsTruncated/NextMarker/MaxItems, @paginated(inputToken: Marker, outputToken: NextMarker). Recorded behavior: each truncated page's NextMarker equals the Id of the LAST health check on that same page, the next page echoes that Marker and holds the following check, and the final page carries no NextMarker.
Emulator: NextMarker is the id of the first health check of the NEXT page and the resume filter is `check.id >= marker`. The replay asserts `a NextMarker did not name the last health check of its own page`.
Why: same as cause 1 — a caller cannot reconcile the marker with the page it was handed, and a self-built marker re-serves a row.
Fix: the ListHealthChecks handler's pagination; it should share one marker helper with ListHostedZones so the two cannot diverge again.
Traces: route53.list-health-checks-single-item-pages-return-each-created-check-once. Handler: services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/list_health_checks.rs lines 191-215.

Cause 3 of 6: ListHostedZones accepts a Marker it never issued and answers 200 with an empty page instead of refusing it.
AWS: Smithy: ListHostedZones models InvalidInput (400). Recorded behavior: a Marker value that is not a marker this listing issued is refused with HTTP 400, Error.Code InvalidInput and the fixed Message "The specified marker is not valid." — the whole sentence is fixed text, with no value from the request interpolated into it.
Emulator: the marker is passed through a zone-id normalizer and used as an order lower bound (`zone.id >= start`), so a non-id marker simply sorts past every zone: the call succeeds with HTTP 200, HostedZones empty and IsTruncated false. The replay reports `expected a refusal, but the call returned 0 zone(s)`.
Why: an empty page is the universal "you have reached the end" signal, so a client whose stored marker is stale, truncated or from another listing is told its listing finished successfully and silently drops every remaining zone instead of being told its cursor is invalid and restarting the walk. Reconciliation and inventory jobs under-report with no error.
Fix: the ListHostedZones handler's Marker validation — a marker the listing did not issue (not a well-formed hosted zone id present in the resumable order) must raise InvalidInput (400) with that exact sentence, before any page is assembled. The same gate belongs on the DelegationSetId-scoped listing.
Traces: route53.list-hosted-zones-unissued-marker-rejected. Handler: services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/list_hosted_zones.rs lines 207-239.

Cause 4 of 6: ListCidrCollections' unissued-NextToken refusal carries a Message AWS does not send.
AWS: Smithy: ListCidrCollections (GET /2013-04-01/cidrcollection), NextToken @httpQuery("nexttoken") -> PaginationToken @length 0..1024, only modeled error InvalidInput (400, whose documentation sentence is "The input is not valid."). Recorded behavior: a NextToken the call never issued is refused with HTTP 400 and Error.Code InvalidInput and NO Error.Message element at all — the error body carries the code only.
Emulator: refuses with 400 InvalidInput but serializes Message "The input is not valid." — the InvalidInput SHAPE's documentation sentence promoted into the wire body. Replay: `an unissued NextToken was refused with ('InvalidInput', 'The input is not valid.', 400)`.
Why: a client that logs or surfaces Error.Message shows a sentence AWS never sent, and message-equality assertions against recorded AWS bodies fail; worse, this is the same "use the shape's doc string as the message" habit already filed for other route53 refusals (see open issue 20261209T094905Z-route53-rejected-requests-carry-the-wrong-error-class.md, which covers ListCidrBlocks' NextToken LENGTH bound but not this operation or this case), so the pattern must be removed here too rather than re-worded.
Fix: the ListCidrCollections handler's token validation — raise InvalidInput with no message member for a token it did not mint, instead of defaulting to the error shape's documentation sentence.
Traces: route53.list-cidr-collections-unissued-next-token-rejected. Handler: services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/list_cidr_collections.rs lines 164-173.

Cause 5 of 6: the authoritative DNS plane serves no referral at a delegation cut — a name below a delegated subdomain is answered authoritatively instead of being referred to the child name servers.
AWS: recorded behavior only (the Smithy model does not describe the DNS wire); RFC 1034 section 4.3.2 and the Route 53 developer guide on routing traffic for subdomains state the rule. A zone holding an NS record set at `branch.<apex>` has a zone cut there: a query for a name AT or BELOW that cut is answered NOERROR with the AA bit CLEAR, an EMPTY answer section, and an authority section holding exactly the delegation's NS records owned by `branch.<apex>` (glue, if any, in the additional section) — even when the parent zone still holds records below the cut. Once the NS record set is deleted the same name is answered authoritatively (AA set) from the parent's own record, with only the apex's own NS records in authority.
Emulator: the query for `www.branch.<apex>` A is answered NOERROR with AA SET, an empty answer section and an SOA record owned by the apex in the authority section — i.e. an authoritative negative answer from the parent, as if the NS record set at the cut did not exist. It serves neither the referral nor the record it holds there. A sibling name outside the cut is answered correctly, so the zone itself is being served; only the cut is ignored.
Why: this is how every subdomain delegation is resolved. A recursive resolver that receives an authoritative NODATA stops and reports the name as having no A record, instead of following the NS set to the child's servers, so nothing delegated below a Route 53 zone can ever be resolved through it; and because the AA bit is set, the negative answer is cacheable, poisoning the resolver for the SOA/negative TTL. It also hides the "records below a delegation are not served by the parent" rule that operators rely on when they stage records before cutting over.
Fix: the authoritative-DNS answer synthesis for a query name (crate state module `authoritative_dns`, the zone-walk that picks the answer): before matching record sets, find the longest NS record set strictly between the apex and the query name; if one exists, return a non-authoritative referral (AA clear, empty answer, that NS RRset in authority, glue in additional) and never a record the zone holds at or below it.
Traces: route53.route53-record-below-a-delegated-subdomain-rejected-with-a-referral-until-the-delegation-is-removed.

Cause 6 of 6: GetHealthCheckLastFailureReason never reports the per-checker failure observations of an HTTPS endpoint health check whose endpoint refuses unsigned requests, so both checks that read it exhaust their whole budget.
AWS: Smithy: GetHealthCheckLastFailureReason (GET /2013-04-01/healthcheck/{HealthCheckId}/lastfailurereason) returns a required HealthCheckObservations list of HealthCheckObservation{Region (HealthCheckRegion enum), IPAddress (the CHECKER's address), StatusReport{Status, CheckedTime}}; errors InvalidInput (400) and NoSuchHealthCheck (404). Recorded behavior: for an HTTPS health check (RequestInterval 30, FailureThreshold 1) of an endpoint that answers 403 to the checkers' unsigned probes, the operation returns one observation per reporting checker — at least three distinct checker Regions drawn from the HealthCheckRegion enum, each with its own distinct checker IPAddress (never the endpoint's address) and a CheckedTime inside the health check's lifetime — and every Status is the fixed text "Failure: HTTP Status Code 403, Forbidden. Resolved IP: " followed by the endpoint address the checker resolved. The fixed part is that sentence; the variable parts are the resolved endpoint IP, the Region, the checker IP and the timestamp.
Emulator: that observation set is never served. Both checks poll the operation for their entire remaining budget and are killed at the 60 s cap with no other diagnosis, so the endpoint health check's checkers never publish a 403 failure observation (Hypothesis: the simulated checkers cannot reach, or do not resolve, the AWS_IAM-authenticated Lambda function URL host they are pointed at, so no probe result is ever recorded; the handler itself is implemented and derives observations from the stored health check).
Why: last-failure-reason is the only API that tells an operator WHY a health check is unhealthy and from which checker locations. A client that creates a health check and waits for its failure reason — the documented way to debug DNS failover — waits forever, and anything built on it (failover runbooks, alarm triage, CI that asserts an endpoint is being probed) hangs rather than failing. The companion assertion in the same scenario, that a CALCULATED parent's last failure reason is refused InvalidInput with the fixed sentence "Invalid parameter : To get the status of a calculated health check, use either the Route 53 console or the CloudWatch console. The GetHealthCheckStatus action can't return the health of calculated health checks.", is never reached a second time either.
Fix: the health-check probe simulation feeding this operation (crate state modules `endpoint_probe` / `health_check_status`, read by the GetHealthCheckLastFailureReason handler) — an HTTPS endpoint health check whose FullyQualifiedDomainName is another emulated service's published host must be probed and its 403 outcome recorded as one observation per checker Region, with distinct checker IPs and the Status sentence above.
Traces: route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url, route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served.

## Evidence
Behavioral suite replay: 211/243 passed (86.8%); service route53 182/190 (96%) with 8 failures, 7 of which are the causes bundled here (the 8th, route53.test-dns-answer-ip-parameters-over-45-characters-rejected, is NOT part of this issue — see the run notes).

Cause 1 — [mismatch] route53.list-hosted-zones-single-item-pages-of-a-delegation-set-join-to-its-full-list:
  assert page["NextMarker"] == paged[index][-1].split("/")[-1]
  AssertionError: page 1's NextMarker did not name the last zone on that page
  (the three zones were created in one reusable delegation set and read at MaxItems=1; the page set and order were already verified correct, so only the marker's identity diverges)

Cause 2 — [mismatch] route53.list-health-checks-single-item-pages-return-each-created-check-once:
  assert before["NextMarker"] == before["HealthChecks"][-1]["Id"]
  AssertionError: a NextMarker did not name the last health check of its own page

Cause 3 — [mismatch] route53.list-hosted-zones-unissued-marker-rejected:
  code, message = _refusal(lambda: r53.list_hosted_zones(DelegationSetId=set_id, MaxItems="1", Marker=never_issued))
  AssertionError: expected a refusal, but the call returned 0 zone(s)
  expected: ('InvalidInput', 'The specified marker is not valid.') with HTTP 400; got: HTTP 200, HostedZones=[], IsTruncated=false.

Cause 4 — [mismatch] route53.list-cidr-collections-unissued-next-token-rejected:
  AssertionError: an unissued NextToken was refused with ('InvalidInput', 'The input is not valid.', 400)
  expected ('InvalidInput', '', 400) — code and status correct, Message must be absent.

Cause 5 — [mismatch] route53.route53-record-below-a-delegated-subdomain-rejected-with-a-referral-until-the-delegation-is-removed:
  AssertionError: a name below the delegation must get a NOERROR reply without the AA bit, got {'rcode': 0, 'aa': True, 'answer': [], 'authority': [('sim2real-r53cut-<run id>.example.test', 6, None)]}
  i.e. rcode NOERROR, AA set, no answer, one SOA (type 6) owned by the zone apex; expected AA clear, no answer, and exactly the two NS records owned by branch.<apex> that the zone's delegation holds. The control query for the sibling name www.<apex> outside the cut was answered authoritatively with its A record, so the zone is being served.

Cause 6 — [mismatch] route53.last-failure-reason-reports-each-checker-refused-by-an-iam-function-url and [mismatch] route53.last-failure-reason-rejected-for-calculated-parent-while-its-endpoint-child-is-served:
  Error: Check timed out after 60.0s (both)
  Both create an HTTPS health check (Port 443, ResourcePath /, EnableSNI, RequestInterval 30, FailureThreshold 1) over a Lambda function URL with AuthType AWS_IAM and then poll GetHealthCheckLastFailureReason until every observation starts with "Failure: HTTP Status Code 403, Forbidden. Resolved IP: " and at least three checker Regions have reported; neither poll ever reaches that state and both are killed at the budget.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model): ListHostedZones Marker/NextMarker -> PageMarker @length 0..64, @paginated(inputToken Marker, outputToken NextMarker), errors InvalidInput(400), NoSuchDelegationSet(400), DelegationSetNotReusable(400); ListHealthChecks the same marker members, errors InvalidInput(400), IncompatibleVersion(400); ListCidrCollections NextToken -> PaginationToken @length 0..1024, only error InvalidInput(400) whose shape doc is "The input is not valid."; GetHealthCheckLastFailureReason output HealthCheckObservations required, HealthCheckObservation{Region: HealthCheckRegion, IPAddress: IPAddress @length 0..45, StatusReport}.
Code evidence: list_hosted_zones.rs:207-256 and list_health_checks.rs:188-215 both set next_marker to the first row of the NEXT page and resume with `id >= marker`; list_cidr_collections.rs:164-173 answers InvalidInput with INVALID_TOKEN_MESSAGE.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator (the behavioral suite does this).
2. Replay suite simparity-behavioral-aws-v1; the seven check ids in trace_ids are the failing units.
3. Cause 1: CreateReusableDelegationSet, create three public hosted zones in it, then ListHostedZones(DelegationSetId=<set>, MaxItems="1") — compare NextMarker with the bare id of the zone the page returned, then pass that NextMarker back as Marker and confirm the next page holds the FOLLOWING zone, not the same one.
4. Cause 2: CreateHealthCheck three CALCULATED checks with no children, then ListHealthChecks(MaxItems="1") — compare each truncated page's NextMarker with HealthChecks[-1].Id.
5. Cause 3: ListHostedZones(DelegationSetId=<set>, MaxItems="1", Marker="sim2real-marker-<anything not a zone id>") — expect HTTP 400 InvalidInput "The specified marker is not valid."; observe HTTP 200 with an empty HostedZones list.
6. Cause 4: CreateCidrCollection twice, then ListCidrCollections(MaxResults="1", NextToken="sim2real-token-<anything>") — expect 400 InvalidInput with no Error.Message; observe Message "The input is not valid.".
7. Cause 5: create a public hosted zone <apex>; ChangeResourceRecordSets CREATE A www.branch.<apex>, A www.<apex>, and NS branch.<apex> -> two child name servers; query the zone's first delegated name server for A www.branch.<apex> with RD clear — expect NOERROR, AA clear, empty answer, authority = the two NS records at branch.<apex>; observe AA set with an apex SOA. Then DELETE the NS record set and re-query: the zone must then answer www.branch.<apex> authoritatively from its own A record.
8. Cause 6: create a Lambda function with a function URL of AuthType AWS_IAM, CreateHealthCheck Type HTTPS against that host (Port 443, ResourcePath "/", EnableSNI true, RequestInterval 30, FailureThreshold 1), then poll GetHealthCheckLastFailureReason — expect one observation per checker Region (>=3 Regions, distinct checker IPAddress each) with Status "Failure: HTTP Status Code 403, Forbidden. Resolved IP: <endpoint ip>"; observe that state is never reached. Also confirm a CALCULATED parent aggregating that check is refused InvalidInput with the calculated-health-check sentence both before and after the child reports.
