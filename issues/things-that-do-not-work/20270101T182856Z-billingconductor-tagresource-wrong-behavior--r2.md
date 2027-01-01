Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: f9b5ed0834c703ca11a00f76fe5c3017dbfe9c20

# The automatic billing-group settle is gated on `payer_gated`, so the three tagging operations skip it — contradicting both settle modules' "ahead of every operation this service serves" and the only justification service.rs gives for the skip

_Filed: 2027-01-01T18:28:56Z_
_Operation: TagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f9b5ed0834c703ca11a00f76fe5c3017dbfe9c20`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service.rs` runs this service's two "settle" rules — the automatic account associations a newly joined family account makes due, and the indirect billing transfer billing groups an enabled preference makes due — only when the operation about to run is payer-account-gated. The three operations of `PAYER_UNGATED_OPERATIONS` (`ListTagsForResource`, `TagResource`, `UntagResource`) therefore run with NEITHER settle applied.

Two crate-internal contradictions follow from that one `if`:

1. Both state modules that own those rules state they are settled ahead of EVERY operation the service serves. `src/state/transfer_billing_groups.rs:20-25` says the transfer billing groups are "SETTLED — observed and materialised — ahead of every operation this service serves, through [`settle_automatic_transfer_billing_groups`]", and `src/state/auto_association.rs:16-19` says the same of the account associations. `src/service.rs:515-518` runs neither for three of the service's thirty-four operations.

2. The only justification `service.rs` gives for the skip is about MEMBERSHIPS, and it is written above the account-association settle alone: "the operations it does not gate are the tagging surface, which addresses a resource by ARN and reads no membership at all" (`src/service.rs:500-502`). That reason does not cover the SECOND settle, which creates whole billing groups rather than memberships — and the tagging surface is a reader of a billing group: its one ARN→tag-map dispatch resolves a `billinggroup` ARN against `state.billing_groups` (`src/state.rs:3196-3201`), the very map `create_due_transfer_billing_groups` inserts those groups into (`src/state/transfer_billing_groups.rs:203`). `src/state/transfer_billing_groups.rs:9-12` even enumerates the readers that must answer "from the records this module writes rather than from a rule of its own".

Consequence: a billing group an enabled auto-billing-transfer-billing-group-creation preference owes an account that joined the consolidated billing family AFTER the preference was set exists only once some payer-gated operation has run. Until then `TagResource` / `ListTagsForResource` / `UntagResource` on that group's ARN answer the tagging surface's not-found (`NotFoundException`, HTTP 404, "Resource was not found" — `src/state/tagging.rs:111-119`, reached from `src/ops/tag_resource.rs:221-223`), while any payer-gated read of the same group (e.g. `ListBillingGroups`) settles first and reports it. The two doors onto the same group disagree, which is exactly what `transfer_billing_groups.rs` says this module exists to prevent.

The fix is to make the code and the three statements agree: either run `settle_automatic_transfer_billing_groups` for the ungated tagging operations too (the tagging surface does read `billing_groups`), or narrow the two module headers so they no longer claim "every operation this service serves" and extend the `service.rs` comment so its stated reason covers the group-creating settle as well as the membership one.

## Evidence

The gate, which runs BOTH settles only for a payer-gated operation — `services/service-com-amazonaws-billingconductor-awsbillingconductor/src/service.rs:515-518`:
```
            if self.payer_gated {
                crate::state::settle_automatic_account_associations(&*self.engine);
                crate::state::settle_automatic_transfer_billing_groups(&*self.engine);
            }
```

The operations that skip it — `src/service.rs:186-187`:
```
pub const PAYER_UNGATED_OPERATIONS: &[&str] =
    &["ListTagsForResource", "TagResource", "UntagResource"];
```

The only justification given for the skip, written above the FIRST settle and speaking only of memberships — `src/service.rs:498-502`:
```
            // established that this caller IS the payer account, so nothing a caller this
            // control plane is closed to asks for reaches it; the operations it does not
            // gate are the tagging surface, which addresses a resource by ARN and reads no
            // membership at all ([`PAYER_UNGATED_OPERATIONS`]).
```

The rule the second settle states about itself — `src/state/transfer_billing_groups.rs:20-25`:
```
//! therefore owed from the instant the account joined the family, whether or not anybody
//! calls: it is SETTLED — observed and materialised — ahead of every operation this
//! service serves, through [`settle_automatic_transfer_billing_groups`], exactly as the
//! sibling preference `AccountGrouping.AutoAssociate` is
//! ([`super::settle_automatic_account_associations`]), so the answer is the same whichever
//! operation looks first.
```
and the readers it says must answer from its records — `src/state/transfer_billing_groups.rs:9-12`:
```
//! One concern, so the rule is decided in ONE place — beside the roster observation and
//! the preference it is decided from — and every reader of a billing group (the listing,
//! its type, its size, the account listing, a delete) answers from the records this
//! module writes rather than from a rule of its own.
```

The same claim on the first settle — `src/state/auto_association.rs:16-19`:
```
//! instant it happens, whether or not anybody calls: it is therefore SETTLED — observed and
//! materialised — ahead of every operation this service serves, through
//! [`settle_automatic_account_associations`], and the answer is the same whichever
//! operation looks first.
```

The tagging surface IS a reader of `billing_groups` — `src/state.rs:3195-3201` (`resource_tags_of!`, the one dispatch both halves of the tagging surface share):
```
    ($state:expr, $arn:expr, $get:ident $(, $mutability:tt)?) => {{
        let resource = parse_taggable_arn($arn)?;
        match resource.kind {
            TaggableResourceKind::BillingGroup => $state
                .billing_groups
                .$get(&resource.arn)
                .map(|record| & $($mutability)? record.tags),
```
and the settle writes into that same map — `src/state/transfer_billing_groups.rs:203-204`:
```
                self.billing_groups.insert(arn.clone(), record);
                self.billing_group_names.insert(name, arn.clone());
```

The answer a tagging call gets for a group the skipped settle has not yet created — `src/ops/tag_resource.rs:221-223` into `src/state/tagging.rs:111-128`:
```
        let Some(stored) = state.resource_tags_mut(&addressed.arn) else {
            return Err(crate::state::tagging_not_found());
        };
```
```
pub const TAGGING_NOT_FOUND_CODE: &str = "NotFoundException";
...
pub const TAGGING_NOT_FOUND_MESSAGE: &str = "Resource was not found";
```

Test coverage of the two sides: `tests/all/auto_associate_new_family_accounts.rs`, `tests/all/auto_associate_billing_group_cap.rs`, `tests/all/billing_transfer_preference.rs` and `tests/all/billing_transfer_identity.rs` exercise the settles only through payer-gated operations; `tests/all/tagging_surface.rs`, `tests/all/custom_line_item_tag_lifecycle.rs` and `tests/all/aws_managed_pricing_plan_tagging.rs` exercise the tagging surface without any settle-owed group, so neither side's suite reaches the divergence.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state/transfer_billing_groups.rs:20-25`: the indirect billing transfer billing groups are stated to be settled "ahead of every operation this service serves", and `src/state/auto_association.rs:16-19` states the same of the automatic account associations.
2. Read `src/service.rs:515-518`: both settles run only inside `if self.payer_gated { ... }`.
3. Read `src/service.rs:186-187`: `PAYER_UNGATED_OPERATIONS` is `["ListTagsForResource", "TagResource", "UntagResource"]`, so for those three `payer_gated` is false and neither settle runs — contradicting step 1 for three of the service's thirty-four operations.
4. Read `src/service.rs:498-502`: the only reason given for the skip is that the tagging surface "addresses a resource by ARN and reads no membership at all". Note it is written above the membership settle, and says nothing about the settle that CREATES billing groups.
5. Read `src/state.rs:3195-3201` (`resource_tags_of!`) beside `src/state/transfer_billing_groups.rs:203-204`: the tagging surface resolves a `billinggroup` ARN against `state.billing_groups`, the exact map `create_due_transfer_billing_groups` inserts the settled groups into — so the tagging surface IS one of the "reader[s] of a billing group" `transfer_billing_groups.rs:9-12` says must answer from this module's records.
6. Trace the divergence: on an engine whose Organizations store records a family and whose billing-conductor store holds an ENABLED preference naming a stored pricing plan, let a new account join the family. A payer-gated read such as `ListBillingGroups` runs the settle first and reports the owed group; `TagResource` / `ListTagsForResource` / `UntagResource` on that same group's ARN run no settle and answer `NotFoundException` 404 "Resource was not found" (`src/ops/tag_resource.rs:221-223`, `src/state/tagging.rs:111-119`).
