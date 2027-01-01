// SPDX-License-Identifier: CC0-1.0

//! What a build's own upload does to it: the service OBSERVES the files at the storage
//! location the build names and advances the build.
//!
//! RULE: a build is `INITIALIZED` — "a new build has been defined, but no files have been
//! uploaded" — until the files are at its storage location; once they are there the service
//! reads them and the build becomes `READY` — "the game build has been successfully uploaded[;]
//! you can now create new fleets for this build" — reporting the bytes they hold as
//! `SizeOnDisk`, whichever read of the build serves it. Which bytes those are is what the
//! location ADDRESSES: the version its `ObjectVersion` names, and the key's current object when
//! it names none ("use this parameter to specify a specific version of the file[;] if not set,
//! the latest version of the file is retrieved"). And because the credentials are for the
//! upload a build is still waiting for, `RequestUploadCredentials` vends nothing for a build
//! that is past it.
//!
//! The rows differ along what those rules generalise over: how many bytes the upload holds
//! (including the zero-byte object, the smallest an upload can be), which read of the build
//! observes the upload (a describe, a listing), whether the location pins an object version,
//! and which status the build is in when fresh credentials are asked for.
//!
//! The harness (`GameLift`) is the one `hosting_loop` drives the production dispatch path with,
//! with Amazon S3 and the token service mounted on the same engine the way the router mounts
//! every service: the upload is a real `PutObject` signed with the credentials the vend handed
//! back, into the bucket the service stood up for it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::aws_query_wire::elements;
use super::hosting_loop::{error_code, error_message, settle_due_transitions, GameLift, REGION};

/// The status a successful create places a build in: "if successful, this operation creates a
/// new build resource with a unique build ID and places it in `INITIALIZED` status."
const STATUS_INITIALIZED: &str = "INITIALIZED";

/// The status a build whose files the service has read reaches: `Build$Status` — "`READY` --
/// the game build has been successfully uploaded."
const STATUS_READY: &str = "READY";

/// An `OperatingSystem` from the model's own enum (`smithy_query shape=OperatingSystem`).
const OPERATING_SYSTEM: &str = "AMAZON_LINUX_2023";

/// How long a poll for a change the service owes its own clock waits before giving up.
/// Generous on purpose: nothing here asserts how long a transition took.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// The caller-owned bucket the version-pinning rows read their builds from.
const CALLER_BUCKET: &str = "my-own-pinned-builds";

/// A `RoleArn` naming a role of ANOTHER account, which this account's IAM holds nothing under
/// and can answer nothing about — so the version rows turn on the version the location pins and
/// not on any permission.
const FOREIGN_ROLE: &str = "arn:aws:iam::123456789012:role/GameLiftBuildAccess";

/// WHICH read of a build a row observes its upload through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Observer {
    /// `DescribeBuild`, which "retrieves properties for a custom game build".
    Describe,
    /// `ListBuilds`, which "retrieves build resources for all builds associated with the Amazon
    /// Web Services account in use".
    List,
}

/// One build created without a storage location of its own: the id, the location its files
/// belong at, and the access key id the upload is signed with.
struct Upload {
    build_id: String,
    bucket: String,
    key: String,
    access_key_id: String,
}

impl Upload {
    /// The path an object call addresses this build's own key by.
    fn path(&self) -> String {
        format!("/{}/{}", self.bucket, self.key)
    }
}

/// Create a build with no storage location of its own and read the vend off the response.
async fn created(gamelift: &GameLift, name: &str) -> Upload {
    let response = gamelift
        .ok(
            "CreateBuild",
            json!({"Name": name, "OperatingSystem": OPERATING_SYSTEM}),
        )
        .await;
    let build_id = response["Build"]["BuildId"]
        .as_str()
        .expect("CreateBuild must report a BuildId")
        .to_string();
    assert_eq!(
        response["Build"]["Status"],
        json!(STATUS_INITIALIZED),
        "case {name:?}: a created build must be reported INITIALIZED, got {}",
        response["Build"]
    );
    let location = &response["StorageLocation"];
    Upload {
        build_id,
        bucket: location["Bucket"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: the vend must name a Bucket, got {location}"))
            .to_string(),
        key: location["Key"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: the vend must name a Key, got {location}"))
            .to_string(),
        access_key_id: response["UploadCredentials"]["AccessKeyId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {name:?}: the vend must hand back an AccessKeyId, got {}",
                    response["UploadCredentials"]
                )
            })
            .to_string(),
    }
}

/// Upload `files` to the build's own key with the credentials vended for it — the call those
/// credentials were issued for.
async fn upload(gamelift: &GameLift, case: &str, subject: &Upload, files: &[u8]) {
    let (status, body) = gamelift
        .s3_as(&subject.access_key_id, "PUT", &subject.path(), files)
        .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: the vended credentials must be allowed the upload they were issued for, \
         got {status} with body {}",
        String::from_utf8_lossy(&body)
    );
}

/// The build `ListBuilds` reports under `build_id`, walking every page.
async fn listed(gamelift: &GameLift, build_id: &str) -> Value {
    let mut next: Option<String> = None;
    loop {
        let mut request = json!({"Limit": 2});
        if let Some(token) = &next {
            request["NextToken"] = json!(token);
        }
        let page = gamelift.ok("ListBuilds", request).await;
        let builds = page["Builds"]
            .as_array()
            .unwrap_or_else(|| panic!("ListBuilds must report a Builds list, got {page}"))
            .clone();
        if let Some(found) = builds.iter().find(|build| build["BuildId"] == json!(build_id)) {
            return found.clone();
        }
        match page["NextToken"].as_str() {
            Some(token) => next = Some(token.to_string()),
            None => panic!("ListBuilds must report the build {build_id}, last page {page}"),
        }
    }
}

/// The build as `observer` reports it.
async fn observed(gamelift: &GameLift, observer: Observer, build_id: &str) -> Value {
    match observer {
        Observer::Describe => gamelift
            .ok("DescribeBuild", json!({"BuildId": build_id}))
            .await["Build"]
            .clone(),
        Observer::List => listed(gamelift, build_id).await,
    }
}

/// Poll `observer` until the build reports `status`, and answer the record it reported — waiting
/// for the CONDITION the service owes rather than for any span.
async fn settled(
    gamelift: &GameLift,
    case: &str,
    observer: Observer,
    build_id: &str,
    status: &str,
) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let reported = observed(gamelift, observer, build_id).await;
        if reported["Status"] == json!(status) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the build must reach {status} as {observer:?} reports it, got \
             {reported}"
        );
        settle_due_transitions(gamelift);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A build uploaded to the location this service minted for it reaches `READY` and reports the
/// uploaded bytes, whichever read of the build observes the upload.
#[tokio::test]
async fn an_upload_to_the_minted_location_readies_the_build() {
    // (case, the bytes uploaded, the read that observes the upload)
    let rows: [(&str, Vec<u8>, Observer); 4] = [
        (
            "a small zip observed by a describe",
            b"PK\x03\x04minted-build".to_vec(),
            Observer::Describe,
        ),
        (
            "a zip of a few kilobytes observed by a describe",
            vec![7_u8; 4096],
            Observer::Describe,
        ),
        (
            "a single-byte object observed by a listing",
            vec![42_u8],
            Observer::List,
        ),
        (
            "a zero-byte object observed by a listing",
            Vec::new(),
            Observer::List,
        ),
    ];

    let gamelift = GameLift::new();
    for (case, files, observer) in rows {
        let subject = created(&gamelift, case).await;
        // Before the upload the build is waiting for its files, and stays there.
        let waiting = observed(&gamelift, observer, &subject.build_id).await;
        assert_eq!(
            (waiting["Status"].clone(), waiting["SizeOnDisk"].clone()),
            (json!(STATUS_INITIALIZED), json!(0)),
            "case {case:?}: a build nobody has uploaded to must stay INITIALIZED reporting 0, got \
             {waiting}"
        );

        upload(&gamelift, case, &subject, &files).await;
        let ready = settled(&gamelift, case, observer, &subject.build_id, STATUS_READY).await;
        let size = i64::try_from(files.len()).expect("the payload fits in a WholeNumberLong");
        assert_eq!(
            ready["SizeOnDisk"],
            json!(size),
            "case {case:?}: a READY build must report the uploaded bytes, got {ready}"
        );

        // Every read of the build serves the same record, so the two observers can only agree.
        let described = observed(&gamelift, Observer::Describe, &subject.build_id).await;
        let from_listing = observed(&gamelift, Observer::List, &subject.build_id).await;
        assert_eq!(
            (described.clone(), from_listing.clone()),
            (ready.clone(), ready.clone()),
            "case {case:?}: every read must report the same record, got {described} and \
             {from_listing}"
        );
    }
}

/// `RequestUploadCredentials` vends a fresh set while the build is still waiting for its files,
/// and is refused once that build is past the upload those credentials are for.
#[tokio::test]
async fn upload_credentials_are_refused_once_the_build_is_past_initialized() {
    let gamelift = GameLift::new();
    let subject = created(&gamelift, "refreshed-upload").await;

    // While the build is INITIALIZED the refresh is served: "retrieves a fresh set of
    // credentials for use when uploading a new set of game build files."
    let refreshed = gamelift
        .ok(
            "RequestUploadCredentials",
            json!({"BuildId": &subject.build_id}),
        )
        .await;
    assert!(
        refreshed["UploadCredentials"]["AccessKeyId"]
            .as_str()
            .is_some_and(|id| !id.is_empty()),
        "case \"a build still waiting for its files\": the refresh must vend credentials, got \
         {refreshed}"
    );

    // Once the files are there the build is READY, and a build past the upload is vended
    // nothing.
    upload(&gamelift, "the upload", &subject, b"PK\x03\x04uploaded").await;
    settled(
        &gamelift,
        "the upload",
        Observer::Describe,
        &subject.build_id,
        STATUS_READY,
    )
    .await;

    let (status, body) = gamelift
        .call(
            "RequestUploadCredentials",
            &json!({"BuildId": &subject.build_id}),
        )
        .await;
    let code = error_code(&body);
    assert_eq!(
        (status, code.as_str(), error_message(&body).as_str()),
        (
            400,
            "InvalidRequestException",
            format!(
                "Cannot replace binary for {} since it is already in {STATUS_READY} status.  \
                 Please create a new Build.",
                subject.build_id
            )
            .as_str()
        ),
        "case \"a build past its upload\": expected the modelled refusal, got {status} {code} \
         with body {body}"
    );

    // The refusal vends nothing: the build is still the one the upload left, and a build that
    // never existed is still the lookup failure rather than this refusal.
    let described = observed(&gamelift, Observer::Describe, &subject.build_id).await;
    assert_eq!(
        described["Status"],
        json!(STATUS_READY),
        "case \"a build past its upload\": the refused refresh must change nothing, got {described}"
    );
    let (status, body) = gamelift
        .call(
            "RequestUploadCredentials",
            &json!({"BuildId": "build-00000000-0000-0000-0000-000000000000"}),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "NotFoundException"),
        "case \"a build nothing is stored under\": expected the lookup failure, got {status} with \
         body {body}"
    );
}

/// A storage location that PINS an object version is read at THAT version: the build reports the
/// pinned version's bytes however often the key is overwritten afterwards, while a location
/// naming no version reads the key's current object.
#[tokio::test]
async fn a_pinned_object_version_decides_the_bytes_a_build_reports() {
    let gamelift = GameLift::new();
    let body = format!(
        "<CreateBucketConfiguration><LocationConstraint>{REGION}</LocationConstraint>\
         </CreateBucketConfiguration>"
    );
    let (status, response) = gamelift
        .s3("PUT", &format!("/{CALLER_BUCKET}"), body.as_bytes())
        .await;
    assert_eq!(
        status,
        200,
        "the bucket {CALLER_BUCKET} must be created, got {status} with body {}",
        String::from_utf8_lossy(&response)
    );
    let (status, response) = gamelift
        .s3(
            "PUT",
            &format!("/{CALLER_BUCKET}?versioning"),
            b"<VersioningConfiguration><Status>Enabled</Status></VersioningConfiguration>",
        )
        .await;
    assert_eq!(
        status,
        200,
        "versioning must be enabled on {CALLER_BUCKET}, got {status} with body {}",
        String::from_utf8_lossy(&response)
    );

    // Two versions of one key, of different sizes, so which bytes a build reports says which
    // version it fetched. The first is written and its id read off the version listing before
    // the second displaces it.
    let key = "builds/server.zip";
    let pinned_files = vec![3_u8; 551];
    let current_files = vec![9_u8; 2251];
    let (status, response) = gamelift
        .s3("PUT", &format!("/{CALLER_BUCKET}/{key}"), &pinned_files)
        .await;
    assert_eq!(
        status,
        200,
        "the pinned version must be written, got {status} with body {}",
        String::from_utf8_lossy(&response)
    );
    let (status, listing) = gamelift
        .s3("GET", &format!("/{CALLER_BUCKET}?versions"), b"")
        .await;
    let listing = String::from_utf8_lossy(&listing).to_string();
    assert_eq!(
        status, 200,
        "the version listing must be served, got {status} with body {listing}"
    );
    let pinned_version = elements(&listing, "VersionId")
        .into_iter()
        .find(|id| id != "null")
        .unwrap_or_else(|| panic!("a versioning-enabled bucket mints an id, got {listing}"));
    let (status, response) = gamelift
        .s3("PUT", &format!("/{CALLER_BUCKET}/{key}"), &current_files)
        .await;
    assert_eq!(
        status,
        200,
        "the current version must be written, got {status} with body {}",
        String::from_utf8_lossy(&response)
    );

    // (case, the version the location pins, the bytes the build must report)
    let rows: [(&str, Option<&str>, usize); 2] = [
        (
            "a location pinned to the first version",
            Some(&pinned_version),
            pinned_files.len(),
        ),
        (
            "a location naming no version, which reads the current object",
            None,
            current_files.len(),
        ),
    ];
    for (case, version, bytes) in rows {
        let mut location = json!({"Bucket": CALLER_BUCKET, "Key": key, "RoleArn": FOREIGN_ROLE});
        if let Some(version) = version {
            location["ObjectVersion"] = json!(version);
        }
        let created = gamelift
            .ok(
                "CreateBuild",
                json!({
                    "Name": case,
                    "OperatingSystem": OPERATING_SYSTEM,
                    "StorageLocation": location.clone(),
                }),
            )
            .await;
        assert_eq!(
            created["StorageLocation"], location,
            "case {case:?}: the caller's own location must be echoed, got {created}"
        );
        let build_id = created["Build"]["BuildId"]
            .as_str()
            .expect("CreateBuild must report a BuildId")
            .to_string();
        let ready = settled(&gamelift, case, Observer::Describe, &build_id, STATUS_READY).await;
        let size = i64::try_from(bytes).expect("the payload fits in a WholeNumberLong");
        assert_eq!(
            ready["SizeOnDisk"],
            json!(size),
            "case {case:?}: the build must report the bytes of the version it fetched, got {ready}"
        );
    }
}
