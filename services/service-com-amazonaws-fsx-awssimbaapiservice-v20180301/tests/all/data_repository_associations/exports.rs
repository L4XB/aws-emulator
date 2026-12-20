// SPDX-License-Identifier: CC0-1.0

//! A separate S3 GET observes any export from the emulated file system.
use super::*;
use bytes::Bytes;
use service_com_amazonaws_fsx_awssimbaapiservice_v20180301::state::{
    file_exports::change_file, service_state,
};

const BUCKET: &str = "sample-fsx-results";

async fn setup(events: Value) -> (Emulator, String) {
    let env = emulator().await;
    assert_eq!(create_bucket(&env.router, BUCKET).await, 200);
    let fs = lustre_file_system(&env).await;
    let req = json!({"FileSystemId":fs,"FileSystemPath":"/out","DataRepositoryPath":"s3://sample-fsx-results/images/",
        "BatchImportMetaDataOnCreate":false,"S3":{"AutoExportPolicy":{"Events":events}}});
    ok(
        &env.router,
        "CreateDataRepositoryAssociation",
        &with_client_request_token(&req),
    )
    .await;
    assert_eq!(
        create_association(
            &env.router,
            &fs,
            "/input",
            "s3://sample-fsx-results/inputs/"
        )
        .await
        .0,
        200
    );
    tokio::time::sleep(PAST_TRANSITION).await;
    (env, fs)
}

async fn get(env: &Emulator, key: &str) -> Option<Bytes> {
    let response = env
        .router
        .dispatch(
            http::Request::builder()
                .method("GET")
                .uri(format!("https://s3.{REGION}.amazonaws.com/{BUCKET}/{key}"))
                .header("host", format!("s3.{REGION}.amazonaws.com"))
                .header("authorization", S3_AUTH)
                .body(Bytes::new())
                .unwrap(),
        )
        .await;
    match response.status().as_u16() {
        404 => None,
        200 => Some(response.into_body()),
        other => panic!("unexpected object read response {other}"),
    }
}

async fn edit(
    env: &Emulator,
    fs: &str,
    path: &str,
    bytes: Option<&'static str>,
) -> Result<bool, &'static str> {
    let client = EmbeddedEmulator::from_router(env.router.clone());
    change_file(&*env.engine, &client, fs, path, bytes.map(Bytes::from)).await
}

fn read(env: &Emulator, path: &str) -> Option<Bytes> {
    let state = service_state(&*env.engine).unwrap();
    let store = state.lock();
    store
        .data_repository_associations
        .values()
        .find_map(|r| r.locally_written_file(path))
}

#[tokio::test]
async fn new_and_changed_keep_s3_copy_after_deletion() {
    let (env, fs) = setup(json!(["NEW", "CHANGED"])).await;
    let local = "/out/results/preview";
    let key = "images/results/preview";
    assert!(get(&env, key).await.is_none());
    for bytes in ["frame-one", "frame-two"] {
        assert_eq!(edit(&env, &fs, local, Some(bytes)).await, Ok(true));
        assert_eq!(get(&env, key).await.as_deref(), Some(bytes.as_bytes()));
        assert_eq!(read(&env, local).as_deref(), Some(bytes.as_bytes()));
    }
    assert_eq!(edit(&env, &fs, local, None).await, Ok(false));
    assert_eq!(get(&env, key).await.unwrap(), "frame-two");
    assert!(read(&env, local).is_none());
    assert!(edit(&env, &fs, local, None).await.is_err());
    assert_eq!(edit(&env, &fs, local, Some("again")).await, Ok(true));
    assert_eq!(get(&env, key).await.unwrap(), "again");
}

#[tokio::test]
async fn deleted_is_explicit_and_changed_only_needs_a_prior_file() {
    let (env, fs) = setup(json!(["CHANGED", "DELETED"])).await;
    assert_eq!(edit(&env, &fs, "/out/item", Some("pre")).await, Ok(false));
    assert!(get(&env, "images/item").await.is_none());
    assert_eq!(read(&env, "/out/item").unwrap(), "pre");
    assert_eq!(edit(&env, &fs, "/out/item", Some("new")).await, Ok(true));
    assert_eq!(get(&env, "images/item").await.unwrap(), "new");
    assert_eq!(edit(&env, &fs, "/out/item", None).await, Ok(true));
    assert!(get(&env, "images/item").await.is_none());
}

#[tokio::test]
async fn events_are_local_to_the_bound_file_system_and_link() {
    let (env, fs) = setup(json!(["NEW"])).await;
    for path in [
        "/out",
        "/out/",
        "/out-old/x",
        "/out//x",
        "/out/../x",
        "/out/./x",
        "/out/abc/",
    ] {
        assert!(edit(&env, &fs, path, Some("wrong")).await.is_err());
    }
    assert!(edit(&env, "other", "/out/item", Some("wrong"))
        .await
        .is_err());
    assert_eq!(
        edit(&env, &fs, "/input/item", Some("local")).await,
        Ok(false)
    );
    assert_eq!(read(&env, "/input/item").unwrap(), "local");
    assert!(get(&env, "inputs/item").await.is_none());
    assert!(get(&env, "images/item").await.is_none());
    assert_eq!(edit(&env, &fs, "/out/item", Some("first")).await, Ok(true));
    assert_eq!(edit(&env, &fs, "/out/item", Some("later")).await, Ok(false));
    assert_eq!(read(&env, "/out/item").unwrap(), "later");
    assert_eq!(get(&env, "images/item").await.unwrap(), "first");
    let client = EmbeddedEmulator::from_router(env.router.clone());
    assert!(change_file(
        &*env.engine,
        &client,
        &fs,
        "/out/item",
        Some(Bytes::from(vec![0; 1_048_577]))
    )
    .await
    .is_err());
    assert_eq!(read(&env, "/out/item").unwrap(), "later");
}

#[tokio::test]
async fn failed_s3_delivery_does_not_create_local_success() {
    let (env, fs) = setup(json!(["NEW", "CHANGED"])).await;
    let missing = EmbeddedEmulator::from_router(MultiServiceRouter::new());
    let path = "/out/no-store";
    assert!(change_file(
        &*env.engine,
        &missing,
        &fs,
        path,
        Some(Bytes::from_static(b"test"))
    )
    .await
    .is_err());
    assert!(read(&env, path).is_none());
    assert!(get(&env, "images/no-store").await.is_none());
    assert_eq!(edit(&env, &fs, path, Some("")).await, Ok(true));
    assert_eq!(get(&env, "images/no-store").await, Some(Bytes::new()));
}

#[tokio::test]
async fn concurrent_writes_finish_with_the_same_local_and_remote_bytes() {
    let (env, fs) = setup(json!(["NEW", "CHANGED"])).await;
    let path = "/out/same";
    let (one, two) = tokio::join!(
        edit(&env, &fs, path, Some("one")),
        edit(&env, &fs, path, Some("two"))
    );
    assert_eq!((one, two), (Ok(true), Ok(true)));
    let last = read(&env, path).unwrap();
    assert!(last == "one" || last == "two");
    assert_eq!(get(&env, "images/same").await, Some(last));
}
