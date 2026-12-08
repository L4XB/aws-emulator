// SPDX-License-Identifier: CC0-1.0

//! What a stored `Principal` naming an IAM entity reads back as once that entity is DELETED.
//!
//! The rule under test: **what a stored `Principal` naming an IAM entity reads back as follows
//! the entity: while the account holds no entity at the ARN the statement was written with, the
//! value the policy reports is that entity's own unique id — a role's `RoleId`, a user's
//! `UserId` — and an entity created again AT THE SAME ARN takes the ARN back.** "If you delete
//! the principal entity, the principal ID in the policy is no longer valid" (IAM User Guide,
//! *Principals*): the unique id names the entity that is gone and nothing else, which is what
//! tells a client reading the document that the grant addresses nobody.
//!
//! The rows differ along what the rule generalises over: which KIND of entity is deleted (a role
//! and a user), the ENTITY'S PATH (the account root and a nested path, which the ARN carries),
//! WHERE the value sits in the element (alone, inside a list beside a value the rule does not
//! touch, and under the complement spelling `NotPrincipal`), and what the same document names
//! BESIDE it (a surviving role, a service principal) — each of which must survive unchanged.
//!
//! Beside the table, two boundaries: the RELINK one — the deleted entity is created again, at
//! the same ARN (where the stored statement reads as the ARN once more) and under another path
//! (another ARN, where the unique id of the entity that is still gone stands) — and the MOVE one,
//! where `UpdateUser` takes the user to another ARN, which is the other way the account comes to
//! hold no entity at the ARN a statement was written with.
//!
//! Every call goes over the awsQuery wire through this crate's shared harness, so what is
//! asserted is what a client on the socket reads back from `GetRole`.

use crate::user_lifecycle::{account_id, call, document_element, element, router};

/// The trust policy a FIXTURE entity carries, which nothing in this suite is about: the
/// account's own root user, the principal every role of the account may be assumed by.
fn fixture_trust() -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"arn:aws:iam::{}:root"}},"Action":"sts:AssumeRole"}}]}}"#,
        account_id()
    )
}

/// The prefix every role's unique id carries, and every user's: IAM's own "unique ID prefixes"
/// (`AROA` for a role, `AIDA` for a user), which is what makes the rewritten value recognisable
/// as a unique id rather than as some other string.
const ROLE_ID_PREFIX: &str = "AROA";
const USER_ID_PREFIX: &str = "AIDA";

/// Which kind of entity a row deletes: the two IAM entities a `Principal` can name by ARN, and
/// the one difference between them is which operation creates and deletes one and which member
/// reports its unique id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entity {
    Role,
    User,
}

impl Entity {
    /// The prefix the unique id of an entity of this kind carries.
    fn id_prefix(self) -> &'static str {
        match self {
            Self::Role => ROLE_ID_PREFIX,
            Self::User => USER_ID_PREFIX,
        }
    }
}

/// One entity of this account, created through IAM's own operations: its ARN and its unique id.
async fn given_entity(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    entity: Entity,
    name: &str,
    path: &str,
) -> (String, String) {
    let (action, id_member, params) = match entity {
        Entity::Role => (
            "CreateRole",
            "RoleId",
            vec![
                ("RoleName", name.to_string()),
                ("Path", path.to_string()),
                ("AssumeRolePolicyDocument", fixture_trust()),
            ],
        ),
        Entity::User => (
            "CreateUser",
            "UserId",
            vec![
                ("UserName", name.to_string()),
                ("Path", path.to_string()),
            ],
        ),
    };
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let (status, body) = call(router, action, &borrowed).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status}: {body}"
    );
    (element(&body, "Arn"), element(&body, id_member))
}

/// Delete the entity `name` names, asserted served.
async fn delete_entity(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    entity: Entity,
    name: &str,
) {
    let (action, member) = match entity {
        Entity::Role => ("DeleteRole", "RoleName"),
        Entity::User => ("DeleteUser", "UserName"),
    };
    let (status, body) = call(router, action, &[(member, name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status}: {body}"
    );
}

/// The trust policy `GetRole` reports for the role `name` names, percent-decoded back to the
/// plain JSON text a client reads.
async fn trust_policy_of(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    name: &str,
) -> String {
    let (status, body) = call(router, "GetRole", &[("RoleName", name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetRole must succeed, got {status}: {body}"
    );
    document_element(&body, "AssumeRolePolicyDocument")
}

/// One row: the entity whose deletion is observed, and the trust policy the HOLDER role carries,
/// written as a function of the deleted entity's ARN so the row states the shape and not the
/// values.
struct Row {
    case: &'static str,
    /// Which kind of entity the row deletes.
    entity: Entity,
    /// The path the deleted entity is created under.
    path: &'static str,
    /// The holder role's trust policy, given the deleted entity's ARN.
    trust: fn(&str) -> String,
    /// The text the document must still carry, beside the unique id: what the rule does not
    /// touch.
    survives: &'static [&'static str],
}

/// The table: every form a stored `Principal` value takes, over both entity kinds.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a role named alone under Principal.AWS",
            entity: Entity::Role,
            path: "/",
            trust: |arn| {
                format!(
                    r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{arn}"}},"Action":"sts:AssumeRole"}}]}}"#
                )
            },
            survives: &["sts:AssumeRole", "Allow"],
        },
        Row {
            case: "a role under a nested path, whose ARN carries that path",
            entity: Entity::Role,
            path: "/sim/behav/",
            trust: |arn| {
                format!(
                    r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{arn}"}},"Action":"sts:AssumeRole"}}]}}"#
                )
            },
            survives: &["sts:AssumeRole"],
        },
        Row {
            case: "a role inside a list beside the account root, which survives",
            entity: Entity::Role,
            path: "/",
            trust: |arn| {
                format!(
                    r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":["{arn}","arn:aws:iam::{}:root"]}},"Action":"sts:AssumeRole"}}]}}"#,
                    account_id()
                )
            },
            survives: &["root"],
        },
        Row {
            case: "a role under the complement spelling NotPrincipal",
            entity: Entity::Role,
            path: "/",
            trust: |arn| {
                format!(
                    r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Deny","NotPrincipal":{{"AWS":"{arn}"}},"Action":"sts:AssumeRole"}}]}}"#
                )
            },
            survives: &["NotPrincipal", "Deny"],
        },
        Row {
            case: "a role beside a service principal, which the rewrite does not touch",
            entity: Entity::Role,
            path: "/",
            trust: |arn| {
                format!(
                    r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{arn}","Service":"ec2.amazonaws.com"}},"Action":"sts:AssumeRole"}}]}}"#
                )
            },
            survives: &["ec2.amazonaws.com"],
        },
        Row {
            case: "a user named alone under Principal.AWS",
            entity: Entity::User,
            path: "/",
            trust: |arn| {
                format!(
                    r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{arn}"}},"Action":"sts:AssumeRole"}}]}}"#
                )
            },
            survives: &["sts:AssumeRole"],
        },
        Row {
            case: "a user under a nested path, inside a list beside a surviving user",
            entity: Entity::User,
            path: "/sim/people/",
            trust: |arn| {
                format!(
                    r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":["{arn}","arn:aws:iam::{}:user/kept-by-the-rewrite"]}},"Action":"sts:AssumeRole"}}]}}"#,
                    account_id()
                )
            },
            survives: &["user/kept-by-the-rewrite"],
        },
    ]
}

/// RULE: while the account holds no entity at the ARN a stored `Principal` was written with,
/// that value reads back as the deleted entity's own unique id, wherever it sits in the element
/// and whichever kind of entity it is, leaving every other value of the document as it was.
#[tokio::test]
async fn a_deleted_entitys_principal_reads_back_as_its_unique_id() {
    for (index, row) in rows().into_iter().enumerate() {
        let router = router();
        let case = row.case;
        let subject = format!("subject-{index}");
        let holder = format!("holder-{index}");
        // The list rows name a second principal the rewrite must not touch, and a `Principal`
        // may only name entities the account holds, so the survivor is created first.
        let (_, _) = given_entity(&router, case, Entity::User, "kept-by-the-rewrite", "/").await;
        let (subject_arn, subject_id) =
            given_entity(&router, case, row.entity, &subject, row.path).await;
        assert!(
            subject_id.starts_with(row.entity.id_prefix()),
            "case {case:?}: the entity's unique id must carry its own prefix, got \
             {subject_id:?}"
        );
        let (status, body) = call(
            &router,
            "CreateRole",
            &[
                ("RoleName", holder.as_str()),
                ("AssumeRolePolicyDocument", (row.trust)(&subject_arn).as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the holder role must be created, got {status}: {body}"
        );

        // Before the delete the stored document names the entity by ARN, which is what the
        // rewrite below is a change from.
        let before = trust_policy_of(&router, case, &holder).await;
        assert!(
            before.contains(&subject_arn),
            "case {case:?}: the stored document must name the entity by ARN before the \
             delete, got {before:?}"
        );

        delete_entity(&router, case, row.entity, &subject).await;

        let after = trust_policy_of(&router, case, &holder).await;
        assert!(
            after.contains(&subject_id),
            "case {case:?}: expected the document to name the unique id {subject_id:?}, got \
             {after:?}"
        );
        assert!(
            !after.contains(&subject_arn),
            "case {case:?}: expected the deleted entity's ARN {subject_arn:?} to be gone from \
             the document, got {after:?}"
        );
        for kept in row.survives {
            assert!(
                after.contains(kept),
                "case {case:?}: expected {kept:?} to survive the rewrite, got {after:?}"
            );
        }
    }
}

/// RULE (the other direction): an entity created again AT THE SAME ARN takes the ARN back, so
/// the stored statement reads as it was written — the value a policy reports for an entity ARN
/// follows whether the account holds an entity there, and nothing else.
#[tokio::test]
async fn an_entity_created_again_at_the_same_arn_relinks_the_stored_principal() {
    // Both entity kinds, and both the SAME path (the ARN is the same, so the principal
    // relinks) and ANOTHER path (a different ARN, so the stored unique id stands).
    for entity in [Entity::Role, Entity::User] {
        for (case, recreated_path, relinks) in [
            ("recreated at the same ARN", "/", true),
            ("recreated under another path, a different ARN", "/moved/", false),
        ] {
            let router = router();
            let case = format!("a {entity:?} {case}");
            let subject = "reused-name";
            let holder = "holder";
            let (subject_arn, first_id) = given_entity(&router, &case, entity, subject, "/").await;
            let trust = format!(
                r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{subject_arn}"}},"Action":"sts:AssumeRole"}}]}}"#
            );
            let (status, body) = call(
                &router,
                "CreateRole",
                &[
                    ("RoleName", holder),
                    ("AssumeRolePolicyDocument", trust.as_str()),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the holder role must be created, got {status}: {body}"
            );
            delete_entity(&router, &case, entity, subject).await;
            // While the account holds no entity there, the unique id is what the policy reads
            // back as — the rule the table above pins.
            let while_gone = trust_policy_of(&router, &case, holder).await;
            assert!(
                while_gone.contains(&first_id),
                "case {case:?}: expected the unique id {first_id:?} while the entity is gone, \
                 got {while_gone:?}"
            );

            let (recreated_arn, second_id) =
                given_entity(&router, &case, entity, subject, recreated_path).await;
            assert_ne!(
                second_id, first_id,
                "case {case:?}: an entity created again carries a NEW unique id, got \
                 {second_id:?}"
            );
            let document = trust_policy_of(&router, &case, holder).await;
            if relinks {
                assert_eq!(
                    recreated_arn, subject_arn,
                    "case {case:?}: the recreated entity must sit at the same ARN, got \
                     {recreated_arn:?}"
                );
                assert!(
                    document.contains(&subject_arn) && !document.contains(&first_id),
                    "case {case:?}: expected the document to name the ARN {subject_arn:?} again \
                     and not the unique id {first_id:?}, got {document:?}"
                );
            } else {
                assert_ne!(
                    recreated_arn, subject_arn,
                    "case {case:?}: an entity under another path carries another ARN, got \
                     {recreated_arn:?}"
                );
                assert!(
                    document.contains(&first_id) && !document.contains(&subject_arn),
                    "case {case:?}: an entity at ANOTHER ARN leaves the stored unique id \
                     {first_id:?} standing, got {document:?}"
                );
            }
        }
    }
}

/// RULE (the same one, reached the other way): `UpdateUser` "updates the name and/or the path of
/// the specified IAM user" and "the user's unique identifier remains the same", so a move leaves
/// the account holding no entity at the ARN the statement was written with — the stored
/// `Principal` reads back as the user's unique id — and a move BACK to that ARN relinks it.
#[tokio::test]
async fn moving_a_user_to_another_arn_reads_the_stored_principal_back_as_its_unique_id() {
    // The rows differ along what the move changes: the NAME alone, the PATH alone, and both at
    // once — each of which rebuilds the ARN, which is what the rule turns on.
    let rows: [(&str, Option<&str>, Option<&str>); 3] = [
        ("the name alone", Some("moved-name"), None),
        ("the path alone", None, Some("/moved/")),
        ("the name and the path", Some("moved-both"), Some("/moved/too/")),
    ];
    for (index, (case, new_name, new_path)) in rows.into_iter().enumerate() {
        let router = router();
        let subject = format!("mover-{index}");
        let holder = format!("holder-{index}");
        let (subject_arn, subject_id) =
            given_entity(&router, case, Entity::User, &subject, "/").await;
        let trust = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{subject_arn}"}},"Action":"sts:AssumeRole"}}]}}"#
        );
        let (status, body) = call(
            &router,
            "CreateRole",
            &[
                ("RoleName", holder.as_str()),
                ("AssumeRolePolicyDocument", trust.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the holder role must be created, got {status}: {body}"
        );

        let mut moved: Vec<(&str, &str)> = vec![("UserName", subject.as_str())];
        if let Some(new_name) = new_name {
            moved.push(("NewUserName", new_name));
        }
        if let Some(new_path) = new_path {
            moved.push(("NewPath", new_path));
        }
        let (status, body) = call(&router, "UpdateUser", &moved).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateUser must succeed, got {status}: {body}"
        );

        let after = trust_policy_of(&router, case, &holder).await;
        assert!(
            after.contains(&subject_id) && !after.contains(&subject_arn),
            "case {case:?}: expected the document to name the user's unique id {subject_id:?} \
             once it moved off {subject_arn:?}, got {after:?}"
        );

        // And the move BACK: the account holds the user at that ARN again, so the statement
        // reads as the ARN it was written with.
        let moved_name = new_name.unwrap_or(subject.as_str());
        let mut back: Vec<(&str, &str)> = vec![
            ("UserName", moved_name),
            ("NewUserName", subject.as_str()),
        ];
        if new_path.is_some() {
            back.push(("NewPath", "/"));
        }
        let (status, body) = call(&router, "UpdateUser", &back).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the move back must succeed, got {status}: {body}"
        );
        let relinked = trust_policy_of(&router, case, &holder).await;
        assert!(
            relinked.contains(&subject_arn) && !relinked.contains(&subject_id),
            "case {case:?}: expected the document to name {subject_arn:?} again once the user \
             moved back, got {relinked:?}"
        );
    }
}
