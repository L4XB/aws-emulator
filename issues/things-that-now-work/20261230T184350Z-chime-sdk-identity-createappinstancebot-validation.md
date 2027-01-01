Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 1baede1a3f500f34068e22398cc2f77be2dff9d0

# CreateAppInstanceBot stores reserved `aws:` tag keys from its create-time `Tags`, bypassing the refusal TagResource applies

_Filed: 2026-12-30T18:43:50Z_
_Operation: CreateAppInstanceBot | Class: validation_

> _Note: this issue was identified against the code base at commit `1baede1a3f500f34068e22398cc2f77be2dff9d0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateAppInstanceBot` is the third create of this service that carries `Tags`, and like the other two it resolves them through `create_time_tag_pairs` and writes them into the family's shared tag directory through `publish_created_resource` without asking whether any key is in the reserved `aws:` namespace. `TagResource` in the same crate refuses exactly that for the same member, so the bot create admits a key the tagging route rejects and `ListTagsForResource` then reports it as an ordinary tag.

## Evidence

The unchecked create-time write — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/create_app_instance_bot.rs:188-193:
```
        // The pairs this create APPLIES, through the one statement of the create-time `Tags`
        // rule every create of this service that carries the member goes through
        // ([`crate::state::create_time_tag_pairs`]): a key the list repeats keeps the value
        // the request names LAST for it, exactly as `TagResource` stores it, and the result
        // is in key order.
        let tags = crate::state::create_time_tag_pairs(input.tags);
```
followed by create_app_instance_bot.rs:331-340 (`crate::state::publish_created_resource(&tag_directory, &arn, tags, ...)`).

The check present only on the tagging route — .../src/ops/tag_resource.rs:239-247:
```
        if ::service_common::chime_tags::mutates_a_system_tag(
            input.tags.iter().map(|tag| tag.key.as_str()),
        ) {
```
and `grep mutates_a_system_tag services/service-com-amazonaws-chimesdkidentity-chimeidentityservice` returns that one site only.

Test coverage: `tests/all/reserved_tag_keys.rs` addresses only an AppInstance and an AppInstanceUser via `TagResource` (lines 116-119); no test pins a bot create carrying a reserved key.

## Steps to Reproduce

1. POST /app-instances to mint an AppInstance.
2. POST /app-instance-bots with {"AppInstanceArn":<arn>,"Name":"bot","ClientRequestToken":"tok-b1","Configuration":{"Lex":{"LexBotAliasArn":"arn:aws:lex:us-west-2:123456789012:bot-alias/BOTIDAAAAA/ALIASAAAAA","LocaleId":"en_US","RespondsTo":"STANDARD_MESSAGES"}},"Tags":[{"Key":"AWS:costcenter","Value":"x"}]}.
3. Observe 201 and the bot ARN.
4. GET /tags?arn=<bot arn> and observe the reserved key stored, while POST /tags?operation=tag-resource with the same pair answers 400 "Caller is an end user and not allowed to mutate system tags".
