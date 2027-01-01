Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 1ff47d368a80417b6d460ebd067d48a3012da4e7

# The "an hour key is a dedup key with the instant rounded down" rule is spelled twice — once on the write side (MeteringRecord::hour_keys) and once on the read side (hour_key)

_Filed: 2027-01-01T12:43:09Z_
_Operation: MeterUsage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `1ff47d368a80417b6d460ebd067d48a3012da4e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MeterUsage`'s once-per-hour de-duplication works only because the key the WRITE path indexes a record under and the key the READ path looks up are built by the same rule: take the five-component `DedupKey` and put the hour the reported instant falls in — `hour_bounds(instant).0` — in place of the instant. That rule is implemented twice in this crate's own state module, on the two sides that must agree:

* write side — `MeteringRecord::hour_keys` (src/state.rs:303-305) applies `hour_bounds(self.timestamp_secs).0` itself and hands the result to `keys_spanning`, which calls `dedup_key`. This is what `record_usage` indexes every written record with (src/state.rs:550-552) and what the eviction fallback repoints with (`occupies_hour` / `oldest_entry_in_hour`).
* read side — the free function `hour_key` (src/state.rs:713-727) applies `hour_bounds(timestamp_secs).0` a second time and calls `dedup_key` itself. This is what `dedup_entry_in_hour` looks the hour up with (src/state.rs:680-688), i.e. what `MeterUsage`'s token-less regime is answered from (src/ops/meter_usage.rs:480-491).

The free function `hour_key` already expresses the whole rule, and `hour_keys` does not use it: it re-derives the rounding and re-enters `dedup_key` through `keys_spanning`. Because the rounding is written out on both sides, the two can drift in meaning while still compiling — change the rounding in one place (say from `hour_bounds(x).0` to `hour_bucket(x)`, which is a different number in the same `i64` slot) and records are indexed under one hour key while lookups ask for another, so `dedup_entry_in_hour` silently answers `None` for an hour the ledger has already metered and `MeterUsage`'s once-per-hour rule stops firing. Nothing — no type, no response, no test for the hour-bounds helper itself — points at the second copy.

This is the same drift class a previously FIXED issue of this crate closed for the instant key ("MeteringRecord::occupies re-implements the de-duplication key comparison that dedup_keys/dedup_key already express", 20261227T000805Z): the fix there introduced `keys_spanning` and routed `occupies`/`occupies_hour` through the keys a record knows how to build, but left the hour ROUNDING itself spelled in both `hour_keys` and `hour_key`.

Fix: let `MeteringRecord::hour_keys` build its keys through `hour_key` (the one function that already states "a dedup key with the instant rounded down to the hour"), e.g. by letting the span-mapping helper take the key constructor, so `hour_bounds(..).0` appears once. Identical keys today, so no response and no existing test changes.

## Evidence

Copy 1 — the write side rounds the instant itself, then goes through the INSTANT key constructor — services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state.rs:301-305:
```
    /// Every [`HourKey`] this record occupies: the same keys at the HOUR the record's
    /// instant falls in, the span `MeterUsage`'s once-per-hour rule de-duplicates over.
    pub fn hour_keys(&self) -> impl Iterator<Item = HourKey> + '_ {
        self.keys_spanning(hour_bounds(self.timestamp_secs).0)
    }
```
with src/state.rs:280-290, the helper it feeds (which builds a `dedup_key`, not an `hour_key`):
```
    fn keys_spanning(&self, span_secs: i64) -> impl Iterator<Item = DedupKey> + '_ {
        self.customer().forms().map(move |form| {
            dedup_key(
                &self.product_code,
                self.license_arn.as_deref().unwrap_or_default(),
                form,
                &self.dimension,
                span_secs,
            )
        })
    }
```

Copy 2 — the read side states the very same rule, in its own words — src/state.rs:710-727:
```
/// The [`HourKey`] for usage reported at `timestamp_secs`: the same key with the instant
/// "rounded down to the hour" (`MeterUsage`), i.e. held as the first whole second of the
/// hour it falls in.
pub fn hour_key(
    product_code: &str,
    license_arn: &str,
    customer: &str,
    dimension: &str,
    timestamp_secs: i64,
) -> HourKey {
    dedup_key(
        product_code,
        license_arn,
        customer,
        dimension,
        hour_bounds(timestamp_secs).0,
    )
}
```

The two sides that must agree. Write — src/state.rs:550-552:
```
        for key in record.hour_keys() {
            self.hour_index.entry(key).or_insert_with(|| entry.clone());
        }
```
Read — src/state.rs:680-688:
```
        customer.forms().find_map(|form| {
            self.hour_index.get(&hour_key(
                product_code,
                license_arn,
                form,
                dimension,
                timestamp_secs,
            ))
        })
```
reached from the handler at src/ops/meter_usage.rs:480-491:
```
            state
                .dedup_entry_in_hour(
                    &input.product_code,
                    // This operation's request names no agreement at all: it meters against
                    // the product code it carries.
                    "",
                    caller,
                    &input.usage_dimension,
                    timestamp_secs,
                )
                .cloned()
```

The crate itself names `hour_key` as the one statement of the rule — src/state.rs:328-337 (`HourKey`'s own doc): "The key `MeterUsage`'s once-per-hour rule de-duplicates by: the same product, license, buyer form and dimension a [`DedupKey`] names, with the HOUR a record's instant falls in — the instant \"rounded down to the hour\", held as that hour's first whole second — in place of the instant itself."

Test coverage that must stay green and unchanged (every one of these exercises both sides of the hour key, so an identical-keys refactor is pinned):
* `tests/all/metering_loop.rs:1224` `meter_usage_deduplicates_within_the_reported_hour`
* `tests/all/metering_loop/client_token_regimes.rs:163` `a_unique_client_token_meters_usage_the_reported_hour_already_holds`, `:227` `a_report_carrying_no_client_token_is_still_one_per_hour`, `:720` `a_later_report_of_a_metered_hour_does_not_repoint_what_it_replays`, `:940` `an_evicted_record_hands_its_hour_to_the_oldest_record_left_in_it`, `:1318` `a_backdated_report_of_a_metered_hour_does_not_repoint_what_it_replays`
* `tests/all/metering_loop/dry_run_de_duplication.rs:181` `a_dry_run_of_a_metered_hour_takes_the_answer_the_ledger_already_holds`
* `tests/all/metering_loop.rs:450` `caller_driven_stores_are_bounded` (drives the eviction fallback that repoints hour entries)
* `src/state.rs:924` `an_hour_is_bounded_by_its_first_and_its_last_whole_second` (the rounding helper itself)

## Steps to Reproduce

1. Open services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state.rs and read `MeteringRecord::hour_keys` (lines 301-305): it applies `hour_bounds(self.timestamp_secs).0` and passes the result to `keys_spanning` (lines 280-290), which builds keys with `dedup_key` — the INSTANT key constructor.
2. Read `hour_key` (lines 710-727) in the same file: it states the identical rule — `dedup_key(.., hour_bounds(timestamp_secs).0)` — and is never called by `hour_keys`.
3. Confirm the two are the write and read halves of one index: `record_usage` writes with `record.hour_keys()` (lines 550-552) and `dedup_entry_in_hour` reads with `hour_key(..)` (lines 680-688), the latter being what `MeterUsage`'s token-less regime consults (src/ops/meter_usage.rs:480-491).
4. Change the rounding in ONE of the two copies only — e.g. make `hour_key` use `hour_bucket(timestamp_secs)` instead of `hour_bounds(timestamp_secs).0`. The crate still compiles and `src/state.rs:924 an_hour_is_bounded_by_its_first_and_its_last_whole_second` still passes, because it tests `hour_bounds` and not the two key builders; records keep being indexed under the hour's first second while lookups ask for the bucket index, so `dedup_entry_in_hour` answers `None` for an already-metered hour and the once-per-hour rule stops firing.
5. Make `hour_keys` build its keys through `hour_key` (so `hour_bounds(..).0` is written once) and re-run `cargo test -p service-com-amazonaws-marketplacemetering-awsmpmeteringservice`: `meter_usage_deduplicates_within_the_reported_hour`, the five `client_token_regimes.rs` hour tests, `a_dry_run_of_a_metered_hour_takes_the_answer_the_ledger_already_holds` and `caller_driven_stores_are_bounded` must all pass with identical responses.
