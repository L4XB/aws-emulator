Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: 04d64fb63aeccd3b4cd8f4759daff77d1061656a

# An instrument's id and arn are stored and reported as two independent facts, so a held instrument can report an id that is not its ARN's last segment

_Filed: 2027-01-01T12:14:00Z_
_Operation: ListPaymentInstruments | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `04d64fb63aeccd3b4cd8f4759daff77d1061656a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListPaymentInstruments` is the only operation of this service that reports `PaymentInstrumentSummary$id` (the full `PaymentInstrument` shape has no `id` member). The model documents that id as a FUNCTION of the ARN: "It's the last segment of the instrument's ARN." The crate stores the two as independent `String` fields on `PaymentInstrumentRecord` and renders both straight out of the store, with nothing deriving one from the other and nothing checking that they agree.

This contradicts the rule this crate states for itself one screen above, in the same file: a member that depends on another is NOT stored twice but derived (`record_type()` off `details`, `amount()` off `balances`, `settlement_status()` off `status`, `due_status()` off the due date and the clock) "so the invariants the model documents between them cannot drift". For the instrument half of the store that rule is simply not applied: the invariant holds only because `seed::instrument` happens to build the ARN from the id, and every other way an instrument enters the store (the documented seeding seam `PaymentInstrumentStore::seed`, which is the ONLY way to register an instrument since the service models no create operation) can install a record whose `id` and `arn` disagree. `ListPaymentInstruments` then reports an `id` that is not the last segment of the `arn` it reports beside it.

Two concrete consequences inside this crate:

1. `GetPaymentInstrument`'s IAM scoping derives the judged ARN from the identifier the request carried (`authorization::instrument_resource` builds `…:payment-instrument:<id>` for the bare-id form). For an instrument whose stored ARN is not that composition, the gate judges an ARN the instrument does not have, while `PaymentInstrumentSummary$arn` documents its ARN as the value to put in a policy's `Resource` element.
2. `PaymentInstrumentStore::seed` deduplicates on `id` only, so two held instruments can carry the SAME `arn`; `lookup` resolves that ARN to whichever was inserted first, while each id resolves to its own record — one ARN naming two instruments.

The fix is to hold the pair as one fact (store the id and compose the ARN from it, or store the ARN and read the id off its last segment) exactly as the sibling derived members of `FinancialRecordRecord` are held. This is distinct from the open maintainability issue `20261231T100125Z-payments-getpaymentinstrument-maintainability`, which is about the ARN being *composed* in two places (seed vs. authorization gate); fixing that one still leaves `PaymentInstrumentRecord` holding an `id` and an `arn` that nothing ties together.

## Evidence

The model sentence that makes `id` a function of the ARN — `smithy_query(query="shape", shape="PaymentInstrumentSummary")`:
```
"id": {"target": "PaymentInstrumentId", "required": true, ... "doc": "<p>The ID of the instrument, unique within your account. It's the last segment of the instrument's ARN.</p>"}
```
and, beside it, why the ARN matters on the wire: `"arn": ... "doc": "<p>The Amazon Resource Name (ARN) of the instrument. To allow or deny <code>GetPaymentInstrument</code> for this instrument, use the ARN in the <code>Resource</code> element of an ... IAM policy.</p>"`.

The rule this crate states for a dependent member — services/service-com-amazonaws-payments-awspayments/src/state/records.rs:17-24:
```
//! A record that depends on another member — a settlement status, a due status, an
//! amount — is not stored twice: [`RecordBalances::total`] is the record's amount,
//! [`super::wire_enums::FinancialRecordStatus::settlement_status`] is its settlement
//! status and [`RecordDetails::due_status`] is its due status, so the invariants the
//! model documents between them cannot drift.
```

The code under that rule — src/state/records.rs:317-322, which stores the dependent member anyway:
```
pub struct PaymentInstrumentRecord {
    /// `PaymentInstrumentSummary$id` — unique within the account, and the last
    /// segment of [`Self::arn`] (`^[a-z0-9-]+$`).
    pub id: String,
    /// `PaymentInstrument$arn`.
    pub arn: String,
```
(the doc comment states the invariant; no code enforces it).

Both reported straight out of the store, with no rule between them — src/state/projections.rs:144-152:
```
pub fn payment_instrument_summary(held: &PaymentInstrumentRecord) -> PaymentInstrumentSummary {
    PaymentInstrumentSummary {
        id: held.id.clone(),
        arn: held.arn.clone(),
```

The only place the invariant is produced — src/state/seed.rs:501-503:
```
    PaymentInstrumentRecord {
        id: id.to_string(),
        arn: ::engine::emulator_arn("payments", "", &format!("payment-instrument:{id}")),
```

The seam that can install a record the invariant does not hold for, which dedupes on `id` alone — src/state/records.rs:378-389:
```
    pub fn seed<I: IntoIterator<Item = PaymentInstrumentRecord>>(&mut self, instruments: I) {
        for instrument in instruments {
            match self
                .instruments
                .iter_mut()
                .find(|held| held.id == instrument.id)
            {
                Some(held) => *held = instrument,
                None => self.instruments.push(instrument),
            }
        }
    }
```
and the lookup that then resolves one ARN to the first holder — src/state/records.rs:364-368:
```
    pub fn lookup(&self, identifier: &str) -> Option<&PaymentInstrumentRecord> {
        self.instruments
            .iter()
            .find(|held| held.id == identifier || held.arn == identifier)
    }
```

The ARN the gate judges, derived from the id rather than read off the record — src/service/authorization.rs:135-144:
```
pub fn instrument_resource(identifier: &str) -> String {
    if identifier.starts_with("arn:") {
        return identifier.to_string();
    }
    ::engine::emulator_arn(
        ACTION_PREFIX,
        "",
        &format!("{PAYMENT_INSTRUMENT_TYPE}:{identifier}"),
    )
}
```

Test coverage: tests/all/payment_instruments.rs:115-121 asserts the invariant of every listed instrument —
```
        let id = text(summary, "id");
        let arn = text(summary, "arn");
        assert!(
            arn.ends_with(&format!(":payment-instrument:{id}")),
            "case {id}: the ARN must end in the instrument's ID, got {arn}"
        );
```
— but only for the boot fixture, which `seed.rs:503` composes correctly by hand; no test installs an instrument through `payment_instruments.seed(..)` and no code makes the assertion hold for one that is.

## Steps to Reproduce

1. Read src/state/records.rs:17-24 for the crate's own rule (a member that depends on another is derived, not stored twice, so the documented invariants cannot drift), then src/state/records.rs:317-322, where `id` (documented by both the model and the field's own comment as the last segment of `arn`) is stored as a second independent field.
2. Install an instrument through the documented seeding seam with an `id` that is not its ARN's last segment, e.g. `state.payment_instruments.seed(vec![PaymentInstrumentRecord { id: "pi-aaaa".into(), arn: "arn:aws:payments::<account>:payment-instrument:pi-bbbb".into(), .. }])` — the only way to register an instrument, since the service models no create operation.
3. Call `ListPaymentInstruments`: the summary reports `id: "pi-aaaa"` beside `arn: "...:payment-instrument:pi-bbbb"`, which `smithy_query(query="shape", shape="PaymentInstrumentSummary")` documents as impossible ("It's the last segment of the instrument's ARN"), and which tests/all/payment_instruments.rs:118-121 asserts for every listed instrument.
4. Call `GetPaymentInstrument` with `identifier: "pi-aaaa"` and observe that the gate judges the action against `...:payment-instrument:pi-aaaa` (src/service/authorization.rs:139-143) while the instrument's own ARN — the one `PaymentInstrumentSummary$arn` tells a caller to put in a policy's `Resource` element — is `...:payment-instrument:pi-bbbb`.
5. Seed a second instrument with a different `id` but the same `arn` as a held one: `PaymentInstrumentStore::seed` (records.rs:378-389) dedupes on `id` only, so both are held, and `lookup` (records.rs:364-368) resolves that one ARN to whichever was inserted first while each id resolves to its own record.
