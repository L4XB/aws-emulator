Issue-Severity: CRITICAL
Issue-Gap-Class: missing
Issue-Commit: 80f05608abc3ae4a952d65e474a7a6a6c0d65f24

# Bootstrap the startups emulator

_Filed: 2026-12-08T20:12:52Z_
_Operation: service-com-amazonaws-startups-startups | Class: missing_

> _Note: this issue was identified against the code base at commit `80f05608abc3ae4a952d65e474a7a6a6c0d65f24`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `startups` (AWS Startups, sdkId `Startups`) service crate has NO working emulator: `src/ops/` contains only `mod.rs` and `SKIPPED_STUBS.md` — there is not even a scaffolded handler, because the stub generator declined the service's single operation (Unit/absent input), so `GetSpendSummary` is modeled-but-unwired and is answered by the framework's unroutable-operation path. `src/state.rs` holds `// TODO: add service-specific state fields`.

This service binds exactly ONE operation, so the bootstrap happy path is that one operation, implemented statefully and end-to-end:

1. **GetSpendSummary** (@readonly, no input members; errors `AccessDeniedException` 403, `InternalServerException` 500, `ThrottlingException` 429). Hand-author `src/ops/get_spend_summary.rs` with the `//! @op GetSpendSummary` header (per README.md 'Implementing an operation'), reaching the shared store via `crate::state::service_state(&*self.engine)`.
   Output members, all `@required`:
   - `currencyUnit` (CurrencyUnit enum, only value `USD`)
   - `asOfDate` (Iso8601Date, len 10..10, `^[0-9]{4}-[0-9]{2}-[0-9]{2}$`) — must come from the emulator clock / stored ledger, not a literal
   - `credits` (union SpendSummaryCredits: `result` SpendSummaryCreditsResult{`balance` required CurrencyAmount `^[0-9]+(\.[0-9]+)?$`, `estimatedExhaustionDate` optional Iso8601Date} | `error` SpendSummaryError)
   - `cost` (union SpendSummaryCost: `result` SpendSummaryCostResult{`monthToDate`, `lastMonth`, `lastThirtyDayAverage` required CurrencyAmount; `lastThirtyDayServiceBreakdown` required map serviceName->amount, size 0..51; `weeklyBreakdown` required list of exactly 4 SpendSummaryCostBreakdownEntry{`start`, `end` required Iso8601Date, `services` required map size 1..6}} | `error` SpendSummaryError)
   - `forecast` (union SpendSummaryForecast: `result` SpendSummaryForecastResult{`currentMonth`, `nextMonth` required CurrencyAmount} | `error` SpendSummaryError)

NEVER STUBS: every one of these fields must be COMPUTED from persisted state, not canned or echoed. `monthToDate`, `lastMonth`, `lastThirtyDayAverage`, `lastThirtyDayServiceBreakdown` and the 4 `weeklyBreakdown` entries must all be aggregations over the SAME stored per-day, per-service cost ledger, so they are mutually consistent (e.g. the 4 weekly entries' service maps sum into the 30-day breakdown's services, and `lastThirtyDayAverage` equals the 30-day total divided by 30). `credits.result.balance` must be the stored credit grant minus the costs already charged against it, and `estimatedExhaustionDate` must be derived from that balance and the forecast (model doc: "Projected exhaustion date based on current balance and forecasted costs"), so mutating the ledger changes the date. Two back-to-back calls with no clock movement must return identical bodies (deterministic, state-derived), while advancing the clock or the ledger must change `asOfDate` and the aggregates.

The error arms are part of the contract, not an excuse to hardcode: when a section's data is marked unavailable in state, return the union's `error` arm `SpendSummaryError{code, message}` with `code` from SpendSummaryErrorCode (`ACCESS_DENIED`, `DATA_UNAVAILABLE`, `INTERNAL_ERROR`, `THROTTLED`) — per-section degradation, with HTTP 200 — rather than failing the whole operation. The top-level modeled errors (`AccessDeniedException`, `ThrottlingException`, `InternalServerException`) stay available for whole-request failures.

## State Model

In `ComAmazonawsStartupsStartupsState` (src/state.rs), keyed per account:

- `accounts: HashMap<String /*accountId*/, SpendAccount>`
- `SpendAccount {
    currency_unit: CurrencyUnit,          // USD
    daily_costs: BTreeMap<(Date /*YYYY-MM-DD*/, String /*serviceName, 1..256 chars*/), Decimal>,  // the ONE ledger every cost/forecast number is aggregated from
    credit_grants: Vec<CreditGrant>,      // { amount: Decimal, granted_on: Date, expires_on: Option<Date> }
    forecast_model: ForecastModel,        // { daily_run_rate: Decimal } — derived from daily_costs, used for currentMonth/nextMonth and credit exhaustion
    section_availability: SectionAvailability, // { credits: Option<SpendSummaryErrorCode>, cost: Option<...>, forecast: Option<...> } — drives the union error arms
  }`
- Derived-at-read helpers (no writes — GetSpendSummary is `@readonly`): `month_to_date(as_of)`, `last_month(as_of)`, `last_thirty_day_total(as_of)`, `last_thirty_day_service_breakdown(as_of)` (cap 51 entries), `weekly_breakdown(as_of)` (exactly 4 entries, `start`/`end` inclusive, ≤6 services each), `credit_balance(as_of)`, `estimated_exhaustion_date(as_of)`.
- Seeding: the ledger and credit grants must be settable (test/seed helper) so an integration test can assert exact computed amounts; `asOfDate` comes from the emulator clock, formatted to the 10-char pattern.

Done = an integration test that seeds a ledger and credit grant, calls GetSpendSummary, and asserts the exact computed `monthToDate` / `lastMonth` / `lastThirtyDayAverage` / 4-entry `weeklyBreakdown` / `credits.balance` / `estimatedExhaustionDate` values — not merely a 2xx.

## Evidence

No handler exists for the service's only operation:
- `glob services/service-com-amazonaws-startups-startups/src/ops/*.rs` returns only `mod.rs`.
- services/service-com-amazonaws-startups-startups/src/ops/SKIPPED_STUBS.md:21 — "// SKIPPED: GetSpendSummary — unsupported shape construct: operation 'GetSpendSummary' has a Unit/absent input, which the generator does not emit yet"; and :11-14 — "Both answer HTTP 501, but a scaffolded op has a compile-checked typed skeleton and is in the service's `operations(...)` allow-list; an op listed here has neither, and is answered by the framework's unroutable-operation path instead."
- services/service-com-amazonaws-startups-startups/src/state.rs:7-9 — "pub struct ComAmazonawsStartupsStartupsState { // TODO: add service-specific state fields }" — zero state.

The contract to implement:
- services/service-com-amazonaws-startups-startups/OPERATIONS.md:24-29 — "## GetSpendSummary / - **Traits:** @readonly / - **Input:** (no members) / - **Output:** `currencyUnit` (CurrencyUnit, one of: USD, required), `asOfDate` (string, len 10..10, pattern ^[0-9]{4}-[0-9]{2}-[0-9]{2}$, required), `credits` (SpendSummaryCredits, required), `cost` (SpendSummaryCost, required), `forecast` (SpendSummaryForecast, required)"
- smithy_query doc GetSpendSummary: "A startup-centric summary of the key spend metrics for your account"
- smithy_query shape SpendSummaryCredits: union {result: SpendSummaryCreditsResult, error: SpendSummaryError}, doc "Either the summary of credits for your account or the error that prevented its generation" (same pattern for SpendSummaryCost and SpendSummaryForecast).
- smithy_query shape SpendSummaryCreditsResult.estimatedExhaustionDate doc: "Projected exhaustion date based on current balance and forecasted costs" — proves the date must be derived from balance + forecast, not canned.
- smithy_query shape SpendSummaryCostResult: `lastThirtyDayServiceBreakdown` (map, size 0..51, doc "Breakdown of the last 30 days of cost by service"), `weeklyBreakdown` (list, size 4..4, doc "Breakdown of the last 4 weeks of cost"), `lastThirtyDayAverage` doc "Average daily amount for the last 30 days" — all aggregations of one cost ledger.
- smithy_query shape SpendSummaryErrorCode values: ACCESS_DENIED, DATA_UNAVAILABLE, INTERNAL_ERROR, THROTTLED.
- smithy_query operation GetSpendSummary errors: AccessDeniedException (403), InternalServerException (500, retryable), ThrottlingException (429, throttling).

How to wire it: services/service-com-amazonaws-startups-startups/README.md:33-36 — "Each file in `src/ops/` owns exactly one operation and declares which one via an `@op` header comment. `build.rs` globs this directory and generates both the module list and the operation set"; README.md:38-42 — "a hollow `200` with a zeroed body is indistinguishable from a real implementation to a client"; README.md:98-102 — "**Never write `engine::InMemoryEngine::new()` inside a handler.**"

No tests cover the operation today: tests/all/ contains only `main.rs` and `state_roundtrip.rs` (README.md:20-22).

## Steps to Reproduce

1. cargo build -p service-com-amazonaws-startups-startups && start the emulator router
2. aws startups get-spend-summary --endpoint-url http://localhost:<port> → today: the operation is not in the service's operations(...) allow-list (src/ops/SKIPPED_STUBS.md:21), so the framework answers via its unroutable-operation path instead of returning a spend summary
3. Seed state: one credit grant plus a per-day/per-service cost ledger spanning the last 60 days for 3 services
4. Call GetSpendSummary: expect HTTP 200 with currencyUnit=USD, asOfDate from the emulator clock matching ^[0-9]{4}-[0-9]{2}-[0-9]{2}$, cost.result.monthToDate / lastMonth / lastThirtyDayAverage / lastThirtyDayServiceBreakdown equal to the seeded ledger's aggregates, weeklyBreakdown with exactly 4 entries whose start/end windows tile the last 4 weeks and whose per-service maps sum into the 30-day breakdown
5. Assert credits.result.balance = seeded grant minus charged costs, and estimatedExhaustionDate = the date that balance runs out at forecast.result run-rate
6. Call GetSpendSummary a second time with the clock unchanged: the body must be byte-identical (derived from state, nothing canned, nothing random, no state mutated by this @readonly op)
7. Add cost for today to the ledger, call again: monthToDate, lastThirtyDayAverage, weeklyBreakdown[last], forecast and estimatedExhaustionDate must all change consistently
8. Mark the credits section unavailable in state, call again: expect HTTP 200 whose `credits` union takes the `error` arm with code=DATA_UNAVAILABLE and a 1..4096-char message, while `cost` and `forecast` still return their `result` arms
