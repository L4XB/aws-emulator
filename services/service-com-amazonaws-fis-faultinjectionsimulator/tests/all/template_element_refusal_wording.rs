// SPDX-License-Identifier: CC0-1.0

//! How an experiment-template write refuses ONE ELEMENT of the template, end to end over
//! HTTP.
//!
//! The rule under test: FIS judges such a write element by element and words each refusal
//! after the ELEMENT it is about — the name a template gives a target or an action, the
//! description of an action, the members of its experiment report configuration, the value a
//! stop condition carries — naming that element and the limit or the form it has to satisfy,
//! in the error CLASS the check belongs to (the 404 of a reference that resolves to nothing,
//! the 400 of a value the service cannot use). A value outside a member's MODELLED constraint
//! earns that same element-scoped sentence rather than a generic constraint report, and a
//! value the model cannot constrain at all is refused rather than stored.
//!
//! The rows span what that rule generalises over:
//!
//! * WHICH element is at fault — a target name, an action name, an action's description, an
//!   action's id, each member of the report configuration, a stop condition's value;
//! * WHICH rule the value breaks — the format of a name, each side of a published length
//!   bound, the expression a member declares, the ARN form a member requires;
//! * WHICH operation carries it: `CreateExperimentTemplate`, which builds the template
//!   outright, and `UpdateExperimentTemplate`, which judges the template its change results
//!   in — the two must not disagree about one element;
//! * and, for every refusal, that NOTHING was written: the create persists no template and
//!   the update leaves the stored one exactly as it was.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::experiment_lifecycle::{
    create_template, emulator, send, token, Answer, FALLBACK_REGION, WAIT_DURATION,
};

/// A well-formed IAM role ARN for every template this suite creates.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/fis-element-refusals";

/// A resource type the published catalog holds, requiring no target parameter of its own.
const RESOURCE_TYPE: &str = "aws:ec2:instance";

/// A CloudWatch dashboard ARN a report configuration can name as a data source.
const DASHBOARD_ARN: &str = "arn:aws:cloudwatch::000000000000:dashboard/fis-element-refusals";

/// A CloudWatch alarm ARN, long enough to be within `StopConditionValue`'s published floor.
const ALARM_ARN: &str = "arn:aws:cloudwatch:us-east-1:000000000000:alarm:fis-element-refusals";

/// `ExperimentTemplateActionDescription`'s published ceiling (`@length(min: 0, max: 512)`),
/// spelled out here rather than imported from the crate so a wrong bound in `src/` fails this
/// suite.
const ACTION_DESCRIPTION_CEILING: usize = 512;

/// `ActionId`'s published ceiling (`@length(min: 0, max: 128)`).
const ACTION_ID_CEILING: usize = 128;

/// `ReportConfigurationCloudWatchDashboardIdentifier`'s published ceiling
/// (`@length(min: 0, max: 512)`).
const DASHBOARD_IDENTIFIER_CEILING: usize = 512;

/// CloudWatch's own bound on a dashboard NAME, which is what such an identifier names — the
/// same 255 characters it holds an alarm's name to.
const DASHBOARD_NAME_CEILING: usize = 255;

/// Everything in front of the NAME in the ARN of a CloudWatch dashboard.
const DASHBOARD_ARN_PREFIX: &str = "arn:aws:cloudwatch::000000000000:dashboard/";

/// A CloudWatch dashboard ARN naming a dashboard whose NAME is `characters` characters long.
fn dashboard_arn(characters: usize) -> String {
    format!("{DASHBOARD_ARN_PREFIX}{}", "d".repeat(characters))
}

/// The published length of the `bucketName` a report configuration's S3 output names
/// (`S3BucketName`, `@length(min: 3, max: 63)`).
const BUCKET_NAME_FLOOR: usize = 3;
/// See [`BUCKET_NAME_FLOOR`].
const BUCKET_NAME_CEILING: usize = 63;

/// CloudWatch's own bound on an alarm NAME (`MAX_ALARM_NAME_LEN` in the store that holds
/// alarms, which states it from `AlarmName`, `@length 1..255`), which is what a stop
/// condition's value names — spelled out here rather than imported so a wrong bound in `src/`
/// fails this suite.
const ALARM_NAME_CEILING: usize = 255;

/// `TargetResourceTypeId`'s published ceiling (`@length(min: 0, max: 128)`).
const RESOURCE_TYPE_CEILING: usize = 128;

/// The sentence FIS refuses a name outside its name format with, for `name`.
fn name_format_refusal(name: &str) -> String {
    format!(
        "The name \"{name}\" is not in valid format, only alphanumeric characters, hyphen, \
         and underscore are allowed, and it must start with a letter."
    )
}

/// The sentence FIS refuses an over-long action description with.
fn action_description_refusal(action_name: &str) -> String {
    format!(
        "Description for action \"{action_name}\" cannot be more than \
         {ACTION_DESCRIPTION_CEILING} characters."
    )
}

/// The sentence FIS refuses an `actionId` the published catalog holds no action for with.
fn action_reference_refusal(action_name: &str) -> String {
    format!("Invalid actionId in action '{action_name}'.")
}

/// The sentence FIS refuses a member of an experiment report configuration with.
fn report_refusal(member: &str, instruction: &str) -> String {
    format!(
        "The {member} parameter value for the experimentReportConfiguration is invalid. \
         {instruction}"
    )
}

/// A one-entry JSON object, built without the `json!` macro so the key can be any string.
fn one_entry(key: &str, value: Value) -> Value {
    let mut map = Map::new();
    map.insert(key.to_string(), value);
    Value::Object(map)
}

/// The `aws:fis:wait` action every template in this suite declares.
fn wait_action() -> Value {
    json!({ "actionId": "aws:fis:wait", "parameters": { "duration": WAIT_DURATION } })
}

/// One target of the published [`RESOURCE_TYPE`], identified by a tag.
fn target() -> Value {
    target_of(RESOURCE_TYPE)
}

/// One target of `resource_type`, identified by a tag.
fn target_of(resource_type: &str) -> Value {
    json!({
        "resourceType": resource_type,
        "selectionMode": "ALL",
        "resourceTags": { "Stage": "test" },
    })
}

/// An admissible create body: every member the operation requires, one wait action and no
/// target, with `label` as the idempotency token.
fn create_body(label: &str) -> Value {
    json!({
        "clientToken": token(label),
        "description": "the element-refusal suite's template",
        "roleArn": ROLE_ARN,
        "stopConditions": [{ "source": "none" }],
        "targets": {},
        "actions": { "wait": wait_action() },
    })
}

/// A `clientToken` (`pattern ^[\S]+$`) derived from a case name.
fn slug(case: &str) -> String {
    case.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The template `id` names, as `GetExperimentTemplate` reports it.
async fn read_template(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let answer = send(
        router,
        "GET",
        &format!("/experimentTemplates/{id}"),
        None,
        FALLBACK_REGION,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from GetExperimentTemplate, got {} with {:?}",
        answer.status, answer.body
    );
    answer.member("experimentTemplate").clone()
}

/// How many templates the store holds.
async fn template_count(router: &MultiServiceRouter, case: &str) -> usize {
    let answer = send(router, "GET", "/experimentTemplates", None, FALLBACK_REGION).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from ListExperimentTemplates, got {} with {:?}",
        answer.status, answer.body
    );
    answer
        .member("experimentTemplates")
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no experimentTemplates list in {:?}", answer.body))
        .len()
}

/// The id of a template created from `body`, which must be admissible.
async fn created_id(router: &MultiServiceRouter, case: &str, body: Value) -> String {
    let answer = create_template(router, body).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from CreateExperimentTemplate, got {} with {:?}",
        answer.status, answer.body
    );
    answer.member("experimentTemplate")["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no experimentTemplate.id in {:?}", answer.body))
        .to_string()
}

/// The answer, status and code a refusal has to carry.
struct Refusal {
    /// The HTTP status: the class the check belongs to.
    status: u16,
    /// The `__type` a client branches on.
    code: &'static str,
    /// The message, verbatim.
    message: String,
}

/// The 400 `ValidationException` carrying `message`.
fn invalid(message: String) -> Refusal {
    Refusal {
        status: 400,
        code: "ValidationException",
        message,
    }
}

/// The 404 `ResourceNotFoundException` carrying `message`.
fn not_found(message: String) -> Refusal {
    Refusal {
        status: 404,
        code: "ResourceNotFoundException",
        message,
    }
}

/// Assert `answer` is exactly `expected`.
fn assert_refused(case: &str, operation: &str, answer: &Answer, expected: &Refusal) {
    assert_eq!(
        answer.status, expected.status,
        "case {case:?}: expected HTTP {} from {operation}, got {} with {:?}",
        expected.status, answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        expected.code,
        "case {case:?}: expected {} from {operation}, got {:?}",
        expected.code,
        answer.body
    );
    assert_eq!(
        answer.body["message"].as_str().unwrap_or_default(),
        expected.message,
        "case {case:?}: expected the sentence FIS words that element with from {operation}, \
         got {:?}",
        answer.body["message"]
    );
}

/// Drive one row through BOTH writes: the create carrying `members` is refused with
/// `expected` and persists no template, and the update carrying the same members on an
/// admissible template is refused alike and changes nothing.
///
/// `members` are the members of the create body the row replaces, which are also the members
/// the update carries — the two operations judge one and the same element.
async fn both_writes_refuse(case: &str, members: &Value, expected: &Refusal) {
    let label = slug(case);

    // The create, on a store that holds nothing.
    let router = emulator();
    let mut body = create_body(&label);
    for (member, value) in members.as_object().expect("the row's members are an object") {
        body[member] = value.clone();
    }
    let created = create_template(&router, body).await;
    assert_refused(case, "CreateExperimentTemplate", &created, expected);
    assert_eq!(
        template_count(&router, case).await,
        0,
        "case {case:?}: a refused create must persist no template"
    );

    // The update, over a template the same rules admitted.
    let id = created_id(&router, case, create_body(&format!("{label}-baseline"))).await;
    let before = read_template(&router, case, &id).await;
    let updated = send(
        &router,
        "PATCH",
        &format!("/experimentTemplates/{id}"),
        Some(members.clone()),
        FALLBACK_REGION,
    )
    .await;
    assert_refused(case, "UpdateExperimentTemplate", &updated, expected);
    let after = read_template(&router, case, &id).await;
    assert_eq!(
        after, before,
        "case {case:?}: a refused update must change nothing, got {after:?}"
    );
}

/// Whether `actual` carries everything `expected` names: every member of an object, every
/// element of a list in order, and the same scalar.
///
/// The read-back assertion is stated this way rather than as equality because a stored record
/// reports members the request left unset (a default the create fills in), which says nothing
/// about the element under test.
fn carries(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Object(actual), Value::Object(expected)) => expected
            .iter()
            .all(|(member, value)| carries(actual.get(member).unwrap_or(&Value::Null), value)),
        (Value::Array(actual), Value::Array(expected)) => {
            actual.len() == expected.len()
                && actual
                    .iter()
                    .zip(expected.iter())
                    .all(|(actual, expected)| carries(actual, expected))
        }
        _ => actual == expected,
    }
}

/// Drive one row that both writes ADMIT: the create stores the template and a read reports
/// the element back, and the update of an admissible template is accepted too.
async fn both_writes_admit(case: &str, members: &Value) {
    let label = slug(case);
    let router = emulator();
    let mut body = create_body(&label);
    for (member, value) in members.as_object().expect("the row's members are an object") {
        body[member] = value.clone();
    }
    let id = created_id(&router, case, body).await;
    let stored = read_template(&router, case, &id).await;
    for (member, value) in members.as_object().expect("the row's members are an object") {
        assert!(
            carries(&stored[member], value),
            "case {case:?}: expected the stored {member} to carry what the request named \
             ({value:?}), got {:?}",
            stored[member]
        );
    }

    let other = created_id(&router, case, create_body(&format!("{label}-baseline"))).await;
    let updated = send(
        &router,
        "PATCH",
        &format!("/experimentTemplates/{other}"),
        Some(members.clone()),
        FALLBACK_REGION,
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "case {case:?}: expected HTTP 200 from UpdateExperimentTemplate, got {} with {:?}",
        updated.status, updated.body
    );
}

/// RULE: the NAME a template gives one of its own elements carries only alphanumeric
/// characters, hyphens and underscores and begins with a letter; a name outside that format
/// is refused 400 `ValidationException` with FIS's name-format sentence, naming the rejected
/// name, and nothing is stored.
///
/// The rows span both elements a template names — a target and an action — and differ along
/// WHICH part of the format the name breaks: a separator the format does not admit
/// (whitespace, a dot, a colon), and a first character that is no letter.
#[tokio::test]
async fn a_name_outside_the_name_format_is_refused_with_that_rule() {
    // (case, the rejected name)
    let names: [(&str, &str); 6] = [
        ("whitespace inside", "stop step"),
        ("a dot inside", "pause.step"),
        ("a colon inside", "pause:step"),
        ("a leading digit", "1pause"),
        ("a leading hyphen", "-pause"),
        ("a leading underscore", "_pause"),
    ];
    for (shape, name) in names {
        for element in ["actions", "targets"] {
            let case = format!("{element} / {shape}");
            let members = match element {
                "actions" => json!({ "actions": one_entry(name, wait_action()) }),
                _ => json!({ "targets": one_entry(name, target()) }),
            };
            both_writes_refuse(&case, &members, &invalid(name_format_refusal(name))).await;
        }
    }
}

/// RULE, the other side of it: a name the format admits is stored and read back, whichever
/// admitted character class it is written in.
#[tokio::test]
async fn a_name_inside_the_name_format_is_stored() {
    for name in ["hold", "Hold", "hold2", "hold-the-host", "hold_the_host", "a-b_c1"] {
        let case = format!("an admitted name {name:?}");
        let members = json!({ "actions": one_entry(name, wait_action()) });
        both_writes_admit(&case, &members).await;
    }
}

/// RULE: an action's description is bounded by the maximum its member declares, and a longer
/// one is refused 400 `ValidationException` with FIS's sentence for that element — naming the
/// ACTION the description belongs to and the maximum — with nothing stored.
///
/// The rows differ along the action's name (so the sentence is built from the request and not
/// from one recorded value) and along how far past the maximum the description runs; the
/// complement is a description AT the maximum, which is stored.
#[tokio::test]
async fn an_over_long_action_description_names_its_action_and_the_maximum() {
    // (case, the action's name, how many characters past the maximum)
    let rows: [(&str, &str, usize); 4] = [
        ("one character past", "hold", 1),
        ("far past", "hold", 40),
        ("another action name", "stop-the-host", 1),
        ("a name carrying an underscore", "hold_it", 7),
    ];
    for (shape, name, overshoot) in rows {
        let case = format!("{name} / {shape}");
        let mut action = wait_action();
        action["description"] = json!("d".repeat(ACTION_DESCRIPTION_CEILING + overshoot));
        let members = json!({ "actions": one_entry(name, action) });
        both_writes_refuse(&case, &members, &invalid(action_description_refusal(name))).await;
    }

    let mut action = wait_action();
    action["description"] = json!("d".repeat(ACTION_DESCRIPTION_CEILING));
    both_writes_admit(
        "a description at the published maximum",
        &json!({ "actions": one_entry("hold", action) }),
    )
    .await;
}

/// RULE: an `actionId` is RESOLVED against the published action catalog, so one the catalog
/// holds no action for is refused 404 `ResourceNotFoundException` naming the entry of the
/// request's `actions` map it was carried in — and that resolution comes first, so a value
/// the member's own modelled expression or length rejects earns the same not-found verdict
/// rather than a constraint report.
///
/// The rows differ along WHY the id resolves to nothing: a well-formed id the catalog does
/// not hold, whitespace inside and at either end (outside the member's expression), and a
/// value past the member's length ceiling — and along the action's name, which is the one
/// variable part of the sentence.
#[tokio::test]
async fn an_unresolvable_action_id_is_a_missing_resource() {
    // (case, the action's name, the id it names)
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "an id the catalog does not hold",
            "pause",
            "aws:fis:nap".to_string(),
        ),
        (
            "whitespace inside, which the member's expression rejects",
            "pause",
            "aws:fis: wait".to_string(),
        ),
        ("a leading space", "pause", " aws:fis:wait".to_string()),
        ("a trailing space", "hold-it", "aws:fis:wait ".to_string()),
        (
            "past the member's length ceiling",
            "pause",
            format!("aws:fis:{}", "w".repeat(ACTION_ID_CEILING)),
        ),
    ];
    for (shape, name, action_id) in rows {
        let case = format!("{name} / {shape}");
        let action = json!({
            "actionId": action_id,
            "parameters": { "duration": WAIT_DURATION },
        });
        let members = json!({ "actions": one_entry(name, action) });
        both_writes_refuse(&case, &members, &not_found(action_reference_refusal(name))).await;
    }
}

/// RULE: a `resourceType` is RESOLVED against the published target-resource-type catalog, so
/// one the catalog holds no entry for is refused 400 `ValidationException` with the sentence
/// that lookup's own reader answers a miss with, naming the id — and that resolution comes
/// first, so a value the member's modelled length or expression rejects earns the same miss
/// rather than a constraint report.
///
/// The rows differ along WHY the id resolves to nothing: a well-formed id no published entry
/// names, one past the member's length ceiling, and one carrying whitespace.
#[tokio::test]
async fn an_unresolvable_resource_type_is_the_catalog_miss() {
    // (case, the id the target names)
    let rows: Vec<(&str, String)> = vec![
        (
            "an id no published entry names",
            "aws:bogus:nonsense".to_string(),
        ),
        (
            "an id past the member's length ceiling",
            format!("aws:ec2:{}", "x".repeat(RESOURCE_TYPE_CEILING)),
        ),
        (
            "an id carrying whitespace, which the member's expression rejects",
            "aws:ec2: instance".to_string(),
        ),
    ];
    for (case, resource_type) in rows {
        let members = json!({ "targets": one_entry("hosts", target_of(&resource_type)) });
        let expected = invalid(format!(
            "TargetResourceType with ID {resource_type} not found."
        ));
        both_writes_refuse(case, &members, &expected).await;
    }
}

/// The report configuration carrying `members` beside an output and a data source a usable
/// one names.
fn report_configuration(overrides: Value) -> Value {
    let mut configuration = json!({
        "outputs": { "s3Configuration": { "bucketName": "fis-element-refusals" } },
        "dataSources": { "cloudWatchDashboards": [{ "dashboardIdentifier": DASHBOARD_ARN }] },
    });
    for (member, value) in overrides.as_object().expect("the overrides are an object") {
        configuration[member] = value.clone();
    }
    json!({ "experimentReportConfiguration": configuration })
}

/// RULE: every member of an experiment report configuration has to carry a value the report
/// can be produced from, and one that cannot is refused 400 `ValidationException` with the
/// sentence FIS words THAT member with — the member, the configuration it belongs to, and
/// what to send instead — with nothing stored.
///
/// The rows span each member the configuration carries and differ along WHICH rule the value
/// breaks: each side of the bucket name's published length, the dashboard identifier's ARN
/// form and its published ceiling, and a window that is no duration because of its
/// expression or because the service cannot read it as a span.
#[tokio::test]
async fn an_unusable_report_configuration_member_is_refused_with_its_own_sentence() {
    let bucket_instruction = format!(
        "Specify an Amazon S3 bucket name with a length between {BUCKET_NAME_FLOOR} and \
         {BUCKET_NAME_CEILING} characters and try again."
    );
    let dashboard_instruction = "Specify a valid Amazon CloudWatch dashboard ARN and try again.";
    let duration_instruction = "Specify a valid duration value and try again.";

    // (case, the members replaced in the report configuration, the member refused, the
    //  instruction its sentence carries)
    let rows: Vec<(String, Value, &str, String)> = vec![
        (
            "a bucket name one character below the published floor".to_string(),
            json!({ "outputs": { "s3Configuration": { "bucketName": "b".repeat(BUCKET_NAME_FLOOR - 1) } } }),
            "bucketName",
            bucket_instruction.clone(),
        ),
        (
            "a bucket name one character past the published ceiling".to_string(),
            json!({ "outputs": { "s3Configuration": { "bucketName": "b".repeat(BUCKET_NAME_CEILING + 1) } } }),
            "bucketName",
            bucket_instruction.clone(),
        ),
        (
            "a dashboard identifier that is no ARN".to_string(),
            json!({ "dataSources": { "cloudWatchDashboards": [{ "dashboardIdentifier": "fis-dashboard" }] } }),
            "dashboardIdentifier",
            dashboard_instruction.to_string(),
        ),
        (
            "a dashboard identifier naming another kind of resource".to_string(),
            json!({
                "dataSources": {
                    "cloudWatchDashboards": [
                        { "dashboardIdentifier": "arn:aws:cloudwatch::000000000000:alarm/fis" }
                    ]
                }
            }),
            "dashboardIdentifier",
            dashboard_instruction.to_string(),
        ),
        (
            "a dashboard ARN one character past the published ceiling".to_string(),
            json!({
                "dataSources": {
                    "cloudWatchDashboards": [{
                        "dashboardIdentifier": dashboard_arn(
                            DASHBOARD_IDENTIFIER_CEILING + 1 - DASHBOARD_ARN_PREFIX.len()
                        )
                    }]
                }
            }),
            "dashboardIdentifier",
            dashboard_instruction.to_string(),
        ),
        (
            "a dashboard whose name is one character past CloudWatch's own bound".to_string(),
            json!({
                "dataSources": {
                    "cloudWatchDashboards": [{
                        "dashboardIdentifier": dashboard_arn(DASHBOARD_NAME_CEILING + 1)
                    }]
                }
            }),
            "dashboardIdentifier",
            dashboard_instruction.to_string(),
        ),
        (
            "a pre-experiment window carrying whitespace, which its expression rejects"
                .to_string(),
            json!({ "preExperimentDuration": "PT 20M" }),
            "preExperimentDuration",
            duration_instruction.to_string(),
        ),
        (
            "a post-experiment window that is no duration at all".to_string(),
            json!({ "postExperimentDuration": "20minutes" }),
            "postExperimentDuration",
            duration_instruction.to_string(),
        ),
    ];
    for (case, overrides, member, instruction) in rows {
        let members = report_configuration(overrides);
        let expected = invalid(report_refusal(member, &instruction));
        both_writes_refuse(&case, &members, &expected).await;
    }
}

/// RULE: a report window the request NAMES keeps the value it named, at either member, through
/// the create and a later read — and a window the request names none for is reported as none:
/// this service fills no value in for a member the caller left out.
///
/// The rows differ along which windows the request names: neither, one, and both. Each is read
/// back through `GetExperimentTemplate`, so what is asserted is the stored record.
#[tokio::test]
async fn a_report_window_is_the_one_the_request_named() {
    // (case, the windows the request names, the windows the template carries)
    let rows: Vec<(&str, Value, Option<&str>, Option<&str>)> = vec![
        ("neither window", json!({}), None, None),
        (
            "the pre-experiment window only",
            json!({ "preExperimentDuration": "PT5M" }),
            Some("PT5M"),
            None,
        ),
        (
            "the post-experiment window only",
            json!({ "postExperimentDuration": "PT5M" }),
            None,
            Some("PT5M"),
        ),
        (
            "both windows",
            json!({ "preExperimentDuration": "PT5M", "postExperimentDuration": "PT30M" }),
            Some("PT5M"),
            Some("PT30M"),
        ),
    ];
    for (case, overrides, pre, post) in rows {
        let router = emulator();
        let mut body = create_body(&slug(case));
        let members = report_configuration(overrides);
        body["experimentReportConfiguration"] = members["experimentReportConfiguration"].clone();
        let created = create_template(&router, body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateExperimentTemplate, got {} with {:?}",
            created.status, created.body
        );
        let id = created.member("experimentTemplate")["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no experimentTemplate.id in {:?}", created.body))
            .to_string();
        let stored = read_template(&router, case, &id).await;
        for (answer, source) in [
            (created.member("experimentTemplate"), "the create"),
            (&stored, "the read"),
        ] {
            let configuration = &answer["experimentReportConfiguration"];
            assert_eq!(
                configuration["preExperimentDuration"].as_str(),
                pre,
                "case {case:?}: expected {source} to report the pre-experiment window {pre:?}, \
                 got {configuration:?}"
            );
            assert_eq!(
                configuration["postExperimentDuration"].as_str(),
                post,
                "case {case:?}: expected {source} to report the post-experiment window \
                 {post:?}, got {configuration:?}"
            );
        }
    }
}

/// RULE, the other side of it: a report configuration every member of which is usable is
/// stored and read back — including a bucket name and a dashboard ARN at the published
/// bounds.
#[tokio::test]
async fn a_usable_report_configuration_is_stored() {
    let rows: Vec<(&str, Value)> = vec![
        ("the baseline configuration", json!({})),
        (
            "a bucket name at the published floor",
            json!({ "outputs": { "s3Configuration": { "bucketName": "b".repeat(BUCKET_NAME_FLOOR) } } }),
        ),
        (
            "a bucket name at the published ceiling",
            json!({ "outputs": { "s3Configuration": { "bucketName": "b".repeat(BUCKET_NAME_CEILING) } } }),
        ),
        (
            "a dashboard whose name sits at CloudWatch's own bound",
            json!({
                "dataSources": {
                    "cloudWatchDashboards": [{
                        "dashboardIdentifier": dashboard_arn(DASHBOARD_NAME_CEILING)
                    }]
                }
            }),
        ),
        (
            "both windows",
            json!({ "preExperimentDuration": "PT20M", "postExperimentDuration": "PT20M" }),
        ),
    ];
    for (case, overrides) in rows {
        both_writes_admit(case, &report_configuration(overrides)).await;
    }
}

/// RULE: the `value` of an alarm-sourced stop condition IS the CloudWatch alarm's ARN, and the
/// alarm it names is one CloudWatch can hold — a position the framework's boundary validator
/// does not reach, because a stop condition is an element of a list — so a value that is no
/// alarm ARN, and one naming an alarm past CloudWatch's own bound on a name, are each refused
/// 400 `ValidationException` with FIS's sentence for that rule, with nothing stored.
///
/// The rows differ along WHICH rule the value breaks and, for the bound, by how far; the
/// complement is an alarm ARN whose name sits exactly at the bound, which is stored and read
/// back.
#[tokio::test]
async fn a_stop_condition_naming_no_alarm_cloudwatch_can_hold_is_refused() {
    let not_an_arn = invalid("Value for CloudWatch alarm StopCondition is not a valid ARN.".to_string());
    let too_long = invalid(format!(
        "StopCondition value length can't be greater than {ALARM_NAME_CEILING}."
    ));
    // (case, the value, the refusal it earns)
    let rows: Vec<(&str, String, &Refusal)> = vec![
        (
            "an alarm name one character past the bound",
            alarm_arn(ALARM_NAME_CEILING + 1),
            &too_long,
        ),
        (
            "an alarm name far past it",
            alarm_arn(ALARM_NAME_CEILING * 4),
            &too_long,
        ),
        ("a bare alarm name", "cpu-high-alarm-for-the-run".to_string(), &not_an_arn),
        (
            "an ARN of another service",
            "arn:aws:sns:us-east-1:000000000000:alarm:cpu-high".to_string(),
            &not_an_arn,
        ),
        (
            "a value that is no ARN at all, past the bound",
            "v".repeat(ALARM_NAME_CEILING + 1),
            &not_an_arn,
        ),
    ];
    for (case, value, expected) in rows {
        let members = json!({
            "stopConditions": [{ "source": "aws:cloudwatch:alarm", "value": value }]
        });
        both_writes_refuse(case, &members, expected).await;
    }

    // The complement: a value naming an alarm CloudWatch can hold is stored, including one
    // whose name sits exactly at the bound.
    for (case, value) in [
        ("an alarm ARN", ALARM_ARN.to_string()),
        ("an alarm name at the bound", alarm_arn(ALARM_NAME_CEILING)),
    ] {
        let router = emulator();
        let mut body = create_body(&slug(case));
        body["stopConditions"] = json!([{ "source": "aws:cloudwatch:alarm", "value": value }]);
        let id = created_id(&router, case, body).await;
        let stored = read_template(&router, case, &id).await;
        assert_eq!(
            stored["stopConditions"][0]["value"].as_str().unwrap_or_default(),
            value,
            "case {case:?}: expected the stored stop condition to carry the value the request \
             named, got {:?}",
            stored["stopConditions"]
        );
    }
}

/// A CloudWatch alarm ARN naming an alarm whose NAME is `characters` characters long.
fn alarm_arn(characters: usize) -> String {
    format!(
        "arn:aws:cloudwatch:us-east-1:000000000000:alarm:{}",
        "a".repeat(characters)
    )
}
