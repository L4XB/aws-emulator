// SPDX-License-Identifier: CC0-1.0

//! Native Query requests verify the event log independently of SNS delivery.
use crate::db_instances::{call, call_in, emulator, expect_ok, texts};

#[tokio::test]
async fn only_committed_setting_changes_are_reported() {
    let router = emulator();
    let name = "reports";
    let arn = expect_ok(
        "create",
        call(
            &router,
            "CreateDBParameterGroup",
            &[
                ("DBParameterGroupName", name),
                ("DBParameterGroupFamily", "postgres16"),
                ("Description", "query tuning"),
            ],
        )
        .await,
    );
    let params = [
        ("DBParameterGroupName", name),
        ("Parameters.Parameter.1.ParameterName", "statement_timeout"),
        ("Parameters.Parameter.1.ParameterValue", "3000"),
        ("Parameters.Parameter.1.ApplyMethod", "immediate"),
    ];
    let mut broken = params.to_vec();
    broken.push(("Parameters.Parameter.2.ParameterName", "work_mem"));
    let query = [
        ("SourceIdentifier", name),
        ("SourceType", "db-parameter-group"),
    ];
    assert_eq!(
        call(&router, "ModifyDBParameterGroup", &broken).await.0,
        400
    );
    let before = expect_ok("initial", call(&router, "DescribeEvents", &query).await);
    assert!(texts(&before, "Message").is_empty());
    for value in ["3000", "3000", "4025"] {
        let mut edit = params;
        edit[2].1 = value;
        expect_ok(
            "change",
            call(&router, "ModifyDBParameterGroup", &edit).await,
        );
    }
    let history = expect_ok("history", call(&router, "DescribeEvents", &query).await);
    let mut messages = texts(&history, "Message");
    messages.sort();
    assert_eq!(
        messages,
        [
            "Updated parameter statement_timeout to 3000 with apply method immediate.",
            "Updated parameter statement_timeout to 4025 with apply method immediate.",
        ]
    );
    assert_eq!(
        texts(&history, "EventCategory"),
        ["configuration change"; 2]
    );
    assert_eq!(texts(&history, "SourceIdentifier"), [name; 2]);
    assert_eq!(
        texts(&history, "SourceArn"),
        vec![texts(&arn, "DBParameterGroupArn")[0].clone(); 2]
    );
    let remote = expect_ok(
        "other region",
        call_in(&router, "eu-west-3", "DescribeEvents", &query).await,
    );
    assert!(texts(&remote, "Message").is_empty());
}
