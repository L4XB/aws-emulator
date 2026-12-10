Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 85dd49f98d2adbce1b7b01cb82b09fdf967c2561

# ExpirationSettings are stored but no channel is ever expired, and the crate's note about who owes that deletion is stale

_Filed: 2026-12-10T03:41:02Z_
_Operation: PutChannelExpirationSettings | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `85dd49f98d2adbce1b7b01cb82b09fdf967c2561`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutChannelExpirationSettings` writes `ExpirationSettings` onto the channel record and echoes them back; `CreateChannel` persists them the same way. Nothing in the crate ever acts on them: `expiration_settings` is only ever written, cloned into `DescribeChannel`'s projection, or checked for the elastic/LAST_MESSAGE_TIMESTAMP pairing. No read path, no resolver and no helper ever drops or marks an expired channel, so a channel configured with `ExpirationDays: 1` and `CREATED_TIMESTAMP` stays describable and listable forever — the operation provisions a setting it then never honours. The crate already admits this gap in writing, and the comment that admits it also states something now false: it says `PutChannelExpirationSettings` is "still a 501", while the handler is fully implemented and happily stores the setting.

## Evidence

The model sentence that states the behaviour (reproduced in the handler header, `src/ops/put_channel_expiration_settings.rs:51-54`): "Sets the number of days before the channel is automatically deleted. A background process deletes expired channels within 6 hours of expiration. Actual deletion times may vary. Expired channels that have not yet been deleted appear as active, and you can update their expiration settings. The system honors the new settings."

The write, with nothing that ever acts on it — `put_channel_expiration_settings.rs:219-225`:
```
channel.expiration_settings = input.expiration_settings;
channel.last_updated_millis = now;
Ok(PutChannelExpirationSettingsOutput { channel_arn: ..., expiration_settings: channel.expiration_settings.clone() })
```
Every occurrence of the field in the crate is a write, a clone into a response, or the elastic-pairing refusal: `state.rs:1246` (field), `state.rs:1381` (projection clone), `state.rs:2079-2084` (`expiration_settings_refusal`), `create_channel.rs:269/433`, `put_channel_expiration_settings.rs:209/219/224`. There is no expiry sweep and no lazy expiry on `resolve_channel`/`readable_channel`.

The comment that admits the gap and is itself stale — `src/ops/create_channel.rs:17-20`: "`ExpirationSettings` is persisted and reported by `DescribeChannel`, which is the provisioning half of the feature; the automatic deletion that interval owes is NOT implemented here, and belongs with `PutChannelExpirationSettings` (still a 501) and its own gap issue." `PutChannelExpirationSettings` is no longer a 501 — it is the implemented handler quoted above — and the gap issue it points at has never been filed (the only issue on this service is the fixed bootstrap issue).

## Steps to Reproduce

1. POST /channels to create a channel as its moderator.
2. PUT /channels/{ChannelArn}/expiration-settings with `{"ExpirationSettings": {"ExpirationDays": 1, "ExpirationCriterion": "CREATED_TIMESTAMP"}}` — 200, the settings are echoed.
3. GET /channels/{ChannelArn}: the settings are reported, and the channel remains readable and listable indefinitely however long the configured interval is — no code path in the crate ever removes it.
4. Note that `src/ops/create_channel.rs:17-20` describes this missing half and calls `PutChannelExpirationSettings` "still a 501", which contradicts the implemented handler at `src/ops/put_channel_expiration_settings.rs:163-226`.
