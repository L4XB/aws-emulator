// SPDX-License-Identifier: CC0-1.0

//! The SYNTAX of a Kubernetes label KEY, and where that syntax is judged: `CreateInputSource`.
//!
//! The rule under test: the KEYS of `resourceConfiguration.eks.labelSelector.matchLabels` are
//! held to the constraints the modelled key shape declares — `@length` 1..317 and `@pattern`
//! `^([a-z0-9]([-a-z0-9.]*[a-z0-9])?/)?[A-Za-z0-9]([-A-Za-z0-9_.]*[A-Za-z0-9])?$`
//! (`smithy_query(query="shape", shape="EksLabelMap,EksLabelKey")`) — and a key outside them
//! is refused 400 `ValidationException` with the counted envelope over one clause naming that
//! MAP member and what a key of it has to satisfy, with nothing written: the refused service
//! still lists no input source, and the same call with the key's lawful neighbour is then
//! served and round-trips through `ListInputSources` unchanged.
//!
//! Why a handler applies it at all: a map's KEY is the one part of a shape the generated
//! schemas do not carry, so the validating walk in front of every handler judges a `matchLabels`
//! entry against the VALUE shape alone and reports nothing about the key it arrived under. It
//! is also the one position inside this service's `resourceConfiguration` union reported by its
//! member path rather than by the union's own choice verdict: a key is no instance of an
//! alternative, it is the name an entry of one arrived under.
//!
//! The suites are TABLES over the classes of break the key shape defines — the length floor,
//! the length ceiling, and each character class the expression does not admit in each of its
//! two segments — beside the lawful keys of the same classes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::test_configuration::{assert_refusal, call, create_service, emulator, REGION};

/// The modelled routes this suite drives.
const CREATE_INPUT_SOURCE: &str = "/v2/create-input-source";
const LIST_INPUT_SOURCES: &str = "/v2/list-input-sources";

/// The longest a label key may be: `EksLabelKey`'s `@length` maximum.
const EKS_LABEL_KEY_MAX_LENGTH: usize = 317;

/// The whole message such a refusal states: the counted envelope over one clause naming the map
/// member by its whole path and, inside it, every requirement a key of that map has to satisfy —
/// the `@length` bounds the model declares and the expression, quoted without the anchors a
/// whole-value expression wraps it in.
const MAP_KEY_MESSAGE: &str = "1 validation error detected: Value at \
                               'resourceConfiguration.eks.labelSelector.matchLabels' failed to \
                               satisfy constraint: Map keys must satisfy constraint: [Member \
                               must have length less than or equal to 317, Member must have \
                               length greater than or equal to 1, Member must satisfy regular \
                               expression pattern: \
                               ([a-z0-9]([-a-z0-9.]*[a-z0-9])?/)?[A-Za-z0-9]([-A-Za-z0-9_.]*\
                               [A-Za-z0-9])?]";

/// The ARN of an Amazon EKS cluster of this account, which is what an `eks` configuration
/// discovers from. No Amazon EKS is mounted beside this service here, so nothing is refused on
/// the cluster itself (`tests/all/../../core/router` holds the suite that pins that), which is
/// exactly what lets these rows turn on the label keys alone.
fn cluster_arn() -> String {
    format!(
        "arn:aws:eks:{REGION}:{}:cluster/storefront",
        engine::emulator_account_id()
    )
}

/// An `eks` configuration whose selector matches `labels`.
fn configuration(labels: Value) -> Value {
    json!({
        "eks": {
            "clusterArn": cluster_arn(),
            "namespaces": ["storefront"],
            "labelSelector": {"matchLabels": labels},
        }
    })
}

/// One label map, as a request states it, from `(key, value)` pairs.
fn labels(pairs: &[(&str, &str)]) -> Value {
    let mut map = serde_json::Map::new();
    for (key, value) in pairs {
        map.insert((*key).to_string(), json!(value));
    }
    Value::Object(map)
}

/// `CreateInputSource` for `service_arn` with `configuration`.
async fn create_source(
    router: &MultiServiceRouter,
    service_arn: &str,
    configuration: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        CREATE_INPUT_SOURCE,
        Some(json!({
            "serviceArn": service_arn,
            "resourceConfiguration": configuration,
        })),
    )
    .await
}

/// The `inputSourceSummaries` `ListInputSources` reports for `service_arn`, paged to its end.
async fn listed_sources(router: &MultiServiceRouter, case: &str, service_arn: &str) -> Vec<Value> {
    let mut summaries: Vec<Value> = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut uri = format!("{LIST_INPUT_SOURCES}?serviceArn={service_arn}");
        if let Some(token) = &next {
            uri.push_str(&format!("&nextToken={token}"));
        }
        let (status, body) = call(router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: listing the input sources expected HTTP 200, got {status} {body:?}"
        );
        summaries.extend(
            body["inputSourceSummaries"]
                .as_array()
                .cloned()
                .unwrap_or_default(),
        );
        match body["nextToken"].as_str() {
            Some(token) => next = Some(token.to_string()),
            None => return summaries,
        }
    }
}

/// The keys the modelled key shape does NOT admit, one row per class of break.
///
/// SOURCE: the key shape's own constraints — `@length` 1..317 bounds the first two rows, and
/// each remaining row breaks the expression in one way: an uppercase letter or an underscore in
/// the lowercase-only DNS-subdomain prefix, a prefix whose last character is not alphanumeric, a
/// name that opens or closes on a character the expression admits only inside it, a second
/// separator, and characters in no class at all.
fn malformed_keys() -> Vec<(&'static str, String)> {
    let mut rows: Vec<(&'static str, String)> = vec![
        ("a key below the length minimum", String::new()),
        (
            "a key one character past the length maximum",
            format!(
                "{}/{}",
                "a".repeat(EKS_LABEL_KEY_MAX_LENGTH - 63),
                "b".repeat(63)
            ),
        ),
        ("an uppercase letter in the prefix", "Example.com/tier".to_string()),
        ("an underscore in the prefix", "example_com/tier".to_string()),
        ("a prefix ending in a dot", "example./tier".to_string()),
        ("a name opening on a hyphen", "-tier".to_string()),
        ("a name closing on a dot", "tier.".to_string()),
        ("a second separator", "example.com/app/tier".to_string()),
    ];
    for (case, character) in [
        ("a key holding a space", ' '),
        ("a key holding a colon", ':'),
        ("a key holding an asterisk", '*'),
        ("a key holding a comma", ','),
    ] {
        rows.push((case, format!("ti{character}er")));
    }
    rows
}

/// The keys it DOES admit, which the same rule has to keep serving.
///
/// SOURCE: the same constraints read the other way — a bare name, each character class the
/// expression admits inside a name, a lowercase prefix with the digits and hyphens its own class
/// allows, and the two ends of the `@length` range.
fn lawful_keys() -> Vec<(&'static str, String)> {
    vec![
        ("a bare name", "tier".to_string()),
        ("a single character", "a".to_string()),
        ("a name holding every admitted class", "A-b_1.2Z".to_string()),
        ("a lowercase DNS subdomain prefix", "example.com/tier".to_string()),
        (
            "a prefix holding digits and hyphens",
            "my-app-1.example.com/tier".to_string(),
        ),
        (
            "a key at the length maximum",
            format!(
                "{}/{}",
                "a".repeat(EKS_LABEL_KEY_MAX_LENGTH - 64),
                "b".repeat(63)
            ),
        ),
    ]
}

/// RULE: a `matchLabels` key outside the modelled key shape is refused with the clause naming
/// that map member and what a key of it has to satisfy — whichever key broke whichever of its
/// constraints — and nothing is written, so the service still lists no input source.
#[tokio::test]
async fn a_label_key_outside_its_modelled_shape_is_refused_with_the_map_key_clause() {
    let router = emulator();
    let case = "the label key grammar";
    let service_arn = create_service(&router, case, "LabelKeyGrammarService", None).await;

    for (row, key) in malformed_keys() {
        let (status, body) = create_source(
            &router,
            &service_arn,
            configuration(labels(&[(key.as_str(), "web")])),
        )
        .await;
        assert_refusal(row, status, &body, 400, "ValidationException", MAP_KEY_MESSAGE);

        let listed = listed_sources(&router, row, &service_arn).await;
        assert!(
            listed.is_empty(),
            "case {row:?}: a refused create must store no input source, got {listed:?}"
        );
    }
}

/// RULE: the same rule read the other way — a key the shape admits is served and round-trips
/// through `ListInputSources` exactly as it was sent, prefix and all.
#[tokio::test]
async fn a_label_key_the_shape_admits_round_trips_through_the_listing() {
    let router = emulator();
    let case = "the lawful label keys";

    for (index, (row, key)) in lawful_keys().into_iter().enumerate() {
        // One service per row, so what a row's create stores is read on that row alone.
        let service_arn = create_service(
            &router,
            case,
            &format!("LawfulLabelKeyService{index}"),
            None,
        )
        .await;
        let sent = labels(&[(key.as_str(), "web")]);
        let (status, body) =
            create_source(&router, &service_arn, configuration(sent.clone())).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected the create to be served, got {status} {body:?}"
        );

        let listed = listed_sources(&router, row, &service_arn).await;
        assert_eq!(
            listed.len(),
            1,
            "case {row:?}: expected the one created source to be listed, got {listed:?}"
        );
        let reported = &listed[0];
        assert_eq!(
            reported["type"].as_str(),
            Some("EKS"),
            "case {row:?}: expected the source to be reported as an EKS source, got {reported:?}"
        );
        assert_eq!(
            reported["eks"]["clusterArn"].as_str(),
            Some(cluster_arn().as_str()),
            "case {row:?}: expected the cluster as sent, got {reported:?}"
        );
        assert_eq!(
            reported["eks"]["namespaces"],
            json!(["storefront"]),
            "case {row:?}: expected the namespaces as sent, got {reported:?}"
        );
        assert_eq!(
            reported["eks"]["labelSelector"]["matchLabels"], sent,
            "case {row:?}: expected the label map as sent, got {reported:?}"
        );
    }
}

/// RULE: a key that breaks the grammar is refused even where the request ALSO breaks something
/// the validating walk reports — and a well-formed selector carrying no `matchLabels` at all
/// has no key to judge.
#[tokio::test]
async fn the_key_grammar_is_applied_wherever_a_label_map_arrives() {
    let router = emulator();
    let case = "the label map positions";
    let service_arn = create_service(&router, case, "LabelKeyPositionService", None).await;

    // (case, the label map the request carried, the refusal it earns)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "a refused key beside an admitted one",
            labels(&[("tier", "web"), ("Example.com/tier", "web")]),
            Some(MAP_KEY_MESSAGE),
        ),
        (
            "an empty label map, which carries no key",
            Value::Object(serde_json::Map::new()),
            None,
        ),
    ];

    for (row, map, refusal) in rows {
        let (status, body) = create_source(&router, &service_arn, configuration(map)).await;
        match refusal {
            Some(message) => {
                assert_refusal(row, status, &body, 400, "ValidationException", message);
            }
            None => assert_eq!(
                status, 200,
                "case {row:?}: expected the create to be served, got {status} {body:?}"
            ),
        }
    }

    // A selector stating only `matchExpressions` carries no map at all: its own `key` member is
    // a structure member the validating walk reports on, not a map key.
    let (status, body) = create_source(
        &router,
        &service_arn,
        json!({
            "eks": {
                "clusterArn": cluster_arn(),
                "namespaces": ["storefront"],
                "labelSelector": {
                    "matchExpressions": [{"key": "tier", "operator": "EXISTS"}],
                },
            }
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a selector carrying no matchLabels has no key to judge, got {status} \
         {body:?}"
    );
}
