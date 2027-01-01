Issue-Source: trace-sweep-divergence
Issue-Trace: route53-list-health-checks-marker-length-edge
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-list-health-checks-marker-length-edge
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ListHealthChecks|2xx->4xx|$.ListHealthChecksResponse
Issue-Key: route53|ListHealthChecks|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 7326f49efb88e1118700f652c22960b97f193b53

# route53 ListHealthChecks refuses a marker that names no health check

> _Note: this issue was identified against the code base at commit `7326f49efb88e1118700f652c22960b97f193b53`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListHealthChecks

## Description
ONE net-new wire cause in service route53: ListHealthChecks refuses a syntactically valid Marker that resumes at no health check of the listing, answering 400 InvalidInput instead of serving an (empty) page.

AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json) ListHealthChecks input Marker -> PageMarker (@length 0..64, httpQuery 'marker'); output {HealthChecks required, Marker required, IsTruncated required (default false), NextMarker, MaxItems required}; modeled errors InvalidInput (400) and IncompatibleVersion (400); success status 200. The only input constraint on Marker is that length bound, and a 64-character marker is inside it. Recorded behavior only for the outcome: the recorded response to a GET /2013-04-01/healthcheck?marker=<64-char marker>&maxitems=1 whose marker names no health check of the account's listing is 200, with the request's Marker echoed verbatim and MaxItems echoed as '1' — AWS resumes the walk and serves the resulting page (empty here) rather than refusing the request.
Emulator: the request is answered 400 and no ListHealthChecksResponse body is served at all (replay: status expected 200, got 400; $.ListHealthChecksResponse missing). The handler resolves the marker against the stored health checks and converts a marker that matches no stored id into the modeled InvalidInput error, so an at-limit marker that simply points past the end of the listing is treated as malformed input.
Why: a paginating client that holds a NextMarker across a listing whose contents changed — the named check was deleted, or the account holds no checks at all — gets a hard 400 where AWS gives it an empty page with IsTruncated=false. Pagination loops that are correct against AWS abort mid-walk, and since the failure is a modeled client error the client cannot distinguish 'your cursor is stale' from 'your request was malformed' and will not retry. The max-length marker is exactly the boundary case a client library exercises, so the operation is unusable for resumed listings.
Fix: the ListHealthChecks handler's marker resolution (services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/list_health_checks.rs, the marked_page call around line 209 that maps its error to ListHealthChecksErrorModeled::InvalidInput, and the shared cursor helper in crate::state::page_marker) — a marker inside the PageMarker length bound that resumes past the end of the keyed walk must yield an empty page with the marker echoed, not a 400.
Traces: route53-list-health-checks-marker-length-edge#task#2.

Context on prior issues: the open issue 20261229T180354Z-route53domains-pagination-listoperations-rejects-an-unissued-marker-with.md reports an analogous unissued-marker refusal in route53domains; it is a different service and carries no replay key for this fixture step, so it does not cover this cause. No open route53 issue names ListHealthChecks pagination.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 980/1039 steps passed (94.3%), bootstrap_signal=false, emulator_up=true, 14 divergence clusters; this one carries an empty stub_path and an empty owned_by.

Fixture route53-list-health-checks-marker-length-edge, step task#2, ListHealthChecks, expected 200 / actual 400:
  status: expected 200, got 400
  $.ListHealthChecksResponse: missing (expected {'Marker': '<the 64-character marker sent on the request>', 'MaxItems': '1'}, got None)
  affected (1): route53-list-health-checks-marker-length-edge#task#2

The recorded Marker value ('sim2real-probe-r53-mark-' + 40 hex characters, 64 characters in total) is a per-run generated probe value; the requirement is that a marker of up to 64 characters that resumes at no stored health check is served, with the request's marker echoed into the response's Marker and the request's maxitems echoed into MaxItems, not that this particular string is accepted.

Emulator source evidence: services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/list_health_checks.rs lines 192-215 — the marker is resolved by marked_page over store.health_checks keyed by id and any resolution failure is mapped to ListHealthChecksErrorModeled::InvalidInput, which the runtime serializes as 400 with no output body.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Replay fixture route53-list-health-checks-marker-length-edge step task#2: GET /2013-04-01/healthcheck?marker=<64-character marker naming no health check>&maxitems=1.
4. Expected: 200 with a ListHealthChecksResponse whose Marker is the marker sent, MaxItems is 1, HealthChecks holds the page that resumes after that marker (empty here) and IsTruncated is false.
5. Observed: 400 with no ListHealthChecksResponse body. The step must come back 200 with the marker echoed.
