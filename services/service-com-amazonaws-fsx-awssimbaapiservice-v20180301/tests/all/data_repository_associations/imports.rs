// SPDX-License-Identifier: CC0-1.0

//! Black-box metadata imports through the in-process S3 and FSx services.

use super::*;

const BUCKET: &str = "sample-fsx-images";
const ROOT: &str = "s3://sample-fsx-images/frames/";

async fn put(env: &Emulator, key: &str, data: &'static str) {
    let resp = env
        .router
        .dispatch(
            http::Request::builder()
                .method("PUT")
                .uri(format!("https://s3.{REGION}.amazonaws.com/{BUCKET}/{key}"))
                .header("host", format!("s3.{REGION}.amazonaws.com"))
                .header("authorization", S3_AUTH)
                .body(bytes::Bytes::from_static(data.as_bytes()))
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), 200);
}

async fn setup() -> (Emulator, String) {
    let env = emulator().await;
    assert_eq!(create_bucket(&env.router, BUCKET).await, 200);
    let fs = lustre_file_system(&env).await;
    assert_eq!(
        create_association(&env.router, &fs, "/input", ROOT).await.0,
        200
    );
    assert_eq!(
        create_association(
            &env.router,
            &fs,
            "/review",
            "s3://sample-fsx-images/review/"
        )
        .await
        .0,
        200
    );
    tokio::time::sleep(PAST_TRANSITION).await;
    (env, fs)
}

fn job(fs: &str, paths: Value) -> Value {
    let mut req = json!({"FileSystemId":fs,"Type":"IMPORT_METADATA_FROM_REPOSITORY","Report":{"Enabled":false}});
    if !paths.is_null() {
        req["Paths"] = paths;
    }
    with_client_request_token(&req)
}

async fn start(env: &Emulator, req: &Value) -> Value {
    ok(&env.router, "CreateDataRepositoryTask", req).await["DataRepositoryTask"].clone()
}

async fn finish(env: &Emulator, id: &Value) -> Value {
    tokio::time::sleep(Duration::from_millis(1150)).await;
    let result = ok(
        &env.router,
        "DescribeDataRepositoryTasks",
        &json!({"TaskIds":[id]}),
    )
    .await;
    assert_eq!(result["DataRepositoryTasks"].as_array().unwrap().len(), 1);
    result["DataRepositoryTasks"][0].clone()
}

async fn success(env: &Emulator, req: &Value, count: i64) {
    let task = start(env, req).await;
    assert_eq!(task["Status"]["SucceededCount"], 0);
    let observed = finish(env, &task["TaskId"]).await;
    assert_eq!(observed["Lifecycle"], "SUCCEEDED", "{observed}");
    assert_eq!(observed["Status"]["TotalCount"], count);
    assert_eq!(observed["Status"]["SucceededCount"], count);
    assert_eq!(observed["Status"]["FailedCount"], 0);
    assert_eq!(start(env, req).await, observed);
}

#[tokio::test]
async fn import_is_scoped_deduplicated_and_incremental() {
    let (env, fs) = setup().await;
    for key in [
        "frames/set/a",
        "frames/set/b",
        "frames/set-old/x",
        "frames-old/c",
        "review/d",
    ] {
        put(&env, key, "old").await;
    }
    let nested = format!("{ROOT}set");
    let paths = json!([nested, format!("{ROOT}set/a"), nested]);
    success(&env, &job(&fs, paths.clone()), 2).await;
    success(&env, &job(&fs, paths), 0).await;
    put(&env, "frames/set/b", "new").await;
    success(&env, &job(&fs, json!([ROOT])), 2).await;
    success(&env, &job(&fs, Value::Null), 1).await;
    success(&env, &job(&fs, Value::Null), 0).await;
}

#[tokio::test]
async fn import_rejects_unlinked_paths_without_partial_updates() {
    let (env, fs) = setup().await;
    put(&env, "frames/item", "test").await;
    let req = job(&fs, json!([ROOT, "s3://sample-fsx-images/frames-old/"]));
    let task = start(&env, &req).await;
    let observed = finish(&env, &task["TaskId"]).await;
    assert_eq!(observed["Lifecycle"], "FAILED");
    assert!(observed["FailureDetails"]["Message"].is_string());
    assert_eq!(observed["Status"]["SucceededCount"], 0);
    success(&env, &job(&fs, json!([ROOT])), 1).await;
}

#[tokio::test]
async fn canceled_import_does_not_change_the_next_import() {
    let (env, fs) = setup().await;
    put(&env, "frames/a", "a").await;
    let req = job(&fs, json!([ROOT]));
    let task = start(&env, &req).await;
    ok(
        &env.router,
        "CancelDataRepositoryTask",
        &json!({"TaskId":task["TaskId"]}),
    )
    .await;
    let observed = finish(&env, &task["TaskId"]).await;
    assert_eq!(observed["Lifecycle"], "CANCELED");
    assert_eq!(observed["Status"]["SucceededCount"], 0);
    success(&env, &job(&fs, json!([ROOT])), 1).await;
}

#[tokio::test]
async fn import_reads_every_page_without_recognizing_a_neighboring_prefix() {
    let (env, fs) = setup().await;
    for n in 0..259 {
        put(&env, &format!("frames/image-{n:03}"), "frame").await;
    }
    put(&env, "frames-old/image-001", "other").await;
    success(&env, &job(&fs, json!([ROOT])), 259).await;
    put(&env, "frames/image-258", "later").await;
    success(&env, &job(&fs, json!([ROOT])), 1).await;
}

#[tokio::test]
async fn import_has_no_effect_on_another_file_system_linked_to_the_same_keys() {
    let (env, fs) = setup().await;
    let second = lustre_file_system(&env).await;
    assert_ne!(second, fs);
    assert_eq!(
        create_association(&env.router, &second, "/other", ROOT)
            .await
            .0,
        200
    );
    put(&env, "frames/review", "sample").await;
    tokio::time::sleep(PAST_TRANSITION).await;
    success(&env, &job(&fs, json!([ROOT])), 1).await;
    success(&env, &job(&second, json!([ROOT])), 1).await;
    success(&env, &job(&fs, json!([ROOT])), 0).await;
}

#[tokio::test]
async fn deleting_an_association_while_importing_fails_the_whole_batch() {
    let (env, fs) = setup().await;
    put(&env, "frames/f", "source").await;
    put(&env, "review/g", "review").await;
    let links = associations_of(&env.router, &fs).await;
    let target = links
        .iter()
        .find(|r| r["FileSystemPath"] == "/review")
        .unwrap();
    let task = start(&env, &job(&fs, Value::Null)).await;
    ok(
        &env.router,
        "DeleteDataRepositoryAssociation",
        &json!({
            "AssociationId":target["AssociationId"],"DeleteDataInFileSystem":false
        }),
    )
    .await;
    let observed = finish(&env, &task["TaskId"]).await;
    assert_eq!(observed["Lifecycle"], "FAILED");
    assert_eq!(observed["Status"]["SucceededCount"], 0);
    success(&env, &job(&fs, json!([ROOT])), 1).await;
}

async fn auto(batch: bool, events: Value) -> (Emulator, String) {
    let env = emulator().await;
    assert_eq!(create_bucket(&env.router, BUCKET).await, 200);
    let fs = lustre_file_system(&env).await;
    put(&env, "frames/pre", "before").await;
    put(&env, "frames-old/pre", "other").await;
    let req = json!({"FileSystemId":fs,"FileSystemPath":"/in","DataRepositoryPath":ROOT,
        "BatchImportMetaDataOnCreate":batch,"S3":{"AutoImportPolicy":{"Events":events}}});
    ok(
        &env.router,
        "CreateDataRepositoryAssociation",
        &with_client_request_token(&req),
    )
    .await;
    tokio::time::sleep(PAST_TRANSITION).await;
    assert_eq!(associations_of(&env.router, &fs).await.len(), 1);
    (env, fs)
}

fn files(env: &Emulator) -> std::collections::BTreeMap<String, (String, i64)> {
    let state =
        service_com_amazonaws_fsx_awssimbaapiservice_v20180301::state::service_state(&*env.engine)
            .unwrap();
    let store = state.lock();
    assert_eq!(store.data_repository_associations.len(), 1);
    store
        .data_repository_associations
        .values()
        .next()
        .unwrap()
        .file_metadata()
}

async fn delete(env: &Emulator, key: &str) {
    let request = http::Request::builder()
        .method("DELETE")
        .uri(format!("https://s3.{REGION}.amazonaws.com/{BUCKET}/{key}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", S3_AUTH)
        .body(bytes::Bytes::new())
        .unwrap();
    assert_eq!(env.router.dispatch(request).await.status(), 204);
}

#[tokio::test]
async fn initial_then_new_changed_and_deleted_are_visible_without_a_manual_task() {
    let (env, fs) = auto(true, json!(["NEW", "CHANGED", "DELETED"])).await;
    assert_eq!(files(&env).len(), 1);
    assert_eq!(files(&env)["/in/pre"].1, 6);
    put(&env, "frames/sub/file", "a").await;
    let before = files(&env);
    assert_eq!(before.len(), 2);
    put(&env, "frames/sub/file", "b").await;
    assert_ne!(files(&env)["/in/sub/file"].0, before["/in/sub/file"].0);
    put(&env, "frames-old/add", "ignore").await;
    delete(&env, "frames/pre").await;
    assert_eq!(files(&env).len(), 1);
    assert_eq!(files(&env)["/in/sub/file"].1, 1);
    success(&env, &job(&fs, json!([ROOT])), 0).await;
}

#[tokio::test]
async fn new_only_neither_backfills_nor_overwrites_nor_deletes() {
    let (env, _) = auto(false, json!(["NEW"])).await;
    assert!(files(&env).is_empty());
    put(&env, "frames/new", "a").await;
    let first = files(&env);
    assert_eq!(first.len(), 1);
    put(&env, "frames/new", "longer").await;
    assert_eq!(files(&env), first);
    delete(&env, "frames/new").await;
    assert_eq!(files(&env), first);
}

#[tokio::test]
async fn a_stale_manual_listing_cannot_resurrect_a_deleted_file() {
    let (env, fs) = auto(true, json!(["DELETED"])).await;
    let task = start(&env, &job(&fs, json!([ROOT]))).await;
    delete(&env, "frames/pre").await;
    let observed = finish(&env, &task["TaskId"]).await;
    assert_eq!(observed["Lifecycle"], "FAILED");
    assert_eq!(observed["Status"]["SucceededCount"], 0);
    assert!(files(&env).is_empty());
}

#[tokio::test]
async fn change_only_preserves_unseen_and_deleted_keys() {
    let (env, _) = auto(true, json!(["CHANGED"])).await;
    put(&env, "frames/new", "new").await;
    put(&env, "frames/pre", "replacement").await;
    assert_eq!(files(&env).len(), 1);
    assert_eq!(files(&env)["/in/pre"].1, 11);
    delete(&env, "frames/pre").await;
    assert_eq!(files(&env)["/in/pre"].1, 11);
}
