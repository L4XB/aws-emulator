// SPDX-License-Identifier: CC0-1.0

//! WHICH not-found template an environment selector that resolves to nothing is
//! refused in, driven end to end over this service's awsQuery surface with the
//! shared harness in `crate::harness`.
//!
//! RULE: which template Elastic Beanstalk words the refusal in follows what the
//! call DOES with the environment, not what the selector carried. A call that
//! acts on an environment's own LIFECYCLE reports a selector it resolved nothing
//! for in the ACCOUNT-scoped template — `Environment not found with <Id|Name>:
//! <value> in account '<account>'`, naming the kind of identifier, the value the
//! request carried and the account the lookup was made in — while a call that
//! merely REPORTS ON an environment answers the lookup wording, `No Environment
//! found for <Member> = '<value>'.`.
//!
//! The rows differ along what the rule generalises over: the OPERATION (both
//! lifecycle calls against a reporting one), the selector MEMBER (`EnvironmentName`
//! and `EnvironmentId`) and the FORM of the value it carried (a name at each end of
//! the modelled bound, a name nothing carries, an id of the form the service issues
//! and a value that is not id-shaped at all) — the same selectors put to every
//! operation, so the template can only follow the operation.
//!
//! Both templates are written out here rather than imported from the service, so a
//! change to its builders that changes the wire wording fails this suite instead of
//! moving with it.

use crate::harness::Emulator;
use crate::lifecycle::account;

/// The application the fixture holds, so every refusal below is about the
/// environment selector and not about an application nothing resolves.
const APPLICATION: &str = "lifecycle-absence-template";

/// The modelled bound on `EnvironmentName` (`len 4..40`), from the member's own
/// constraint in this service's Smithy model.
const ENVIRONMENT_NAME_MIN: usize = 4;
const ENVIRONMENT_NAME_MAX: usize = 40;

/// The two calls that act on an environment's own lifecycle, with the extra member
/// each carries beside the selector (the update states a change; the termination
/// states none).
const LIFECYCLE_CALLS: [(&str, Option<(&str, &str)>); 2] = [
    ("UpdateEnvironment", Some(("Description", "never applied"))),
    ("TerminateEnvironment", None),
];

/// One call that merely REPORTS ON the environment the selector names: the edge of
/// the rule, answered in the lookup wording for the very same selectors.
const REPORTING_CALL: &str = "DescribeEnvironmentHealth";

/// The member `DescribeEnvironmentHealth` requires beside the selector.
const HEALTH_ATTRIBUTE: (&str, &str) = ("AttributeNames.member.1", "Status");

/// The ACCOUNT-scoped template the lifecycle calls answer: the subject leads the
/// sentence because such a request names ONE environment, then the kind of
/// identifier, the value and the account.
fn lifecycle_template(member: &str, value: &str) -> String {
    let kind = member.strip_prefix("Environment").unwrap_or(member);
    format!(
        "Environment not found with {kind}: {value} in account '{}'",
        account()
    )
}

/// The lookup wording a call that reports on an environment answers: the member the
/// caller used and the value it carried.
fn reporting_template(member: &str, value: &str) -> String {
    format!("No Environment found for {member} = '{value}'.")
}

/// Assert one refusal: HTTP 400 `InvalidParameterValue` carrying `expected`.
fn assert_refused(answer: &crate::harness::Answer, case: &str, expected: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} and body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "InvalidParameterValue",
        "case {case:?}: expected InvalidParameterValue, got body {}",
        answer.body
    );
    assert_eq!(
        answer.error_message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.error_message()
    );
}

/// RULE: the lifecycle calls answer the account-scoped template and a reporting
/// call answers the lookup wording, for every selector form alike.
#[tokio::test]
async fn the_template_follows_what_the_call_does_with_the_environment() {
    let emulator = Emulator::new();
    assert_eq!(
        emulator
            .call("CreateApplication", &[("ApplicationName", APPLICATION)])
            .await
            .status,
        200,
        "fixture: expected 200 from CreateApplication"
    );

    let shortest = "g".repeat(ENVIRONMENT_NAME_MIN);
    let longest = "g".repeat(ENVIRONMENT_NAME_MAX);
    // (case, the selector member, the value it carries).
    let selectors: Vec<(String, &str, String)> = vec![
        (
            "a name nothing carries".to_string(),
            "EnvironmentName",
            "ghost-env".to_string(),
        ),
        (
            format!("a name at the modelled minimum of {ENVIRONMENT_NAME_MIN}"),
            "EnvironmentName",
            shortest,
        ),
        (
            format!("a name at the modelled maximum of {ENVIRONMENT_NAME_MAX}"),
            "EnvironmentName",
            longest,
        ),
        (
            "an id of the form the service issues".to_string(),
            "EnvironmentId",
            "e-0123456789abc".to_string(),
        ),
        (
            "a value that is not id-shaped at all".to_string(),
            "EnvironmentId",
            "not-an-id".to_string(),
        ),
    ];

    for (selector_case, member, value) in &selectors {
        for (action, extra) in LIFECYCLE_CALLS {
            let mut params: Vec<(&str, &str)> = vec![(member, value.as_str())];
            if let Some(extra) = extra {
                params.push(extra);
            }
            let answer = emulator.call(action, &params).await;
            assert_refused(
                &answer,
                &format!("{action} with {selector_case}"),
                &lifecycle_template(member, value),
            );
        }

        let answer = emulator
            .call(
                REPORTING_CALL,
                &[(member, value.as_str()), HEALTH_ATTRIBUTE],
            )
            .await;
        assert_refused(
            &answer,
            &format!("{REPORTING_CALL} with {selector_case}"),
            &reporting_template(member, value),
        );
    }
}
