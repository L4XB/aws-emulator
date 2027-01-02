Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 2535b33f800c89e1f91a8575081f735868a7e851

# ListChallengeMetadata is the only reader that refuses a FAILED connector, contradicting its own header and the crate's one-sentence-per-precondition rule

_Filed: 2026-12-27T07:28:43Z_
_Operation: ListChallengeMetadata | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2535b33f800c89e1f91a8575081f735868a7e851`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListChallengeMetadata` refuses a listing addressed at a connector in `FAILED` status with a 400 `ValidationException`, on the stated ground that such a connector "is not a connector any call is served from". That ground is false inside this very crate: every other path that touches a `FAILED` connector serves it.

* `GetConnector` has no status gate at all — it reports a `FAILED` connector, `StatusReason` included.
* `ListConnectors` maps every record of the Region through `to_summary()`, so `FAILED` connectors appear in the listing a client then iterates.
* `ListTagsForResource` resolves its tags through `tags_of` -> `connector`, which applies no status filter.
* `TagResource`/`UntagResource` are refused only when the owning connector `is_deleting()`, so a `FAILED` connector's tags can still be written.

So a client that enumerates connectors with `ListConnectors` and then asks each one for its challenges gets a 400 for a connector the same endpoint reports, lists and lets it tag.

The second half of the defect is the wording. `state::resources_not_active` is documented as the single place this service words a "resource is not in the state that lets it be used" refusal, naming only `CreateConnector` and `CreateChallenge` as the operations that have such a precondition, "so no two of them can state one precondition in two sentences". `ListChallengeMetadata` has exactly such a precondition over exactly the same resource and words it from a different builder: for ONE `FAILED` connector, `CreateChallenge` answers `Validation error detected: Resource(s) are not active: <arn>.` and `ListChallengeMetadata` answers `Validation error detected: Resource cannot be in state FAILED: <arn>.` — two sentences for one state of one resource, both carrying `Reason: INVALID_STATE`.

## Evidence

The claim — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/list_challenge_metadata.rs:8-11:
```
//! A connector whose creation FAILED holds nothing a listing can report and is not a
//! connector any call is served from: the listing is refused 400 `ValidationException`
//! naming the state it is in ([`crate::state::resource_cannot_be_in_state_message`]) rather
//! than answered an empty page.
```
and the code under it, list_challenge_metadata.rs:216-218 / 253-258:
```
        if connector.status == crate::state::STATUS_FAILED {
            return Err(invalid_state(&input.connector_arn, &connector.status));
        }
...
        message: crate::state::resource_cannot_be_in_state_message(status, connector_arn),
        reason: Some(crate::state::REASON_INVALID_STATE.to_string()),
```

Siblings that DO serve a FAILED connector:
* src/ops/get_connector.rs:164-169 — `let stored = store.connector(&region, &input.connector_arn).ok_or_else(..)?; Ok(GetConnectorOutput { connector: Some(stored.to_connector()) })` (no status branch anywhere in the handler).
* src/ops/list_connectors.rs:187-190 — `store.connectors_in(&region).map(|(arn, connector)| (arn.clone(), connector.to_summary()))`, and src/state.rs:484 `status_reason: self.status_reason.clone(),` — a member whose doc is "Information about why connector creation failed, if status is FAILED", i.e. the listing is expected to carry FAILED rows.
* src/ops/list_tags_for_resource.rs:186-188 — `store.tags_of(&region, &input.resource_arn)`, and src/state.rs:682-683 `self.connector(region, resource_arn).map(|connector| &connector.tags)` (no status filter).
* src/state.rs:731-741 — `tag_write_refusal` refuses a tag write only for `.filter(|connector| connector.is_deleting())`, so a FAILED connector's tags are writable.

The one-sentence rule it breaks — src/state.rs:1142-1148:
```
/// The one place this service words that refusal, for every operation that has such a
/// precondition — `CreateConnector` over the private certificate authority it links, and
/// `CreateChallenge` over the connector it mints a password under — so no two of them can
/// state one precondition in two sentences.
...
pub fn resources_not_active_message(resource_arn: &str) -> String {
```
versus src/ops/create_challenge.rs:295-299 for the same FAILED connector:
```
        if !connector.is_active() {
            return Err(CreateChallengeErrorModeled::ValidationException(
                crate::state::resources_not_active(&connector_arn),
```

Test coverage: tests/all/validation_reason_state_class.rs pins the `Reason` for "both creates, both tag writes, the challenge listing" (module header lines 22-24) but asserts only the `Reason` member, not that the two builders answer one state with one sentence.

## Steps to Reproduce

1. Start the emulator with this service mounted and sign requests for eu-west-2.
2. POST /connectors with a `CertificateAuthorityArn` placed in another account, e.g. `arn:aws:acm-pca:eu-west-2:123456789012:certificate-authority/11111111-2222-3333-4444-555555555555` — `state::private_ca_failure_reason` returns `PRIVATECA_ACCESS_DENIED`, so the connector settles into `FAILED` after `TRANSITION_SPAN` (500 ms).
3. Wait 600 ms, then `GET /connectors` and `GET /connectors/{arn}`: both report the connector with `Status: FAILED`. `GET /tags/{arn}` answers 200 and `POST /tags/{arn}` accepts a tag write.
4. `GET /challengeMetadata?ConnectorArn=<arn>`: 400 `ValidationException` `"Validation error detected: Resource cannot be in state FAILED: <arn>."` — the only reader of that connector that refuses it.
5. `POST /challenges` with the same `ConnectorArn`: 400 `ValidationException` `"Validation error detected: Resource(s) are not active: <arn>."` — a second sentence for the same state of the same resource.
