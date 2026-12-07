// SPDX-License-Identifier: CC0-1.0

//! Why an integration response declares no PARAMETER MAPPING, and the sentence API Gateway
//! refuses one with.
//!
//! A module of its own under [`crate::state`], because more than one operation writes
//! `IntegrationResponse$ResponseParameters` — `CreateIntegrationResponse` and
//! `UpdateIntegrationResponse` — so both hold a mapping to one requirement and word the
//! refusal in one sentence. [`crate::state`] re-exports every public item here, so a handler
//! reaches them the way it reaches the rest of this service's state helpers.
//!
//! A parameter mapping TRANSFORMS the response a client reads, and API Gateway performs that
//! transformation for apis of ONE protocol type: "Supported only for HTTP APIs. You use
//! response parameters to transform the HTTP response from a backend integration before
//! returning the response to clients" (`Integration$ResponseParameters`). An integration
//! response is a resource of the OTHER protocol — it belongs to the two-way WebSocket model,
//! and the reply a WebSocket client reads is a frame, which carries no parameter a mapping
//! could fill — so a mapping declared on one names a transformation nothing would ever
//! perform, whatever expression it is written with. API Gateway refuses it at the write rather
//! than storing a mapping it would not carry out, and the refusal names the mapping that
//! cannot be performed ([`super::parameter_mapping::invalid_mapping_expression_message`]).
//!
//! The same reason refuses the mappings a `RouteResponse` declares on an api of another
//! protocol ([`super::route_response_parameters`]); the sentence differs because it is the one
//! each operation answers with. A map a request sent EMPTY, and one whose every entry was
//! carried empty, declare no mapping at all ([`super::parameter_mapping::stored_parameters`]),
//! so they ask for no transformation and are accepted — the record holds no parameter either
//! way.
//!
//! The mapping languages this service DOES carry out are read elsewhere: the
//! `<action>:<header|querystring|path>.<location>` one an HTTP api's integration transforms a
//! call with is [`super::parameter_mapping`]'s, and the
//! `integration.request.{location}.{name}` one a WebSocket integration maps a REQUEST with is
//! `crate::service::websocket::parameters`'.

use std::collections::BTreeMap;

/// `Ok(())`, or why this integration response's parameter mappings cannot be stored — the
/// message for the writing operation's `BadRequestException`.
///
/// `parameters` is the map the record would CARRY (the entries that name a source at all, as
/// [`super::parameter_mapping::stored_parameters`] reads them), so a declaration of nothing is
/// accepted and any mapping at all is refused, for the reason the module docs state. The
/// refusal names the mapping read FIRST in key order, so the sentence a map of several draws
/// does not depend on the order they were written in.
///
/// Shared by every writer of an integration response, so the create and a later patch cannot
/// differ; a patch weighs the merged map, since it is the integration response as it ends up
/// that has to hold together.
pub fn validate_integration_response_parameters(
    parameters: &BTreeMap<String, String>,
) -> Result<(), String> {
    match parameters.keys().next() {
        Some(mapping) => Err(
            super::parameter_mapping::invalid_mapping_expression_message(mapping),
        ),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mapping_declared_on_an_integration_response_is_refused_and_names_itself() {
        // Rows span the mapping languages a caller can write an entry in — the one the
        // member's own documentation describes, the one an HTTP api's integrations are
        // transformed with, the one a WebSocket integration maps a request with, and a bare
        // parameter name — and the forms a value takes. Each is refused, and each refusal
        // names the mapping the request declared.
        let cases: &[(&str, &str, &str)] = &[
            (
                "a method response header mapped from the integration's response",
                "method.response.header.x-trace",
                "integration.response.header.x-trace",
            ),
            (
                "a method response header mapped from a static value",
                "method.response.header.x-source",
                "'mock'",
            ),
            (
                "a mapping of the HTTP api's transformation language",
                "append:header.x-trace",
                "'mock'",
            ),
            (
                "a mapping of the WebSocket request language",
                "integration.response.header.x-trace",
                "'mock'",
            ),
            ("a bare parameter name", "x-trace", "'mock'"),
        ];
        for (case, key, value) in cases {
            let parameters = BTreeMap::from([((*key).to_string(), (*value).to_string())]);
            let weighed = validate_integration_response_parameters(&parameters);
            assert_eq!(
                weighed,
                Err(super::super::parameter_mapping::invalid_mapping_expression_message(key)),
                "case {case:?}: expected the mapping {key:?} refused by name, got {weighed:?}"
            );
        }
    }

    #[test]
    fn a_map_that_declares_no_mapping_asks_for_no_transformation_and_is_accepted() {
        // Rows span the ways a request declares nothing: a map it sent empty, and one whose
        // every entry was carried with no source behind it, which the one reader of a
        // parameter map keeps no key for.
        let cases: &[(&str, BTreeMap<String, String>)] = &[
            ("a map the request sent empty", BTreeMap::new()),
            (
                "a map whose every entry was carried empty",
                super::super::parameter_mapping::stored_parameters([
                    ("method.response.header.x-cleared".to_string(), String::new()),
                    ("method.response.header.x-also".to_string(), String::new()),
                ]),
            ),
        ];
        for (case, parameters) in cases {
            let weighed = validate_integration_response_parameters(parameters);
            assert_eq!(
                weighed,
                Ok(()),
                "case {case:?}: expected a declaration of nothing accepted, got {weighed:?}"
            );
        }
    }

    #[test]
    fn the_refusal_of_a_map_of_several_names_the_first_mapping_in_key_order() {
        let parameters = BTreeMap::from([
            ("method.response.header.z-last".to_string(), "'z'".to_string()),
            ("method.response.header.a-first".to_string(), "'a'".to_string()),
        ]);
        let weighed = validate_integration_response_parameters(&parameters);
        assert_eq!(
            weighed,
            Err(super::super::parameter_mapping::invalid_mapping_expression_message(
                "method.response.header.a-first"
            )),
            "case {:?}: expected the refusal to name the mapping first in key order, got \
             {weighed:?}",
            "a map declaring two mappings"
        );
    }
}
