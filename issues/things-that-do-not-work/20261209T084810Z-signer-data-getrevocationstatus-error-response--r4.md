Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Commit: 7ba74aaea094ebe3bd6cddb86251483ca8e8d12c

# The handler's list of preempting published constraints omits CertificateHash's @length(1, 2048), so an over-long certificateHashes entry is refused for the LAST member here and for the first one at the control plane

_Filed: 2026-12-09T08:48:10Z_
_Operation: GetRevocationStatus | Class: error-response_

> _Note: this issue was identified against the code base at commit `7ba74aaea094ebe3bd6cddb86251483ca8e8d12c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetRevocationStatus`'s handler states three times, in its module header and over the code, exactly WHICH constraints of the route's published contract are refused by the framework's boundary walk ahead of its own rules: "this model's `@pattern` on `platformId` and `@length` on the two ARNs, plus the required query parameters". It then draws two conclusions from that closed list: that the control plane's endpoint "takes the ones its own copy of the model omits at that same point", and that "one that miswrites two values the rules below judge is refused for the first of them at either endpoint".

The list is incomplete. THIS model also constrains the element of the query-bound list: `CertificateHashes`'s member targets `CertificateHash` with `@length(min: 1, max: 2048)`. The framework's boundary walk enforces a scalar list element's `@length` and reports it as `<list>.<n>.member`, so an entry longer than 2048 characters is refused with the framework's clause BEFORE `handle` runs — i.e. before the handler's `signatureTimestamp` rule, which the handler declares to be first in the order the model declares the members, and the refusal names `certificateHashes`, which the handler declares to be judged LAST.

The control plane's own copy of the model omits that constraint entirely (its `CertificateHashes` member targets a bare `String`), and unlike the `platformId` pattern — for which it carries a compensating `platform_id_pattern_refusal` at the top of its handler — it carries NO compensating length check at all: its only `certificateHashes` rule is the 128..256 hex band taken LAST, inside `certificate_hashes_refusal`.

So for one request the two endpoints of the one route disagree in exactly the way the handler's comment says they cannot:
- a single 3000-character hex entry, everything else well formed: the data plane answers the framework's `certificateHashes.1.member` length clause; the control plane answers `Certificate hash … must be hexadecimal and between 128 and 256 bits long`.
- that same entry beside a `signatureTimestamp` the present time has not reached: the data plane refuses the LAST member of the stated order, the control plane refuses the FIRST (`Invalid signatureTimestamp: … must be earlier than present time`).

This is the same unnoted-exception defect the crate was already corrected for once (fixed issue `20261208T013846Z-signer-data-getrevocationstatus-error-response--r3`, which added the `platformId` @pattern exception); the enumeration that fix introduced still omits the certificate-hash element length, and nothing in the crate pins or justifies the divergence.

## Evidence

The closed list of preempting constraints, in the handler header — `services/service-com-amazonaws-signerdata-signerdataplane/src/ops/get_revocation_status.rs:23-28`:
```
//! the route. Ahead of every one of them sit the constraints the route's published
//! contract declares — this model's `@pattern` on `platformId` and `@length` on the two
//! ARNs, plus the required query parameters — which the framework's boundary walk
//! refuses before this handler runs: the control plane's endpoint takes the ones its own
//! copy of the model omits at that same point, so they preempt the rules below at either
//! endpoint.
```
The same closed list over the code, with the parity conclusion — `.../src/ops/get_revocation_status.rs:253-267`:
```
        // the order the model declares the members — `signatureTimestamp`, `platformId`,
        // the two ARNs, then `certificateHashes` — with two exceptions, each noted where
        // it is taken: ... and
        // every constraint the route's published contract declares — the `platformId`
        // character class and the two ARN lengths — is refused by the boundary walk
        // before this handler runs at all, so it preempts each of the rules below
        // ... The control plane's
        // endpoint takes them at that same point — the published constraint its own
        // copy of the model omits is taken at the top of its handler, where the
        // boundary walk would have taken it — so a request that violates one of them
        // beside a value a rule below judges is refused for the constraint at either
        // endpoint, and one that miswrites two values the rules below judge is refused
        // for the first of them at either endpoint.
```
and a third time, before the records are read — `.../src/ops/get_revocation_status.rs:360-362`:
```
        // Every modelled constraint (the `platformId` pattern, the 20..2048 ARN
        // lengths, the required query parameters) has already been refused with a 400
        // before this handler runs, so reaching here means the input satisfies them,
```
The constraint none of the three mention — `smithy_query(query="closure", operation="GetRevocationStatus")` on `services/service-com-amazonaws-signerdata-signerdataplane/smithy-model/com-amazonaws-signerdata-signerdataplane.json`:
```
"CertificateHashes": {"shape_id": "com.amazonaws.signerdata#CertificateHashes", "type": "list",
  "member": {"target": "CertificateHash", "length": {"min": 1, "max": 2048}}}
```
That the boundary walk really refuses it before any handler, naming the element — `vendor/smithy-schema-server/src/constraints.rs:2168-2180`:
```
    fn list_element_length_reports_indexed_member_path() {
...
        assert_eq!(violations[0].path, "names.2.member");
        assert_eq!(
            violations[0].message(),
            "Value 'x' at 'names.2.member' failed to satisfy constraint: \
             Member must have length greater than or equal to 2"
```
The other endpoint's model omits the constraint — `smithy_query(query="shape", shape="CertificateHashes", model_path="services/service-com-amazonaws-signer-wallabyservice/smithy-model/com-amazonaws-signer-wallabyservice.json")`:
```
"CertificateHashes": {"shape_id": "com.amazonaws.signer#CertificateHashes", "type": "list", "member": "String"}
```
and the shared state module says so itself — `services/service-com-amazonaws-signer-wallabyservice/src/state.rs:1341-1345`:
```
/// Recorded behaviour, not a model fact: neither model that declares this
/// operation states a band, and the two do not even agree on the member's own
/// shape (this service's `CertificateHashes` targets a bare `String`, while the
/// data plane's `CertificateHash` carries `@length(1, 2048)`), so the band comes
/// from what the service was recorded to admit and refuse.
```
The control plane compensates for the pattern it omits but for no length — `services/service-com-amazonaws-signer-wallabyservice/src/ops/get_revocation_status.rs:216-220` (its only top-of-handler compensation) and `:330-333` (its only `certificateHashes` rule, taken last):
```
        if let Some(message) =
            crate::state::platform_id_pattern_refusal(PLATFORM_ID_QUERY, &input.platform_id)
        {
            return Err(validation(message));
        }
...
        if let Some(message) = crate::state::certificate_hashes_refusal(&input.certificate_hashes)
        {
            return Err(validation(message));
        }
```
and that shared rule judges only the count and the 128..256 hex band — `services/service-com-amazonaws-signer-wallabyservice/src/state.rs:1403-1411`:
```
pub fn certificate_hashes_refusal(hashes: &[String]) -> Option<String> {
    if hashes.len() > MAX_CERTIFICATE_HASHES {
        return Some(too_many_certificate_hashes_message());
    }
    hashes
        .iter()
        .find(|hash| !is_certificate_hash(hash))
        .map(|hash| certificate_hash_message(hash))
}
```
Test coverage leaves the case unpinned: the certificate-hash table's longest row is `MAX * 4` = 1024 characters, inside the modelled 2048 ceiling, so every row asserts the handler's band sentence and none crosses the model's element length — `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/revocation_status.rs:1347-1362`:
```
    const MIN: usize = 128;
    const MAX: usize = 256;
...
        ("far past the ceiling", hex_of_length(MAX * 4), true),
```
and the clause-wording suite walks only `platformId` and `jobArn` across the echo ceilings, never `certificateHashes` — `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/refusal_clause_wording.rs:260-281`.

## Steps to Reproduce

1. Mount both views of the API on one engine, as `tests/all/revocation_status.rs` `Emulator::new()` does (`SignerControlPlane::new(Arc::clone(&engine))` plus `EmulatedService::new(engine)`).
2. Build an otherwise valid `GET /revocations` query (well-formed `profileVersionArn`, `jobArn`, published `platformId`, a past `signatureTimestamp`) whose single `certificateHashes` entry is 3000 hexadecimal characters — longer than this model's `CertificateHash` `@length(max: 2048)`.
3. Send it to the data-plane endpoint (credential scope `data-signer`): the boundary walk refuses the element before `handle` runs (`vendor/smithy-schema-server/src/constraints.rs:2168-2180`), so the message is the framework's `Value '…' at 'certificateHashes.1.member' failed to satisfy constraint: Member must have length less than or equal to 2048`.
4. Send the identical query to the control-plane endpoint (credential scope `signer`), as the tests' `get_at_control_plane` does: its model puts no length on the member and its handler has no compensating check, so `certificate_hashes_refusal` answers `Certificate hash … must be hexadecimal and between 128 and 256 bits long`.
5. Now miswrite a second member too: keep the 3000-character entry and set `signatureTimestamp` an hour in the future. The data plane refuses `certificateHashes` — the member its own comment says is judged LAST — while the control plane refuses `signatureTimestamp`, the first.
6. Compare both outcomes with the handler's enumeration at `src/ops/get_revocation_status.rs:23-28`, `253-267` and `360-362`: `CertificateHash`'s `@length(1, 2048)` is a published constraint that preempts the rules below and is in none of the three lists, and the control plane does not take it "at that same point".
