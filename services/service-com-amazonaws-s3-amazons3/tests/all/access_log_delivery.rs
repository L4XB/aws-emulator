// SPDX-License-Identifier: CC0-1.0

//! A successful GET must produce a delivery with the ID the reader actually received.
use super::bucket_lifecycle::{create_bucket, put_bucket_policy, router, send, send_bytes};
use smithy_server_runtime::MultiServiceRouter;

const SOURCE: &str = "small-images-east";
const TARGET: &str = "delivery-archive-east";

async fn setup(kind: &str) -> MultiServiceRouter {
    let r = router();
    for bucket in [SOURCE, TARGET] {
        assert_eq!(create_bucket(&r, bucket, None, None).await.status, 200);
    }
    let xml = format!(
        "<BucketLoggingStatus xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
        <LoggingEnabled><TargetBucket>{TARGET}</TargetBucket><TargetPrefix>audit/</TargetPrefix>\
        {kind}</LoggingEnabled></BucketLoggingStatus>"
    );
    let response = send(&r, "PUT", &format!("/{SOURCE}?logging"), &[], &xml).await;
    assert_eq!(response.status, 200, "{:?}", response.body);
    assert_eq!(
        send_bytes(&r, "PUT", &format!("/{SOURCE}/images/item"), &[], b"photo")
            .await
            .status,
        200
    );
    r
}

async fn grant(r: &MultiServiceRouter, source: &str, prefix: &str, account: &str, effect: &str) {
    let statement = serde_json::json!({
        "Effect":effect,"Principal":{"Service":"logging.s3.amazonaws.com"},
        "Action":"s3:PutObject","Resource":format!("arn:aws:s3:::{TARGET}/{prefix}*"),
        "Condition":{"ArnEquals":{"aws:SourceArn":format!("arn:aws:s3:::{source}")},
                     "StringEquals":{"aws:SourceAccount":account}}
    });
    let policy = serde_json::json!({"Version":"2012-10-17","Statement":[statement]}).to_string();
    let reply = put_bucket_policy(r, TARGET, &policy).await;
    assert_eq!(reply.status, 204, "{:?}", reply.body);
}

async fn download(r: &MultiServiceRouter) -> String {
    let got = send(r, "GET", &format!("/{SOURCE}/images/item"), &[], "").await;
    assert_eq!(got.status, 200);
    assert_eq!(got.body.as_ref(), b"photo");
    got.header("x-amz-request-id").unwrap()
}

async fn log_keys(r: &MultiServiceRouter) -> Vec<String> {
    let list = send(r, "GET", &format!("/{TARGET}?list-type=2"), &[], "").await;
    assert_eq!(list.status, 200);
    list.elements("Key")
}

#[tokio::test]
async fn per_request_records_use_the_configured_event_partition() {
    let r = setup(
        "<TargetObjectKeyFormat><PartitionedPrefix><PartitionDateSource>EventTime\
        </PartitionDateSource></PartitionedPrefix></TargetObjectKeyFormat>",
    )
    .await;
    grant(
        &r,
        SOURCE,
        "audit/",
        &engine::emulator_account_id(),
        "Allow",
    )
    .await;
    let mut ids = vec![download(&r).await, download(&r).await];
    assert_ne!(ids[0], ids[1]);
    let keys = log_keys(&r).await;
    assert_eq!(keys.len(), 2);
    for key in &keys {
        assert!(key.starts_with(&format!(
            "audit/{}/us-east-1/{SOURCE}/",
            engine::emulator_account_id()
        )));
        assert!(key.contains("-00-00-00-"));
        let row = send(&r, "GET", &format!("/{TARGET}/{key}"), &[], "").await;
        assert_eq!(row.status, 200);
        let line = std::str::from_utf8(&row.body).unwrap();
        assert_eq!(line.lines().count(), 1);
        assert!(line.contains(" REST.GET.OBJECT images/item "));
        assert!(line.contains("\" 200 - 5 5 "));
        let i = ids
            .iter()
            .position(|id| line.contains(&format!(" {id} REST.GET.OBJECT ")))
            .unwrap();
        ids.remove(i);
    }
    assert!(ids.is_empty());
    assert_eq!(log_keys(&r).await, keys);
}

#[tokio::test]
async fn delivery_uses_destination_grant_and_never_changes_the_read_outcome() {
    let r = setup("<TargetObjectKeyFormat><SimplePrefix/></TargetObjectKeyFormat>").await;
    let account = engine::emulator_account_id().to_string();
    download(&r).await;
    assert!(log_keys(&r).await.is_empty());
    for (source, prefix, owner, effect) in [
        ("other-source", "audit/", account.as_str(), "Allow"),
        (SOURCE, "elsewhere/", account.as_str(), "Allow"),
        (SOURCE, "audit/", "000000000001", "Allow"),
        (SOURCE, "audit/", account.as_str(), "Deny"),
    ] {
        grant(&r, source, prefix, owner, effect).await;
        download(&r).await;
        assert!(log_keys(&r).await.is_empty());
    }
    grant(&r, SOURCE, "audit/", &account, "Allow").await;
    download(&r).await;
    let keys = log_keys(&r).await;
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].matches('/').count(), 1);
    assert!(keys[0].starts_with("audit/"));
    let disabled = send(
        &r,
        "PUT",
        &format!("/{SOURCE}?logging"),
        &[],
        "<BucketLoggingStatus xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"/>",
    )
    .await;
    assert_eq!(disabled.status, 200);
    download(&r).await;
    assert_eq!(log_keys(&r).await, keys);
}
