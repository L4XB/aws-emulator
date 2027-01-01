Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 24404eff6b9d7f7021b62ac29e478bf65614c1c9

# mark_seen's own doc — the ONE writer of LastSeenTime — enumerates three appliance-applied calls and omits the property-mappings put that is its fourth call site

_Filed: 2026-12-27T12:33:35Z_
_Operation: PutHypervisorPropertyMappings | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `24404eff6b9d7f7021b62ac29e478bf65614c1c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StoredGateway::mark_seen` is, by its own doc, "The ONE writer of that field after the record is minted", and that doc is where this crate states WHICH calls move a gateway's `LastSeenTime`: it says "every call this service carries out ON the appliance moves it the same way" and then enumerates them — "a call whose write the appliance itself applies (its software update, its maintenance window, its bandwidth throttle)". That enumeration is THREE calls.

The crate really has FOUR. `set_property_mappings` — the one write `PutHypervisorPropertyMappings` performs — calls `gateway.mark_seen(now)` for every gateway serving the hypervisor, and its own doc says so in as many words: "the put takes effect only because those appliances were reached, and `now` is when EVERY gateway serving this hypervisor was last heard from ([`StoredGateway::mark_seen`]) … exactly as a call named by a gateway itself moves it". The module-level census of the same rule, a thousand lines above in the same file, also states four and explicitly rules out the reading the writer's doc invites: "WHICH resource the request names does not enter into it: a call named by the hypervisor an appliance serves is carried out on that appliance exactly as one named by the gateway itself, so it moves the serving gateway's field the same way."

So one rule is stated twice inside `state.rs` and the two copies disagree about its extent, and the shorter copy is the doc of the function that implements it — the place a maintainer asking "which calls move `LastSeenTime`?" reads first. A maintainer who trusted it would conclude that the property-mappings put must NOT move the field, i.e. that `set_property_mappings`'s `mark_seen` call is a bug, and would remove exactly the behaviour a previous fix put there (issue `20261211T221844Z-backup-gateway-puthypervisorpropertymappings-wrong-behavior`, fixed, and `…--r2`, fixed, which made the write mark EVERY serving gateway). mark_seen's negative list ("its display name, the server it is linked to, its tags") is short of the module census's for the same reason — the census adds "a hypervisor's own metadata" (`UpdateHypervisor`, which indeed does not call `mark_seen`).

The wire behaviour is correct on every path; what is wrong is that the crate states the scope of one rule two incompatible ways, and the authoritative-sounding copy is the stale one. The fix is to make `mark_seen`'s doc state the same four-call scope the module census and `set_property_mappings` state (the property mappings an appliance applies to the entities of the hypervisor it serves), which changes no response and no test.

## Evidence

The ONE writer's doc, enumerating three — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:1303-1312`:
```
    /// Record that the appliance was in touch with the cloud at `now` — what
    /// [`Self::last_seen_time`] reports.
    ///
    /// The ONE writer of that field after the record is minted, so every call this service
    /// carries out ON the appliance moves it the same way: a call whose write the appliance
    /// itself applies (its software update, its maintenance window, its bandwidth throttle)
    /// only takes effect because the appliance is reached, which is exactly the fact this
    /// field states. A call that changes the cloud-side record alone — its display name, the
    /// server it is linked to, its tags — reaches no appliance and leaves the field where it
    /// stands, and so does every read.
```

The fourth call site that doc omits — `src/state.rs:2767-2789` (doc) and `:2785-2787` (the call):
```
    /// The mappings are applied to the hypervisor's entities BY the gateway appliances
    /// serving it ([`Self::gateways_for_hypervisor`]) — the association this write is gated
    /// on, because with no appliance there is nothing that could carry it out — so the put
    /// takes effect only because those appliances were reached, and `now` is when EVERY
    /// gateway serving this hypervisor was last heard from
    /// ([`StoredGateway::mark_seen`]): the one member of those OTHER records this write
    /// moves, exactly as a call named by a gateway itself moves it.
    pub fn set_property_mappings(
```
```
        for gateway in self.gateways_for_hypervisor_mut(arn) {
            gateway.mark_seen(now);
        }
```

The module census of the same rule, stating FOUR and denying the gateway-named/hypervisor-named split — `src/state.rs:194-208`:
```
//! WHEN the appliance was last heard from ([`StoredGateway::last_seen_time`]) is stamped
//! when the record is minted and moved by every call this service carries out ON that
//! appliance ([`StoredGateway::mark_seen`], the one writer after the mint): a call whose
//! write the appliance itself applies — the software update it installs
//! (… update_gateway_software_now),
//! the maintenance window it applies updates in
//! (… set_maintenance_start_time),
//! the bandwidth schedule it throttles its transfers by
//! (… set_bandwidth_rate_limit_schedule)
//! and the property mappings it applies to the entities of the hypervisor it serves
//! (… set_property_mappings)
//! — takes effect only because the appliance was reached, which is the fact that field
//! states. WHICH resource the request names does not enter into it: a call named by the
//! hypervisor an appliance serves is carried out on that appliance exactly as one named by
//! the gateway itself, so it moves the serving gateway's field the same way.
```

The handler that reaches it — `src/ops/put_hypervisor_property_mappings.rs:26` (module doc) and `:330-344`:
```
//! (`crate::state::StoredGateway::mark_seen`) as every other call this service carries out
```
```
        let Some(updated) = store.set_property_mappings(
            &input.hypervisor_arn,
            mappings,
            ::std::time::SystemTime::now(),
        ) else {
```

All four call sites of `mark_seen`, so the three-item list is short by exactly one — `grep -n mark_seen src/state.rs`: `2375` (set_bandwidth_rate_limit_schedule), `2409` (update_gateway_software_now), `2447` (set_maintenance_start_time), `2786` (set_property_mappings).

Test coverage, which pins the behaviour on both halves so the fix is doc-only: `tests/all/gateway_last_seen_time.rs:11-17` spans the gateway-named half ("the software update it installs, the maintenance window it applies updates in, the bandwidth schedule it throttles its transfers by") and `tests/all/appliance_reached_by_a_hypervisor_named_call.rs:13-20` spans the hypervisor-named half ("A hypervisor's property mappings are applied to its entities BY the gateway associated with it … so a put that goes through took effect only because that appliance was reached"), with `every_serving_appliance_is_marked_reached.rs:185` ("A put of property mappings is applied to the hypervisor's entities by every appliance"). No suite checks `mark_seen`'s own doc against its call sites, which is why the stale copy survived.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:1303-1312` and read the doc of `mark_seen`, "The ONE writer of that field after the record is minted": the calls it says move `LastSeenTime` are "its software update, its maintenance window, its bandwidth throttle" — three.
2. Run `grep -n 'mark_seen' src/state.rs`: the field is written from FOUR places — `2375`, `2409`, `2447` and `2786`.
3. Open `src/state.rs:2778-2789` (`set_property_mappings`, the fourth): line 2786 calls `gateway.mark_seen(now)`, and its doc at `:2767-2773` says the put moves the field of every serving gateway "exactly as a call named by a gateway itself moves it".
4. Open `src/state.rs:194-208` — the module census of the same rule names FOUR calls, property mappings included, and states "WHICH resource the request names does not enter into it", the very distinction `mark_seen`'s shorter list invites a reader to draw.
5. Confirm the omitted call is reached over the wire: `src/ops/put_hypervisor_property_mappings.rs:340-344` calls `store.set_property_mappings(..)` on a successful put.
6. Read `tests/all/appliance_reached_by_a_hypervisor_named_call.rs:13-20` and `tests/all/every_serving_appliance_is_marked_reached.rs:185`: the behaviour the shorter doc leaves out is pinned, so it is the sentence at `state.rs:1306-1312` that is wrong, not the code.
