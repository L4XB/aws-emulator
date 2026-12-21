// SPDX-License-Identifier: CC0-1.0

//! The ONE vector this emulator computes for a text, read by every plane that holds or
//! answers one.
//!
//! NO EMBEDDING MODEL RUNS IN THIS EMULATOR, and nothing here pretends one does. What this
//! module computes is the classical TERM-FREQUENCY vector of the vector-space model
//! (Salton, Wong and Yang, *A Vector Space Model for Automatic Indexing*, 1975): the text's
//! own terms, counted, projected into the requested number of values by the hashing trick
//! (Weinberger et al., *Feature Hashing for Large Scale Multitask Learning*, 2009 — the
//! construction scikit-learn's `HashingVectorizer` computes) and, where the caller asks for
//! a unit vector, L2-normalised. The hash chooses WHICH coordinate a term occupies and
//! nothing else: what the vector carries is the term distribution of the text itself.
//!
//! What that gives a reader is the geometry a vector store's geometry is for, over the
//! lexical signal rather than a learned one: one text always has one vector, two texts that
//! share terms are close under the cosine metric and two that share none are orthogonal,
//! every value is finite, and a unit vector's values lie in `-1..=1`. It is NOT what a
//! trained embedding model would produce — lexical overlap is a weaker signal than a learned
//! embedding's — and every caller says so where it reports one.
//!
//! It lives HERE because more than one plane needs the same vector for the same text: the
//! Bedrock knowledge base indexes a crawled document by it, its retrieval ranks a query
//! against it, and the Bedrock Runtime answers it where AWS publishes an embedding. On AWS a
//! knowledge base builds its index by invoking the embedding model through that very runtime
//! surface, so the two agreeing is the emulator's own version of that: a vector a client
//! computes for a text and the vector the index holds for the same text are one vector
//! rather than two that could drift.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// The coordinate of `term` in a vector of `dimension` values.
///
/// The hashing trick: the term's hash picks the coordinate it contributes to. The hash is
/// the standard library's (`DefaultHasher`, fixed-seeded), so one term has one coordinate in
/// every process and the vectors of two planes agree.
#[must_use]
pub fn term_coordinate(term: &str, dimension: usize) -> usize {
    let mut hasher = DefaultHasher::new();
    term.to_lowercase().hash(&mut hasher);
    let dimension = u64::try_from(dimension).unwrap_or(1).max(1);
    usize::try_from(hasher.finish() % dimension).unwrap_or(0)
}

/// The term-frequency vector of `text` in `dimension` values, unit-length where `normalize`
/// asks for it.
///
/// A term is a run of alphanumeric characters, lowercased, and its count is what it
/// contributes to its coordinate ([`term_coordinate`]). `normalize` is what the caller's own
/// surface asks for: a vector store compares term DISTRIBUTIONS rather than document lengths,
/// so an index holds the unit vector, while a caller that asked for the raw counts gets
/// them.
///
/// A text carrying no term at all occupies the coordinate of the empty term, so its vector
/// is never the zero vector — the thing a vector store requires of a vector beside its
/// dimension — and a text and the empty text are still told apart by their other
/// coordinates.
///
/// `dimension` is the CALLER's, read off its own stored or published state (a bound index's
/// declared dimension, a published model's vector size), never off a request: what this
/// allocates is therefore bounded by that state.
#[must_use]
pub fn term_frequency_vector(text: &str, dimension: usize, normalize: bool) -> Vec<f32> {
    let mut weights = vec![0.0_f32; dimension];
    if dimension == 0 {
        return weights;
    }
    let mut terms = 0_usize;
    for term in text.split(|character: char| !character.is_alphanumeric()) {
        if term.is_empty() {
            continue;
        }
        if let Some(weight) = weights.get_mut(term_coordinate(term, dimension)) {
            *weight += 1.0;
        }
        terms += 1;
    }
    if terms == 0 {
        // A text with no terms is still a text: it occupies the coordinate of the empty
        // term, so its vector has a norm rather than being the zero vector.
        if let Some(weight) = weights.get_mut(term_coordinate("", dimension)) {
            *weight = 1.0;
        }
    }
    if normalize {
        // L2-normalised, which is what makes the cosine metric compare term distributions
        // rather than text lengths.
        let norm = weights
            .iter()
            .map(|weight| weight * weight)
            .sum::<f32>()
            .sqrt();
        if norm > 0.0 {
            for weight in &mut weights {
                *weight /= norm;
            }
        }
    }
    weights
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cosine of two unit vectors, which is what a vector store compares them by.
    fn cosine(left: &[f32], right: &[f32]) -> f32 {
        left.iter().zip(right).map(|(a, b)| a * b).sum()
    }

    /// RULE: a vector carries the number of values the caller asked for, is a function of
    /// the text alone, is never the zero vector, and its values lie in -1..=1 when it is
    /// unit-length.
    #[test]
    fn a_vector_is_the_texts_own_terms_in_the_requested_number_of_values() {
        // (case, the text, the dimension)
        let rows: [(&str, &str, usize); 5] = [
            ("a sentence", "a cat sat on the mat", 1024),
            ("the same words, fewer values", "a cat sat on the mat", 256),
            ("one term", "cat", 8),
            ("no term at all", "!!! ???", 16),
            ("the empty text", "", 16),
        ];
        for (case, text, dimension) in rows {
            let vector = term_frequency_vector(text, dimension, true);
            assert_eq!(
                vector.len(),
                dimension,
                "case {case:?}: expected {dimension} values, got {}",
                vector.len()
            );
            assert!(
                vector.iter().all(|value| value.is_finite()),
                "case {case:?}: every value is finite, got {vector:?}"
            );
            assert!(
                vector.iter().any(|value| *value != 0.0),
                "case {case:?}: a vector is never the zero vector"
            );
            assert!(
                vector.iter().all(|value| (-1.0..=1.0).contains(value)),
                "case {case:?}: a unit vector's values lie in -1..=1, got {vector:?}"
            );
            assert_eq!(
                term_frequency_vector(text, dimension, true),
                vector,
                "case {case:?}: one text has one vector"
            );
        }
    }

    /// RULE: two texts that share terms are close under the cosine metric and two that share
    /// none are orthogonal — the geometry the vector is computed for.
    #[test]
    fn texts_that_share_terms_are_close_and_texts_that_share_none_are_orthogonal() {
        let base = term_frequency_vector("the quick brown fox jumps over the lazy dog", 512, true);
        let overlapping = term_frequency_vector("the quick brown fox naps", 512, true);
        let disjoint = term_frequency_vector("entirely unrelated wording", 512, true);
        let near = cosine(&base, &overlapping);
        let far = cosine(&base, &disjoint);
        assert!(
            near > far,
            "case \"shared terms\": expected the overlapping text to score above the disjoint \
             one, got {near} and {far}"
        );
        assert!(
            (cosine(&base, &base) - 1.0).abs() < 1e-4,
            "case \"the same text\": a unit vector's cosine with itself is 1, got {}",
            cosine(&base, &base)
        );
        assert!(
            far.abs() < 1e-6,
            "case \"no shared term\": expected orthogonal vectors, got {far}"
        );
    }

    /// RULE: a caller that asked for the raw counts gets them — the same coordinates, scaled
    /// by nothing.
    #[test]
    fn an_unnormalized_vector_carries_the_term_counts() {
        let counted = term_frequency_vector("cat cat dog", 64, false);
        let total: f32 = counted.iter().sum();
        assert!(
            (total - 3.0).abs() < 1e-6,
            "case \"three terms\": expected the counts to sum to 3, got {total}"
        );
        let unit = term_frequency_vector("cat cat dog", 64, true);
        let norm: f32 = unit.iter().map(|value| value * value).sum::<f32>().sqrt();
        assert!(
            (norm - 1.0).abs() < 1e-6,
            "case \"three terms, normalized\": expected a unit vector, got a norm of {norm}"
        );
    }
}
