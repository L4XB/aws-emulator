// SPDX-License-Identifier: CC0-1.0

//! The CLAUSES this service's request-validation message is built from, driven end to end
//! over its awsQuery HTTP surface with the shared harness in `crate::harness`.
//!
//! Four rules, each asserted over a SET of inputs rather than one request:
//!
//! 1. **An enumerated value set is listed in the order this service lists it.** The
//!    bracketed set inside `Member must satisfy enum value set: [ … ]` is part of the
//!    message's fixed text, and this front door holds the values a member admits in a
//!    hash table keyed on each value's own text and enumerates the table — so the order
//!    is neither the model's declaration order nor a sorted one. Each row states the
//!    sequence the service lists, and the test also pins it to be the same SET the model
//!    declares, read off the generated constant.
//! 2. **A clause quotes the value the request carried, in full.** The value between the
//!    quotes is the only place the server reports the offending input back, so however
//!    long it was it is echoed whole — never a prefix with a synthesized byte count after
//!    it, which is text no caller ever sent.
//! 3. **An application name must match `[^/]+` over its whole value.** A name carrying a
//!    path separator is refused even though it satisfies the member's modelled length
//!    bounds, and a name that breaks the expression AND a bound is refused for both, the
//!    expression first, with the clause count in the envelope's prefix. A name carried as
//!    one ELEMENT of a list member earns this service's collapsed clause for a collection,
//!    exactly as a modelled constraint broken there does.
//! 4. **A pagination token no page boundary matches is refused with one fixed sentence.**
//!    It carries no variable part: not the operation, and not the token the caller sent
//!    back.
//!
//! The envelope wording is stated through `crate::request_refusals::envelope`, so this
//! suite keeps no second copy of it.

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::harness::Emulator;
use crate::request_refusals::envelope;

/// The two renderings the framework's own constraint walk writes into a clause that AWS
/// never emits: the elision marker's opening, and the byte count that closes it.
const WALK_RENDERINGS: [&str; 2] = ["... [", " bytes]"];

/// One enumerated member a request can carry a value outside, the value it carries, and
/// the value set the refusal must list.
struct EnumCase {
    case: &'static str,
    action: &'static str,
    params: &'static [(&'static str, &'static str)],
    /// The request parameter the enumerated value is sent as, which is one of `params`.
    parameter: &'static str,
    /// The member path the clause names.
    member: &'static str,
    /// The value the request carried, echoed by the clause.
    rejected: &'static str,
    /// The sequence this service lists the enum's values in.
    ///
    /// Source: the bracketed list inside the validation message the request earns. It is
    /// the service's own sequence, so it is neither sorted nor the order the model
    /// declares the members in; the SET is the model's, which the second test pins.
    stated: &'static [&'static str],
    /// The same enum's values as the model declares them, read off the generated
    /// constant, so a row cannot advertise a value the service does not accept.
    declared: &'static [&'static str],
}

/// The rows span three enums of three different operations, each reached through a
/// different binding: a member of a nested STRUCTURE, a plain top-level member, and a
/// top-level member of an operation that takes no other constrained member.
const ENUM_CASES: &[EnumCase] = &[
    EnumCase {
        case: "a source type outside SourceType",
        action: "CreateApplicationVersion",
        params: &[
            ("ApplicationName", "clause-app"),
            ("VersionLabel", "v1"),
            ("SourceBuildInformation.SourceType", "Tar"),
            ("SourceBuildInformation.SourceRepository", "S3"),
            ("SourceBuildInformation.SourceLocation", "clause-bucket/app.zip"),
        ],
        parameter: "SourceBuildInformation.SourceType",
        member: "sourceBuildInformation.sourceType",
        rejected: "Tar",
        stated: &["Zip", "Git"],
        declared: eb::ops::types::SOURCE_TYPE_VALUES,
    },
    EnumCase {
        case: "a severity outside EventSeverity",
        action: "DescribeEvents",
        params: &[("Severity", "CRITICAL")],
        parameter: "Severity",
        member: "severity",
        rejected: "CRITICAL",
        stated: &["FATAL", "TRACE", "WARN", "ERROR", "INFO", "DEBUG"],
        declared: eb::ops::types::EVENT_SEVERITY_VALUES,
    },
    EnumCase {
        case: "a managed-action status outside ActionStatus",
        action: "DescribeEnvironmentManagedActions",
        params: &[
            ("EnvironmentName", "clause-env"),
            ("Status", "Completed"),
        ],
        parameter: "Status",
        member: "status",
        rejected: "Completed",
        stated: &["Unknown", "Scheduled", "Pending", "Running"],
        declared: eb::ops::types::ACTION_STATUS_VALUES,
    },
];

/// RULE 1, over the rows above.
#[tokio::test]
async fn an_enum_value_set_is_listed_in_the_order_this_service_lists_it() {
    let emulator = Emulator::new();

    for EnumCase {
        case,
        action,
        params,
        member,
        rejected,
        stated,
        declared,
        ..
    } in ENUM_CASES
    {
        // The SET a row advertises is the model's: an order of that enum's members and
        // nothing else, so no row can name a value the service rejects or omit one it
        // accepts.
        let mut advertised: Vec<&str> = (*stated).to_vec();
        advertised.sort_unstable();
        let mut modelled: Vec<&str> = (*declared).to_vec();
        modelled.sort_unstable();
        assert_eq!(
            advertised, modelled,
            "case {case:?}: the stated order must list exactly the modelled values, stated \
             {advertised:?} against modelled {modelled:?}"
        );

        let refused = emulator.call(action, params).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, "ValidationError"),
            "case {case:?}: expected HTTP 400 ValidationError, got {} and body {}",
            refused.status,
            refused.body
        );
        let expected = format!(
            "{}Value '{rejected}' at '{member}' failed to satisfy constraint: Member must \
             satisfy enum value set: [{}]",
            envelope(1),
            stated.join(", ")
        );
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
    }

    // The other side of the same rule: every value the model declares passes the
    // boundary, so none of them is ever the rejected half of a sentence.
    for EnumCase {
        case,
        action,
        params,
        parameter,
        declared,
        ..
    } in ENUM_CASES
    {
        for value in *declared {
            let sent: Vec<(&str, &str)> = params
                .iter()
                .map(|(name, carried)| {
                    if name == parameter {
                        (*name, *value)
                    } else {
                        (*name, *carried)
                    }
                })
                .collect();
            let answered = emulator.call(action, &sent).await;
            assert_ne!(
                answered.error_code(),
                "ValidationError",
                "case {case:?}, value {value:?}: a modelled value must not be refused as \
                 malformed, got {} and body {}",
                answered.status,
                answered.body
            );
        }
    }
}

/// One over-long value a request can carry, and the clause it must earn.
struct EchoCase {
    case: &'static str,
    action: &'static str,
    /// The parameter the over-long value is sent as.
    parameter: &'static str,
    /// The other parameters the request carries.
    other: &'static [(&'static str, &'static str)],
    /// How long the value is.
    length: usize,
    /// The member path the clause names.
    member: &'static str,
    /// The requirement the clause states.
    requirement: &'static str,
}

/// RULE 2: the rows differ in how far past the framework's own echo ceiling of 256 bytes
/// the value reaches — one byte over its modelled maximum, exactly at the ceiling, one
/// past it, and far past it — and in the position the value is carried at: a plain member
/// and a member of one element of a list.
#[tokio::test]
async fn a_clause_quotes_the_whole_submitted_value() {
    let emulator = Emulator::new();

    let cases = [
        EchoCase {
            case: "a configuration option's resource name one past its maximum",
            action: "DescribeConfigurationOptions",
            parameter: "Options.member.1.ResourceName",
            other: &[
                ("ApplicationName", "clause-app"),
                ("Options.member.1.Namespace", "aws:autoscaling:scheduledaction"),
                ("Options.member.1.OptionName", "MinSize"),
            ],
            length: 257,
            member: "options.1.member.resourceName",
            requirement: "Member must have length less than or equal to 256",
        },
        EchoCase {
            case: "a resource name far past its maximum",
            action: "DescribeConfigurationOptions",
            parameter: "Options.member.1.ResourceName",
            other: &[
                ("ApplicationName", "clause-app"),
                ("Options.member.1.Namespace", "aws:autoscaling:scheduledaction"),
                ("Options.member.1.OptionName", "MinSize"),
            ],
            length: 1_024,
            member: "options.1.member.resourceName",
            requirement: "Member must have length less than or equal to 256",
        },
        EchoCase {
            case: "an application name at the framework's own echo ceiling",
            action: "CreateApplication",
            parameter: "ApplicationName",
            other: &[],
            length: 256,
            member: "applicationName",
            requirement: "Member must have length less than or equal to 100",
        },
        EchoCase {
            case: "an application name one past that ceiling",
            action: "CreateApplication",
            parameter: "ApplicationName",
            other: &[],
            length: 257,
            member: "applicationName",
            requirement: "Member must have length less than or equal to 100",
        },
        EchoCase {
            case: "a version label far past that ceiling",
            action: "CreateApplicationVersion",
            parameter: "VersionLabel",
            other: &[("ApplicationName", "clause-app")],
            length: 4_096,
            member: "versionLabel",
            requirement: "Member must have length less than or equal to 100",
        },
    ];

    for EchoCase {
        case,
        action,
        parameter,
        other,
        length,
        member,
        requirement,
    } in &cases
    {
        let submitted = "w".repeat(*length);
        let mut params: Vec<(&str, &str)> = (*other).to_vec();
        params.push((parameter, submitted.as_str()));
        let refused = emulator.call(action, &params).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, "ValidationError"),
            "case {case:?}: expected HTTP 400 ValidationError, got {} and body {}",
            refused.status,
            refused.body
        );
        let expected = format!(
            "{}Value '{submitted}' at '{member}' failed to satisfy constraint: {requirement}",
            envelope(1)
        );
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected the submitted value echoed in full, got {:?}",
            refused.error_message()
        );
        for rendering in WALK_RENDERINGS {
            assert!(
                !refused.error_message().contains(rendering),
                "case {case:?}: expected no {rendering:?} in the clause, got {:?}",
                refused.error_message()
            );
        }
    }
}

/// One application name a request can carry, and the clauses it must earn.
struct NameCase {
    case: &'static str,
    /// The name the request carries.
    name: &'static str,
    /// The requirements the refusal must state for it, in the order it must state them —
    /// empty for a name the service accepts.
    requirements: &'static [&'static str],
}

/// The requirement an application name outside the expression fails.
const EXPRESSION: &str = "Member must satisfy regular expression pattern: [^/]+";

/// The requirement an application name under its modelled minimum length fails.
const LENGTH_FLOOR: &str = "Member must have length greater than or equal to 1";

/// RULE 3: the rows span where the separator sits in the name (between two segments, at
/// either end, doubled), the empty name — which breaks the expression AND the member's
/// length floor — and the names the expression admits, including the shortest and the
/// longest the member's modelled bounds allow.
const NAME_CASES: &[NameCase] = &[
    NameCase {
        case: "a separator between two segments",
        name: "clause/app",
        requirements: &[EXPRESSION],
    },
    NameCase {
        case: "a leading separator",
        name: "/clause-app",
        requirements: &[EXPRESSION],
    },
    NameCase {
        case: "a trailing separator",
        name: "clause-app/",
        requirements: &[EXPRESSION],
    },
    NameCase {
        case: "two separators",
        name: "clause//app",
        requirements: &[EXPRESSION],
    },
    NameCase {
        case: "the empty name, which breaks the expression and the length floor",
        name: "",
        requirements: &[EXPRESSION, LENGTH_FLOOR],
    },
    NameCase {
        case: "an ordinary name",
        name: "clause-app",
        requirements: &[],
    },
    NameCase {
        case: "a name of one character, the modelled minimum",
        name: "c",
        requirements: &[],
    },
    NameCase {
        case: "a name carrying a dot and an underscore",
        name: "clause_app.v2",
        requirements: &[],
    },
];

/// RULE 3, over the rows above and over the operations an application name reaches this
/// service on: the scalar member of four different operations, and one ELEMENT of the list
/// member the operation that names several applications takes.
#[tokio::test]
async fn an_application_name_is_held_to_the_expression_it_must_match() {
    let emulator = Emulator::new();
    let longest = "n".repeat(100);

    /// One position an application name is carried at: the operation, the request
    /// parameter the name is sent as, the member path a clause is stated at, whether that
    /// clause is the COLLAPSED one this service states for a constraint one of a
    /// collection's elements broke, and the other parameters the request carries.
    struct Position {
        action: &'static str,
        parameter: &'static str,
        member: &'static str,
        collapsed: bool,
        other: &'static [(&'static str, &'static str)],
    }

    let positions: [Position; 5] = [
        Position {
            action: "ComposeEnvironments",
            parameter: "ApplicationName",
            member: "applicationName",
            collapsed: false,
            other: &[],
        },
        Position {
            action: "CreateApplication",
            parameter: "ApplicationName",
            member: "applicationName",
            collapsed: false,
            other: &[],
        },
        Position {
            action: "DescribeApplicationVersions",
            parameter: "ApplicationName",
            member: "applicationName",
            collapsed: false,
            other: &[],
        },
        Position {
            action: "CreateApplicationVersion",
            parameter: "ApplicationName",
            member: "applicationName",
            collapsed: false,
            other: &[("VersionLabel", "v1")],
        },
        Position {
            action: "DescribeApplications",
            parameter: "ApplicationNames.member.1",
            member: "applicationNames",
            collapsed: true,
            other: &[],
        },
    ];

    for Position {
        action,
        parameter,
        member,
        collapsed,
        other,
    } in positions
    {
        for NameCase {
            case,
            name,
            requirements,
        } in NAME_CASES
        {
            let label = format!("{action}: {case}");
            let mut params: Vec<(&str, &str)> = other.to_vec();
            params.push((parameter, name));
            let answered = emulator.call(action, &params).await;
            if requirements.is_empty() {
                assert_ne!(
                    answered.error_code(),
                    "ValidationError",
                    "case {label:?}: a name the expression admits must not be refused as \
                     malformed, got {} and body {}",
                    answered.status,
                    answered.body
                );
                continue;
            }
            assert_eq!(
                (answered.status, answered.error_code()),
                (400, "ValidationError"),
                "case {label:?}: expected HTTP 400 ValidationError, got {} and body {}",
                answered.status,
                answered.body
            );
            let expected = format!(
                "{}{}",
                envelope(requirements.len()),
                requirements
                    .iter()
                    .map(|requirement| if collapsed {
                        // A constraint one of a collection's ELEMENTS broke is stated
                        // once at the collection member, with the offending elements
                        // bracketed and the element requirement nested — this service's
                        // own form, which `request_refusals.rs` pins for its enumerated
                        // list members.
                        format!(
                            "Value '[{name}]' at '{member}' failed to satisfy constraint: \
                             Member must satisfy constraint: [{requirement}]"
                        )
                    } else {
                        format!(
                            "Value '{name}' at '{member}' failed to satisfy constraint: \
                             {requirement}"
                        )
                    })
                    .collect::<Vec<String>>()
                    .join("; ")
            );
            assert_eq!(
                answered.error_message(),
                expected,
                "case {label:?}: expected {expected:?}, got {:?}",
                answered.error_message()
            );
        }

        // The longest name the member's modelled bounds admit carries no separator, so it
        // reaches the handler like every other name the expression admits.
        let label = format!("{action}: a name of the modelled maximum length");
        let mut params: Vec<(&str, &str)> = other.to_vec();
        params.push((parameter, longest.as_str()));
        let answered = emulator.call(action, &params).await;
        assert_ne!(
            answered.error_code(),
            "ValidationError",
            "case {label:?}: expected the name to reach the handler, got {} and body {}",
            answered.status,
            answered.body
        );
    }
}

/// RULE 4: a pagination token this service cannot place in the order it pages is refused
/// with one fixed sentence, whichever paginated listing was asked and whatever the token
/// looked like.
#[tokio::test]
async fn an_unusable_pagination_token_is_refused_with_one_fixed_sentence() {
    let emulator = Emulator::new();

    // Rows span the paginated listings whose page boundary is a different kind of value —
    // an event sequence number, an environment id, an application version ARN, a platform
    // version ARN, a platform branch key — and the token forms a caller can send: a word
    // that is no boundary at all, a number, an ARN-shaped value, and the empty token.
    let actions = [
        "DescribeEvents",
        "DescribeEnvironments",
        "DescribeApplicationVersions",
        "ListPlatformVersions",
        "ListPlatformBranches",
    ];
    let tokens = [
        ("a word that names no boundary", "not-a-token"),
        ("a number", "999999"),
        (
            "an ARN-shaped value",
            "arn:aws:elasticbeanstalk:us-west-2::platform/Nonesuch/1.0.0",
        ),
        ("the empty token", ""),
    ];

    for action in actions {
        for (case, token) in tokens {
            let label = format!("{action}: {case}");
            let refused = emulator.call(action, &[("NextToken", token)]).await;
            assert_eq!(
                (refused.status, refused.error_code()),
                (400, "InvalidParameterValue"),
                "case {label:?}: expected HTTP 400 InvalidParameterValue, got {} and body {}",
                refused.status,
                refused.body
            );
            assert_eq!(
                refused.error_message(),
                eb::state::INVALID_PAGINATION_TOKEN_MESSAGE,
                "case {label:?}: expected the fixed sentence, got {:?}",
                refused.error_message()
            );
            assert!(
                !refused.error_message().contains(token) || token.is_empty(),
                "case {label:?}: the sentence must not echo the token, got {:?}",
                refused.error_message()
            );
        }
    }
}
