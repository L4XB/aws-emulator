Issue-Source: trace-sweep-divergence
Issue-Trace: key-signing-key-deactivate-then-delete
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: key-signing-key-deactivate-then-delete
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHostedZone|2xx->2xx|$headers.location
Issue-Key: route53|CreateKeySigningKey|2xx->2xx|$headers.location
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# route53 Location header announces an endpoint the emulator is not reached on

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
The resource-creating Route 53 operations return a `Location` header, and the emulator builds it against an authority that is not the one serving the request: the replay reached the emulator on its data listener but the Location it got back names a different port, so the URI it hands the client dereferences to nothing. 2 net-new causes, both in service route53.

Cause 1 of 2: CreateHostedZone's Location header names an authority other than the endpoint the request was served on.
AWS: Smithy: CreateHostedZone (POST /2013-04-01/hostedzone, success 201) has a REQUIRED output member `Location` -> ResourceURI bound with @httpHeader("Location"), @length max 1024. AWS serves an absolute URI for the created resource on the endpoint the client addressed, with the resource's own path — for this operation /2013-04-01/hostedzone/<hosted zone id>. Recorded behavior only for the authority: the fixture asserts the header's shape rather than a literal value, and replay reports the shape check failing for the value the emulator produced.
Emulator: answers 201 with a Location whose path is correct (/2013-04-01/hostedzone/<id>) but whose authority is a different port from the listener that accepted the request (the replay's data listener accepted on one port while the header named another), so the header fails the fixture's shape assertion. Hypothesis: the header is rendered from a configured/base endpoint value rather than from the request's own Host/authority.
Why: Location is the one field that tells a client where the thing it just created lives, and clients follow it directly (an HTTP client that resolves a 201's Location, or a tool that stores it as the resource's self link). Pointed at an authority the emulator is not reachable on, the follow-up request connects to nothing, so a create-then-fetch flow fails even though the create succeeded. The specific host and port are environment detail and not the requirement; the requirement is that the URI's authority is the endpoint the request arrived on so that the header is dereferenceable.
Fix: the CreateHostedZone handler's response serializer (the shared Location/ResourceURI builder) — derive the authority from the request's Host/forwarded headers instead of a separately configured endpoint.
Traces: key-signing-key-deactivate-then-delete#setup#2.

Cause 2 of 2: CreateKeySigningKey's Location header has the same wrong authority.
AWS: Smithy: CreateKeySigningKey (POST /2013-04-01/keysigningkey, success 201) likewise has a required output member `Location` -> ResourceURI bound with @httpHeader("Location"), @length max 1024, naming the created KSK — /2013-04-01/keysigningkey/<hosted zone id>/<name>. Recorded behavior only for the authority, as above.
Emulator: answers 201 with the right path for the key it created but the same non-serving authority, failing the fixture's shape assertion on $headers.location.
Why: as cause 1 — a client that follows the returned Location to read back or manage the new key-signing key cannot reach it. Because both operations are affected the same way, the fault is in the shared URI builder rather than one handler.
Fix: the same shared Location/ResourceURI builder used by the CreateKeySigningKey response serializer.
Traces: key-signing-key-deactivate-then-delete#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 (80 fixtures, 566 steps, 496 passed, 69 mismatched, score 87.6%); the summary records the emulator as up with "/__admin/health answered 200 and the :37443 data listener accepts". Both bundled clusters are verdict=mismatch on route53 with expected_status 201 and actual_status 201 — only the Location header diverges, and the fixture asserts its shape rather than a literal value:

1) key-signing-key-deactivate-then-delete#setup#2 (CreateHostedZone): $headers.location: shape_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:37417/2013-04-01/hostedzone/ZOZB1LT3ZE5K686') — the path names the created zone correctly, but the authority's port (37417) is not the port the replay's requests were accepted on (37443).
2) key-signing-key-deactivate-then-delete#task#3 (CreateKeySigningKey): $headers.location: shape_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:37417/2013-04-01/keysigningkey/ZOZB1LT3ZE5K686/ksk_279b642b4c') — same authority, correct resource path.

The literal host, port and generated ids above are this run's values and are not the requirement; the invariant that fails is that the Location URI's authority must be the endpoint the request was served on. Model evidence: CreateHostedZone output member Location -> ResourceURI @httpHeader("Location") required @length 0..1024, http {method POST, uri /2013-04-01/hostedzone, code 201}; CreateKeySigningKey output member Location -> ResourceURI @httpHeader("Location") required @length 0..1024, http {method POST, uri /2013-04-01/keysigningkey, code 201}.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it; note the port of the data listener that accepts API requests.
2. Replay trace set simparity-wire-aws-v1, fixture key-signing-key-deactivate-then-delete.
3. Cause 1: step setup#2 — POST /2013-04-01/hostedzone; read the 201 response's Location header and compare its authority with the host:port the request was sent to.
4. Cause 2: step task#3 — POST /2013-04-01/keysigningkey for that zone; the 201's Location header carries the same non-serving authority.
5. Issue a GET against each returned Location as a client following the header would: it does not reach the emulator, although the same path on the serving endpoint does.
