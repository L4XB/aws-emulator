// SPDX-License-Identifier: CC0-1.0

//! The per-token log-probabilities a chat completion carries when its body asks for them.
//!
//! Both inference surfaces "pass the request body to the model without modification", so
//! the body's own members are the chat completion protocol's: `logprobs` asks for the score
//! of every token that was served and `top_logprobs` for how many ranked alternatives each
//! of those tokens is reported beside. What that protocol answers is one entry per generated
//! token under `choices[].logprobs.content[]` — the token's text, its score, its bytes and
//! exactly as many `{token, logprob}` alternatives as were asked for — so that is what
//! [`token_logprob_entries`] builds, from the very tokens the completion served.
//!
//! `top_logprobs` is "an integer between 0 and [`MAX_TOP_LOGPROBS`]", so a body asking for
//! more alternatives than one token can be reported with is refused with the sentence that
//! states the request's own number and the maximum ([`sample_logprobs_over_limit`]) rather
//! than served with fewer than it asked for.
//!
//! NO LANGUAGE MODEL RUNS IN THIS EMULATOR, so there is no learned distribution to read a
//! score off, and nothing here invents one: every score is the log-probability of a token
//! under the MAXIMUM-ENTROPY distribution over the vocabulary this service speaks
//! ([`super::uniform_vocabulary_logprob`]) — the distribution of a model that has learned
//! nothing, and the only one that can be stated without one — exactly as the scores a
//! `computeLogprobs` operation serves are. Under that distribution every token of the vocabulary is equally likely, so a served token's score
//! equals each of its alternatives' and no alternative is ranked above the token that was
//! served.
//!
//! Everything about the ENTRIES is real and computed from what was served: there is exactly
//! one per token the completion accounted for, in the order those tokens were served, and
//! each carries the text and the bytes that token really decodes to.

use ::serde_json::{json, Value};

use super::prompt_logprobs::{ranked_candidate_ids, uniform_vocabulary_logprob};
use super::sampled_tokens::decode_bytes;

/// The most ranked alternatives one served token may be reported with.
///
/// The chat completion protocol documents `top_logprobs` as an integer between 0 and 20,
/// so 20 is the protocol's own maximum rather than a limit this emulator chose, and it is
/// what a body asking for more is refused against.
pub const MAX_TOP_LOGPROBS: i64 = 20;

/// The sampling parameter a body's `top_logprobs` sets, as the refusal below names it.
const SAMPLE_LOGPROBS_PARAMETER: &str = "logprobs";

/// How a body asking for more alternatives per token than the protocol allows is refused:
/// the number it asked for and the maximum it was measured against.
///
/// The requested number is the body's own; the maximum is the service's
/// ([`MAX_TOP_LOGPROBS`]).
#[must_use]
pub fn sample_logprobs_over_limit(requested: i64) -> String {
    format!(
        "Requested sample logprobs of {requested}, which is greater than max allowed: \
         {MAX_TOP_LOGPROBS} (parameter={SAMPLE_LOGPROBS_PARAMETER}, value={requested})"
    )
}

/// The parameter a refusal of the requested alternative count reports itself against, as
/// the in-band error event carries it.
#[must_use]
pub fn sample_logprobs_parameter() -> &'static str {
    SAMPLE_LOGPROBS_PARAMETER
}

/// One `choices[].logprobs.content[]` entry per token of `tokens`, in the order they were
/// served, each reported beside `alternatives` ranked candidates.
///
/// The entry is the protocol's: the text the token decodes to, its score, the bytes it is,
/// and the alternatives it was chosen among — which always include the token that WAS
/// served, so a client comparing a token's score with its best candidate always has it.
#[must_use]
pub fn token_logprob_entries(tokens: &[i32], alternatives: usize) -> Vec<Value> {
    let logprob = uniform_vocabulary_logprob();
    tokens
        .iter()
        .map(|token| {
            let mut entry = scored_token(*token, logprob);
            if let Some(entry) = entry.as_object_mut() {
                entry.insert(
                    "top_logprobs".to_string(),
                    Value::Array(ranked_alternatives(*token, alternatives, logprob)),
                );
            }
            entry
        })
        .collect()
}

/// One scored token, as both an entry and an alternative carry it: what the token decodes
/// to, in text and in bytes, and the score it was served with.
fn scored_token(token: i32, logprob: f64) -> Value {
    let bytes = decode_bytes(&[token]).unwrap_or_default();
    json!({
        "token": String::from_utf8_lossy(&bytes).into_owned(),
        "logprob": logprob,
        "bytes": bytes,
    })
}

/// The `alternatives` candidates `token` is reported beside, the served token first.
///
/// The candidate ids are the ones [`ranked_candidate_ids`] states for every surface of this
/// service, so a served token and a scored prompt position are reported beside the same
/// set; what this adds is the chat completion protocol's own entry shape.
fn ranked_alternatives(token: i32, alternatives: usize, logprob: f64) -> Vec<Value> {
    ranked_candidate_ids(token, alternatives)
        .into_iter()
        .map(|candidate| scored_token(candidate, logprob))
        .collect()
}
