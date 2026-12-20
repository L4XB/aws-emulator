// SPDX-License-Identifier: CC0-1.0

//! A user's `Role` is an ARN ANOTHER service mints, so the two services have to work
//! together for a user to exist at all.
//!
//! RULE: a client that creates an IAM role and then creates a Transfer Family user with
//! that role's ARN gets a user that every user-scoped path resolves — the create answers
//! its key, `DescribeUser` answers the stored record carrying that very ARN, `ListUsers`
//! enumerates it, and `DeleteUser` releases it — and the role it was built on is released
//! by `DeleteRole` afterwards.
//!
//! This needs BOTH services on one engine, which is what [`Emulator::with_iam`] mounts:
//! a `CreateRole` that answered no ARN would leave a client nothing to pass to
//! `CreateUser`, and the user would never be created — exactly how "the user is invisible
//! to every user-scoped read" is produced without any transfer handler being wrong.
//!
//! The rows differ along what the chain generalises over: the role's path (the account
//! root and a nested service-role path, which the role ARN is built from) and the user's
//! landing directory (none, the root, a bucket path).

use serde_json::{json, Value};

use crate::harness::{member_of, Emulator};

/// A trust policy that lets Transfer Family assume the role — the document a client
/// creating this role really sends.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"transfer.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The `Version` IAM's own awsQuery wire takes.
const IAM_VERSION: &str = "2010-05-08";

#[tokio::test]
async fn a_transfer_user_built_on_a_created_iam_role_resolves_through_every_path() {
    let emulator = Emulator::with_iam();

    // (case, the role's name, the role's path, the user's landing directory)
    let rows: [(&str, &str, Option<&str>, Option<&str>); 3] = [
        ("root path, no landing directory", "probe-role-1", None, None),
        (
            "root path, root landing directory",
            "probe-role-2",
            None,
            Some("/"),
        ),
        (
            "service-role path, bucket landing directory",
            "probe-role-3",
            Some("/service-role/"),
            Some("/bucket/probe"),
        ),
    ];

    for (case, role_name, role_path, home_directory) in rows {
        // 1. The role the user will be built on.
        let mut params = vec![
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ];
        if let Some(path) = role_path {
            params.push(("Path", path));
        }
        let (status, created_role) = emulator
            .call_query("iam", "CreateRole", IAM_VERSION, &params)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateRole 200, got {status}: {created_role}"
        );
        let role_arn = Emulator::xml_element(&created_role, "Arn")
            .unwrap_or_else(|| panic!("case {case:?}: CreateRole answered no <Arn>: {created_role}"));
        let expected_arn = format!("role{}{role_name}", role_path.unwrap_or("/"));
        assert!(
            role_arn.starts_with("arn:aws:iam::") && role_arn.ends_with(&expected_arn),
            "case {case:?}: expected an IAM role ARN ending in {expected_arn:?}, got \
             {role_arn:?}"
        );

        // 2. The server the user is attached to.
        let server_id = emulator.create_server(json!({})).await;

        // 3. The user, carrying the role ARN IAM just minted.
        let user_name = format!("probe-user-{role_name}");
        let mut create = json!({
            "ServerId": &server_id,
            "UserName": &user_name,
            "Role": &role_arn,
        });
        if let Some(directory) = home_directory {
            create["HomeDirectory"] = json!(directory);
        }
        let created_user = emulator.call("CreateUser", create).await;
        assert_eq!(
            created_user.status, 200,
            "case {case:?}: expected CreateUser 200, got {} with body {}",
            created_user.status, created_user.body
        );

        // 4. Every user-scoped read resolves it, carrying that ARN.
        let described = emulator
            .call(
                "DescribeUser",
                json!({"ServerId": &server_id, "UserName": &user_name}),
            )
            .await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected DescribeUser 200, got {} with body {}",
            described.status, described.body
        );
        let user = member_of(&described.body, "User").clone();
        assert_eq!(
            member_of(&user, "Role"),
            &json!(&role_arn),
            "case {case:?}: expected the user to report the created role ARN, got {user}"
        );
        assert_eq!(
            member_of(&user, "HomeDirectory"),
            &home_directory.map_or(Value::Null, |directory| json!(directory)),
            "case {case:?}: expected the landing directory the create supplied, got {user}"
        );

        let listing = emulator
            .call("ListUsers", json!({"ServerId": &server_id}))
            .await;
        assert_eq!(
            listing.status, 200,
            "case {case:?}: expected ListUsers 200, got {} with body {}",
            listing.status, listing.body
        );
        let listed = member_of(&listing.body, "Users").clone();
        let names: Vec<&str> = listed
            .as_array()
            .map(|users| {
                users
                    .iter()
                    .filter_map(|entry| entry.get("UserName").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            names,
            vec![user_name.as_str()],
            "case {case:?}: expected ListUsers to enumerate the created user, got {listed}"
        );

        // 5. Teardown releases the user and then the role it was built on.
        let deleted = emulator
            .call(
                "DeleteUser",
                json!({"ServerId": &server_id, "UserName": &user_name}),
            )
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected DeleteUser 200, got {} with body {}",
            deleted.status, deleted.body
        );
        let gone = emulator
            .call(
                "DescribeUser",
                json!({"ServerId": &server_id, "UserName": &user_name}),
            )
            .await;
        assert!(
            (400..500).contains(&gone.status),
            "case {case:?}: expected DescribeUser to refuse a deleted user with a 4xx, got {} \
             with body {}",
            gone.status,
            gone.body
        );

        let (status, body) = emulator
            .call_query("iam", "DeleteRole", IAM_VERSION, &[("RoleName", role_name)])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteRole 200, got {status}: {body}"
        );
        let (status, body) = emulator
            .call_query("iam", "GetRole", IAM_VERSION, &[("RoleName", role_name)])
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected GetRole 404 for a deleted role, got {status}: {body}"
        );
    }
}
