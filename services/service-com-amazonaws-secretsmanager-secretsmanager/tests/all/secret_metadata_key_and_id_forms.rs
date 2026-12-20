// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the KMS key a secret's metadata reports, for which forms of
//! a `SecretId` resolve, and for how the two filter keys that search text find a
//! value — driven over the wire through the multi-service router.
//!
//! The rules under test:
//!
//! * a REPLICA "is encrypted with the KMS key" its own Region named
//!   (`ReplicaRegionType$KmsKeyId`, this service's Smithy model), and names one
//!   either way — "if you don't include this field, Secrets Manager uses
//!   `aws/secretsmanager`" — so every projection of a secret's metadata reports
//!   that key, the managed one in the alias form its replication status reports;
//!   a secret created without naming a key names none and reports none;
//! * a `SecretId` is "the ARN or name of the secret", and the partial ARN is the
//!   complete one WITHOUT the hyphen and six characters the service appends, so an
//!   identifier that already ends in a hyphen and six of the characters the service
//!   draws those from is a COMPLETE ARN and resolves only as one. It is why "[d]o
//!   not end your secret name with a hyphen followed by six characters"
//!   (`CreateSecretRequest$Name`): the partial ARN of a secret named that way names
//!   nothing, and is answered `ResourceNotFoundException`;
//! * the two filter keys that search text read the VALUE as words, since `all`
//!   "[b]reaks the filter value string into words and then searches all attributes
//!   for matches" (`Filter$Key`), and every one of those words has to be found —
//!   `description` is a "Prefix match" and finds a word that a word of the
//!   description starts with, while `all` states no prefix and finds a word
//!   wherever it occurs in an attribute. Neither is case-sensitive.
//!
//! Every test is a TABLE over the class its rule generalises: which Region named the
//! key and what it named, the characters a secret's name ends in and the form the
//! request addresses it by, and the filter key, the separators inside the value and
//! where in the attribute the value is found.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_secretsmanager_secretsmanager::state::{
    ARN_SUFFIX_LEN, DEFAULT_KMS_KEY_ALIAS, SECRET_NOT_FOUND_MESSAGE,
};
use service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

// Every write that creates a version names it, so the setup below stakes one; the
// helper is the test binary's own (see `secret_client_request_token`).
use crate::secret_client_request_token::with_staked_version;

/// The Region every secret below is created in, and the Region a replica of one is
/// placed in: a replica lives in a Region other than its primary's.
const PRIMARY_REGION: &str = "us-west-2";
const REPLICA_REGION: &str = "us-east-1";

/// A fresh emulator holding only this service, reachable in any Region.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// POST one `awsJson1_1` operation signed for `region`.
    async fn call_in(&self, region: &str, operation: &str, body: &Value) -> (u16, Value) {
        let body = with_staked_version(operation, body);
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://secretsmanager.{region}.amazonaws.com/"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("secretsmanager.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{region}/secretsmanager/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=deadbeef"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body is serializable"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One operation signed for `region` that must succeed.
    async fn ok_in(&self, region: &str, operation: &str, body: Value, case: &str) -> Value {
        let (status, parsed) = self.call_in(region, operation, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from {operation} in {region}, got {status} with body \
             {parsed}"
        );
        parsed
    }

    /// One operation in the primary's Region that must succeed.
    async fn ok(&self, operation: &str, body: Value, case: &str) -> Value {
        self.ok_in(PRIMARY_REGION, operation, body, case).await
    }

    /// Create a secret in the primary Region holding one value, and answer its ARN.
    async fn create(&self, name: &str, kms_key_id: Option<&str>, case: &str) -> String {
        let mut body = json!({"Name": name, "SecretString": "stored"});
        if let Some(key) = kms_key_id {
            body["KmsKeyId"] = json!(key);
        }
        let created = self.ok("CreateSecret", body, case).await;
        text(&created, "ARN", case)
    }

    /// The `KmsKeyId` the two metadata projections of `name` report in `region` —
    /// `DescribeSecret` and that secret's `ListSecrets` entry — asserted to agree,
    /// since they project the same stored key.
    async fn reported_key(&self, region: &str, name: &str, case: &str) -> Option<String> {
        let described = self
            .ok_in(region, "DescribeSecret", json!({"SecretId": name}), case)
            .await;
        let listed = self
            .ok_in(region, "ListSecrets", json!({}), case)
            .await;
        let entry = listed
            .get("SecretList")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no SecretList in {listed}"))
            .iter()
            .find(|entry| entry.get("Name").and_then(Value::as_str) == Some(name))
            .unwrap_or_else(|| panic!("case {case:?}: {name} is not listed in {listed}"))
            .clone();
        let from_describe = member(&described, "KmsKeyId");
        let from_list = member(&entry, "KmsKeyId");
        assert_eq!(
            from_describe, from_list,
            "case {case:?}: DescribeSecret reported KmsKeyId {from_describe:?} and the \
             ListSecrets entry {from_list:?}; the two project the same key"
        );
        from_describe
    }

    /// The names `ListSecrets` answers in the primary Region for `filters`, in the
    /// order it answers them.
    async fn filtered(&self, filters: &Value, case: &str) -> Vec<String> {
        let listed = self
            .ok("ListSecrets", json!({"Filters": filters.clone()}), case)
            .await;
        listed
            .get("SecretList")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no SecretList in {listed}"))
            .iter()
            .map(|entry| text(entry, "Name", case))
            .collect()
    }
}

/// A required string member of a response body.
fn text(parsed: &Value, name: &str, case: &str) -> String {
    parsed
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no {name} in {parsed}"))
        .to_string()
}

/// A string member of a JSON object, or `None` when the response omits it.
fn member(parsed: &Value, name: &str) -> Option<String> {
    parsed.get(name).and_then(Value::as_str).map(str::to_string)
}

/// The partial ARN of `arn`: the complete one without the hyphen and the
/// [`ARN_SUFFIX_LEN`] characters the service appends to the secret's name.
fn partial_arn(arn: &str) -> String {
    arn[..arn.len() - (ARN_SUFFIX_LEN + 1)].to_string()
}

/// One row of the KMS-key table: the case, the key the create names, the key the
/// replica Region names, what the primary must report, and what the replica must
/// report.
type KeyRow = (
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
    &'static str,
);

#[tokio::test]
async fn the_kms_key_a_secret_reports_is_the_one_its_own_region_named() {
    let emulator = Emulator::new();
    // The rows run over which side named a key and what it named: nothing, the
    // managed key's alias, and the empty string the model documents as naming it
    // ("If you don't include this field, Secrets Manager uses `aws/secretsmanager`",
    // `ReplicaRegionType$KmsKeyId`).
    //
    // (the case, the key the create names, the key the replica Region names,
    //  what the primary reports, what the replica reports)
    let rows: &[KeyRow] = &[
        (
            "neither side names a key",
            None,
            None,
            None,
            DEFAULT_KMS_KEY_ALIAS,
        ),
        (
            "the replica Region names the managed key's alias",
            None,
            Some(DEFAULT_KMS_KEY_ALIAS),
            None,
            DEFAULT_KMS_KEY_ALIAS,
        ),
        (
            "the replica Region names the empty string",
            None,
            Some(""),
            None,
            DEFAULT_KMS_KEY_ALIAS,
        ),
        (
            "the create names the managed key's alias",
            Some(DEFAULT_KMS_KEY_ALIAS),
            None,
            Some(DEFAULT_KMS_KEY_ALIAS),
            DEFAULT_KMS_KEY_ALIAS,
        ),
    ];

    for (index, (case, created_with, replica_key, primary_reports, replica_reports)) in
        rows.iter().enumerate()
    {
        let name = format!("keyed/{index}");
        emulator.create(&name, *created_with, case).await;
        let replica = match replica_key {
            Some(key) => json!({"Region": REPLICA_REGION, "KmsKeyId": key}),
            None => json!({"Region": REPLICA_REGION}),
        };
        emulator
            .ok(
                "ReplicateSecretToRegions",
                json!({"SecretId": &name, "AddReplicaRegions": [replica]}),
                case,
            )
            .await;

        let reported = emulator.reported_key(PRIMARY_REGION, &name, case).await;
        assert_eq!(
            reported.as_deref(),
            *primary_reports,
            "case {case:?}: expected the primary to report KmsKeyId {primary_reports:?}, got \
             {reported:?}"
        );
        let reported = emulator.reported_key(REPLICA_REGION, &name, case).await;
        assert_eq!(
            reported.as_deref(),
            Some(*replica_reports),
            "case {case:?}: expected the replica to report KmsKeyId {replica_reports:?}, got \
             {reported:?}"
        );
    }
}

#[tokio::test]
async fn only_a_name_a_complete_arn_and_the_partial_arn_resolve_a_secret() {
    // The rows run over what a secret's NAME ends in, which is what decides whether
    // the identifier built by cutting the hyphen and six characters off its ARN is
    // still a partial ARN or is itself a complete one. The service draws those six
    // from letters and digits, so a name ending in a hyphen and six characters
    // OUTSIDE that set, or in a hyphen and some other number of them, leaves the
    // partial form unambiguous.
    //
    // (the case, the secret's name, whether its partial ARN names it)
    let rows: &[(&str, &str, bool)] = &[
        ("a name no trailing characters end", "lookup/plain", true),
        (
            "a name ending in a hyphen and six lower-case letters",
            "lookup-abcdef",
            false,
        ),
        (
            "a name ending in a hyphen and six letters and digits of mixed case",
            "lookup-Ab12Cd",
            false,
        ),
        (
            "a name ending in a hyphen and five characters",
            "lookup-abcde",
            true,
        ),
        (
            "a name ending in a hyphen and seven characters",
            "lookup-abcdefg",
            true,
        ),
        (
            "a name ending in a hyphen and six characters one of which is a dot",
            "lookup-ab.cde",
            true,
        ),
    ];

    for (case, name, partial_resolves) in rows {
        let emulator = Emulator::new();
        let arn = emulator.create(name, None, case).await;
        let partial = partial_arn(&arn);

        // The two forms that always name the secret.
        for (form, secret_id) in [("its name", (*name).to_string()), ("its complete ARN", arn.clone())]
        {
            for operation in ["DescribeSecret", "GetSecretValue"] {
                let case = format!("{case}, {operation} by {form}");
                let answered = emulator
                    .ok(operation, json!({"SecretId": &secret_id}), &case)
                    .await;
                assert_eq!(
                    text(&answered, "ARN", &case),
                    arn,
                    "case {case:?}: expected the stored secret's ARN, got {answered}"
                );
            }
        }

        // And the partial form, which names it only while it is one.
        for operation in ["DescribeSecret", "GetSecretValue"] {
            let case = format!("{case}, {operation} by the partial ARN {partial}");
            let (status, answered) = emulator
                .call_in(PRIMARY_REGION, operation, &json!({"SecretId": &partial}))
                .await;
            if *partial_resolves {
                assert_eq!(
                    (status, text(&answered, "ARN", &case)),
                    (200, arn.clone()),
                    "case {case:?}: expected the partial ARN to name the secret, got {status} \
                     {answered}"
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?}: an identifier ending in a hyphen and six of the service's own \
                 characters is a complete ARN and names no secret, got {status} {answered}"
            );
            let code = member(&answered, "__type").unwrap_or_default();
            let code = code.rsplit(['#', '/']).next().unwrap_or_default().to_string();
            assert_eq!(
                (code.as_str(), member(&answered, "Message").unwrap_or_default().as_str()),
                ("ResourceNotFoundException", SECRET_NOT_FOUND_MESSAGE),
                "case {case:?}: expected the not-found class and sentence, got {answered}"
            );
        }
    }
}

#[tokio::test]
async fn the_text_filter_keys_search_for_every_word_of_their_value() {
    let emulator = Emulator::new();
    // Two secrets whose descriptions, names and tags carry the searched words after
    // several kinds of separator — a space, a hyphen, a dot and a slash — so a row
    // exercises the WORD as the unit a search names, whatever joins it to its
    // neighbours.
    let alpha = "search-all/alpha";
    let zeta = "search-all/zeta";
    emulator
        .ok(
            "CreateSecret",
            json!({
                "Name": alpha,
                "SecretString": "stored",
                "Description": "alpha beta-gamma delta.epsilon",
                "Tags": [{"Key": "team", "Value": "platform-core"}],
            }),
            "seed alpha",
        )
        .await;
    emulator
        .ok(
            "CreateSecret",
            json!({
                "Name": zeta,
                "SecretString": "stored",
                "Description": "reporting Database login",
            }),
            "seed zeta",
        )
        .await;

    // (the case, the filter key, its value, the names it must select in name order)
    let rows: &[(&str, &str, &str, &[&str])] = &[
        (
            "description, two of its words joined by a hyphen",
            "description",
            "beta-gamma",
            &[alpha],
        ),
        (
            "description, two of its words joined by a dot",
            "description",
            "delta.epsilon",
            &[alpha],
        ),
        (
            "description, two of its words in the other order",
            "description",
            "epsilon alpha",
            &[alpha],
        ),
        (
            "description, one word it carries beside one nothing describes",
            "description",
            "gamma omega",
            &[],
        ),
        (
            "description, the middle of one of its words",
            "description",
            "psilon",
            &[],
        ),
        (
            "description, a word written in another case",
            "description",
            "GAMMA",
            &[alpha],
        ),
        (
            "all, the middle of a word of the description",
            "all",
            "psilon",
            &[alpha],
        ),
        (
            "all, a value spanning a tag value and the name",
            "all",
            "platform-alpha",
            &[alpha],
        ),
        (
            "all, a word of the description in another case",
            "all",
            "GAMMA",
            &[alpha],
        ),
        (
            "all, two words no one secret carries together",
            "all",
            "database alpha",
            &[],
        ),
        (
            "all, a word both names carry",
            "all",
            "search",
            &[alpha, zeta],
        ),
    ];

    for (case, key, value, expected) in rows {
        let expected: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
        let filters = json!([{"Key": key, "Values": [value]}]);
        let selected = emulator.filtered(&filters, case).await;
        assert_eq!(
            selected, expected,
            "case {case:?}: the filter {filters} selected {selected:?}, expected {expected:?}"
        );
    }
}
