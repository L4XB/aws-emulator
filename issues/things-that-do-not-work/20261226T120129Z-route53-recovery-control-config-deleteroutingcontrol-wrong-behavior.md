Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: d9938e28d81aabc1823600147f7ce5afb4cf4963

# SAFETY_RULE_DEPENDENTS' doc names only a control panel, while three deletes state the refusal through it

_Filed: 2026-12-26T12:01:29Z_
_Operation: DeleteRoutingControl | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d9938e28d81aabc1823600147f7ce5afb4cf4963`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` words the dependent refusals of this service once, and each `*_DEPENDENTS` constant's doc names which operations state it through that constant. `ROUTING_CONTROL_DEPENDENTS` correctly enumerates its two users ("a cluster or a control panel"). `SAFETY_RULE_DEPENDENTS`, sitting three lines below it, names only ONE — "a control panel" — yet THREE deletes of this crate build their refusal from it: `DeleteControlPanel`, `DeleteCluster` and `DeleteRoutingControl`. Each of those two omitted handlers states, in its own comment, that it is deliberately stating the SAME shared sentence, so the constant's doc is the one place that disagrees with where the constant is used. A reader of `state.rs` who takes the doc at its word will conclude the safety-rule dependent refusal belongs to the control panel alone, and will not look for the cluster's and the routing control's uses of it when that sentence changes.

## Evidence

The constant and its doc, next to the sibling whose doc enumerates both of ITS users:

  services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs:1635-1639
    /// The dependents a cluster or a control panel cannot be deleted while it still owns.
    pub const ROUTING_CONTROL_DEPENDENTS: &str = "Routing Controls";

    /// The dependents a control panel cannot be deleted while it still owns.
    pub const SAFETY_RULE_DEPENDENTS: &str = "Safety Rules";

The three callers of that one constant:

  src/ops/delete_control_panel.rs:217-224
    // The safety rules scoped to the panel are dependents of it too, so the same rule
    // holds for them.
    if guard.safety_rule_count(&input.control_panel_arn) > 0 {
        ... crate::state::SAFETY_RULE_DEPENDENTS,

  src/ops/delete_cluster.rs:229-239
    // The safety rules scoped to the cluster's control panels are dependents of the
    // cluster too, so the same rule holds for them ... The refusal is the one its sibling
    // delete states for a panel that still holds rules.
    if guard.safety_rules_under_cluster(&input.cluster_arn) > 0 {
        ... crate::state::SAFETY_RULE_DEPENDENTS,

  src/ops/delete_routing_control.rs:187-196
    // A routing control a safety rule names ... is only removable once the
    // rule is: stated the way the cluster and the control panel state the same
    // refusal ...
    if guard.safety_rules_reference(&input.routing_control_arn) {
        ... crate::state::SAFETY_RULE_DEPENDENTS,

Both omitted handlers say in their own comments that they state "the same refusal" as the control panel, so the three uses are intended; only state.rs:1638's census of them is short. Coverage: `tests/all/rejection_error_classes.rs` exercises the `Cannot delete a <Resource> with <dependents>.` sentence (its helper `cannot_delete` at rejection_error_classes.rs:115-117) across the delete surface, so the behaviour under all three callers is pinned while the constant's doc is not.

## Steps to Reproduce

1. Open services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs and read lines 1631-1639 — three dependent constants, each documented with the operations that state it.
2. Note ROUTING_CONTROL_DEPENDENTS (state.rs:1635) names two operations: "a cluster or a control panel".
3. Note SAFETY_RULE_DEPENDENTS (state.rs:1638) names one: "a control panel".
4. grep the crate for SAFETY_RULE_DEPENDENTS: it resolves in src/ops/delete_control_panel.rs:224, src/ops/delete_cluster.rs:239 and src/ops/delete_routing_control.rs:196 — three operations, two of which the doc omits.
