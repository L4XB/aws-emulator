Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943

# The app-instance-scoped channel and channel-flow operations never resolve AppInstanceArn against the published app-instance directory, so one standing is worded two ways

_Filed: 2026-12-09T17:51:09Z_
_Operation: ListChannels | Class: validation_

> _Note: this issue was identified against the code base at commit `1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::unreadable_app_instance` is the crate's single decision for "can this service serve a request addressed in the scope of this app instance", and its doc says it is stated once so the operations addressed in an app instance's scope cannot word one standing two ways. Only the three streaming-configuration handlers call it.

The four other handlers that take an `AppInstanceArn` member — `ListChannels`, `ListChannelFlows`, `CreateChannel` and `CreateChannelFlow` — check only `crate::state::names_app_instance`, which is a pure ARN-GRAMMAR predicate ("Whether `arn` names an APP INSTANCE"), never the directory. The result is that one and the same app-instance standing is answered two different ways by the same crate:

- an app instance the family never held, or one it held and withdrew: `GetMessagingStreamingConfigurations` answers 403 Forbidden with `SUSPENDED_OR_DELETED_APP_INSTANCE` / `UNRESOLVABLE_APP_INSTANCE`, while `ListChannels` and `ListChannelFlows` answer 200 with an empty page, and `CreateChannel` / `CreateChannelFlow` MINT a channel or a channel flow under that ARN and persist it.

That also makes the listings' own stated contract false: `list_channels.rs:190-193` says the request is "refused on its input rather than answered with the empty page an existing-but-empty app instance would answer with", yet a withdrawn app instance (grammatically valid) gets exactly that empty page.

## Evidence

The one decision, and the reason it is one — services/.../src/state.rs:120-134:
```
/// Why this service cannot serve a request addressed in the scope of `app_instance_arn`, as
/// the `Message` of the modelled `ForbiddenException` (HTTP 403, `Code`
/// [`FORBIDDEN_CODE`]) — or `None` when the family holds an app instance under that ARN and
/// the request is answered against it.
...
/// Stated once here so the operations addressed in an app instance's scope cannot word one
/// standing two ways.
```

Siblings that call it — services/.../src/ops/get_messaging_streaming_configurations.rs:203-209:
```
        let unreadable = {
            let directory = instances.lock();
            crate::state::unreadable_app_instance(&directory, &input.app_instance_arn)
        };
        if let Some(message) = unreadable {
            return Err(forbidden(message));
        }
```
(the same block is in put_messaging_streaming_configurations.rs:214-220 and delete_messaging_streaming_configurations.rs:211-217).

The handlers that skip it, applying the grammar check only — services/.../src/ops/list_channels.rs:190-198:
```
        // The `AppInstanceArn` is the owner this listing pages: an ARN that satisfies
        // `ChimeArn`'s modelled pattern but names no app instance resolves to no owner at
        // all, so the request is refused on its input rather than answered with the empty
        // page an existing-but-empty app instance would answer with.
        if !crate::state::names_app_instance(&input.app_instance_arn) {
            return Err(bad_request(
                crate::state::UNRESOLVABLE_APP_INSTANCE.to_string(),
            ));
        }
```
and the identical grammar-only gate at services/.../src/ops/list_channel_flows.rs:165-169, services/.../src/ops/create_channel.rs:244-248, services/.../src/ops/create_channel_flow.rs:193-197.

That predicate is grammar only — services/.../src/state.rs:846-847 and 861-869:
```
/// Whether `arn` names an APP INSTANCE — the owner every resource of this service hangs
/// off, and the scope an `AppInstanceArn` member addresses.
...
pub fn names_app_instance(arn: &str) -> bool {
    if ::service_common::arn::vendor(arn) != Some(ARN_SERVICE) {
        return false;
    }
```

Scope note: the fixed issue 20261207T041410Z-chime-sdk-messaging-streaming-configurations-operations-skip-app covers only the three streaming-configuration handlers ("Operation: GetMessagingStreamingConfigurations"); nothing in it touches the channel or channel-flow handlers, and services/.../tests/all/messaging_streaming_configurations.rs pins only those three.

## Steps to Reproduce

1. Boot the emulator with Chime SDK Identity mounted; CreateAppInstance to get a real app-instance ARN, then delete/suspend it (or simply form `arn:aws:chime:us-east-1:111122223333:app-instance/never-made`, which satisfies the app-instance grammar but was never published).
2. Call GetMessagingStreamingConfigurations on that ARN: observe HTTP 403 Forbidden with "An invalid App Instance ARN was supplied for the input parameter." / "App Instance has been suspended or deleted.".
3. Call ListChannels with app-instance-arn = the same ARN: observe HTTP 200 with an empty Channels page instead of the same 403.
4. Call ListChannelFlows with the same ARN: observe HTTP 200 with an empty ChannelFlows page.
5. Call CreateChannel (and CreateChannelFlow) with AppInstanceArn = the same ARN: observe HTTP 201 and an ARN minted under an app instance the family does not hold, which DescribeChannel then reports.
