Issue-Source: trace-sweep-divergence
Issue-Trace: key-signing-key-deactivate-then-delete
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: key-signing-key-deactivate-then-delete route53-record-geoproximity-location-refusals route53-record-routing-policy-change-batch-refusals
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHostedZone|2xx->2xx|$headers.location
Issue-Key: route53|CreateKeySigningKey|2xx->2xx|$headers.location
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: d9938e28d81aabc1823600147f7ce5afb4cf4963

# route53 create responses announce a Location URL rooted at a loopback base instead of the addressed service endpoint

> _Note: this issue was identified against the code base at commit `d9938e28d81aabc1823600147f7ce5afb4cf4963`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
Two net-new causes, one shared fault: every create of this service answers with a `Location` header whose PATH is right but whose BASE is not an address the API publishes or the replayed client reached the emulator at, so the URL a client is told to follow the created resource at is not followable. Both causes come out of the one helper that words that URL (`resource_location` / `announced_base` in `src/state/announced_resource_location.rs`), so they are the same root cause seen on two operations.

Cause 1 of 2 — CreateHostedZone (fixture `key-signing-key-deactivate-then-delete`, step `setup#2`):
AWS: `CreateHostedZone` answers 201 with a required `Location` -> `ResourceURI` bound `@httpHeader("Location")`, documented as "The unique URL representing the new hosted zone" (Smithy: CreateHostedZone output member `Location`, target `ResourceURI`, string @length 0..1024, no pattern; service endpointPrefix/sigv4Name `route53`, xmlNamespace `https://route53.amazonaws.com/doc/2013-04-01/`). The model constrains only the length, so the recorded behavior is the requirement: the recorded response carries an ABSOLUTE `https://` URL rooted at the Route 53 endpoint host the request was addressed to, with the path `/2013-04-01/hostedzone/<hosted zone id>` — the same path `GetHostedZone` is bound to. The fixture does not assert the literal URL (it is `<shaped-not-asserted>`); it asserts its SHAPE, i.e. that the announced base is the endpoint the caller is talking to, with the resource path below it.
Emulator: the announced base is a loopback authority carrying a port this deployment is not reached on — the replay got `https://localhost:38607/2013-04-01/hostedzone/<id>` while the same emulator's health report names the `:42899` data listener as the socket that accepts. The replay verdict is `$headers.location: shape_mismatch`. The path segment and the 201 status are correct; only the base diverges.
Why: a client that does what the header exists for — follow `Location` to read back or manage the zone it just created — dials a base the deployment does not answer on (a port nothing listens at, under a loopback name a client on another host cannot resolve at all), so a create that SUCCEEDED is followed by a connection failure instead of the zone. Tooling that stores the returned URL as the resource's address persists an address that resolves nowhere.
Fix: the Location serializer for the creates, i.e. the shared base-selection rule in the service's announced-resource-location state helper, not the handler bodies — the base must be the endpoint the request was addressed at (for a request addressed to this service's endpoint host, that host) and, when it falls back to this process's own address, the socket the process actually serves on.
Traces: `key-signing-die...`; see Traces below.

Cause 2 of 2 — CreateKeySigningKey (fixture `key-signing-key-deactivate-then-delete`, step `task#3`):
AWS: `CreateKeySigningKey` answers 201 with the same required `Location` -> `ResourceURI` header (Smithy: CreateKeySigningKey output member `Location`, `@httpHeader("Location")`, @length 0..1024); recorded behavior is an absolute URL rooted at the addressed Route 53 endpoint with the path `/2013-04-01/keysigningkey/<hosted zone id>/<ksk name>`, the path the read of that key is bound to. The fixture asserts that shape, not the literal value.
Emulator: `https://localhost:38607/2013-04-01/keysigningkey/<zone id>/<ksk name>` — same loopback base, same `shape_mismatch` verdict; the KSK path itself (zone id plus the requested `Name`) is correct.
Why: same consequence as cause 1 for the DNSSEC flow — a client that follows the URL to read, deactivate or delete the key-signing key it just created reaches nothing, although the key exists.
Fix: the same shared Location base rule; the operation handler's path construction needs no change.

No open route53 issue covers the `Location` header: the open issues on this service cover constraint-refusal wording, health-check validation, HostedZone.Features and the multivalue-answer sentence.

General rule, not the recorded values: the host, port and generated ids in the quoted URLs are environment-specific; the requirement is that the announced base is an address this deployment answers on (the endpoint the request stated, else the socket it is actually served at) and that the path below `/2013-04-01/` is the created resource's own read path.

## Evidence
Replay cluster 1 (verdict mismatch, status 201 expected and 201 actual, key `$headers.location`), fixture `key-signing-key-deactivate-then-delete` step `setup#2`, operation CreateHostedZone, also affecting `route53-record-geoproximity-location-refusals#task#1` and `route53-record-routing-policy-change-batch-refusals#task#1`:
  expected: '<shaped-not-asserted>' (an absolute URL rooted at the addressed Route 53 endpoint, path `/2013-04-01/hostedzone/<id>`)
  actual:   'https://localhost:38607/2013-04-01/hostedzone/ZZZ7E6WZWQTWHTT'

Replay cluster 2 (verdict mismatch, 201 -> 201, key `$headers.location`), fixture `key-signing-key-deactivate-then-delete` step `task#3`, operation CreateKeySigningKey:
  expected: '<shaped-not-asserted>' (absolute URL rooted at the addressed endpoint, path `/2013-04-01/keysigningkey/<zone id>/<name>`)
  actual:   'https://localhost:38607/2013-04-01/keysigningkey/ZZZ7E6WZWQTWHTT/ksk_1c97b7991f'

The emulator under replay reported `/__admin/health answered 200 and the :42899 data listener accepts`, i.e. the announced port 38607 is not the port the replayed requests were served on.

Code: `services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/create_hosted_zone.rs:743` and `.../src/ops/create_key_signing_key.rs:374` both build the header with `resource_location(ctx, ...)`; the base is chosen in `.../src/state/announced_resource_location.rs` (`announced_base`, lines 85-109), which prefers a forwarded/stated authority and otherwise falls back to the process's published base.

## Steps to Reproduce
1. Replay fixture `key-signing-key-deactivate-then-delete` against the emulator.
2. Step `setup#2` POSTs `/2013-04-01/hostedzone` (CreateHostedZone). Inspect the 201 response's `Location` header: it is `https://localhost:<published port>/2013-04-01/hostedzone/<id>` rather than a URL rooted at the endpoint the request was addressed to, and the port it names is not the data listener the request arrived on.
3. Step `task#3` POSTs `/2013-04-01/keysigningkey` (CreateKeySigningKey). Its 201 `Location` carries the same loopback base with the path `/2013-04-01/keysigningkey/<zone id>/<ksk name>`.
4. GET either returned URL as-is (what the header is for): the connection is not answered, although GET `/2013-04-01/hostedzone/<id>` on the socket the create was served on returns the zone.
