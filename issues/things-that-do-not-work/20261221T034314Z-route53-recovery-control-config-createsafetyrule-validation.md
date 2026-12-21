Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: e4b004713a9f71db047c4e3012e57e5a9a25097b

# CreateSafetyRule stores RuleConfig$Type without the enumerated-set gate this crate states its handlers own for NetworkType

_Filed: 2026-12-21T03:43:14Z_
_Operation: CreateSafetyRule | Class: validation_

> _Note: this issue was identified against the code base at commit `e4b004713a9f71db047c4e3012e57e5a9a25097b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one rule about enumerated INPUT members: the handler decides them itself, in one shared place, even though the request-body validator ahead of it already refuses an out-of-set value. `crate::state::network_type_refusal` is that place, and both cluster writers call it before storing `NetworkType`.

`CreateSafetyRule` is the only other operation of this model whose body carries an enumerated member — `NewAssertionRule$RuleConfig$Type` / `NewGatingRule$RuleConfig$Type`, of type `RuleType` — and it applies no such gate: the handler takes `rule.rule_config` straight off the request and writes it into `SafetyRuleRecord.rule_config`, so the value a later `DescribeSafetyRule`/`ListSafetyRules` projects is whatever the request sent. The crate even generated the set to decide it against, `crate::ops::types::RULE_TYPE_VALUES`, and nothing under `src/` reads that constant (grep for `RULE_TYPE_VALUES` matches only its own definition and the test suite's independently-declared copy), while the sibling constant `NETWORK_TYPE_VALUES` is read by `network_type_refusal`.

The divergence is in which layer owns the decision, not in what a caller sees today: the front door refuses an out-of-set `RuleType` before the handler runs (pinned by `tests/all/body_enum_refusals.rs`). That is exactly what `network_type_refusal`'s own doc says of its own class, and the crate keeps the handler check anyway — so the same reason cannot justify this one handler skipping it. Hence LOW: no behavioural impact, but one stated rule applied to one of the two input enums and silently dropped for the other, with an unused constant left behind as the evidence.

## Evidence

The rule the crate states, `src/state.rs:1631-1634` (doc of `network_type_refusal`):
```
/// A caller does not normally see it: the request-body validator ahead of these operations
/// refuses a value outside an enumerated type's set with its own `BadRequestException`
/// (400) before a handler runs. It is the handlers' own decision about an input they must
/// not store, which is why it is worded, and decided, in one place.
```
and the gate it words, `src/state.rs:1635-1642`:
```
pub fn network_type_refusal(network_type: &str) -> Option<String> {
    (!NETWORK_TYPE_VALUES.contains(&network_type)).then(|| {
        format!(
            "NetworkType must be one of {}, got \"{network_type}\"",
            NETWORK_TYPE_VALUES.join(", ")
        )
    })
}
```

The two handlers that apply it — `src/ops/create_cluster.rs:202-210`:
```
        // Only a value the model declares names a network a cluster can be created on; the
        // set and the sentence are the ones `UpdateCluster` decides the same member
        // against ([`crate::state::network_type_refusal`]).
        if let Some(message) = crate::state::network_type_refusal(&network_type) {
```
and `src/ops/update_cluster.rs:190-199`:
```
        // `NetworkType` is a modelled enum, so only a value the model declares names a
        // network a cluster can be moved to — the same set, and the same sentence, the
        // create decides the member against
        // ([`crate::state::network_type_refusal`]).
        if let Some(message) = crate::state::network_type_refusal(&input.network_type) {
```

The handler that skips it for the crate's other input enum — `src/ops/create_safety_rule.rs:279-281`:
```
        // The rule configuration is stored as the request sends it: the threshold is how
        // many of the rule's controls must be set, which the DATA plane evaluates, so the
        // control plane does not couple it to how many controls the rule names.
```
and the write it leads to, `src/ops/create_safety_rule.rs:374-387`:
```
        guard.safety_rules.insert(
            safety_rule_arn.clone(),
            crate::state::SafetyRuleRecord {
...
                rule_config,
```
where `rule_config` is the request's `NewAssertionRule$RuleConfig` / `NewGatingRule$RuleConfig` taken verbatim at `src/ops/create_safety_rule.rs:236-256`.

The set that exists for it and is never read by any handler — `src/ops/types/shared_types.rs:748-753`:
```
/// The values `NetworkType` accepts on the wire.
pub const NETWORK_TYPE_VALUES: &[&str] = &["DUALSTACK", "IPV4"];


/// The values `RuleType` accepts on the wire.
pub const RULE_TYPE_VALUES: &[&str] = &["AND", "ATLEAST", "OR"];
```
(`grep -r RULE_TYPE_VALUES` in this crate matches only that definition and `tests/all/body_enum_refusals.rs:33`, the suite's own independently-declared copy.)

The model member this concerns — `smithy_query(query="shape",shape="RuleConfig")`:
```
"Type": {"target": "RuleType", "clientOptional": true, "required": true, "type": "enum", "doc": "<p>A rule can be one of the following: ATLEAST, AND, or OR.</p>"}
```

Test coverage: `tests/all/body_enum_refusals.rs:139-156` pins the FRONT DOOR's refusal of an out-of-set `RuleType` on `POST /safetyrule` (cases "a RuleType of no declared spelling, nested in a safety rule" and "a declared RuleType in the wrong case, nested in a safety rule"); `src/state.rs:1924-1951` (`the_network_type_gate_admits_the_declared_set_and_states_one_refusal`) pins the handler-level gate for `NetworkType`. No test pins a handler-level gate for `RuleType`, and no comment in the crate says this operation deliberately leaves the class to the door.

## Steps to Reproduce

1. Read `src/state.rs:1631-1642`: the crate words one enumerated-input gate and states that it is "the handlers' own decision about an input they must not store", precisely BECAUSE the front door already refuses such a value.
2. Read `src/ops/create_cluster.rs:205` and `src/ops/update_cluster.rs:194`: both cluster writers call `crate::state::network_type_refusal` before storing `NetworkType`.
3. Run `smithy_query(query="operation",operation="CreateSafetyRule")` and `smithy_query(query="shape",shape="RuleConfig")`: `RuleConfig$Type` targets the enumerated `RuleType`, and it is the only other enumerated member any input of this model carries.
4. Read `src/ops/create_safety_rule.rs:236-256` and `:374-387`: the handler destructures `rule.rule_config` and writes it into the stored record with no check of `r#type` against the declared set.
5. Grep the crate for `RULE_TYPE_VALUES`: the constant generated for exactly this decision (`src/ops/types/shared_types.rs:753`) is read by no handler, while its sibling `NETWORK_TYPE_VALUES` (line 749) is read by `network_type_refusal`.
