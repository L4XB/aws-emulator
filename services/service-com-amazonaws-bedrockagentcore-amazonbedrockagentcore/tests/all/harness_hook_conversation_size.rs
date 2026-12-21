// SPDX-License-Identifier: CC0-1.0

//! What a lifecycle-hook target is told about the SIZE of the conversation it is deciding
//! on, driven end to end over the wire across the three components one harness invocation
//! spans: Lambda owns the hook function (`CreateFunction`), the AgentCore control plane owns
//! the harness and the hook registered on it (`CreateHarness`), and this plane's
//! `InvokeHarness` applies it.
//!
//! THE RULE under test: the event a hook target is handed states how many messages the
//! invocation's request carried and whether the messages the event hands on are all of them —
//! the count is the request's own whatever the event carries of the conversation, which is
//! the whole of it while it fits the event's size budget and its newest message alone once it
//! does not.
//!
//! Why it is a rule rather than one payload's member: a harness that sizes or logs the
//! conversation from the event it was handed cannot do either by measuring the messages it
//! received — a bounded view of a long conversation is indistinguishable from a short one —
//! so the count and the flag are what make the truncation contract observable at all.
//!
//! The function here builds its decision reason out of its OWN event alone, so a segment that
//! comes back as Python's `None` is a member the event did not carry. The rows span a
//! conversation the event carries whole and one past its budget, which is what the rule
//! generalises over.

use serde_json::{json, Value};

use crate::harness_lambda_hooks::{
    create_function, create_harness, hook, hook_events, invoke_harness, lambda_target, router,
};

/// A hook function whose reason is what its own event said about the conversation: how many
/// messages the request carried, how many the event handed it, and whether those were cut.
const SIZE_HOOK_SOURCE: &str = "def handler(event, context):\n\
     \x20   ctx = event.get(\"context\") or {}\n\
     \x20   read = [str(ctx.get(\"messageCount\")), str(len(ctx.get(\"messages\") or [])),\n\
     \x20           str(ctx.get(\"truncated\"))]\n\
     \x20   return {\"decision\": \"allow\", \"reason\": \"|\".join(read)}\n";

/// Enough padding on each message that a three-message conversation is past the 64 KiB the
/// event carries of a conversation, whichever way the padding is spread over the messages.
const PADDING_PER_MESSAGE: usize = 30_000;

/// A three-turn conversation, each message padded with `padding` characters.
fn conversation(padding: usize) -> Value {
    let filler = "x".repeat(padding);
    json!([
        {"role": "user", "content": [{"text": format!("alpha{filler}")}]},
        {"role": "assistant", "content": [{"text": format!("bravo{filler}")}]},
        {"role": "user", "content": [{"text": format!("charlie{filler}")}]},
    ])
}

/// RULE: the count the event states is the request's own, and the flag beside it says whether
/// the messages handed on are all of the conversation.
#[tokio::test]
async fn a_hook_target_is_told_how_long_the_conversation_is_and_whether_it_was_cut() {
    let router = router();
    let function = create_function(&router, "conversation-size", SIZE_HOOK_SOURCE).await;
    let harness = create_harness(
        &router,
        "conversationsize",
        json!([hook(
            "beforeInvocation",
            "size_reader",
            lambda_target(&function, None)
        )]),
        None,
    )
    .await;

    // (case, padding on each message, the reason the target builds: the count the request
    // carried, the messages the event handed it, and whether those were cut)
    let rows: Vec<(&str, usize, &str)> = vec![
        (
            "a conversation the event carries whole",
            0,
            "3|3|False",
        ),
        (
            "a conversation past the size the event carries",
            PADDING_PER_MESSAGE,
            "3|1|True",
        ),
    ];

    for (case, padding, expected) in rows {
        let frames = invoke_harness(&router, case, &harness, conversation(padding)).await;
        let reported = hook_events(&frames);
        assert_eq!(
            reported,
            vec![(
                "size_reader".to_string(),
                "before_invocation".to_string(),
                "allow".to_string(),
                expected.to_string(),
            )],
            "case {case:?}: expected the target to read {expected:?} out of its own event, got \
             {reported:?}"
        );
    }
}
