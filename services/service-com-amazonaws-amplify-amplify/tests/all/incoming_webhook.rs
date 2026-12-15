// SPDX-License-Identifier: CC0-1.0

//! Exercise the locator issued by CreateWebhook through the in-process HTTP router.
//! All assertions read the normal app, branch and job APIs. No source provider is contacted.

use crate::app_branch_lifecycle::{string_member, Emulator};
use serde_json::{json, Value};

async fn add_branch(emulator: &Emulator, app: &str, name: &str) {
    let branch = emulator
        .create_branch(
            app,
            &json!({
                "branchName": name, "enableAutoBuild": false,
            }),
        )
        .await;
    assert_eq!(branch.status, 200);
}

async fn hook(emulator: &Emulator, app: &str, name: &str) -> (String, http::Uri) {
    let reply = emulator
        .create_webhook(app, &json!({"branchName": name}))
        .await;
    assert_eq!(reply.status, 200);
    let record = reply.member("webhook");
    let id = string_member(&record, "webhookId");
    let locator = string_member(&record, "webhookUrl")
        .parse()
        .expect("HTTP locator");
    (id, locator)
}

async fn deliver(emulator: &Emulator, target: &http::Uri, method: &str, absolute: bool) -> u16 {
    let path = target.path_and_query().expect("webhook path").as_str();
    let request = http::Request::builder()
        .uri(if absolute {
            target.clone()
        } else {
            path.parse().expect("origin form")
        })
        .header(
            http::header::HOST,
            target.authority().expect("authority").as_str(),
        )
        .method(method)
        .header(http::header::CONTENT_TYPE, "application/json")
        .body(bytes::Bytes::from_static(b"{}"))
        .expect("valid HTTP request");
    emulator.dispatch(request).await.status().as_u16()
}

async fn builds(emulator: &Emulator, app: &str, name: &str) -> Vec<Value> {
    let listing = emulator
        .call("GET", &format!("/apps/{app}/branches/{name}/jobs"), None)
        .await;
    assert_eq!(listing.status, 200);
    listing
        .member("jobSummaries")
        .as_array()
        .expect("job list")
        .clone()
}

async fn single_build(emulator: &Emulator, app: &str, name: &str) {
    let jobs = builds(emulator, app, name).await;
    assert_eq!(jobs.len(), 1);
    let id = string_member(&jobs[0], "jobId");
    let fetched = emulator
        .call(
            "GET",
            &format!("/apps/{app}/branches/{name}/jobs/{id}"),
            None,
        )
        .await;
    assert_eq!(fetched.status, 200);
    let job = &fetched.member("job")["summary"];
    assert_eq!(job["jobArn"], jobs[0]["jobArn"]);
    assert_eq!(job["jobId"], id);
    assert_eq!(job["jobType"], "WEB_HOOK");
    assert_eq!(job["commitId"], "");
    let branch = emulator.get_branch(app, name).await.member("branch");
    assert_eq!(branch["activeJobId"], format!("{id:0>10}"));
    assert_eq!(branch["totalNumberOfJobs"], "1");
}

#[tokio::test]
async fn incoming_webhook_creates_one_build_on_the_bound_branch_only() {
    for (name, other, absolute) in [("preview", "staging", false), ("staging", "preview", true)] {
        let emulator = Emulator::new();
        let app = emulator.app_id_of_new_repository_app("docs").await;
        let neighbor = emulator.app_id_of_new_repository_app("archive").await;
        for id in [&app, &neighbor] {
            add_branch(&emulator, id, name).await;
            add_branch(&emulator, id, other).await;
        }
        let (_, locator) = hook(&emulator, &app, name).await;
        assert!(builds(&emulator, &app, name).await.is_empty());
        assert_eq!(deliver(&emulator, &locator, "POST", absolute).await, 200);
        single_build(&emulator, &app, name).await;
        assert!(builds(&emulator, &app, other).await.is_empty());
        assert!(builds(&emulator, &neighbor, name).await.is_empty());
        assert!(builds(&emulator, &neighbor, other).await.is_empty());
    }
}

#[tokio::test]
async fn incoming_webhook_follows_updates_and_stops_after_deletion() {
    let emulator = Emulator::new();
    let app = emulator.app_id_of_new_repository_app("catalog").await;
    add_branch(&emulator, &app, "alpha").await;
    add_branch(&emulator, &app, "beta").await;
    let (id, locator) = hook(&emulator, &app, "alpha").await;
    assert_eq!(deliver(&emulator, &locator, "POST", true).await, 200);
    assert_eq!(
        emulator
            .update_webhook(&id, &json!({"branchName":"beta"}))
            .await
            .status,
        200
    );
    assert_eq!(deliver(&emulator, &locator, "POST", false).await, 200);
    single_build(&emulator, &app, "alpha").await;
    single_build(&emulator, &app, "beta").await;
    assert_eq!(
        emulator
            .call("DELETE", &format!("/webhooks/{id}"), None)
            .await
            .status,
        200
    );
    assert!(deliver(&emulator, &locator, "POST", false).await >= 400);
    single_build(&emulator, &app, "beta").await;
}

#[tokio::test]
async fn incoming_webhook_retains_each_submission_and_rejects_non_posts() {
    let emulator = Emulator::new();
    let app = emulator.app_id_of_new_repository_app("notices").await;
    add_branch(&emulator, &app, "manual").await;
    let (_, locator) = hook(&emulator, &app, "manual").await;
    assert!(deliver(&emulator, &locator, "GET", false).await >= 400);
    assert!(builds(&emulator, &app, "manual").await.is_empty());
    for _ in 0..2 {
        assert_eq!(deliver(&emulator, &locator, "POST", true).await, 200);
    }
    let jobs = builds(&emulator, &app, "manual").await;
    assert_eq!(jobs.len(), 2);
    assert_ne!(jobs[0]["jobId"], jobs[1]["jobId"]);
    assert!(jobs.iter().all(|job| job["jobType"] == "WEB_HOOK"));
}

#[tokio::test]
async fn incoming_webhook_requires_a_repository_and_existing_branch() {
    let emulator = Emulator::new();
    let app = emulator.app_id_of_new_app("manual-site").await;
    add_branch(&emulator, &app, "docs").await;
    let (_, locator) = hook(&emulator, &app, "docs").await;
    assert!(deliver(&emulator, &locator, "POST", true).await >= 400);
    assert!(builds(&emulator, &app, "docs").await.is_empty());
    let connected = emulator.app_id_of_new_repository_app("changelog").await;
    let (_, unused) = hook(&emulator, &connected, "future").await;
    assert!(deliver(&emulator, &unused, "POST", true).await >= 400);
    add_branch(&emulator, &connected, "future").await;
    assert!(builds(&emulator, &connected, "future").await.is_empty());
    assert_eq!(deliver(&emulator, &unused, "POST", false).await, 200);
    single_build(&emulator, &connected, "future").await;
}
