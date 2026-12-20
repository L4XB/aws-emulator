// SPDX-License-Identifier: CC0-1.0

//! The per-provider discriminator in the name of the secret this service manages for an API
//! key credential provider, end to end over HTTP.
//!
//! The rule under test, one sentence: the secret this service mints for a credential provider
//! is named with a discriminator of the SERVICE's own between the provider's name and the six
//! characters Secrets Manager appends per secret, so the last path segment of the secret ARN a
//! provider reports is `<name>-<discriminator>-<secretsManagerSuffix>` — three hyphen-separated
//! parts — and stripping Secrets Manager's own suffix recovers the secret's NAME, which is the
//! provider's name AND the discriminator rather than the provider's name alone.
//!
//! Two consequences the rows below assert, because they are what a client sees:
//!
//! * the name recovered that way addresses a secret Secrets Manager really holds, so a caller
//!   that re-derives the secret from the ARN reads the provider's own secret and not another;
//! * two providers created under one name — a name is free again once the provider holding it
//!   is deleted — carry DIFFERENT secrets, which is what the discriminator is for.
//!
//! Every response that reports a provider reports the one ARN: the create's answer and the
//! read's are compared character for character, the read path being where the same ARN is
//! reported a second time.
//!
//! The rows span what the rule generalises over: the Region the call is signed for, and the
//! length and character classes a `CredentialProviderName` admits — @length 1..128, pattern
//! `^[a-zA-Z0-9\-_]+$` (`smithy_query(query="shape", shape="CredentialProviderName")`) — at
//! both bounds of that length and over a name that itself carries hyphens, so a client
//! splitting the ARN on `-` cannot be relied on to find the name's own end. The discriminator's
//! and the suffix's characters are per-run values; their presence, width and ordering are the
//! requirement, so nothing here asserts a literal.
//!
//! Secrets Manager is mounted beside the control plane on ONE engine — the shape the assembled
//! emulator mounts them in — so the secret a provider names is a secret that service really
//! holds and every observation of one is its own answer.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The account id every ARN this emulator mints carries (`engine::mock_account_id`).
const ACCOUNT: &str = "000000000000";

/// The token vault a request naming none addresses, and the first path segment of a managed
/// secret's name.
const VAULT: &str = "default";

/// The longest name `CredentialProviderName` admits (`smithy_query(query="shape",
/// shape="CredentialProviderName")`: @length 1..128).
const MAX_PROVIDER_NAME_LEN: usize = 128;

/// How many characters the discriminator this SERVICE mints for one provider's managed secret
/// carries, between the provider's name and Secrets Manager's own suffix.
const DISCRIMINATOR_LEN: usize = 8;

/// How many characters Secrets Manager appends to a secret's name in that secret's ARN: the
/// six per-secret characters every secret of that service carries.
const SECRETS_MANAGER_SUFFIX_LEN: usize = 6;

/// The emulator the rows run against: the control plane with Secrets Manager beside it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        // `default()` registers no authenticator, so the suite exercises routing, the handlers
        // and the in-process call between the two services rather than this process's keys.
        let mut router = MultiServiceRouter::default();
        router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One `restJson1` request to the control plane, signed for `region` — which is what the
    /// router routes on and what the handlers read the Region from.
    async fn control(&self, uri: &str, region: &str, body: &Value) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=abc"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("authorization", authorization)
            .header("host", "bedrock-agentcore-control.amazonaws.com")
            .header("content-type", "application/json")
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create a `MANAGED` provider: the service stores the key, so the ARN it answers with
    /// names the secret the service minted.
    async fn create_provider(&self, region: &str, name: &str, api_key: &str) -> (u16, Value) {
        self.control(
            "/identities/CreateApiKeyCredentialProvider",
            region,
            &json!({"name": name, "apiKey": api_key}),
        )
        .await
    }

    async fn get_provider(&self, region: &str, name: &str) -> (u16, Value) {
        self.control(
            "/identities/GetApiKeyCredentialProvider",
            region,
            &json!({"name": name}),
        )
        .await
    }

    async fn delete_provider(&self, region: &str, name: &str) -> (u16, Value) {
        self.control(
            "/identities/DeleteApiKeyCredentialProvider",
            region,
            &json!({"name": name}),
        )
        .await
    }

    /// One `awsJson1_1` call to Secrets Manager, signed for `region`: the credential scope
    /// names `secretsmanager`, which is what the router claims on.
    async fn describe_secret(&self, region: &str, secret_id: &str) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/secretsmanager/\
             aws4_request, SignedHeaders=host, Signature=abc"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("authorization", authorization)
            .header("host", "secretsmanager.amazonaws.com")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", "secretsmanager.DescribeSecret")
            .body(Bytes::from(
                serde_json::to_vec(&json!({"SecretId": secret_id}))
                    .expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }
}

/// The ARN prefix a managed secret of the provider `name` carries in `region`, up to and
/// including the hyphen that ends the provider's own name: the service's reserved namespace,
/// the token vault, the kind of credential in the secret, and then the provider's name.
/// Spelled out here rather than read off the implementation, so a drift in either is a failing
/// test.
fn secret_arn_prefix_through_the_name(region: &str, name: &str) -> String {
    format!(
        "arn:aws:secretsmanager:{region}:{ACCOUNT}:secret:\
         bedrock-agentcore-identity!{VAULT}/apikey/{name}-"
    )
}

/// The `apiKeySecretArn.secretArn` a response reports.
fn reported_secret_arn(case: &str, body: &Value) -> String {
    body["apiKeySecretArn"]["secretArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected an apiKeySecretArn.secretArn, got {body}")
        })
        .to_string()
}

/// Assert `secret_arn` is laid out as the rule says for the provider `name` in `region`, and
/// report the secret's NAME: the ARN's tail without the six characters Secrets Manager appends
/// per secret, which is what a caller re-deriving the secret from the ARN recovers.
fn assert_layout_and_recover_the_secret_name(
    case: &str,
    region: &str,
    name: &str,
    secret_arn: &str,
) -> String {
    let prefix = secret_arn_prefix_through_the_name(region, name);
    assert!(
        secret_arn.starts_with(&prefix),
        "case {case:?}: expected the secret of this provider, under {prefix:?}, got \
         {secret_arn:?}"
    );
    let after_the_name = &secret_arn[prefix.len()..];
    let (discriminator, secrets_manager_suffix) =
        after_the_name.split_once('-').unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a discriminator and then Secrets Manager's own suffix \
                 after the provider's name, got {after_the_name:?} in {secret_arn:?}"
            )
        });
    assert_eq!(
        discriminator.len(),
        DISCRIMINATOR_LEN,
        "case {case:?}: expected a {DISCRIMINATOR_LEN}-character discriminator after the \
         provider's name, got {discriminator:?} in {secret_arn:?}"
    );
    assert!(
        discriminator
            .chars()
            .all(|character| character.is_ascii_digit() || ('a'..='f').contains(&character)),
        "case {case:?}: expected the discriminator to be lower-case hex, got {discriminator:?}"
    );
    assert_eq!(
        secrets_manager_suffix.len(),
        SECRETS_MANAGER_SUFFIX_LEN,
        "case {case:?}: expected Secrets Manager's own {SECRETS_MANAGER_SUFFIX_LEN} characters \
         to end the ARN, got {secrets_manager_suffix:?} in {secret_arn:?}"
    );
    assert!(
        secrets_manager_suffix
            .chars()
            .all(|character| character.is_ascii_alphanumeric()),
        "case {case:?}: expected Secrets Manager's suffix to be alphanumeric, got \
         {secrets_manager_suffix:?}"
    );

    // The secret's name is the ARN's tail without that suffix, and it is the provider's name
    // AND the discriminator — never the provider's name alone, which is why a client cannot
    // read the provider's name off the final path segment.
    let tail = secret_arn
        .rsplit_once(":secret:")
        .map(|(_, tail)| tail)
        .unwrap_or_else(|| panic!("case {case:?}: expected a secret ARN, got {secret_arn:?}"));
    let recovered = tail[..tail.len() - (SECRETS_MANAGER_SUFFIX_LEN + 1)].to_string();
    assert!(
        recovered.ends_with(&format!("{name}-{discriminator}")),
        "case {case:?}: stripping Secrets Manager's suffix must recover the provider's name \
         and the discriminator, got {recovered:?}"
    );
    let last_segment = recovered.rsplit('/').next().unwrap_or_default().to_string();
    assert_ne!(
        last_segment, name,
        "case {case:?}: the provider's name is never the whole final path segment of the \
         secret it reports, got {recovered:?}"
    );
    recovered
}

/// (case, the Region the call is signed for, the provider's name) — the rows span the Region
/// and the lengths and character classes `CredentialProviderName` admits, including both bounds
/// of its 1..128 length and a name carrying hyphens of its own.
fn rows() -> Vec<(&'static str, &'static str, String)> {
    vec![
        ("a plain name", "us-west-2", "akcp-probe".to_string()),
        (
            "the shortest name the model admits",
            "us-west-2",
            "a".to_string(),
        ),
        (
            "the longest name the model admits",
            "us-west-2",
            "n".repeat(MAX_PROVIDER_NAME_LEN),
        ),
        (
            "a name carrying hyphens of its own",
            "eu-west-1",
            "team-a-key-provider-2".to_string(),
        ),
        (
            "underscores, digits and upper case",
            "eu-west-1",
            "Provider_9_X".to_string(),
        ),
    ]
}

/// A created provider reports a secret named with the provider's name, a discriminator and
/// Secrets Manager's own suffix; the read reports exactly the same ARN; and the name recovered
/// from it addresses a secret Secrets Manager really holds.
#[tokio::test]
async fn a_managed_secret_is_named_with_a_discriminator_before_the_secrets_manager_suffix() {
    let emulator = Emulator::new();
    for (case, region, name) in rows() {
        let (status, created) = emulator.create_provider(region, &name, "the-key").await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected HTTP 201 from CreateApiKeyCredentialProvider, got {status} \
             ({created})"
        );
        let secret_arn = reported_secret_arn(case, &created);
        let secret_name =
            assert_layout_and_recover_the_secret_name(case, region, &name, &secret_arn);

        // The read reports the one record the create persisted: the same ARN, character for
        // character.
        let (status, read) = emulator.get_provider(region, &name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetApiKeyCredentialProvider, got {status} \
             ({read})"
        );
        assert_eq!(
            reported_secret_arn(case, &read),
            secret_arn,
            "case {case:?}: the read must report the secret the create named"
        );

        // The recovered name addresses the provider's own secret: Secrets Manager answers for
        // it and reports that very name.
        let (status, described) = emulator.describe_secret(region, &secret_name).await;
        assert_eq!(
            (status, described["Name"].as_str()),
            (200, Some(secret_name.as_str())),
            "case {case:?}: expected Secrets Manager to hold the secret the recovered name \
             addresses, got {status} ({described})"
        );
        assert_eq!(
            described["ARN"].as_str(),
            Some(secret_arn.as_str()),
            "case {case:?}: expected that secret to be the one the provider reports, got \
             {described}"
        );
    }
}

/// A provider's name is free again once the provider holding it is deleted, so one name can
/// name two providers over time — and the discriminator is what keeps their secrets apart.
#[tokio::test]
async fn two_providers_of_one_name_carry_different_secrets() {
    let case = "one name, two providers";
    let region = "us-west-2";
    let emulator = Emulator::new();
    let name = "recreated_provider";

    let (status, first) = emulator.create_provider(region, name, "first-key").await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected HTTP 201 from the first create, got {status} ({first})"
    );
    let first_arn = reported_secret_arn(case, &first);
    assert_layout_and_recover_the_secret_name(case, region, name, &first_arn);

    let (status, deleted) = emulator.delete_provider(region, name).await;
    assert_eq!(
        status, 204,
        "case {case:?}: expected HTTP 204 from DeleteApiKeyCredentialProvider, got {status} \
         ({deleted})"
    );

    let (status, second) = emulator.create_provider(region, name, "second-key").await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected HTTP 201 from the second create, got {status} ({second})"
    );
    let second_arn = reported_secret_arn(case, &second);
    assert_layout_and_recover_the_secret_name(case, region, name, &second_arn);

    let prefix = secret_arn_prefix_through_the_name(region, name);
    assert_ne!(
        first_arn[prefix.len()..prefix.len() + DISCRIMINATOR_LEN],
        second_arn[prefix.len()..prefix.len() + DISCRIMINATOR_LEN],
        "case {case:?}: two providers of one name must not share a discriminator, got \
         {first_arn:?} and {second_arn:?}"
    );
}
