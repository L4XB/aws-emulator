// SPDX-License-Identifier: CC0-1.0

//! What a `Route` that names REQUEST MODELS has to carry beside them, and the sentence API
//! Gateway refuses one that does not with.
//!
//! A module of its own under [`crate::state`], because both writers of a route —
//! `CreateRoute` and `UpdateRoute` — store `Route$RequestModels`, so both hold it to one
//! requirement and word the refusal in one sentence. [`crate::state`] re-exports its public
//! items, so a handler reaches them the way it reaches the rest of this service's state
//! helpers.
//!
//! A route's request models are a MAP ("The request models for the route", keyed by a
//! selection key), and what picks the entry an inbound message is validated against is the
//! sibling member `ModelSelectionExpression` — a selection expression whose "result is
//! compared against one or more selection keys to find a matching key" (`SelectionExpression`,
//! `SelectionKey`). So a route carrying models and no expression carries bindings nothing
//! could ever select, and the service refuses the write rather than storing a route the api
//! could never validate a body with. It is the same requirement a ROUTE RESPONSE's response
//! models are held to ([`super::route_response_models`]), in the words API Gateway words the
//! request side in.
//!
//! A map a request sent EMPTY names no model, so it binds nothing and needs nothing to select
//! among: it is accepted whatever the expression, the reading of an empty collection member
//! every other writer in this service applies.
//!
//! The requirement is about the RECORD, so a patch weighs the record it would leave behind:
//! supplying models for a route that carries no expression is refused, and so is clearing the
//! expression of a route whose models stay.

/// How API Gateway words the refusal of a route that names request models with no expression
/// to select one by.
///
/// Fixed text in full: the sentence states what is missing and the two remedies, and
/// interpolates nothing of the request — neither the selection keys the map is keyed on nor
/// the models it names.
pub const MODEL_SELECTION_EXPRESSION_REQUIRED_FOR_REQUEST_MODELS: &str =
    "A model selection expression is empty, yet request models were provided. Please nullify \
     both or provide at least a model selection expression";

/// `Ok(())`, or why this route cannot be stored — the message for the writing operation's
/// `BadRequestException`, 400.
///
/// `names_models` is whether the record ends up carrying ANY request model, and
/// `selects_a_model` whether it carries a model selection expression to pick one by (an
/// expression carried empty is no expression: it asks for the stored one to be removed, which
/// is how every optional string member of this service's patches reads one,
/// [`crate::state::cleared_by_empty`]).
///
/// Shared by every writer of a route, so the create and a later patch cannot differ.
pub fn validate_route_request_models(
    names_models: bool,
    selects_a_model: bool,
) -> Result<(), &'static str> {
    if !names_models || selects_a_model {
        return Ok(());
    }
    Err(MODEL_SELECTION_EXPRESSION_REQUIRED_FOR_REQUEST_MODELS)
}

#[cfg(test)]
mod tests {
    use super::{
        validate_route_request_models, MODEL_SELECTION_EXPRESSION_REQUIRED_FOR_REQUEST_MODELS,
    };

    /// RULE: a route's request models are storable only beside an expression that selects one
    /// of them.
    ///
    /// The rows span what the rule generalises over: whether the record names any model at all
    /// and whether it carries an expression to select one by.
    #[test]
    fn request_models_are_stored_only_beside_an_expression_that_selects_one() {
        let cases: &[(bool, bool, bool)] = &[
            (true, true, true),
            (true, false, false),
            // A route naming no model binds nothing, so it needs nothing to select among.
            (false, false, true),
            (false, true, true),
        ];
        for (names_models, selects_a_model, expected) in cases {
            let validated = validate_route_request_models(*names_models, *selects_a_model);
            assert_eq!(
                validated.is_ok(),
                *expected,
                "case (names models {names_models}, selects a model {selects_a_model}): \
                 expected accepted {expected}, got {validated:?}"
            );
            if !*expected {
                assert_eq!(
                    validated,
                    Err(MODEL_SELECTION_EXPRESSION_REQUIRED_FOR_REQUEST_MODELS),
                    "case (names models {names_models}, selects a model {selects_a_model}): \
                     expected the one refusal sentence, got {validated:?}"
                );
            }
        }
    }
}
