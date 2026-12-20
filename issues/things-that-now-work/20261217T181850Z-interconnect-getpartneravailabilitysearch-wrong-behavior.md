Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 00abde770b9bc4925f2bef6636ef84c9ff42f1a3

# A partner availability search needs nine seconds of wall clock to reach COMPLETE, four times outside the 250–750 ms window this crate states for every other clock-owed transition

_Filed: 2026-12-17T18:18:50Z_
_Operation: GetPartnerAvailabilitySearch | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `00abde770b9bc4925f2bef6636ef84c9ff42f1a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every clock-owed transition this crate invents a duration for is documented as sitting inside the project's 250–750 ms window, and the two connection spans do: `PROVISIONING_SPAN` is 400 ms and `ACTIVATION_SPAN` is 250 ms, each with the window named in its own doc comment and the second explicitly placed "at its short end so a created connection reaches its ready state promptly". The third clock-owed span of the same crate — the one that carries a partner availability search from PENDING to COMPLETE — is `PARTNER_RESPONSE_SPAN = Duration::from_secs(3)`, and its doc comment names no window at all: it justifies only that the span is non-zero. Because `response_due` charges one span per queried partner (`stored.started + PARTNER_RESPONSE_SPAN * (index + 1)`) and the published catalog holds three partners, a search reports PENDING for NINE SECONDS and only then reports COMPLETE with its full result set.

Nothing in the crate justifies that divergence. The partner span's doc does not mention the window the two sibling spans both cite, there is no comment admitting a deliberate exception (other crates in this workspace that step outside the band say so in the constant's own doc), and no test pins the value: the unit test `a_search_runs_until_every_queried_partner_has_answered` is written entirely in multiples of `PARTNER_RESPONSE_SPAN`, and the wire suite waits for the STATUS rather than for a span — so bringing the span inside the stated window leaves every assertion in the crate passing, only faster.

The consequence is observable on the wire: a client that calls `StartPartnerAvailabilitySearch` and then polls `GetPartnerAvailabilitySearch` for the completed result set is held for nine seconds, during which `results` is a strict prefix of the answers and `metadata.status` is PENDING. The crate's own suite has to carry a 60-second deadline to survive it, documented as "far past the whole progression on purpose" — a budget none of this crate's connection flows needs, because those settle inside the window their constants name.

## Evidence

The rule, stated twice by this crate for its own clock-owed spans — services/service-com-amazonaws-interconnect-interconnect/src/state.rs:78-83:
```
/// AWS documents no duration for either transition — only the states themselves —
/// so this is an emulator-chosen span inside the core's 250–750 ms window. It is
/// deliberately non-zero: a caller that reads straight back must still observe the
/// transient state and the refusals that go with it. The due instant is stored and
/// materialised on the next call; nothing ever sleeps on it.
pub const PROVISIONING_SPAN: Duration = Duration::from_millis(400);
```
and state.rs:88-94:
```
/// AWS publishes no duration for either leg (the real move out of `requested` waits
/// on a human at the partner portal), so this is an emulator-chosen span inside the
/// core's 250–750 ms window, at its short end so a created connection reaches its
/// ready state promptly while a caller reading straight back still observes the
/// earlier state and the refusals that go with it. Each leg's due instant is stored
/// and materialised on the next call; nothing ever sleeps on it.
pub const ACTIVATION_SPAN: Duration = Duration::from_millis(250);
```

The third span, in the same crate, 4x outside that window and naming it nowhere — services/service-com-amazonaws-interconnect-interconnect/src/state/partner_availability.rs:51-59:
```
/// How long ONE queried partner takes to answer a running search.
///
/// AWS publishes no duration for a partner's answer — only that the search "runs in
/// the background" and that "partners add results as they respond" — so this is an
/// emulator-chosen span. It is deliberately non-zero: a caller that reads straight
/// back must still observe the search running, with the answers received so far and
/// not the whole set. Each partner's due instant is DERIVED from the instant the
/// search started; nothing ever sleeps on it.
pub const PARTNER_RESPONSE_SPAN: Duration = Duration::from_secs(3);
```

The span is charged once PER PARTNER, so the settle is three of them — partner_availability.rs:365-379:
```
fn response_due(stored: &StoredSearch, index: usize) -> Instant {
    stored.started + PARTNER_RESPONSE_SPAN * (u32::try_from(index).unwrap_or(u32::MAX) + 1)
}

/// How many of the queried partners had answered `stored` by `now`.
pub fn responded_count(stored: &StoredSearch, now: Instant) -> usize {
```
over the three published partners — partner_availability.rs:161 `pub const LAST_MILE_PARTNERS: [LastMilePartner; 3] = [` — and `search_status` reports PENDING until every one of them has answered, partner_availability.rs:394-399:
```
pub fn search_status(stored: &StoredSearch, now: Instant) -> &'static str {
    if responded_count(stored, now) < LAST_MILE_PARTNERS.len() {
        SEARCH_RUNNING_STATUS
```

The reading handler this reaches — services/service-com-amazonaws-interconnect-interconnect/src/ops/get_partner_availability_search.rs:166-181 computes `search_metadata(..., now)` and `search_results(stored, now)` from that same clock, so the nine seconds are what a polling caller observes.

The crate's own suite paying for it — services/service-com-amazonaws-interconnect-interconnect/tests/all/partner_availability_search.rs:56-61:
```
/// How long a wait for a search to settle runs before the case fails.
///
/// The clock owes a started search one answer per queried partner, so this is far past
/// the whole progression on purpose: what a case waits for is the STATUS, never a fixed
/// span, and a loaded host must not be what decides it.
const SETTLED_BUDGET: Duration = Duration::from_secs(60);
```

Test coverage, and why a fix moves no assertion: `src/state/partner_availability.rs:938-985` (`a_search_runs_until_every_queried_partner_has_answered`) drives the whole progression in multiples of the constant (`started + PARTNER_RESPONSE_SPAN * legs`, `started + PARTNER_RESPONSE_SPAN * (legs + 1) - Duration::from_millis(1)`), and `tests/all/partner_availability_search.rs:144-168` (`settle`) re-reads until the STATUS is COMPLETE — "Waits for the STATUS, never for a span" — so neither pins the three seconds.

## Steps to Reproduce

1. Read services/service-com-amazonaws-interconnect-interconnect/src/state.rs:78-83 and :88-94 — both clock-owed connection spans are documented as "an emulator-chosen span inside the core's 250–750 ms window", and are 400 ms and 250 ms.
2. Read services/service-com-amazonaws-interconnect-interconnect/src/state/partner_availability.rs:51-59 — the search's clock-owed span is `Duration::from_secs(3)` and its doc names no window, offering only "It is deliberately non-zero".
3. Read partner_availability.rs:365-370 — `response_due` charges `PARTNER_RESPONSE_SPAN * (index + 1)`, and partner_availability.rs:161 publishes three partners, so the last answer falls due nine seconds after the start.
4. Read partner_availability.rs:394-399 — `search_status` reports PENDING until `responded_count` reaches `LAST_MILE_PARTNERS.len()`, so `GetPartnerAvailabilitySearch` (src/ops/get_partner_availability_search.rs:166-181) answers PENDING with a partial `results` list for those nine seconds.
5. Confirm no justification exists in the crate: grep the crate for the window text — only state.rs:79 and state.rs:90 mention it, and neither the partner span's doc, nor `src/state/partner_availability.rs`'s module header, nor any test comments state an exception for it.
6. Confirm a fix is assertion-preserving: src/state/partner_availability.rs:938-985 expresses every instant as a multiple of `PARTNER_RESPONSE_SPAN`, and tests/all/partner_availability_search.rs:144-168 polls for the status with a 60 s deadline (tests/all/partner_availability_search.rs:56-61), so a span inside the stated window keeps both passing.
