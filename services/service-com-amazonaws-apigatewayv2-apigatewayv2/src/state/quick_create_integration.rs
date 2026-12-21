// SPDX-License-Identifier: CC0-1.0

//! The integration QUICK CREATE builds from an api's `Target`: the three members a target
//! decides, resolved in one place.
//!
//! A module of its own under [`crate::state`], because two operations build that integration
//! — `CreateApi` mints it with the api and `UpdateApi` moves it to another backend ("the
//! value provided updates the integration URI and integration type", `UpdateApi$Target`) —
//! so both read the shape a target gives an integration from here, and a target of one form
//! can never produce an integration shaped one way on the create and another way on the
//! patch. [`crate::state`] re-exports every public item here, so a handler reaches them the
//! way it reaches the rest of this service's state helpers.

use super::*;

/// What a quick-create `Target` makes of the integration API Gateway manages for the api.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickCreateIntegrationShape {
    /// One of `INTEGRATION_TYPE_VALUES`: "The type of the integration will be HTTP_PROXY or
    /// AWS_PROXY" (`CreateApi$Target`), for a URL and for a function ARN respectively.
    pub integration_type: &'static str,
    /// The method the integration CALLS its backend with.
    pub integration_method: &'static str,
    /// The payload format the resolved type supports.
    pub payload_format_version: &'static str,
}

/// The integration a quick create builds from `target`.
///
/// One reading of the target's form ([`target_names_a_function`], the same rule that admits
/// the value at all), and three members resolved from it:
///
/// * the TYPE: "For HTTP integrations, specify a fully qualified URL. For Lambda
///   integrations, specify a function ARN. The type of the integration will be HTTP_PROXY or
///   AWS_PROXY, respectively" (`CreateApi$Target`);
/// * the METHOD: an integration whose backend is a Lambda FUNCTION is invoked through
///   Lambda's own Invoke action, which is served for one method only, so the service supplies
///   it ([`default_integration_method`]) — an HTTP upstream is reached through the catch-all
///   route quick create wires to the integration, which forwards whatever method the call
///   arrived with, and that is what an `IntegrationMethod` of `ANY` names;
/// * the PAYLOAD FORMAT: "Supported values for Lambda proxy integrations are 1.0 and 2.0. For
///   all other integrations, 1.0 is the only supported value"
///   (`Integration$PayloadFormatVersion`), and quick create's Lambda proxy carries the later
///   of the two it supports.
pub fn quick_create_integration_shape(target: &str) -> QuickCreateIntegrationShape {
    let integration_type = if target_names_a_function(target) {
        AWS_PROXY_INTEGRATION_TYPE
    } else {
        HTTP_PROXY_INTEGRATION_TYPE
    };
    QuickCreateIntegrationShape {
        integration_type,
        integration_method: default_integration_method(integration_type, None)
            .unwrap_or(crate::ops::import_api::ANY_METHOD),
        payload_format_version: if integration_type == AWS_PROXY_INTEGRATION_TYPE {
            LAMBDA_PROXY_PAYLOAD_FORMAT_VERSION
        } else {
            ONLY_PAYLOAD_FORMAT_VERSION
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the three members are resolved from the ONE form of the target, so a function ARN
    /// always produces the Lambda proxy integration — invoked with the method Lambda's Invoke
    /// action is served for — and a URL always produces the HTTP proxy integration that
    /// forwards every method.
    ///
    /// The rows span the forms a target takes: a bare function ARN, one carrying a version
    /// qualifier, one carrying an alias, and URLs of both schemes with and without a path.
    #[test]
    fn a_target_decides_the_type_the_method_and_the_payload_format_together() {
        let function = QuickCreateIntegrationShape {
            integration_type: AWS_PROXY_INTEGRATION_TYPE,
            integration_method: LAMBDA_INVOKE_INTEGRATION_METHOD,
            payload_format_version: LAMBDA_PROXY_PAYLOAD_FORMAT_VERSION,
        };
        let upstream = QuickCreateIntegrationShape {
            integration_type: HTTP_PROXY_INTEGRATION_TYPE,
            integration_method: crate::ops::import_api::ANY_METHOD,
            payload_format_version: ONLY_PAYLOAD_FORMAT_VERSION,
        };
        let cases: &[(&str, &str, QuickCreateIntegrationShape)] = &[
            (
                "a function ARN",
                "arn:aws:lambda:us-east-1:123456789012:function:orders",
                function,
            ),
            (
                "a function ARN with a version qualifier",
                "arn:aws:lambda:eu-west-1:123456789012:function:orders:7",
                function,
            ),
            (
                "a function ARN with an alias qualifier",
                "arn:aws:lambda:us-west-2:123456789012:function:orders:live",
                function,
            ),
            ("an https url", "https://example.com/orders", upstream),
            ("an http url", "http://example.com", upstream),
        ];
        for (case, target, expected) in cases {
            let shape = quick_create_integration_shape(target);
            assert_eq!(
                shape, *expected,
                "case {case:?} ({target:?}): expected {expected:?}, got {shape:?}"
            );
        }
    }
}
