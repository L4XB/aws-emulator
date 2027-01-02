// SPDX-License-Identifier: CC0-1.0

//! The pure rules this module owns that a wire test cannot vary cheaply: which
//! host is an `execute-api` endpoint, how specifically a deployed resource path
//! matches a request path, and how an integration's `uri` is addressed. The served
//! behaviour is pinned end to end in `tests/all/execute_api_data_plane.rs`.

use super::*;

#[test]
fn an_execute_api_host_is_recognised_by_its_second_label() {
    // Rows differ along the api id, the region, the port, the scheme-level userinfo
    // and the endpoint variant — everything the rule generalises over — plus the hosts
    // that are NOT an api's invoke endpoint.
    let cases: &[(&str, Option<&str>)] = &[
        ("abc1230000.execute-api.us-east-1.amazonaws.com", Some("abc1230000")),
        ("0123456789.execute-api.eu-west-3.amazonaws.com", Some("0123456789")),
        ("a.execute-api.ap-southeast-2.amazonaws.com:443", Some("a")),
        (
            "abc1230000.execute-api-fips.us-gov-west-1.amazonaws.com",
            Some("abc1230000"),
        ),
        ("abc1230000.execute-api.cn-north-1.amazonaws.com.cn", Some("abc1230000")),
        // A label that merely starts with the endpoint's: a different host.
        ("abc1230000.execute-apifoo.us-east-1.amazonaws.com", None),
        // The control plane, whose first label names the service.
        ("apigateway.us-east-1.amazonaws.com", None),
        // The management API's own endpoint host: no api id in front of the label.
        ("execute-api.us-east-1.amazonaws.com", None),
        // Not an endpoint at all.
        ("127.0.0.1:9297", None),
        ("localhost", None),
        ("abc1230000.execute-api", None),
    ];
    for (host, expected) in cases {
        let resolved = api_id_of_host(host);
        assert_eq!(
            resolved, *expected,
            "case {host:?}: expected the api id {expected:?}, got {resolved:?}"
        );
    }
}

#[test]
fn a_vpc_endpoints_own_dns_name_names_the_endpoint_and_not_an_api() {
    // Rows differ along the id width EC2's pattern admits, the zonal suffix an
    // endpoint's per-zone name carries, the region, the port and the endpoint variant —
    // plus the hosts that name NO endpoint, which keep resolving by api id.
    let cases: &[(&str, Option<&str>)] = &[
        (
            "vpce-0123456789abcdef0.execute-api.us-west-2.vpce.amazonaws.com",
            Some("vpce-0123456789abcdef0"),
        ),
        // The zonal name of the SAME endpoint, which EC2 reports beside the regional
        // one: the zone is a suffix of the label, not part of the id.
        (
            "vpce-0123456789abcdef0-us-west-2a.execute-api.us-west-2.vpce.amazonaws.com",
            Some("vpce-0123456789abcdef0"),
        ),
        // AWS's own endpoint-specific public name carries a suffix of its own.
        (
            "vpce-0123456789abcdef0-01234567.execute-api.eu-west-1.vpce.amazonaws.com:443",
            Some("vpce-0123456789abcdef0"),
        ),
        // The eight-digit width the id pattern also admits.
        (
            "vpce-0123abcd.execute-api-fips.us-gov-west-1.vpce.amazonaws.com",
            Some("vpce-0123abcd"),
        ),
        // An api id that merely begins with the prefix is no endpoint id: neither
        // width, and not hexadecimal.
        ("vpce-xyz.execute-api.us-west-2.amazonaws.com", None),
        ("vpcezzzzzzz.execute-api.us-west-2.amazonaws.com", None),
        ("abc1230000.execute-api.us-east-1.amazonaws.com", None),
        // Not an `execute-api` endpoint host at all.
        ("vpce-0123456789abcdef0.s3.us-west-2.vpce.amazonaws.com", None),
        ("localhost", None),
    ];
    for (host, expected) in cases {
        let resolved = endpoint_of_host(host);
        assert_eq!(
            resolved, *expected,
            "case {host:?}: expected the endpoint id {expected:?}, got {resolved:?}"
        );
    }
}

#[test]
fn the_data_plane_path_prefix_names_the_api_before_the_stage() {
    // Rows differ along what follows the prefix (an api id with an invoke path, with a
    // stage alone, with nothing), along the SPELLING of the endpoint behind it (the
    // endpoint label and the api id, or the endpoint host itself, in each variant and
    // partition a host of it is written in), along the spelling of the prefix itself
    // (extra slashes, a label that merely starts with it, one segment of it alone) and
    // along paths that carry no prefix at all, which the other addressings read.
    //
    // The invoke path the prefix leaves is a PATH: it keeps the `/` that introduces it,
    // because it is what the stage reports as the request's own path.
    let cases: &[(&str, Option<(&str, &str)>)] = &[
        (
            "/_aws/execute-api/abc1230000/prod/pets",
            Some(("abc1230000", "/prod/pets")),
        ),
        (
            "/_aws/execute-api/abc1230000/prod",
            Some(("abc1230000", "/prod")),
        ),
        ("/_aws/execute-api/abc1230000", Some(("abc1230000", ""))),
        // The endpoint HOST spelling, which is what a client that rewrote the endpoint it
        // was handed carries across: the api is the host's own first label.
        (
            "/_aws/abc1230000.execute-api.us-east-1.amazonaws.com/prod/pets",
            Some(("abc1230000", "/prod/pets")),
        ),
        (
            "/_aws/abc1230000.execute-api.us-east-1.amazonaws.com/prod",
            Some(("abc1230000", "/prod")),
        ),
        (
            "/_aws/abc1230000.execute-api.us-east-1.amazonaws.com",
            Some(("abc1230000", "")),
        ),
        (
            "/_aws/0123456789.execute-api-fips.us-gov-west-1.amazonaws.com/live/pets",
            Some(("0123456789", "/live/pets")),
        ),
        (
            "/_aws/abc1230000.execute-api.cn-north-1.amazonaws.com.cn/prod/pets",
            Some(("abc1230000", "/prod/pets")),
        ),
        // Empty segments are not segments, so the same address spelled with extra
        // slashes names the same api, and the invoke path it leaves is read by
        // [`split_stage`], which drops them too.
        (
            "//_aws//execute-api//abc1230000//prod//pets",
            Some(("abc1230000", "//prod//pets")),
        ),
        // The prefix is read by exact segment equality, so a segment that merely starts
        // with it is a different path.
        ("/_awsx/execute-api/abc1230000/prod", None),
        ("/_aws/execute-apifoo/abc1230000/prod", None),
        // A segment that is no `execute-api` endpoint host carries no api id either.
        (
            "/_aws/abc1230000.execute-apifoo.us-east-1.amazonaws.com/prod",
            None,
        ),
        ("/_aws/127.0.0.1:9297/prod/pets", None),
        // The prefix with nothing after it names no api.
        ("/_aws/execute-api", None),
        ("/_aws", None),
        // No prefix at all: the api id or the stage leads, for the other addressings.
        ("/abc1230000/prod/pets", None),
        ("/prod/pets", None),
        ("/", None),
        ("", None),
    ];
    for (path, expected) in cases {
        let split = split_execute_api_prefix(path);
        assert_eq!(
            split, *expected,
            "case {path:?}: expected the api id and invoke path {expected:?}, got {split:?}"
        );
    }
}

#[test]
fn a_template_carries_a_directive_only_where_it_states_one() {
    // Rows differ along the construct and along the literal characters that merely
    // LOOK like one: a template that states no directive is RENDERED, so the detector
    // must not claim it has to be executed — and a reference is not a directive.
    let cases: &[(&str, bool)] = &[
        (r#"{"ok":true}"#, false),
        ("", false),
        // Literal `#` and `$` that introduce nothing.
        (r##"{"color":"#fff"}"##, false),
        (r#"{"price":"$5"}"#, false),
        (r##"{"anchor":"#"}"##, false),
        // Non-ASCII text, which nothing restricts a stored template to: the scan must
        // answer for it rather than fail on a byte index inside a character.
        (r#"{"msg":"café"}"#, false),
        ("☃", false),
        ("🙂 $ 🙂", false),
        ("☃#set($x = 1)", true),
        // References are the half that is rendered, not executed.
        (r#"{"msg":"café $input.params('x')"}"#, false),
        (r#"{"id":"$input.params('id')"}"#, false),
        (r#"{"id":"${input}"}"#, false),
        (r#"{"id":"$!input"}"#, false),
        // Directives and comments.
        ("#set($root = $input.path('$'))", true),
        ("#if($x)a#end", true),
        // A word that merely starts with a directive's name is literal text.
        ("#sets", false),
        ("#ifconfig", false),
        (r##"{"tag":"#end2end"}"##, false),
        ("#end", true),
        ("#set($x = 1)", true),
        ("## a comment", true),
        ("#* a block comment *#", true),
    ];
    for (template, directive) in cases {
        let detected = carries_velocity_directive(template);
        assert_eq!(
            detected, *directive,
            "case {template:?}: expected carries_velocity_directive to be {directive}, \
                 got {detected}"
        );
    }
}

#[test]
fn a_literal_segment_beats_a_parameter_which_beats_a_greedy_parameter() {
    // Rows differ along the template's form and the request's segment count: the
    // dimensions the specificity rule generalises over.
    let cases: &[(&str, &str, bool)] = &[
        ("/", "/", true),
        ("/pets", "/pets", true),
        ("/pets", "/pets/1", false),
        ("/pets/{petId}", "/pets/1", true),
        ("/pets/{petId}", "/pets", false),
        ("/pets/{petId}", "/pets/1/toys", false),
        ("/{proxy+}", "/pets/1/toys", true),
        ("/{proxy+}", "/", false),
        ("/pets/{proxy+}", "/pets/1/toys", true),
    ];
    for (template, request, matches) in cases {
        let scored = match_score(template, request).is_some();
        assert_eq!(
            scored, *matches,
            "case {template:?} vs {request:?}: expected a match of {matches}, got {scored}"
        );
    }
    let literal = match_score("/pets/mine", "/pets/mine").expect("the literal matches");
    let parameter = match_score("/pets/{petId}", "/pets/mine").expect("the parameter matches");
    let greedy = match_score("/{proxy+}", "/pets/mine").expect("the greedy parameter matches");
    assert!(
        literal > parameter && parameter > greedy,
        "case specificity: expected literal > parameter > greedy, got \
             {literal:?} > {parameter:?} > {greedy:?}"
    );
}

/// RULE: an integration `uri`'s `{name}` placeholders are filled in ONE pass over the `uri`
/// itself, so a value substituted for one name is never scanned for another name's
/// placeholder — the values are the caller's, so rescanning them would make the address the
/// product of their sizes rather than their sum.
#[test]
fn a_substituted_path_parameter_is_never_scanned_for_another_placeholder() {
    let mapped = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect()
    };
    /// One row: the integration's `uri`, the values mapped onto its path parameters, and the
    /// address the rule owes it.
    struct Addressing<'a> {
        uri: &'a str,
        mapped: &'a [(&'a str, &'a str)],
        expected: &'a str,
    }
    let case = |uri, mapped, expected| Addressing {
        uri,
        mapped,
        expected,
    };
    // Rows differ along what the mapped values carry and which placeholders the `uri` has:
    // a plain value, a value that spells another name's placeholder (twice, and in the name
    // that sorts FIRST so a per-name rewrite would rescan it), a placeholder no mapping
    // names, repeated placeholders of one name, and braces that are text rather than a
    // placeholder.
    let cases = [
        case("/orders/{id}", &[("id", "42")], "/orders/42"),
        case(
            "/a/{alpha}/b/{beta}",
            &[("alpha", "{beta}{beta}"), ("beta", "B")],
            "/a/{beta}{beta}/b/B",
        ),
        case(
            "/a/{alpha}/b/{beta}",
            &[("beta", "{alpha}"), ("alpha", "A")],
            "/a/A/b/{alpha}",
        ),
        case("/{proxy}", &[], "/{proxy}"),
        case("/{id}/{id}", &[("id", "7")], "/7/7"),
        case("/not-a-placeholder", &[("id", "7")], "/not-a-placeholder"),
        case("/open{id", &[("id", "7")], "/open{id"),
        case("/{}/x", &[("id", "7")], "/{}/x"),
    ];
    for row in &cases {
        let addressed = expanded_uri(row.uri, &mapped(row.mapped));
        assert_eq!(
            addressed, row.expected,
            "case {:?} with {:?}: expected {:?}, got {addressed:?}",
            row.uri, row.mapped, row.expected
        );
    }
}

/// RULE: a gateway response's template is rendered in ONE pass over the TEMPLATE, so a value
/// substituted for one `$context` name is never scanned for another name's reference — the
/// refusal's message and validation detail carry text the request influenced, so rescanning
/// them would make the body the PRODUCT of their sizes rather than their sum — and a
/// rendering that passes the body bound renders nothing at all, so the caller is answered the
/// default body.
#[test]
fn a_substituted_gateway_context_value_is_never_scanned_for_another_reference() {
    let refusal = |message: Cow<'static, str>, detail: Cow<'static, str>| GatewayRefusal {
        response_type: DEFAULT_4XX,
        message: Some(message),
        error_type: None,
        validation_detail: Some(detail.into_owned().into_boxed_str()),
        message_member: MESSAGE_MEMBER,
        document_ending: DocumentEnding::AtTheDocument,
    };
    /// One row: the stored template, the refusal's message and validation detail, and the
    /// body the rule owes — `None` for a rendering the bound refuses.
    struct Rendering {
        case: &'static str,
        template: String,
        message: Cow<'static, str>,
        detail: Cow<'static, str>,
        expected: Option<String>,
    }
    // A value whose own text spells a reference: substituted, it must travel into the body
    // as text. `validationErrorString` is substituted FIRST by name order, so a per-name
    // rewrite of the whole template would expand what it left behind.
    let spells_a_reference = "$context.error.message$context.error.message";
    // The bound row: a value large enough that repeating its reference passes the cap.
    let large = "x".repeat(64 * 1024);
    let cases = vec![
        Rendering {
            case: "API Gateway's own default template",
            template: r#"{"message":$context.error.messageString}"#.to_string(),
            message: Cow::Borrowed("Missing Authentication Token"),
            detail: Cow::Borrowed(""),
            expected: Some(r#"{"message":"Missing Authentication Token"}"#.to_string()),
        },
        Rendering {
            case: "the braced spelling of the same reference",
            template: r#"{"m":"${context.error.message}"}"#.to_string(),
            message: Cow::Borrowed("Forbidden"),
            detail: Cow::Borrowed(""),
            expected: Some(r#"{"m":"Forbidden"}"#.to_string()),
        },
        Rendering {
            case: "a validation detail that itself spells a reference",
            template: r#"{"d":"$context.error.validationErrorString"}"#.to_string(),
            message: Cow::Borrowed("Invalid request body"),
            detail: Cow::Borrowed(spells_a_reference),
            expected: Some(format!(r#"{{"d":"{spells_a_reference}"}}"#)),
        },
        Rendering {
            case: "a message that spells the validation detail's reference, both rendered",
            template: r#"$context.error.validationErrorString|$context.error.message"#
                .to_string(),
            message: Cow::Borrowed("$context.error.validationErrorString"),
            detail: Cow::Borrowed("$context.error.message"),
            expected: Some(
                "$context.error.message|$context.error.validationErrorString".to_string(),
            ),
        },
        Rendering {
            case: "a reference this refusal resolves nothing for, and the response type",
            template: r#"{"id":"$context.requestId","t":"$context.error.responseType"}"#
                .to_string(),
            message: Cow::Borrowed("Bad request"),
            detail: Cow::Borrowed(""),
            expected: Some(format!(
                r#"{{"id":"$context.requestId","t":"{DEFAULT_4XX}"}}"#
            )),
        },
        Rendering {
            case: "a `$` that is text rather than a reference",
            template: "a price of $5.00".to_string(),
            message: Cow::Borrowed("Bad request"),
            detail: Cow::Borrowed(""),
            expected: Some("a price of $5.00".to_string()),
        },
        Rendering {
            case: "a template whose rendering passes the body bound",
            template: "$context.error.message".repeat(8),
            message: Cow::Owned(large.clone()),
            detail: Cow::Borrowed(""),
            expected: None,
        },
    ];
    for row in &cases {
        let rendered = rendered_gateway_template(
            &row.template,
            &refusal(row.message.clone(), row.detail.clone()),
            // The refusals this table renders are the ones taken before the request resolved
            // to an api and a stage, which carry no call to render `$context` from.
            None,
        );
        assert_eq!(
            rendered, row.expected,
            "case {:?}: expected {:?}, got {:?}",
            row.case,
            row.expected.as_deref().map(|body| body.len()),
            rendered.as_deref().map(str::len)
        );
    }
}

/// RULE: the body of a refusal the endpoint renders ITSELF is exactly the document it rendered
/// and nothing past it, whichever serialization that document carries (a response type's own
/// compact default template, the envelope the service writes itself, or the sentence it states
/// as text) — so a client that compares, hashes or reads `Content-Length` off a refusal sees
/// exactly the bytes the endpoint sends.
///
/// Rows span every dimension the rule generalises over: the compact rendering of a response
/// type's own default template and the envelope the service serializes itself
/// (`SERVICE_SERIALIZED_RESPONSE_TYPES`), a class the gateway sets a sentence for and one it
/// sets none for (JSON `null`), both members a refusal carries its sentence under, a sentence
/// whose text is read off the request, and the one refusal the endpoint states with a text
/// media type, whose body is the sentence itself.
#[test]
fn a_default_gateway_response_body_ends_at_the_document_it_renders() {
    /// One row: what the refusal is, the refusal itself, and the document it renders, which is
    /// the whole of the body on the wire.
    struct Body {
        case: &'static str,
        refusal: GatewayRefusal,
        document: String,
    }
    let cases = vec![
        Body {
            case: "an api, stage or endpoint that serves nothing",
            refusal: FORBIDDEN,
            document: r#"{"message":"Forbidden"}"#.to_string(),
        },
        Body {
            // The class the recorded instance of this rule was taken on: its document is the
            // whole of the body, as every other class's is.
            case: "a route the deployment holds no method for",
            refusal: MISSING_AUTHENTICATION_TOKEN,
            document: r#"{"message":"Missing Authentication Token"}"#.to_string(),
        },
        Body {
            case: "a key-required method reached with no key",
            refusal: INVALID_API_KEY,
            document: r#"{"message":"Forbidden"}"#.to_string(),
        },
        Body {
            case: "a call that authenticated nobody",
            refusal: UNAUTHORIZED,
            document: r#"{"message":"Unauthorized"}"#.to_string(),
        },
        Body {
            case: "an identity token whose own expiry has passed",
            refusal: EXPIRED_IDENTITY_TOKEN,
            document: r#"{"message":"The incoming token has expired"}"#.to_string(),
        },
        Body {
            case: "a request the usage plan's rate admits no more of",
            refusal: THROTTLED,
            document: r#"{"message":"Too Many Requests"}"#.to_string(),
        },
        Body {
            case: "a request the usage plan's quota admits no more of",
            refusal: QUOTA_EXCEEDED,
            document: r#"{"message":"Limit Exceeded"}"#.to_string(),
        },
        Body {
            // One of the three classes the service serializes ITSELF, whose envelope carries
            // a SPACE after the member separator and ends at the document.
            case: "a content type the integration maps nothing for",
            refusal: UNSUPPORTED_MEDIA_TYPE,
            document: r#"{"message": "Unsupported Media Type"}"#.to_string(),
        },
        Body {
            case: "a request the stage's web ACL blocked",
            refusal: WAF_FILTERED,
            document: r#"{"message":"Forbidden"}"#.to_string(),
        },
        Body {
            case: "an authorizer whose decision could not be obtained",
            refusal: AUTHORIZER_CONFIGURATION_ERROR,
            document: r#"{"message":null}"#.to_string(),
        },
        Body {
            case: "an authorizer that ran and decided nothing",
            refusal: AUTHORIZER_FAILURE,
            document: r#"{"message":null}"#.to_string(),
        },
        Body {
            case: "a call the api's own resource policy denied",
            refusal: access_denied("User is not authorized to access this resource".to_string()),
            document: r#"{"Message":"User is not authorized to access this resource"}"#
                .to_string(),
        },
        Body {
            case: "a call the api's configuration cannot serve",
            refusal: API_CONFIGURATION_ERROR,
            document: r#"{"message": "Internal server error"}"#.to_string(),
        },
        Body {
            case: "an integration that did not answer in time",
            refusal: INTEGRATION_TIMEOUT,
            document: r#"{"message": "Endpoint request timed out"}"#.to_string(),
        },
        Body {
            case: "a payload the method's model does not admit",
            refusal: bad_request_body("object has missing required properties".to_string()),
            document: r#"{"message": "Invalid request body"}"#.to_string(),
        },
        Body {
            case: "a request missing the parameters the method requires",
            refusal: bad_request_parameters(&[
                "X-Required".to_string(),
                "tenant".to_string(),
            ]),
            document: r#"{"message": "Missing required request parameters: [X-Required, tenant]"}"#
                .to_string(),
        },
        Body {
            // The one refusal the endpoint states with a text media type: its body is the
            // sentence itself, which ends at the sentence.
            case: "a payload over the endpoint's own size limit",
            refusal: request_too_large(MAX_REQUEST_PAYLOAD_BYTES),
            document: ::service_common::front_door::content_length_exceeded_message(
                MAX_REQUEST_PAYLOAD_BYTES,
            ),
        },
    ];
    for row in &cases {
        let body = default_refusal_body(&row.refusal);
        let text = String::from_utf8(body.clone()).unwrap_or_else(|_| {
            panic!("case {:?}: the body must be UTF-8, got {body:?}", row.case)
        });
        assert_eq!(
            text, row.document,
            "case {:?}: expected {:?}, got {text:?}",
            row.case, row.document
        );
        // Nothing follows the document: a line feed, a space or a carriage return would be
        // whitespace this endpoint never sends.
        assert_eq!(
            text.trim_end(),
            text,
            "case {:?}: expected the body to end at the document, got {text:?}",
            row.case
        );
    }
}

/// RULE: a refusal a method's AUTHORIZER took is answered through the gateway response of the
/// class the failure belongs to, carrying THAT response type's own default body — so a
/// credential the endpoint could not authenticate earns the `ACCESS_DENIED` response's own
/// sentence, while the sentence reporting what evaluating an authorization document decided is
/// worded only for a refusal an evaluation really produced.
///
/// Rows span every class a user-pool authorizer's decision reports, plus the refusal of the
/// SAME response type that an evaluation DID produce, which keeps its own sentence: the two
/// share one status, so the body is all a client has to tell them apart.
#[test]
fn an_authorizer_refusal_carries_its_own_response_types_default_body() {
    /// The sentence a refusal an EVALUATION produced states, with the clause naming the
    /// outcome that evaluation reached.
    const EVALUATED_DENY: &str = "User is not authorized to access this resource with an \
                                  explicit deny in an identity-based policy";
    /// One row: what was refused, the refusal itself, and the response type, status and
    /// document it owes. Every row is a body the response type's own default template renders,
    /// so each is served as that document and nothing more.
    struct Refused {
        case: &'static str,
        refusal: GatewayRefusal,
        response_type: &'static str,
        status: &'static str,
        document: String,
    }
    let cases = vec![
        Refused {
            case: "a presented value the user-pool authorizer admits nobody for",
            refusal: cognito_refusal(cognito_user_pools::Refusal::Unauthorized),
            response_type: "UNAUTHORIZED",
            status: "401",
            document: r#"{"message":"Unauthorized"}"#.to_string(),
        },
        Refused {
            case: "a trusted pool's token whose own expiry has passed",
            refusal: cognito_refusal(cognito_user_pools::Refusal::Expired),
            response_type: "UNAUTHORIZED",
            status: "401",
            document: r#"{"message":"The incoming token has expired"}"#.to_string(),
        },
        Refused {
            // The credential never authenticated, so nothing evaluated a document for it and
            // there is no evaluation outcome to state.
            case: "a token of a trusted pool whose signature does not verify",
            refusal: cognito_refusal(cognito_user_pools::Refusal::Unverified),
            response_type: ACCESS_DENIED_TYPE,
            status: "403",
            document: r#"{"Message":"Access Denied"}"#.to_string(),
        },
        Refused {
            // The other half of the same response type: a caller the endpoint DID identify,
            // refused by what evaluating an authorization document decided about it.
            case: "an authorization document denying an identified caller",
            refusal: access_denied(EVALUATED_DENY.to_string()),
            response_type: ACCESS_DENIED_TYPE,
            status: "403",
            document: format!(r#"{{"Message":"{EVALUATED_DENY}"}}"#),
        },
    ];
    for row in &cases {
        let response_type = row.refusal.response_type();
        assert_eq!(
            response_type, row.response_type,
            "case {:?}: expected the {:?} gateway response, got {response_type:?}",
            row.case, row.response_type
        );
        let status = crate::state::default_gateway_status_code(response_type);
        assert_eq!(
            status,
            Some(row.status),
            "case {:?}: expected the response type's own {:?}, got {status:?}",
            row.case,
            row.status
        );
        let body = default_refusal_body(&row.refusal);
        let text = String::from_utf8(body.clone()).unwrap_or_else(|_| {
            panic!("case {:?}: the body must be UTF-8, got {body:?}", row.case)
        });
        let expected = row.document.clone();
        assert_eq!(
            text, expected,
            "case {:?}: expected {expected:?}, got {text:?}",
            row.case
        );
    }
}

/// One api's customization of `response_type`: the `application/json` template it answers that
/// type's body with where it declares one, and the status code it answers it under where it sets
/// one of its own.
///
/// `template` is `None` for a customization that declares a STATUS CODE ALONE, which leaves the
/// response type's own default body in force under the status the developer chose.
fn customization(
    response_type: &str,
    template: Option<&str>,
    status_code: Option<&str>,
) -> GatewayResponses {
    [(
        response_type.to_string(),
        crate::ops::types::GetGatewayResponseOutput {
            response_type: Some(response_type.to_string()),
            status_code: status_code.map(str::to_string),
            response_parameters: None,
            response_templates: template.map(|template| {
                [(JSON_CONTENT_TYPE.to_string(), template.to_string())]
                    .into_iter()
                    .collect()
            }),
            default_response: false,
        },
    )]
    .into_iter()
    .collect()
}

/// RULE: the default body of a refusal the endpoint renders ITSELF is the document that
/// refusal's own serialization produces followed by whatever the REFUSAL sends past it — the
/// single line terminator a CREDENTIAL refusal of the missing-token class carries, the one the
/// refusal of a route a CUSTOM DOMAIN NAME's leg could place no method for carries, and nothing
/// at all for every other class — whatever status the api answers the type under, while a body
/// an api's own `responseTemplates` entry rendered is served exactly as the template wrote it;
/// the `Content-Length` the answer announces counts whatever was sent ([`served_body`]).
///
/// Refusals of ONE response type are what this is about: a request whose method needed a
/// credential it did not carry and a request the deployment places no route for are both
/// answered through `MISSING_AUTHENTICATION_TOKEN`, under one status, one sentence and one
/// exception class — so the ending is the only thing that differs between them, and nothing
/// downstream of the refusal itself can tell them apart. The unplaceable route is itself two
/// refusals for the same reason: the LEG the request arrived on is all that separates the one
/// the api's own `execute-api` endpoint answers from the one a custom domain name of the
/// account answers ([`unplaceable_route`]).
///
/// Rows span what the rule generalises over: WHICH refusal of that one type earned the answer,
/// which leg an unplaceable route arrived on, what the api declares for it (nothing, a status
/// code ALONE, and a template of its own), and the neighbouring classes the same stage answers
/// a request through — under the compact template rendering, under the envelope the service
/// serializes itself, and under the one refusal it states as text.
#[test]
fn a_default_refusal_body_carries_the_ending_its_class_states() {
    /// The status a developer's status-only customization answers the refused type under: a
    /// choice of its own, so the row is told apart by more than its body.
    const DEVELOPER_STATUS: &str = "451";
    /// One row: what was refused, the customizations in force, the refusal, the document its
    /// serialization renders and what the endpoint sends PAST that document.
    struct Ended {
        case: &'static str,
        customizations: Option<GatewayResponses>,
        refusal: GatewayRefusal,
        document: String,
        terminator: &'static str,
    }
    let missing_token = r#"{"message":"Missing Authentication Token"}"#;
    let cases = vec![
        Ended {
            case: "a method whose authorization needed a credential the request did not carry",
            customizations: None,
            refusal: MISSING_AUTHENTICATION_CREDENTIAL,
            document: missing_token.to_string(),
            terminator: DOCUMENT_LINE_TERMINATOR,
        },
        Ended {
            case: "that same credential refusal under a status code the api declared alone",
            customizations: Some(customization(
                MISSING_AUTHENTICATION_TOKEN_TYPE,
                None,
                Some(DEVELOPER_STATUS),
            )),
            refusal: MISSING_AUTHENTICATION_CREDENTIAL,
            document: missing_token.to_string(),
            terminator: DOCUMENT_LINE_TERMINATOR,
        },
        Ended {
            case: "a route the api's own endpoint holds no method for, of that same type",
            customizations: None,
            refusal: unplaceable_route(false),
            document: missing_token.to_string(),
            terminator: NO_DOCUMENT_TERMINATOR,
        },
        Ended {
            case: "that route refusal under a status code the api declared alone",
            customizations: Some(customization(
                MISSING_AUTHENTICATION_TOKEN_TYPE,
                None,
                Some(DEVELOPER_STATUS),
            )),
            refusal: unplaceable_route(false),
            document: missing_token.to_string(),
            terminator: NO_DOCUMENT_TERMINATOR,
        },
        Ended {
            // The same unplaceable route, arrived on a CUSTOM DOMAIN NAME of the account:
            // one and the same type, status, sentence and class as the row above, ended one
            // line terminator past its document.
            case: "a route a custom domain name's leg holds no method for",
            customizations: None,
            refusal: unplaceable_route(true),
            document: missing_token.to_string(),
            terminator: DOCUMENT_LINE_TERMINATOR,
        },
        Ended {
            case: "that custom-domain route refusal under a status code the api declared alone",
            customizations: Some(customization(
                MISSING_AUTHENTICATION_TOKEN_TYPE,
                None,
                Some(DEVELOPER_STATUS),
            )),
            refusal: unplaceable_route(true),
            document: missing_token.to_string(),
            terminator: DOCUMENT_LINE_TERMINATOR,
        },
        Ended {
            // And under the api's own template for the type: a body a developer authored is
            // served as the template wrote it on that leg too.
            case: "that custom-domain route refusal under the api's own template for the type",
            customizations: Some(customization(
                MISSING_AUTHENTICATION_TOKEN_TYPE,
                Some(r#"{"refused":"$context.error.message"}"#),
                None,
            )),
            refusal: unplaceable_route(true),
            document: r#"{"refused":"Missing Authentication Token"}"#.to_string(),
            terminator: NO_DOCUMENT_TERMINATOR,
        },
        Ended {
            // The api's own template for that type: served as the template wrote it, so the
            // credential refusal appends nothing of its own to a body a developer authored.
            case: "the credential refusal under the api's own template for that type",
            customizations: Some(customization(
                MISSING_AUTHENTICATION_TOKEN_TYPE,
                Some(r#"{"refused":"$context.error.message"}"#),
                None,
            )),
            refusal: MISSING_AUTHENTICATION_CREDENTIAL,
            document: r#"{"refused":"Missing Authentication Token"}"#.to_string(),
            terminator: NO_DOCUMENT_TERMINATOR,
        },
        Ended {
            case: "a call that authenticated nobody",
            customizations: None,
            refusal: UNAUTHORIZED,
            document: r#"{"message":"Unauthorized"}"#.to_string(),
            terminator: NO_DOCUMENT_TERMINATOR,
        },
        Ended {
            case: "a key-required method reached with no key",
            customizations: None,
            refusal: INVALID_API_KEY,
            document: r#"{"message":"Forbidden"}"#.to_string(),
            terminator: NO_DOCUMENT_TERMINATOR,
        },
        Ended {
            // The envelope the service serializes ITSELF, whose separator carries a space.
            case: "a content type the integration maps no template for",
            customizations: None,
            refusal: UNSUPPORTED_MEDIA_TYPE,
            document: r#"{"message": "Unsupported Media Type"}"#.to_string(),
            terminator: NO_DOCUMENT_TERMINATOR,
        },
        Ended {
            // The one refusal the endpoint states with a text media type: its body is the
            // sentence itself, ended the same way.
            case: "a payload over the endpoint's own size limit",
            customizations: None,
            refusal: request_too_large(MAX_REQUEST_PAYLOAD_BYTES),
            document: ::service_common::front_door::content_length_exceeded_message(
                MAX_REQUEST_PAYLOAD_BYTES,
            ),
            terminator: NO_DOCUMENT_TERMINATOR,
        },
    ];
    for row in cases {
        let expected = format!("{}{}", row.document, row.terminator);
        let sent = refusal_response(row.customizations.as_ref(), row.refusal.clone());
        let served = served_body(row.case, &sent);
        assert_eq!(
            served, expected,
            "case {:?}: expected the body {expected:?} byte for byte, got {served:?}",
            row.case
        );
        // Stated again over the ENDING alone, so a row that happens to match the whole body
        // still says which bytes stand past the document: exactly the terminator its class
        // states, and no other whitespace.
        assert_eq!(
            &served[served.trim_end().len()..],
            row.terminator,
            "case {:?}: expected {:?} past the document, got {:?}",
            row.case,
            row.terminator,
            &served[served.trim_end().len()..]
        );
    }
}

/// RULE: the HTTP response a gateway-response refusal is SENT as carries the rendered document
/// and nothing else — a body the response type's own default template rendered, the envelope
/// the service serializes itself, the refusal it states as text and a developer's own template
/// all end at the document, with none of the template's own line terminator taken off it — and
/// the `Content-Length` the answer announces is that body's own byte length. WHICH refusals
/// state an ending of their own past the document is the subject of
/// [`a_default_refusal_body_carries_the_ending_its_class_states`], and that every response
/// TYPE's default body is otherwise unterminated is the sibling tables'
/// ([`every_refusal_class_is_served_under_the_ending_its_serialization_states`]), which spans
/// every value of the modelled type rather than the classes written out here.
///
/// Rows span what the rule generalises over: the refusal CLASS (4xx and 5xx, a class the
/// gateway sets a sentence for and one it sets none for), both serializations of the default
/// body (the response type's own compact template and the envelope the service serializes
/// itself), both members a refusal carries its sentence under, the one refusal the endpoint
/// states with a text media type, a developer's customization of the response type — including
/// a template whose own last byte IS a line terminator, which has to reach the caller exactly
/// as configured — the customization of the CLASS DEFAULT that stands in for the type, and a
/// customization answering the type under another status code.
#[test]
fn a_served_refusal_is_the_rendered_document_under_the_length_it_announces() {
    /// One row: what the refusal is, the customizations in force for the answer, the refusal
    /// itself, and the status, media type and body bytes the caller is owed.
    struct Sent {
        case: &'static str,
        customizations: Option<GatewayResponses>,
        refusal: GatewayRefusal,
        status: u16,
        content_type: &'static str,
        expected: String,
    }
    let cases = vec![
        Sent {
            case: "a call that authenticated nobody",
            customizations: None,
            refusal: UNAUTHORIZED,
            status: 401,
            content_type: JSON_CONTENT_TYPE,
            expected: "{\"message\":\"Unauthorized\"}".to_string(),
        },
        Sent {
            case: "a key-required method reached with no key",
            customizations: None,
            refusal: INVALID_API_KEY,
            status: 403,
            content_type: JSON_CONTENT_TYPE,
            expected: "{\"message\":\"Forbidden\"}".to_string(),
        },
        Sent {
            case: "a request the usage plan's rate admits no more of",
            customizations: None,
            refusal: THROTTLED,
            status: 429,
            content_type: JSON_CONTENT_TYPE,
            expected: "{\"message\":\"Too Many Requests\"}".to_string(),
        },
        Sent {
            // A class the gateway sets no error message for: its own default template renders
            // the quoted value of nothing, which is the JSON literal.
            case: "an authorizer whose decision could not be obtained",
            customizations: None,
            refusal: AUTHORIZER_CONFIGURATION_ERROR,
            status: 500,
            content_type: JSON_CONTENT_TYPE,
            expected: "{\"message\":null}".to_string(),
        },
        Sent {
            // The envelope the service serializes ITSELF, whose separator carries a space.
            case: "a call the api's configuration cannot serve",
            customizations: None,
            refusal: API_CONFIGURATION_ERROR,
            status: 500,
            content_type: JSON_CONTENT_TYPE,
            expected: r#"{"message": "Internal server error"}"#.to_string(),
        },
        Sent {
            // The other member a refusal carries its sentence under.
            case: "a call the api's own resource policy denied",
            customizations: None,
            refusal: access_denied("User is not authorized to access this resource".to_string()),
            status: 403,
            content_type: JSON_CONTENT_TYPE,
            expected: "{\"Message\":\"User is not authorized to access this resource\"}"
                .to_string(),
        },
        Sent {
            // The one refusal the endpoint states with a text media type: the body is the
            // sentence itself, bounded the same way.
            case: "a payload over the endpoint's own size limit",
            customizations: None,
            refusal: request_too_large(MAX_REQUEST_PAYLOAD_BYTES),
            status: 413,
            content_type: EDGE_REFUSAL_CONTENT_TYPE,
            expected: ::service_common::front_door::content_length_exceeded_message(
                MAX_REQUEST_PAYLOAD_BYTES,
            ),
        },
        Sent {
            case: "the api's own customization of the response type",
            customizations: Some(customization(
                "UNAUTHORIZED",
                Some(r#"{"error":"$context.error.message"}"#),
                None,
            )),
            refusal: UNAUTHORIZED,
            status: 401,
            content_type: JSON_CONTENT_TYPE,
            expected: r#"{"error":"Unauthorized"}"#.to_string(),
        },
        Sent {
            // A configured template whose own last byte IS a line terminator: it reaches the
            // caller exactly once, neither stripped nor doubled.
            case: "a customization whose own template ends in a line terminator",
            customizations: Some(customization(
                "UNAUTHORIZED",
                Some("{\"error\":\"$context.error.message\"}\n"),
                None,
            )),
            refusal: UNAUTHORIZED,
            status: 401,
            content_type: JSON_CONTENT_TYPE,
            expected: "{\"error\":\"Unauthorized\"}\n".to_string(),
        },
        Sent {
            case: "a customization answering the type under another status code",
            customizations: Some(customization(
                "UNAUTHORIZED",
                Some(r#"{"error":"$context.error.message"}"#),
                Some("403"),
            )),
            refusal: UNAUTHORIZED,
            status: 403,
            content_type: JSON_CONTENT_TYPE,
            expected: r#"{"error":"Unauthorized"}"#.to_string(),
        },
        Sent {
            // The class default stands in for a type the developer customized individually.
            case: "the customization of the class default standing in for the type",
            customizations: Some(customization(
                DEFAULT_4XX,
                Some(r#"{"denied":"$context.error.message"}"#),
                None,
            )),
            refusal: UNAUTHORIZED,
            status: 401,
            content_type: JSON_CONTENT_TYPE,
            expected: r#"{"denied":"Unauthorized"}"#.to_string(),
        },
    ];
    for row in cases {
        let sent = refusal_response(row.customizations.as_ref(), row.refusal.clone());
        assert_eq!(
            sent.status().as_u16(),
            row.status,
            "case {:?}: expected HTTP {}, got {}",
            row.case,
            row.status,
            sent.status().as_u16()
        );
        assert_eq!(
            sent.headers().get("content-type"),
            Some(row.content_type),
            "case {:?}: expected the media type {:?}, got {:?}",
            row.case,
            row.content_type,
            sent.headers().get("content-type")
        );
        let body = sent
            .body()
            .bytes()
            .unwrap_or_else(|| panic!("case {:?}: the refusal's body is in memory", row.case))
            .to_vec();
        let text = String::from_utf8(body.clone()).unwrap_or_else(|_| {
            panic!("case {:?}: the body must be UTF-8, got {body:?}", row.case)
        });
        assert_eq!(
            text, row.expected,
            "case {:?}: expected the body {:?}, got {text:?}",
            row.case, row.expected
        );
        assert_eq!(
            sent.headers().get("content-length"),
            Some(row.expected.len().to_string().as_str()),
            "case {:?}: expected the announced length {}, got {:?}",
            row.case,
            row.expected.len(),
            sent.headers().get("content-length")
        );
    }
}

/// The body `sent` carries, as text, having asserted that the length the answer ANNOUNCES is
/// that body's own byte count — which a byte appended after the rendered document would
/// overstate.
fn served_body(case: &str, sent: &RtResponse) -> String {
    let body = sent
        .body()
        .bytes()
        .unwrap_or_else(|| panic!("case {case:?}: the refusal's body is in memory"))
        .to_vec();
    assert_eq!(
        sent.headers().get("content-length"),
        Some(body.len().to_string().as_str()),
        "case {case:?}: expected the announced length {}, got {:?}",
        body.len(),
        sent.headers().get("content-length")
    );
    String::from_utf8(body.clone())
        .unwrap_or_else(|_| panic!("case {case:?}: the body must be UTF-8, got {body:?}"))
}

/// RULE: the body a gateway-response refusal that states NO ending of its own is served with is
/// the rendered document and nothing past it — so the response type's own compact default
/// template, the envelopes the service serializes itself and the refusal it states as text all
/// end at their document — and a developer's own template reaches the caller exactly as written
/// whatever class it customizes — and the `Content-Length` the answer announces is that body's
/// own byte length.
///
/// The ending is the REFUSAL's rather than its response type's
/// ([`a_default_refusal_body_carries_the_ending_its_class_states`] spans which refusals state
/// one), so each row below is built over a refusal stating none: what these rows pin is that no
/// response TYPE adds an ending of its own on top.
///
/// The tables above span the classes a refusal has been observed in; these rows span the WHOLE
/// set a stage answers a refusal through.
/// They are every value of the modelled gateway response type
/// (`smithy_query(query="shape", shape="com.amazonaws.apigateway#GatewayResponseType")`, read
/// off [`crate::ops::types::GATEWAY_RESPONSE_TYPE_VALUES`] rather than written out here) plus
/// the class the EDGE answers through that the enum names no value for
/// ([`REQUEST_URI_TOO_LONG_TYPE`]), each crossed with what the body is rendered FROM: the
/// response type's own default template over a class that sets a sentence and over one that
/// sets none — the `{"message":null}` both authorizer classes carry — and a developer's
/// customization of that very type, whose own document has to reach the caller byte for byte.
#[test]
fn every_refusal_class_is_served_under_the_ending_its_serialization_states() {
    // A customization naming the response type that fired and nothing the CALL decides, so
    // the document it renders to is known for every row.
    const CUSTOM_TEMPLATE: &str = r#"{"served":"$context.error.responseType"}"#;
    // The sentence the "class that sets one" rows carry: one of the fixed wordings this
    // endpoint answers a refusal with, so the rendered document is an ordinary one.
    const SENTENCE: &str = "Forbidden";

    for response_type in crate::ops::types::GATEWAY_RESPONSE_TYPE_VALUES
        .iter()
        .copied()
        .chain([REQUEST_URI_TOO_LONG_TYPE])
    {
        for (form, message) in [
            ("a class that sets a sentence", Some(SENTENCE)),
            ("a class that sets no message", None),
        ] {
            let refusal = GatewayRefusal {
                response_type,
                message: message.map(Cow::Borrowed),
                error_type: None,
                validation_detail: None,
                message_member: MESSAGE_MEMBER,
                document_ending: DocumentEnding::AtTheDocument,
            };
            let case = format!("{response_type}, {form}");
            let sent = refusal_response(None, refusal.clone());
            let served = served_body(&case, &sent);
            // Every class ends at the document it rendered, whichever serialization carries
            // it.
            assert_eq!(
                served.trim_end(),
                served,
                "case {case:?}: expected the body to end at the document, got {served:?}"
            );
            // The same class under the developer's own customization of it: the body is that
            // template's rendering exactly, with nothing appended to it either.
            let case = format!("{case}, customized");
            let sent = refusal_response(
                Some(&customization(response_type, Some(CUSTOM_TEMPLATE), None)),
                refusal,
            );
            let served = served_body(&case, &sent);
            let expected = format!(r#"{{"served":"{response_type}"}}"#);
            assert_eq!(
                served, expected,
                "case {case:?}: expected the body {expected:?}, got {served:?}"
            );
        }
    }
}

/// RULE: the body of a refusal the endpoint renders ITSELF, for a refusal stating no ending of
/// its own, is exactly the document it rendered and nothing past it — so its last byte is the
/// document's own last byte for every response type alike, and a client that compares, hashes
/// or length-checks the body reads the document and nothing else.
///
/// Which refusals DO state an ending past that document is
/// [`a_default_refusal_body_carries_the_ending_its_class_states`]'s subject; every row here is
/// built over a refusal stating none, so what they pin is that the TYPE adds nothing.
///
/// Where the tables above weigh each class against a written-out expectation, these rows weigh
/// it against the DOCUMENT the body itself carries: a JSON refusal is read back through the
/// parser, and past the document the body may carry nothing at all, so any
/// other byte appended after it fails whatever the wording is. The rows are every value of the modelled
/// gateway response type (`smithy_query(query="shape",
/// shape="com.amazonaws.apigateway#GatewayResponseType")`, read off
/// [`crate::ops::types::GATEWAY_RESPONSE_TYPE_VALUES`]) plus the class the EDGE answers through
/// that the enum names no value for ([`REQUEST_URI_TOO_LONG_TYPE`]), each crossed with a class
/// that sets a sentence and one that sets none, and with both members a refusal carries its
/// sentence under.
#[test]
fn a_rendered_refusal_body_carries_no_byte_past_its_document() {
    // One of the fixed wordings this endpoint answers a refusal with, so the rendered document
    // is an ordinary one, and a sentence whose own text ENDS in a line terminator, which the
    // document quotes rather than letting it reach the wire as a byte of its own.
    const SENTENCE: &str = "Forbidden";
    const SENTENCE_ENDING_IN_A_LINE_FEED: &str = "Forbidden\n";

    for response_type in crate::ops::types::GATEWAY_RESPONSE_TYPE_VALUES
        .iter()
        .copied()
        .chain([REQUEST_URI_TOO_LONG_TYPE])
    {
        for (form, message) in [
            ("a class that sets a sentence", Some(SENTENCE)),
            ("a class that sets no message", None),
            (
                "a sentence whose own text ends in a line feed",
                Some(SENTENCE_ENDING_IN_A_LINE_FEED),
            ),
        ] {
            for member in [MESSAGE_MEMBER, AUTHORIZATION_MESSAGE_MEMBER] {
                let refusal = GatewayRefusal {
                    response_type,
                    message: message.map(Cow::Borrowed),
                    error_type: None,
                    validation_detail: None,
                    message_member: member,
                    document_ending: DocumentEnding::AtTheDocument,
                };
                let case = format!("{response_type}, {form}, under {member}");
                let body = default_refusal_body(&refusal);
                let text = String::from_utf8(body.clone()).unwrap_or_else(|_| {
                    panic!("case {case:?}: the body must be UTF-8, got {body:?}")
                });
                // No response type's default body carries a byte past its document: the
                // document is the whole of it, and is what every assertion below is about.
                if refusal.content_type() == JSON_CONTENT_TYPE {
                    // The body is ONE JSON document: it parses, and what it parses to is the
                    // whole of it — a byte appended past the document would be read as
                    // insignificant trailing whitespace by the parser but would still be on
                    // the wire, which is what the length assertion below catches.
                    let document: ::serde_json::Value = ::serde_json::from_str(&text)
                        .unwrap_or_else(|error| {
                            panic!("case {case:?}: expected a JSON document, got {text:?}: {error}")
                        });
                    assert!(
                        document.is_object(),
                        "case {case:?}: expected a JSON object, got {document}"
                    );
                    assert!(
                        text.ends_with('}'),
                        "case {case:?}: expected the body to end at the document's own last \
                         byte, got {text:?}"
                    );
                    assert_eq!(
                        text.trim_end().len(),
                        text.len(),
                        "case {case:?}: expected no whitespace after the document, got {text:?}"
                    );
                } else {
                    // The one refusal the endpoint states with a text media type: the body is
                    // the sentence itself, with nothing added to it either.
                    assert_eq!(
                        text,
                        refusal.message_text(),
                        "case {case:?}: expected the sentence itself, got {text:?}"
                    );
                }
            }
        }
    }
}
