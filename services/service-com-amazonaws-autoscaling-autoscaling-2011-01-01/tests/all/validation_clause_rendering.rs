// SPDX-License-Identifier: CC0-1.0

//! What a `ValidationError` of this service's boundary STATES, over the awsQuery wire.
//!
//! The rule under test: the message is a strict template built from the request and the
//! model — `N validation error(s) detected: Value '<value>' at '<member path>' failed to
//! satisfy constraint: <requirement>` — in which
//!
//! * a `@pattern` requirement prints the expression with the anchor PAIR a whole-value
//!   expression wraps it in removed;
//! * the value is the one the request carried, in full — a LIST included, quoted as
//!   `[<element>, …]` rather than summarised by its size;
//! * a constraint broken by one of a list's ELEMENTS is stated ONCE at the LIST member —
//!   the whole list as the value, the member named with no position and no collection step,
//!   and the element shape's WHOLE declared constraint set nested inside
//!   `Member must satisfy constraint: [ … ]`.
//!
//! and, for the one refusal a HANDLER states here, that `DescribeScheduledActions` answers a
//! group the account does not hold with one sentence naming it.
//!
//! Each table below spans what its rule generalises over — which operation and member carry
//! the constraint, which constraint class the value broke, how many elements of the list
//! broke it and where in the list they sat, and how large the list or the value was — and
//! asserts the WHOLE message of every row, so no row can pass by being refused for another
//! reason.

use crate::support::{borrowed, new_engine, p, query, router_with, tag_value, xml_unescape};

/// The error code Amazon EC2 Auto Scaling answers every refusal of a request's arguments
/// with. Spelled out here rather than imported, so a wrong constant in the implementation
/// cannot make a row pass.
const VALIDATION_ERROR: &str = "ValidationError";

/// The expression `AsciiStringMaxLen255` declares, as the MODEL writes it
/// (`smithy_query(query="shape",shape="AsciiStringMaxLen255")`): the shape every lifecycle
/// hook name member targets.
const ASCII_NAME_PATTERN: &str = r"^[A-Za-z0-9\-_\/]+$";

/// The expression `XmlStringMaxLen255`, `XmlStringMaxLen19` and `ResourceName` all declare,
/// as the model writes it
/// (`smithy_query(query="shape",shape="XmlStringMaxLen255,XmlStringMaxLen19,ResourceName")`)
/// — the printable range, written with the astral planes as a UTF-16 surrogate pair range.
const XML_STRING_PATTERN: &str =
    r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$";

/// `expression` as a clause PRINTS it: the body inside the anchor pair a whole-value
/// expression wraps it in, and the expression itself when it carries no such pair.
///
/// Derived here from the model's own text rather than written out per row, so a row states
/// which expression the member declares and this states the one rendering under test.
fn printed(expression: &str) -> String {
    match expression
        .strip_prefix('^')
        .and_then(|body| body.strip_suffix('$'))
    {
        Some(body) => body.to_string(),
        None => expression.to_string(),
    }
}

/// The requirement a clause states for a value outside its member's `@pattern`.
fn pattern_requirement(expression: &str) -> String {
    format!(
        "Member must satisfy regular expression pattern: {}",
        printed(expression)
    )
}

/// The requirement a clause states for a value longer than its member's `@length` maximum.
fn length_requirement(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement a clause states at a LIST member for a constraint its ELEMENTS broke: the
/// element shape's whole declared set, in the order a clause states it — the `@length`
/// maximum, then its minimum, then the `@pattern`.
fn element_set(max: usize, min: usize, expression: &str) -> String {
    format!(
        "Member must satisfy constraint: [{}, Member must have length greater than or equal to \
         {min}, {}]",
        length_requirement(max),
        pattern_requirement(expression)
    )
}

/// The whole message one validation error states.
fn one_error(value: &str, member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The member path the validating walk names the request member `submitted` at: a member
/// names itself in lowerCamel there, where an awsQuery request spells it as the model
/// declares it (`aws_smithy_schema_server::constraints::path::member`).
fn clause_member(submitted: &str) -> String {
    let mut characters = submitted.chars();
    match characters.next() {
        Some(first) => first.to_lowercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// The request parameter one element of the list member `submitted` sits at, as an awsQuery
/// request spells it: the 1-based position after the collection step.
fn element_at(submitted: &str, position: usize) -> String {
    format!("{submitted}.member.{position}")
}

/// `elements` as a clause quotes the list that holds them.
fn quoted_list(elements: &[String]) -> String {
    format!("[{}]", elements.join(", "))
}

/// The request parameters a row carries beside the member under test.
type Members = Vec<(String, String)>;

/// One row of the `@pattern` table: the case, the action, the members it carries beside the
/// hook name, and the hook name submitted.
type PatternRow = (&'static str, &'static str, Members, &'static str);

/// One row of the list-`@length` table: the case, the action, the members it carries, the
/// list member, its elements and the member's `@length` maximum.
type ListLengthRow = (
    &'static str,
    &'static str,
    Members,
    &'static str,
    Vec<String>,
    usize,
);

/// One row of the element-constraint table: the case, the action, the members it carries,
/// the list member, its elements and the element set a clause nests.
type ElementRow = (
    &'static str,
    &'static str,
    Members,
    &'static str,
    Vec<String>,
    String,
);

/// One row of the over-long-value table: the case, the action, the members it carries, the
/// member the request spells, the member a clause names and the `@length` maximum.
type ValueRow = (
    &'static str,
    &'static str,
    Members,
    &'static str,
    String,
    usize,
);

/// Post `action` with `params` on a fresh emulator and answer the status, the wire error
/// code and the message.
async fn answered(action: &str, params: &[(String, String)]) -> (u16, String, String) {
    let router = router_with(new_engine());
    let (status, body) = query(&router, action, &borrowed(params)).await;
    (
        status,
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
    )
}

/// Assert that `action` carrying `params` is refused 400 `ValidationError` with exactly
/// `expected`, and answer the message so a caller can assert more about it.
async fn assert_refused(
    case: &str,
    action: &str,
    params: &[(String, String)],
    expected: &str,
) -> String {
    let (status, code, message) = answered(action, params).await;
    assert_eq!(
        (status, code.as_str()),
        (400, VALIDATION_ERROR),
        "case {case:?}: expected a 400 {VALIDATION_ERROR}, got {status} {code:?} with \
         {message:?}"
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message {expected:?}, got {message:?}"
    );
    message
}

/// RULE: a `@pattern` requirement prints the expression with its anchor pair removed,
/// whichever member of whichever operation declared it.
///
/// The rows span the operations that read a name member declaring an anchored expression and
/// the kind of character that put the value outside it, so no row depends on one operation
/// or one rejected character.
#[tokio::test]
async fn a_pattern_requirement_prints_the_expression_without_its_anchor_pair() {
    // (case, action, the members it carries beside the hook name, the hook name submitted)
    let rows: Vec<PatternRow> = vec![
        (
            "a dot in a hook name a delete names",
            "DeleteLifecycleHook",
            vec![p("AutoScalingGroupName", "asg-clause")],
            "launch.wait",
        ),
        (
            "a space in a hook name a put names",
            "PutLifecycleHook",
            vec![p("AutoScalingGroupName", "asg-clause")],
            "launch wait",
        ),
        (
            "a colon in a hook name a callback names",
            "CompleteLifecycleAction",
            vec![
                p("AutoScalingGroupName", "asg-clause"),
                p("LifecycleActionResult", "CONTINUE"),
            ],
            "launch:wait",
        ),
        (
            "a plus in a hook name a heartbeat names",
            "RecordLifecycleActionHeartbeat",
            vec![p("AutoScalingGroupName", "asg-clause")],
            "launch+wait",
        ),
    ];
    for (case, action, members, value) in rows {
        let mut params = members;
        params.push(p("LifecycleHookName", value));
        let expected = one_error(
            value,
            &clause_member("LifecycleHookName"),
            &pattern_requirement(ASCII_NAME_PATTERN),
        );
        assert_refused(case, action, &params, &expected).await;
    }
}

/// RULE: a LIST over its own `@length` is quoted as the list the request carried.
///
/// The rows span the two bounded lists this model declares and the size each was submitted
/// at, so no row depends on one member or one count
/// (`smithy_query(query="shape",shape="LifecycleHookNames,TerminationInstanceIds")`).
#[tokio::test]
async fn a_list_over_its_own_length_is_quoted_as_the_list_the_request_carried() {
    // (case, action, the members it carries, the list member, its elements, the maximum)
    let rows: Vec<ListLengthRow> = vec![
        (
            "one hook name past the fifty a read may name",
            "DescribeLifecycleHooks",
            vec![p("AutoScalingGroupName", "asg-clause")],
            "LifecycleHookNames",
            (1..=51).map(|index| format!("hook-{index:02}")).collect(),
            50,
        ),
        (
            "one instance id past the hundred a termination may name",
            "TerminateInstanceInAutoScalingGroup",
            vec![
                p("AutoScalingGroupName", "asg-clause"),
                p("ShouldDecrementDesiredCapacity", "true"),
            ],
            "InstanceIds",
            (1..=101).map(|index| format!("i-{index:017x}")).collect(),
            100,
        ),
    ];
    for (case, action, members, submitted, elements, max) in rows {
        let mut params = members;
        for (index, element) in elements.iter().enumerate() {
            params.push(p(&element_at(submitted, index + 1), element.clone()));
        }
        let expected = one_error(
            &quoted_list(&elements),
            &clause_member(submitted),
            &length_requirement(max),
        );
        assert_refused(case, action, &params, &expected).await;
    }
}

/// RULE: a constraint broken by one of a list's ELEMENTS is stated once at the LIST member,
/// quoting the whole list and nesting the element shape's whole declared set — so two
/// offending elements of one list are ONE validation error, and the clause names no position
/// and no collection step.
///
/// The rows span the list members of four operations, the two element shapes they target,
/// which constraint class the element broke, and how many elements broke it and where they
/// sat — which is everything the grouping generalises over.
#[tokio::test]
async fn an_element_constraint_is_stated_once_at_the_list_member() {
    // (case, action, the members it carries, the list member, its elements, the element set)
    let rows: Vec<ElementRow> = vec![
        (
            "one over-long launch configuration name",
            "DescribeLaunchConfigurations",
            Vec::new(),
            "LaunchConfigurationNames",
            vec!["c".repeat(256)],
            element_set(255, 1, XML_STRING_PATTERN),
        ),
        (
            "an over-long process name after a well-formed one",
            "ResumeProcesses",
            vec![p("AutoScalingGroupName", "asg-clause")],
            "ScalingProcesses",
            vec!["AZRebalance".to_string(), "P".repeat(256)],
            element_set(255, 1, XML_STRING_PATTERN),
        ),
        (
            "an over-long instance id, whose element shape is the narrower one",
            "TerminateInstanceInAutoScalingGroup",
            vec![
                p("AutoScalingGroupName", "asg-clause"),
                p("ShouldDecrementDesiredCapacity", "false"),
            ],
            "InstanceIds",
            vec![
                "i-0123456789abcdef0".to_string(),
                "i-00000000000000001x".to_string(),
            ],
            element_set(19, 1, XML_STRING_PATTERN),
        ),
        (
            "two hook names outside the element's pattern, in one list",
            "DescribeLifecycleHooks",
            vec![p("AutoScalingGroupName", "asg-clause")],
            "LifecycleHookNames",
            vec![
                "launch.wait".to_string(),
                "ok-name".to_string(),
                "terminate wait".to_string(),
            ],
            element_set(255, 1, ASCII_NAME_PATTERN),
        ),
    ];
    for (case, action, members, submitted, elements, requirement) in rows {
        let mut params = members;
        for (index, element) in elements.iter().enumerate() {
            params.push(p(&element_at(submitted, index + 1), element.clone()));
        }
        let expected = one_error(
            &quoted_list(&elements),
            &clause_member(submitted),
            &requirement,
        );
        let message = assert_refused(case, action, &params, &expected).await;
        assert!(
            !message.contains(".member'"),
            "case {case:?}: the clause must name no position and no collection step, got \
             {message:?}"
        );
    }
}

/// RULE: the whole value the request carried is quoted, however long it was — the clause is
/// the only place the server reports the offending input back — and it is stated at the
/// member the SERVICE checked, which for the group name a callback is authorized against is
/// the identifier of the authorization resource built from it.
///
/// The rows span the three string widths this model bounds a member at, each submitted one
/// character past its maximum, so no row depends on one bound
/// (`smithy_query(query="shape",shape="XmlStringMaxLen19,XmlStringMaxLen255,ResourceName")`).
#[tokio::test]
async fn an_over_long_value_is_quoted_in_full() {
    // (case, action, the members it carries, the member submitted, the member a clause
    //  names, its length maximum)
    let rows: Vec<ValueRow> = vec![
        (
            "an instance id past nineteen characters",
            "SetInstanceHealth",
            vec![p("HealthStatus", "Healthy")],
            "InstanceId",
            clause_member("InstanceId"),
            19,
        ),
        (
            "a group name past two hundred and fifty-five characters",
            "DescribeLifecycleHooks",
            Vec::new(),
            "AutoScalingGroupName",
            clause_member("AutoScalingGroupName"),
            255,
        ),
        (
            "a group name past the sixteen hundred a callback admits, which that callback \
             checks as the identifier of the resource it is authorized against",
            "CompleteLifecycleAction",
            vec![
                p("LifecycleHookName", "launch-wait"),
                p("LifecycleActionResult", "CONTINUE"),
            ],
            "AutoScalingGroupName",
            "authorizationResources.1.member.resourceIdentifier".to_string(),
            1600,
        ),
    ];
    for (case, action, members, submitted, member, max) in rows {
        let value = "v".repeat(max + 1);
        let mut params = members;
        params.push(p(submitted, value.clone()));
        let expected = one_error(&value, &member, &length_requirement(max));
        assert_refused(case, action, &params, &expected).await;
    }
}

/// RULE: `DescribeScheduledActions` answers a group the account does not hold with ONE
/// sentence naming the group it was asked for, and nothing else.
///
/// The rows differ in the name's length, character set, case and separators, which is what
/// the sentence's one variable part generalises over; `AutoScalingGroupName` is
/// `XmlStringMaxLen255` here, so the boundary admits every row and only the handler can
/// refuse it.
#[tokio::test]
async fn an_absent_group_is_refused_by_name_alone() {
    // (case, the group name the read asks for)
    let rows: Vec<(&str, String)> = vec![
        ("the shortest name the model admits", "a".to_string()),
        ("a name with separators", "sim-asg_group/01".to_string()),
        ("a mixed-case name", "AsgNoSuchGroup".to_string()),
        ("a name the length maximum admits", "g".repeat(255)),
    ];
    for (case, name) in rows {
        let expected = format!("Group {name} not found");
        assert_refused(
            case,
            "DescribeScheduledActions",
            &[p("AutoScalingGroupName", name.clone())],
            &expected,
        )
        .await;
    }
}

/// RULE: a refusal about the instances a request named is about the request as a WHOLE —
/// nothing it asked for happens — so it names EVERY id the group does not hold, in request
/// order, and the sentence agrees in number with the ids it names.
///
/// The rows differ in how many of the request's ids the group does not hold, which is what
/// the number of the sentence keys on, and in where in the list they sit.
#[tokio::test]
async fn a_refusal_names_every_instance_the_group_does_not_hold() {
    let router = router_with(new_engine());
    let group = "asg-clause-members";
    let (status, body) = query(
        &router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", group),
            ("LaunchTemplate.LaunchTemplateName", "lt-1"),
            ("MinSize", "0"),
            ("MaxSize", "3"),
            ("DesiredCapacity", "0"),
            ("AvailabilityZones.member.1", "us-west-2a"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "creating {group:?} must succeed, got {status} with {body:?}"
    );

    // (case, the ids the termination names, the sentence it is refused with)
    let rows: Vec<(&str, Vec<&str>, String)> = vec![
        (
            "one id the group does not hold",
            vec!["i-00000000000000001"],
            format!("Instance i-00000000000000001 is not part of Auto Scaling group {group}."),
        ),
        (
            "two ids the group does not hold",
            vec!["i-00000000000000001", "i-00000000000000002"],
            format!(
                "The instances i-00000000000000001, i-00000000000000002 are not part of Auto \
                 Scaling group {group}."
            ),
        ),
        (
            "three ids the group does not hold",
            vec![
                "i-00000000000000003",
                "i-00000000000000001",
                "i-00000000000000002",
            ],
            format!(
                "The instances i-00000000000000003, i-00000000000000001, i-00000000000000002 \
                 are not part of Auto Scaling group {group}."
            ),
        ),
    ];
    for (case, ids, expected) in rows {
        let mut params = vec![
            p("AutoScalingGroupName", group),
            p("ShouldDecrementDesiredCapacity", "false"),
        ];
        for (index, id) in ids.iter().enumerate() {
            params.push(p(&element_at("InstanceIds", index + 1), *id));
        }
        let (status, body) = query(
            &router,
            "TerminateInstanceInAutoScalingGroup",
            &borrowed(&params),
        )
        .await;
        let message = xml_unescape(&tag_value(&body, "Message"));
        assert_eq!(
            (status, tag_value(&body, "Code").as_str()),
            (400, VALIDATION_ERROR),
            "case {case:?}: expected a 400 {VALIDATION_ERROR}, got {status} with {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?}"
        );
    }
}
