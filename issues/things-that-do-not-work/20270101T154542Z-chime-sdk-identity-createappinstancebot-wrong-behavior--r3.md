Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: a0b8d78df92decbfd52aae9b1b7f7d96c7fca082

# The resource-count ceiling's census says "both create operations" while three creates of this crate are refused by it

_Filed: 2027-01-01T15:45:42Z_
_Operation: CreateAppInstanceBot | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a0b8d78df92decbfd52aae9b1b7f7d96c7fca082`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MAX_APP_INSTANCES` carries the shared rationale doc for this crate's resource-count ceilings: `MAX_APP_INSTANCE_USERS` is documented only as "See [`MAX_APP_INSTANCES`]" and `MAX_APP_INSTANCE_BOTS` as "see [`MAX_APP_INSTANCES`] for why the store is bounded at all". That paragraph states the refusal those ceilings raise is one "which both create operations declare" — a census of TWO creates. Three creates of this crate are refused by those three ceilings and each raises `ResourceLimitExceededException` for it: `CreateAppInstance` (MAX_APP_INSTANCES), `CreateAppInstanceUser` (MAX_APP_INSTANCE_USERS) and `CreateAppInstanceBot` (MAX_APP_INSTANCE_BOTS). The bot create is the one the census omits, and `MAX_APP_INSTANCE_BOTS` has no rationale sentence of its own to cover it — it defers to the paragraph that says there are only two.

The same file already states the correct count for the adjacent constant that is keyed on the same three creates, so the two censuses in one file contradict each other: `MAX_IDEMPOTENCY_TOKENS` names "Three creates ... `CreateAppInstance`, `CreateAppInstanceUser` and `CreateAppInstanceBot`, one per term of the expression", and its expression multiplies exactly the three ceilings this paragraph governs. A reader auditing which operations answer the modelled resource-limit refusal is told two by one doc and three by the other, 28 lines apart.

## Evidence

The undercount, `services/.../src/state.rs:135-151`:
```
/// How many `AppInstance`s this emulator holds for one account, and how many
/// `AppInstanceUser`s one `AppInstance` holds.
///
/// These are the EMULATOR's capacity bounds, ... A create past the bound is
/// refused with the modelled `ResourceLimitExceededException` ("The request exceeds
/// the resource limit"), which both create operations declare, so a client sees a
/// modelled quota refusal rather than an emulator that swells.
pub const MAX_APP_INSTANCES: usize = 100;

/// See [`MAX_APP_INSTANCES`].
pub const MAX_APP_INSTANCE_USERS: usize = 500;

/// How many `AppInstanceBot`s one `AppInstance` holds; see [`MAX_APP_INSTANCES`] for
/// why the store is bounded at all.
pub const MAX_APP_INSTANCE_BOTS: usize = 100;
```

The contradicting census in the same file, `services/.../src/state.rs:162-172`:
```
/// That map's size is already one entry per LIVE resource, which is why the expression
/// is the three resource caps its entries can be keyed on: one entry for an
/// `AppInstance` itself, plus one for each `AppInstanceUser`
/// ([`MAX_APP_INSTANCE_USERS`]) and each `AppInstanceBot` ([`MAX_APP_INSTANCE_BOTS`])
/// that instance can hold, over every instance the store holds
/// ([`MAX_APP_INSTANCES`]). ...
/// An entry is written only where a create actually minted a new resource. Three
/// creates record a token — `CreateAppInstance`, `CreateAppInstanceUser` and
/// `CreateAppInstanceBot`, one per term of the expression —
```

The third create the census omits actually raising that refusal, `services/.../src/ops/create_app_instance_bot.rs:307-321`:
```
            crate::state::InsertBot::AtCapacity => {
                return Err(
                    CreateAppInstanceBotErrorModeled::ResourceLimitExceededException(
                        ResourceLimitExceededException {
                            code: Some("ResourceLimitExceeded".to_string()),
                            message: Some(format!(
                                "AppInstance {} already holds the maximum of {} AppInstanceBots",
                                input.app_instance_arn,
                                crate::state::MAX_APP_INSTANCE_BOTS
                            )),
```
and the two the census does cover: `create_app_instance.rs:243-256` (`MAX_APP_INSTANCES`) and `create_app_instance_user.rs:345-358` (`MAX_APP_INSTANCE_USERS`).

Note the contrast with `MAX_APP_INSTANCE_USER_ENDPOINTS`, `state.rs:153-157`, which does not rely on the paragraph for its reader and restates it: "A register past the bound is refused with the modelled `ResourceLimitExceededException`, which `RegisterAppInstanceUserEndpoint` declares."

Test coverage: `tests/all/modelled_refusal_shapes.rs:280` pins the refusal "`Code` `ResourceLimitExceeded` — whichever of the three creates reached it", i.e. the suite counts three where the constant's doc counts two.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs` and read the doc of `MAX_APP_INSTANCES` (lines 135-144): the resource-limit refusal is "which both create operations declare".
2. Read the doc of `MAX_APP_INSTANCE_BOTS` (lines 149-151): it carries no rationale of its own and points back at `MAX_APP_INSTANCES` "for why the store is bounded at all".
3. Read `MAX_IDEMPOTENCY_TOKENS`'s doc 20 lines further down (lines 159-182): the same three ceilings are its three terms and it names "Three creates ... `CreateAppInstance`, `CreateAppInstanceUser` and `CreateAppInstanceBot`".
4. Grep the handlers for `ResourceLimitExceededException` raised off these ceilings: `create_app_instance.rs:245`, `create_app_instance_user.rs:347` and `create_app_instance_bot.rs:309` — three creates, not two.
