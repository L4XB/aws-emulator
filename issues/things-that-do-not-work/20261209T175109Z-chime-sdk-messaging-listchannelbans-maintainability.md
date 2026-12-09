Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943

# The NextToken cursor/page/next-token computation is hand-rolled in all 11 paginated listings instead of stated once

_Filed: 2026-12-09T17:51:09Z_
_Operation: ListChannelBans | Class: maintainability_

> _Note: this issue was identified against the code base at commit `1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every paginated listing in this crate re-implements the same pagination RULE in full: decode the token to a cursor, find that cursor's position in THIS ordered view, resume at position+1 (or refuse the token with the "does not resume this view" 400), `skip(start).take(page_size)`, and emit a `NextToken` sealed over the page's LAST item iff `start + page.len() < view.len()`. The eleven copies differ only in the record type and in which field is the cursor key; the branch structure, the off-by-one, the "more remain" predicate and which item the next token names are identical, so any one copy can drift from the other ten — and the crate's own test asserts that they do not.

The eleven sites are list_channels.rs:262-286, list_channel_bans.rs:217-241, list_channel_moderators.rs:219-243, list_channel_memberships.rs:247-271, list_channel_messages.rs:261-285, list_channel_flows.rs:195-219, list_channels_associated_with_channel_flow.rs:214-241, list_channels_moderated_by_app_instance_user.rs:247-266, list_channel_memberships_for_app_instance_user.rs:251-272, list_sub_channels.rs:~240-260 and search_channels.rs:243-267 (grep: `let next_token = (start + page.len() < view.len())` matches 11 files).

A single helper taking the ordered view, the key extractor, the page size and the `PageTokenKey` would state the rule once. Every response byte and every existing test stay unchanged: the ordering, the cursor key per listing, the refusal sentences and the token sealing all remain exactly what each call site passes in today.

## Evidence

Copy 1 — services/.../src/ops/list_channels.rs:260-286:
```
        // A `NextToken` names the last channel of the previous page, so this page
        // resumes at the one after it in THIS ordered view.
        let start = match input.next_token.as_deref() {
            None => 0,
            Some(token) => {
                let cursor = crate::state::decode_next_token(token_key, token)
                    .map_err(|refusal| unresolvable_next_token(Self::NAME, &refusal))?;
                view.iter()
                    .position(|c| c.arn == cursor)
                    .ok_or_else(|| {
                        bad_request(
                            "NextToken does not resume this view: the channel it names is no longer in it"
                                .to_string(),
                        )
                    })?
                    + 1
            }
        };

        let page: Vec<&crate::state::ChannelRecord> =
            view.iter().skip(start).take(page_size).copied().collect();
        let next_token = (start + page.len() < view.len())
            .then(|| {
                page.last()
                    .map(|c| crate::state::encode_next_token(token_key, &c.arn))
            })
            .flatten();
```

Copy 2 — services/.../src/ops/list_channel_bans.rs:215-241, the same logic with `b.member_arn` as the key:
```
        // A `NextToken` names the last ban of the previous page, so this page resumes at
        // the one after it in THIS ordered view.
        let start = match input.next_token.as_deref() {
            None => 0,
            Some(token) => {
                let cursor = crate::state::decode_next_token(token_key, token)
                    .map_err(|refusal| unresolvable_next_token(Self::NAME, &refusal))?;
                view.iter()
                    .position(|b| b.member_arn == cursor)
                    .ok_or_else(|| {
                        bad_request(
                            "NextToken does not resume this view: the ban it names is no longer in it"
                                .to_string(),
                        )
                    })?
                    + 1
            }
        };

        let page: Vec<&crate::state::ChannelBanRecord> =
            view.iter().skip(start).take(page_size).copied().collect();
        let next_token = (start + page.len() < view.len())
            .then(|| {
                page.last()
                    .map(|b| crate::state::encode_next_token(token_key, &b.member_arn))
            })
            .flatten();
```

The rule the crate's own test asserts over all of them — services/.../tests/all/channel_resource_refusals.rs:772-780:
```
/// RULE: every paginated listing reads its `NextToken` through ONE path, so a token that
/// yields no cursor is refused with HTTP 400 `ValidationException` whose message names the
/// operation AS INVOKED and the reason the token failed ...
///
/// The rows span every paginated listing this slice serves and all three reasons, so a
/// refusal written for one operation or one failure mode cannot pass
```

Tests that cover the behaviour a consolidation must leave unchanged: tests/all/channel_resource_refusals.rs::an_unusable_next_token_is_refused_with_the_pagination_token_exception (line 782), tests/all/channel_messaging.rs paging suites (lines 928-1097, 1248-1378), tests/all/channel_flows.rs (lines 739-805, 1647-1826), tests/all/memberships_for_app_instance_user.rs (lines 414, 619), tests/all/moderated_channels_for_app_instance_user.rs (lines 383, 606), tests/all/sub_channels.rs (line 579).

## Steps to Reproduce

1. grep -n 'let next_token = (start + page.len() < view.len())' services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops — 11 matches, one per paginated listing.
2. Read list_channels.rs:260-286 and list_channel_bans.rs:215-241 side by side: the decode → position → +1 → skip/take → "more remain" → seal-last-item sequence is identical; only the record type and the cursor field differ.
3. Note that changing the resume rule (e.g. the `+ 1`, or which item the emitted token names) in one copy leaves the other ten on the old rule, while tests/all/channel_resource_refusals.rs:772 asserts all of them share one path.
