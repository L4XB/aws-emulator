// SPDX-License-Identifier: CC0-1.0

//! Which statuses of a DB instance have an ENGINE behind the endpoint, and which do not.
//!
//! RULE under test: **a login is refused as an engine that is not running only while there is
//! no engine to connect to — the instance is coming up, going down or down — and the status an
//! instance reports while a modification it was asked to apply AT ONCE is being applied is not
//! one of those: that work is applied to a database that keeps running (Amazon RDS bills and
//! admits an instance that is `modifying`, and a modification "is asynchronously applied as
//! soon as possible" without an outage), so the endpoint goes on serving sessions throughout
//! it.**
//!
//! The rows span what the rule generalises over: the kind of modification asked for at once
//! (one that changes a published setting, one that moves the exported log types, one that
//! changes two settings at once), each asserted through a session OPENED while the instance
//! reports `modifying` and asked to run a statement. The other side of the rule — a status
//! with no engine behind it — is asserted on the same instance after it is stopped, which the
//! same refusal class covers.
//!
//! Nothing here asserts a value baked into the service: the endpoint comes back from the
//! create, and every status read comes back from `DescribeDBInstances`.

use crate::db_instance_engine_endpoint::{
    available_instance, postgres_login, Transport, DATABASE, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{call, emulator, expect_ok, text, wait_for_settle};

/// The engine the instance below runs: the one whose wire these suites drive.
const ENGINE: &str = "postgres";

/// The statuses this suite reads, each the published value of `DBInstanceStatus`.
const MODIFYING: &str = "modifying";
const AVAILABLE: &str = "available";

/// The SQLSTATE PostgreSQL refuses a connection with when there is no engine to connect to.
const CANNOT_CONNECT_NOW: &str = "57P03";

/// One row: the modification asked for at once, and the statement a session opened while it is
/// being applied runs.
struct Row {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The request parameters beside the identifier and `ApplyImmediately`.
    changes: &'static [(&'static str, &'static str)],
}

/// The modifications, spanning the kinds a caller asks to apply at once.
const ROWS: &[Row] = &[
    Row {
        case: "a modification that changes a published setting",
        changes: &[("BackupRetentionPeriod", "7")],
    },
    Row {
        case: "a modification that moves the exported log types",
        changes: &[(
            "CloudwatchLogsExportConfiguration.EnableLogTypes.member.1",
            "postgresql",
        )],
    },
    Row {
        case: "a modification that changes two settings at once",
        changes: &[
            ("BackupRetentionPeriod", "8"),
            ("PreferredBackupWindow", "03:00-03:30"),
        ],
    },
];

/// Poll `DescribeDBInstances` until the instance reports `available` again, so each row starts
/// from a settled instance rather than from whatever the row before it left behind.
async fn settled(router: &smithy_server_runtime::MultiServiceRouter, identifier: &str) {
    let deadline = std::time::SystemTime::now() + std::time::Duration::from_secs(120);
    loop {
        let described = expect_ok(
            identifier,
            call(
                router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", identifier.to_string())],
            )
            .await,
        );
        if text(&described, "DBInstanceStatus") == AVAILABLE {
            return;
        }
        assert!(
            std::time::SystemTime::now() < deadline,
            "case {identifier:?}: the instance must settle back to available, last read \
             {described}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// RULE: an instance applying a modification keeps serving sessions, and one with no engine
/// behind its endpoint refuses the login as an engine that is not running.
#[tokio::test]
async fn an_instance_applying_a_modification_goes_on_serving_sessions() {
    let router = emulator();
    let identifier = "emu-pg-modifying";
    let (address, port) = available_instance(&router, identifier, ENGINE, &[]).await;

    // How many rows opened their session while the instance still REPORTED the status this rule
    // is about. The clock settles that status on its own, so a row cannot demand it was still
    // being reported — a host slow enough to settle it first would fail a test about admission
    // rather than about timing — but at least one row must have reached it, asserted after the
    // walk, so the suite cannot go on passing without exercising the rule at all.
    let mut logged_in_while_modifying = 0_usize;

    for row in ROWS {
        let case = row.case;
        settled(&router, identifier).await;

        let mut request: Vec<(&str, String)> = vec![
            ("DBInstanceIdentifier", identifier.to_string()),
            ("ApplyImmediately", "true".to_string()),
        ];
        request.extend(
            row.changes
                .iter()
                .map(|(name, value)| (*name, (*value).to_string())),
        );
        let answered = expect_ok(case, call(&router, "ModifyDBInstance", &request).await);
        // The modification is being applied, which is the status the rule is about: read off
        // the answer the call itself gave, so the row is about that status and not about how
        // fast the clock settles it.
        assert_eq!(
            text(&answered, "DBInstanceStatus"),
            MODIFYING,
            "case {case:?}: a modification asked for at once must be reported as being \
             applied, got {answered}"
        );

        // A session opened while that work is being applied is served, and runs a statement.
        let described = expect_ok(
            case,
            call(
                &router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", identifier.to_string())],
            )
            .await,
        );
        let status_at_login = text(&described, "DBInstanceStatus");
        let mut session = postgres_login(
            &address,
            port,
            Transport::Tls,
            MASTER_USER,
            MASTER_PASSWORD,
            Some(DATABASE),
        )
        .await
        .unwrap_or_else(|refusal| {
            panic!(
                "case {case:?}: the endpoint must serve a session while the instance is \
                 {status_at_login:?}, got {refusal:?}"
            )
        });
        let answered = session.query("SELECT 1").await;
        assert!(
            answered.is_ok(),
            "case {case:?}: the engine must run a statement while the instance is \
             {status_at_login:?}, got {answered:?}"
        );
        if status_at_login == MODIFYING {
            logged_in_while_modifying += 1;
        }
    }
    assert!(
        logged_in_while_modifying > 0,
        "expected at least one row to open its session while the instance still reported \
         {MODIFYING:?}, so the rule is exercised rather than waited out"
    );

    // The other side of the rule: a status with no engine behind the endpoint refuses the
    // login as exactly that.
    settled(&router, identifier).await;
    expect_ok(
        "stopped",
        call(
            &router,
            "StopDBInstance",
            &[("DBInstanceIdentifier", identifier.to_string())],
        )
        .await,
    );
    wait_for_settle();
    let refused = postgres_login(
        &address,
        port,
        Transport::Tls,
        MASTER_USER,
        MASTER_PASSWORD,
        Some(DATABASE),
    )
    .await;
    match refused {
        Err(refusal) => assert_eq!(
            refusal.code, CANNOT_CONNECT_NOW,
            "case \"stopped\": an instance with no engine behind its endpoint must refuse the \
             login as an engine that is not running, got {refusal:?}"
        ),
        Ok(_) => panic!("case \"stopped\": an instance that is stopped must serve no session"),
    }
}
