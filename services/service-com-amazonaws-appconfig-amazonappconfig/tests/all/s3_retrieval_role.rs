// SPDX-License-Identifier: CC0-1.0

//! The read AppConfig makes at an `s3://` configuration source THROUGH the configuration
//! profile's retrieval role, driven end to end with Amazon S3, IAM and the key service mounted
//! beside AppConfig on one engine.
//!
//! RULE: `RetrievalRoleArn` is "the ARN of an IAM role with permission to access the
//! configuration at the specified LocationUri" (`smithy_query(query="doc",
//! shape="CreateConfigurationProfileRequest", member="RetrievalRoleArn")`), so a profile on an
//! Amazon S3 object is REACHED through that role before it is recorded and the version a
//! deployment names is read through it before anything is deployed. Three things follow, and this
//! suite states each over a table:
//!
//! * a create is refused when the permissions in force on the retrieval role withhold a read that
//!   reaches the object — the bucket read (`s3:GetBucketLocation`) and the object's own metadata
//!   read (`s3:GetObject`) — and each refusal carries the answer Amazon S3 gave that call;
//! * a create is refused when the object carries no version id at all, because the configuration
//!   version a deployment of such a profile names IS that object's `VersionId` ("for all other
//!   configurations, you must specify the version number", `smithy_query(query="doc",
//!   shape="StartDeploymentRequest", member="ConfigurationVersion")`);
//! * a deployment is refused when those permissions withhold the read of the named object version
//!   (`s3:GetObjectVersion`), and when that version is sealed by a CUSTOMER MANAGED key while the
//!   request names no `KmsKeyIdentifier` — the gate a hosted configuration version sealed by one
//!   already passes, applied to the store the configuration lives in.
//!
//! Every role is created with IAM's own `CreateRole` and `PutRolePolicy`, every bucket and object
//! written through Amazon S3's own wire, and every key made with the key service's own
//! `CreateKey`: the operations a client uses, so nothing here reaches into another service's
//! store.
//!
//! The rows differ along what each rule generalises over: which read a role's policy withholds and
//! how (no statement at all, a statement scoped to another bucket, an explicit deny, a role this
//! account's IAM holds nothing under), the bucket's versioning state and whether the key holds an
//! object at all, and the encryption one version of the object was written under.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    account, create_application, create_environment, instant_deployment_strategy, json_call, Answer,
    RETRIEVAL_ROLE,
};
use crate::monitored_deployment_rollback::{iam_query, APPCONFIG_PRINCIPAL};
use crate::s3_sourced_configuration::s3;

/// The Region every call below is signed for, which is where each bucket is created and each key
/// resolved.
const REGION: &str = "us-east-1";

/// The media type Amazon S3's own REST requests travel with.
const XML_CONTENT_TYPE: &str = "application/xml";

/// The namespace Amazon S3's own request documents carry.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The bytes every object written below holds.
const BODY: &str = r#"{"useNewBackend": true}"#;

/// The media type every object written below is described by.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The name of the session AppConfig opens on the retrieval role, which is the principal Amazon S3
/// names in a refusal of a call made under it.
const SESSION_NAME: &str = "AwsAppConfig-ConfigurationRetriever";

/// What a refusal relayed from Amazon S3 ends with: the SDK's own rendering of a service error
/// closes with the proxy it was reached through, which is none.
const RELAY_TAIL: &str = "; Proxy: null)";

/// What a refused METADATA read of an object is relayed as, up to the correlation ids one call is
/// named by: a `HEAD` carries no document, so the SDK renders the status Amazon S3 answered.
const HEAD_FORBIDDEN: &str = "An error occurred when calling the S3 GetObjectMetadata operation: \
                              Forbidden (Service: Amazon S3; Status Code: 403; Error Code: 403 \
                              Forbidden; Request ID: ";

/// AppConfig, Amazon S3, IAM and the key service on ONE engine, the way the assembled emulator
/// mounts them: the object a profile points at, the role it is read through and the key it is
/// sealed under are records of this emulator's own services.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = crate::appconfig_workflow::router_on(&engine);
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_kms_trentservice::EmulatedService::new(engine),
    );
    router
}

/// Create `bucket`, and put it in the versioning state `status` names — `None` for a bucket whose
/// versioning state is never set, which is the one state Amazon S3 reports no version id for.
async fn given_bucket(router: &MultiServiceRouter, case: &str, bucket: &str, status: Option<&str>) {
    // "If you don't specify a Region, the bucket is created in the US East (N. Virginia) Region
    // (us-east-1) by default" (`CreateBucketConfiguration$LocationConstraint`), and that Region is
    // named by the ABSENCE of a constraint rather than by its own code.
    let created = s3(
        router,
        "PUT",
        &format!("/{bucket}"),
        &[("content-type", XML_CONTENT_TYPE.to_string())],
        &[],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateBucket({bucket:?}) must succeed, got {} / {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    if let Some(status) = status {
        let answered = s3(
            router,
            "PUT",
            &format!("/{bucket}?versioning"),
            &[("content-type", XML_CONTENT_TYPE.to_string())],
            format!(
                "<VersioningConfiguration xmlns=\"{S3_XMLNS}\"><Status>{status}</Status>\
                 </VersioningConfiguration>"
            )
            .as_bytes(),
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: PutBucketVersioning({bucket:?}, {status}) must succeed, got {} / {}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
    }
}

/// Write one version of `bucket`/`key` through Amazon S3's own wire, with `headers` beside the
/// media type, and answer the `VersionId` it minted — `None` for a write into a bucket that mints
/// none.
async fn put_object(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
    key: &str,
    headers: &[(&str, String)],
) -> Option<String> {
    let mut sent = vec![("content-type", JSON_CONTENT_TYPE.to_string())];
    sent.extend(headers.iter().cloned());
    let written = s3(
        router,
        "PUT",
        &format!("/{bucket}/{key}"),
        &sent,
        BODY.as_bytes(),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case {case:?}: PutObject({bucket:?}/{key:?}) must succeed, got {} / {}",
        written.status,
        String::from_utf8_lossy(&written.body)
    );
    written.header("x-amz-version-id")
}

/// Create one IAM role AppConfig may assume, carrying the inline permissions policy `statements`
/// — and no policy at all for an empty list, which is a role that states permissions nowhere.
async fn given_role(
    router: &MultiServiceRouter,
    name: &str,
    statements: Vec<Value>,
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": APPCONFIG_PRINCIPAL},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let created = iam_query(
        router,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    let arn = crate::monitored_deployment_rollback::xml_field(&created, "Arn")
        .unwrap_or_else(|| panic!("CreateRole {name:?} answered no Arn: {created}"));
    if !statements.is_empty() {
        let document =
            json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
        iam_query(
            router,
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "retrieval"),
                ("PolicyDocument", &document),
            ],
        )
        .await;
    }
    arn
}

/// One `Allow` statement granting `actions` on `resource`.
fn allow(actions: &[&str], resource: &str) -> Value {
    json!({ "Effect": "Allow", "Action": actions, "Resource": resource })
}

/// One `Deny` statement withholding `actions` on `resource`.
fn deny(actions: &[&str], resource: &str) -> Value {
    json!({ "Effect": "Deny", "Action": actions, "Resource": resource })
}

/// The statements the AppConfig User Guide's own retrieval-role policy carries for an S3-sourced
/// configuration: the bucket read on the bucket, and the object reads on the objects under it.
fn every_read(bucket: &str) -> Vec<Value> {
    vec![
        allow(&["s3:GetBucketLocation"], &format!("arn:aws:s3:::{bucket}")),
        allow(
            &["s3:GetObject", "s3:GetObjectVersion"],
            &format!("arn:aws:s3:::{bucket}/*"),
        ),
    ]
}

/// `CreateConfigurationProfile` for the object `bucket`/`key`, read through `role_arn`.
async fn create_profile(
    router: &MultiServiceRouter,
    application: &str,
    name: &str,
    bucket: &str,
    key: &str,
    role_arn: &str,
) -> Answer {
    json_call(
        router,
        "POST",
        &format!("/applications/{application}/configurationprofiles"),
        &json!({
            "Name": name,
            "LocationUri": format!("s3://{bucket}/{key}"),
            "RetrievalRoleArn": role_arn,
            "Type": "AWS.Freeform",
        }),
    )
    .await
}

/// `StartDeployment` of the object version `version` of `profile` into `environment`, naming
/// `kms_key_identifier` when the row carries one.
async fn start_deployment(
    router: &MultiServiceRouter,
    application: &str,
    environment: &str,
    profile: &str,
    strategy: &str,
    version: &str,
    kms_key_identifier: Option<&str>,
) -> Answer {
    let mut body = json!({
        "DeploymentStrategyId": strategy,
        "ConfigurationProfileId": profile,
        "ConfigurationVersion": version,
    });
    if let Some(identifier) = kms_key_identifier {
        body["KmsKeyIdentifier"] = json!(identifier);
    }
    json_call(
        router,
        "POST",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &body,
    )
    .await
}

/// Every deployment `environment` holds.
async fn deployments(router: &MultiServiceRouter, application: &str, environment: &str) -> Vec<Value> {
    let answer = json_call(
        router,
        "GET",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "ListDeployments must answer 200, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .json()
        .get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `Message` of a refusal, with the status and code asserted to be the modelled
/// `BadRequestException` (HTTP 400,
/// `smithy_query(query="operation", operation="CreateConfigurationProfile")`).
fn refusal_message(case: &str, answer: &Answer) -> String {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected the modelled 400, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    let code = answer.error_code();
    assert!(
        code.contains("BadRequestException"),
        "case {case:?}: expected BadRequestException, got {code:?}"
    );
    answer.string("Message").unwrap_or_default()
}

/// The sentence Amazon S3 words a call it withheld in, as the SDK renders it up to the correlation
/// ids: the operation, the principal the call was made by, the action and the resource.
fn bucket_read_denial(role_name: &str, bucket: &str, reason: &str) -> String {
    format!(
        "An error occurred when calling the S3 GetBucketLocation operation: User: \
         arn:aws:sts::{}:assumed-role/{role_name}/{SESSION_NAME} is not authorized to perform: \
         s3:GetBucketLocation on resource: \"arn:aws:s3:::{bucket}\" {reason} (Service: Amazon \
         S3; Status Code: 403; Error Code: AccessDenied; Request ID: ",
        account()
    )
}

/// One row of the grant table: which policy the retrieval role carries, and what the create is
/// answered.
struct GrantRow {
    case: &'static str,
    /// The role's inline statements, built over the bucket the profile points at; an empty list is
    /// a role carrying no permissions policy at all.
    statements: fn(&str) -> Vec<Value>,
    /// Whether the role is created in IAM at all: a value naming a role this account's IAM holds
    /// nothing under establishes nothing about the grants.
    held: bool,
    /// The refusal the create must answer, up to the correlation ids — `None` for a create that
    /// must be accepted.
    refused: Option<Refusal>,
}

/// What a refused create must answer.
enum Refusal {
    /// The relayed refusal of the bucket read, with the clause naming which document withheld it.
    BucketRead(&'static str),
    /// The relayed refusal of the object's metadata read.
    ObjectRead,
}

/// RULE: the permissions in force on the retrieval role decide the reads that reach the object, so
/// a create is accepted only where they carry both — and each refusal carries the answer Amazon S3
/// gave the call that was withheld.
#[tokio::test]
async fn the_create_reaches_the_object_through_the_retrieval_role() {
    let router = emulator();
    let bucket = "appconfig-retrieval-grants";
    given_bucket(&router, "setup", bucket, Some("Enabled")).await;
    let _ = put_object(&router, "setup", bucket, "config.json", &[]).await;
    let application = create_application(&router, "retrieval-grants").await;

    let rows: &[GrantRow] = &[
        GrantRow {
            case: "every read the guide's own retrieval policy grants",
            statements: every_read,
            held: true,
            refused: None,
        },
        GrantRow {
            case: "no s3:GetBucketLocation statement at all",
            statements: |bucket| {
                vec![allow(
                    &["s3:GetObject", "s3:GetObjectVersion"],
                    &format!("arn:aws:s3:::{bucket}/*"),
                )]
            },
            held: true,
            refused: Some(Refusal::BucketRead(
                "because no identity-based policy allows the s3:GetBucketLocation action",
            )),
        },
        GrantRow {
            case: "an explicit deny of the bucket read beside the grant of it",
            statements: |bucket| {
                let mut statements = every_read(bucket);
                statements.push(deny(
                    &["s3:GetBucketLocation"],
                    &format!("arn:aws:s3:::{bucket}"),
                ));
                statements
            },
            held: true,
            refused: Some(Refusal::BucketRead(
                "with an explicit deny in an identity-based policy",
            )),
        },
        GrantRow {
            case: "the bucket read granted on another bucket",
            statements: |_| {
                vec![
                    allow(&["s3:GetBucketLocation"], "arn:aws:s3:::somewhere-else"),
                    allow(&["s3:GetObject", "s3:GetObjectVersion"], "arn:aws:s3:::*/*"),
                ]
            },
            held: true,
            refused: Some(Refusal::BucketRead(
                "because no identity-based policy allows the s3:GetBucketLocation action",
            )),
        },
        GrantRow {
            case: "no s3:GetObject statement at all",
            statements: |bucket| {
                vec![allow(
                    &["s3:GetBucketLocation"],
                    &format!("arn:aws:s3:::{bucket}"),
                )]
            },
            held: true,
            refused: Some(Refusal::ObjectRead),
        },
        GrantRow {
            case: "an explicit deny of the object read beside the grant of it",
            statements: |bucket| {
                let mut statements = every_read(bucket);
                statements.push(deny(
                    &["s3:GetObject"],
                    &format!("arn:aws:s3:::{bucket}/config.json"),
                ));
                statements
            },
            held: true,
            refused: Some(Refusal::ObjectRead),
        },
        GrantRow {
            case: "a role carrying no permissions policy at all",
            statements: |_| Vec::new(),
            held: true,
            refused: Some(Refusal::BucketRead(
                "because no identity-based policy allows the s3:GetBucketLocation action",
            )),
        },
        GrantRow {
            case: "a role this account's IAM holds nothing under, which establishes nothing",
            statements: |_| Vec::new(),
            held: false,
            refused: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let role_name = format!("retrieval-{index}");
        let role_arn = if row.held {
            given_role(&router, &role_name, (row.statements)(bucket)).await
        } else {
            RETRIEVAL_ROLE.to_string()
        };
        let answer = create_profile(
            &router,
            &application,
            &format!("profile-{index}"),
            bucket,
            "config.json",
            &role_arn,
        )
        .await;
        let Some(refused) = &row.refused else {
            assert_eq!(
                answer.status, 201,
                "case {case:?}: the create must be accepted, got {} / {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            continue;
        };
        let message = refusal_message(case, &answer);
        let opening = match refused {
            Refusal::BucketRead(reason) => bucket_read_denial(&role_name, bucket, reason),
            Refusal::ObjectRead => HEAD_FORBIDDEN.to_string(),
        };
        assert!(
            message.starts_with(&opening) && message.ends_with(RELAY_TAIL),
            "case {case:?}: expected the refusal to open with {opening:?} and close with \
             {RELAY_TAIL:?}, got {message:?}"
        );
    }
}

/// One row of the version-id table: what the object store holds at the location, and whether the
/// create is accepted.
struct VersionIdRow {
    case: &'static str,
    bucket: &'static str,
    /// The versioning state the bucket is put in, and `None` for one never put in any.
    versioning: Option<&'static str>,
    /// Whether an object is written at the key at all.
    written: bool,
    /// Whether the create must be refused for the object carrying no version id.
    refused: bool,
}

/// RULE: a deployment of an S3-backed profile names a VERSION of the object, so a profile is
/// created only for an object Amazon S3 reports a version id for — and only an object of a bucket
/// whose versioning state was never set has none ("if the versioning state has never been set on a
/// bucket, it has no versioning state", `PutBucketVersioning`).
///
/// The rows differ along the bucket's versioning state (never set, `Enabled`, `Suspended`, and
/// `Suspended` after a write made while it was `Enabled`) and along whether the location names an
/// object the store holds at all, which is a read that establishes nothing.
#[tokio::test]
async fn an_s3_backed_profile_needs_an_object_that_carries_a_version_id() {
    let router = emulator();
    let application = create_application(&router, "version-id-rule").await;
    let rows: &[VersionIdRow] = &[
        VersionIdRow {
            case: "a bucket whose versioning was never set, which reports no version id",
            bucket: "appconfig-version-unset",
            versioning: None,
            written: true,
            refused: true,
        },
        VersionIdRow {
            case: "a versioning-enabled bucket, which mints an id per write",
            bucket: "appconfig-version-enabled",
            versioning: Some("Enabled"),
            written: true,
            refused: false,
        },
        VersionIdRow {
            case: "a versioning-suspended bucket, whose writes carry the null version id",
            bucket: "appconfig-version-suspended",
            versioning: Some("Suspended"),
            written: true,
            refused: false,
        },
        VersionIdRow {
            case: "a bucket holding no object at the key, which answers no read",
            bucket: "appconfig-version-empty",
            versioning: None,
            written: false,
            refused: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        given_bucket(&router, case, row.bucket, row.versioning).await;
        if row.written {
            let _ = put_object(&router, case, row.bucket, "config.json", &[]).await;
        }
        let answer = create_profile(
            &router,
            &application,
            &format!("version-profile-{index}"),
            row.bucket,
            "config.json",
            RETRIEVAL_ROLE,
        )
        .await;
        if !row.refused {
            assert_eq!(
                answer.status, 201,
                "case {case:?}: the create must be accepted, got {} / {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            continue;
        }
        let message = refusal_message(case, &answer);
        assert_eq!(
            message,
            "S3 Object must have a version ID.  Please enable Bucket versioning, then upload the \
             object again",
            "case {case:?}: expected the fixed refusal of an object with no version id, got \
             {message:?}"
        );
    }

    // A bucket whose versioning was ENABLED for the write and suspended afterwards: the object
    // still carries the id that write minted, so the profile is created.
    let bucket = "appconfig-version-then-suspended";
    given_bucket(&router, "then suspended", bucket, Some("Enabled")).await;
    let _ = put_object(&router, "then suspended", bucket, "config.json", &[]).await;
    given_bucket(&router, "then suspended", bucket, Some("Suspended")).await;
    let answer = create_profile(
        &router,
        &application,
        "version-profile-suspended-after",
        bucket,
        "config.json",
        RETRIEVAL_ROLE,
    )
    .await;
    assert_eq!(
        answer.status, 201,
        "case \"a write made while versioning was enabled\": the create must be accepted, got {} / \
         {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );

    // A location whose bucket the store holds nothing of: the read AppConfig would make there is
    // answered nothing this gate can word, so the profile is created.
    let answer = create_profile(
        &router,
        &application,
        "version-profile-no-bucket",
        "appconfig-version-no-bucket",
        "config.json",
        RETRIEVAL_ROLE,
    )
    .await;
    assert_eq!(
        answer.status, 201,
        "case \"a bucket the store does not hold\": the create must be accepted, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
}

/// RULE: the version a deployment names is read at the source THROUGH the retrieval role, so a
/// deployment is refused when the permissions in force withhold that read — and Amazon S3 answers
/// a version read the caller may not make the same `403 Forbidden` it answers for a version it
/// does not hold, so the refusal is that answer and the environment gains no deployment.
///
/// The rows differ along how the role withholds `s3:GetObjectVersion`: a policy that never grants
/// it, one that grants it on another bucket, an explicit deny beside the grant, and the policy
/// that carries it, which deploys.
#[tokio::test]
async fn a_deployment_reads_the_named_object_version_through_the_retrieval_role() {
    let router = emulator();
    let bucket = "appconfig-version-grants";
    given_bucket(&router, "setup", bucket, Some("Enabled")).await;
    let version = put_object(&router, "setup", bucket, "config.json", &[])
        .await
        .expect("a versioning-enabled bucket mints a version id");
    let strategy = instant_deployment_strategy(&router, "instant-version-grants").await;

    // The statements each row's role carries beside the two reads the CREATE needs, which every
    // row grants so the deployment is what the row is about.
    let rows: [(&str, Vec<Value>, bool); 4] = [
        (
            "the object-version read granted",
            vec![allow(
                &["s3:GetObjectVersion"],
                &format!("arn:aws:s3:::{bucket}/*"),
            )],
            false,
        ),
        ("no s3:GetObjectVersion statement at all", Vec::new(), true),
        (
            "the object-version read granted on another bucket",
            vec![allow(
                &["s3:GetObjectVersion"],
                "arn:aws:s3:::somewhere-else/*",
            )],
            true,
        ),
        (
            "an explicit deny of the object-version read beside the grant of it",
            vec![
                allow(
                    &["s3:GetObjectVersion"],
                    &format!("arn:aws:s3:::{bucket}/*"),
                ),
                deny(
                    &["s3:GetObjectVersion"],
                    &format!("arn:aws:s3:::{bucket}/config.json"),
                ),
            ],
            true,
        ),
    ];

    for (index, (case, extra, refused)) in rows.into_iter().enumerate() {
        let mut statements = vec![
            allow(&["s3:GetBucketLocation"], &format!("arn:aws:s3:::{bucket}")),
            allow(&["s3:GetObject"], &format!("arn:aws:s3:::{bucket}/*")),
        ];
        statements.extend(extra);
        let role_arn = given_role(&router, &format!("version-read-{index}"), statements).await;
        let application = create_application(&router, &format!("version-read-app-{index}")).await;
        let environment = create_environment(&router, &application, "production").await;
        let created = create_profile(
            &router,
            &application,
            "config",
            bucket,
            "config.json",
            &role_arn,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the create must be accepted, got {} / {}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let profile = created
            .string("Id")
            .unwrap_or_else(|| panic!("case {case:?}: the profile answered no Id"));
        let started = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            &version,
            None,
        )
        .await;
        if !refused {
            assert_eq!(
                started.status, 201,
                "case {case:?}: the deployment must be accepted, got {} / {}",
                started.status,
                String::from_utf8_lossy(&started.body)
            );
            continue;
        }
        let message = refusal_message(case, &started);
        assert!(
            message.starts_with(HEAD_FORBIDDEN) && message.ends_with(RELAY_TAIL),
            "case {case:?}: expected the object store's own refusal of the version read, got \
             {message:?}"
        );
        let listed = deployments(&router, &application, &environment).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused deployment must leave no record, got {listed:?}"
        );
    }
}

/// One row of the encryption table: how one version of the object was written, and whether a
/// deployment of it that names no key is refused.
struct SealedRow {
    case: &'static str,
    bucket: &'static str,
    /// Whether the write names the customer managed key this suite creates; the headers it carries
    /// beside that are the row's own.
    customer_key: bool,
    /// The encryption headers the write carries beside any key reference.
    algorithm: Option<&'static str>,
    /// Whether a deployment naming no `KmsKeyIdentifier` must be refused.
    refused: bool,
}

/// RULE: configuration data a CUSTOMER MANAGED key seals is deployed only by a call that NAMES a
/// key, whichever store holds that data — so a deployment of an S3 object version sealed by one,
/// made with no `KmsKeyIdentifier`, is refused and nothing is recorded, while the same deployment
/// naming the key is served.
///
/// The rows differ along the encryption the deployed object version was written under: none at
/// all, Amazon S3's own managed keys, the Amazon Web Services managed key for the service (named
/// by asking for `aws:kms` without a key), and a customer managed key this account holds.
#[tokio::test]
async fn a_deployment_of_a_sealed_object_version_must_name_the_key() {
    let router = emulator();
    let strategy = instant_deployment_strategy(&router, "instant-sealed").await;
    // The customer managed key, made with the key service's own `CreateKey`.
    let (status, created) = kms(&router, "CreateKey", &json!({ "Description": "appconfig" })).await;
    assert_eq!(
        status, 200,
        "setup: CreateKey must succeed, got {status} with {created}"
    );
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateKey answered no Arn: {created}"))
        .to_string();

    let rows: &[SealedRow] = &[
        SealedRow {
            case: "an object written under no encryption at all",
            bucket: "appconfig-sealed-none",
            customer_key: false,
            algorithm: None,
            refused: false,
        },
        SealedRow {
            case: "an object written under Amazon S3 managed keys",
            bucket: "appconfig-sealed-s3",
            customer_key: false,
            algorithm: Some("AES256"),
            refused: false,
        },
        SealedRow {
            case: "an object written under the managed key for the service, named by no key",
            bucket: "appconfig-sealed-managed",
            customer_key: false,
            algorithm: Some("aws:kms"),
            refused: false,
        },
        SealedRow {
            case: "an object sealed by a customer managed key",
            bucket: "appconfig-sealed-cmk",
            customer_key: true,
            algorithm: Some("aws:kms"),
            refused: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        given_bucket(&router, case, row.bucket, Some("Enabled")).await;
        let mut headers: Vec<(&str, String)> = Vec::new();
        if let Some(algorithm) = row.algorithm {
            headers.push(("x-amz-server-side-encryption", (*algorithm).to_string()));
        }
        if row.customer_key {
            headers.push((
                "x-amz-server-side-encryption-aws-kms-key-id",
                key_arn.clone(),
            ));
        }
        let version = put_object(&router, case, row.bucket, "config.json", &headers)
            .await
            .expect("a versioning-enabled bucket mints a version id");

        let application = create_application(&router, &format!("sealed-app-{index}")).await;
        let environment = create_environment(&router, &application, "production").await;
        let created = create_profile(
            &router,
            &application,
            "config",
            row.bucket,
            "config.json",
            RETRIEVAL_ROLE,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the create must be accepted, got {} / {}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let profile = created
            .string("Id")
            .unwrap_or_else(|| panic!("case {case:?}: the profile answered no Id"));

        let started = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            &version,
            None,
        )
        .await;
        if !row.refused {
            assert_eq!(
                started.status, 201,
                "case {case:?}: a deployment naming no key must be accepted, got {} / {}",
                started.status,
                String::from_utf8_lossy(&started.body)
            );
            continue;
        }
        let message = refusal_message(case, &started);
        assert_eq!(
            message,
            "KmsKeyIdentifier required when deploying an S3 Object that is encrypted with a \
             customer managed key (CMK)",
            "case {case:?}: expected the fixed refusal of a sealed version named with no key, got \
             {message:?}"
        );
        let listed = deployments(&router, &application, &environment).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused deployment must leave no record, got {listed:?}"
        );

        // The same deployment NAMING the key is not refused for the key: the gate is about the
        // request carrying one.
        let named = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            &version,
            Some(&key_arn),
        )
        .await;
        assert_ne!(
            named.string("Message").unwrap_or_default(),
            message,
            "case {case:?}: a deployment that names the key must not be refused for naming none, \
             got {}",
            String::from_utf8_lossy(&named.body)
        );
    }
}

/// One call to the key service's own `awsJson1_1` wire, reached by
/// `X-Amz-Target: TrentService.<Operation>`.
///
/// `pub(crate)` because every suite in this target that needs a CUSTOMER MANAGED key makes it
/// with the key service's own `CreateKey` rather than reaching into that service's store.
pub(crate) async fn kms(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://kms.{REGION}.amazonaws.com/"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("TrentService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/kms/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, payload)
}
