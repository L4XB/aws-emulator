// SPDX-License-Identifier: CC0-1.0

//! Every rule an integration's stored configuration has to satisfy, and the sentence each
//! refusal carries.
//!
//! Which members name what the integration invokes, the payload format its type supports,
//! the connection a private integration connects through and the variables its selection
//! expression may name: one statement of each, shared by both writers of an integration
//! (`CreateIntegration` and `UpdateIntegration`), so the create and the patch cannot
//! disagree about any of them. [`super`] re-exports every public item here, so a handler
//! reaches each name as `crate::state::…`.

use super::*;

/// `Ok(())`, or why this integration's payload format version cannot be stored — the
/// message for the operation's `BadRequestException`.
///
/// One rule, straight from `Integration$PayloadFormatVersion`: "Supported values for
/// Lambda proxy integrations are 1.0 and 2.0. For all other integrations, 1.0 is the
/// only supported value." A Lambda proxy integration is the `AWS_PROXY` type invoking a
/// function, so an `AWS_PROXY` integration that names an AWS service action through an
/// `IntegrationSubtype` instead is one of the "all other integrations". The two versions are
/// the two shapes of the HTTP api's integration EVENT ("Required for HTTP APIs", the member's
/// own clause), so on an api of any other protocol the later one names no payload format at
/// all and `1.0` is the whole of what such an api's integration may carry.
///
/// The refusal is worded for what the request got wrong. An integration naming an
/// `IntegrationSubtype` names the OPERATION to invoke, and no such operation has any
/// behaviour for a payload other than 1.0, so API Gateway refuses the operation rather than
/// the version ([`integration_subtype::unsupported_subtype_operation_message`]). For every
/// other integration it is the version member that is wrong, and API Gateway draws two
/// sentences there: a version it RECOGNISES ([`LAMBDA_PROXY_PAYLOAD_FORMAT_VERSIONS`], the
/// two the member documents) that the requested `IntegrationType` has no behaviour for is
/// refused as unsupported FOR THAT TYPE ([`unsupported_payload_format_version_for_type`]),
/// while a value naming no version the service knows at all is refused as the unknown value
/// it is ([`unsupported_payload_format_version`]) — which is the difference between a caller
/// that configured a real version on the wrong type and one that sent a version that does
/// not exist.
pub fn validate_payload_format_version(
    protocol_type: &str,
    integration_type: &str,
    integration_subtype: Option<&str>,
    payload_format_version: Option<&str>,
) -> Result<(), String> {
    let Some(version) = payload_format_version else {
        return Ok(());
    };
    // The LATER payload format is a format of the HTTP api event only: "Required for HTTP
    // APIs" (`Integration$PayloadFormatVersion`) is the member's own clause, and the two
    // versions it documents are the two shapes of that event. An api of any other protocol
    // delivers the event ITS protocol defines, so `2.0` names no payload format such an api
    // has at all — not a format its integration type cannot carry — and it is refused as the
    // unknown value it is there ([`unsupported_payload_format_version`]).
    if protocol_type != HTTP_PROTOCOL_TYPE && version != ONLY_PAYLOAD_FORMAT_VERSION {
        return Err(unsupported_payload_format_version(version));
    }
    let supported = if is_lambda_proxy_integration(integration_type, integration_subtype) {
        LAMBDA_PROXY_PAYLOAD_FORMAT_VERSIONS
    } else {
        &[ONLY_PAYLOAD_FORMAT_VERSION]
    };
    if !supported.contains(&version) {
        if let Some(subtype) = service_action_subtype(integration_type, integration_subtype) {
            return Err(integration_subtype::unsupported_subtype_operation_message(
                subtype,
            ));
        }
        if LAMBDA_PROXY_PAYLOAD_FORMAT_VERSIONS.contains(&version) {
            return Err(unsupported_payload_format_version_for_type(
                version,
                integration_type,
            ));
        }
        return Err(unsupported_payload_format_version(version));
    }
    Ok(())
}

/// API Gateway's sentence for a `PayloadFormatVersion` naming no version the service knows.
///
/// The FIXED text is "Unsupported PayloadFormatVersion: "; the one variable part is the value
/// the request sent for the member, copied as written — the sentence names neither the
/// `IntegrationType` nor the versions that type supports, because the value names no version
/// of any type.
pub fn unsupported_payload_format_version(version: &str) -> String {
    format!("Unsupported PayloadFormatVersion: {version}")
}

/// API Gateway's sentence for a `PayloadFormatVersion` the service knows that the requested
/// `IntegrationType` has no behaviour for — "Supported values for Lambda proxy integrations
/// are 1.0 and 2.0. For all other integrations, 1.0 is the only supported value"
/// (`Integration$PayloadFormatVersion`).
///
/// The FIXED text is "PayloadFormatVersion " and " is not supported for integration of type ";
/// the variable parts are the version and the integration type, both as the request wrote
/// them. It is the version-for-this-type refusal rather than the unknown-value one, so a
/// caller that configured a real version on a type that cannot carry it is told which type
/// refused it.
pub fn unsupported_payload_format_version_for_type(version: &str, integration_type: &str) -> String {
    format!(
        "PayloadFormatVersion {version} is not supported for integration of type \
         {integration_type}"
    )
}

/// The one `IntegrationType` that names no endpoint, from `INTEGRATION_TYPE_VALUES`:
/// "MOCK: for integrating the route or method request with API Gateway as a 'loopback'
/// endpoint without invoking any backend."
pub const MOCK_INTEGRATION_TYPE: &str = "MOCK";

/// The `IntegrationType` of a custom integration with an HTTP endpoint, from
/// `INTEGRATION_TYPE_VALUES`: "HTTP: for integrating the route or method request with an HTTP
/// endpoint" (`CreateIntegration$IntegrationType`).
pub const HTTP_INTEGRATION_TYPE: &str = "HTTP";

/// The `IntegrationType`s that invoke their endpoint over HTTP, so the integration CALLS that
/// endpoint with a method of its own.
///
/// Both of them name "an HTTP endpoint" (`CreateIntegration$IntegrationType`, for `HTTP` and
/// for `HTTP_PROXY`), which is reached by a method and a URL together: the URL is the endpoint
/// and the method is the operation of it the integration performs. The other values name no
/// endpoint to call with a method — a Lambda proxy integration is invoked through Lambda's own
/// Invoke action, whose method the service supplies ([`default_integration_method`]), an
/// integration naming an `IntegrationSubtype` or an `AWS` one invokes the service action its
/// subtype or URI addresses, and `MOCK` invokes nothing at all.
pub const HTTP_ENDPOINT_INTEGRATION_TYPES: &[&str] =
    &[HTTP_INTEGRATION_TYPE, HTTP_PROXY_INTEGRATION_TYPE];

/// How API Gateway words the refusal of an integration that calls an HTTP endpoint without
/// stating the method it calls it with.
///
/// The FIXED text is "HttpMethod parameter method must be specified for integrationType "; the
/// one variable part is the integration type, which THIS sentence spells without the separator
/// the modelled enum writes it with — the service names the value rather than the member's
/// spelling of it.
pub fn missing_integration_method_message(integration_type: &str) -> String {
    format!(
        "HttpMethod parameter method must be specified for integrationType {}",
        integration_type.replace(INTEGRATION_TYPE_SEPARATOR, "")
    )
}

/// What separates the words of an `IntegrationType` value as the modelled enum writes it
/// (`AWS_PROXY`, `HTTP_PROXY`), and which the refusal above drops.
const INTEGRATION_TYPE_SEPARATOR: char = '_';

/// The `ConnectionType` of a private integration, from `CONNECTION_TYPE_VALUES`: the
/// one that connects through a VPC link and so needs the link's id.
pub const VPC_LINK_CONNECTION_TYPE: &str = "VPC_LINK";

/// How API Gateway words the refusal of a `ConnectionId` declared on a connection that is not
/// a private one.
///
/// The FIXED text is " ConnectionType does not support connection ids."; the one variable part
/// is the connection type the integration declares, named at the front and spelled as the
/// request spelled it — so a caller is told which of the two members the service read as
/// conflicting with the other.
pub fn unsupported_connection_id_message(connection_type: &str) -> String {
    format!("{connection_type} ConnectionType does not support connection ids.")
}

/// Every `IntegrationType` an api whose protocol is not WebSocket may be associated
/// with: the values of the modelled enum that [`WEBSOCKET_ONLY_INTEGRATION_TYPES`] does
/// not claim, in the enum's own order.
///
/// Those are exactly the two the member documents as proxy integrations — "also
/// referred to as a Lambda proxy integration" (`AWS_PROXY`) and "also referred to as the
/// HTTP proxy integration" (`HTTP_PROXY`) — which is what the refusal below calls them.
pub fn non_websocket_integration_types() -> Vec<&'static str> {
    wire::INTEGRATION_TYPE_VALUES
        .iter()
        .copied()
        .filter(|value| !WEBSOCKET_ONLY_INTEGRATION_TYPES.contains(value))
        .collect()
}

/// `Ok(())`, or why an api of this `ProtocolType` cannot be associated with an
/// integration of this `IntegrationType` — the message for the operation's
/// `BadRequestException`.
///
/// One rule: an api supports only the integration types its own protocol has behaviour
/// for, and the three the member's documentation marks "Supported only for WebSocket
/// APIs" ([`WEBSOCKET_ONLY_INTEGRATION_TYPES`]) are therefore not ones an api of any
/// other protocol may carry. The refusal names the types that api MAY be associated
/// with (see [`non_websocket_integration_types`]) rather than the value it refused, so
/// what the caller has to send instead is in the message.
///
/// Every writer of an integration routes through here — the create, the update and an
/// import — so the gate and its wording cannot differ between them.
pub fn validate_integration_type_for_protocol(
    protocol_type: &str,
    integration_type: &str,
) -> Result<(), String> {
    if protocol_type == WEBSOCKET_PROTOCOL_TYPE
        || !WEBSOCKET_ONLY_INTEGRATION_TYPES.contains(&integration_type)
    {
        return Ok(());
    }
    Err(format!(
        "Currently, an API with a protocol type of {protocol_type} may only be \
         associated with proxy integrations ({})",
        non_websocket_integration_types().join(", ")
    ))
}

/// The integration configuration a write would store, as the rules below read it: the members
/// whose VALUES have to hold together, named rather than ordered so a caller cannot pass two of
/// them the wrong way round.
///
/// A writer fills it from what the integration would END UP as — the create from its request
/// and the defaults it resolves, the patch from the merged record — so every rule is weighed
/// against the record the api would carry.
#[derive(Debug, Clone, Copy, Default)]
pub struct IntegrationConfiguration<'a> {
    /// The `ProtocolType` of the api the integration belongs to, one of
    /// `PROTOCOL_TYPE_VALUES`: the members an integration may carry at all are its api's
    /// protocol's, and so are the values of some of them.
    pub protocol_type: &'a str,
    /// One of `INTEGRATION_TYPE_VALUES`.
    pub integration_type: &'a str,
    pub integration_subtype: Option<&'a str>,
    pub integration_uri: Option<&'a str>,
    pub integration_method: Option<&'a str>,
    pub payload_format_version: Option<&'a str>,
    /// One of `CONNECTION_TYPE_VALUES`; [`DEFAULT_CONNECTION_TYPE`] where the request named
    /// none.
    pub connection_type: &'a str,
    pub connection_id: Option<&'a str>,
    pub template_selection_expression: Option<&'a str>,
}

/// `Ok(())`, or why this integration's configuration cannot hold together — the message
/// for the operation's `BadRequestException`.
///
/// The rules an integration RECORD has to satisfy, whatever wrote it, so a create and a
/// later update cannot disagree about them; an update checks the MERGED record, which is
/// the one the api would carry:
///
/// * an `IntegrationSubtype` names the AWS service action an AWS_PROXY integration
///   invokes ("Supported only for HTTP API AWS_PROXY integrations. Specifies the AWS
///   service action to invoke", `CreateIntegration$IntegrationSubtype` — the protocol
///   half of that clause is the protocol gate's, this is the type half);
/// * an `IntegrationUri` is needed only when the URI is what names what the integration
///   invokes: `MOCK` invokes nothing and a subtype names the action itself;
/// * an integration that CALLS an HTTP endpoint names the method it calls it with
///   ([`HTTP_ENDPOINT_INTEGRATION_TYPES`], [`missing_integration_method_message`]);
/// * the payload format version is the one the type supports (see
///   [`validate_payload_format_version`]);
/// * "The ID of the VPC link for a private integration" is what a `VPC_LINK` connection
///   connects through, and it means nothing without one — and a connection of any OTHER type
///   has no link to name, so an id declared beside it is refused
///   ([`unsupported_connection_id_message`]); what such a connection DELIVERS to is an
///   endpoint of the account (see [`private_integration_uri`]);
/// * a template selection expression names only variables the service evaluates (see
///   [`validate_selection_expression`]).
pub fn validate_integration(configured: &IntegrationConfiguration<'_>) -> Result<(), String> {
    let IntegrationConfiguration {
        protocol_type,
        integration_type,
        integration_subtype,
        integration_uri,
        integration_method,
        payload_format_version,
        connection_type,
        connection_id,
        template_selection_expression,
    } = *configured;
    if integration_subtype.is_some() && integration_type != AWS_PROXY_INTEGRATION_TYPE {
        return Err(format!(
            "IntegrationSubtype is supported only for integrations of type \
             {AWS_PROXY_INTEGRATION_TYPE}, and this integration's IntegrationType is \
             {integration_type}"
        ));
    }
    if integration_uri.is_none_or(str::is_empty)
        && integration_type != MOCK_INTEGRATION_TYPE
        && integration_subtype.is_none()
    {
        return Err(format!(
            "IntegrationUri is required for an integration of type {integration_type}."
        ));
    }
    if let Some(uri) = integration_uri.filter(|uri| !uri.is_empty()) {
        validate_integration_uri(integration_type, uri)?;
    }
    // An endpoint reached over HTTP is reached by a method and a URL together, so an
    // integration that calls one states both ([`HTTP_ENDPOINT_INTEGRATION_TYPES`]).
    if HTTP_ENDPOINT_INTEGRATION_TYPES.contains(&integration_type)
        && integration_method.is_none_or(|method| method.trim().is_empty())
    {
        return Err(missing_integration_method_message(integration_type));
    }
    validate_payload_format_version(
        protocol_type,
        integration_type,
        integration_subtype,
        payload_format_version,
    )?;
    if connection_type == VPC_LINK_CONNECTION_TYPE {
        if connection_id.is_none_or(str::is_empty) {
            return Err(format!(
                "ConnectionId must be set to vpcLinkId for ConnectionType {VPC_LINK_CONNECTION_TYPE}"
            ));
        }
    } else if connection_id.is_some_and(|id| !id.is_empty()) {
        // ...and the converse: "the ID of the VPC link for a PRIVATE integration"
        // (`Integration$ConnectionId`) is what a `VPC_LINK` connection connects through, so a
        // connection of any other type has no link to name and an id declared beside it
        // configures nothing. The pair is refused where it is written rather than stored as a
        // connection half of whose configuration the service would never read
        // ([`unsupported_connection_id_message`]).
        return Err(unsupported_connection_id_message(connection_type));
    }
    // ...and what such a connection DELIVERS to is an endpoint of the account rather than an
    // address: an ELB listener or an AWS Cloud Map service ([`private_integration_uri`]).
    private_integration_uri::validate_private_integration_uri(connection_type, integration_uri)?;
    if let Some(expression) = template_selection_expression {
        validate_selection_expression(expression)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the branch table: the integration the version is asked for on, the value the
    /// request sent, and the whole sentence that pair earns — `None` for a pair the service
    /// stores.
    ///
    /// The sentences are spelled out here rather than built with the functions above, so what is
    /// asserted is the WORDING a caller reads and not that one builder agrees with itself.
    struct Row {
        case: &'static str,
        integration_type: &'static str,
        integration_subtype: Option<&'static str>,
        version: Option<&'static str>,
        refused_with: Option<&'static str>,
    }

    /// The rows are what the end-to-end suites of this crate cannot reach
    /// (`tests/all/payload_format_version_refusal_names_the_type.rs` drives the (type, version)
    /// matrix over HTTP): what an integration naming an AWS service action earns, what a request
    /// stating no version earns, and the ONE pair that tells the two apart — the same type and
    /// the same version, with and without a subtype. Every row is an integration of an HTTP api,
    /// the protocol whose event the two versions shape; what an api of another protocol admits
    /// is [`the_later_payload_format_is_an_http_api_event_shape`]'s rule.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "a Lambda proxy integration at the version only it supports",
                integration_type: AWS_PROXY_INTEGRATION_TYPE,
                integration_subtype: None,
                version: Some("2.0"),
                refused_with: None,
            },
            Row {
                case: "an integration naming the AWS service action it invokes, at that same \
                       version: it invokes an OPERATION rather than a function, and no such \
                       operation has behaviour for a payload other than 1.0",
                integration_type: AWS_PROXY_INTEGRATION_TYPE,
                integration_subtype: Some("SQS-SendMessage"),
                version: Some("2.0"),
                refused_with: Some("Operation: SQS-SendMessage is not supported."),
            },
            Row {
                case: "an integration naming another service action, at the version every \
                       integration supports",
                integration_type: AWS_PROXY_INTEGRATION_TYPE,
                integration_subtype: Some("EventBridge-PutEvents"),
                version: Some(ONLY_PAYLOAD_FORMAT_VERSION),
                refused_with: None,
            },
            Row {
                case: "a request that states no version at all",
                integration_type: "HTTP_PROXY",
                integration_subtype: None,
                version: None,
                refused_with: None,
            },
            Row {
                case: "an integration naming a service action and stating no version",
                integration_type: AWS_PROXY_INTEGRATION_TYPE,
                integration_subtype: Some("SQS-SendMessage"),
                version: None,
                refused_with: None,
            },
        ]
    }

    /// RULE: which refusal a `PayloadFormatVersion` earns turns on WHAT the request got wrong, so
    /// an integration naming the AWS service action it invokes is refused for that OPERATION
    /// rather than for the version or the type, while the same type and version WITHOUT a subtype
    /// is stored — and a request stating no version is refused nothing at all.
    #[test]
    fn the_refusal_follows_what_the_request_named_rather_than_the_operation_it_reached() {
        for row in rows() {
            let case = row.case;
            let validated = validate_payload_format_version(
                HTTP_PROTOCOL_TYPE,
                row.integration_type,
                row.integration_subtype,
                row.version,
            );
            let expected = match row.refused_with {
                Some(message) => Err(message.to_string()),
                None => Ok(()),
            };
            assert_eq!(
                validated, expected,
                "case {case:?}: expected {expected:?}, got {validated:?}"
            );
        }
    }

    /// RULE over the whole set of types rather than the rows above, which the end-to-end suites
    /// reach one type at a time: the unknown-value sentence carries the value the request sent
    /// and nothing else, so one value earns one sentence whatever type asked for it — the type
    /// it was asked for on changes nothing about it.
    #[test]
    fn the_unknown_value_sentence_names_no_integration_type() {
        // Values differing in FORM, none of them one of the two the member documents: a known
        // version with its minor dropped, one with a third component, one carrying a prefix, a
        // higher major, a lower minor, and a value that is no number at all.
        for version in ["2", "1.0.0", "v2.0", "10.0", "0.9", "latest"] {
            let expected = format!("Unsupported PayloadFormatVersion: {version}");
            for integration_type in wire::INTEGRATION_TYPE_VALUES {
                let case = format!("a {integration_type} integration asking for {version:?}");
                let refusal = validate_payload_format_version(
                    HTTP_PROTOCOL_TYPE,
                    integration_type,
                    None,
                    Some(version),
                )
                .expect_err("expected the value to be refused");
                assert_eq!(
                    refusal, expected,
                    "case {case:?}: expected the unknown-value sentence, got {refusal:?}"
                );
            }
        }
    }

    /// RULE: the two payload formats shape the HTTP api's integration event, so an api of any
    /// other protocol has no `2.0` event to deliver and refuses that value as the unknown one
    /// it is there, while `1.0` — the format every integration supports — is stored.
    ///
    /// The rows span the protocols the model declares and the integration types an api of each
    /// may be associated with, so the rule is asserted over the whole matrix rather than over
    /// the recorded Lambda proxy alone.
    #[test]
    fn the_later_payload_format_is_an_http_api_event_shape() {
        for protocol_type in wire::PROTOCOL_TYPE_VALUES {
            for integration_type in wire::INTEGRATION_TYPE_VALUES {
                if validate_integration_type_for_protocol(protocol_type, integration_type).is_err()
                {
                    continue;
                }
                for version in [ONLY_PAYLOAD_FORMAT_VERSION, LAMBDA_PROXY_PAYLOAD_FORMAT_VERSION] {
                    let case = format!(
                        "a {protocol_type} api's {integration_type} integration asking for \
                         {version:?}"
                    );
                    let validated = validate_payload_format_version(
                        protocol_type,
                        integration_type,
                        None,
                        Some(version),
                    );
                    let expected = if version == ONLY_PAYLOAD_FORMAT_VERSION {
                        Ok(())
                    } else if *protocol_type != HTTP_PROTOCOL_TYPE {
                        Err(unsupported_payload_format_version(version))
                    } else if is_lambda_proxy_integration(integration_type, None) {
                        Ok(())
                    } else {
                        Err(unsupported_payload_format_version_for_type(
                            version,
                            integration_type,
                        ))
                    };
                    assert_eq!(
                        validated, expected,
                        "case {case:?}: expected {expected:?}, got {validated:?}"
                    );
                }
            }
        }
    }
}
