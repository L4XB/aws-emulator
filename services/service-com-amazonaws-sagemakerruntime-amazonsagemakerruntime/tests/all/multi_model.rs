// SPDX-License-Identifier: CC0-1.0

//! Model selection through the real runtime operation and the local S3 service.

use crate::endpoint_invocation::{Emulator, PAST_IN_SERVICE_DUE};
use serde_json::json;
use service_com_amazonaws_sagemaker_sagemaker::state::model_archive;
use std::sync::Arc;

const BUCKET: &str = "local-estimators";

async fn put(emu: &Emulator, key: &str, bytes: Vec<u8>) {
    let path = if key.is_empty() {
        format!("/{BUCKET}")
    } else {
        format!("/{BUCKET}/{key}")
    };
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("https://s3.us-east-1.amazonaws.com{path}"))
        .header("host", "s3.us-east-1.amazonaws.com")
        .header("content-length", bytes.len())
        .body(bytes::Bytes::from(bytes))
        .unwrap();
    let reply = emu.router.dispatch(request).await;
    assert_eq!(reply.status().as_u16(), 200, "{path} {:?}", reply.body());
}

async fn object(emu: &Emulator, key: &str, bias: i32) {
    let doc = json!({"model":{"intercept":bias,"weights":[3,5],"epochs":1}});
    let bytes = model_archive(&[("model.json".into(), doc.to_string().into_bytes())]).unwrap();
    put(emu, key, bytes).await;
}

async fn setup() -> Emulator {
    let mut emu = Emulator::new();
    emu.router
        .register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&emu.engine),
        ));
    put(&emu, "", Vec::new()).await;
    object(&emu, "fleet/team-a/model.tar.gz", 10).await;
    object(&emu, "fleet/team-b/model.tar.gz", 40).await;
    object(&emu, "shadow/team-a/model.tar.gz", 90).await;
    emu
}

async fn deploy(emu: &Emulator, endpoint: &str, path: &str, multi: bool) {
    deploy_pool(emu, endpoint, path, multi, Some("Disabled")).await;
}

async fn deploy_pool(emu: &Emulator, endpoint: &str, path: &str, multi: bool, cache: Option<&str>) {
    let mut container = json!({
        "Image":"123456789012.dkr.ecr.us-east-1.amazonaws.com/demo:1",
        "ModelDataUrl":format!("s3://{BUCKET}/{path}")
    });
    if multi {
        container["Mode"] = json!("MultiModel");
        if let Some(setting) = cache {
            container["MultiModelConfig"] = json!({"ModelCacheSetting":setting});
        }
    }
    emu.control(
        "CreateModel",
        &json!({"ModelName":endpoint,"PrimaryContainer":container}),
    )
    .await;
    emu.control(
        "CreateEndpointConfig",
        &json!({"EndpointConfigName":endpoint,"ProductionVariants":[{
            "VariantName":"shared","ModelName":endpoint,"InitialInstanceCount":1,
            "InstanceType":"ml.m5.large","InitialVariantWeight":1.0
        }]}),
    )
    .await;
    emu.control(
        "CreateEndpoint",
        &json!({"EndpointName":endpoint,"EndpointConfigName":endpoint}),
    )
    .await;
}

async fn score(emu: &Emulator, endpoint: &str, target: Option<&str>, expected: u16) -> Option<f64> {
    let mut headers = vec![
        ("content-type", "application/json"),
        ("accept", "application/json"),
    ];
    if let Some(key) = target {
        headers.push(("x-amzn-sagemaker-target-model", key));
    }
    let reply = emu
        .invoke(endpoint, &headers, br#"{"instances":[[2,1]]}"#)
        .await;
    assert_eq!(
        reply.status, expected,
        "{endpoint} {target:?} {:?}",
        reply.body
    );
    if expected != 200 {
        assert_eq!(
            reply.error_code(),
            if expected == 424 {
                "ModelError"
            } else {
                "ValidationError"
            }
        );
        return None;
    }
    assert_eq!(reply.headers["x-amzn-invoked-production-variant"], "shared");
    Some(reply.json()["predictions"][0]["score"].as_f64().unwrap())
}

#[tokio::test]
async fn multi_model_routes_relative_targets_without_changing_the_deployment() {
    let emu = setup().await;
    deploy(&emu, "fleet-exact", "fleet/", true).await;
    deploy(&emu, "shadow-pool", "shadow", true).await;
    deploy(&emu, "ordinary", "fleet/team-a/model.tar.gz", false).await;
    tokio::time::sleep(PAST_IN_SERVICE_DUE).await;
    let a = Some("team-a/model.tar.gz");
    let b = Some("team-b/model.tar.gz");
    assert_eq!(score(&emu, "ordinary", None, 200).await, Some(21.0));
    assert_eq!(score(&emu, "fleet-exact", a, 200).await, Some(21.0));
    assert_eq!(score(&emu, "fleet-exact", b, 200).await, Some(51.0));
    assert_eq!(score(&emu, "shadow-pool", a, 200).await, Some(101.0));
    score(&emu, "fleet-exact", Some("absent.tar.gz"), 424).await;
    assert_eq!(score(&emu, "fleet-exact", a, 200).await, Some(21.0));
    object(&emu, "fleet/team-a/model.tar.gz", 300).await;
    assert_eq!(score(&emu, "fleet-exact", a, 200).await, Some(311.0));
    assert_eq!(score(&emu, "fleet-exact", b, 200).await, Some(51.0));
    let model = emu
        .control("DescribeModel", &json!({"ModelName":"fleet-exact"}))
        .await;
    assert_eq!(
        model["PrimaryContainer"]["ModelDataUrl"],
        format!("s3://{BUCKET}/fleet/")
    );
}

#[tokio::test]
async fn multi_model_requires_a_relative_target_and_a_multi_model_container() {
    let emu = setup().await;
    deploy(&emu, "pool", "fleet/", true).await;
    deploy(&emu, "ordinary", "fleet/team-a/model.tar.gz", false).await;
    tokio::time::sleep(PAST_IN_SERVICE_DUE).await;
    for target in [
        None,
        Some("/model.tar.gz"),
        Some("s3://other/model.tar.gz"),
        Some("team-a/"),
        Some("team-a/./model.tar.gz"),
    ] {
        score(&emu, "pool", target, 400).await;
    }
    score(&emu, "ordinary", Some("team-b/model.tar.gz"), 400).await;
    assert_eq!(score(&emu, "ordinary", None, 200).await, Some(21.0));
}

#[tokio::test]
async fn multi_model_caches_only_successful_loads_per_endpoint_and_key() {
    let emu = setup().await;
    deploy_pool(&emu, "default-pool", "fleet/", true, None).await;
    deploy_pool(&emu, "warm-pool", "fleet/", true, Some("Enabled")).await;
    deploy_pool(&emu, "cold-pool", "fleet/", true, Some("Disabled")).await;
    // The second warm endpoint must not see the first endpoint's resident estimator.
    deploy_pool(&emu, "independent", "fleet/", true, Some("Enabled")).await;
    tokio::time::sleep(PAST_IN_SERVICE_DUE).await;
    let a = Some("team-a/model.tar.gz");
    let b = Some("team-b/model.tar.gz");
    let next = Some("team-a/revision-2.tar.gz");
    for name in ["default-pool", "warm-pool", "cold-pool"] {
        assert_eq!(score(&emu, name, a, 200).await, Some(21.0));
        score(&emu, name, next, 424).await;
    }
    // Same-key replacement is a local residency probe. New revisions get distinct names.
    object(&emu, "fleet/team-a/model.tar.gz", 100).await;
    object(&emu, "fleet/team-a/revision-2.tar.gz", 200).await;
    for name in ["default-pool", "warm-pool", "cold-pool", "independent"] {
        let expected = if matches!(name, "cold-pool" | "independent") {
            111.0
        } else {
            21.0
        };
        assert_eq!(score(&emu, name, a, 200).await, Some(expected));
        assert_eq!(score(&emu, name, b, 200).await, Some(51.0));
        assert_eq!(score(&emu, name, next, 200).await, Some(211.0));
    }
}

#[tokio::test]
async fn multi_model_eviction_retains_the_recently_used_estimator() {
    let emu = setup().await;
    deploy_pool(&emu, "bounded", "fleet/", true, Some("Enabled")).await;
    tokio::time::sleep(PAST_IN_SERVICE_DUE).await;
    for i in 0..=8 {
        object(&emu, &format!("fleet/{i}.tar.gz"), i * 10).await;
    }
    for i in 0..8 {
        let key = format!("{i}.tar.gz");
        assert_eq!(
            score(&emu, "bounded", Some(&key), 200).await,
            Some((i * 10 + 11) as f64)
        );
    }
    object(&emu, "fleet/0.tar.gz", 100).await;
    object(&emu, "fleet/1.tar.gz", 200).await;
    for (key, expected) in [("0", 11.0), ("8", 91.0), ("1", 211.0), ("0", 11.0)] {
        let name = format!("{key}.tar.gz");
        assert_eq!(
            score(&emu, "bounded", Some(&name), 200).await,
            Some(expected)
        );
    }
}
