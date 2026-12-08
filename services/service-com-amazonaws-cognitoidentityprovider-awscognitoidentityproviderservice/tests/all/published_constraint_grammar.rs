// SPDX-License-Identifier: CC0-1.0

//! The grammar one OPERATION publishes for one MEMBER, over the wire, driven exactly as an
//! SDK drives it (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: **a constraint refusal advertises the expression the called
//! OPERATION's own validation layer holds for the member it refused, and that expression is
//! what decides the request: a value it admits is served through to the handler even where
//! the member's modelled `@pattern` refuses it, and a value it refuses earns a clause
//! quoting it even where that modelled pattern admits it. The same member name carries
//! different grammars on different operations, so the rendering and the check are read from
//! the operation AND the member; a member no operation publishes a grammar of its own for is
//! held to the modelled text and quotes it. Where the published dialect states so, a value
//! submitted EMPTY has the `@length` floor it missed stated ahead of the expression it does
//! not match; every other member keeps this endpoint's own order. An enumerated member's
//! refusal lists the value set this API publishes for that type, which is the set the type
//! declares and the newer values the live service enumerates beside them — and which values
//! are ADMITTED is still the type's own declaration.**
//!
//! The rows span what the rule generalises over: the member and the shape it targets
//! (`Username` -> `UsernameType`, `ClientId` -> `ClientIdType`, `AttributeName` ->
//! `AttributeNameType`, `ManagedLoginBrandingId` -> `ManagedLoginBrandingIdType`,
//! `ChallengeName` -> `ChallengeNameType`, from
//! `smithy_query(query="shape",shape="UsernameType,ClientIdType,AttributeNameType,\
//! ManagedLoginBrandingIdType,ChallengeNameType")`), the operation carrying it, where the
//! member sits (a top-level member and a member inside a list element), which requirement the
//! value breaks (an expression, a length floor, a length ceiling, an enumerated set) and —
//! for the admitted values — each whitespace code point the widest published class admits.
//!
//! The boundary tables are the other half: the same member on an operation that publishes
//! nothing of its own keeps the modelled expression and the modelled clause order, every
//! declared length bound still refuses what it refused before, and an enumerated type with
//! no published set is still listed as the model declares it.
//!
//! The harness is the one `log_delivery_configuration.rs` builds for this service, reached
//! through the test crate root rather than copied.

use serde_json::{json, Value};

use super::log_delivery_configuration::{call, error_code, error_message, ok, pool, router};

/// The error code every refusal of a bad parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The error code a lookup that resolved nothing carries.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The error code a call naming a user the pool does not hold carries.
const USER_NOT_FOUND: &str = "UserNotFoundException";

/// The whole message such a call is refused with, which names no username.
const USER_DOES_NOT_EXIST: &str = "User does not exist.";

/// A `UserPoolId` inside `UserPoolIdType`'s `@length` 1..55 and its `^[\w-]+_[0-9a-zA-Z]+$`,
/// carried by every row whose refusal is about another member.
const WELL_FORMED_POOL_ID: &str = "us-east-1_examplepool";

/// A `ClientId` inside `ClientIdType`'s `@length` 1..128 and its `^[\w+]+$`.
const WELL_FORMED_CLIENT_ID: &str = "1h57kf5cpq17m0eml12EXAMPLE";

/// A `Username` inside `UsernameType`'s own rules.
const WELL_FORMED_USERNAME: &str = "jane.doe";

/// An `AccessToken` inside `TokenModelType`'s `^[A-Za-z0-9-_=.]+$`.
const WELL_FORMED_ACCESS_TOKEN: &str = "header.payload.signature";

/// The expression the administrative delete publishes for a username: the modelled character
/// classes plus tab, newline and carriage return as the escapes the source spells them with,
/// then a space, a no-break space as the character itself, and an ideographic space as an
/// escape again.
const USERNAME_EXPRESSION_PUBLISHED: &str = concat!(
    r"[\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r ",
    "\u{a0}",
    r"\u3000]+"
);

/// The expression every other operation's username clause quotes: `UsernameType`'s own text
/// without the whole-value anchors.
const USERNAME_EXPRESSION_MODELLED: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";

/// The expression the administrative sign-in publishes for an app client id.
const CLIENT_ID_EXPRESSION_PUBLISHED: &str = r"[\w+-]+";

/// The expression every other operation's client id clause quotes.
const CLIENT_ID_EXPRESSION_MODELLED: &str = r"[\w+]+";

/// The expression the two operations below publish for an attribute name: narrower than
/// `AttributeNameType`'s own text, which admits tab, newline, carriage return and space.
const ATTRIBUTE_NAME_EXPRESSION_PUBLISHED: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";

/// `ManagedLoginBrandingIdType`'s expression as the model writes it, anchors included, which
/// is how a clause about that member quotes it: the id has to match it WHOLE.
const BRANDING_ID_EXPRESSION_AS_WRITTEN: &str =
    "^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[4][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}$";

/// A branding id inside that expression, for the row that embeds it in a longer value.
const WELL_FORMED_BRANDING_ID: &str = "4b8f2c1e-9d3a-4f7b-8c21-0a1b2c3d4e5f";

/// The challenge names a clause lists, in the order this endpoint states a value set in.
const CHALLENGE_NAMES_PUBLISHED: &str = "SELECT_CHALLENGE, SMS_MFA, NEW_PASSWORD_REQUIRED, \
     ADMIN_NO_SRP_AUTH, SMS_OTP, MFA_SETUP, EMAIL_OTP, SOFTWARE_TOKEN_MFA, PASSWORD_SRP, \
     EMAIL_MAGIC_LINK, DEVICE_PASSWORD_VERIFIER, MFA_BACKUP_CODE, SELECT_MFA_TYPE, \
     CUSTOM_CHALLENGE, PASSWORD_VERIFIER, WEB_AUTHN, PASSWORD, DEVICE_SRP_AUTH";

/// The `AuthFlowType` values this model declares
/// (`smithy_query(query="shape",shape="AuthFlowType")`), which is what a clause about an auth
/// flow lists: no row publishes a set for that type.
const AUTH_FLOWS_DECLARED: [&str; 8] = [
    "ADMIN_NO_SRP_AUTH",
    "ADMIN_USER_PASSWORD_AUTH",
    "CUSTOM_AUTH",
    "REFRESH_TOKEN",
    "REFRESH_TOKEN_AUTH",
    "USER_AUTH",
    "USER_PASSWORD_AUTH",
    "USER_SRP_AUTH",
];

/// The envelope the framework states one broken constraint in.
fn one_validation_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The envelope the framework states SEVERAL broken constraints in: the count it announces
/// and the clauses joined the way it joins them, in the order this endpoint states them.
fn validation_errors(clauses: &[String]) -> String {
    format!(
        "{} validation errors detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// The clause a refused member earns: the value the request carried, the member, the
/// requirement.
fn clause(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The clause a refused member whose value this service WITHHOLDS earns: the member and the
/// requirement, and no value at all.
fn withheld_clause(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement half of a `@pattern` clause.
fn must_match(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The requirement half of an enumerated clause.
fn must_be_one_of(values: &str) -> String {
    format!("Member must satisfy enum value set: [{values}]")
}

/// The requirement half of a length MINIMUM clause.
fn at_least(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// The requirement half of a length MAXIMUM clause.
fn at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// One row: a request, and the whole message its refusal states.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    expected: String,
}

/// Call each row and require the refusal it states, verbatim.
async fn refused(rows: Vec<Row>) {
    let router = router();
    for row in rows {
        let (status, payload) = call(&router, row.operation, &row.body).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, INVALID_PARAMETER),
            "case {:?}: expected a 400 {INVALID_PARAMETER}, got {status} with {payload}",
            row.case
        );
        let message = error_message(&payload);
        assert_eq!(
            message, row.expected,
            "case {:?}: expected {:?}, got {message:?}",
            row.case, row.expected
        );
    }
}

#[tokio::test]
async fn a_clause_quotes_the_expression_the_called_operation_publishes() {
    // An attribute name carrying a vertical tab, which no published class and no modelled
    // class admits.
    let vertical_tab_name = "email\u{b}";

    refused(vec![
        Row {
            case: "an empty username on the administrative delete, whose published class \
                   admits whitespace and whose expression is stated first",
            operation: "AdminDeleteUser",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "Username": "" }),
            expected: validation_errors(&[
                withheld_clause("username", &must_match(USERNAME_EXPRESSION_PUBLISHED)),
                withheld_clause("username", &at_least(1)),
            ]),
        },
        Row {
            case: "an empty attribute name inside one submitted MFA option, whose published \
                   class is narrower than the modelled one and whose floor is stated first",
            operation: "AdminSetUserSettings",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "Username": WELL_FORMED_USERNAME,
                "MFAOptions": [{ "AttributeName": "", "DeliveryMedium": "SMS" }],
            }),
            expected: validation_errors(&[
                clause("", "mFAOptions.1.member.attributeName", &at_least(1)),
                clause(
                    "",
                    "mFAOptions.1.member.attributeName",
                    &must_match(ATTRIBUTE_NAME_EXPRESSION_PUBLISHED),
                ),
            ]),
        },
        Row {
            case: "an attribute name carrying a vertical tab on the verification-code request",
            operation: "GetUserAttributeVerificationCode",
            body: json!({
                "AccessToken": WELL_FORMED_ACCESS_TOKEN,
                "AttributeName": vertical_tab_name,
            }),
            expected: one_validation_error(&clause(
                vertical_tab_name,
                "attributeName",
                &must_match(ATTRIBUTE_NAME_EXPRESSION_PUBLISHED),
            )),
        },
        Row {
            case: "an attribute name carrying a TAB, which the modelled class admits and the \
                   published one does not",
            operation: "GetUserAttributeVerificationCode",
            body: json!({
                "AccessToken": WELL_FORMED_ACCESS_TOKEN,
                "AttributeName": "email\t",
            }),
            expected: one_validation_error(&clause(
                "email\t",
                "attributeName",
                &must_match(ATTRIBUTE_NAME_EXPRESSION_PUBLISHED),
            )),
        },
        Row {
            case: "an attribute name carrying a SPACE, which the modelled class admits and \
                   the published one does not",
            operation: "GetUserAttributeVerificationCode",
            body: json!({
                "AccessToken": WELL_FORMED_ACCESS_TOKEN,
                "AttributeName": "email address",
            }),
            expected: one_validation_error(&clause(
                "email address",
                "attributeName",
                &must_match(ATTRIBUTE_NAME_EXPRESSION_PUBLISHED),
            )),
        },
        Row {
            case: "an attribute name carrying a space inside one submitted MFA option, which \
                   the modelled class admits and the published one does not",
            operation: "AdminSetUserSettings",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "Username": WELL_FORMED_USERNAME,
                "MFAOptions": [{ "AttributeName": "phone number", "DeliveryMedium": "SMS" }],
            }),
            expected: one_validation_error(&clause(
                "phone number",
                "mFAOptions.1.member.attributeName",
                &must_match(ATTRIBUTE_NAME_EXPRESSION_PUBLISHED),
            )),
        },
        Row {
            case: "an attribute name carrying a space in the SECOND submitted MFA option, \
                   named by the position it sat at",
            operation: "AdminSetUserSettings",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "Username": WELL_FORMED_USERNAME,
                "MFAOptions": [
                    { "AttributeName": "phone_number", "DeliveryMedium": "SMS" },
                    { "AttributeName": "phone number", "DeliveryMedium": "SMS" },
                ],
            }),
            expected: one_validation_error(&clause(
                "phone number",
                "mFAOptions.2.member.attributeName",
                &must_match(ATTRIBUTE_NAME_EXPRESSION_PUBLISHED),
            )),
        },
        Row {
            case: "an empty app client id on the administrative sign-in, whose published class \
                   admits a hyphen",
            operation: "AdminInitiateAuth",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "ClientId": "",
                "AuthFlow": "ADMIN_NO_SRP_AUTH",
            }),
            expected: validation_errors(&[
                clause("", "clientId", &at_least(1)),
                clause("", "clientId", &must_match(CLIENT_ID_EXPRESSION_PUBLISHED)),
            ]),
        },
        Row {
            case: "a branding id that is no UUID at all, quoted with the anchors the model \
                   writes",
            operation: "DeleteManagedLoginBranding",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "ManagedLoginBrandingId": "not-a-uuid",
            }),
            expected: one_validation_error(&clause(
                "not-a-uuid",
                "managedLoginBrandingId",
                &must_match(BRANDING_ID_EXPRESSION_AS_WRITTEN),
            )),
        },
        Row {
            case: "a well-formed branding id embedded in a longer value, which the anchored \
                   expression refuses as a whole",
            operation: "DeleteManagedLoginBranding",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "ManagedLoginBrandingId": format!("branding-{WELL_FORMED_BRANDING_ID}"),
            }),
            expected: one_validation_error(&clause(
                &format!("branding-{WELL_FORMED_BRANDING_ID}"),
                "managedLoginBrandingId",
                &must_match(BRANDING_ID_EXPRESSION_AS_WRITTEN),
            )),
        },
    ])
    .await;
}

#[tokio::test]
async fn the_modelled_text_stands_where_the_operation_publishes_nothing() {
    refused(vec![
        Row {
            case: "an empty username on a registration, which publishes no class of its own, \
                   so its clause quotes the modelled one and keeps this endpoint's order",
            operation: "SignUp",
            body: json!({ "ClientId": WELL_FORMED_CLIENT_ID, "Username": "" }),
            expected: validation_errors(&[
                withheld_clause("username", &must_match(USERNAME_EXPRESSION_MODELLED)),
                withheld_clause("username", &at_least(1)),
            ]),
        },
        Row {
            case: "a username carrying a space on an administrative read, which publishes no \
                   class of its own",
            operation: "AdminGetUser",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "Username": "jane doe" }),
            expected: one_validation_error(&withheld_clause(
                "username",
                &must_match(USERNAME_EXPRESSION_MODELLED),
            )),
        },
        Row {
            case: "an empty app client id on a read of one client, which publishes neither \
                   the class nor the order the administrative sign-in does",
            operation: "DescribeUserPoolClient",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "ClientId": "" }),
            expected: validation_errors(&[
                clause("", "clientId", &must_match(CLIENT_ID_EXPRESSION_MODELLED)),
                clause("", "clientId", &at_least(1)),
            ]),
        },
        Row {
            case: "a hyphen-bearing app client id on a read of one client, refused by the \
                   modelled class",
            operation: "DescribeUserPoolClient",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "ClientId": "has-a-dash" }),
            expected: one_validation_error(&clause(
                "has-a-dash",
                "clientId",
                &must_match(CLIENT_ID_EXPRESSION_MODELLED),
            )),
        },
        Row {
            case: "an attribute name carrying a vertical tab inside a submitted attribute \
                   pair, whose narrow class this API publishes by the SHAPE that member \
                   targets rather than by the operation carrying it",
            operation: "SignUp",
            body: json!({
                "ClientId": WELL_FORMED_CLIENT_ID,
                "Username": WELL_FORMED_USERNAME,
                "UserAttributes": [{ "Name": "given\u{b}name", "Value": "Jane" }],
            }),
            expected: one_validation_error(&clause(
                "given\u{b}name",
                "userAttributes.1.member.name",
                &must_match(ATTRIBUTE_NAME_EXPRESSION_PUBLISHED),
            )),
        },
    ])
    .await;
}

#[tokio::test]
async fn a_published_class_decides_the_request_it_governs() {
    let router = router();
    let user_pool_id = pool(&router, "a pool the administrative delete addresses", None).await;

    // Each whitespace code point the published class admits, and one it does not: the delete
    // is answered by the user lookup for the admitted ones — the pool holds no such user —
    // and refuses the form of the one outside it.
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "a username carrying a space",
            "sim2real probe spaced".to_string(),
            true,
        ),
        (
            "a username carrying a no-break space",
            "jane\u{a0}doe".to_string(),
            true,
        ),
        (
            "a username carrying an ideographic space",
            "jane\u{3000}doe".to_string(),
            true,
        ),
        (
            "a username carrying a tab",
            "jane\tdoe".to_string(),
            true,
        ),
        (
            "a username carrying a newline and a carriage return",
            "jane\r\ndoe".to_string(),
            true,
        ),
        (
            "a username the modelled class admits anyway",
            "jane.doe".to_string(),
            true,
        ),
        (
            "a username carrying a vertical tab, which the published class refuses too",
            "jane\u{b}doe".to_string(),
            false,
        ),
    ];

    for (case, username, admitted) in rows {
        let (status, payload) = call(
            &router,
            "AdminDeleteUser",
            &json!({ "UserPoolId": user_pool_id, "Username": username }),
        )
        .await;
        let (expected_code, expected_message) = if admitted {
            (USER_NOT_FOUND, USER_DOES_NOT_EXIST.to_string())
        } else {
            (
                INVALID_PARAMETER,
                one_validation_error(&withheld_clause(
                    "username",
                    &must_match(USERNAME_EXPRESSION_PUBLISHED),
                )),
            )
        };
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, expected_code, expected_message.as_str()),
            "case {case:?}: expected a 400 {expected_code} saying {expected_message:?}, got \
             {status} with {payload}"
        );
    }

    // The member's declared BOUNDS are no part of the publication: a username the published
    // class admits and the declared maximum does not is refused for that maximum alone.
    let over_long = format!("jane doe {}", "u".repeat(120));
    let (status, payload) = call(
        &router,
        "AdminDeleteUser",
        &json!({ "UserPoolId": user_pool_id, "Username": over_long }),
    )
    .await;
    let expected = one_validation_error(&withheld_clause("username", &at_most(128)));
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (400, INVALID_PARAMETER, expected.as_str()),
        "case a username past its ceiling: expected {expected:?}, got {status} with {payload}"
    );

    // The same publication on another member of another operation: a hyphen-bearing app
    // client id reaches the client lookup of the administrative sign-in, which is past the
    // form that member's shape declares.
    let (status, payload) = call(
        &router,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": "1h57kf5cpq17m0-EXAMPLE",
            "AuthFlow": "ADMIN_NO_SRP_AUTH",
            "AuthParameters": {
                "USERNAME": WELL_FORMED_USERNAME,
                "PASSWORD": "Passw0rd!2024",
            },
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload)),
        (400, RESOURCE_NOT_FOUND),
        "case a hyphen-bearing app client id: expected the client lookup's refusal, got \
         {status} with {payload}"
    );
    assert!(
        !error_message(&payload).contains("regular expression pattern"),
        "case a hyphen-bearing app client id: the refusal is the lookup's, not the form's, got \
         {:?}",
        error_message(&payload)
    );
}

#[tokio::test]
async fn an_enumerated_members_clause_lists_the_published_value_set() {
    refused(vec![
        Row {
            case: "a challenge name outside every set, on the administrative response",
            operation: "AdminRespondToAuthChallenge",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "ClientId": WELL_FORMED_CLIENT_ID,
                "ChallengeName": "NEW_PASSWORD_CHANGE",
            }),
            expected: one_validation_error(&clause(
                "NEW_PASSWORD_CHANGE",
                "challengeName",
                &must_be_one_of(CHALLENGE_NAMES_PUBLISHED),
            )),
        },
        Row {
            case: "the same type on the self-service response, which lists the same set",
            operation: "RespondToAuthChallenge",
            body: json!({
                "ClientId": WELL_FORMED_CLIENT_ID,
                "ChallengeName": "NEW_PASSWORD_CHANGE",
            }),
            expected: one_validation_error(&clause(
                "NEW_PASSWORD_CHANGE",
                "challengeName",
                &must_be_one_of(CHALLENGE_NAMES_PUBLISHED),
            )),
        },
    ])
    .await;

    // The boundary: an enumerated type this API publishes no set for is listed as the model
    // declares it, however this endpoint orders the values.
    let router = router();
    let (status, payload) = call(
        &router,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": WELL_FORMED_POOL_ID,
            "ClientId": WELL_FORMED_CLIENT_ID,
            "AuthFlow": "NOT_AN_AUTH_FLOW",
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload)),
        (400, INVALID_PARAMETER),
        "case an auth flow outside its set: expected a 400 {INVALID_PARAMETER}, got {status} \
         with {payload}"
    );
    let message = error_message(&payload);
    let listed = message
        .split_once("Member must satisfy enum value set: [")
        .and_then(|(_, tail)| tail.split_once(']'))
        .map(|(set, _)| set.to_string())
        .unwrap_or_else(|| panic!("case an auth flow outside its set: no set in {message:?}"));
    let mut listed: Vec<&str> = listed.split(", ").collect();
    listed.sort_unstable();
    let mut declared = AUTH_FLOWS_DECLARED.to_vec();
    declared.sort_unstable();
    assert_eq!(
        listed, declared,
        "case an auth flow outside its set: expected the values this model declares, got \
         {listed:?}"
    );
}

#[tokio::test]
async fn a_user_the_published_class_and_the_model_both_admit_is_deleted() {
    let router = router();
    let user_pool_id = pool(&router, "a pool the round trip deletes from", None).await;
    ok(
        &router,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": WELL_FORMED_USERNAME }),
    )
    .await;

    // The refusals above answer a broken rule and not every request: the delete still
    // deletes, and the read that follows it reports the user as gone.
    ok(
        &router,
        "AdminDeleteUser",
        &json!({ "UserPoolId": user_pool_id, "Username": WELL_FORMED_USERNAME }),
    )
    .await;
    let (status, payload) = call(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": WELL_FORMED_USERNAME }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (400, USER_NOT_FOUND, USER_DOES_NOT_EXIST),
        "the deleted user is gone from the pool, got {status} with {payload}"
    );
}
