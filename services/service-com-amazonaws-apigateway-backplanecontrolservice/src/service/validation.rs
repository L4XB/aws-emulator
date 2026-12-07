// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a request that breaks a modelled constraint.
//!
//! The framework finds the violations (the protocol's deserializer for an absent
//! required member, `constraints::validate` for a value outside a declared bound) and
//! words them in its own conventional envelope, under its own error code. API Gateway
//! states the same facts differently in four ways, all of them properties of the service
//! or of the shape that was violated rather than of one request:
//!
//! 0. **The refusal carries the error code of the layer that made it.** A value outside a
//!    modelled constraint is refused by the layer in FRONT of the operation, under that
//!    layer's own class (`ValidationException`) rather than the operation's modelled
//!    `BadRequestException` — except for the few members this service checks in its own
//!    request handling ahead of that layer, which earn the operation's class AND the one
//!    sentence it words that refusal with; see [`VALIDATION_EXCEPTION`],
//!    [`BAD_REQUEST_EXCEPTION`] and [`SELF_VALIDATED_MEMBERS`].
//! 1. **The member path is rooted at the operation's input shape when the member travels
//!    in the BODY.** AWS's own model names an operation's input `<Operation>Input`, and
//!    the clause names such a member by its path from that root in lowerCamel —
//!    `updateDocumentationVersionInput.patchOperations.1.member.op`,
//!    `putGatewayResponseInput.statusCode` — so a client can map the clause back to the
//!    operation AND the field. The framework's path starts at the first input member,
//!    which names no operation. [`input_root`] is that root; it is derived per operation,
//!    which the recordings prove by showing a DIFFERENT root for the same member path on
//!    `UpdateRestApi`, `UpdateApiKey` and `UpdateDocumentationVersion`. A member that
//!    travels in the REQUEST URI — a path label or a query-string parameter — is the
//!    exception: it is named by its own member name alone, with no root at all, because it
//!    was never read out of the document the input shape describes; see
//!    [`binds_to_the_uri`].
//! 2. **A `@pattern` is emitted without the whole-value anchors, as long as the
//!    expression without them still rejects something.** The public Smithy model writes
//!    AWS's implicit whole-value match as an explicit `^…$` pair
//!    (`smithy_query(query="shape", shape="com.amazonaws.apigateway#StatusCode")` gives
//!    `^[1-5]\d\d$`); the service emits the expression itself, `[1-5]\d\d`. An expression
//!    that can match NO characters at all is the exception — it is found inside every
//!    value, so unanchored it would state no requirement — and such a pattern is stated as
//!    the model declares it, anchors included (`DocumentationPartLocationStatusCode`'s
//!    `^([1-5]\d\d|\*|\s*)$`, whose `\s*` branch matches the empty value). The pair is
//!    dropped from the RENDERING only — the check still runs the model's own pattern.
//! 3. **An enum value set is listed in the order the service's own validator holds the
//!    set in**, which is a fixed permutation of the order the public model declares it in
//!    (see [`declared_order`]).
//!
//! Status (400) is the framework's own choice for a constraint failure and is left
//! alone; the error code and the constructed sentence are this service's.
//!
//! 4. **A constraint one of a LIST's ELEMENTS breaks is stated at the LIST member**, with
//!    the list the request carried quoted and the element shape's requirement nested — see
//!    [`stated_over_elements`], which delegates that rendering to the shared crate.

use std::collections::{BTreeMap, HashMap};

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{path, ViolationKind};
use smithy_server_runtime::{Refusal, Refused, Violation};

/// The error code a value outside a member's modelled constraint is refused under.
///
/// A constraint trait is enforced by the layer in FRONT of the operation, and that layer
/// has one error class of its own: a caller bug, reported at HTTP 400 as
/// `ValidationException`. It is deliberately NOT the operation's modelled
/// `BadRequestException` — also a 400 — which reports a SEMANTIC refusal a handler makes
/// about a well-formed request, so a client branching on the code can tell "this value
/// cannot be sent at all" from "this value cannot be used here".
///
/// A chosen [`Refused`] replaces the code and the message TOGETHER, which is what lets
/// this one seam state both.
pub(super) const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error code a refusal of a member this service checks ITSELF carries: the
/// client-input error its model declares ("The submitted request is not valid, for
/// example, the input is incomplete or incorrect").
pub(super) const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";

/// The input members this service is RECORDED checking in its own request handling,
/// ahead of the generic constraint layer — so a value outside the member's modelled
/// constraint is the OPERATION's semantic refusal ([`BAD_REQUEST_EXCEPTION`]) and not the
/// layer's ([`VALIDATION_EXCEPTION`]), stated in the SENTENCE that operation words it
/// with rather than in the constraint envelope.
///
/// Each entry is `(operation, the violated member's path from the operation's input
/// shape, the sentence the operation answers)`. `CreateAuthorizer`'s `type` is the one
/// such member of this service: its recorded refusal of a value outside `AuthorizerType`
/// carries `BadRequestException` and the member's own sentence, while the recorded
/// refusals of `CreateRestApi.endpointConfiguration.types`,
/// `PutGatewayResponse.statusCode`, `PutIntegrationResponse.contentHandling` and
/// `UpdateVpcLink.patchOperations[].op` — four members of four other operations — carry
/// `ValidationException` and the envelope. The set is therefore a property of the MEMBER
/// and is listed, not derived.
const SELF_VALIDATED_MEMBERS: [(&str, &str, &str); 1] = [(
    "CreateAuthorizer",
    "type",
    crate::ops::create_authorizer::INVALID_AUTHORIZER_TYPE,
)];

/// This service's wording for the violations the framework found on `operation`'s
/// request, or `None` when there are none to word.
///
/// `input_schema` is the operation's own input schema, which is what says how each
/// violated member TRAVELS — the one request-shaped fact a clause of this service depends
/// on (see [`binds_to_the_uri`]).
///
/// `carried_lists` are the lists the request itself carried, keyed by the member path the
/// walk reports a list at (`service_common::validation::submitted_lists`): a clause stated
/// at a COLLECTION member quotes the value that member held, which no violation carries —
/// see [`stated_over_elements`].
pub(super) fn refusal(
    operation: &str,
    input_schema: &'static Schema,
    violations: &[Violation],
    carried_lists: &HashMap<String, String>,
) -> Option<Refused> {
    // A member the OPERATION checks itself is its own semantic refusal, and that refusal
    // is one sentence of the operation's own: the constraint envelope reports which
    // constraint a value broke, which is not what such a refusal says.
    if let Some(stated) = stated_by_the_operation(operation, violations) {
        return Some(Refused {
            code: BAD_REQUEST_EXCEPTION.to_string(),
            message: stated.to_string(),
        });
    }
    let root = input_root(operation);
    let stated: Vec<Violation> = violations
        .iter()
        .map(|violation| as_stated(&root, input_schema, violation))
        .collect();
    // The envelope — `1 validation error detected: <clause>` / `N validation errors
    // detected: <clause>; <clause>` — and each clause's own frame are the framework's,
    // reached through the same `Violation` the walk produced, so a new constraint class
    // cannot arrive here with wording of its own. The one clause this service states
    // itself is the one a COLLECTION's elements earn ([`stated_over_elements`]), which the
    // framework reports per element and AWS states at the member.
    let message = stated_over_elements(&stated, &root, carried_lists)?;
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message,
    })
}

/// The message stating `violations`, with a constraint broken by the ELEMENTS of a list
/// stated AT THE LIST MEMBER.
///
/// The framework checks a list's element shape on each element and reports the violation at
/// that element (`<list>.<position>.member`, carrying the one constraint that failed), where
/// AWS reports it at the list member itself: no position and no `member` step, the value
/// half quoting the WHOLE list the request carried, and the requirement nested inside
/// `Member must satisfy constraint: [ … ]`. Two offending elements of one list are ONE
/// validation error about one member, which is what the grouping makes of them.
///
/// Every other clause, the nesting sentence, the envelope and the dedupe are the shared
/// crate's (`service_common::validation_message`), which is where AWS's rendering of a
/// collection's clause lives; what this service decides is the REQUIREMENT the nested set
/// states — read off the violations, because this service's own constrained element shapes
/// are enums, whose whole declared set IS the constraint a value breaks — and the list the
/// clause quotes, looked up by the member path the clause is stated at.
fn stated_over_elements(
    violations: &[Violation],
    root: &str,
    carried_lists: &HashMap<String, String>,
) -> Option<String> {
    // The requirement each offending collection's clause nests, keyed by the collection's
    // own (rooted) member path: every requirement its elements broke, in the order the
    // violations were reported, stated once each.
    let mut sets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for violation in violations {
        let Some(collection) = ::service_common::validation::list_of_element(&violation.path)
        else {
            continue;
        };
        let requirement =
            ::service_common::validation_message::requirement(violation.kind.clone());
        let stated = sets.entry(collection.to_string()).or_default();
        if !stated.contains(&requirement) {
            stated.push(requirement);
        }
    }
    let refused = ::service_common::validation_message::aws_validation_refusal_over_elements_stating(
        &Refusal::Invalid(violations.to_vec()),
        // The `@pattern` is already rendered the way this service renders one
        // ([`as_rendered`]), so the expression is passed through unchanged.
        str::to_string,
        |collection| quoted_list(collection, root, carried_lists),
        |collection| {
            sets.get(collection).map(|requirements| {
                ::service_common::validation_message::element_set_requirement(requirements)
            })
        },
    )?;
    Some(refused.message)
}

/// The list the clause at the collection member `collection` quotes, as AWS renders a
/// list-valued member, or `None` when the request's own value for it is not available.
///
/// `collection` is the path as the CLAUSE states it — rooted at the operation's input shape
/// ([`input_root`]) — while the request's lists are keyed by the path the framework's walk
/// reports, so the root is taken off again before the lookup. A member bound to the query
/// string carries no root at all ([`binds_to_the_uri`]), so the path is tried as it stands
/// too.
fn quoted_list(
    collection: &str,
    root: &str,
    carried_lists: &HashMap<String, String>,
) -> Option<String> {
    collection
        .strip_prefix(&format!("{root}."))
        .and_then(|path| carried_lists.get(path))
        .or_else(|| carried_lists.get(collection))
        .cloned()
}

/// The sentence `operation` words this refusal with itself, or `None` when the refusal
/// belongs to the constraint layer.
///
/// A request can break more than one constraint at once; the first violated member
/// `operation` checks itself, in the order [`SELF_VALIDATED_MEMBERS`] lists them, is the
/// one stated — the refusal that operation makes before the layer in front of it is
/// reached.
fn stated_by_the_operation(operation: &str, violations: &[Violation]) -> Option<&'static str> {
    SELF_VALIDATED_MEMBERS
        .iter()
        .find(|(owner, member, _)| {
            *owner == operation
                && violations
                    .iter()
                    .any(|violation| violation.path == *member)
        })
        .map(|(_, _, sentence)| *sentence)
}

/// The root segment of every validation path of `operation`: its input shape, named as
/// AWS's own model names it (`<Operation>Input`) and cased as a path segment is.
///
/// The casing comes from [`path::member`], the framework's own spelling of a path
/// segment — the same function the walk applies to every segment BELOW this root — so
/// the root cannot be cased differently from the path it heads.
fn input_root(operation: &str) -> String {
    format!("{}Input", path::member(operation))
}

/// One violation as this service states it: the path rooted at the input shape — unless
/// the member travels in the REQUEST URI, which is named on its own — the constraint
/// rendered the way the service renders it, the value as the framework echoed it (already
/// elided to the framework's cap).
fn as_stated(root: &str, input_schema: &'static Schema, violation: &Violation) -> Violation {
    let path = if binds_to_the_uri(input_schema, &violation.path) {
        violation.path.clone()
    } else {
        format!("{root}.{}", violation.path)
    };
    Violation {
        path,
        kind: as_rendered(&violation.kind),
        value: violation.value.clone(),
        sensitive: violation.sensitive,
    }
}

/// Whether `violation_path` names a member `input_schema` carries in the REQUEST URI — a
/// path label or a query-string parameter.
///
/// Read off the member's own `@httpLabel`/`@httpQuery` binding, so the MODEL decides: such
/// a member is read out of the URI one value at a time rather than out of the document the
/// input shape describes, and the clause names it alone — the recorded refusal of
/// `PutRestApi`'s `mode`, a `@httpQuery` member, names `mode`, and the recorded refusal of
/// `PutMethodResponse`'s `statusCode`, a `@httpLabel`, names `statusCode` — while a member
/// that travels in the BODY is named from the operation's input shape, as the recorded
/// refusals of `PutGatewayResponse`'s `statusCode`, `PutIntegration`'s `type`,
/// `PutIntegrationResponse`'s `contentHandling` and `CreateDocumentationPart`'s
/// `location.type` are. A nested path is placed by its FIRST segment, the top-level member
/// the whole subtree hangs off, exactly as the shared front-door placement does it.
///
/// An earlier revision of this check read `@httpQuery` alone and rooted every label,
/// asserting that a recorded refusal rooted `PutIntegrationResponse`'s `statusCode` (a
/// `@httpLabel`). That assertion was unfounded: no recording of this service states that
/// clause, the only two label clauses the recordings do state name the member alone, and
/// every rooted clause they state is a BODY member — which is the rule above.
fn binds_to_the_uri(input_schema: &Schema, violation_path: &str) -> bool {
    // `split` always yields at least one item, so this is the whole path when it has no
    // `.` in it.
    let member_name = violation_path.split('.').next().unwrap_or_default();
    input_schema.members().iter().any(|member| {
        member
            .member_name()
            .is_some_and(|name| path::member(name) == member_name)
            && (member.http_query().is_some() || member.http_label().is_some())
    })
}

/// A violated constraint as this service renders it: a pattern without the whole-value
/// anchors the model adds, except where the expression inside them would then state nothing
/// at all; an enum value set in the order the service lists it; and every other class
/// exactly as the framework renders it.
///
/// Both renderings are the shared crate's, called rather than restated
/// (`service_common::validation`'s staged home for the `@pattern` rendering and
/// `service_common::validation_message`'s for the value-set order), so this service states
/// them exactly as every other service recorded stating the same dialect does.
fn as_rendered(kind: &ViolationKind) -> ViolationKind {
    match kind {
        ViolationKind::Pattern(regex) => ViolationKind::Pattern(
            ::service_common::validation::unanchored_keeping_a_pair_the_expression_needs(regex),
        ),
        ViolationKind::EnumValue(values) => ViolationKind::EnumValue(declared_order(values)),
        other => other.clone(),
    }
}

/// `values` in the order this service LISTS them, which is not the order the model
/// declares them in.
///
/// The set is stated as the front door's own validator holds it rather than as the model
/// spells it out — a hash table keyed on each value's own text, walked bucket by bucket —
/// which is `service_common::validation_message::hashed_enum_order`, THE home for that
/// order; this service wires it in for EVERY enum of its model rather than for a table of
/// them, because the order belongs to the enumerated type and is computed from the declared
/// values themselves.
///
/// That it is this service's order too is what the recordings show twelve times over: the
/// recorded refusals of twelve different enums — two-, three-, five-, six-, twelve- and
/// twenty-one-valued, on nine operations, three of them sets whose values collide in a
/// bucket and so depend on the declared sequence — each state exactly the order this
/// produces, and the unit test below pins every one of them against the model's own
/// declaration order.
fn declared_order(values: &[String]) -> Vec<String> {
    ::service_common::validation_message::hashed_enum_order(values)
        .into_iter()
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    //! The three renderings this module owns, each over a set of inputs rather than the
    //! one recorded case. The end-to-end wording is pinned on the wire in
    //! `tests/all/validation_message_rules.rs`.

    use super::*;

    /// Every enum value set a refusal of this service is RECORDED stating, as the order the
    /// public model declares the values in and the order AWS listed them in.
    ///
    /// The declared order of each is `smithy_query(query="shape",
    /// shape="com.amazonaws.apigateway#<Enum>")`. The listed order is the recorded refusal
    /// of a value outside that enum: `Op` on `UpdateDocumentationVersion`, `UpdateRestApi`
    /// and `UpdateApiKey` (three operations, one order), `EndpointType` on an
    /// `endpointConfiguration.types` element of `CreateRestApi`, `PutMode` on `PutRestApi`,
    /// `IntegrationType` and `ResponseTransferMode` on `PutIntegration`, `ApiKeySourceType`
    /// on `CreateRestApi` (read from the `ResourceStatusReason` a CloudFormation stack's
    /// `AWS::ApiGateway::RestApi` carries when its declared key source is outside the set,
    /// which quotes this service's own sentence), `ContentHandlingStrategy` on
    /// `PutIntegrationResponse`, `DocumentationPartType` on `CreateDocumentationPart`,
    /// `LocationStatusType` on `GetDocumentationParts`, `EndpointAccessMode` on
    /// `CreateRestApi`, `QuotaPeriodType` on `CreateUsagePlan`, and `GatewayResponseType` on
    /// `DeleteGatewayResponse` and `GetGatewayResponse` (two operations, one order).
    ///
    /// Written out rather than read from the crate, so a change to the rendering is caught
    /// here rather than followed.
    const RECORDED_VALUE_SET_ORDERS: [(&str, &[&str], &[&str]); 12] = [
        (
            "Op",
            &["add", "remove", "replace", "move", "copy", "test"],
            &["add", "remove", "move", "test", "replace", "copy"],
        ),
        (
            "EndpointType",
            &["REGIONAL", "EDGE", "PRIVATE"],
            &["PRIVATE", "EDGE", "REGIONAL"],
        ),
        ("PutMode", &["merge", "overwrite"], &["overwrite", "merge"]),
        (
            "IntegrationType",
            &["HTTP", "AWS", "MOCK", "HTTP_PROXY", "AWS_PROXY"],
            &["HTTP", "MOCK", "AWS_PROXY", "HTTP_PROXY", "AWS"],
        ),
        (
            "ApiKeySourceType",
            &["HEADER", "AUTHORIZER"],
            &["AUTHORIZER", "HEADER"],
        ),
        (
            "ContentHandlingStrategy",
            &["CONVERT_TO_BINARY", "CONVERT_TO_TEXT"],
            &["CONVERT_TO_TEXT", "CONVERT_TO_BINARY"],
        ),
        (
            "LocationStatusType",
            &["DOCUMENTED", "UNDOCUMENTED"],
            &["UNDOCUMENTED", "DOCUMENTED"],
        ),
        (
            "EndpointAccessMode",
            &["BASIC", "STRICT"],
            &["STRICT", "BASIC"],
        ),
        (
            "ResponseTransferMode",
            &["BUFFERED", "STREAM"],
            &["STREAM", "BUFFERED"],
        ),
        (
            "QuotaPeriodType",
            &["DAY", "WEEK", "MONTH"],
            &["MONTH", "WEEK", "DAY"],
        ),
        (
            "DocumentationPartType",
            &[
                "API",
                "AUTHORIZER",
                "MODEL",
                "RESOURCE",
                "METHOD",
                "PATH_PARAMETER",
                "QUERY_PARAMETER",
                "REQUEST_HEADER",
                "REQUEST_BODY",
                "RESPONSE",
                "RESPONSE_HEADER",
                "RESPONSE_BODY",
            ],
            &[
                "RESPONSE_BODY",
                "RESPONSE",
                "METHOD",
                "MODEL",
                "AUTHORIZER",
                "RESPONSE_HEADER",
                "RESOURCE",
                "PATH_PARAMETER",
                "REQUEST_BODY",
                "QUERY_PARAMETER",
                "API",
                "REQUEST_HEADER",
            ],
        ),
        (
            "GatewayResponseType",
            &[
                "DEFAULT_4XX",
                "DEFAULT_5XX",
                "RESOURCE_NOT_FOUND",
                "UNAUTHORIZED",
                "INVALID_API_KEY",
                "ACCESS_DENIED",
                "AUTHORIZER_FAILURE",
                "AUTHORIZER_CONFIGURATION_ERROR",
                "INVALID_SIGNATURE",
                "EXPIRED_TOKEN",
                "MISSING_AUTHENTICATION_TOKEN",
                "INTEGRATION_FAILURE",
                "INTEGRATION_TIMEOUT",
                "API_CONFIGURATION_ERROR",
                "UNSUPPORTED_MEDIA_TYPE",
                "BAD_REQUEST_PARAMETERS",
                "BAD_REQUEST_BODY",
                "REQUEST_TOO_LARGE",
                "THROTTLED",
                "QUOTA_EXCEEDED",
                "WAF_FILTERED",
            ],
            &[
                "REQUEST_TOO_LARGE",
                "RESOURCE_NOT_FOUND",
                "AUTHORIZER_CONFIGURATION_ERROR",
                "MISSING_AUTHENTICATION_TOKEN",
                "BAD_REQUEST_BODY",
                "INVALID_SIGNATURE",
                "INVALID_API_KEY",
                "BAD_REQUEST_PARAMETERS",
                "AUTHORIZER_FAILURE",
                "UNAUTHORIZED",
                "INTEGRATION_TIMEOUT",
                "ACCESS_DENIED",
                "DEFAULT_4XX",
                "DEFAULT_5XX",
                "WAF_FILTERED",
                "QUOTA_EXCEEDED",
                "THROTTLED",
                "API_CONFIGURATION_ERROR",
                "UNSUPPORTED_MEDIA_TYPE",
                "INTEGRATION_FAILURE",
                "EXPIRED_TOKEN",
            ],
        ),
    ];

    /// `values` as a sequence of owned values, which is how a violation carries a set.
    fn owned(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    /// A value set is listed in the order the service's own validator holds it in: for
    /// EVERY enum a recording covers, exactly the recorded order — whatever the set's size
    /// and whether or not its values collide in a bucket.
    #[test]
    fn an_enum_value_set_is_listed_in_the_order_the_service_holds_it_in() {
        for (case, declared, listed) in RECORDED_VALUE_SET_ORDERS {
            let actual = declared_order(&owned(declared));
            assert_eq!(
                actual, listed,
                "case {case:?}: expected {listed:?}, got {actual:?}"
            );
        }
    }

    /// The listing is a PERMUTATION of the declared sequence and nothing else: every
    /// declared value comes out exactly once and nothing else comes out, for every recorded
    /// set and for sets no recording covers — a one-value set, the whole `SecurityPolicy`
    /// catalog (fourteen values, the largest this service declares), and part of another
    /// enum's set.
    #[test]
    fn a_listed_value_set_holds_exactly_the_values_declared() {
        let mut sets: Vec<(String, Vec<String>)> = RECORDED_VALUE_SET_ORDERS
            .iter()
            .map(|(case, declared, _)| ((*case).to_string(), owned(declared)))
            .collect();
        sets.push(("one value".to_string(), owned(&["ONLY"])));
        sets.push((
            "SecurityPolicy".to_string(),
            owned(crate::ops::types::SECURITY_POLICY_VALUES),
        ));
        sets.push(("part of a set".to_string(), owned(&["add", "remove"])));

        for (case, declared) in sets {
            let listed = declared_order(&declared);
            let mut sorted_listed = listed.clone();
            sorted_listed.sort();
            let mut sorted_declared = declared.clone();
            sorted_declared.sort();
            assert_eq!(
                sorted_listed, sorted_declared,
                "case {case:?}: expected the declared values once each, got {listed:?}"
            );
        }
    }

    /// The input schema of the operation a row names: what says how each member of it
    /// travels, which is the one request-shaped fact [`refusal`] reads.
    fn schema_of(operation: &str) -> &'static Schema {
        match operation {
            "CreateAuthorizer" => crate::ops::types::CREATE_AUTHORIZER_INPUT_SCHEMA,
            "CreateDocumentationPart" => crate::ops::types::CREATE_DOCUMENTATION_PART_INPUT_SCHEMA,
            "CreateRestApi" => crate::ops::types::CREATE_REST_API_INPUT_SCHEMA,
            "GetRestApi" => crate::ops::types::GET_REST_API_INPUT_SCHEMA,
            "PutIntegrationResponse" => crate::ops::types::PUT_INTEGRATION_RESPONSE_INPUT_SCHEMA,
            "PutRestApi" => crate::ops::types::PUT_REST_API_INPUT_SCHEMA,
            "UpdateRestApi" => crate::ops::types::UPDATE_REST_API_INPUT_SCHEMA,
            other => panic!("no schema is wired for {other:?}"),
        }
    }

    /// The refusal `operation` states for `violations`, through that operation's own
    /// input schema.
    fn stated_refusal(operation: &str, violations: &[Violation]) -> Option<Refused> {
        refusal(
            operation,
            schema_of(operation),
            violations,
            // No list of the request is offered, so a clause stated at a collection member
            // states no value — which is what a case here asserts.
            &HashMap::new(),
        )
    }

    /// A path is rooted at the operation's own input shape, for every operation name
    /// shape this service's model holds.
    #[test]
    fn a_validation_path_is_rooted_at_the_operations_input_shape() {
        // (operation, expected root) — three the recordings cover plus operations whose
        // names differ in shape (one word, an acronym, a trailing plural).
        let rows: [(&str, &str); 6] = [
            ("UpdateDocumentationVersion", "updateDocumentationVersionInput"),
            ("UpdateRestApi", "updateRestApiInput"),
            ("UpdateApiKey", "updateApiKeyInput"),
            ("PutGatewayResponse", "putGatewayResponseInput"),
            ("GetSdkTypes", "getSdkTypesInput"),
            ("TestInvokeAuthorizer", "testInvokeAuthorizerInput"),
        ];

        for (operation, expected) in rows {
            let actual = input_root(operation);
            assert_eq!(
                actual, expected,
                "case {operation:?}: expected the root {expected:?}, got {actual:?}"
            );
        }
    }

    /// A pattern loses the whole-value anchor PAIR and nothing else — and keeps it when
    /// the expression inside it can match no characters at all.
    #[test]
    fn a_pattern_is_rendered_without_its_whole_value_anchors() {
        // (case, modelled pattern, rendered pattern)
        let rows: [(&str, &str, &str); 18] = [
            // Source: `smithy_query(query="shape",
            // shape="com.amazonaws.apigateway#StatusCode")`.
            ("the modelled status code", r"^[1-5]\d\d$", r"[1-5]\d\d"),
            ("an anchored character class", "^[a-z]+$", "[a-z]+"),
            ("anchored at the start only", "^arn:aws:", "^arn:aws:"),
            ("anchored at the end only", "[0-9]+$", "[0-9]+$"),
            ("no anchor at all", r"\d{3}", r"\d{3}"),
            ("an escaped trailing dollar", r"^[a-z]+\$$", r"[a-z]+\$"),
            ("a fully anchored alternation", "^a$|^b$", "^a$|^b$"),
            ("a half-anchored alternation", "^a|b$", "^a|b$"),
            ("an alternation inside a group", "^(a|b)$", "(a|b)"),
            (
                "a class holding a literal caret",
                r"^[\^a-z]+$",
                r"[\^a-z]+",
            ),
            ("a negated character class", r"^[^/]+$", r"[^/]+"),
            ("a class holding a literal dollar", "^[a-z$]+$", "[a-z$]+"),
            // An expression that matches the EMPTY value is found inside every value, so
            // it states nothing once unanchored and is emitted as declared. Source of the
            // first row: `smithy_query(query="shape",
            // shape="com.amazonaws.apigateway#DocumentationPartLocationStatusCode")`. The
            // rows after it are the other ways a model spells such a branch.
            (
                "the modelled documentation-part status code",
                r"^([1-5]\d\d|\*|\s*)$",
                r"^([1-5]\d\d|\*|\s*)$",
            ),
            ("a star quantifier", "^[a-z]*$", "^[a-z]*$"),
            ("an optional atom", "^a?$", "^a?$"),
            ("an empty alternative in a group", "^(a|)$", "^(a|)$"),
            ("a zero-length bound", "^[0-9]{0,3}$", "^[0-9]{0,3}$"),
            // An expression the matching engine cannot read says nothing about what it
            // rejects either, so it too is emitted as declared.
            ("an expression that does not compile", "^[a-z$", "^[a-z$"),
        ];

        for (case, modelled, expected) in rows {
            let stated = as_rendered(&ViolationKind::Pattern(modelled.to_string()));
            let ViolationKind::Pattern(actual) = &stated else {
                panic!("case {case:?} ({modelled}): expected a pattern, got {stated:?}")
            };
            assert_eq!(
                actual, expected,
                "case {case:?} ({modelled}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// Every constraint class the framework can report is stated with the rooted path,
    /// and only the two renderings above are changed.
    #[test]
    fn every_constraint_class_is_stated_with_the_rooted_path() {
        // (case, the violation the framework found, the clause this service states)
        let rows: [(&str, Violation, &str); 4] = [
            (
                "an enum value set",
                Violation {
                    path: "patchOperations.1.member.op".to_string(),
                    kind: ViolationKind::EnumValue(
                        ["add", "remove", "replace", "move", "copy", "test"]
                            .iter()
                            .map(|v| (*v).to_string())
                            .collect(),
                    ),
                    value: Some("invalid_op".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value 'invalid_op' at \
                 'updateRestApiInput.patchOperations.1.member.op' failed to satisfy \
                 constraint: Member must satisfy enum value set: \
                 [add, remove, move, test, replace, copy]",
            ),
            (
                "a pattern",
                Violation {
                    path: "statusCode".to_string(),
                    kind: ViolationKind::Pattern(r"^[1-5]\d\d$".to_string()),
                    value: Some("999".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value '999' at \
                 'updateRestApiInput.statusCode' failed to satisfy constraint: Member \
                 must satisfy regular expression pattern: [1-5]\\d\\d",
            ),
            (
                "an absent required member",
                Violation {
                    path: "name".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
                "1 validation error detected: Value null at 'updateRestApiInput.name' \
                 failed to satisfy constraint: Member must not be null",
            ),
            (
                "a length bound",
                Violation {
                    path: "tags.someKey.member".to_string(),
                    kind: ViolationKind::MaxLength(128),
                    value: Some("x".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value 'x' at \
                 'updateRestApiInput.tags.someKey.member' failed to satisfy constraint: \
                 Member must have length less than or equal to 128",
            ),
        ];

        for (case, found, expected) in rows {
            let stated = stated_refusal("UpdateRestApi", std::slice::from_ref(&found))
                .unwrap_or_else(|| panic!("case {case:?}: expected a reworded refusal"));
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected the code {VALIDATION_EXCEPTION}, got {:?}",
                stated.code
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// A violated member this service checks ITSELF is the operation's own semantic
    /// refusal; every other member of the same operation, and the same member on another
    /// operation, stay on the constraint layer's class.
    #[test]
    fn only_a_self_validated_member_is_refused_as_the_operations_own_bad_request() {
        // (case, operation, the violated member's path, the expected code)
        let rows: [(&str, &str, &str, &str); 5] = [
            (
                "the one member this service checks itself",
                "CreateAuthorizer",
                "type",
                BAD_REQUEST_EXCEPTION,
            ),
            (
                "another member of the same operation",
                "CreateAuthorizer",
                "name",
                VALIDATION_EXCEPTION,
            ),
            (
                "the same member name on another operation",
                "CreateDocumentationPart",
                "type",
                VALIDATION_EXCEPTION,
            ),
            (
                "a pattern on a URI label",
                "PutIntegrationResponse",
                "statusCode",
                VALIDATION_EXCEPTION,
            ),
            (
                "a nested enum member",
                "CreateRestApi",
                "endpointConfiguration.types.0.member",
                VALIDATION_EXCEPTION,
            ),
        ];

        for (case, operation, path, expected) in rows {
            let found = Violation {
                path: path.to_string(),
                kind: ViolationKind::EnumValue(vec!["ONE".to_string(), "TWO".to_string()]),
                value: Some("THREE".to_string()),
                sensitive: false,
            };
            let stated = stated_refusal(operation, std::slice::from_ref(&found))
                .unwrap_or_else(|| panic!("case {case:?}: expected a reworded refusal"));
            assert_eq!(
                stated.code, expected,
                "case {case:?}: expected the code {expected}, got {:?}",
                stated.code
            );
        }
    }

    /// Nothing to word is no refusal: a request that breaks no constraint is not
    /// answered here.
    #[test]
    fn no_violations_is_no_refusal() {
        let stated = stated_refusal("GetRestApi", &[]);
        assert!(
            stated.is_none(),
            "case no violations: expected None, got {stated:?}"
        );
    }

    /// A member this service checks ITSELF is stated in the operation's own sentence,
    /// whatever the constraint the value broke and whatever else the request broke with
    /// it: the envelope reports a constraint, which is not what that refusal says.
    #[test]
    fn a_self_validated_member_is_stated_in_the_operations_own_sentence() {
        let expected = crate::ops::create_authorizer::INVALID_AUTHORIZER_TYPE;
        let outside_the_catalog = Violation {
            path: "type".to_string(),
            kind: ViolationKind::EnumValue(
                ["COGNITO_USER_POOLS", "REQUEST", "TOKEN"]
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect(),
            ),
            value: Some("NOT_A_REAL_TYPE".to_string()),
            sensitive: false,
        };
        let absent = Violation {
            path: "type".to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };
        let another_member = Violation {
            path: "name".to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };

        // (case, the violations the framework found)
        let rows: [(&str, Vec<Violation>); 3] = [
            (
                "a value outside the catalog",
                vec![outside_the_catalog.clone()],
            ),
            ("the member left out", vec![absent]),
            (
                "the member and another one together",
                vec![another_member, outside_the_catalog.clone()],
            ),
        ];

        for (case, found) in rows {
            let stated = stated_refusal("CreateAuthorizer", &found)
                .unwrap_or_else(|| panic!("case {case:?}: expected a reworded refusal"));
            assert_eq!(
                stated.code, BAD_REQUEST_EXCEPTION,
                "case {case:?}: expected the code {BAD_REQUEST_EXCEPTION}, got {:?}",
                stated.code
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }

        // The same member on another operation stays on the envelope, so the sentence is
        // this member's and not the name's.
        let elsewhere = stated_refusal(
            "CreateDocumentationPart",
            std::slice::from_ref(&outside_the_catalog),
        )
        .expect("case another operation: expected a reworded refusal");
        assert_ne!(
            elsewhere.message, expected,
            "case another operation: expected the constraint envelope, got {:?}",
            elsewhere.message
        );
    }

    /// A violated member is named from the operation's input shape unless it travels in
    /// the REQUEST URI, which is named alone.
    #[test]
    fn a_uri_bound_member_is_named_without_the_input_shape_root() {
        // (case, operation, the violated member's path, the clause's member path) — the
        // rows span the three ways a member of this service travels: the query string, the
        // URI path and the body, plus a nested path under each.
        let rows: [(&str, &str, &str, &str); 5] = [
            // `PutRestApiRequest$mode` is `@httpQuery("mode")`
            // (`smithy_query(query="operation", operation="PutRestApi")`).
            ("a query member", "PutRestApi", "mode", "mode"),
            // `restApiId` is the `@httpLabel` of the same operation: it travels in the URI
            // too, so it is named alone as well.
            (
                "a URI label of the same operation",
                "PutRestApi",
                "restApiId",
                "restApiId",
            ),
            (
                "a body member",
                "CreateRestApi",
                "name",
                "createRestApiInput.name",
            ),
            (
                // A nested body member that is NOT a collection ELEMENT: an element's own
                // clause is stated at the collection member instead, which
                // `tests/all/validation_message_rules.rs` pins on the wire.
                "a nested body member",
                "CreateRestApi",
                "endpointConfiguration.ipAddressType",
                "createRestApiInput.endpointConfiguration.ipAddressType",
            ),
            (
                "a member no schema of the operation declares",
                "PutRestApi",
                "sim2realNoSuchMember",
                "putRestApiInput.sim2realNoSuchMember",
            ),
        ];

        for (case, operation, path, expected) in rows {
            let found = Violation {
                path: path.to_string(),
                kind: ViolationKind::EnumValue(
                    ["merge", "overwrite"]
                        .iter()
                        .map(|value| (*value).to_string())
                        .collect(),
                ),
                value: Some("append".to_string()),
                sensitive: false,
            };
            let stated = stated_refusal(operation, std::slice::from_ref(&found))
                .unwrap_or_else(|| panic!("case {case:?}: expected a reworded refusal"));
            let clause = format!(
                "1 validation error detected: Value 'append' at '{expected}' failed to \
                 satisfy constraint: Member must satisfy enum value set: \
                 [overwrite, merge]"
            );
            assert_eq!(
                stated.message, clause,
                "case {case:?}: expected {clause:?}, got {:?}",
                stated.message
            );
        }
    }
}
