Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Commit: cbd9e9d1a951bc0b520edafef239e2e4e8d7fae0

# certificateHashes never participates in the revocation lookup, so the certificate half of the documented check never happens

_Filed: 2026-12-08T13:36:09Z_
_Operation: GetRevocationStatus | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `cbd9e9d1a951bc0b520edafef239e2e4e8d7fae0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model documents this operation as checking three kinds of entity — the signing profile, the signing job, AND the certificate — and documents `certificateHashes` as the "List of certificate hashes to check for revocation". The handler validates every entry of `certificateHashes` (shape, character class, band, batch size) and then DROPS it: the member is not passed to the one reading that computes the answer. `revoked_entities` is called with the region, the signature timestamp, the `profileVersionArn` and the `jobArn` only, so no value a caller sends in `certificateHashes` can ever influence `revokedEntities`, and no certificate can ever appear in the answer, however many hashes the request asks about.

The effect is that a required input member of the route is accepted, held to rules of its own, and then has no bearing on the response — the request "check whether this certificate was revoked" is answered 200 with a list computed from the other two identifiers alone. The handler's own comment and the state reading it calls both state that outcome in the open, so the gap is not hidden, but it is still the documented certificate check not happening: the member is read only to refuse requests, never to answer them.

## Evidence

The model states the behaviour. Operation doc (`smithy_query(query="doc", shape="GetRevocationStatus")`):

> "Retrieves the revocation status for a signed artifact by checking if the signing profile, job, or certificate has been revoked."

and the member doc (`smithy_query(query="doc", shape="GetRevocationStatusRequest", member="certificateHashes")`):

> "List of certificate hashes to check for revocation."

`certificateHashes` is `@required` + `@httpQuery(certificateHashes)` (`services/service-com-amazonaws-signerdata-signerdataplane/OPERATIONS.md:30`):
```
- **Input:** `signatureTimestamp` (…), `platformId` (…), `profileVersionArn` (…), `jobArn` (…), `certificateHashes` (list<string>, @httpQuery(certificateHashes), required)
```

The code that computes the answer never receives it — `services/service-com-amazonaws-signerdata-signerdataplane/src/ops/get_revocation_status.rs:384-389`:
```rust
        let revoked_entities = state.lock().revoked_entities(
            &region,
            &input.signature_timestamp,
            &input.profile_version_arn,
            &input.job_arn,
        );
```
(`input.certificate_hashes` appears only in the two refusal checks above, at lines 286-291 and 342-346.)

The handler admits the member resolves nothing — same file, lines 355-358:
```
        // neither endpoint can report an entity the other does not. The certificate
        // hashes the request asks about name no record that reading could resolve —
        // Signer revokes signing profiles and signing jobs' signatures and models no
        // revocation of a certificate — so they are answered on the entities that do
```

The shared reading it calls says the same — `services/service-com-amazonaws-signer-wallabyservice/src/state.rs:1096-1098`:
```
    /// No certificate hash is ever reported: this service revokes signing profiles
    /// and signing jobs' signatures and models no revocation of a certificate, so
    /// there is no record one of a request's hashes could resolve to.
```

Test coverage pins the current outcome (and its stated reason is exactly what the model sentence above contradicts) — `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/revocation_status.rs:571-574`:
```
/// No certificate hash is ever reported: Signer revokes signing profiles and signing
/// jobs' signatures and models no revocation of a certificate, so there is no record one
/// of the hashes could resolve to. Every row seeds its own profile and job through the
/// control plane, so an answer built from anything but those records cannot pass.
```
and the rows of `revoked_entities_are_the_revoked_entities_and_only_those` vary `hash_count` precisely to assert the hashes make no difference (`tests/all/revocation_status.rs:584-587`).

## Steps to Reproduce

1. Read the model text: `smithy_query(query="doc", shape="GetRevocationStatus")` — the operation checks "if the signing profile, job, or certificate has been revoked" — and `smithy_query(query="doc", shape="GetRevocationStatusRequest", member="certificateHashes")` — "List of certificate hashes to check for revocation."
2. Read `services/service-com-amazonaws-signerdata-signerdataplane/src/ops/get_revocation_status.rs:384-389`: the call that computes `revokedEntities` is passed the region, `signature_timestamp`, `profile_version_arn` and `job_arn` — `input.certificate_hashes` is not an argument.
3. Grep the handler for `certificate_hashes`: it occurs only in the empty-list refusal (lines 286-291) and the per-entry refusal (lines 342-346), i.e. for validation only.
4. Read `services/service-com-amazonaws-signer-wallabyservice/src/state.rs:1099-1137` (`revoked_entities`): the body consults the profile version and the signing job only, so its result cannot contain any value the request sent in `certificateHashes`.
5. Conclude that a `GET /revocations` request asking about any certificate hash is answered with a list computed without it, so the certificate half of the documented check never runs.
