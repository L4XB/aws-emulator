// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty, and declared by no module of this crate: this service applies every
//! bound its model declares, so there is no set of unapplied requirements to state.
//!
//! What stood here was a claim that the `@length` MAXIMUM of a sampling rule's matcher
//! members goes unapplied on the wire, with the request served past the framework's
//! constraint walk. The recorded wire of `CreateSamplingRule` and `UpdateSamplingRule`
//! refuses a matcher past its declared maximum in the validation envelope — a `ResourceARN`,
//! a `ServiceType`, a `Host` and an `HTTPMethod` alike — so the walk's own refusal stands and
//! nothing is served past it (`tests/all/sampling_rule_matcher_lengths.rs`).
