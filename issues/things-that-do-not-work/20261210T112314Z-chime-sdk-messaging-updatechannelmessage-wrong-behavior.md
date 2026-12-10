Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: f9ad0adae5352f127acf1110513b3cbdf9e6eb56

# A sender BANNED from the channel, or no longer a member of it, can still rewrite its message content

_Filed: 2026-12-10T11:23:14Z_
_Operation: UpdateChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f9ad0adae5352f127acf1110513b3cbdf9e6eb56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateChannelMessage` resolves the channel with `resolve_channel_mut` — which establishes existence only — and then gates the write on ONE fact: that the caller is the message's sender. It never asks whether that sender still belongs to the channel or has been banned from it, so an identity that `CreateChannelBan` kicked out of the channel (and which this crate refuses for `SendChannelMessage`, `ListChannelMessages`, `GetChannelMessage` and `CreateChannelMembership`) can still rewrite the content of the messages it left behind, and every later reader sees the new text. The same holds for a sender whose membership `DeleteChannelMembership` removed.

The handler's own module header states the rule it means to enforce — editing is "a channel member's capability" — and then enforces only the second half of the sentence ("only the message's sender"). The ban half of the rule is implemented one file away in `SendChannelMessage`, using helpers the crate already has (`ChannelRecord::is_banned`, `ChannelRecord::is_member`, and `read_refusal`, which words the ban refusal), so this is a skipped check rather than new behaviour.

`RedactChannelMessage` is written the same way (resolve, then sender-or-moderator) and lets a banned sender destroy the content of its own message; the fix belongs on the same gate.

## Evidence

The handler, `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/update_channel_message.rs:217-244` — resolve, find, sender, write; no ban or membership weighed:
```
217        let mut store = state.lock();
...
221        let channel = store
222            .resolve_channel_mut(&input.channel_arn)
223            .map_err(forbidden)?;
...
241        // Editing is the SENDER's own capability: nobody else rewrites a member's words.
242        if message.sender_arn != input.chime_bearer {
243            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
244        }
```
Its own module header, `.../src/ops/update_channel_message.rs:5-9`:
"Replaces the content of a stored message ... Editing one's own message is a channel member's capability, the one the model lists on `CreateChannelMembership`, so only the message's sender may update it."
and the model sentence it cites, `smithy_query(query="doc", shape="CreateChannelMembership")`: "A channel member can: ... Edit their own messages".

The sibling write that DOES apply the gate, `.../src/ops/send_channel_message.rs:303-313`:
```
303        // Sending is a MEMBER's action on both a public and a private channel — the rule
304        // the model states on `CreateChannelMembership` — and a moderator of the channel
305        // acts on it the same way.
306        if channel.is_banned(&input.chime_bearer) {
...
309            return Err(forbidden(crate::state::BANNED_MESSAGE));
310        }
311        if !channel.is_member(&input.chime_bearer) && !channel.is_moderator(&input.chime_bearer) {
312            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
313        }
```
and the reading side, `.../src/state.rs:1645-1656`:
```
1648    /// One function, so every reporting operation on a channel refuses for the same two
1649    /// reasons and words each one the same way: a member BANNED from the channel is out
1650    /// of it altogether, whatever the channel's privacy, ...
1652    pub fn read_refusal(&self, caller: &str) -> Option<&'static str> {
1653        if self.is_banned(caller) {
1654            return Some(BANNED_MESSAGE);
```

Test coverage: `tests/all/channel_membership.rs:865-921` states the rule as "The ban is readable, and every action the banned identity attempts names it" and then drives exactly three of them — `SendChannelMessage`, `ListChannelMessages`, `CreateChannelMembership` — each asserted 403 with the BANNED sentence; `UpdateChannelMessage` is absent from that table. The edit-role table at `tests/all/channel_membership.rs:1220-1234` covers only "edited by another member" (403), "edited by an outsider" (403) and "edited by its sender" (200), where the sender is `CREATOR`, still a member and moderator — so adding the membership/ban gate leaves both tests passing.

## Steps to Reproduce

1. Create an app instance, identities `creator` and `member`, and an UNRESTRICTED channel as `creator`; add `member` with CreateChannelMembership.
2. As `member`, SendChannelMessage "hello" to the channel and keep the MessageId.
3. As `creator` (a moderator), CreateChannelBan for `member` — the ban also drops its membership.
4. As `member`, GET the channel's messages: refused 403 with the ban sentence, as expected.
5. As `member`, PUT /channels/{ChannelArn}/messages/{MessageId} with Content="rewritten by a banned member": observe HTTP 200 and the stored message changed.
6. As `creator`, GetChannelMessage for that MessageId: it reports "rewritten by a banned member" with a LastEditedTimestamp, written by an identity the channel had banned.
7. Same with a membership merely removed by DeleteChannelMembership instead of banned — the edit is still accepted.
8. Regression check: an edit by a sender that is still a member must keep answering 200.
