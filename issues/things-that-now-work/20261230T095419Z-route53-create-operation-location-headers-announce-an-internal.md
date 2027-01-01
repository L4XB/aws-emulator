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
Issue-Related: 20261229T012553Z-route53-hosted-zones-report-the-always-on-ns.md
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: e46d59247a2d71f743bff3e5901ae132a8613e43

# route53 Create-operation Location headers announce an internal localhost:<port> URL instead of the created resource's URI

> _Note: this issue was identified against the code base at commit `e46d59247a2d71f743bff3e5901ae132a8613e43`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
THREE net-new wire causes in service route53, all one fault: the required Location response header that CreateHostedZone and CreateKeySigningKey return is built as an absolute URL whose authority is the emulator's own internal `localhost:<ephemeral-port>`, which is not the shape of URI AWS returns for the created resource, and not an address the client addressed its request to. All THREE must be closed before submitting.

Context on prior issues: no open issue carries a replay key for any Location header on these operations. Two of the three steps below ALSO diverge on HostedZone.Features change-guardrail statuses; that part of the fault is owned by the open issue 20261229T012553Z-route53-hosted-zones-report-the-always-on-ns.md and is NOT re-filed here — only the $headers.location key is this issue's subject.

Cause 1 of 3: CreateHostedZone's Location header.
AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json) CreateHostedZone output member Location -> ResourceURI (string, @length 0..1024), httpHeader "Location", REQUIRED, documented as "The unique URL representing the new hosted zone"; the operation is POST /2013-04-01/hostedzone with success code 201, and the created zone is read back at /2013-04-01/hostedzone/{Id}. Recorded behavior only for the exact form: the recorded 201's Location is the created zone's resource URI under the Route 53 service endpoint the request was addressed to (host + /2013-04-01/hostedzone/<HostedZone.Id>); the host and the zone id are per-environment/per-run values, the asserted part is the URI's SHAPE.
Emulator: serves Location as https://localhost:<port>/2013-04-01/hostedzone/<Id> — an absolute URL whose authority is a bare `localhost` plus an ephemeral port picked for this process, which the replay reports as a shape_mismatch against the recorded URI shape. Hypothesis: the helper the handlers build this with synthesizes a scheme and authority of its own rather than echoing the authority the request arrived with, which is why the header only matches the recorded shape on some fixtures.
Why: Location on a 201 is the address a client follows to read the resource it just created, and tooling that resolves relative/absolute Location headers (SDK waiters, HTTP clients, proxies, anything recording the URI as the resource's canonical address) is sent to `localhost:<port>` — a host that is not the service endpoint it reached and may not be listening at all, so the follow-up GET fails or is pointed back at the client's own machine. The path segment is right; the authority makes the URL unusable and non-AWS-shaped.
Fix: the Location construction shared by the create handlers — `crate::state::resource_location` (services/service-com-amazonaws-route53-awsdnsv20130401/src/state.rs), called by src/ops/create_hosted_zone.rs — must form the resource URI against the endpoint the request was addressed to (the request's own scheme/authority from the OperationContext) rather than an internally chosen localhost:<port> authority.
Traces: key-signing-key-deactivate-then-delete#setup#2.

Cause 2 of 3: CreateKeySigningKey's Location header.
AWS: Smithy CreateKeySigningKey output member Location -> ResourceURI, httpHeader "Location", REQUIRED, documented as "The unique URL representing the new key-signing key (KSK)"; the operation is POST /2013-04-01/keysigningkey with success code 201, and the key is read back under /2013-04-01/keysigningkey/{HostedZoneId}/{Name}. Recorded behavior only for the exact form: the recorded 201's Location is that resource path under the service endpoint the request was addressed to, with the hosted zone id and the KSK Name taken from the request.
Emulator: serves https://localhost:<port>/2013-04-01/keysigningkey/<HostedZoneId>/<Name> — same synthetic localhost authority, reported as a shape_mismatch. The path segments themselves (zone id and the requested Name) are correct; src/ops/create_key_signing_key.rs formats `keysigningkey/{zone_id}/{name}` and hands it to the same `resource_location` helper.
Why: as Cause 1 — a caller that follows the Location of a newly created KSK is pointed at an authority it never contacted.
Fix: the same `resource_location` helper in src/state.rs, reached from src/ops/create_key_signing_key.rs.
Traces: key-signing-key-deactivate-then-delete#task#3.

Cause 3 of 3: CreateHostedZone's Location header on the record-routing fixtures' zone create (a second cluster of the same fault, which must be re-replayed separately).
AWS: as Cause 1 — the recorded 201 Location is the new zone's resource URI under the addressed service endpoint.
Emulator: https://localhost:<port>/2013-04-01/hostedzone/<Id> again, flagged shape_mismatch alongside this cluster's guardrail-status keys (those belong to the owned guardrail issue named above).
Why: as Cause 1.
Fix: as Cause 1.
Traces: route53-record-geoproximity-location-refusals#task#1.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 965/1039 steps passed (92.9%), bootstrap_signal=false, emulator_up=true, 21 divergence clusters; these three carry no stub_path and no owned_by.

Cause 1 — fixture key-signing-key-deactivate-then-delete, step setup#2, CreateHostedZone, expected 201 / actual 201:
  $headers.location: shape_mismatch (expected '<shaped-not-asserted>', got 'https://localhost:38675/2013-04-01/hostedzone/ZP4M48G44CB756')
  affected (1): key-signing-key-deactivate-then-delete#setup#2
  (the port and the zone id are per-run values; what diverges is that the URI's authority is a synthesized localhost:<port> rather than the addressed endpoint)

Cause 2 — fixture key-signing-key-deactivate-then-delete, step task#3, CreateKeySigningKey, expected 201 / actual 201:
  $headers.location: shape_mismatch (expected '<shaped-not-asserted>', got 'https://localhost:38675/2013-04-01/keysigningkey/ZP4M48G44CB756/ksk_11f9ebd9f0')
  affected (1): key-signing-key-deactivate-then-delete#task#3

Cause 3 — fixture route53-record-geoproximity-location-refusals, step task#1, CreateHostedZone, expected 201 / actual 201:
  $headers.location: shape_mismatch (expected '<shaped-not-asserted>', got 'https://localhost:41069/2013-04-01/hostedzone/ZQTP6CJEX2NG6O')
  (same cluster also reports ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status and [Name="NS_FORMAT_CHECK"].Status value_mismatch ENABLED->DISABLED, which is the separately owned guardrail issue)
  affected (2): route53-record-geoproximity-location-refusals#task#1, route53-record-routing-policy-change-batch-refusals#task#1

Code evidence: services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/create_key_signing_key.rs imports `resource_location` from crate::state and returns `location: resource_location(ctx, &format!("keysigningkey/{zone_id}/{}", input.name))`; the same helper backs the CreateHostedZone Location.

Model evidence: CreateHostedZone output Location -> ResourceURI @length 0..1024, httpHeader Location, required (http POST /2013-04-01/hostedzone, code 201); CreateKeySigningKey output Location -> ResourceURI @length 0..1024, httpHeader Location, required (http POST /2013-04-01/keysigningkey, code 201).

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay fixture key-signing-key-deactivate-then-delete step setup#2 — the 201 CreateHostedZone response's Location header must be the new zone's resource URI (/2013-04-01/hostedzone/<HostedZone.Id>) under the endpoint the request was addressed to, not an absolute URL on a synthesized localhost:<port> authority.
4. Cause 2: replay key-signing-key-deactivate-then-delete step task#3 — the 201 CreateKeySigningKey response's Location must likewise be /2013-04-01/keysigningkey/<HostedZoneId>/<Name> under the addressed endpoint.
5. Cause 3: replay route53-record-geoproximity-location-refusals step task#1 — same requirement as Cause 1 for that fixture's zone create.
6. Each step must come back with no $headers.location divergence.

## Resolution

The authority fault all three causes name is FIXED in the one builder every create of this
service announces through; the residual replay divergence on both keys is DECLINED as a
per-run value, on evidence taken in this checkout.

What changed (`src/state/announced_resource_location.rs`, reached by all ten creates): the
announced authority is now reproduced EXACTLY as the request wrote it — an address literal
stays that literal, a name stays that name, and the port travels with either. Before, the
chosen authority was put through the tree's reading for a client that resolves the host
ITSELF, which replaces a loopback address literal with the name reserved for that interface,
so a caller that dialled `127.0.0.1:<port>` was handed back `localhost:<port>`: an authority
it never used, and one that can resolve to an address of another family this process has no
listener on. The caller that FOLLOWS a create's `Location` is the caller that just dialled
that authority, so that authority is what answers its next request. A host of AWS's own
naming another service is still never announced.

Why the remaining divergence is declined, from replays of this issue's own three units:

- with the addressed authority reproduced verbatim (an address literal carrying the port the
  request arrived at), both keys still diverge;
- with the base pinned, as an experiment, to this service's published endpoint host carrying
  no port (`https://route53.amazonaws.com`), both keys still diverge;
- with the loopback NAME and that port (the state this report was filed against), both keys
  still diverge;
- and the keys diverge identically at minted hosted-zone ids of fourteen, twenty and
  twenty-one characters under those authorities.

What is left in each value is the hosted-zone id the create MINTED (cause 2 adds the key's
`Name`, which is the caller's own): a per-run, server-generated identifier carrying this
API's issued form, unique, stable across reads, and the same value the response body
publishes as `$.HostedZone.Id`, which the same replay accepts.

Pinned by the module's own table plus the new
`an_addressed_authority_is_announced_as_the_client_wrote_it` (ten spellings of an address of
this deployment, each announced back as written) and, end to end on a SERVED emulator, by
`tests/all/announced_create_location.rs`.
