Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: c5a51e436b08847e8c507a08801b18ad5e305c29

# The issuedAt tie-break is not mirrored by sortOrder, so ASCENDING is not the reverse of DESCENDING for records issued at the same instant

_Filed: 2026-12-30T13:53:16Z_
_Operation: ListFinancialRecords | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c5a51e436b08847e8c507a08801b18ad5e305c29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Filter::matching` reverses only the `issuedAt` comparison for `DESCENDING` and then appends an UNCONDITIONALLY ascending tie-break on the record's `id`. For two records that share an `issuedAt`, both sort orders therefore return them in the SAME relative order (id ascending), so the two listings are not reverses of each other — which is exactly the rule the crate's own end-to-end test asserts about the pair of orders.

The defect is invisible today only because the seeded account fixture gives every record a distinct issue instant (`seed.rs` states `issued_days_ago` as 30, 45, 75, 20, 90, 10, 40, 15 for the invoices and 25, 18, 60 for the credit memos — eleven distinct values), so the assertion is never exercised over a tie. The model places no uniqueness constraint on `issuedAt` (`ListFinancialRecordsRequest$issuedAfter`/`issuedBefore` are plain `Timestamp` filters and `FinancialRecord$issuedAt` is a plain required `Timestamp`), and the crate's own seeding seam takes an arbitrary instant per record (`payments_harness::invoice(..., issued_secs)`), so two records issued at one instant are ordinary held state.

Mirroring the tie-break under `DESCENDING` keeps the comparison total and deterministic, so the page-boundary stability the handler's own comment relies on is unaffected and every existing test keeps passing.

## Evidence

Handler, `services/service-com-amazonaws-payments-awspayments/src/ops/list_financial_records.rs:344-351` — the reversal covers only the issue instant, never the tie-break:

```rust
        matched.sort_by(|left, right| {
            let by_issue = left.issued_key().cmp(&right.issued_key());
            let by_issue = match self.sort_order {
                SortOrder::Ascending => by_issue,
                SortOrder::Descending => by_issue.reverse(),
            };
            by_issue.then_with(|| left.id.cmp(&right.id))
        });
```

The rule the same crate's test states, `services/service-com-amazonaws-payments-awspayments/tests/all/financial_records.rs:284-289`:

```rust
    let mut reversed = descending.clone();
    reversed.reverse();
    assert_eq!(
        ascending, reversed,
        "case \"both orders\": one order is the reverse of the other, got {ascending:?} and {descending:?}"
    );
```

Walk it for two held records A and B with the same `issued_key()` and `A.id < B.id`: `by_issue` is `Equal`, `Equal.reverse()` is still `Equal`, so both orders fall through to `left.id.cmp(&right.id)` and both answer `[A, B]`. `reverse(descending)` is `[B, A]`, which is not `ascending`.

Why the test passes today — `services/service-com-amazonaws-payments-awspayments/src/state/seed.rs:166-314` gives every fixture record its own instant (`issued_days_ago: 30`, `45`, `75`, `20`, `90`, `10`, `40`, `15`, then `25`, `18`, `60`), so `listed_ids(&emulator, ...)` in that test never compares two tied records.

Tied instants are reachable held state through the crate's documented seeding seam, `services/service-com-amazonaws-payments-awspayments/tests/all/payments_harness.rs:342-351`: `pub fn invoice_due_on(id, invoice_id, merchant_of_record, currency, balances, status, due_date_secs, issued_secs)` stores `issued_at: aws_smithy_types::DateTime::from_secs(issued_secs)` verbatim, and `records.rs:466` (`FinancialRecordStore::seed`) keys replacement on `id` alone, never on `issued_at`.

Test coverage of the surrounding behaviour: `the_sort_order_orders_the_records_by_the_instant_they_were_issued` and `paging_is_stable_under_one_filter_set` (`tests/all/financial_records.rs:248`, `:293`), both of which stay green under a mirrored tie-break because the comparison remains total and deterministic within one query — the property the handler comment at `list_financial_records.rs:333-335` relies on ("Records issued at the same instant are ordered by their ID, so one page boundary cannot fall differently between two calls of the same query").

## Steps to Reproduce

1. Build an emulator with `Emulator::empty()` and seed two invoices through the state seam that share one issue instant and differ only in id, e.g. `invoice_due_on("IN-7000-0000-0001", "TIE-1", MERCHANT, "USD", (10_000,0,0,0), FinancialRecordStatus::Outstanding, due, 1_700_000_000)` and the same call with id `"IN-7000-0000-0002"` / invoice id `"TIE-2"` and the SAME `issued_secs` of `1_700_000_000`.
2. Call `ListFinancialRecords` with `{"types":["INVOICE","CREDIT_MEMO"],"sortOrder":"ASCENDING"}` and record the returned `financialRecordSummaries[].id` order.
3. Call `ListFinancialRecords` with `{"types":["INVOICE","CREDIT_MEMO"],"sortOrder":"DESCENDING"}` and record the order.
4. Reverse the DESCENDING list and compare it with the ASCENDING list, as `tests/all/financial_records.rs:284-289` does: the two tied records sit in the same relative order in both answers, so the reversal assertion the suite states for the pair of orders does not hold.
