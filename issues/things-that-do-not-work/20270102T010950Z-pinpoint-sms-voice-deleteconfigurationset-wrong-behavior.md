Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 64b911b1aae6e61d0f454866e179f6ea9a0aa5ca

# The configuration-set resolution census counts five callers, while six handlers resolve a set through resource_resolution — and the sixth neither carries a path name nor wraps the payload

_Filed: 2027-01-02T01:09:50Z_
_Operation: DeleteConfigurationSet | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `64b911b1aae6e61d0f454866e179f6ea9a0aa5ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/types/resource_resolution.rs` is the single home of "which configuration set does this name name in this region, and what is answered when it names nothing". Its header states the rule it is the home of in terms of its callers, and the suite that owns it (`tests/all/resource_resolution.rs`, whose table enumerates DeleteConfigurationSet among them) states a census of how many operations resolve a configuration set. Both statements are stale by one caller, and in two ways:

1. COUNT. The suite says "all five operations that resolve a configuration set answer one sentence", and its `set_addressing_calls` table — documented as "Every operation that resolves a configuration set ... one per handler that used to carry its own copy of the lookup-and-refuse step" — holds exactly five entries (CreateConfigurationSetEventDestination, GetConfigurationSetEventDestinations, UpdateConfigurationSetEventDestination, DeleteConfigurationSetEventDestination, DeleteConfigurationSet). SIX handlers of this crate call the module's resolvers: `SendVoiceMessage` resolves its named set through `resource_resolution::configuration_set` too, and it is a handler that USED to carry its own copy of that lookup (the crate's own sibling suite `configuration_set_lookup_is_shared_with_the_send.rs` exists precisely because the send shares this question).

2. WHAT THE CALLER DOES WITH THE ANSWER. The module header states the rule as "an operation that addresses a stored resource looks the name(s) its PATH carries up" and "A handler wraps that payload in its own operation's `NotFoundException` variant". The sixth caller does neither: the send's set name is a BODY member, not a path label, and the send DISCARDS the `NotFoundException` payload the module words, because its model declares no such error — as its own call site says in so many words.

Nothing on the wire is wrong: the send is correct to serve an unresolvable name (`SendVoiceMessage` models no `NotFoundException`), and the five path-addressing operations are correct to refuse 404. What is wrong is that the module's census of its own callers, which is the only statement of the rule's scope, excludes a caller it has and describes every caller as doing something one of them does not. A reader cannot tell from it whether the send was deliberately left out of the rule or was simply never added to the census — the same drift already filed against this crate's other two refusal censuses.

## Evidence

The suite's census, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/tests/all/resource_resolution.rs:5-10:

    //! RULE: every operation of this API that addresses a stored resource resolves the name(s)
    //! its path carries against the store, and a name that resolves to nothing is the modelled
    //! `NotFoundException` (HTTP 404) worded for the STEP of the address that could not be
    //! taken — so all five operations that resolve a configuration set answer one sentence, and
    //! both operations that then resolve a destination inside it answer one other, whichever of
    //! them the caller asked.

The table that census sits on, same file, resource_resolution.rs:141-144 plus its five entries at :145-179 (CreateConfigurationSetEventDestination :147, GetConfigurationSetEventDestinations :156, UpdateConfigurationSetEventDestination :162, DeleteConfigurationSetEventDestination :168, DeleteConfigurationSet :174):

    /// Every operation that resolves a configuration set, as `(case, method, path, body)` built
    /// from the set name the request addresses — one per handler that used to carry its own copy
    /// of the lookup-and-refuse step.
    fn set_addressing_calls(set: &str) -> Vec<(&'static str, &'static str, String, Option<Value>)> {

The SIXTH caller, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/send_voice_message.rs:337-347:

    // This operation's model declares no
    // `NotFoundException`, and an unresolvable name is not a refusal here — the send
    // simply has nothing to report on — so the one payload that module words for
    // that step is discarded and only the Option is kept.
    ...
                    super::types::resource_resolution::configuration_set(&store, &region, name)
                        .ok()

The module statement that caller contradicts, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/types/resource_resolution.rs:5-7 and :30-34:

    //! RULE: an operation that addresses a stored resource looks the name(s) its path carries
    //! up in this service's store, and a name that resolves to nothing is the modelled
    //! `NotFoundException` (HTTP 404, doc "The resource you attempted to access doesn't
    ...
    //! What differs between the handlers is only HOW each one reaches the record it resolved —
    //! a read, a mutable borrow, or a removal — so one function per form is stated here and
    //! each returns the one payload. A handler wraps that payload in its own operation's
    //! `NotFoundException` variant, the way it already wraps [`super::authorization`]'s one
    //! refusal; nothing here names an operation or one of their error enums.

The crate's own statement that the send IS one of the resolvers, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/tests/all/configuration_set_lookup_is_shared_with_the_send.rs:3-12:

    //! The ONE question "which configuration set does this name name in this region?", asked by
    //! the operations that ADDRESS a set by name and by the send that reports on one.
    ...
    //! paths differ only in what they do with that answer: an addressing operation refuses a
    //! name that resolves to nothing (HTTP 404), while a send that named such a name simply has
    //! no subscription to report on and is served.

Test coverage: the five-entry table is driven by `an_unresolvable_configuration_set_name_is_one_refusal_for_every_operation` (resource_resolution.rs:192-274), which asserts status, `__type` and the detail sentence for every row; the send's half is asserted separately in `configuration_set_lookup_is_shared_with_the_send.rs`. No assertion pins the count "five" or the "wraps that payload" claim, which is why the drift is invisible at test time.

## Steps to Reproduce

1. Open services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/tests/all/resource_resolution.rs and read the census at line 8: "so all five operations that resolve a configuration set answer one sentence".
2. Read `set_addressing_calls` (lines 141-180) and count its entries: five — CreateConfigurationSetEventDestination, GetConfigurationSetEventDestinations, UpdateConfigurationSetEventDestination, DeleteConfigurationSetEventDestination, DeleteConfigurationSet.
3. Grep the crate for the module's resolvers: `rg 'resource_resolution::(configuration_set|configuration_set_mut|remove_configuration_set|event_destination_mut|remove_event_destination)' services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src` — six handler files answer, the sixth being src/ops/send_voice_message.rs:346.
4. Read src/ops/types/resource_resolution.rs:30-34 ("A handler wraps that payload in its own operation's `NotFoundException` variant") against src/ops/send_voice_message.rs:337-340 ("the one payload that module words for that step is discarded").
5. Read tests/all/configuration_set_lookup_is_shared_with_the_send.rs:3-12, which states the send asks the same one question, confirming it is a sixth resolver rather than a path the census excludes on purpose.
6. Run `cargo test -p service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice`: every suite still passes, because nothing asserts the count or the "wraps that payload" claim.
