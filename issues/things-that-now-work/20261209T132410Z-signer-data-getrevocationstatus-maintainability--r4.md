Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 2c1b7f172262dc7e4a7fb4d38aa036e43871a7df

# The handler's empty-certificateHashes rule is a second, unreachable copy of the sentence service.rs already states, and the case its comment names is answered elsewhere

_Filed: 2026-12-09T13:24:10Z_
_Operation: GetRevocationStatus | Class: maintainability_

> _Note: this issue was identified against the code base at commit `2c1b7f172262dc7e4a7fb4d38aa036e43871a7df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetRevocationStatus`'s handler implements the "a query-bound `certificateHashes` that carries nothing earns `missing_list_member_constraint`" rule a second time, inside `handle`, and that copy can never run on this service's wire — so the two copies can drift without any test noticing.

The handler's branch is reached only if `input.certificate_hashes` arrives EMPTY, and on the restJson1 query string that never happens for this model:

- If the parameter is ABSENT, the route does not match (all five members are `@required` + `@httpQuery`), so `crate::service::override_routing_error` builds the violation and `missing_member_refusal` words it with the very same `missing_list_member_constraint(...)` sentence — before any handler runs. That is the reachable copy of the rule.
- If the parameter is SUPPLIED in any form, the framework's query binding always hands the member at least one element: a pair without `=` is read as the empty value, and the list path is skipped only when the name is absent altogether. So the list is never empty.
- The one case the handler's comment actually names — "supplies the parameter but no element in it" (`certificateHashes=`) — is refused by the boundary walk instead, because THIS model constrains the element (`CertificateHash` `@length(min: 1, max: 2048)`), and the refusal is the framework's element clause (`... at 'certificateHashes.1.member' ...`), not the sentence the handler's comment promises. The crate's own test says so in as many words.

So the handler carries a dead copy of a rule service.rs owns, under a comment that describes an outcome the crate's own test documents as different. Deleting the handler branch (or correcting the comment to say the model's element length already covers the supplied-but-empty case) changes no response and no existing test.

## Evidence

The unreachable copy, with the comment that misdescribes the case it covers — `services/service-com-amazonaws-signerdata-signerdataplane/src/ops/get_revocation_status.rs:279-291`:
```
        // `certificateHashes` is `@required`, and what it requires is a certificate
        // to check — so a request that supplies the parameter but no element in it
        // is refused for the constraint it actually violated (the list is empty),
        // not for the absence of a member it did supply. The absent-parameter form
        // of the same refusal is worded identically by
        // `crate::service::missing_member_constraint`, since on the query string
        // the two are the same request.
        if input.certificate_hashes.is_empty() {
            return Err(validation(crate::service::missing_list_member_constraint(
                CERTIFICATE_HASHES_QUERY,
            )));
        }
```
The reachable copy of the same rule, in this crate's own service seam — `services/service-com-amazonaws-signerdata-signerdataplane/src/service.rs:333-344`:
```
fn missing_member_refusal(violations: &[Violation]) -> Option<Refused> {
    let [violation] = violations else {
        return None;
    };
    if !absent_list_member(violation) {
        return None;
    }
    Some(Refused {
        code: VALIDATION_EXCEPTION_CODE.to_string(),
        message: missing_list_member_constraint(&violation.path),
    })
}
```
reached for the absent-parameter form before any handler runs — `services/service-com-amazonaws-signerdata-signerdataplane/src/service.rs:241-257`:
```
        let missing = missing_required_query_parameters(req)?;
        let violations: Vec<Violation> = missing
            .into_iter()
            .map(|member| Violation {
                path: member.to_string(),
...
        let chosen = self.override_refusal(&Refusal::Invalid(violations.clone()));
```
That a SUPPLIED query name always binds at least one element, so the handler's branch cannot fire — `vendor/smithy-schema-server/src/http_binding.rs:104-110` (a pair with no `=` yields the empty value, and the name is still recorded):
```
            for pair in query_str.split('&') {
                let mut it = pair.splitn(2, '=');
                let k = percent_decode_query(it.next().unwrap_or(""));
                let v = percent_decode_query(it.next().unwrap_or(""));
                query.entry(k.clone()).or_insert_with(|| v.clone());
                query_multi.entry(k).or_default().push(v);
            }
```
and `vendor/smithy-schema-server/src/http_binding.rs:277-288` (the list member is only skipped when the name is absent; otherwise the collected values are non-empty):
```
                let values = self.query_multi.get(qname).cloned().unwrap_or_else(|| {
                    self.query
                        .get(qname)
                        .map(|v| vec![v.clone()])
                        .unwrap_or_default()
                });
                if values.is_empty() {
                    continue;
                }
                if matches!(member.shape_type(), aws_smithy_schema::ShapeType::List) {
                    let mut lv = ListValueDeserializer::new(values);
```
The element constraint this model declares, which answers the case the handler's comment names — `smithy_query(query="closure", operation="GetRevocationStatus")` on `services/service-com-amazonaws-signerdata-signerdataplane/smithy-model/com-amazonaws-signerdata-signerdataplane.json`:
```
"CertificateHashes": {"shape_id": "com.amazonaws.signerdata#CertificateHashes", "type": "list",
  "member": {"target": "CertificateHash", "length": {"min": 1, "max": 2048}}}
```
and the crate's own test stating that outcome — `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/revocation_status.rs:1299-1313`:
```
    // A member that IS supplied, with a value that fails a bound, is a different
    // refusal: it keeps the wording that echoes the offending value, and must not
    // claim the member was absent. `CertificateHash` is `@length(1, 2048)`, so an
    // empty hash is a value violation rather than an empty list.
    let empty_hash: Vec<(&str, String)> = complete
...
    let (status, body) = emulator.get(&empty_hash).await;
```
Test coverage of the reachable copy (which must stay unchanged): `tests/all/revocation_status.rs:1220` `a_missing_required_member_is_refused_for_the_constraint_it_violated` asserts `format!("{omitted} must not be null or empty")` for the omitted list member; `tests/all/refusal_clause_wording.rs:68` `a_member_the_request_supplied_nothing_for_is_refused_in_this_endpoint_voice` and `:478` `one_classification_of_an_absent_member_decides_every_wording_path` pin the same sentence, all through the service seam rather than through the handler branch.

## Steps to Reproduce

1. Read `src/ops/get_revocation_status.rs:279-291`: the handler refuses an EMPTY `certificate_hashes` with `crate::service::missing_list_member_constraint(CERTIFICATE_HASHES_QUERY)`, and its comment says this covers "a request that supplies the parameter but no element in it".
2. Read `src/service.rs:241-257` and `:333-344`: for the ABSENT-parameter form the route never matches (all five members are `@required` + `@httpQuery`), so `override_routing_error` + `missing_member_refusal` already answer with that identical sentence before any handler runs.
3. Read `vendor/smithy-schema-server/src/http_binding.rs:104-110` and `:277-288`: a supplied query name is always recorded (a pair with no `=` binds the empty value) and the list member is skipped only when the name is absent — so `input.certificate_hashes` is never an empty `Vec` for a request that reached `handle`.
4. Send `GET /revocations?...&certificateHashes=` (the parameter supplied with no element) to the data-plane endpoint: this model's `CertificateHash` `@length(min: 1)` makes the boundary walk refuse it as an element violation, not with `certificateHashes must not be null or empty` — exactly as the crate's own test comment states (`tests/all/revocation_status.rs:1299-1302`).
5. Conclude that the handler's `is_empty()` branch is an unreachable second implementation of a rule `src/service.rs` owns: its removal (or the correction of the comment above it) leaves every response and every existing test unchanged.
