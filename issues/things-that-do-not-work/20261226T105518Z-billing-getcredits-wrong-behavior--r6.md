Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: 0d9bd8f45000f3c5951a60cfeaa4f4a0efef659a

# The credit-read scope rule is stated absolutely in three places ("reported to nobody") while the code and the suite's own row report an out-of-family account's credits

_Filed: 2026-12-26T10:55:18Z_
_Operation: GetCredits | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0d9bd8f45000f3c5951a60cfeaa4f4a0efef659a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states, in three places, that a credit owned by an account outside the caller's consolidated billing family is never reported by `GetCredits`. The code states the opposite for the un-widened branch: when `payerAccountFlag` is false or omitted (or the caller is not the family's management account), `credits_for_period` selects purely on `credit.account_id == account_id` — the account the REQUEST names — with no family-membership test at all, so naming an account the store holds no family record for reports that account's credits.

The behaviour itself is what the model asks for (`payerAccountFlag`: "When false or omitted, returns only credits for the specified accountId"), and the crate's own suite pins it with a dedicated row. So the defect is the stated rule, not the selection: the doc of `credits_for_period` — the function the rule is written on — asserts a scope that function does not apply, and the test module's own rule paragraph is contradicted by a row in the very table under it. A maintainer adding another credit read off this helper, or a fixer reading the helper's doc, is told the store's reads are family-scoped when only the WIDENED branch is.

This must NOT be fixed by family-scoping the narrow branch: that would contradict the quoted `payerAccountFlag` sentence and break the pinned row `"paying caller, an account outside the family, flag omitted" => ["23"]`. What is wrong is that three sentences state an absolute rule where the rule holds for the widening only.

## Evidence

The rule, stated on the very function that breaks it — services/service-com-amazonaws-billing-awsbilling/src/state.rs:1995-2005 (doc of `credits_for_period`):
```
    /// `account_id` selects the owning account. `family_payer` widens the
    /// selection: `Some(payer)` reports the credits of every account whose bill
    /// `payer` pays — its own, and those of the MEMBERS of the consolidated
    /// billing family it is the management account of — through
    /// [`Self::history_covers_billed_account`], the family traversal every
    /// billing history in this service reads by, so a credit owned by an
    /// account OUTSIDE the family belongs to no answer.
```
and the branch under it that applies no family test — services/service-com-amazonaws-billing-awsbilling/src/state.rs:2015-2020:
```
        self.credits
            .values()
            .filter(|credit| match family_payer {
                Some(payer) => self.history_covers_billed_account(payer, &credit.account_id),
                None => credit.account_id == account_id,
            })
```

The same absolute claim in the handler — services/service-com-amazonaws-billing-awsbilling/src/ops/get_credits.rs:241-244:
```
        // it `accountId` names, and is inert for any other caller. The widening
        // reaches the FAMILY — the accounts whose bills that caller pays — and no
        // further, so a credit owned by an account outside it is reported to
        // nobody.
```

The suite's own stated rule — services/service-com-amazonaws-billing-awsbilling/tests/all/credits.rs:596:
```
//! A credit
/// owned by an account the store holds no family record for is reported to nobody.
```
(the sentence closing the doc paragraph at credits.rs:591-596)

…contradicted by a row of the table that paragraph documents — services/service-com-amazonaws-billing-awsbilling/tests/all/credits.rs:677-684:
```
        FamilyCase {
            case: "paying caller, an account outside the family, flag omitted",
            payer_account_id: ACCOUNT_ID,
            family_members: &[LINKED_ACCOUNT_ID],
            account_id: UNKNOWN_ACCOUNT_ID,
            flag: None,
            expected: vec!["23"],
        },
```
where credit "23" is seeded as `credit("23", UNKNOWN_ACCOUNT_ID)` (credits.rs:734) and `family_members` holds only `LINKED_ACCOUNT_ID`, so the store holds no family record for `UNKNOWN_ACCOUNT_ID` — yet the row requires its credit to be reported.

What the model actually asks for, and which the code (and that row) satisfy — smithy_query(query="doc", shape="GetCreditsRequest", member="payerAccountFlag"):
```
When true and the caller is the management account, the response aggregates credits across the entire consolidated billing family. When false or omitted, returns only credits for the specified accountId.
```

Test coverage: tests/all/credits.rs::payer_account_flag_aggregates_the_whole_billing_family_for_the_paying_caller (credits.rs:603) is the test holding both the contradicted sentence and the contradicting row; no other test asserts the absolute form of the rule.

## Steps to Reproduce

1. Read the doc of `credits_for_period` at services/service-com-amazonaws-billing-awsbilling/src/state.rs:1995-2005 and note the closing claim "so a credit owned by an account OUTSIDE the family belongs to no answer".
2. Read the match under it at state.rs:2017-2020 and note that the `None` arm tests only `credit.account_id == account_id` — no family-membership call, unlike the `Some(payer)` arm's `history_covers_billed_account`.
3. Read services/service-com-amazonaws-billing-awsbilling/src/ops/get_credits.rs:241-244 and note the same absolute claim ("reported to nobody") made of both branches.
4. Read tests/all/credits.rs:591-596 and note the unqualified sentence "A credit owned by an account the store holds no family record for is reported to nobody".
5. Read the row at tests/all/credits.rs:677-684 in the table that paragraph documents: `account_id: UNKNOWN_ACCOUNT_ID`, `flag: None`, `expected: vec!["23"]`, with credit "23" seeded for `UNKNOWN_ACCOUNT_ID` (credits.rs:734) and the family seeded as `&[LINKED_ACCOUNT_ID]` only — the credit of a non-member IS reported, contradicting the sentence above it.
6. Confirm the behaviour is the modelled one with smithy_query(query="doc", shape="GetCreditsRequest", member="payerAccountFlag") — "When false or omitted, returns only credits for the specified accountId" — so the three absolute sentences, not the selection, are what has to change.
