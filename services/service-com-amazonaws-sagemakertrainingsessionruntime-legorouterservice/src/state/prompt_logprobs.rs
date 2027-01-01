// SPDX-License-Identifier: CC0-1.0

//! The per-token log-probabilities a completed `computeLogprobs` operation serves.
//!
//! `ComputeLogprobsConfig` asks for the scores of "the input prompt whose token
//! log-probabilities will be computed", and `ComputeLogprobsResult$logprobs` — "the
//! per-token log-probabilities for the input prompt", `@required` — is what carries them:
//! one score per prompt token, each the log-probability of that token GIVEN the tokens
//! before it.
//!
//! NO LANGUAGE MODEL RUNS IN THIS EMULATOR, so there is no learned conditional
//! distribution to read a score off, and nothing here invents one. What is reported is the
//! log-probability of a token under the MAXIMUM-ENTROPY conditional distribution over the
//! vocabulary this service speaks — the distribution of a model that has learned nothing,
//! and the only one that can be stated without one. It is `ln(1 / V)` over the
//! [`VOCABULARY_TOKENS`] that vocabulary holds: a real number computed from the real
//! vocabulary, never a value drawn from a digest, a counter, a word list or the prompt's
//! own ids, so no score here is dressed up as inference a forward pass performed.
//!
//! The FIRST token of a prompt has no preceding token to be conditioned on, so no
//! conditional probability is defined for it and none is reported: `DoubleList` is a list
//! of plain `Double` and carries no absence of its own, so the missing score travels as
//! the non-finite double that JSON renders as `null` ([`NO_CONTEXT_LOGPROB`]).
//!
//! Everything about the LIST is real and computed from the request: there is exactly one
//! entry per prompt token counted across every chunk, in prompt order, so the same token
//! sequence split into different chunks is scored identically — how a prompt is chunked is
//! framing, not content ("the ordered list of encoded text chunks forming the input
//! sequence", `ModelInput$chunks`).
//!
//! A `sample` operation asks for the very same prompt scores through
//! `SampleConfig$includePromptLogprobs` and `SampleConfig$topkPromptLogprobs`, so it is
//! served from here too ([`scored_prompt_logprobs`] and [`topk_prompt_logprobs`]) rather
//! than from a second set of numbers: the two surfaces then agree on any one prompt, which
//! they must, because they are reporting one distribution.

use crate::ops::types::{ModelInput, TokenLogprob};

/// How many tokens the vocabulary this service speaks holds.
///
/// Every token id this service serves is drawn from the `cl100k_base` encoding the
/// tokenizer crate ships (see [`super::sampled_tokens`]), whose published vocabulary is
/// 100,256 byte-pair tokens — the ids `0..=100_255`, before the special markers an
/// ordinary encoding never emits. It is the support of the distribution a score below is
/// taken under, so it is stated once here rather than at each use.
pub const VOCABULARY_TOKENS: u32 = 100_256;

/// The score a prompt's FIRST token carries: a non-finite double, which is how a list of
/// plain `Double` says "no value here" and what a JSON body renders as `null`.
///
/// A log-probability is conditional on the tokens before it, and the first token of a
/// prompt has none, so there is no number to report for it — not a zero, which would claim
/// certainty, and not a score invented to fill the slot.
pub const NO_CONTEXT_LOGPROB: f64 = f64::NAN;

/// The most `{tokenId, logprob}` entries one response may carry across all of its rows.
///
/// A top-k report holds one row per scored prompt token and one entry per candidate asked
/// for, so its size is the PRODUCT of two things the request chooses: without a ceiling on
/// that product a short body asks for an unbounded response. A million entries is far above
/// any client working set — twenty candidates for a fifty-thousand-token prompt, well past
/// the context window of the models this service adapts — and is a bound this emulator
/// chooses rather than one AWS publishes. A request over it is refused rather than served
/// with fewer rows than it asked for
/// ([`super::topk_prompt_logprobs_over_limit`]).
pub const MAX_TOPK_PROMPT_ENTRIES: usize = 1_000_000;

/// The log-probability of one token under the maximum-entropy (uniform) distribution over
/// the vocabulary: `ln(1 / V)`, a finite negative double.
///
/// Computed rather than written down, from [`VOCABULARY_TOKENS`].
#[must_use]
pub fn uniform_vocabulary_logprob() -> f64 {
    -f64::from(VOCABULARY_TOKENS).ln()
}

/// How many tokens `prompt` carries, as a count of scores to report: the token ids of
/// every chunk, in order.
#[must_use]
pub fn prompt_logprob_count(prompt: &ModelInput) -> usize {
    prompt.chunks.iter().map(|chunk| chunk.tokens.len()).sum()
}

/// The token ids `prompt` carries, in prompt order, across every chunk of it.
///
/// The chunking is framing rather than content, so this is the one sequence every score
/// below is taken over.
#[must_use]
pub fn prompt_tokens(prompt: &ModelInput) -> Vec<i32> {
    prompt
        .chunks
        .iter()
        .flat_map(|chunk| chunk.tokens.iter().copied())
        .collect()
}

/// The per-token log-probabilities of `prompt`: one entry per token across all of its
/// chunks, the first without a score ([`NO_CONTEXT_LOGPROB`]) and every later one the
/// score this emulator can state ([`uniform_vocabulary_logprob`]).
///
/// The list is as long as the prompt that was accepted — a count of the chunks' own token
/// lists, never a number the request named — so the answer is bounded by the request.
#[must_use]
pub fn prompt_logprobs(prompt: &ModelInput) -> Vec<f64> {
    let scored = uniform_vocabulary_logprob();
    (0..prompt_logprob_count(prompt))
        .map(|index| {
            if index == 0 {
                NO_CONTEXT_LOGPROB
            } else {
                scored
            }
        })
        .collect()
}

/// The scores of the prompt POSITIONS THAT HAVE ONE: every prompt token after the first,
/// in prompt order, each a finite log-probability.
///
/// The same numbers [`prompt_logprobs`] reports, without the leading position that has no
/// preceding token to be conditioned on — so a prompt of `N` tokens has `N - 1` scores here
/// and they are, position for position, the entries `1..N` of the list the sibling surface
/// serves for the identical prompt.
#[must_use]
pub fn scored_prompt_logprobs(prompt: &ModelInput) -> Vec<f64> {
    prompt_logprobs(prompt).into_iter().skip(1).collect()
}

/// The most candidates one position can be reported beside: there are only this many
/// tokens in the vocabulary to rank, so a request for more asks for candidates that do not
/// exist.
#[must_use]
pub fn max_topk_candidates() -> usize {
    usize::try_from(VOCABULARY_TOKENS).unwrap_or(usize::MAX)
}

/// The `candidates` token ids one position is reported beside, the position's own token
/// first and then the lowest vocabulary ids.
///
/// Under the maximum-entropy distribution every token of the vocabulary carries the same
/// score, so there is no ordering among them to read a "most likely" set off: what is
/// reported is the token that is actually at the position, then the lowest ids beside it,
/// which is a stated choice rather than a ranking invented for a distribution no model
/// produced. The token itself is always among them, so a client comparing a position's
/// score with its own candidate entry always has it, and the vocabulary bounds how many
/// distinct candidates there can be.
#[must_use]
pub fn ranked_candidate_ids(token: i32, candidates: usize) -> Vec<i32> {
    let vocabulary = i32::try_from(VOCABULARY_TOKENS).unwrap_or(i32::MAX);
    ::std::iter::once(token)
        .chain((0..vocabulary).filter(move |candidate| *candidate != token))
        .take(candidates)
        .collect()
}

/// The top-`candidates` log-probabilities per scored prompt position: one row per prompt
/// token after the first, each row `candidates` `{tokenId, logprob}` entries ranked best
/// first.
///
/// The rows are the positions [`scored_prompt_logprobs`] scores, so the two lists line up
/// entry for entry, and each row carries its own position's token
/// ([`ranked_candidate_ids`]) — whose entry therefore equals the position's own score, and
/// no candidate's score is above it, because one distribution is being reported.
///
/// How big the report can get is bounded here, at the allocation itself, and refused at the
/// submit before it gets this far (`validate_sample_operation_config`): a position is
/// reported beside at most [`max_topk_candidates`] candidates, and the rows stop once
/// [`MAX_TOPK_PROMPT_ENTRIES`] entries have been built, so neither count a request chooses
/// nor their product can drive this without limit. An accepted configuration never reaches
/// either bound, because the submit refused everything past them.
#[must_use]
pub fn topk_prompt_logprobs(prompt: &ModelInput, candidates: usize) -> Vec<Vec<TokenLogprob>> {
    let logprob = uniform_vocabulary_logprob();
    let candidates = candidates.min(max_topk_candidates());
    let rows = MAX_TOPK_PROMPT_ENTRIES / candidates.max(1);
    prompt_tokens(prompt)
        .into_iter()
        .skip(1)
        .take(rows)
        .map(|token| {
            ranked_candidate_ids(token, candidates)
                .into_iter()
                .map(|token_id| TokenLogprob {
                    token_id,
                    logprob,
                })
                .collect()
        })
        .collect()
}
