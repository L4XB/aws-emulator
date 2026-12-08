Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: e5ac98b3ae06d8b8b52dd25e8b6c3171afaefeba

# UpdateSignalingChannel accepts a request with no SingleMasterConfiguration / no MessageTtlSeconds, which its own quoted model doc calls required for SINGLE_MASTER channels

_Filed: 2026-12-08T04:17:38Z_
_Operation: UpdateSignalingChannel | Class: validation_

> _Note: this issue was identified against the code base at commit `e5ac98b3ae06d8b8b52dd25e8b6c3171afaefeba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateSignalingChannelInput$SingleMasterConfiguration` is documented as required for SINGLE_MASTER channels, together with the channel message's time-to-live. Every channel this emulator holds is SINGLE_MASTER (`SUPPORTED_CHANNEL_TYPES` is a one-element list), so the documented condition always holds here. The handler nonetheless treats both the structure and its `MessageTtlSeconds` as optional: an `UpdateSignalingChannel` naming only `ChannelARN` and a live `CurrentVersion` is answered 200, re-mints the record's `Version` and drives the channel into the non-terminal `UPDATING` status while changing no configuration member at all. `UpdateSignalingChannel` declares `InvalidArgumentException` (HTTP 400) for exactly this class of input.

The same crate already implements this precise rule for the structurally identical case: `GetSignalingChannelEndpoint` refuses an absent `SingleMasterChannelEndpointConfiguration`, an absent/empty `Protocols` and an absent `Role` with `InvalidArgumentException` worded "<member> is required for {channel_type} channels.", on the stated ground that none of them can be inferred and "a request that leaves the configuration, its protocols or its role unnamed names no endpoint to resolve and is a bad argument rather than an empty success". `UpdateSignalingChannel` is handed the same kind of optional-in-the-model-but-documented-as-required structure and does the opposite.

The members are not `@required` in the model (`SingleMasterConfiguration` on the input, `MessageTtlSeconds` inside it), so the framework's request walk cannot refuse them — the check has to be the handler's.

## Evidence

Model (smithy_query doc, UpdateSignalingChannelInput$SingleMasterConfiguration): "The structure containing the configuration for the `SINGLE_MASTER` type of the signaling channel that you want to update. This parameter and the channel message's time-to-live are required for channels with the `SINGLE_MASTER` channel type."

The handler file quotes that same sentence in its own header — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/update_signaling_channel.rs:65-68:
```
//! * `SingleMasterConfiguration` (SingleMasterConfiguration) — The structure containing the
//!   configuration for the SINGLE_MASTER type of the signaling channel that you want to
//!   update. This parameter and the channel message's time-to-live are required for channels
//!   with the SINGLE_MASTER channel type.
```
and declares the error it would carry — update_signaling_channel.rs:77:
```
//! * `InvalidArgumentException` (HTTP 400) — The value for this input parameter is invalid.
```

The code under it does the opposite — update_signaling_channel.rs:231-235:
```
        // The update is the whole `SingleMasterConfiguration`; a call that names none
        // changes no configuration member, so only the version and the status move.
        let message_ttl_seconds = input
            .single_master_configuration
            .and_then(|configuration| configuration.message_ttl_seconds);
```
and update_signaling_channel.rs:251-257:
```
        if let Some(message_ttl_seconds) = message_ttl_seconds {
            channel.message_ttl_seconds = message_ttl_seconds;
        }
        channel.version = version;
        channel.status = crate::state::STATUS_UPDATING.to_string();
```

The sibling handler in this same crate enforces the rule for its own documented-required structure — src/ops/get_signaling_channel_endpoint.rs:233-245:
```
        let Some(configuration) = input.single_master_channel_endpoint_configuration else {
            return Err(
                GetSignalingChannelEndpointErrorModeled::InvalidArgumentException(
                    InvalidArgumentException {
                        message: Some(format!(
                            "SingleMasterChannelEndpointConfiguration is required for \
                             {channel_type} channels."
```
and get_signaling_channel_endpoint.rs:247-262 ("Protocols is required for {channel_type} channels.").

Every channel is SINGLE_MASTER — src/state.rs:190:
```
pub const SUPPORTED_CHANNEL_TYPES: &[&str] = &[CHANNEL_TYPE_SINGLE_MASTER];
```

Test coverage: tests/all/signaling_channel_lifecycle.rs:1974-2005 is the only place a request "naming no configuration at all" is exercised, and only against a channel in `CREATING`/`UPDATING`, where the state gate refuses first with `ResourceInUseException` (lines 2046-2061). No test pins the ACTIVE + no-configuration case, so nothing in the crate states a reason for accepting it.

## Steps to Reproduce

1. POST /createSignalingChannel with {"ChannelName": "c1"} and wait out CHANNEL_ACTIVATION_SPAN so the channel reports ACTIVE
2. POST /describeSignalingChannel with {"ChannelName": "c1"} and note ChannelInfo.Version
3. POST /updateSignalingChannel with {"ChannelARN": <arn>, "CurrentVersion": <that version>} and NO SingleMasterConfiguration member
4. Observe HTTP 200 and an empty body instead of 400 InvalidArgumentException
5. POST /describeSignalingChannel again: ChannelStatus is UPDATING and Version has been re-minted, although no configuration member was supplied
6. Repeat step 3 with {"SingleMasterConfiguration": {}} (structure present, MessageTtlSeconds absent) — also answered 200
