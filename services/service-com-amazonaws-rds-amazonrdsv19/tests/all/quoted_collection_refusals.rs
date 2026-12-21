// SPDX-License-Identifier: CC0-1.0

//! What a refusal of a request's own COLLECTION states, and when two authentication settings
//! are one setting too many.
//!
//! Every call goes over the wire: the service is mounted on a `MultiServiceRouter` exactly as
//! the production router mounts it, and each request is a real awsQuery form POST carrying
//! the SigV4 credential scope the router keys on. The assertions read the XML the emulator
//! answers with.
//!
//! RULE 1 — a value outside a constraint the MODEL publishes is refused with the
//! constraint report `1 validation error detected: Value '<value>' at '<member>' failed to
//! satisfy constraint: <requirement>`, and the value half is the value the REQUEST carried:
//! for a member whose `@length` bounds a COLLECTION, the collection itself — `[<element>,
//! …]`, with a STRUCTURE element printed over every member its shape declares
//! (`<ShapeName>(<member>=<value>, …)`) and a member the request left unset stated as `null`
//! — rather than a clause carrying no value at all. The rows span what the rule generalises
//! over: the MEMBER and its published bound (`Auth`, `UserAuthConfigList` len 0..200;
//! `AssociatedRoles`, `DBClusterAssociatedRoles` len 0..15; `Tables`, `TableIdentifierList`
//! len 1..100), the OPERATION that carries it (two proxy operations, a cluster create, an
//! integration resynchronisation — the first pair answering the proxy API's generic
//! validation code and the rest the Query API's parameter code), the kind of ELEMENT (a
//! six-member structure, a two-member structure, a bare string), the element COUNT, and
//! whether each element's optional members were SET or left out — which is what decides
//! whether a term states a value or `null` there. Every bound is read off the model
//! (`smithy_query(query="shape", shape="UserAuthConfigList,DBClusterAssociatedRoles,\
//! TableIdentifierList",
//! model_path="services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json")`),
//! and the count a member ACCEPTS is the positive control beside it.
//!
//! (The other end of a bound — `TableIdentifierList`'s minimum of 1 — cannot be reached from
//! this wire at all: an awsQuery form states a list by its members, so a request carrying no
//! member of the list carries no list, which is an absent member rather than an empty one.)
//!
//! RULE 2 — one `Auth` entry maps the proxy to the credentials held in the ONE secret it
//! names, so two entries naming the same secret state the same mapping twice: a combination
//! of parameters the request cannot have, refused `InvalidParameterCombination` with the
//! sentence Amazon RDS states for it, on the create and on the modification that REPLACES a
//! proxy's settings alike, and before anything the request names is resolved. Entries naming
//! DIFFERENT secrets are served, and so are entries naming no secret at all — the
//! authentication they configure carries none to repeat.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    DB_PROXY_STATUS_AVAILABLE, DUPLICATE_AUTH_SECRET_ARNS_MESSAGE, MAX_USER_AUTH_CONFIGS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, text};
use crate::db_proxy_target_groups::create_proxy;
use crate::lifecycle_poll_loops::poll_until;

/// The code the DB proxy operations' own validating front door states a broken constraint
/// under, and the code every other operation of this endpoint states the same class under.
const VALIDATION_ERROR: &str = "ValidationError";
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The code a combination of parameters a request cannot have is refused under.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// How a member the request left UNSET is stated inside a printed structure.
const UNSET: &str = "null";

/// The members a `CreateDBProxy` needs beside the one a row makes invalid.
const PROXY_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/rds-proxy";
const SUBNET_ID: &str = "subnet-0a1b2c3d";
const SECOND_SUBNET_ID: &str = "subnet-0e4f5a6b";

/// The Secrets Manager ARN each `Auth` entry below names, one secret per entry.
const SECRET_ARN: &str = "arn:aws:secretsmanager:us-west-2:000000000000:secret:emu-proxy-secret";

/// The values an `Auth` entry's enumerated members take here: `AuthScheme`'s one published
/// value, and one of `IAMAuthMode`'s and of `ClientPasswordAuthType`'s.
const AUTH_SCHEME: &str = "SECRETS";
const IAM_AUTH: &str = "DISABLED";
const CLIENT_PASSWORD_AUTH_TYPE: &str = "MYSQL_CACHING_SHA2_PASSWORD";

/// `DBClusterAssociatedRoles`'s published maximum (`@length` 0..15) and
/// `TableIdentifierList`'s (`@length` 1..100).
const ASSOCIATED_ROLES_MAX: usize = 15;
const TABLES_MAX: usize = 100;

/// An IAM role ARN of the form a `DBClusterAssociatedRole` entry's `RoleArn` takes.
const CLUSTER_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/emu-cluster-role";

/// One row of the quoted-collection table: a request carrying exactly one collection outside
/// its member's published bound, and the refusal it must answer.
struct Row {
    case: String,
    action: &'static str,
    params: Vec<(String, String)>,
    /// The code the refusal carries, which is a fact of the operation.
    code: &'static str,
    /// The member position the clause names.
    member_path: &'static str,
    /// The collection the clause quotes, as the printed form renders it.
    collection: String,
    /// The requirement the clause states.
    requirement: String,
}

/// The constraint report a refusal of one broken constraint carries.
fn one_validation_error(collection: &str, member_path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{collection}' at '{member_path}' failed to \
         satisfy constraint: {requirement}"
    )
}

/// The requirement clause for a collection longer than its published maximum.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// `terms` as a list renders inside a clause.
fn rendered_list(terms: &[String]) -> String {
    format!("[{}]", terms.join(", "))
}

/// The `Auth` members of one request and the terms a clause renders them as: `count` entries,
/// each naming its own secret, and — where `every_member` — carrying a value at every member
/// `UserAuthConfig` declares rather than only at the two a secrets-based entry needs.
fn auth_entries(count: usize, every_member: bool) -> (Vec<(String, String)>, Vec<String>) {
    let mut params: Vec<(String, String)> = Vec::new();
    let mut terms: Vec<String> = Vec::new();
    for index in 1..=count {
        let secret_arn = format!("{SECRET_ARN}-{index}");
        params.push((
            format!("Auth.member.{index}.AuthScheme"),
            AUTH_SCHEME.to_string(),
        ));
        params.push((format!("Auth.member.{index}.SecretArn"), secret_arn.clone()));
        let (description, user_name, iam_auth, client_password) = if every_member {
            let description = format!("entry {index}");
            let user_name = format!("appuser{index}");
            params.push((
                format!("Auth.member.{index}.Description"),
                description.clone(),
            ));
            params.push((format!("Auth.member.{index}.UserName"), user_name.clone()));
            params.push((format!("Auth.member.{index}.IAMAuth"), IAM_AUTH.to_string()));
            params.push((
                format!("Auth.member.{index}.ClientPasswordAuthType"),
                CLIENT_PASSWORD_AUTH_TYPE.to_string(),
            ));
            (
                description,
                user_name,
                IAM_AUTH.to_string(),
                CLIENT_PASSWORD_AUTH_TYPE.to_string(),
            )
        } else {
            (
                UNSET.to_string(),
                UNSET.to_string(),
                UNSET.to_string(),
                UNSET.to_string(),
            )
        };
        // Every member `UserAuthConfig` declares, in the order the model declares them.
        terms.push(format!(
            "UserAuthConfig(description={description}, userName={user_name}, \
             authScheme={AUTH_SCHEME}, secretArn={secret_arn}, iAMAuth={iam_auth}, \
             clientPasswordAuthType={client_password})"
        ));
    }
    (params, terms)
}

/// The members a `CreateDBProxy` carries beyond its `Auth`, each one the model marks
/// `@required` included — so the only thing a row leaves outside a constraint is its
/// collection.
fn proxy_rest(name: &str) -> Vec<(String, String)> {
    vec![
        ("DBProxyName".to_string(), name.to_string()),
        ("EngineFamily".to_string(), "MYSQL".to_string()),
        ("RoleArn".to_string(), PROXY_ROLE_ARN.to_string()),
        (
            "VpcSubnetIds.member.1".to_string(),
            SUBNET_ID.to_string(),
        ),
        (
            "VpcSubnetIds.member.2".to_string(),
            SECOND_SUBNET_ID.to_string(),
        ),
    ]
}

/// The `AssociatedRoles` members of one request and the terms a clause renders them as:
/// `count` entries, each naming its own IAM role and stating no feature name, which is the
/// member `DBClusterAssociatedRole` declares beside it.
fn associated_roles(count: usize) -> (Vec<(String, String)>, Vec<String>) {
    let mut params: Vec<(String, String)> = Vec::new();
    let mut terms: Vec<String> = Vec::new();
    for index in 1..=count {
        let role_arn = format!("{CLUSTER_ROLE_ARN}-{index}");
        params.push((
            format!("AssociatedRoles.DBClusterAssociatedRole.{index}.RoleArn"),
            role_arn.clone(),
        ));
        terms.push(format!(
            "DBClusterAssociatedRole(roleArn={role_arn}, featureName={UNSET})"
        ));
    }
    (params, terms)
}

/// The `Tables` members of one request and the terms a clause renders them as: `count` table
/// identifiers of the published form (`database.schema.table`), which are bare strings and
/// render as themselves.
fn tables(count: usize) -> (Vec<(String, String)>, Vec<String>) {
    let mut params: Vec<(String, String)> = Vec::new();
    let mut terms: Vec<String> = Vec::new();
    for index in 1..=count {
        let table = format!("sales.public.orders_{index}");
        params.push((format!("Tables.member.{index}"), table.clone()));
        terms.push(table);
    }
    (params, terms)
}

/// The rows of the quoted-collection table.
fn rows() -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();

    // `Auth` one entry past `UserAuthConfigList`'s published maximum, on the create: every
    // entry states only the two members a secrets-based setting needs, so the four it leaves
    // out are what the terms state `null` at.
    let (params, terms) = auth_entries(MAX_USER_AUTH_CONFIGS + 1, false);
    let mut carried = proxy_rest("emu-quoted-auth-create");
    carried.extend(params);
    rows.push(Row {
        case: format!(
            "CreateDBProxy, {} authentication settings, each stating two members",
            MAX_USER_AUTH_CONFIGS + 1
        ),
        action: "CreateDBProxy",
        params: carried,
        code: VALIDATION_ERROR,
        member_path: "auth",
        collection: rendered_list(&terms),
        requirement: at_most(MAX_USER_AUTH_CONFIGS),
    });

    // The same count, with a value at EVERY member each entry declares: the terms state those
    // values where the row above states `null`, so the `null` is the unset member and not
    // fixed text of the clause.
    let (params, terms) = auth_entries(MAX_USER_AUTH_CONFIGS + 1, true);
    let mut carried = proxy_rest("emu-quoted-auth-full");
    carried.extend(params);
    rows.push(Row {
        case: format!(
            "CreateDBProxy, {} authentication settings, each stating every member",
            MAX_USER_AUTH_CONFIGS + 1
        ),
        action: "CreateDBProxy",
        params: carried,
        code: VALIDATION_ERROR,
        member_path: "auth",
        collection: rendered_list(&terms),
        requirement: at_most(MAX_USER_AUTH_CONFIGS),
    });

    // The same member on the modification that REPLACES a proxy's settings: the bound is the
    // member's, so the clause is the same wherever the member is carried.
    let (params, terms) = auth_entries(MAX_USER_AUTH_CONFIGS + 1, false);
    let mut carried = vec![(
        "DBProxyName".to_string(),
        "emu-quoted-auth-modify".to_string(),
    )];
    carried.extend(params);
    rows.push(Row {
        case: format!(
            "ModifyDBProxy, {} authentication settings",
            MAX_USER_AUTH_CONFIGS + 1
        ),
        action: "ModifyDBProxy",
        params: carried,
        code: VALIDATION_ERROR,
        member_path: "auth",
        collection: rendered_list(&terms),
        requirement: at_most(MAX_USER_AUTH_CONFIGS),
    });

    // Another member, another bound, another element shape — and the Query API's published
    // parameter code, because the operation that carries it is not one of the proxy API's.
    let (params, terms) = associated_roles(ASSOCIATED_ROLES_MAX + 1);
    let mut carried = vec![
        (
            "DBClusterIdentifier".to_string(),
            "emu-quoted-roles".to_string(),
        ),
        ("Engine".to_string(), "aurora-mysql".to_string()),
    ];
    carried.extend(params);
    rows.push(Row {
        case: format!(
            "CreateDBCluster, {} associated roles",
            ASSOCIATED_ROLES_MAX + 1
        ),
        action: "CreateDBCluster",
        params: carried,
        code: INVALID_PARAMETER_VALUE,
        member_path: "associatedRoles",
        collection: rendered_list(&terms),
        requirement: at_most(ASSOCIATED_ROLES_MAX),
    });

    // A collection whose elements are bare STRINGS rather than structures: the clause quotes
    // the elements themselves.
    let (params, terms) = tables(TABLES_MAX + 1);
    let mut carried = vec![(
        "IntegrationIdentifier".to_string(),
        "emu-quoted-tables".to_string(),
    )];
    carried.extend(params);
    rows.push(Row {
        case: format!("ResyncIntegration, {} tables", TABLES_MAX + 1),
        action: "ResyncIntegration",
        params: carried,
        code: INVALID_PARAMETER_VALUE,
        member_path: "tables",
        collection: rendered_list(&terms),
        requirement: at_most(TABLES_MAX),
    });

    rows
}

/// RULE 1: the clause quotes the collection the request carried, element for element, under
/// the code the operation answers that class with.
#[tokio::test]
async fn a_broken_collection_bound_quotes_the_collection_the_request_carried() {
    let router = emulator();

    for row in rows() {
        let params: Vec<(&str, &str)> = row
            .params
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let body = expect_error(
            &row.case,
            call(&router, row.action, &params).await,
            400,
            row.code,
        );
        let expected = one_validation_error(&row.collection, row.member_path, &row.requirement);
        let message = text(&body, "Message");
        assert_eq!(
            message, expected,
            "case {:?}: expected {expected:?}, got {message:?}",
            row.case
        );
    }
}

/// RULE 1's positive control: the highest count a bounded member ACCEPTS is not refused for
/// its count at all — the request passes the validator in front of the operation and is
/// answered by the operation behind it, which for this one is the 501 of an operation this
/// emulator has not implemented.
#[tokio::test]
async fn a_collection_at_its_published_maximum_is_not_refused_for_its_count() {
    let router = emulator();

    let (params, _terms) = tables(TABLES_MAX);
    let mut carried = vec![(
        "IntegrationIdentifier".to_string(),
        "emu-accepted-tables".to_string(),
    )];
    carried.extend(params);
    let params: Vec<(&str, &str)> = carried
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let case = format!("ResyncIntegration, {TABLES_MAX} tables");
    let (status, body) = call(&router, "ResyncIntegration", &params).await;
    assert_eq!(
        status, 501,
        "case {case:?}: expected the count the member accepts to reach the operation, got \
         {status} with {body}"
    );
}

/// `CreateDBProxy` carrying `auth` beside the members a create needs.
async fn create_proxy_with_auth(
    router: &MultiServiceRouter,
    name: &str,
    auth: &[(String, String)],
) -> (u16, String) {
    let mut carried = proxy_rest(name);
    carried.extend(auth.iter().cloned());
    let params: Vec<(&str, &str)> = carried
        .iter()
        .map(|(member, value)| (member.as_str(), value.as_str()))
        .collect();
    call(router, "CreateDBProxy", &params).await
}

/// `ModifyDBProxy` replacing `proxy`'s authentication settings with `auth`.
async fn modify_proxy_auth(
    router: &MultiServiceRouter,
    proxy: &str,
    auth: &[(String, String)],
) -> (u16, String) {
    let mut carried = vec![("DBProxyName".to_string(), proxy.to_string())];
    carried.extend(auth.iter().cloned());
    let params: Vec<(&str, &str)> = carried
        .iter()
        .map(|(member, value)| (member.as_str(), value.as_str()))
        .collect();
    call(router, "ModifyDBProxy", &params).await
}

/// The `Auth` members of one request, one entry per `(secret_arn, iam_auth)` pair given — a
/// `None` secret standing for an entry that names no secret at all.
fn auth_naming(secrets: &[Option<&str>]) -> Vec<(String, String)> {
    let mut params: Vec<(String, String)> = Vec::new();
    for (index, secret_arn) in secrets.iter().enumerate() {
        let entry = index + 1;
        match secret_arn {
            Some(secret_arn) => {
                params.push((
                    format!("Auth.member.{entry}.AuthScheme"),
                    AUTH_SCHEME.to_string(),
                ));
                params.push((
                    format!("Auth.member.{entry}.SecretArn"),
                    (*secret_arn).to_string(),
                ));
            }
            None => {
                params.push((
                    format!("Auth.member.{entry}.AuthScheme"),
                    AUTH_SCHEME.to_string(),
                ));
                params.push((format!("Auth.member.{entry}.IAMAuth"), IAM_AUTH.to_string()));
            }
        }
    }
    params
}

/// `DescribeDBProxies` for `proxy`, answered with the status and the body.
async fn describe_proxy(router: &MultiServiceRouter, proxy: &str) -> (u16, String) {
    call(router, "DescribeDBProxies", &[("DBProxyName", proxy)]).await
}

/// RULE 2: authentication settings naming one secret twice are the combination the request
/// cannot have, on the create and on the modification alike — and settings naming different
/// secrets, or no secret at all, are served.
#[tokio::test]
async fn authentication_settings_naming_one_secret_twice_are_refused() {
    let router = emulator();
    let first = format!("{SECRET_ARN}-1");
    let second = format!("{SECRET_ARN}-2");

    // The create: the same secret at two entries, and at a third entry among others — the
    // repeat is what the refusal is about, whichever positions carry it.
    let duplicated: [(&str, Vec<Option<&str>>); 3] = [
        (
            "two entries naming one secret",
            vec![Some(first.as_str()), Some(first.as_str())],
        ),
        (
            "a repeat among entries naming other secrets",
            vec![
                Some(first.as_str()),
                Some(second.as_str()),
                Some(first.as_str()),
            ],
        ),
        (
            "a repeat beside an entry naming no secret",
            vec![None, Some(second.as_str()), Some(second.as_str())],
        ),
    ];
    for (index, (case, secrets)) in duplicated.iter().enumerate() {
        let proxy = format!("emu-duplicate-secret-{index}");
        let body = expect_error(
            case,
            create_proxy_with_auth(&router, &proxy, &auth_naming(secrets)).await,
            400,
            INVALID_PARAMETER_COMBINATION,
        );
        let message = text(&body, "Message");
        assert_eq!(
            message, DUPLICATE_AUTH_SECRET_ARNS_MESSAGE,
            "case {case:?}: expected {DUPLICATE_AUTH_SECRET_ARNS_MESSAGE:?}, got {message:?}"
        );
        // Nothing of the refused create was stored: the proxy it named does not exist.
        let (status, read) = describe_proxy(&router, &proxy).await;
        assert_eq!(
            status, 404,
            "case {case:?}: the refused create must leave no proxy behind, got {status} with \
             {read}"
        );
    }

    // Settings naming DIFFERENT secrets, and settings naming none at all, are served.
    let served: [(&str, Vec<Option<&str>>); 2] = [
        (
            "entries naming different secrets",
            vec![Some(first.as_str()), Some(second.as_str())],
        ),
        ("two entries naming no secret", vec![None, None]),
    ];
    for (index, (case, secrets)) in served.iter().enumerate() {
        let proxy = format!("emu-distinct-secret-{index}");
        expect_ok(
            case,
            create_proxy_with_auth(&router, &proxy, &auth_naming(secrets)).await,
        );
    }

    // The modification that REPLACES a proxy's settings is held to the same rule. The proxy
    // it names is stood up first and waited for by polling the REPORTING call, so the
    // modification acts on a proxy that has reached `available`.
    let proxy = "emu-duplicate-secret-modify";
    create_proxy(&router, proxy, "MYSQL").await;
    poll_until(
        "the proxy a modification replaces the settings of",
        "the proxy to report available",
        || describe_proxy(&router, proxy),
        |status, body| status == 200 && text(body, "Status") == DB_PROXY_STATUS_AVAILABLE,
    )
    .await;
    let body = expect_error(
        "ModifyDBProxy, two entries naming one secret",
        modify_proxy_auth(
            &router,
            proxy,
            &auth_naming(&[Some(first.as_str()), Some(first.as_str())]),
        )
        .await,
        400,
        INVALID_PARAMETER_COMBINATION,
    );
    let message = text(&body, "Message");
    assert_eq!(
        message, DUPLICATE_AUTH_SECRET_ARNS_MESSAGE,
        "case \"ModifyDBProxy, two entries naming one secret\": expected \
         {DUPLICATE_AUTH_SECRET_ARNS_MESSAGE:?}, got {message:?}"
    );
    let replaced = expect_ok(
        "ModifyDBProxy, entries naming different secrets",
        modify_proxy_auth(
            &router,
            proxy,
            &auth_naming(&[Some(first.as_str()), Some(second.as_str())]),
        )
        .await,
    );
    // The accepted modification is read back through the proxy it changed: both secrets are
    // mapped, each once.
    let mapped = crate::db_instances::texts(&replaced, "SecretArn");
    assert_eq!(
        mapped,
        vec![first.clone(), second.clone()],
        "case \"ModifyDBProxy, entries naming different secrets\": expected both secrets \
         mapped once each, got {mapped:?} in {replaced}"
    );
}
