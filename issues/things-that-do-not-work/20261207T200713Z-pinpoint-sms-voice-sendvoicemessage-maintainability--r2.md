Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 2a6ec4c1df63dd04705ab9e1bedf9e1f8848bfae

# Resolve the send's configuration set through resource_resolution instead of re-implementing the region lookup

_Filed: 2026-12-07T20:07:13Z_
_Operation: SendVoiceMessage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `2a6ec4c1df63dd04705ab9e1bedf9e1f8848bfae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/types/resource_resolution.rs` declares itself the crate's single home for the step "look a configuration set name up in the region the request was signed for", and every other handler that needs a set goes through it (`configuration_set`, `configuration_set_mut`, `remove_configuration_set`). `SendVoiceMessage` is the one handler that writes that lookup out again inline — `store.region(&region).configuration_sets.get(name)` — which is character for character the body of `resource_resolution::configuration_set`, minus the `NotFoundException` payload the send does not want. The two copies can drift: any change to how a name is resolved inside a region partition (normalisation, a second place a set can live, an added guard) lands in the helper and silently leaves the send path resolving by the old rule, which would make a send publish on the destinations of a set the addressing operations say does not exist, or publish nothing for a set they do resolve. The fix is to call the existing helper and discard its error (`resource_resolution::configuration_set(&store, &region, name).ok()`): same Option, same responses, no test changes — the send still answers 200 and publishes nothing when the region holds no such set.

## Evidence

The declared single home, `services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/types/resource_resolution.rs:12-14`: "This module is the single home of that step, so two operations cannot answer \"this name resolves to nothing\" in two ways"; and `resource_resolution.rs:84-94`:

```rust
pub fn configuration_set<'store>(
    store: &'store ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState,
    region: &str,
    configuration_set_name: &str,
) -> Result<&'store ConfigurationSet, NotFoundException> {
    store
        .region(region)
        .configuration_sets
        .get(configuration_set_name)
        .ok_or_else(|| no_such_configuration_set(configuration_set_name))
}
```

The second copy, `services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/send_voice_message.rs:331-336`:

```rust
            let destinations: Vec<crate::state::EventDestinationRecord> = input
                .configuration_set_name
                .as_deref()
                .and_then(|name| store.region(&region).configuration_sets.get(name))
                .map(|set| set.event_destinations.values().cloned().collect())
                .unwrap_or_default();
```

The handler's own comment above it states the rule it is applying is the helper's: "the ones the configuration set this send NAMED holds, in the region the request was signed for. A send naming no set, or one this region holds no set under, has no subscription to report on and so publishes nothing" (`send_voice_message.rs:326-329`).

Tests that pin both sides and must stay unchanged: `tests/all/send_voice_message_region_scope.rs::a_recorded_set_name_resolves_in_the_records_own_region` ("the configuration set a record names is the set of the record's own region ... exactly as the operations that address a set by name do", lines 329-334), `tests/all/voice_event_publication.rs::a_send_naming_no_event_destinations_is_served` (line 527) and `tests/all/resource_resolution.rs::an_unresolvable_configuration_set_name_is_one_refusal_for_every_operation` (line 193) for the helper.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/types/resource_resolution.rs` and read the module doc (lines 3-15) and `configuration_set` (lines 84-94): the region-scoped name lookup lives here, once.
2. Open `services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/send_voice_message.rs:331-336`: the same `store.region(&region).configuration_sets.get(name)` lookup is written again inline.
3. Confirm the other five set-addressing handlers (`create_configuration_set_event_destination.rs:244`, `update_configuration_set_event_destination.rs:206`, `delete_configuration_set.rs:177`, `delete_configuration_set_event_destination.rs:189`, `get_configuration_set_event_destinations.rs:185`) all route through that module instead.
4. Change the helper's lookup (e.g. add a normalisation step) and observe that `SendVoiceMessage` keeps resolving by the old rule, so the send path and the addressing paths can disagree about which set a name names.
