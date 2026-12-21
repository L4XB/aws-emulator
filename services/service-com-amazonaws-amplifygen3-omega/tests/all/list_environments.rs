// SPDX-License-Identifier: CC0-1.0

//! `ListEnvironments` end to end over HTTP.
//!
//! Every case drives the real wire path — an `http::Request` through the router the
//! sibling suite `git_repository_file_read` assembles, whose harness this suite shares —
//! and asserts the response BODY.
//!
//! The rules under test:
//!
//! 1. a listing of a stored collection reports every member of THAT collection exactly
//!    once, in the order its members are addressed by name, one page of at most
//!    `MaxResults` at a time, and hands back a continuation token only while a member is
//!    left past the page it just served;
//! 2. a continuation token names a position in the listing that issued it, so a token the
//!    listing did not issue — tampered, invented, or issued for another collection — is
//!    refused rather than silently restarting the walk;
//! 3. every member a listing reports is PROJECTED from the stored resource, so it agrees
//!    with the full read of that resource on every member both shapes model and carries
//!    none of the members only the full read models;
//! 4. a listing addressed through a resource that resolves to nothing is a 404.
//!
//! The rows differ along what each rule generalises over: the page size, the order the
//! environments were created in, which create made each environment, whether the app has a
//! source repository and a backend, and the shape of the token replayed.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::git_repository_file_read::{percent_encoded, Emulator, Reply, REGION};

/// The account id every ARN this emulator mints carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The names `CreateApp` gives the two environments it creates, from
/// `state::default_environment_name`: the lowercased `AppEnvironmentType` value.
const PRODUCTION_ENVIRONMENT: &str = "production";
const PREVIEW_ENVIRONMENT: &str = "preview";

/// The largest page `MaxResults` admits (`smithy_query shape=MaxResults`,
/// `@range(min: 1, max: 50)`), and so the page a listing serves when the request names no
/// `MaxResults`.
const MAX_PAGE_SIZE: usize = 50;

/// `CreateApp`: `POST /apps`.
async fn create_app(emulator: &Emulator, body: &Value) -> Reply {
    emulator.send_with("POST", "/apps", Some(body)).await
}

/// `CreateEnvironment`: `POST /apps/{AppName}/environments`.
async fn create_environment(emulator: &Emulator, app_name: &str, body: &Value) -> Reply {
    emulator
        .send_with(
            "POST",
            &format!("/apps/{app_name}/environments"),
            Some(body),
        )
        .await
}

/// `GetEnvironment`: `GET /apps/{AppName}/environments/{EnvironmentName}`.
async fn get_environment(
    emulator: &Emulator,
    app_name: &str,
    environment_name: &str,
) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/apps/{app_name}/environments/{environment_name}"),
        )
        .await
}

/// `ListEnvironments`: `GET /apps/{AppName}/environments`, with `maxResults` and
/// `nextToken` when they are given.
async fn list_environments(
    emulator: &Emulator,
    app_name: &str,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Reply {
    let mut query: Vec<String> = Vec::new();
    if let Some(max_results) = max_results {
        query.push(format!("maxResults={max_results}"));
    }
    if let Some(next_token) = next_token {
        query.push(format!("nextToken={}", percent_encoded(next_token)));
    }
    let path = format!("/apps/{app_name}/environments");
    let path = if query.is_empty() {
        path
    } else {
        format!("{path}?{}", query.join("&"))
    };
    emulator.send("GET", &path).await
}

/// `ListApps`: `GET /apps`, which is what issues a token for ANOTHER sequence.
async fn list_apps(emulator: &Emulator, max_results: Option<i32>) -> Reply {
    let path = match max_results {
        None => "/apps".to_string(),
        Some(max_results) => format!("/apps?maxResults={max_results}"),
    };
    emulator.send("GET", &path).await
}

/// The IAM role an environment runs under. Any value within `EnvironmentRoleArn`'s
/// `@length(min: 20, max: 2048)`.
fn role_arn(app_name: &str, suffix: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{app_name}-{suffix}")
}

/// A `DefaultEnvironmentsConfiguration` naming one entry per `AppEnvironmentType` value.
fn default_environments(app_name: &str) -> Value {
    json!([
        {
            "EnvironmentType": "PRODUCTION",
            "EnvironmentPermissionsConfig": {"ExecutionRoleArn": role_arn(app_name, "prod")},
        },
        {
            "EnvironmentType": "PREVIEW",
            "EnvironmentPermissionsConfig": {"ExecutionRoleArn": role_arn(app_name, "preview")},
        },
    ])
}

/// The smallest `CreateApp` request for `app_name`: the two members the model makes
/// `@required`.
fn minimal_app(app_name: &str) -> Value {
    json!({
        "AppName": app_name,
        "DefaultEnvironmentsConfiguration": default_environments(app_name),
    })
}

/// The ARN of the environment `environment_name` of `app_name`, as `state::environment_arn`
/// builds it: the `app/<AppName>/environment/<EnvironmentName>` prefix of the model's own
/// `BranchArn` pattern (`smithy_query shape=BranchArn`).
fn expected_environment_arn(app_name: &str, environment_name: &str) -> String {
    format!(
        "arn:aws:amplifygen3:{REGION}:{ACCOUNT}:app/{app_name}/environment/{environment_name}"
    )
}

/// Walk `ListEnvironments` from its first page to its last at `max_results`, answering the
/// environment summaries in the order the listing reported them.
async fn walk(
    emulator: &Emulator,
    case: &str,
    app_name: &str,
    max_results: Option<i32>,
    expected_count: usize,
) -> Vec<Value> {
    let page_size = max_results.map_or(MAX_PAGE_SIZE, |size| size as usize);
    let mut walked: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    // One more look than there can be pages, so a listing that never ends is a failure
    // rather than a hang.
    for page in 0..=expected_count + 1 {
        let reply = list_environments(emulator, app_name, max_results, token.as_deref()).await;
        let body = reply.ok(case).clone();
        let environments = body["Environments"].as_array().cloned().unwrap_or_default();
        assert!(
            environments.len() <= page_size,
            "case {case:?}: page {page} holds more than the page size {page_size}, got {}",
            environments.len()
        );
        walked.extend(environments.iter().cloned());
        match body.get("NextToken").and_then(Value::as_str) {
            None => return walked,
            Some(next) => {
                assert!(
                    !environments.is_empty(),
                    "case {case:?}: page {page} handed back a token for an empty page"
                );
                token = Some(next.to_string());
            }
        }
    }
    panic!("case {case:?}: the listing never reached a last page, got {walked:?}");
}

/// Rule 1: `ListEnvironments` walks every environment of the app it names exactly once, in
/// the order environments are addressed by name, whatever the page size.
#[tokio::test]
async fn list_environments_pages_over_every_environment_exactly_once() {
    let emulator = Emulator::new();
    const APP: &str = "orders";
    create_app(&emulator, &minimal_app(APP)).await.ok("the app");

    // Created in an order that is NOT the name order, so a listing that reported
    // insertion order would fail. `CreateApp` already made `production` and `preview`.
    let added = ["zeta", "alpha", "staging"];
    for environment_name in added {
        create_environment(
            &emulator,
            APP,
            &json!({
                "EnvironmentName": environment_name,
                "EnvironmentRoleArn": role_arn(APP, environment_name),
            }),
        )
        .await
        .ok(environment_name);
    }
    let mut expected: Vec<&str> = added.to_vec();
    expected.push(PRODUCTION_ENVIRONMENT);
    expected.push(PREVIEW_ENVIRONMENT);
    expected.sort_unstable();

    // Page sizes spanning the span of pagings: one at a time, two unequal pages, a whole
    // page at once, a page larger than the collection, the largest page `MaxResults`
    // admits, and no `MaxResults` at all.
    for max_results in [Some(1), Some(2), Some(3), Some(5), Some(50), None] {
        let case = format!("maxResults {max_results:?}");
        let walked = walk(&emulator, &case, APP, max_results, expected.len()).await;

        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut names: Vec<String> = Vec::new();
        for environment in &walked {
            let name = environment["EnvironmentName"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                seen.insert(name.clone()),
                "case {case:?}: environment {name:?} was reported twice"
            );
            assert_eq!(
                environment["AppName"].as_str(),
                Some(APP),
                "case {case:?}: expected {name:?} to name its app, got {:?}",
                environment["AppName"]
            );
            assert_eq!(
                environment["EnvironmentArn"].as_str(),
                Some(expected_environment_arn(APP, &name).as_str()),
                "case {case:?}: expected the stored ARN for {name:?}, got {:?}",
                environment["EnvironmentArn"]
            );
            assert!(
                environment["CreatedAt"].as_f64().is_some_and(|at| at > 0.0),
                "case {case:?}: expected a CreatedAt instant for {name:?}, got {:?}",
                environment["CreatedAt"]
            );
            names.push(name);
        }
        assert_eq!(
            names,
            expected
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>(),
            "case {case:?}: expected every environment once in name order, got {names:?}"
        );
    }
}

/// Rule 1, across apps: a listing reports the environments of the app it names and no
/// other app's, however the names overlap.
#[tokio::test]
async fn list_environments_reports_only_the_named_apps_environments() {
    let emulator = Emulator::new();

    // Two apps whose environment names overlap, plus one environment each app alone has.
    let rows: [(&str, &str); 2] = [("left", "left-only"), ("right", "right-only")];
    for (app_name, extra) in rows {
        create_app(&emulator, &minimal_app(app_name)).await.ok(app_name);
        for environment_name in ["shared", extra] {
            create_environment(
                &emulator,
                app_name,
                &json!({
                    "EnvironmentName": environment_name,
                    "EnvironmentRoleArn": role_arn(app_name, environment_name),
                }),
            )
            .await
            .ok(environment_name);
        }
    }

    for (app_name, extra) in rows {
        let case = format!("the environments of {app_name}");
        let walked = walk(&emulator, &case, app_name, Some(1), 4).await;
        let names: Vec<&str> = walked
            .iter()
            .map(|environment| environment["EnvironmentName"].as_str().unwrap_or_default())
            .collect();
        let mut expected = vec![PREVIEW_ENVIRONMENT, PRODUCTION_ENVIRONMENT, "shared", extra];
        expected.sort_unstable();
        assert_eq!(
            names, expected,
            "case {case:?}: expected only this app's environments, got {names:?}"
        );
        for environment in &walked {
            assert_eq!(
                environment["AppName"].as_str(),
                Some(app_name),
                "case {case:?}: expected every summary to name {app_name:?}, got {:?}",
                environment["AppName"]
            );
        }
    }
}

/// Rule 3: each summary projects the stored environment — it agrees with `GetEnvironment`
/// on every member `EnvironmentSummary` models, and carries none of the members only the
/// full read models (`smithy_query shape=EnvironmentSummary`).
#[tokio::test]
async fn each_summary_projects_the_stored_environment() {
    let emulator = Emulator::new();

    // Rows differ along whether the app has a source repository and a backend, which is
    // what decides whether a summary reports `SourceConfig` and `Backend` at all.
    let mut with_backend = minimal_app("with-backend");
    with_backend["Backend"] = json!({});
    with_backend["SourceConfig"] = json!({"GitHubSource": {
        "RepositoryUrl": "https://github.com/example/site",
        "ProductionBranch": "main",
    }});
    let rows: Vec<(&str, Value, bool)> = vec![
        ("an app with no source and no backend", minimal_app("plain"), false),
        ("an app with a source and a backend", with_backend, true),
    ];

    for (case, request, app_has_backend) in rows {
        let app_name = request["AppName"]
            .as_str()
            .expect("the row names the app")
            .to_string();
        create_app(&emulator, &request).await.ok(case);
        // One environment `CreateApp` made and one `CreateEnvironment` added, so the
        // projection is asserted on both kinds of environment.
        create_environment(
            &emulator,
            &app_name,
            &json!({
                "EnvironmentName": "staging",
                "EnvironmentRoleArn": role_arn(&app_name, "staging"),
            }),
        )
        .await
        .ok(case);

        for environment in walk(&emulator, case, &app_name, None, 3).await {
            let name = environment["EnvironmentName"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let case = format!("{case}: {name}");
            let read = get_environment(&emulator, &app_name, &name).await;
            let full = read.ok(&case).clone();

            // Every member both shapes model comes from the one stored environment.
            for member in [
                "AppName",
                "EnvironmentName",
                "EnvironmentArn",
                "Type",
                "SourceConfig",
                "CreatedAt",
                "UpdatedAt",
                "WafLogConfigs",
            ] {
                assert_eq!(
                    environment.get(member),
                    full.get(member),
                    "case {case:?}: expected the summary's {member} to be the stored one \
                     {:?}, got {:?}",
                    full.get(member),
                    environment.get(member)
                );
            }
            // `EnvironmentWebConfigSummary` models `AccessLogConfig` alone, and
            // `EnvironmentBackendSummary` `DatabaseLogConfig` alone.
            assert_eq!(
                environment["Web"].get("AccessLogConfig"),
                full["Web"].get("AccessLogConfig"),
                "case {case:?}: expected the summary's access log settings to be the \
                 stored ones {:?}, got {:?}",
                full["Web"].get("AccessLogConfig"),
                environment["Web"].get("AccessLogConfig")
            );
            for member in ["EnvironmentAliasConfig", "SkewProtectionConfig"] {
                assert!(
                    environment["Web"].get(member).is_none(),
                    "case {case:?}: the summary's web settings model no {member}, got {:?}",
                    environment["Web"]
                );
            }
            // "Present only when the app has a backend."
            assert_eq!(
                environment.get("Backend").is_some(),
                app_has_backend,
                "case {case:?}: expected Backend present={app_has_backend}, got {:?}",
                environment.get("Backend")
            );
            if app_has_backend {
                assert_eq!(
                    environment["Backend"].get("DatabaseLogConfig"),
                    full["Backend"].get("DatabaseLogConfig"),
                    "case {case:?}: expected the summary's database log settings to be \
                     the stored ones {:?}, got {:?}",
                    full["Backend"].get("DatabaseLogConfig"),
                    environment["Backend"].get("DatabaseLogConfig")
                );
                for member in ["Auth", "Database"] {
                    assert!(
                        environment["Backend"].get(member).is_none(),
                        "case {case:?}: the summary's backend models no {member}, got {:?}",
                        environment["Backend"]
                    );
                }
            }
            // Members only the full read models.
            for member in [
                "EnvironmentRoleArn",
                "EnvironmentRolePermissionMode",
                "GradualRolloutConfig",
                "NetworkConfig",
            ] {
                assert!(
                    environment.get(member).is_none(),
                    "case {case:?}: EnvironmentSummary models no {member}, got {:?}",
                    environment.get(member)
                );
            }
        }
    }
}

/// Rule 2: a `NextToken` this listing did not issue names no position in it, so it is
/// refused rather than silently restarting the walk.
#[tokio::test]
async fn list_environments_refuses_a_next_token_it_did_not_issue() {
    let emulator = Emulator::new();
    for app_name in ["first", "second"] {
        create_app(&emulator, &minimal_app(app_name))
            .await
            .ok(app_name);
        create_environment(
            &emulator,
            app_name,
            &json!({
                "EnvironmentName": "staging",
                "EnvironmentRoleArn": role_arn(app_name, "staging"),
            }),
        )
        .await
        .ok(app_name);
    }

    // A real token, so the suite knows what an accepted one looks like.
    let issued = list_environments(&emulator, "first", Some(1), None)
        .await
        .ok("the first page")["NextToken"]
        .as_str()
        .expect("a token for a page that stopped early")
        .to_string();
    list_environments(&emulator, "first", Some(1), Some(&issued))
        .await
        .ok("the page the issued token resumes");

    // A token the SAME store issued for another sequence: another app's environments,
    // and the apps themselves.
    let other_app = list_environments(&emulator, "second", Some(1), None)
        .await
        .ok("the first page of the other app")["NextToken"]
        .as_str()
        .expect("a token for a page that stopped early")
        .to_string();
    let other_listing = list_apps(&emulator, Some(1))
        .await
        .ok("the first page of apps")["NextToken"]
        .as_str()
        .expect("a token for a page that stopped early")
        .to_string();

    // Values with the SHAPE of a token but not this listing's authenticator over a
    // cursor.
    let tampered = {
        let mut characters: Vec<char> = issued.chars().collect();
        let last = characters.len() - 1;
        characters[last] = if characters[last] == 'A' { 'B' } else { 'A' };
        characters.into_iter().collect::<String>()
    };
    for (case, token) in [
        ("a plain environment name", "staging".to_string()),
        (
            "a base64 cursor with no authenticator",
            aws_smithy_types::base64::encode("staging"),
        ),
        ("an issued token with one character changed", tampered),
        ("a token issued for another app's environments", other_app),
        ("a token issued for the app listing", other_listing),
    ] {
        let reply = list_environments(&emulator, "first", Some(1), Some(&token)).await;
        reply.refused(case, 400, "ValidationException");
        assert!(
            !reply.message().is_empty(),
            "case {case:?}: expected a refusal message, got {:?}",
            reply.body
        );
    }
}

/// Rule 4: an app name that resolves to nothing is a 404 that names it.
#[tokio::test]
async fn list_environments_on_an_app_nothing_created_is_refused() {
    let emulator = Emulator::new();
    create_app(&emulator, &minimal_app("present"))
        .await
        .ok("the app");

    // Rows differ along what the absent name is: never created, and created then
    // deleted, which must resolve to nothing just as a name nothing ever created does.
    create_app(&emulator, &minimal_app("removed"))
        .await
        .ok("the removed app");
    emulator
        .send("DELETE", "/apps/removed")
        .await
        .ok("the delete");

    for app_name in ["absent", "removed"] {
        let case = format!("ListEnvironments on {app_name}");
        let reply = list_environments(&emulator, app_name, None, None).await;
        reply.refused(&case, 404, "ResourceNotFoundException");
        assert!(
            reply.message().contains(app_name),
            "case {case:?}: expected the refusal to name the app, got {:?}",
            reply.message()
        );
    }

    // The app that IS there still lists, so the refusal is about the name and not about
    // the operation.
    let listed = list_environments(&emulator, "present", None, None)
        .await
        .ok("the app that is there")["Environments"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        listed.len(),
        2,
        "expected the two environments CreateApp made, got {listed:?}"
    );
}
