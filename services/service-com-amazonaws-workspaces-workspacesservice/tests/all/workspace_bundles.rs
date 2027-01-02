// SPDX-License-Identifier: CC0-1.0

//! `DescribeWorkspaceBundles` and `DescribeWorkspaceImages`, end to end over the
//! awsJson1_1 wire.
//!
//! The two catalogs a WorkSpace is built from live here together: a bundle names the
//! `ImageId` it was built from, and both are reported by a paginated describe over the
//! same stable creation order, so one suite states the contract both of them keep.
//!
//! Every case drives a real `MultiServiceRouter` with this service mounted on one shared
//! engine, so each assertion is about what a client would see.
//!
//! The rules under test, stated over the SET of bundles the store holds rather than over
//! any one recorded request:
//!
//! * A bundle is reported from persisted state, with every member the model's
//!   `WorkspaceBundle` declares that this emulator has state for, and the same values on
//!   every read (describing is a report, never a write).
//! * `Owner` selects by owner: `AMAZON` reports the Amazon-provided catalog, an absent
//!   `Owner` reports the bundles this account owns ("To describe the bundles that belong
//!   to your account, don't specify a value"), and any other owner reports that owner's.
//! * `BundleIds` names bundles outright, whatever their owner, and reports only the ones
//!   the store holds.
//! * A result longer than one page is paginated: each page but the last is full and
//!   carries a `NextToken` that resumes strictly after it, so a walk reports every
//!   matching bundle exactly once.
//! * Combining `BundleIds` with `Owner`, or sending a `NextToken` this service never
//!   minted, is refused with `InvalidParameterValuesException` (HTTP 400).
//!
//! And, over the SET of images the store holds:
//!
//! * An image is reported from persisted state, with every member the model's
//!   `WorkspaceImage` declares that this emulator has state for, and the same values on
//!   every read.
//! * `ImageIds` names images outright and reports only the ones the store holds; an
//!   identifier that names none reports none.
//! * `ImageType` splits the account's images by owner: `OWNED` reports the ones this
//!   account owns, `SHARED` the ones another account shared with it, and an absent
//!   `ImageType` reports both.
//! * The same paging contract, sized by `MaxResults`, and the same refusal of a
//!   `NextToken` this service never minted.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_workspaces_workspacesservice::ops::types::{
    BUNDLE_TYPE_VALUES, COMPUTE_VALUES, OPERATING_SYSTEM_TYPE_VALUES,
    WORKSPACE_BUNDLE_STATE_VALUES, WORKSPACE_IMAGE_REQUIRED_TENANCY_VALUES,
    WORKSPACE_IMAGE_STATE_VALUES,
};
use service_com_amazonaws_workspaces_workspacesservice::state::{
    service_state, NewBundle, NewImage, WorkspaceImageLifecycleState, AMAZON_BUNDLE_OWNER,
    DESCRIBE_BUNDLE_PAGE_SIZE, DESCRIBE_IMAGE_PAGE_SIZE, IMAGE_TENANCY_DEFAULT, IMAGE_TYPE_OWNED,
    IMAGE_TYPE_SHARED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::account_links::error_code;
use crate::workspace_lifecycle::{call, emulator_with_engine, settle};

/// An account that is not this emulator's own, for an image SHARED with it. Matches the
/// model's `AwsAccount` pattern `^\d{12}$`.
const OTHER_ACCOUNT: &str = "210987654321";

/// Persist `count` bundles owned by this account and return their minted ids, in
/// creation order.
///
/// The store's writer is `CreateWorkspaceBundle`, which is still a scaffold stub, so this
/// suite reaches `create_bundle` through the same state the handlers see — exactly as the
/// lifecycle suite settles the clock through it.
fn seed_account_bundles(engine: &Arc<engine::InMemoryEngine>, count: usize) -> Vec<String> {
    let state = service_state(&**engine).expect("the WorkSpaces state store");
    let mut state = state.lock();
    (0..count)
        .map(|index| {
            // The compute type walks the model's `Compute` enum, so the seeded
            // bundles differ in more than their name.
            let compute = COMPUTE_VALUES[index % COMPUTE_VALUES.len()];
            let request = NewBundle {
                name: format!("account-bundle-{index}"),
                description: format!("bundle {index} owned by this account"),
                image_id: format!("wsi-account{index:04}"),
                compute_name: compute.to_string(),
                root_capacity_gib: 80,
                user_capacity_gib: 100,
            };
            match state.create_bundle(&request) {
                Ok(record) => record.bundle_id,
                Err(failure) => {
                    panic!("case {index}: create_bundle must persist a bundle, got {failure:?}")
                }
            }
        })
        .collect()
}

/// Walk every page of `DescribeWorkspaceBundles` for `filters` and return the bundles
/// reported, asserting the paging contract on the way: a page is never longer than the
/// page size, a page that carries a `NextToken` is full, and the walk terminates.
async fn walk_bundles(router: &MultiServiceRouter, filters: &Value) -> Vec<Value> {
    let mut reported: Vec<Value> = Vec::new();
    let mut page_filters = filters.clone();
    let mut pages = 0usize;
    loop {
        let (status, body) = call(router, "DescribeWorkspaceBundles", &page_filters).await;
        assert_eq!(
            status, 200,
            "case {filters:?}: DescribeWorkspaceBundles must answer 200, body {body:?}"
        );
        let page = body["Bundles"]
            .as_array()
            .unwrap_or_else(|| panic!("case {filters:?}: Bundles must be a list, got {body:?}"))
            .clone();
        assert!(
            page.len() <= DESCRIBE_BUNDLE_PAGE_SIZE,
            "case {filters:?}: a page holds at most {DESCRIBE_BUNDLE_PAGE_SIZE} bundles, got {}",
            page.len()
        );
        pages += 1;
        assert!(
            pages <= 64,
            "case {filters:?}: paging must terminate, walked {} bundles",
            reported.len()
        );
        let token = body["NextToken"].as_str().map(str::to_string);
        if token.is_some() {
            assert_eq!(
                page.len(),
                DESCRIBE_BUNDLE_PAGE_SIZE,
                "case {filters:?}: a page that carries a NextToken is full, got {}",
                page.len()
            );
        }
        reported.extend(page);
        match token {
            Some(token) => page_filters["NextToken"] = json!(token),
            None => break,
        }
    }
    reported
}

/// The `BundleId` a reported bundle carries.
fn bundle_id(bundle: &Value) -> String {
    bundle["BundleId"]
        .as_str()
        .unwrap_or_else(|| panic!("every bundle carries a BundleId, got {bundle:?}"))
        .to_string()
}

/// Does `value` match `^{prefix}[0-9a-z]{{min,max}}$`?
///
/// The two patterns the model states for the ids a bundle carries —
/// `BundleId` is `^wsb-[0-9a-z]{8,63}$` and `WorkspaceImageId` is
/// `^wsi-[0-9a-z]{9,63}$` — are both of this form.
fn matches_id(value: &str, prefix: &str, min: usize, max: usize) -> bool {
    let Some(rest) = value.strip_prefix(prefix) else {
        return false;
    };
    (min..=max).contains(&rest.len())
        && rest
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// A capacity member (`RootStorage$Capacity`, `UserStorage$Capacity`) as GiB.
fn capacity_gib(bundle: &Value, member: &str) -> u32 {
    let text = bundle[member]["Capacity"].as_str().unwrap_or_else(|| {
        panic!("case {member}: a bundle carries a {member} capacity string, got {bundle:?}")
    });
    text.parse().unwrap_or_else(|error| {
        panic!("case {member}: the capacity {text:?} must be a number, got {error}")
    })
}

#[tokio::test]
async fn amazon_owned_bundles_report_every_member_the_store_holds() {
    let (router, _engine) = emulator_with_engine();

    let bundles = walk_bundles(&router, &json!({ "Owner": AMAZON_BUNDLE_OWNER })).await;

    // The catalog holds one Amazon-owned bundle per compute type the model's `Compute`
    // enum declares (`COMPUTE_VALUES` in `ops::types`).
    let computes: BTreeSet<String> = bundles
        .iter()
        .map(|bundle| {
            bundle["ComputeType"]["Name"]
                .as_str()
                .unwrap_or_else(|| panic!("a bundle carries a ComputeType.Name, got {bundle:?}"))
                .to_string()
        })
        .collect();
    let expected: BTreeSet<String> = COMPUTE_VALUES.iter().map(|value| (*value).to_string()).collect();
    assert_eq!(
        computes, expected,
        "the Amazon catalog covers every modelled compute type exactly once"
    );
    assert_eq!(
        bundles.len(),
        COMPUTE_VALUES.len(),
        "the Amazon catalog reports one bundle per compute type, got {} bundles",
        bundles.len()
    );

    for bundle in &bundles {
        let case = bundle_id(bundle);
        assert!(
            matches_id(&case, "wsb-", 8, 63),
            "case {case:?}: BundleId must match ^wsb-[0-9a-z]{{8,63}}$"
        );
        let image_id = bundle["ImageId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a bundle carries an ImageId, got {bundle:?}"));
        assert!(
            matches_id(image_id, "wsi-", 9, 63),
            "case {case:?}: ImageId must match ^wsi-[0-9a-z]{{9,63}}$, got {image_id:?}"
        );
        assert_eq!(
            bundle["Owner"].as_str(),
            Some(AMAZON_BUNDLE_OWNER),
            "case {case:?}: an Amazon-provided bundle is owned by AMAZON, got {bundle:?}"
        );
        for member in ["Name", "Description"] {
            let text = bundle[member].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a bundle carries a {member}, got {bundle:?}")
            });
            assert!(
                !text.is_empty(),
                "case {case:?}: {member} must not be empty, got {bundle:?}"
            );
        }
        let state = bundle["State"].as_str().unwrap_or_default();
        assert!(
            WORKSPACE_BUNDLE_STATE_VALUES.contains(&state),
            "case {case:?}: State must be a modelled WorkspaceBundleState, got {state:?}"
        );
        let bundle_type = bundle["BundleType"].as_str().unwrap_or_default();
        assert!(
            BUNDLE_TYPE_VALUES.contains(&bundle_type),
            "case {case:?}: BundleType must be a modelled BundleType, got {bundle_type:?}"
        );
        for member in ["RootStorage", "UserStorage"] {
            let capacity = capacity_gib(bundle, member);
            assert!(
                capacity > 0,
                "case {case:?}: {member} capacity must be positive, got {capacity}"
            );
        }
        for member in ["CreationTime", "LastUpdatedTime"] {
            let seconds = bundle[member].as_f64().unwrap_or_else(|| {
                panic!("case {case:?}: a bundle carries a {member} timestamp, got {bundle:?}")
            });
            assert!(
                seconds > 0.0,
                "case {case:?}: {member} must be an instant after the epoch, got {seconds}"
            );
        }
    }

    // An entry picked from the middle of the catalog, to pin that it is the whole
    // compute range and not just the common tiers.
    let graphics = bundles
        .iter()
        .find(|bundle| bundle["ComputeType"]["Name"].as_str() == Some("GRAPHICS_G6_8XLARGE"))
        .unwrap_or_else(|| panic!("the catalog holds a GRAPHICS_G6_8XLARGE bundle, got {bundles:?}"));
    assert_eq!(
        capacity_gib(graphics, "RootStorage"),
        80,
        "case GRAPHICS_G6_8XLARGE: the catalog's root volume is 80 GiB, got {graphics:?}"
    );

    // Describing is a report: a second walk answers exactly the same bundles.
    let again = walk_bundles(&router, &json!({ "Owner": AMAZON_BUNDLE_OWNER })).await;
    assert_eq!(
        again, bundles,
        "two reads of the catalog must report identical bundles"
    );
}

#[tokio::test]
async fn owner_selects_the_bundles_that_owner_owns() {
    let (router, engine) = emulator_with_engine();
    let account = engine::emulator_account_id();

    // Nothing has created a bundle yet, so this account owns none.
    let (status, body) = call(&router, "DescribeWorkspaceBundles", &json!({})).await;
    assert_eq!(status, 200, "an empty request must answer 200, body {body:?}");
    assert_eq!(
        body["Bundles"].as_array().map(Vec::len),
        Some(0),
        "this account owns no bundle until one is created, body {body:?}"
    );
    assert!(
        body["NextToken"].is_null(),
        "a single short page carries no NextToken, body {body:?}"
    );

    let created = seed_account_bundles(&engine, 3);

    // Each row is an `Owner` filter and the ids it must report.
    let catalog: Vec<String> = walk_bundles(&router, &json!({ "Owner": AMAZON_BUNDLE_OWNER }))
        .await
        .iter()
        .map(bundle_id)
        .collect();
    let cases: Vec<(Value, Vec<String>)> = vec![
        (json!({}), created.clone()),
        (json!({ "Owner": account }), created.clone()),
        (json!({ "Owner": AMAZON_BUNDLE_OWNER }), catalog),
        // An account that owns nothing in this store.
        (json!({ "Owner": "999999999999" }), Vec::new()),
    ];

    for (filters, expected) in cases {
        let reported: Vec<String> = walk_bundles(&router, &filters)
            .await
            .iter()
            .map(bundle_id)
            .collect();
        assert_eq!(
            reported, expected,
            "case {filters:?}: expected {expected:?}, got {reported:?}"
        );
    }

    // An account-owned bundle reports the account id as its owner, not AMAZON.
    let mine = walk_bundles(&router, &json!({})).await;
    for bundle in &mine {
        assert_eq!(
            bundle["Owner"].as_str(),
            Some(account),
            "case {:?}: a bundle this account created is owned by it, got {bundle:?}",
            bundle_id(bundle)
        );
    }
    assert_eq!(
        mine.iter().map(bundle_id).collect::<Vec<String>>(),
        created,
        "the bundles created through the store are read back in creation order"
    );
}

#[tokio::test]
async fn bundle_ids_report_exactly_the_stored_bundles_named() {
    let (router, engine) = emulator_with_engine();
    let account_bundles = seed_account_bundles(&engine, 2);
    let catalog: Vec<String> = walk_bundles(&router, &json!({ "Owner": AMAZON_BUNDLE_OWNER }))
        .await
        .iter()
        .map(bundle_id)
        .collect();

    // A `BundleId` that matches the model's pattern but names nothing stored.
    let unknown = "wsb-nosuchbundle";

    // Each row is the `BundleIds` a request names and the ids it must report; the
    // rows differ in count, in which owner the named bundles belong to, in ordering
    // and in whether an id names a stored bundle at all.
    let cases: Vec<(Vec<String>, Vec<String>)> = vec![
        (vec![catalog[0].clone()], vec![catalog[0].clone()]),
        (
            vec![catalog[0].clone(), catalog[4].clone(), catalog[9].clone()],
            vec![catalog[0].clone(), catalog[4].clone(), catalog[9].clone()],
        ),
        // Reversing the request order changes nothing about which bundles exist.
        (
            vec![catalog[9].clone(), catalog[4].clone(), catalog[0].clone()],
            vec![catalog[0].clone(), catalog[4].clone(), catalog[9].clone()],
        ),
        // An id nobody created is simply absent from the result.
        (
            vec![unknown.to_string(), catalog[1].clone()],
            vec![catalog[1].clone()],
        ),
        (vec![unknown.to_string()], Vec::new()),
        // `BundleIds` names bundles whatever their owner, mixing both owners.
        (
            vec![account_bundles[1].clone(), catalog[2].clone()],
            vec![catalog[2].clone(), account_bundles[1].clone()],
        ),
        (account_bundles.clone(), account_bundles.clone()),
    ];

    for (requested, expected) in cases {
        let filters = json!({ "BundleIds": requested });
        let reported: BTreeSet<String> = walk_bundles(&router, &filters)
            .await
            .iter()
            .map(bundle_id)
            .collect();
        let expected: BTreeSet<String> = expected.into_iter().collect();
        assert_eq!(
            reported, expected,
            "case {requested:?}: expected {expected:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn paging_walks_every_matching_bundle_exactly_once() {
    // Each row is a number of account-owned bundles, spanning both sides of the page
    // boundary, and gets its own emulator so the store holds exactly that many.
    let counts = [
        0,
        1,
        DESCRIBE_BUNDLE_PAGE_SIZE - 1,
        DESCRIBE_BUNDLE_PAGE_SIZE,
        DESCRIBE_BUNDLE_PAGE_SIZE + 1,
        2 * DESCRIBE_BUNDLE_PAGE_SIZE + 3,
    ];

    for count in counts {
        let (router, engine) = emulator_with_engine();
        let created = seed_account_bundles(&engine, count);
        let walked: Vec<String> = walk_bundles(&router, &json!({}))
            .await
            .iter()
            .map(bundle_id)
            .collect();
        assert_eq!(
            walked, created,
            "case count={count}: paging must walk every bundle once, in creation order"
        );

        // The shape of the first page: full plus a NextToken whenever a bundle is
        // left beyond it, and nothing more once the walk is done.
        let (status, first) = call(&router, "DescribeWorkspaceBundles", &json!({})).await;
        assert_eq!(status, 200, "case count={count}: must answer 200, body {first:?}");
        let page = first["Bundles"].as_array().map(Vec::len).unwrap_or_default();
        let expected_page = count.min(DESCRIBE_BUNDLE_PAGE_SIZE);
        assert_eq!(
            page, expected_page,
            "case count={count}: the first page holds {expected_page} bundles, body {first:?}"
        );
        assert_eq!(
            first["NextToken"].is_string(),
            count > DESCRIBE_BUNDLE_PAGE_SIZE,
            "case count={count}: a NextToken is reported exactly when a bundle is left, body {first:?}"
        );
    }

    // The Amazon catalog is longer than one page, so the same contract holds for a
    // result this emulator did not have to be told to create.
    let (router, _engine) = emulator_with_engine();
    let (_, first) = call(
        &router,
        "DescribeWorkspaceBundles",
        &json!({ "Owner": AMAZON_BUNDLE_OWNER }),
    )
    .await;
    let token = first["NextToken"].as_str().unwrap_or_else(|| {
        panic!("the catalog is longer than one page, so its first page carries a NextToken, got {first:?}")
    });
    let resumed = json!({ "Owner": AMAZON_BUNDLE_OWNER, "NextToken": token });
    let (status, second) = call(&router, "DescribeWorkspaceBundles", &resumed).await;
    assert_eq!(status, 200, "case {resumed:?}: must answer 200, body {second:?}");
    let first_ids: Vec<String> = first["Bundles"]
        .as_array()
        .map(|page| page.iter().map(bundle_id).collect())
        .unwrap_or_default();
    let second_ids: Vec<String> = second["Bundles"]
        .as_array()
        .map(|page| page.iter().map(bundle_id).collect())
        .unwrap_or_default();
    assert_eq!(
        first_ids.len(),
        DESCRIBE_BUNDLE_PAGE_SIZE,
        "the catalog's first page is full, got {first_ids:?}"
    );
    assert_eq!(
        second_ids.len(),
        COMPUTE_VALUES.len() - DESCRIBE_BUNDLE_PAGE_SIZE,
        "the catalog's second page holds the rest, got {second_ids:?}"
    );
    assert!(
        first_ids.iter().all(|id| !second_ids.contains(id)),
        "the second page repeats nothing from the first: {first_ids:?} then {second_ids:?}"
    );
}

#[tokio::test]
async fn combined_filters_and_unminted_tokens_are_refused() {
    let (router, engine) = emulator_with_engine();
    seed_account_bundles(&engine, 1);

    // `BundleIds` and `Owner` each document "You cannot combine this parameter with
    // any other filter", and a NextToken this service never minted names no page.
    let cases: Vec<Value> = vec![
        json!({ "BundleIds": ["wsb-amznvalue"], "Owner": AMAZON_BUNDLE_OWNER }),
        json!({ "BundleIds": ["wsb-amznvalue"], "Owner": "000000000000" }),
        json!({ "NextToken": "not-a-token" }),
        // The service mints a fixed-width lower-case hex token; neither a shorter
        // one nor an upper-case spelling is one of them.
        json!({ "NextToken": "0000000000000001FF" }),
        json!({ "NextToken": "000000000000000F" }),
        json!({ "NextToken": "1" }),
        json!({ "Owner": AMAZON_BUNDLE_OWNER, "NextToken": "not-a-token" }),
    ];

    for filters in cases {
        let (status, body) = call(&router, "DescribeWorkspaceBundles", &filters).await;
        assert_eq!(
            status, 400,
            "case {filters:?}: the request must be refused, body {body:?}"
        );
        let kind = body["__type"].as_str().unwrap_or_default();
        assert!(
            kind.ends_with("InvalidParameterValuesException"),
            "case {filters:?}: expected InvalidParameterValuesException, got {body:?}"
        );
    }

    // A token this service DID mint is accepted, so the refusals above are about the
    // token's provenance and not about sending one at all.
    let (_, first) = call(
        &router,
        "DescribeWorkspaceBundles",
        &json!({ "Owner": AMAZON_BUNDLE_OWNER }),
    )
    .await;
    let token = first["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the catalog's first page carries a NextToken, got {first:?}"));
    let resumed = json!({ "Owner": AMAZON_BUNDLE_OWNER, "NextToken": token });
    let (status, body) = call(&router, "DescribeWorkspaceBundles", &resumed).await;
    assert_eq!(
        status, 200,
        "case {resumed:?}: a minted token must be accepted, body {body:?}"
    );
}

/// Persist `images` through the same store the handler reads, and return the minted ids
/// in creation order.
///
/// `CreateWorkspaceImage` — the operation that mints an image — is still a scaffold stub,
/// so a case reaches the store's own writer, exactly as [`seed_account_bundles`] does for
/// bundles. Each returned record is asserted to start PENDING, which is the state the
/// writer reports and no clock reading decides.
fn seed_images(engine: &Arc<engine::InMemoryEngine>, images: &[NewImage]) -> Vec<String> {
    let state = service_state(&**engine).expect("the WorkSpaces state store");
    let mut state = state.lock();
    images
        .iter()
        .map(|request| match state.create_image(request) {
            Ok(record) => {
                assert_eq!(
                    record.state,
                    WorkspaceImageLifecycleState::Pending,
                    "case {:?}: an image being built starts PENDING, got {:?}",
                    request.name,
                    record.state
                );
                record.image_id
            }
            Err(failure) => panic!(
                "case {:?}: create_image must persist an image, got {failure:?}",
                request.name
            ),
        })
        .collect()
}

/// One image request, named and described after `index`, of the operating system type
/// `os` and owned by `owner` (`None` for this account).
fn image_request(index: usize, os: &str, owner: Option<&str>) -> NewImage {
    NewImage {
        name: format!("image-{index}"),
        description: format!("image {index} for the describe cases"),
        operating_system_type: os.to_string(),
        owner_account_id: owner.map(str::to_string),
    }
}

/// Walk every page of `DescribeWorkspaceImages` for `request` and return the images
/// reported, asserting the paging contract on the way: a page is never longer than the
/// page size in force, a page that carries a `NextToken` is full, and the walk
/// terminates.
async fn walk_images(router: &MultiServiceRouter, request: &Value, page_size: usize) -> Vec<Value> {
    let mut reported: Vec<Value> = Vec::new();
    let mut page_request = request.clone();
    let mut pages = 0usize;
    loop {
        let (status, body) = call(router, "DescribeWorkspaceImages", &page_request).await;
        assert_eq!(
            status, 200,
            "case {request:?}: DescribeWorkspaceImages must answer 200, body {body:?}"
        );
        let page = body["Images"]
            .as_array()
            .unwrap_or_else(|| panic!("case {request:?}: Images must be a list, got {body:?}"))
            .clone();
        assert!(
            page.len() <= page_size,
            "case {request:?}: a page holds at most {page_size} images, got {}",
            page.len()
        );
        pages += 1;
        assert!(
            pages <= 64,
            "case {request:?}: paging must terminate, walked {} images",
            reported.len()
        );
        let token = body["NextToken"].as_str().map(str::to_string);
        if token.is_some() {
            assert_eq!(
                page.len(),
                page_size,
                "case {request:?}: a page that carries a NextToken is full, got {}",
                page.len()
            );
        }
        reported.extend(page);
        match token {
            Some(token) => page_request["NextToken"] = json!(token),
            None => break,
        }
    }
    reported
}

/// The `ImageId` a reported image carries.
fn image_id(image: &Value) -> String {
    image["ImageId"]
        .as_str()
        .unwrap_or_else(|| panic!("every image carries an ImageId, got {image:?}"))
        .to_string()
}

#[tokio::test]
async fn images_are_reported_from_persisted_state() {
    let (router, engine) = emulator_with_engine();
    let account = engine::emulator_account_id();

    // Nothing has created an image yet, so this account can see none — the Amazon
    // bundle catalog names the images its bundles were built from, but those are AWS's
    // own and are no images OF this account.
    let (status, body) = call(&router, "DescribeWorkspaceImages", &json!({})).await;
    assert_eq!(status, 200, "an empty request must answer 200, body {body:?}");
    assert_eq!(
        body["Images"].as_array().map(Vec::len),
        Some(0),
        "an account sees no image until one exists, body {body:?}"
    );
    assert!(
        body["NextToken"].is_null(),
        "a single short page carries no NextToken, body {body:?}"
    );

    // Each row is one image, and the rows differ in operating system type (both values
    // of the model's `OperatingSystemType` enum) and in owner (this account, and another
    // account that shared one with it).
    let requests: Vec<NewImage> = vec![
        image_request(0, OPERATING_SYSTEM_TYPE_VALUES[0], None),
        image_request(1, OPERATING_SYSTEM_TYPE_VALUES[1], None),
        image_request(2, OPERATING_SYSTEM_TYPE_VALUES[1], Some(OTHER_ACCOUNT)),
    ];
    let created = seed_images(&engine, &requests);
    settle(&engine);

    let reported = walk_images(&router, &json!({}), DESCRIBE_IMAGE_PAGE_SIZE).await;
    assert_eq!(
        reported.iter().map(image_id).collect::<Vec<String>>(),
        created,
        "every stored image is reported, in creation order"
    );

    for (request, image) in requests.iter().zip(reported.iter()) {
        let case = image_id(image);
        assert!(
            matches_id(&case, "wsi-", 9, 63),
            "case {case:?}: ImageId must match ^wsi-[0-9a-z]{{9,63}}$"
        );
        assert_eq!(
            image["Name"].as_str(),
            Some(request.name.as_str()),
            "case {case:?}: the persisted Name is reported, got {image:?}"
        );
        assert_eq!(
            image["Description"].as_str(),
            Some(request.description.as_str()),
            "case {case:?}: the persisted Description is reported, got {image:?}"
        );
        assert_eq!(
            image["OperatingSystem"]["Type"].as_str(),
            Some(request.operating_system_type.as_str()),
            "case {case:?}: the persisted operating system is reported, got {image:?}"
        );
        assert_eq!(
            image["OwnerAccountId"].as_str(),
            Some(request.owner_account_id.as_deref().unwrap_or(account)),
            "case {case:?}: the owning account is reported, got {image:?}"
        );
        // The clock owed every seeded image its build completing, and the settle above
        // made that due, so each is reported AVAILABLE.
        let state = image["State"].as_str().unwrap_or_default();
        assert_eq!(
            state, "AVAILABLE",
            "case {case:?}: a built image is AVAILABLE, got {image:?}"
        );
        assert!(
            WORKSPACE_IMAGE_STATE_VALUES.contains(&state),
            "case {case:?}: State must be a modelled WorkspaceImageState, got {state:?}"
        );
        let tenancy = image["RequiredTenancy"].as_str().unwrap_or_default();
        assert!(
            WORKSPACE_IMAGE_REQUIRED_TENANCY_VALUES.contains(&tenancy),
            "case {case:?}: RequiredTenancy must be a modelled value, got {tenancy:?}"
        );
        assert_eq!(
            tenancy, IMAGE_TENANCY_DEFAULT,
            "case {case:?}: without BYOL an image requires no dedicated hardware, got {tenancy:?}"
        );
        let created_at = image["Created"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: an image carries a Created timestamp, got {image:?}")
        });
        assert!(
            created_at > 0.0,
            "case {case:?}: Created must be an instant after the epoch, got {created_at}"
        );
    }

    // Describing is a report: a second walk answers exactly the same images.
    let again = walk_images(&router, &json!({}), DESCRIBE_IMAGE_PAGE_SIZE).await;
    assert_eq!(
        again, reported,
        "two reads of the image list must report identical images"
    );
}

#[tokio::test]
async fn image_ids_report_exactly_the_stored_images_named() {
    let (router, engine) = emulator_with_engine();
    let requests: Vec<NewImage> = (0..4)
        .map(|index| {
            image_request(
                index,
                OPERATING_SYSTEM_TYPE_VALUES[index % OPERATING_SYSTEM_TYPE_VALUES.len()],
                // The last row is an image another account shared with this one, so
                // `ImageIds` is shown to name images whatever their owner.
                (index == 3).then_some(OTHER_ACCOUNT),
            )
        })
        .collect();
    let created = seed_images(&engine, &requests);
    settle(&engine);

    // An id that matches the model's `WorkspaceImageId` pattern but names nothing stored.
    let unknown = "wsi-nosuchimage";

    // Each row is the `ImageIds` a request names and the ids it must report; the rows
    // differ in count, in ordering, in the owner of the images named and in whether an
    // id names a stored image at all.
    let cases: Vec<(Vec<String>, Vec<String>)> = vec![
        (vec![created[0].clone()], vec![created[0].clone()]),
        (
            vec![created[0].clone(), created[2].clone()],
            vec![created[0].clone(), created[2].clone()],
        ),
        // Reversing the request order changes nothing about which images exist.
        (
            vec![created[2].clone(), created[0].clone()],
            vec![created[0].clone(), created[2].clone()],
        ),
        (
            vec![unknown.to_string(), created[1].clone()],
            vec![created[1].clone()],
        ),
        (vec![unknown.to_string()], Vec::new()),
        // An image shared with this account is named like any other.
        (vec![created[3].clone()], vec![created[3].clone()]),
        (created.clone(), created.clone()),
    ];

    for (requested, expected) in cases {
        let request = json!({ "ImageIds": requested });
        let reported: Vec<String> = walk_images(&router, &request, DESCRIBE_IMAGE_PAGE_SIZE)
            .await
            .iter()
            .map(image_id)
            .collect();
        assert_eq!(
            reported, expected,
            "case {requested:?}: expected {expected:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn image_type_splits_owned_from_shared() {
    let (router, engine) = emulator_with_engine();
    let requests: Vec<NewImage> = vec![
        image_request(0, OPERATING_SYSTEM_TYPE_VALUES[0], None),
        image_request(1, OPERATING_SYSTEM_TYPE_VALUES[1], Some(OTHER_ACCOUNT)),
        image_request(2, OPERATING_SYSTEM_TYPE_VALUES[0], None),
        // A second sharing account, so `SHARED` is not "that one other account" but
        // "every account that is not this one".
        image_request(3, OPERATING_SYSTEM_TYPE_VALUES[1], Some("123456789012")),
    ];
    let created = seed_images(&engine, &requests);
    settle(&engine);

    let owned = vec![created[0].clone(), created[2].clone()];
    let shared = vec![created[1].clone(), created[3].clone()];
    // Each row is an `ImageType` filter and the ids it must report.
    let cases: Vec<(Value, Vec<String>)> = vec![
        (json!({}), created.clone()),
        (json!({ "ImageType": IMAGE_TYPE_OWNED }), owned.clone()),
        (json!({ "ImageType": IMAGE_TYPE_SHARED }), shared),
        // Both filters together select the named images of that type only.
        (
            json!({ "ImageType": IMAGE_TYPE_OWNED, "ImageIds": created.clone() }),
            owned,
        ),
        (
            json!({ "ImageType": IMAGE_TYPE_SHARED, "ImageIds": vec![created[1].clone()] }),
            vec![created[1].clone()],
        ),
        (
            json!({ "ImageType": IMAGE_TYPE_SHARED, "ImageIds": vec![created[0].clone()] }),
            Vec::new(),
        ),
    ];

    for (request, expected) in cases {
        let reported: Vec<String> = walk_images(&router, &request, DESCRIBE_IMAGE_PAGE_SIZE)
            .await
            .iter()
            .map(image_id)
            .collect();
        assert_eq!(
            reported, expected,
            "case {request:?}: expected {expected:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn paging_walks_every_matching_image_exactly_once() {
    // Each row is a number of stored images, spanning both sides of a page boundary of
    // two, and gets its own emulator so the store holds exactly that many.
    let page_size = 2usize;
    for count in [0usize, 1, 2, 3, 5] {
        let (router, engine) = emulator_with_engine();
        let requests: Vec<NewImage> = (0..count)
            .map(|index| {
                image_request(
                    index,
                    OPERATING_SYSTEM_TYPE_VALUES[index % OPERATING_SYSTEM_TYPE_VALUES.len()],
                    None,
                )
            })
            .collect();
        let created = seed_images(&engine, &requests);
        settle(&engine);

        let request = json!({ "MaxResults": page_size });
        let walked: Vec<String> = walk_images(&router, &request, page_size)
            .await
            .iter()
            .map(image_id)
            .collect();
        assert_eq!(
            walked, created,
            "case count={count}: paging must walk every image once, in creation order"
        );
        let unique: BTreeSet<&String> = walked.iter().collect();
        assert_eq!(
            unique.len(),
            walked.len(),
            "case count={count}: a walk reports no image twice, got {walked:?}"
        );

        // The shape of the first page: full plus a NextToken whenever an image is left
        // beyond it, and no token once the walk is done.
        let (status, first) = call(&router, "DescribeWorkspaceImages", &request).await;
        assert_eq!(status, 200, "case count={count}: must answer 200, body {first:?}");
        assert_eq!(
            first["Images"].as_array().map(Vec::len),
            Some(count.min(page_size)),
            "case count={count}: the first page holds {} images, body {first:?}",
            count.min(page_size)
        );
        assert_eq!(
            first["NextToken"].is_string(),
            count > page_size,
            "case count={count}: a NextToken is reported exactly when an image is left, \
             body {first:?}"
        );
    }

    // Without `MaxResults` the page is the service's default size, so a store one image
    // past it pages too.
    let (router, engine) = emulator_with_engine();
    let requests: Vec<NewImage> = (0..DESCRIBE_IMAGE_PAGE_SIZE + 1)
        .map(|index| image_request(index, OPERATING_SYSTEM_TYPE_VALUES[0], None))
        .collect();
    let created = seed_images(&engine, &requests);
    settle(&engine);
    let (status, first) = call(&router, "DescribeWorkspaceImages", &json!({})).await;
    assert_eq!(status, 200, "case default page: must answer 200, body {first:?}");
    assert_eq!(
        first["Images"].as_array().map(Vec::len),
        Some(DESCRIBE_IMAGE_PAGE_SIZE),
        "case default page: the first page holds {DESCRIBE_IMAGE_PAGE_SIZE} images, body {first:?}"
    );
    let walked: Vec<String> = walk_images(&router, &json!({}), DESCRIBE_IMAGE_PAGE_SIZE)
        .await
        .iter()
        .map(image_id)
        .collect();
    assert_eq!(
        walked, created,
        "case default page: the walk reports every stored image once"
    );
}

#[tokio::test]
async fn image_tokens_and_page_sizes_outside_the_modelled_range_are_refused() {
    let (router, engine) = emulator_with_engine();
    seed_images(
        &engine,
        &[image_request(0, OPERATING_SYSTEM_TYPE_VALUES[0], None)],
    );
    settle(&engine);

    // A `NextToken` this service never minted names no page. The service mints a
    // fixed-width lower-case hex token, so neither a shorter one, nor an upper-case
    // spelling, nor a longer one is one of them.
    for token in ["not-a-token", "0000000000000001FF", "000000000000000F", "1"] {
        let request = json!({ "NextToken": token });
        let (status, body) = call(&router, "DescribeWorkspaceImages", &request).await;
        assert_eq!(
            status, 400,
            "case {token:?}: an unminted NextToken must be refused, body {body:?}"
        );
        assert!(
            error_code(&body).ends_with("InvalidParameterValuesException"),
            "case {token:?}: expected InvalidParameterValuesException, got {body:?}"
        );
    }

    // `MaxResults` is `range 1..25`: each published bound is served, and a value one
    // past either of them is refused.
    for max_results in [1, 25] {
        let request = json!({ "MaxResults": max_results });
        let (status, body) = call(&router, "DescribeWorkspaceImages", &request).await;
        assert_eq!(
            status, 200,
            "case MaxResults={max_results}: a published bound must be served, body {body:?}"
        );
    }
    for max_results in [0, 26] {
        let request = json!({ "MaxResults": max_results });
        let (status, body) = call(&router, "DescribeWorkspaceImages", &request).await;
        assert_eq!(
            status, 400,
            "case MaxResults={max_results}: a value outside 1..25 must be refused, body {body:?}"
        );
    }

    // A token this service DID mint is accepted, so the refusals above are about the
    // token's provenance and not about sending one at all.
    seed_images(
        &engine,
        &[image_request(1, OPERATING_SYSTEM_TYPE_VALUES[1], None)],
    );
    settle(&engine);
    let (_, first) = call(&router, "DescribeWorkspaceImages", &json!({ "MaxResults": 1 })).await;
    let token = first["NextToken"].as_str().unwrap_or_else(|| {
        panic!("a first page of one of two images carries a NextToken, got {first:?}")
    });
    let resumed = json!({ "MaxResults": 1, "NextToken": token });
    let (status, body) = call(&router, "DescribeWorkspaceImages", &resumed).await;
    assert_eq!(
        status, 200,
        "case {resumed:?}: a minted token must be accepted, body {body:?}"
    );
    assert_eq!(
        body["Images"].as_array().map(Vec::len),
        Some(1),
        "case {resumed:?}: the resumed page reports the image left, body {body:?}"
    );
}
