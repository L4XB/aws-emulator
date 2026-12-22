// SPDX-License-Identifier: CC0-1.0

//! Wire-level directory policy and clock-controlled object/MPU lifecycle checks.
use service_com_amazonaws_s3_amazons3::{state, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

const DIR: &str = "daily-cache--use1-az4--x-s3";
const CONFIG: &str = r#"<CreateBucketConfiguration xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Location><Type>AvailabilityZone</Type><Name>use1-az4</Name></Location><Bucket><DataRedundancy>SingleAvailabilityZone</DataRedundancy><Type>Directory</Type></Bucket></CreateBucketConfiguration>"#;
const RULES: &str = r#"<LifecycleConfiguration xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Rule><ID>days</ID><Filter><Prefix>daily/</Prefix></Filter><Status>Enabled</Status><Expiration><Days>2</Days></Expiration></Rule><Rule><ID>partial</ID><Filter><Prefix>uploads/</Prefix></Filter><Status>Enabled</Status><AbortIncompleteMultipartUpload><DaysAfterInitiation>1</DaysAfterInitiation></AbortIncompleteMultipartUpload></Rule></LifecycleConfiguration>"#;

fn grant(arn: &str, mode: &str) -> String {
    serde_json::json!({"Version":"2012-10-17","Statement":[{
        "Effect":"Allow","Principal":{"Service":"lifecycle.s3.amazonaws.com"},
        "Action":"s3express:CreateSession","Resource":arn,
        "Condition":{"StringEquals":{"s3express:SessionMode":mode}}
    }]})
    .to_string()
}

struct Fixture {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}
impl Fixture {
    async fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine.clone()));
        let api = Self { router, engine };
        api.call("PUT", "", CONFIG, 200).await;
        api
    }
    async fn call(&self, method: &str, suffix: &str, body: &str, expected: u16) -> String {
        let (host, path) = if suffix.starts_with('/') {
            (
                format!("{DIR}.s3express-use1-az4.us-east-1.amazonaws.com"),
                suffix.to_owned(),
            )
        } else {
            (
                "s3express-control.us-east-1.amazonaws.com".into(),
                format!("/{DIR}{suffix}"),
            )
        };
        let req=http::Request::builder().method(method).header("host",&host)
            .uri(format!("https://{host}{path}"))
            .header("authorization","AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/us-east-1/s3express/aws4_request, SignedHeaders=host, Signature=not-verified")
            .header("content-type",if suffix=="?policy"{"application/json"}else{"application/xml"})
            .body(bytes::Bytes::copy_from_slice(body.as_bytes())).unwrap();
        let reply = self.router.dispatch(req).await;
        let result = String::from_utf8_lossy(reply.body()).to_string();
        assert_eq!(
            reply.status().as_u16(),
            expected,
            "{method} {suffix}: {result}"
        );
        result
    }
    fn sweep(&self, now: SystemTime) -> state::DirectoryLifecyclePass {
        state::service_state(&*self.engine)
            .unwrap()
            .lock()
            .run_directory_lifecycle(DIR, now)
            .unwrap()
    }
}

#[tokio::test]
async fn directory_targets_are_bound_to_namespace_owner_region_and_name() {
    let api = Fixture::new().await;
    let arn = state::directory_bucket_arn("us-east-1", DIR);
    api.call("PUT", "?policy", &grant(&arn, "ReadWrite"), 204)
        .await;
    let before = api.call("GET", "?policy", "", 200).await;
    for target in [
        state::bucket_arn(DIR),
        state::directory_bucket_arn("us-west-2", DIR),
        arn.replace(engine::EMULATOR_ACCOUNT_ID, "123456789012"),
        state::directory_bucket_arn("us-east-1", "other--use1-az4--x-s3"),
    ] {
        let error = api
            .call("PUT", "?policy", &grant(&target, "ReadWrite"), 400)
            .await;
        assert!(error.contains("MalformedPolicy"), "{error}");
        assert_eq!(api.call("GET", "?policy", "", 200).await, before);
    }
}

#[tokio::test]
async fn only_due_objects_and_unfinished_uploads_are_retired() {
    let api = Fixture::new().await;
    let arn = state::directory_bucket_arn("us-east-1", DIR);
    api.call("PUT", "?lifecycle", RULES, 200).await;
    for prefix in ["daily", "daily-extra", "uploads", "uploads-extra"] {
        api.call("PUT", &format!("/{prefix}/file"), prefix, 200)
            .await;
        api.call("POST", &format!("/{prefix}/piece?uploads"), "", 200)
            .await;
    }
    let now = SystemTime::now();
    let day = 86400;
    let today = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        / day;
    let first = SystemTime::UNIX_EPOCH + Duration::from_secs((today + 2) * day);
    let second = first + Duration::from_secs(day);
    assert!(!api.sweep(second).permitted);
    api.call("PUT", "?policy", &grant(&arn, "ReadOnly"), 204)
        .await;
    assert!(!api.sweep(second).permitted);
    api.call("PUT", "?policy", &grant(&arn, "ReadWrite"), 204)
        .await;
    let before = api.sweep(first - Duration::from_secs(1));
    assert!(before.permitted && before.expired.is_empty() && before.aborted.is_empty());
    let partial = api.sweep(first);
    assert!(partial.expired.is_empty());
    assert_eq!(partial.aborted.len(), 1);
    assert_eq!(partial.aborted[0].0, "uploads/piece");
    let uploads = api.call("GET", "/?uploads", "", 200).await;
    assert_eq!(uploads.matches("<Upload>").count(), 3, "{uploads}");
    assert!(!uploads.contains("<Key>uploads/piece</Key>"));
    assert_eq!(api.call("GET", "/daily/file", "", 200).await, "daily");
    assert!(api
        .sweep(second - Duration::from_secs(1))
        .expired
        .is_empty());
    let last = api.sweep(second);
    assert_eq!(last.expired, ["daily/file"]);
    assert!(last.aborted.is_empty());
    api.call("GET", "/daily/file", "", 404).await;
    for prefix in ["daily-extra", "uploads", "uploads-extra"] {
        assert_eq!(
            api.call("GET", &format!("/{prefix}/file"), "", 200).await,
            prefix
        );
    }
    let again = api.sweep(second);
    assert!(again.expired.is_empty() && again.aborted.is_empty());
}

#[tokio::test]
async fn a_denied_or_unsupported_policy_never_grants_background_work() {
    let api = Fixture::new().await;
    let arn = state::directory_bucket_arn("us-east-1", DIR);
    api.call("PUT", "?lifecycle", RULES, 200).await;
    api.call("PUT", "/daily/keep", "retained", 200).await;
    let now = SystemTime::now() + Duration::from_secs(8 * 86400);
    let doc: serde_json::Value = serde_json::from_str(&grant(&arn, "ReadWrite")).unwrap();
    let allow = doc["Statement"][0].clone();
    let mut deny = allow.clone();
    deny["Effect"] = "Deny".into();
    let mixed = serde_json::json!({"Version":"2012-10-17","Statement":[allow,deny]});
    for policy in [
        mixed.to_string(),
        grant(&arn, "ReadWrite").replace("lifecycle.s3.amazonaws.com", "lambda.amazonaws.com"),
    ] {
        api.call("PUT", "?policy", &policy, 204).await;
        assert!(!api.sweep(now).permitted);
        assert_eq!(api.call("GET", "/daily/keep", "", 200).await, "retained");
    }
    api.call("PUT", "?policy", &grant(&arn, "ReadWrite"), 204)
        .await;
    api.call(
        "PUT",
        "?lifecycle",
        &RULES.replace("Enabled", "Disabled"),
        200,
    )
    .await;
    let outcome = api.sweep(now);
    assert!(outcome.permitted && outcome.expired.is_empty());
    assert_eq!(api.call("GET", "/daily/keep", "", 200).await, "retained");
}

#[tokio::test]
async fn a_general_purpose_bucket_keeps_its_own_namespace_and_is_not_swept() {
    let api = Fixture::new().await;
    let store = state::service_state(&*api.engine).unwrap();
    let mut guard = store.lock();
    let name = "ordinary-example";
    let _ = guard.create_bucket(name, "us-east-1");
    let ordinary = guard.bucket(name).unwrap();
    assert!(ordinary.policy_targets_bucket(name, &grant(&state::bucket_arn(name), "ReadWrite")));
    assert!(!ordinary.policy_targets_bucket(
        name,
        &grant(&state::bucket_arn("another-example"), "ReadWrite")
    ));
    assert!(!ordinary.policy_targets_bucket(
        name,
        &grant(&state::directory_bucket_arn("us-east-1", name), "ReadWrite")
    ));
    assert!(guard
        .run_directory_lifecycle(name, SystemTime::now())
        .is_none());
}
