// SPDX-License-Identifier: CC0-1.0

//! Moving a custom framework along its release lifecycle and rewording it, end to end over
//! this service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this
//! service mounted on one shared engine, through the harness this crate's suites share —
//! and every assertion is about what the service PERSISTED: a framework is read back
//! through `GetFramework` rather than from what the mutating call returned.
//!
//! The rules these cases pin:
//!
//! * a call that moves a resource to the next status of its lifecycle writes that status
//!   into the record every later read reports, so a read after the move reports the moved
//!   status — for a framework, a publish advances it from `PENDING` to `ACTIVE`;
//! * the move is made only for the resource the request names, and a call that repeats a
//!   move the resource has already made reports the record as it stands rather than moving
//!   it again;
//! * an update writes the members the request carries into that same record and leaves every
//!   member it omits — the identity it selects the record by, and the lifecycle status —
//!   exactly as they were;
//! * a framework version holding no controls has nothing to publish, so the publish is refused
//!   and the version stays in the status the create minted it in;
//! * a refusal from a call that addresses a framework version to change the framework record —
//!   the publish and the update — names the whole identity the request addressed, its name
//!   together with its version.

use service_com_amazonaws_assurance_assurance::ops::types::{
    CreateControlGroupInput, CreateFrameworkInput, Framework, PublishFrameworkInput,
    PublishFrameworkOutput, UpdateFrameworkInput, UpdateFrameworkOutput,
    CREATE_CONTROL_GROUP_INPUT_SCHEMA, PUBLISH_FRAMEWORK_INPUT_SCHEMA,
    UPDATE_FRAMEWORK_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};
use crate::framework_lifecycle::{
    assert_same_framework, create_ok, framework_cases, get_framework, get_ok, FrameworkCase,
};

/// Put one control in a framework version, which is what a publish requires the version to
/// hold. A control group is a node of the version's control tree, so a version holding one
/// holds a control.
async fn add_control(
    emulator: &Assurance,
    environment: &str,
    framework: (&str, &str),
    control_id: &str,
) {
    let (name, version) = framework;
    let created = emulator
        .call(
            "CreateControlGroup",
            CREATE_CONTROL_GROUP_INPUT_SCHEMA,
            &CreateControlGroupInput {
                environment_arn: environment.to_string(),
                framework: name.to_string(),
                framework_version: version.to_string(),
                control_id: control_id.to_string(),
                title: format!("The control {control_id}"),
                description: None,
                display_order: None,
            },
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "putting the control {control_id:?} in {name:?} version {version:?} expected 200, got {} \
         with body {}",
        created.status,
        created.render()
    );
}

/// Ask this service to publish one framework.
async fn publish_framework(
    emulator: &Assurance,
    environment: &str,
    framework: &str,
    framework_version: &str,
) -> Answer {
    emulator
        .call(
            "PublishFramework",
            PUBLISH_FRAMEWORK_INPUT_SCHEMA,
            &PublishFrameworkInput {
                environment_arn: environment.to_string(),
                framework: framework.to_string(),
                framework_version: framework_version.to_string(),
            },
        )
        .await
}

/// A publish that was served, with the framework it reports.
async fn publish_ok(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    framework: &str,
    framework_version: &str,
) -> Framework {
    let published = publish_framework(emulator, environment, framework, framework_version).await;
    assert_eq!(
        published.status,
        200,
        "case {case:?}: expected HTTP 200 from the publish, got {} with body {}",
        published.status,
        published.render()
    );
    assert_envelope(case, &published);
    published.decode::<PublishFrameworkOutput>(case).framework
}

/// Ask this service to reword one framework.
async fn update_framework(
    emulator: &Assurance,
    environment: &str,
    framework: &str,
    framework_version: &str,
    title: Option<String>,
    description: Option<String>,
) -> Answer {
    emulator
        .call(
            "UpdateFramework",
            UPDATE_FRAMEWORK_INPUT_SCHEMA,
            &UpdateFrameworkInput {
                environment_arn: environment.to_string(),
                framework: framework.to_string(),
                framework_version: framework_version.to_string(),
                title,
                description,
            },
        )
        .await
}

/// An update that was served, with the framework it reports.
async fn update_ok(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    framework: (&str, &str),
    title: Option<String>,
    description: Option<String>,
) -> Framework {
    let (name, version) = framework;
    let updated = update_framework(emulator, environment, name, version, title, description).await;
    assert_eq!(
        updated.status,
        200,
        "case {case:?}: expected HTTP 200 from the update, got {} with body {}",
        updated.status,
        updated.render()
    );
    assert_envelope(case, &updated);
    updated.decode::<UpdateFrameworkOutput>(case).framework
}

/// Assert `moved` is `before` with nothing but its status and its update timestamp changed:
/// the identity, the wording and the creation instant of one framework survive a move along
/// its lifecycle.
fn assert_only_the_status_moved(case: &str, moved: &Framework, before: &Framework) {
    let identity = |framework: &Framework| {
        (
            framework.r#type.clone(),
            framework.framework_name.clone(),
            framework.environment.clone(),
            framework.framework_version.clone(),
            framework.title.clone(),
            framework.description.clone(),
            framework.created_at,
        )
    };
    assert_eq!(
        identity(moved),
        identity(before),
        "case {case:?}: expected the publish to change nothing but the status, got {moved:?} \
         where the record was {before:?}"
    );
    assert_eq!(
        moved.status.as_deref(),
        Some(state::STATUS_ACTIVE),
        "case {case:?}: expected the published status {:?}, got {:?}",
        state::STATUS_ACTIVE,
        moved.status
    );
    assert_not_before(case, moved.updated_at, before.created_at);
}

/// Assert `later` is no earlier than `earlier`, which is the invariant every record's update
/// timestamp holds against its creation instant.
fn assert_not_before(
    case: &str,
    later: Option<::aws_smithy_types::DateTime>,
    earlier: Option<::aws_smithy_types::DateTime>,
) {
    let (later, earlier) = (
        later.expect("the record carries an update timestamp"),
        earlier.expect("the record carries a creation timestamp"),
    );
    assert!(
        later.as_secs_f64() >= earlier.as_secs_f64(),
        "case {case:?}: expected the update timestamp to be no earlier than the creation \
         instant {}, got {}",
        earlier.as_secs_f64(),
        later.as_secs_f64()
    );
}

/// A publish advances the stored framework from the status a create mints it in to the one a
/// published framework settles in, for every form of name, version and optional member the
/// model admits — and a later read reports that moved record.
#[tokio::test]
async fn publishing_a_framework_advances_its_stored_status_to_active() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-publish").await;

    for FrameworkCase { case, input } in framework_cases(&environment_arn) {
        let created = create_ok(&emulator, case, &input).await;
        assert_eq!(
            created.status.as_deref(),
            Some(state::STATUS_PENDING),
            "case {case:?}: a framework is created {:?}, got {:?}",
            state::STATUS_PENDING,
            created.status
        );

        // A publish requires the version to hold at least one control, so each case's version
        // is given one before it is published.
        add_control(
            &emulator,
            &environment_arn,
            (&input.framework, &input.framework_version),
            "A.1",
        )
        .await;

        let published = publish_ok(
            &emulator,
            case,
            &environment_arn,
            &input.framework,
            &input.framework_version,
        )
        .await;
        assert_only_the_status_moved(case, &published, &created);

        // The read reports the very record the publish wrote, so a client gating on the
        // published status sees it.
        let read = get_ok(
            &emulator,
            case,
            &environment_arn,
            &input.framework,
            &input.framework_version,
        )
        .await;
        assert_same_framework(case, &read, &published);
    }
}

/// A framework is named by its name together with its version, so a publish moves that one
/// record and leaves every other version of the name, and every other name, where it was.
#[tokio::test]
async fn a_publish_moves_only_the_name_and_version_pair_it_names() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-publish-one-pair").await;
    let held = [
        ("soc2", "2023.1"),
        ("soc2", "2024.1"),
        ("soc2", "draft-3"),
        ("iso.27001", "2024.1"),
    ];

    for (framework, version) in held {
        create_ok(
            &emulator,
            "the frameworks a publish chooses between",
            &CreateFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: framework.to_string(),
                framework_version: version.to_string(),
                title: Some(format!("{framework} {version}")),
                description: None,
            },
        )
        .await;
        // Every version a publish could name holds a control, so which one the publish moves
        // is decided by the request alone.
        add_control(&emulator, &environment_arn, (framework, version), "A.1").await;
    }

    let published = ("soc2", "2024.1");
    publish_ok(
        &emulator,
        "the one version the publish names",
        &environment_arn,
        published.0,
        published.1,
    )
    .await;

    for (framework, version) in held {
        let case = format!("{framework} version {version} after the publish");
        let read = get_ok(&emulator, &case, &environment_arn, framework, version).await;
        let expected = if (framework, version) == published {
            state::STATUS_ACTIVE
        } else {
            state::STATUS_PENDING
        };
        assert_eq!(
            read.status.as_deref(),
            Some(expected),
            "case {case:?}: expected the status {expected:?}, got {:?}",
            read.status
        );
    }
}

/// A publish states that the framework is released, so publishing one that already is
/// reports the record exactly as the call that published it left it — timestamp included —
/// rather than moving it again.
#[tokio::test]
async fn publishing_a_framework_that_is_already_published_reports_the_same_record() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-republish").await;
    let case = "a framework an earlier call already published";
    let input = CreateFrameworkInput {
        environment_arn: environment_arn.clone(),
        framework: "nist.800-53".to_string(),
        framework_version: "5".to_string(),
        title: Some("NIST 800-53 revision 5".to_string()),
        description: Some("The controls the platform team is audited against.".to_string()),
    };

    create_ok(&emulator, case, &input).await;
    add_control(
        &emulator,
        &environment_arn,
        (&input.framework, &input.framework_version),
        "A.1",
    )
    .await;
    let published = publish_ok(
        &emulator,
        case,
        &environment_arn,
        &input.framework,
        &input.framework_version,
    )
    .await;

    let again = publish_ok(
        &emulator,
        case,
        &environment_arn,
        &input.framework,
        &input.framework_version,
    )
    .await;
    assert_same_framework(case, &again, &published);

    // And the store still holds that one record, so neither publish wrote a second one.
    let read = get_ok(
        &emulator,
        case,
        &environment_arn,
        &input.framework,
        &input.framework_version,
    )
    .await;
    assert_same_framework(case, &read, &published);
}

/// One update to drive against a framework created with both a title and a description.
struct UpdateCase {
    case: &'static str,
    title: Option<String>,
    description: Option<String>,
    expected_title: Option<String>,
    expected_description: Option<String>,
}

/// The title and the description a framework is created with, which every row of the update
/// table starts from.
const ORIGINAL_TITLE: &str = "The original title";
const ORIGINAL_DESCRIPTION: &str = "The original description";

/// The updates the table spans, differing along WHICH of the two rewordable members the
/// request carries and along the length of the value it carries.
///
/// The lengths are the ones the members' modelled constraints admit
/// (`smithy_query(query="operation",operation="UpdateFramework")`: `FrameworkTitle` length
/// `..256` and `FrameworkDescription` length `..1024`), including a row at each published
/// maximum and a row at the empty string both of them also admit.
fn update_cases() -> Vec<UpdateCase> {
    let original_title = || Some(ORIGINAL_TITLE.to_string());
    let original_description = || Some(ORIGINAL_DESCRIPTION.to_string());
    vec![
        UpdateCase {
            case: "the title alone",
            title: Some("The reworded title".to_string()),
            description: None,
            expected_title: Some("The reworded title".to_string()),
            expected_description: original_description(),
        },
        UpdateCase {
            case: "the description alone",
            title: None,
            description: Some("The reworded description".to_string()),
            expected_title: original_title(),
            expected_description: Some("The reworded description".to_string()),
        },
        UpdateCase {
            case: "the title and the description together",
            title: Some("Both: the title".to_string()),
            description: Some("Both: the description".to_string()),
            expected_title: Some("Both: the title".to_string()),
            expected_description: Some("Both: the description".to_string()),
        },
        UpdateCase {
            case: "neither member",
            title: None,
            description: None,
            expected_title: original_title(),
            expected_description: original_description(),
        },
        UpdateCase {
            case: "a title at its published maximum length",
            title: Some("t".repeat(256)),
            description: None,
            expected_title: Some("t".repeat(256)),
            expected_description: original_description(),
        },
        UpdateCase {
            case: "a description at its published maximum length",
            title: None,
            description: Some("d".repeat(1024)),
            expected_title: original_title(),
            expected_description: Some("d".repeat(1024)),
        },
        UpdateCase {
            case: "an empty title, which the member's length also admits",
            title: Some(String::new()),
            description: None,
            expected_title: Some(String::new()),
            expected_description: original_description(),
        },
    ]
}

/// An update writes the members it carries into the stored record, leaves every member it
/// omits as it was, and changes neither the identity the record is named by nor its release
/// status.
#[tokio::test]
async fn an_update_rewords_only_the_members_the_request_carries() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-update").await;

    for (index, expectation) in update_cases().into_iter().enumerate() {
        let UpdateCase {
            case,
            title,
            description,
            expected_title,
            expected_description,
        } = expectation;
        // One framework per row, so each row's expectation is about its own record.
        let input = CreateFrameworkInput {
            environment_arn: environment_arn.clone(),
            framework: format!("reworded-{index}"),
            framework_version: "1".to_string(),
            title: Some(ORIGINAL_TITLE.to_string()),
            description: Some(ORIGINAL_DESCRIPTION.to_string()),
        };
        let created = create_ok(&emulator, case, &input).await;

        let updated = update_ok(
            &emulator,
            case,
            &environment_arn,
            (&input.framework, &input.framework_version),
            title,
            description,
        )
        .await;
        assert_eq!(
            (updated.title.clone(), updated.description.clone()),
            (expected_title, expected_description),
            "case {case:?}: expected the reworded members, got the title {:?} and the \
             description {:?}",
            updated.title,
            updated.description
        );
        // The identity the update selected the record by, and its lifecycle status, are not
        // what an update writes.
        assert_eq!(
            (
                updated.r#type.clone(),
                updated.framework_name.clone(),
                updated.framework_version.clone(),
                updated.environment.clone(),
                updated.status.clone(),
                updated.created_at,
            ),
            (
                created.r#type.clone(),
                created.framework_name.clone(),
                created.framework_version.clone(),
                created.environment.clone(),
                created.status.clone(),
                created.created_at,
            ),
            "case {case:?}: expected the update to leave the identity and the status of \
             {created:?} alone, got {updated:?}"
        );
        assert_not_before(case, updated.updated_at, created.created_at);

        // The read reports the very record the update wrote.
        let read = get_ok(
            &emulator,
            case,
            &environment_arn,
            &input.framework,
            &input.framework_version,
        )
        .await;
        assert_same_framework(case, &read, &updated);
    }
}

/// Rewording a framework does not move it back along its lifecycle: an update after a publish
/// reports the published status together with the new wording, in either order of the two
/// calls.
#[tokio::test]
async fn an_update_leaves_the_published_status_where_the_publish_put_it() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-update-after-publish").await;

    for (case, publish_first) in [
        ("the update follows the publish", true),
        ("the publish follows the update", false),
    ] {
        let input = CreateFrameworkInput {
            environment_arn: environment_arn.clone(),
            framework: format!("ordered-{}", u8::from(publish_first)),
            framework_version: "1".to_string(),
            title: Some(ORIGINAL_TITLE.to_string()),
            description: None,
        };
        create_ok(&emulator, case, &input).await;
        add_control(
            &emulator,
            &environment_arn,
            (&input.framework, &input.framework_version),
            "A.1",
        )
        .await;
        let reworded = format!("{ORIGINAL_TITLE} v1");

        if publish_first {
            publish_ok(
                &emulator,
                case,
                &environment_arn,
                &input.framework,
                &input.framework_version,
            )
            .await;
        }
        update_ok(
            &emulator,
            case,
            &environment_arn,
            (&input.framework, &input.framework_version),
            Some(reworded.clone()),
            None,
        )
        .await;
        if !publish_first {
            publish_ok(
                &emulator,
                case,
                &environment_arn,
                &input.framework,
                &input.framework_version,
            )
            .await;
        }

        let read = get_ok(
            &emulator,
            case,
            &environment_arn,
            &input.framework,
            &input.framework_version,
        )
        .await;
        assert_eq!(
            (read.status.as_deref(), read.title.as_deref()),
            (Some(state::STATUS_ACTIVE), Some(reworded.as_str())),
            "case {case:?}: expected the published status together with the reworded title, \
             got the status {:?} and the title {:?}",
            read.status,
            read.title
        );
    }
}

/// Both mutating framework operations resolve the resource they are to change before they
/// change anything: an environment no create minted, a name nobody created and a version of a
/// held name nobody created are each reported as not found, and the framework the environment
/// does hold is left as it was.
#[tokio::test]
async fn a_framework_neither_call_can_resolve_is_reported_as_not_found() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-mutation-lookups").await;
    // A reference `EnvironmentArn` admits that no create ever minted.
    let unknown_environment = "a9999999-0000-4000-8000-999999999999";
    let held = CreateFrameworkInput {
        environment_arn: environment_arn.clone(),
        framework: "payments-controls".to_string(),
        framework_version: "1".to_string(),
        title: Some(ORIGINAL_TITLE.to_string()),
        description: None,
    };
    let created = create_ok(&emulator, "the framework the environment holds", &held).await;

    for (case, environment, framework, version, message) in [
        (
            "an environment no create minted",
            unknown_environment,
            held.framework.as_str(),
            "1",
            state::environment_not_found_message(unknown_environment),
        ),
        (
            "a framework name nobody created",
            environment_arn.as_str(),
            "iso.27001",
            "1",
            state::framework_version_not_found_message("iso.27001", "1"),
        ),
        (
            "a version of a held name nobody created",
            environment_arn.as_str(),
            held.framework.as_str(),
            "2",
            state::framework_version_not_found_message(&held.framework, "2"),
        ),
        (
            "a name under the prefix AWS keeps for its managed frameworks",
            environment_arn.as_str(),
            "AWS:FedRAMP-Moderate",
            "1",
            state::framework_version_not_found_message("AWS:FedRAMP-Moderate", "1"),
        ),
    ] {
        let published = publish_framework(&emulator, environment, framework, version).await;
        assert_failure(
            &format!("publishing {case}"),
            &published,
            404,
            "ResourceNotFoundException",
            &message,
        );

        let updated = update_framework(
            &emulator,
            environment,
            framework,
            version,
            Some("A title nobody should see".to_string()),
            None,
        )
        .await;
        assert_failure(
            &format!("updating {case}"),
            &updated,
            404,
            "ResourceNotFoundException",
            &message,
        );
    }

    // None of those refusals reached the framework the environment does hold.
    let read = get_ok(
        &emulator,
        "the held framework after every refusal",
        &environment_arn,
        &held.framework,
        &held.framework_version,
    )
    .await;
    assert_same_framework("the held framework after every refusal", &read, &created);

    // And a read of what the refusals named finds nothing either. A read REPORTS on the
    // framework the request names rather than changing one version of it, so its refusal names
    // the framework alone.
    let absent = get_framework(&emulator, &environment_arn, &held.framework, "2").await;
    assert_failure(
        "a version of a held name nobody created",
        &absent,
        404,
        "ResourceNotFoundException",
        &state::framework_not_found_message(&held.framework),
    );
}

/// One row of the publish table: the control tree the addressed framework version holds, and
/// the one a SIBLING version of the same name holds, when the publish is asked for.
struct PublishCase {
    case: &'static str,
    /// The controls put in the version the publish addresses. A publish is served exactly when
    /// this is not empty.
    controls: &'static [&'static str],
    /// The controls put in another version of the same name, which is not what makes the
    /// addressed version publishable.
    sibling_controls: &'static [&'static str],
}

/// The version of a framework name that every row of the publish table addresses, and the
/// sibling version that holds the controls the row does not put in it.
const ADDRESSED_VERSION: &str = "1";
const SIBLING_VERSION: &str = "2";

/// The publishes the table spans, differing along HOW MANY controls the addressed framework
/// version holds — none, one, several — and along whether another version of the same name
/// holds any.
fn publish_cases() -> Vec<PublishCase> {
    vec![
        PublishCase {
            case: "a version holding no controls at all",
            controls: &[],
            sibling_controls: &[],
        },
        PublishCase {
            case: "a version holding one control",
            controls: &["A.1"],
            sibling_controls: &[],
        },
        PublishCase {
            case: "a version holding several controls",
            controls: &["A.1", "A.2", "B.1"],
            sibling_controls: &[],
        },
        PublishCase {
            case: "a version holding no controls while another version of the name holds some",
            controls: &[],
            sibling_controls: &["A.1", "A.2"],
        },
        PublishCase {
            case: "a version holding one control while another version of the name holds none",
            controls: &["C.1(a)"],
            sibling_controls: &[],
        },
    ]
}

/// A publish states that the framework is released for assessment, so a version holding no
/// controls is refused: the refusal is the modelled validation failure, it names the version
/// the request addressed, and it leaves that version in the status the create minted it in. A
/// version that does hold controls is published.
#[tokio::test]
async fn a_framework_version_holding_no_controls_is_not_published() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-publish-empty").await;

    for (index, expectation) in publish_cases().into_iter().enumerate() {
        let PublishCase {
            case,
            controls,
            sibling_controls,
        } = expectation;
        // One framework name per row, so each row's expectation is about its own record.
        let name = format!("publishable-{index}");
        for version in [ADDRESSED_VERSION, SIBLING_VERSION] {
            create_ok(
                &emulator,
                case,
                &CreateFrameworkInput {
                    environment_arn: environment_arn.clone(),
                    framework: name.clone(),
                    framework_version: version.to_string(),
                    title: Some(format!("{name} {version}")),
                    description: None,
                },
            )
            .await;
        }
        for (version, controls) in [
            (ADDRESSED_VERSION, controls),
            (SIBLING_VERSION, sibling_controls),
        ] {
            for control_id in controls {
                add_control(&emulator, &environment_arn, (&name, version), control_id).await;
            }
        }

        let published =
            publish_framework(&emulator, &environment_arn, &name, ADDRESSED_VERSION).await;
        let expected_status = if controls.is_empty() {
            state::STATUS_PENDING
        } else {
            state::STATUS_ACTIVE
        };
        if controls.is_empty() {
            assert_failure(
                case,
                &published,
                400,
                "ValidationException",
                &state::empty_framework_message(&name, ADDRESSED_VERSION),
            );
        } else {
            assert_eq!(
                published.status,
                200,
                "case {case:?}: expected HTTP 200 from the publish, got {} with body {}",
                published.status,
                published.render()
            );
            assert_envelope(case, &published);
        }

        // Whatever the publish answered, the stored record is what a later read reports: a
        // refused publish moved nothing.
        let read = get_ok(&emulator, case, &environment_arn, &name, ADDRESSED_VERSION).await;
        assert_eq!(
            read.status.as_deref(),
            Some(expected_status),
            "case {case:?}: expected the stored status {expected_status:?}, got {:?}",
            read.status
        );
    }
}

/// The identity a publish or an update addresses is a name TOGETHER WITH a version, so when the
/// environment holds no such pair the refusal names both — for every form of name and version
/// the model admits, not only the one a caller mistyped.
#[tokio::test]
async fn a_framework_version_neither_mutating_call_finds_is_named_with_its_version() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-version-refusals").await;
    let held = ("payments-controls", "2024.1");
    create_ok(
        &emulator,
        "the framework version the environment holds",
        &CreateFrameworkInput {
            environment_arn: environment_arn.clone(),
            framework: held.0.to_string(),
            framework_version: held.1.to_string(),
            title: Some(ORIGINAL_TITLE.to_string()),
            description: None,
        },
    )
    .await;

    // The forms a `FrameworkName` and a `FrameworkVersion` admit
    // (`smithy_query(query="operation",operation="PublishFramework")`: name pattern
    // `^[a-zA-Z0-9][a-zA-Z0-9._:-]*$` length `1..256`, version pattern
    // `^[a-zA-Z0-9][a-zA-Z0-9._-]*$` length `1..64`), including a row at each published maximum
    // length and the shortest row both admit.
    let longest_version = "9".repeat(64);
    let longest_name = format!("n{}", "a".repeat(255));
    for (case, framework, version) in [
        ("a name nobody created", "iso.27001", "1"),
        ("another version of a held name", held.0, "9.9"),
        ("a dotted version of a held name", held.0, "2025.11.3"),
        ("a hyphenated version of a held name", held.0, "draft-3"),
        (
            "a version at its published maximum length",
            held.0,
            longest_version.as_str(),
        ),
        ("the shortest name and version there are", "a", "1"),
        (
            "a name at its published maximum length",
            longest_name.as_str(),
            "1",
        ),
    ] {
        let expected = state::framework_version_not_found_message(framework, version);
        assert!(
            expected.ends_with(&format!(" version {version}")),
            "case {case:?}: expected the refusal to name the addressed version, got {expected:?}"
        );

        let published = publish_framework(&emulator, &environment_arn, framework, version).await;
        assert_failure(
            &format!("publishing {case}"),
            &published,
            404,
            "ResourceNotFoundException",
            &expected,
        );

        let updated = update_framework(
            &emulator,
            &environment_arn,
            framework,
            version,
            Some("A title nobody should see".to_string()),
            None,
        )
        .await;
        assert_failure(
            &format!("updating {case}"),
            &updated,
            404,
            "ResourceNotFoundException",
            &expected,
        );
    }
}

/// The FIXED text of every message the version-addressed framework operations word, pinned as
/// literals so a change of wording fails this test instead of passing unnoticed. The variable
/// parts are interpolated from the request, exactly where the handlers take them from.
#[test]
fn the_fixed_text_of_every_version_addressed_framework_message_is_pinned() {
    for (case, worded, expected) in [
        (
            "a framework version a publish or an update does not find",
            state::framework_version_not_found_message("iso.27001", "2024.1"),
            "Framework not found: iso.27001 version 2024.1",
        ),
        (
            "a framework version a publish found holding no controls",
            state::empty_framework_message("iso.27001", "2024.1"),
            "Framework iso.27001 version 2024.1 has no controls. Add at least one control \
             before publishing it",
        ),
    ] {
        assert_eq!(
            worded, expected,
            "case {case:?}: expected {expected:?}, got {worded:?}"
        );
    }
}
