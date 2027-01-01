Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: d0e4b7203c3250db636b9b4343a73067b542f581

# The seeded-allocation census claims one allocation per FulfillmentDetails union member, while the crate states (and the handler proves) one of the four can never be produced

_Filed: 2026-12-28T23:59:37Z_
_Operation: GetBenefitAllocation | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d0e4b7203c3250db636b9b4343a73067b542f581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SEEDED_ALLOCATIONS` is the whole input to `GetBenefitAllocation`/`ListBenefitAllocations`, and its doc closes by stating what that set gives the reporting operation: "`GetBenefitAllocation` has one allocation per member of the modelled `FulfillmentDetails` union to report". The modelled union has FOUR members (`DisbursementDetails`, `ConsumableDetails`, `CreditDetails`, `AccessDetails`), and three other places in this same crate state that one of them is unreachable: `AllocationFulfillment`'s own doc ("nothing in this store holds one"), the handler's module header, and the handler's test table. The stored enum has exactly three variants and `fulfillment_detail` has exactly three arms, so no seeded row — and no row of any kind — can ever make `GetBenefitAllocation` report `ConsumableDetails`.

The seed set in fact spans three of the four members: CASH -> `DisbursementDetails` (one row), CREDITS -> `CreditDetails` (two rows), ACCESS -> `AccessDetails` (one row). So the census over-claims the coverage of the one input the allocation reports are computed from: a maintainer reading it believes the union's fourth arm is exercised by a seeded row, when the crate's own design says that arm is unproducible and nothing seeds or tests it. The two docs describing the same fact disagree, exactly as the already-filed `status_conflict_message` census does.

## Evidence

The over-claiming census — services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:703-709 (doc on `SEEDED_ALLOCATIONS`):
    /// `benefit_name` names a row of [`SEEDED_BENEFITS`]. The set deliberately spans every
    /// `FulfillmentType` (`CASH`, `CREDITS`, `ACCESS`, and a benefit carrying two of them,
    /// fulfilled with the second), an allocation inside its term, one already fulfilled, one
    /// whose term closed before state init, an allocation partly issued and one with nothing
    /// issued yet — so a filtered `ListBenefitAllocations` has something to include and
    /// something to exclude whichever filter it is given, and `GetBenefitAllocation` has one
    /// allocation per member of the modelled `FulfillmentDetails` union to report.

The same file, stating the opposite — src/state.rs:959-962 (doc on `AllocationFulfillment`):
    /// The union's fourth member, `ConsumableDetails` ("usage quotas or service limits"), is
    /// produced by no `FulfillmentType` the model declares, so nothing in this store holds one;
    /// a fulfillment type with no record here leaves `FulfillmentDetail` absent rather than
    /// reporting a kind of fulfillment that did not happen.
and the enum under it carries exactly three variants (src/state.rs:963-980): `Disbursement`, `Credits`, `Access`.

The handler agrees with the second doc, not the first — src/ops/get_benefit_allocation.rs:17-20:
    //! (`AccessDetails`). The union's `ConsumableDetails` member is produced by no
    //! `FulfillmentType` the model declares, so no stored allocation carries one — see
    //! [`crate::state::AllocationFulfillment`], which is where those records live.
and `fulfillment_detail` (src/ops/get_benefit_allocation.rs:156-184) matches on the three stored variants only, so `FulfillmentDetails::ConsumableDetails` is constructed nowhere in the crate.

The model's union — `smithy_query(query="shape",shape="FulfillmentDetails")`: members `DisbursementDetails`, `ConsumableDetails`, `CreditDetails`, `AccessDetails` (four).

The seeded rows the census is about — src/state.rs:710-764: four rows with `fulfillment_type` `FULFILLMENT_TYPE_CASH`, `FULFILLMENT_TYPE_CREDITS`, `FULFILLMENT_TYPE_ACCESS`, `FULFILLMENT_TYPE_CREDITS` — three distinct union members.

Test coverage, which states the correct census and drives three members only — tests/all/get_benefit_allocation.rs:87-93:
    /// `AccessDetails` is "service permissions or feature access". The union's fourth member,
    /// `ConsumableDetails`, is produced by no `FulfillmentType` the model declares.
    const DETAIL_MEMBER_BY_TYPE: &[(&str, &str)] = &[
        (FULFILLMENT_TYPE_CASH, "DisbursementDetails"),
        (FULFILLMENT_TYPE_CREDITS, "CreditDetails"),
        (FULFILLMENT_TYPE_ACCESS, "AccessDetails"),
    ];
`rg -i consumable services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/ops` returns only the generated union variant in `src/ops/types/get_benefit_allocation_types.rs:47` — no construction site.

## Steps to Reproduce

1. Open services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:709 and read the census claim: "`GetBenefitAllocation` has one allocation per member of the modelled `FulfillmentDetails` union to report".
2. Run `smithy_query(query="shape",shape="FulfillmentDetails")` and count the union's members: four (`DisbursementDetails`, `ConsumableDetails`, `CreditDetails`, `AccessDetails`).
3. Open src/state.rs:959 in the same file and read "The union's fourth member, `ConsumableDetails` ... is produced by no `FulfillmentType` the model declares, so nothing in this store holds one"; the enum below it has three variants.
4. Confirm the handler can never report the fourth member: src/ops/get_benefit_allocation.rs:156-184 matches the three stored variants, and `rg 'FulfillmentDetails::ConsumableDetails' services/.../src` returns no construction.
5. Enumerate the seeded rows at src/state.rs:710-764 and map each `fulfillment_type` through `DETAIL_MEMBER_BY_TYPE` (tests/all/get_benefit_allocation.rs:89-93): CASH, CREDITS, ACCESS, CREDITS — three of the four union members, never the fourth.
