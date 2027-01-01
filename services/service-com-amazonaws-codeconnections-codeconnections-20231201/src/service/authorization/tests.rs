// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the caller of a request to this service perform the action it asks for,
//! decided end to end: real roles carrying real inline policies, a real `sts:AssumeRole`
//! session, and real connections, hosts and repository links — three services on ONE shared
//! engine, as the router mounts them.
//!
//! THE RULE UNDER TEST: every request to this service is authorized against the
//! identity-based policies in force on the principal its credential speaks for, BEFORE the
//! operation runs, against the action `codeconnections:<OperationName>` and the resource the
//! request addresses, and with the condition context that request carries — this service's
//! own `codeconnections:ProviderType` for a request that names a provider, and
//! `aws:ResourceTag/<key>` for the tags the addressed resource holds. A request no readable
//! statement allows is refused with HTTP 403 `AccessDeniedException` naming the principal,
//! the action and that resource, and the call performs nothing: nothing is created, nothing
//! is changed and nothing of the addressed resource is reported.
//!
//! The rows span what the rule generalises over: which OPERATION is called (create, read,
//! list, tag), which RESOURCE it addresses (a connection ARN, a host ARN, a repository-link
//! ARN, or the account's resources for a call that addresses none), which CONDITION KEY the
//! grant is written against (a provider type, a resource tag, none at all), and whether the
//! request satisfies it.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::{ACTION_PREFIX, PROVIDER_TYPE_KEY};

/// The Region every request here is signed for, so each ARN a refusal names carries it.
const REGION: &str = "eu-west-1";

/// The access-key id standing for the account's own published credential: neither STS nor
/// IAM holds a record for it, so it resolves to the account's ambient identity, which holds
/// no IAM policies. Every fixture is made with it.
const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

/// The wire code and status an authorization refusal carries.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The status a connection is minted in, which a widened grant must read back
/// (`state::CONNECTION_STATUS_ON_CREATE`).
const PENDING: &str = "PENDING";

/// A principal a call is signed as: the access key id it presents, and the ARN a refusal must
/// blame it by — what `sts:AssumeRole` reported for that session.
#[derive(Debug)]
struct Principal {
    access_key_id: String,
    arn: String,
}

/// This service beside the IAM and token services its callers are made with, all on ONE
/// shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Nothing here signs: the `Authorization` header carries only the credential scope,
        // which is where a service reads the caller's access key id and Region from.
        router.set_request_authentication(false);
        router.register_service(crate::service::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            ::service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One operation of this service, signed with `access_key_id` in the credential scope.
    async fn call_as(&self, access_key_id: &str, operation: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header(
                "x-amz-target",
                format!("CodeConnections_20231201.{operation}"),
            )
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20261229/{REGION}/\
                     {ACTION_PREFIX}/aws4_request, SignedHeaders=content-type;host;x-amz-target, \
                     Signature=0123456789abcdef"
                ),
            )
            .body(::bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One operation made with the account's own credential, which must be served.
    async fn call_ok(&self, operation: &str, body: Value) -> Value {
        let (status, answered) = self.call_as(ACCOUNT_KEY, operation, body).await;
        assert_eq!(
            status, 200,
            "setup {operation}: the call must succeed, answered {status} {answered}"
        );
        answered
    }

    /// One awsQuery call to IAM or the token service, made with the account's own credential,
    /// which must be served. The body is form-encoded through the one URL encoder this crate
    /// already depends on, so nothing here spells percent-encoding itself.
    async fn query(
        &self,
        signing_name: &str,
        version: &str,
        action: &str,
        params: &[(&str, String)],
    ) -> String {
        let mut form = ::url::form_urlencoded::Serializer::new(String::new());
        form.append_pair("Action", action);
        form.append_pair("Version", version);
        for (name, value) in params {
            form.append_pair(name, value);
        }
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20261229/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=content-type;host, Signature=0123456789abcdef"
                ),
            )
            .body(::bytes::Bytes::from(form.finish()))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(&response.into_body()).to_string();
        assert_eq!(
            status, 200,
            "setup {action}: the call must succeed, answered {status} {text}"
        );
        text
    }
}

/// The text of the first non-empty `<name>` element of an awsQuery answer, read with the XML
/// reader rather than by cutting the document up here.
fn xml_element(document: &str, name: &str) -> Option<String> {
    let mut reader = ::quick_xml::Reader::from_str(document);
    let mut inside = false;
    let mut text = String::new();
    loop {
        match reader
            .read_event()
            .unwrap_or_else(|error| panic!("the answer must be well-formed XML: {error}"))
        {
            ::quick_xml::events::Event::Start(start) => {
                inside = start.name().as_ref() == name.as_bytes();
                text.clear();
            }
            ::quick_xml::events::Event::Text(chunk) if inside => {
                text.push_str(&chunk.xml10_content().unwrap_or_default());
            }
            ::quick_xml::events::Event::End(end) => {
                if end.name().as_ref() == name.as_bytes() && !text.is_empty() {
                    return Some(text);
                }
                inside = false;
                text.clear();
            }
            ::quick_xml::events::Event::Eof => return None,
            _ => {}
        }
    }
}

/// The wire error code of a refusal.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The message of a refusal, under either casing this protocol's envelopes use.
fn error_message(body: &Value) -> String {
    body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// Every resource of this service in the account and Region the calls are signed for — the
/// ARN IAM evaluates a request that addresses no single resource against.
fn account_resources() -> String {
    format!(
        "arn:aws:{ACTION_PREFIX}:{REGION}:{}:*",
        ::engine::emulator_account_id()
    )
}

/// A policy document with one statement: `effect` on `action` over `resource`, under
/// `condition` where a row carries one.
fn statement(effect: &str, action: &str, resource: &str, condition: Option<Value>) -> String {
    let mut only = json!({"Effect": effect, "Action": action, "Resource": resource});
    if let Some(condition) = condition {
        only["Condition"] = condition;
    }
    json!({"Version": "2012-10-17", "Statement": [only]}).to_string()
}

/// The sentence AWS refuses a request no identity-based policy allows with: fixed text,
/// with the principal, the action and the resource taken from the request and the account's
/// own state.
fn no_policy_allows(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

/// Create the role `role_name` carrying `policy` as its one inline policy, assume it, and
/// answer the session's access key id beside the principal ARN a refusal must name.
async fn assumed_role(aws: &Emulator, role_name: &str, policy: &str) -> Principal {
    let account = ::engine::emulator_account_id();
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{account}:root")},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    aws.query(
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    put_role_policy(aws, role_name, policy).await;
    let session = aws
        .query(
            "sts",
            "2011-06-15",
            "AssumeRole",
            &[
                (
                    "RoleArn",
                    format!("arn:aws:iam::{account}:role/{role_name}"),
                ),
                ("RoleSessionName", format!("{role_name}-session")),
            ],
        )
        .await;
    Principal {
        access_key_id: xml_element(&session, "AccessKeyId")
            .expect("the session carries an access key id"),
        arn: xml_element(&session, "Arn").expect("the session carries its principal ARN"),
    }
}

/// Put (or replace) the one inline policy of `role_name`, which is what widening a grant
/// does: the next request is judged on the new document.
async fn put_role_policy(aws: &Emulator, role_name: &str, policy: &str) {
    aws.query(
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", format!("{role_name}-inline")),
            ("PolicyDocument", policy.to_string()),
        ],
    )
    .await;
}

/// Create a connection with the account's own credential and answer its ARN.
async fn create_connection(aws: &Emulator, name: &str, provider: &str) -> String {
    let created = aws
        .call_ok(
            "CreateConnection",
            json!({ "ConnectionName": name, "ProviderType": provider }),
        )
        .await;
    created["ConnectionArn"]
        .as_str()
        .expect("a created connection carries its ARN")
        .to_string()
}

/// RULE (this service's own condition key): a grant scoped by
/// `codeconnections:ProviderType` admits exactly the providers it names — the create that
/// states one of them is served, and a create that states any other is refused 403
/// `AccessDeniedException` naming the account's resources, with nothing created. Widening
/// the condition admits the provider it was widened to, on the very next request.
///
/// The rows differ along the value the request states for the key, which is what the rule
/// generalises over: one provider inside the grant and three outside it, from the enum
/// `smithy_query(query="shape", shape="ProviderType")` lists.
#[tokio::test]
async fn a_provider_type_condition_admits_only_the_providers_it_names() {
    let aws = Emulator::new();
    let granted = "Bitbucket";
    let role = assumed_role(
        &aws,
        "provider-scope",
        &statement(
            "Allow",
            &format!("{ACTION_PREFIX}:CreateConnection"),
            "*",
            Some(json!({ "StringEquals": { PROVIDER_TYPE_KEY: [granted] } })),
        ),
    )
    .await;
    let action = format!("{ACTION_PREFIX}:CreateConnection");

    // (case, the provider the create states, whether the condition admits it)
    let rows: &[(&str, &str, bool)] = &[
        ("the provider the condition names", granted, true),
        ("another provider", "GitHub", false),
        ("a third provider", "GitLab", false),
        ("a provider of another vendor", "AzureDevOps", false),
    ];
    for (case, provider, admitted) in rows {
        let name = format!("scoped-{provider}");
        let (status, body) = aws
            .call_as(
                &role.access_key_id,
                "CreateConnection",
                json!({ "ConnectionName": name, "ProviderType": provider }),
            )
            .await;
        if *admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: the create inside the condition must be served, answered \
                 {status} {body}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body).as_str()),
            (ACCESS_DENIED_STATUS, ACCESS_DENIED),
            "case {case:?}: expected the IAM refusal, answered {status} {body}"
        );
        assert_eq!(
            error_message(&body),
            no_policy_allows(&role.arn, &action, &account_resources()),
            "case {case:?}: expected IAM's sentence, answered {body}"
        );
        // Nothing was created: the refused name is in no listing of that provider's
        // connections, read with the account's own credential.
        let listed = aws
            .call_ok(
                "ListConnections",
                json!({ "ProviderTypeFilter": provider, "MaxResults": 100 }),
            )
            .await;
        let names: Vec<&str> = listed["Connections"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row["ConnectionName"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            !names.contains(&name.as_str()),
            "case {case:?}: the refused create left a connection behind, listed {names:?}"
        );
    }

    // Widened to a second provider, the same create is served and the connection reads back
    // in the status a new connection is minted in.
    put_role_policy(
        &aws,
        "provider-scope",
        &statement(
            "Allow",
            &action,
            "*",
            Some(json!({ "StringEquals": { PROVIDER_TYPE_KEY: [granted, "GitHub"] } })),
        ),
    )
    .await;
    let (status, created) = aws
        .call_as(
            &role.access_key_id,
            "CreateConnection",
            json!({ "ConnectionName": "scoped-widened", "ProviderType": "GitHub" }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the widened condition\": the create must be served, answered {status} {created}"
    );
    let arn = created["ConnectionArn"]
        .as_str()
        .expect("the widened create carries a connection ARN");
    let read = aws.call_ok("GetConnection", json!({ "ConnectionArn": arn })).await;
    assert_eq!(
        (
            read["Connection"]["ProviderType"].as_str(),
            read["Connection"]["ConnectionStatus"].as_str()
        ),
        (Some("GitHub"), Some(PENDING)),
        "case \"the widened condition\": expected the created connection to read back, got \
         {read}"
    );
}

/// RULE (the global tag condition key): a grant conditioned on `aws:ResourceTag/<key>` is
/// decided with the tags of the resource the request ADDRESSES, so the same role reads the
/// connection carrying the tag and is refused the one without it — refused 403
/// `AccessDeniedException` naming THAT connection's ARN, with the connection left untouched
/// — and tagging the second connection admits it on the next request.
#[tokio::test]
async fn a_resource_tag_condition_admits_only_the_resources_carrying_the_tag() {
    let aws = Emulator::new();
    let key = "sim2real-reader";
    let value = "granted";
    let tagged = create_connection(&aws, "tag-scope-tagged", "GitLab").await;
    let untagged = create_connection(&aws, "tag-scope-untagged", "GitLab").await;
    aws.call_ok(
        "TagResource",
        json!({ "ResourceArn": tagged, "Tags": [{ "Key": key, "Value": value }] }),
    )
    .await;

    let action = format!("{ACTION_PREFIX}:GetConnection");
    let role = assumed_role(
        &aws,
        "tag-scope",
        &statement(
            "Allow",
            &action,
            &format!(
                "arn:aws:{ACTION_PREFIX}:{REGION}:{}:connection/*",
                ::engine::emulator_account_id()
            ),
            Some(json!({ "StringEquals": { format!("aws:ResourceTag/{key}"): value } })),
        ),
    )
    .await;

    let (status, read) = aws
        .call_as(
            &role.access_key_id,
            "GetConnection",
            json!({ "ConnectionArn": tagged }),
        )
        .await;
    assert_eq!(
        (status, read["Connection"]["ConnectionName"].as_str()),
        (200, Some("tag-scope-tagged")),
        "case \"the connection carrying the tag\": the read must be served, answered {status} \
         {read}"
    );

    let (status, refused) = aws
        .call_as(
            &role.access_key_id,
            "GetConnection",
            json!({ "ConnectionArn": untagged }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "case \"the connection without the tag\": expected the IAM refusal, answered {status} \
         {refused}"
    );
    assert_eq!(
        error_message(&refused),
        no_policy_allows(&role.arn, &action, &untagged),
        "case \"the connection without the tag\": expected IAM's sentence naming that \
         connection, answered {refused}"
    );
    // The refused read changed nothing: the connection still carries no tag at all.
    let tags = aws
        .call_ok("ListTagsForResource", json!({ "ResourceArn": untagged }))
        .await;
    assert_eq!(
        tags["Tags"].as_array().map(Vec::len),
        Some(0),
        "case \"the connection without the tag\": the refused read must leave it untouched, \
         answered {tags}"
    );

    // Tagged through the API, the very same role reads it.
    aws.call_ok(
        "TagResource",
        json!({ "ResourceArn": untagged, "Tags": [{ "Key": key, "Value": value }] }),
    )
    .await;
    let (status, read) = aws
        .call_as(
            &role.access_key_id,
            "GetConnection",
            json!({ "ConnectionArn": untagged }),
        )
        .await;
    assert_eq!(
        (status, read["Connection"]["ConnectionName"].as_str()),
        (200, Some("tag-scope-untagged")),
        "case \"the connection once tagged\": the read must be served, answered {status} {read}"
    );
}

/// RULE (the whole surface): every operation of this service is judged on
/// `codeconnections:<OperationName>` against the resource the request addresses — the ARN its
/// input names, or the account's resources for a call that addresses none — so a role holding
/// one narrow grant is refused every other action, each refusal naming that action and that
/// resource, while a role holding the namespace's actions over every resource is served.
///
/// The rows differ along the operation, the resource KIND it addresses (a connection, a host,
/// a repository link, the account's resources) and whether it reads, writes or lists.
#[tokio::test]
async fn every_operation_is_judged_on_its_own_action_and_resource() {
    let aws = Emulator::new();
    let connection = create_connection(&aws, "surface-probe", "GitHub").await;
    let host = aws
        .call_ok(
            "CreateHost",
            json!({
                "Name": "surface-host",
                "ProviderType": "GitHubEnterpriseServer",
                "ProviderEndpoint": "https://ghe.example.com",
            }),
        )
        .await["HostArn"]
        .as_str()
        .expect("a created host carries its ARN")
        .to_string();
    let link = aws
        .call_ok(
            "CreateRepositoryLink",
            json!({
                "ConnectionArn": connection,
                "OwnerId": "owner",
                "RepositoryName": "repository",
            }),
        )
        .await["RepositoryLinkInfo"]["RepositoryLinkId"]
        .as_str()
        .expect("a created link carries its id")
        .to_string();
    let link_arn = format!(
        "arn:aws:{ACTION_PREFIX}:{REGION}:{}:repository-link/{link}",
        ::engine::emulator_account_id()
    );

    // (case, the operation, its request, the resource the refusal must name)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a connection-addressed read",
            "GetConnection",
            json!({ "ConnectionArn": connection }),
            connection.clone(),
        ),
        (
            "a connection-addressed write",
            "DeleteConnection",
            json!({ "ConnectionArn": connection }),
            connection.clone(),
        ),
        (
            "a host-addressed read",
            "GetHost",
            json!({ "HostArn": host }),
            host.clone(),
        ),
        (
            "a repository-link-addressed read",
            "GetRepositoryLink",
            json!({ "RepositoryLinkId": link }),
            link_arn.clone(),
        ),
        (
            "a tagging call, addressed by resource ARN",
            "TagResource",
            json!({ "ResourceArn": connection, "Tags": [{ "Key": "k", "Value": "v" }] }),
            connection.clone(),
        ),
        (
            "a listing, which addresses no single resource",
            "ListHosts",
            json!({ "MaxResults": 100 }),
            account_resources(),
        ),
        (
            "a create, whose resource has no ARN yet",
            "CreateHost",
            json!({
                "Name": "surface-refused",
                "ProviderType": "GitLabSelfManaged",
                "ProviderEndpoint": "https://gitlab.example.com",
            }),
            account_resources(),
        ),
        (
            "a sync-configuration read, addressed by its pair",
            "GetSyncConfiguration",
            json!({ "SyncType": "CFN_STACK_SYNC", "ResourceName": "stack" }),
            account_resources(),
        ),
    ];

    // One narrow grant: a listing of connections over every resource, and nothing else.
    let narrow = assumed_role(
        &aws,
        "narrow-grant",
        &statement(
            "Allow",
            &format!("{ACTION_PREFIX}:ListConnections"),
            "*",
            None,
        ),
    )
    .await;
    for (case, operation, request, resource) in &rows {
        let (status, body) = aws
            .call_as(&narrow.access_key_id, operation, request.clone())
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (ACCESS_DENIED_STATUS, ACCESS_DENIED),
            "case {case:?}: expected the IAM refusal of {operation}, answered {status} {body}"
        );
        assert_eq!(
            error_message(&body),
            no_policy_allows(
                &narrow.arn,
                &format!("{ACTION_PREFIX}:{operation}"),
                resource
            ),
            "case {case:?}: expected IAM's sentence for {operation}, answered {body}"
        );
    }
    // The one action that grant DOES name is served, so the refusals above are about the
    // action and the resource rather than about the session.
    let (status, listed) = aws
        .call_as(
            &narrow.access_key_id,
            "ListConnections",
            json!({ "MaxResults": 100 }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the action the grant names\": the listing must be served, answered {status} \
         {listed}"
    );

    // The namespace's actions over every resource: each row is served instead.
    let broad = assumed_role(
        &aws,
        "broad-grant",
        &statement("Allow", &format!("{ACTION_PREFIX}:*"), "*", None),
    )
    .await;
    for (case, operation, request, _) in &rows {
        let (status, body) = aws
            .call_as(&broad.access_key_id, operation, request.clone())
            .await;
        assert_ne!(
            (status, error_code(&body).as_str()),
            (ACCESS_DENIED_STATUS, ACCESS_DENIED),
            "case {case:?}: a grant of every action of this namespace must not be refused \
             {operation}, answered {status} {body}"
        );
    }
}

/// RULE (the two ends the grant table cannot state): an explicit `Deny` about the request
/// refuses it however broad the `Allow` beside it, and the account's own published
/// credential — which holds no IAM policies at all — is bounded by none of this.
#[tokio::test]
async fn an_explicit_deny_refuses_and_the_accounts_own_credential_is_unbounded() {
    let aws = Emulator::new();
    let connection = create_connection(&aws, "deny-probe", "GitHub").await;
    let action = format!("{ACTION_PREFIX}:GetConnection");
    let denied = json!({
        "Version": "2012-10-17",
        "Statement": [
            {"Effect": "Allow", "Action": format!("{ACTION_PREFIX}:*"), "Resource": "*"},
            {"Effect": "Deny", "Action": action, "Resource": connection},
        ],
    })
    .to_string();
    let role = assumed_role(&aws, "explicit-deny", &denied).await;

    let (status, refused) = aws
        .call_as(
            &role.access_key_id,
            "GetConnection",
            json!({ "ConnectionArn": connection }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "case \"an explicit deny\": expected the IAM refusal, answered {status} {refused}"
    );
    assert_eq!(
        error_message(&refused),
        format!(
            "User: {} is not authorized to perform: {action} on resource: {connection} with an \
             explicit deny in an identity-based policy",
            role.arn
        ),
        "case \"an explicit deny\": expected the sentence naming that rule, answered {refused}"
    );
    // The same role still reaches an action the deny is not about.
    let (status, listed) = aws
        .call_as(
            &role.access_key_id,
            "ListConnections",
            json!({ "MaxResults": 100 }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"an action the deny is not about\": the listing must be served, answered \
         {status} {listed}"
    );
    // And the account's own credential, which no identity-based policy bounds, is served.
    let read = aws
        .call_ok("GetConnection", json!({ "ConnectionArn": connection }))
        .await;
    assert_eq!(
        read["Connection"]["ConnectionName"].as_str(),
        Some("deny-probe"),
        "case \"the account's own credential\": the read must be served, answered {read}"
    );
}
