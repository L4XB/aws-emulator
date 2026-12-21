// SPDX-License-Identifier: CC0-1.0

//! The predefined WORKER TYPES this service accepts, and the clause a value outside them is
//! refused with.
//!
//! One statement of that set, because it belongs to the enumerated TYPE
//! (`com.amazonaws.glue#WorkerType`) and not to a member or an operation: every request that
//! names a worker type — a job definition's, a job run's, a session's, a machine learning
//! transform's — is judged against it and refused in one wording.
//!
//! The members that carry a worker type are taken off the boundary's value-set check
//! (`skip_validation` on them in `src/ops/types/`) and judged by the operation that read them,
//! so the set a request is ADMITTED against and the set its refusal ENUMERATES are the same
//! one, and each value is stated in it exactly once.
//!
//! WHAT IS STATED HERE AND WHY. The set is the enumerated type's own values
//! ([`DECLARED_WORKER_TYPES`]), written out in the order the MODEL DECLARES them, because the
//! ORDER is part of the refusal: the layer in front of this service enumerates a value set
//! from its own hash table (`as_glue_clauses_at`, in this module's parent), and two values that
//! share a bucket of that table are listed in the order they were PUSHED onto it, which is the
//! order the type declares them in. The generated, model-derived value set
//! ([`MODEL_DECLARED_WORKER_TYPES`]) is sorted by value text rather than kept in declaration
//! order, so it cannot supply that order — it is read as the DRIFT GUARD instead: a value the
//! model gains that the declaration order above does not hold is accepted and enumerated all
//! the same ([`accepted_worker_types`]), after the ones that do.

use ::smithy_server_runtime::{Refusal, Violation, ViolationKind};

/// `com.amazonaws.glue#WorkerType` as this checkout's model declares it: the GENERATED,
/// model-derived value set, so a value the model gains reaches this set with the model and
/// nothing of the model is re-typed here.
///
/// It is the membership of the type and NOT its order: the generator renders the values sorted
/// by their text. [`DECLARED_WORKER_TYPES`] is what states the order.
pub const MODEL_DECLARED_WORKER_TYPES: &[&str] = crate::ops::types::WORKER_TYPE_VALUES;

/// Every value `com.amazonaws.glue#WorkerType` declares, in the order the model declares them.
///
/// Source: `smithy_query(query="shape", shape="WorkerType")` on this crate's model, whose
/// `values` are these 23 in this order. Written out because the order is not readable off the
/// generated set above, and the order is what the enumerating layer's table is built from (see
/// the module note). The recorded refusal of an unknown worker type lists exactly these values
/// (corpus `simparity-wire-aws-v1`, fixture
/// `glue-gjwr-traj-hand-written-job-definition-refusals` step `task#4`).
pub const DECLARED_WORKER_TYPES: &[&str] = &[
    "Standard",
    "G.1X",
    "G.2X",
    "G.4X",
    "G.8X",
    "G.025X",
    "Z.2X",
    "G.12X",
    "G.16X",
    "R.1X",
    "R.2X",
    "R.4X",
    "R.8X",
    "G.1X.GRAVITON",
    "G.2X.GRAVITON",
    "G.4X.GRAVITON",
    "G.8X.GRAVITON",
    "G.12X.GRAVITON",
    "G.16X.GRAVITON",
    "R.1X.GRAVITON",
    "R.2X.GRAVITON",
    "R.4X.GRAVITON",
    "R.8X.GRAVITON",
];

/// Every `WorkerType` this service accepts, each value ONCE: the type's own values in
/// declaration order ([`DECLARED_WORKER_TYPES`]), then any value the model declares that they
/// do not hold ([`MODEL_DECLARED_WORKER_TYPES`], the drift guard).
///
/// The two are a union and not a concatenation, so a value both state is accepted once and,
/// where a refusal enumerates the set, listed once — which is what makes the stated set the
/// same length as the type.
#[must_use]
pub fn accepted_worker_types() -> Vec<&'static str> {
    let mut accepted: Vec<&'static str> = Vec::with_capacity(
        DECLARED_WORKER_TYPES.len() + MODEL_DECLARED_WORKER_TYPES.len(),
    );
    for value in DECLARED_WORKER_TYPES
        .iter()
        .chain(MODEL_DECLARED_WORKER_TYPES.iter())
        .copied()
    {
        if !accepted.contains(&value) {
            accepted.push(value);
        }
    }
    accepted
}

/// Whether `value` names a worker type this service runs.
///
/// Compared exactly, as a value set is: an enumerated value differs from a value of another
/// case, and the recorded refusal of a worker type that differs only in case shows the
/// service refusing it rather than folding it.
#[must_use]
pub fn is_accepted_worker_type(value: &str) -> bool {
    DECLARED_WORKER_TYPES.contains(&value) || MODEL_DECLARED_WORKER_TYPES.contains(&value)
}

/// The constraint refusal a worker type outside [`accepted_worker_types`] earns at
/// `member_path`, or `None` for a request that named none or named one this service runs.
///
/// AWS's own validation-error envelope over the one clause that fired, naming the value the
/// caller submitted, the member path it was sent at and the value set it had to come from —
/// built through this module's parent `glue_constraint_refusal`, exactly as the sibling
/// check [`super::hash_string_pattern_refusal`] is, so a clause this service states itself
/// reads like one the boundary states for a constraint it does check.
///
/// The value is quoted back under the ceiling every clause of this emulator quotes one under
/// (`service_common::validation::quoted_echo`), so no refusal is sized by the request; the
/// CHECK itself is always made against the bytes the caller sent.
#[must_use]
pub fn worker_type_refusal(member_path: &str, worker_type: Option<&str>) -> Option<String> {
    let value = worker_type?;
    if is_accepted_worker_type(value) {
        return None;
    }
    super::glue_constraint_refusal(&Refusal::Invalid(vec![Violation {
        path: member_path.to_string(),
        kind: ViolationKind::EnumValue(
            accepted_worker_types()
                .into_iter()
                .map(str::to_string)
                .collect(),
        ),
        value: Some(::service_common::validation::quoted_echo(value).into_owned()),
        sensitive: false,
    }]))
    .map(|refused| refused.message)
}
