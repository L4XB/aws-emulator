Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: d9938e28d81aabc1823600147f7ce5afb4cf4963

# The refusal-class suite announces "Four rules" and then lists eight

_Filed: 2026-12-26T12:01:29Z_
_Operation: CreateControlPanel | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d9938e28d81aabc1823600147f7ce5afb4cf4963`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/rejection_error_classes.rs` is the crate's statement of which error class this service answers each refused create or delete with, and its module header opens by counting the rules it pins: "Four rules, each asserted over a table that spans what it generalises over". The bulleted list immediately under that sentence holds EIGHT semicolon-separated items, each a distinct rule over a distinct refusal class (the cluster-name label rule, the referenced-parent 400, the name-taken/dependent 400, the body-validator @pattern/@length refusal, the ARN syntax refusal, the <type>/<id> path reading, the ARN kind gate, and the per-kind quota class). The count and the list cannot both be right, so the one place that tells a reader how much of the refusal surface this suite covers understates it by half: a maintainer adding or removing a rule has no reliable census to check against, and a reviewer reading "Four rules" cannot tell which four of the eight the file is claiming to own.

## Evidence

The count, and the list under it, from the same header:

  services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/tests/all/rejection_error_classes.rs:5-6
    //! Four rules, each asserted over a table that spans what it generalises over rather
    //! than the one request that exposed it:

  ...followed by eight items (rejection_error_classes.rs:8-38):
    //! * a cluster name is a LABEL, not an identity ...;
    //! * a create that only REFERENCES a resource (the parent it attaches to) is refused on
    //!   its input with `ValidationException` (400) ...;
    //! * a name already taken inside the parent that scopes it, and a delete of a resource
    //!   that still owns dependents, are refusals of the request's input too — 400, not a
    //!   transient 409 a retry could win;
    //! * a value that breaks the `@pattern` or `@length` declared on a BODY member never
    //!   reaches the operation ...;
    //! * a caller-supplied resource ARN is read for its SYNTAX before anything resolves it ...;
    //! * a well-formed ARN's resource path is a run of `<type>/<id>` pairs ...;
    //! * that kind gate applies to every ARN member of this service that names one kind of
    //!   resource ...;
    //! * a create refused because the per-kind store that would hold the new resource is at its
    //!   ceiling ... `ServiceQuotaExceededException` (402) — and not as invalid input.

For contrast, the crate's other counted census holds: src/state.rs:11 says "Three values are DERIVED rather than stored" and then lists exactly three (`Status`, `ControlPanel$RoutingControlCount`, `Cluster$ClusterEndpoints`, state.rs:12-25). Coverage: the eight rules are each exercised by their own table in the same file (e.g. the referenced-parent rows at rejection_error_classes.rs:267 "Rows span the two creates that take a parent", the regex rows at :743, the kind-gate rows at :1321, the quota rows at :1583), so every listed rule really is asserted — only the count is wrong.

## Steps to Reproduce

1. Open services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/tests/all/rejection_error_classes.rs and read the module header, lines 1-38.
2. Read line 5: "Four rules, each asserted over a table that spans what it generalises over".
3. Count the `//! *` bullets that follow, lines 8 through 38: there are eight.
4. Compare with src/state.rs:11-25, where the same kind of counted census ("Three values are DERIVED rather than stored") is followed by exactly three items.
