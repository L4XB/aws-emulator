Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: 5ca2aadffc6962f684448388cd41cc4fb67a01a8

# The automatic account association writes a membership without moving the group's LastModifiedTime or freezing a generation, although its own doc states a listing answers for an automatic member exactly as for a requested one

_Filed: 2026-12-10T17:39:43Z_
_Operation: AssociateAccounts | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `5ca2aadffc6962f684448388cd41cc4fb67a01a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A billing group's membership can be written by two paths in this crate, and the two disagree about what that write does to the group record.

`AssociateAccounts` (and its twin `DisassociateAccounts`) treat a membership write as a modification of the group: they advance `BillingGroupRecord::last_modified_time_millis` and store the record through `put_billing_group`, which freezes the generation the write supersedes.

The automatic path — `associate_accounts_that_joined_the_family`, settled in front of every payer-gated operation by `crate::state::settle_automatic_account_associations` — writes the SAME membership through the SAME `associate_account` helper, but deliberately leaves `last_modified_time_millis` and the generation history alone.

Its own doc comment states the rule it then breaks: it claims "a size, a listing, an exclusivity refusal and a `DisassociateAccounts` all answer for an automatic member exactly as they do for one a request named", and in the very next sentence says `LastModifiedTime` does not move. A listing does NOT answer the same: `ListBillingGroups` projects `last_modified_time: version.last_modified_time_millis`, so a group whose `Size` grew because `AccountGrouping.AutoAssociate` took in a newly joined account reports an unchanged `LastModifiedTime`, while the identical membership added by `AssociateAccounts` reports a moved one and consumes one of the group's kept generations.

The reason the automatic path gives for not moving it ("no generation carries a group's membership") is equally true of `AssociateAccounts`: `BillingGroupRecord::holds_same_members_as` — the crate's one answer to "did this write change the group" — does not compare `linked_account_ids`. So one of the two membership writers is wrong, and a client cannot tell from the response which kind of write produced the membership it sees.

## Evidence

The stated rule, in the state module that owns the automatic association — services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state/auto_association.rs:52-57:

```
    /// The membership is the one every other writer records
    /// ([`Self::associate_account`] beside the group's own account list), so a size, a
    /// listing, an exclusivity refusal and a `DisassociateAccounts` all answer for an
    /// automatic member exactly as they do for one a request named. Neither the group's
    /// generations nor its `LastModifiedTime` move: no generation carries a group's
    /// membership ([`BillingGroupVersion`]), and nothing a caller asked for changed.
```

and the code under it, which writes only the membership — src/state/auto_association.rs:100-104:

```
            // The membership is recorded whole by one write — the account's side and the
            // electing group's own roster of the accounts it holds — so an automatic
            // member is written exactly the way a requested one is ([`Self::associate_account`]).
            self.associate_account(&account_id, &group_arn);
            associated.push(account_id);
```

The other side — the caller-driven writer of the SAME index does move the instant and freeze a generation; src/ops/associate_accounts.rs:266-280:

```
        // The write goes through the state method that keeps the generation it
        // supersedes, because moving `LastModifiedTime` moves the billing period the
        // group's current generation is in force FROM: a read scoped to a period the
        // previous generation held must still report the group as it stood then
        // (`crate::state::...::put_billing_group`).
        ...
        if !to_add.is_empty() {
            if let Some(mut updated) = state.billing_groups.get(&group_arn).cloned() {
                updated.last_modified_time_millis = crate::state::now_millis();
                state.put_billing_group(updated);
            }
        }
```

and the same in src/ops/disassociate_accounts.rs:257-262.

Where the divergence becomes observable — src/ops/list_billing_groups.rs:229:

```
        last_modified_time: version.last_modified_time_millis,
```

The reason the automatic path cites applies to `AssociateAccounts` too: `linked_account_ids` is not among the members a generation carries — src/state.rs:1844-1850:

```
    pub fn holds_same_members_as(&self, other: &Self) -> bool {
        self.name == other.name
            && self.description == other.description
            && self.pricing_plan_arn == other.pricing_plan_arn
            && self.status() == other.status()
            && self.auto_associate == other.auto_associate
    }
```

Test coverage: `tests/all/auto_associate_new_family_accounts.rs`, `tests/all/auto_associate_billing_group_cap.rs`, `tests/all/membership_writes_keep_superseded_generations.rs` and `tests/all/associate_accounts_generation_history.rs` exercise both writers; `grep -rn 'LastModifiedTime' tests/all/auto_associate_new_family_accounts.rs` matches nothing, so no test pins the automatic path's timestamp behaviour either way.

## Steps to Reproduce

1. Register this service plus the Organizations service on one shared engine, and record an organization whose management account is the emulator's account, with linked accounts A and C.
2. CreateBillingGroup with `AccountGrouping: { LinkedAccountIds: [A], AutoAssociate: true }`, `PrimaryAccountId: A` and a valid `ComputationPreference.PricingPlanArn` -> billing group G.
3. ListBillingGroups and record G's `Size` and `LastModifiedTime` as S0 / T0.
4. Add a NEW account B to the Organizations store's `accounts` roster (an account joining the consolidated billing family outside this API).
5. Call any payer-gated operation (e.g. ListBillingGroups again): `settle_automatic_account_associations` associates B with G. Observe `Size` = S0 + 1 while `LastModifiedTime` is still T0, and no generation was frozen.
6. Now call AssociateAccounts with `Arn = G`, `AccountIds = [C]`, then ListBillingGroups again: `Size` = S0 + 2 and `LastModifiedTime` has moved to T1 > T0, and `put_billing_group` froze a generation.
7. The same kind of membership write — one automatic, one requested — is reported two different ways, contradicting `auto_association.rs`'s own "a listing ... answer[s] for an automatic member exactly as they do for one a request named".
