Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: 1629d1acb69041c58a010693cb52d5fe76552c5e

# The ClientToken fingerprint joins Tags with unescaped "=" and ",", so a replay with DIFFERENT parameters is served as a retry

_Filed: 2026-12-11T03:16:11Z_
_Operation: CreateCluster | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1629d1acb69041c58a010693cb52d5fe76552c5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every create in this crate decides what a repeated `ClientToken` means by comparing a STRING fingerprint of the request: equal fingerprint -> `TokenOutcome::Replay` (answer with the first resource), different fingerprint -> `TokenOutcome::Mismatch` (refuse). `CreateCluster` builds that fingerprint by joining `ClusterName`, `NetworkType` and `crate::state::tags_fingerprint(..)` with `|`, and `tags_fingerprint` builds the tag part by joining each pair as `key=value` and the pairs with `,` — with no escaping of either delimiter.

The model lets a tag carry both delimiters: the `Tags` map's KEY targets the unconstrained `__string`, and its VALUE targets `__stringMin0Max256PatternS` whose pattern `^\S+$` admits `=` and `,` (neither is whitespace). So two requests with DIFFERENT `Tags` fingerprint identically — `{"a": "b,c=d"}` and `{"a":"b","c":"d"}` both render `a=b,c=d`, and `{"a=b":"c"}` and `{"a":"b=c"}` both render `a=b=c`.

When the second such request carries the same `ClientToken`, `token_outcome` reports `Replay` and the handler answers 200 with the FIRST cluster, whose tag set is not the one this request asked for: the request's `Tags` are silently dropped and the caller gets a success that claims its call was the same call. The crate's own rule for that input is the opposite — the comment above the fingerprint says "a replay with different parameters is refused" — so the ambiguity turns a modelled refusal (`ConflictException`, 409) into a wrong success.

The same unescaped-join flaw sits in the sibling create fingerprints built from the same helper: `CreateControlPanel` (`"{cluster_arn}|{control_panel_name}|{tags}"`) and `CreateSafetyRule`, whose name members admit `|` because the applied body class (`src/service.rs:138`) excludes only `;'\s<>&"`.

## Evidence

The rule the code breaks — `src/ops/create_cluster.rs:224-230`:
```
        // The request this `ClientToken` stands for, so a replay of the SAME request
        // returns the first cluster and a replay with different parameters is refused.
        let fingerprint = format!(
            "{}|{network_type}|{}",
            input.cluster_name,
            crate::state::tags_fingerprint(input.tags.as_ref())
        );
```

The ambiguous rendering — `src/state.rs:1560-1571`:
```
/// A request's `Tags` map as a deterministic string, for an idempotency fingerprint.
pub fn tags_fingerprint(tags: Option<&std::collections::HashMap<String, String>>) -> String {
    let mut pairs: Vec<(&str, &str)> = tags
        .map(|t| t.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect())
        .unwrap_or_default();
    pairs.sort_unstable();
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(",")
}
```
(`=` and `,` are emitted as separators and are never escaped in the key or the value.)

What an equal fingerprint then means — `src/state.rs:907-922`:
```
        match self.idempotency.get(&token_key(operation, token)) {
            None => TokenOutcome::Fresh,
            Some(record) if record.fingerprint == fingerprint => {
                TokenOutcome::Replay(record.arn.clone())
            }
            Some(_) => TokenOutcome::Mismatch,
        }
```
and the arm it lands in — `src/ops/create_cluster.rs:233-240`:
```
        match guard.token_outcome(Self::NAME, input.client_token.as_deref(), &fingerprint) {
            crate::state::TokenOutcome::Replay(arn) => {
                if let Some(record) = guard.clusters.get(&arn) {
                    return Ok(CreateClusterOutput {
                        cluster: Some(record.to_cluster(endpoint_base.as_str())),
                    });
                }
            }
```

That the delimiters are model-allowed inside a tag — `smithy_query(query="shape",shape="__mapOf__stringMin0Max256PatternS")`:
```
"__mapOf__stringMin0Max256PatternS": {"type": "map", "key": "__string",
  "value": {"target": "__stringMin0Max256PatternS", "length": {"min": 0, "max": 256}, "pattern": "^\\S+$"}}
```

Test coverage of the rule, which does not reach this input — `tests/all/recovery_control_lifecycle.rs:539-578`:
```
/// A replayed `ClientToken` returns the resource the first call created; a token
/// replayed with different parameters is refused; two different tokens are two
/// resources.
...
    // Same token, different parameters: not a retry of the same request.
    let (status, body) = call(
        &router,
        "POST",
        "/cluster",
        Some(json!({ "ClusterName": "idem-other", "ClientToken": "token-a" })),
    )
    .await;
    assert_eq!(
        status, 409,
```
The only "different parameters" row is a different `ClusterName`; no test varies `Tags` under a reused token, so the collision is pinned by nothing.

## Steps to Reproduce

1. POST /cluster with `{"ClusterName":"c","ClientToken":"t","Tags":{"a":"b,c=d"}}` -> 200; note the `ClusterArn`. Its fingerprint is `c|IPV4|a=b,c=d`.
2. POST /cluster again with the SAME token but different tags: `{"ClusterName":"c","ClientToken":"t","Tags":{"a":"b","c":"d"}}`. `tags_fingerprint` renders the sorted pairs as `a=b,c=d`, so the fingerprint is again `c|IPV4|a=b,c=d`.
3. Observed: 200 with the ClusterArn created in step 1. Expected, per the comment at src/ops/create_cluster.rs:224-225 and the 409 row pinned in tests/all/recovery_control_lifecycle.rs:562-578: `ConflictException` (409) "ClientToken was already used for a CreateCluster request with different parameters".
4. GET /tags/<that ClusterArn> -> `{"a":"b,c=d"}`: the second request's two tags were never stored, and the caller was told its call had already succeeded.
5. The same collision with keys instead of values: `{"a=b":"c"}` and `{"a":"b=c"}` both render `a=b=c` (the map key targets the unconstrained `__string`, so `=` is allowed in a key).
6. Same flaw on the sibling creates: POST /controlpanel with `{"ClusterArn":A,"ControlPanelName":"x|k=v","ClientToken":"t2"}` and then `{"ClusterArn":A,"ControlPanelName":"x","ClientToken":"t2","Tags":{"k":"v|"}}` both render `A|x|k=v|`.
