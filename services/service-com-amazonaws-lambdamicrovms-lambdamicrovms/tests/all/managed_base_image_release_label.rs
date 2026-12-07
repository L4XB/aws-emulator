// SPDX-License-Identifier: CC0-1.0

//! Tests for the RELEASE a published generation of an AWS-managed MicroVM base image ships,
//! and so for the pedigree an unpinned build on that base image records.
//!
//! RULE: the release label the managed base-image catalogue publishes for a generation is
//! that generation's OWN version — the integer counter the catalogue addresses the
//! generation by (`ListManagedMicrovmImageVersions$items[*].imageVersion`), written in the
//! `major.minor` form every version member of this API carries — so a request that pins no
//! `baseImageVersion` is resolved to the label of the NEWEST generation the catalogue had
//! published as of the call, with no offset between a generation's counter and the release
//! it ships, and that one resolved label is stored on the version record and projected
//! unchanged by every operation that reports it.
//!
//! Each test states that rule and exercises it over a SET of inputs: every generation of
//! every base image the catalogue publishes, each generation's own publication instant, and
//! every projection of a version record — the create, the status publication, the
//! configuration update that mints the next version, the single-version read and the
//! listing rows. The values any one row happens to carry are examples, not the
//! specification: the expected pedigree is derived from the generation counter a client
//! DISCOVERS over the wire rather than read back off the label the service answers from.
//!
//! The wire harness (`emulator`, `call`, `image_body`, …) is the one `microvm_lifecycle`
//! owns and the version-record accessors are the ones `base_image_release_as_of` owns, so
//! neither is written twice.

use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    latest_managed_base_image_version, managed_base_image_arn, managed_base_image_release_as_of,
    managed_base_image_version_label, managed_base_image_version_published_at,
    published_managed_base_image_versions, FIRST_IMAGE_VERSION, MANAGED_BASE_IMAGE_IDS,
    VERSION_STATUS_INACTIVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::base_image_release_as_of::{
    get_version, listed_pedigrees, poll_until_updatable, update_image, update_version_status,
};
use crate::microvm_lifecycle::{as_uri_value, call, emulator, image_body, REGION};

/// The releases the AWS-managed catalogue publishes, as `(base image id, generation, the
/// release that generation ships)`.
///
/// Source: recorded AWS behaviour. A `CreateMicrovmImage` naming the managed Amazon Linux
/// 2023 base image and pinning no `baseImageVersion` is answered with `baseImageVersion`
/// `1.0` while the newest generation the catalogue publishes for that base image is the
/// counter `1` — so the release a generation ships is its counter in the `major.minor` form
/// a version of this API is published in. The row for the catalogue's earlier generation
/// follows the same published rule.
///
/// Written out here rather than read off the table the service answers from
/// (`state::MANAGED_BASE_IMAGE_VERSIONS`), so a catalogue whose labels drift away from the
/// generations they belong to fails this suite.
const PUBLISHED_RELEASES: &[(&str, &str, &str)] =
    &[("al2023-1", "1", "1.0"), ("al2023-1", "0", "0.0")];

/// The release the catalogue publishes for the generation `generation`: that generation's
/// own counter in the `major.minor` label form, which is the rule under test stated once.
fn release_of_generation(generation: &str) -> String {
    format!("{generation}.0")
}

/// `at` as whole milliseconds since the Unix epoch — the resolution this service keeps
/// every instant at, and the one the catalogue's publication instants are published with.
fn epoch_millis(at: DateTime) -> i64 {
    at.secs() * 1_000 + i64::from(at.subsec_nanos() / 1_000_000)
}

/// The generations `ListManagedMicrovmImageVersions` serves for `image_id`, newest first —
/// what a client DISCOVERS to pin, and what the release each generation ships is derived
/// from here.
async fn discovered_generations(
    router: &MultiServiceRouter,
    image_id: &str,
    case: &str,
) -> Vec<String> {
    let uri = format!(
        "/2025-09-09/managed-microvm-images/{}/versions",
        as_uri_value(image_id)
    );
    let (status, body) = call(router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the catalogue listing got {status} {body}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: items is a list, got {body}"))
        .iter()
        .map(|item| {
            item["imageVersion"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: every row carries a version, got {item}"))
                .to_string()
        })
        .collect()
}

/// `POST /2025-09-09/microvm-images`, asserting the modelled 201.
async fn create_image(router: &MultiServiceRouter, name: &str, extra: Value) -> Value {
    let (status, body) = call(
        router,
        "POST",
        "/2025-09-09/microvm-images",
        Some(image_body(name, extra)),
    )
    .await;
    assert_eq!(status, 201, "create {name:?}: got {status} {body}");
    body
}

/// RULE: every generation the catalogue publishes ships the release its own counter names
/// in `major.minor` form, so no generation's release is offset from the counter the
/// catalogue addresses it by and the newest generation's release is what an unpinned build
/// resolves to.
#[test]
fn every_published_generation_ships_its_counter_as_a_major_minor_release() {
    // Rows: every generation of every base image the catalogue publishes, read off the
    // catalogue rather than named here, so a generation added to it is covered too.
    for image_id in MANAGED_BASE_IMAGE_IDS {
        let generations = published_managed_base_image_versions(image_id);
        assert!(
            !generations.is_empty(),
            "case {image_id:?}: the catalogue publishes a generation of this base image"
        );
        for generation in &generations {
            let case = format!("{image_id} generation {generation}");
            let expected = release_of_generation(generation);
            let label = managed_base_image_version_label(image_id, generation);
            assert_eq!(
                label,
                Some(expected.as_str()),
                "case {case:?}: expected the release {expected:?} the counter names, got \
                 {label:?}"
            );
        }

        // The newest published generation's release is the one an unpinned build on this
        // base image is placed on, so the resolution carries no offset either.
        let newest = latest_managed_base_image_version(image_id)
            .unwrap_or_else(|| panic!("case {image_id:?}: the catalogue publishes a generation"));
        let resolved = managed_base_image_version_label(image_id, newest);
        assert_eq!(
            resolved,
            Some(release_of_generation(newest).as_str()),
            "case {image_id:?}: expected the newest generation {newest:?} to ship its own \
             release, got {resolved:?}"
        );
    }

    // Each recorded row is published by the catalogue with the release AWS reports for it —
    // the newest generation the recording pins, and the earlier generation it does not.
    for (image_id, generation, release) in PUBLISHED_RELEASES {
        let case = format!("{image_id} generation {generation}");
        let served = managed_base_image_version_label(image_id, generation);
        assert_eq!(
            served,
            Some(*release),
            "case {case:?}: expected the published release {release:?}, got {served:?}"
        );
    }
}

/// RULE: the release an unpinned build is placed on is resolved AS OF the call, from the
/// newest generation published by then — so at the instant AWS publishes a generation the
/// resolution is that generation's own release, and before the catalogue published anything
/// for a base image there is no release to resolve at all.
#[test]
fn the_release_resolved_as_of_a_publication_instant_is_that_generations_release() {
    for image_id in MANAGED_BASE_IMAGE_IDS {
        let generations = published_managed_base_image_versions(image_id);

        // Rows: each published generation's own publication instant, and the millisecond
        // just after it — both inside the span where that generation is the newest one.
        for generation in &generations {
            let published_at = managed_base_image_version_published_at(image_id, generation)
                .unwrap_or_else(|| {
                    panic!("case {image_id:?}: generation {generation:?} carries its instant")
                });
            let expected = release_of_generation(generation);
            for (case, at) in [
                (
                    format!("{image_id}: the instant generation {generation} was published"),
                    published_at,
                ),
                (
                    format!("{image_id}: a millisecond after generation {generation}"),
                    DateTime::from_millis(epoch_millis(published_at) + 1),
                ),
            ] {
                let resolved = managed_base_image_release_as_of(image_id, at);
                assert_eq!(
                    resolved,
                    Some(expected.as_str()),
                    "case {case:?}: expected the release {expected:?}, got {resolved:?}"
                );
            }
        }

        // One past the published bound: before the oldest generation was published the
        // catalogue shipped no release of this base image, so nothing resolves.
        let oldest = generations
            .last()
            .copied()
            .unwrap_or_else(|| panic!("case {image_id:?}: the catalogue publishes a generation"));
        let first_published = managed_base_image_version_published_at(image_id, oldest)
            .map(epoch_millis)
            .unwrap_or_else(|| {
                panic!("case {image_id:?}: generation {oldest:?} carries its instant")
            });
        let resolved =
            managed_base_image_release_as_of(image_id, DateTime::from_millis(first_published - 1));
        assert_eq!(
            resolved, None,
            "case {image_id:?}: no release is published before the first generation was, got \
             {resolved:?}"
        );
    }
}

/// RULE: a build that pins no `baseImageVersion` on an AWS-managed base image records the
/// release the newest generation a client DISCOVERS through the catalogue ships — that
/// generation's counter in `major.minor` form — and every projection of the version record
/// reports the one stored label: the create's own 201, the status publication, the
/// configuration update that mints the next version, the single-version read and each
/// listing row. A request that PINS a version is recorded with what it pinned, verbatim.
#[tokio::test]
async fn every_projection_reports_the_release_the_discovered_generation_ships() {
    let router = emulator();

    for image_id in MANAGED_BASE_IMAGE_IDS {
        let base_image_arn = managed_base_image_arn(REGION, image_id);
        let discovered = discovered_generations(&router, image_id, image_id).await;
        let newest = discovered
            .first()
            .unwrap_or_else(|| panic!("case {image_id:?}: the catalogue listing serves a row"))
            .clone();
        // The pedigree an unpinned build must carry, derived from the counter the listing
        // served rather than from the label the service answers from.
        let resolved = release_of_generation(&newest);

        // Rows: what the create says about the base-image version — nothing at all (so the
        // service resolves it), the bare generation counter the catalogue publishes, and a
        // release label of the caller's own choosing. The two pinned rows come back
        // verbatim, which is what isolates the resolution in the first.
        let rows: Vec<(String, Value, String)> = vec![
            (
                format!("{image_id}: pinned nothing"),
                json!({"baseImageArn": base_image_arn}),
                resolved.clone(),
            ),
            (
                format!("{image_id}: pinned the discovered generation {newest}"),
                json!({"baseImageArn": base_image_arn, "baseImageVersion": newest}),
                newest.clone(),
            ),
            (
                format!("{image_id}: pinned a release of its own choosing"),
                json!({"baseImageArn": base_image_arn, "baseImageVersion": "9.9"}),
                "9.9".to_string(),
            ),
        ];

        for (index, (case, extra, expected)) in rows.into_iter().enumerate() {
            let name = format!("discovered-release-{index}");
            let created = create_image(&router, &name, extra).await;
            let answered = created["baseImageVersion"].as_str().map(str::to_string);
            assert_eq!(
                answered.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the create to record {expected:?}, got {answered:?}"
            );
            let image_arn = created["imageArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the create answers an ARN, got {created}"))
                .to_string();

            let (status, read) = get_version(&router, &image_arn, FIRST_IMAGE_VERSION).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the version read got {status} {read}"
            );
            assert_eq!(
                read["baseImageVersion"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected the version read to report {expected:?}, got {read}"
            );

            let (status, published) = update_version_status(
                &router,
                &image_arn,
                FIRST_IMAGE_VERSION,
                VERSION_STATUS_INACTIVE,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the status publication got {status} {published}"
            );
            assert_eq!(
                published["baseImageVersion"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: a status change does not re-resolve the pedigree, got \
                 {published}"
            );

            // A configuration update mints the image's next version, which resolves the
            // pedigree again from the base image it names — so an unpinned update records
            // the discovered generation's release whatever the create pinned.
            poll_until_updatable(&router, &image_arn, &case).await;
            let (status, updated) = update_image(
                &router,
                &image_arn,
                &name,
                json!({"baseImageArn": managed_base_image_arn(REGION, image_id),
                       "description": "a further revision"}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the configuration update got {status} {updated}"
            );
            assert_eq!(
                updated["baseImageVersion"].as_str(),
                Some(resolved.as_str()),
                "case {case:?}: expected the unpinned update to resolve {resolved:?}, got \
                 {updated}"
            );
            let minted = updated["imageVersion"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the update mints a version, {updated}"))
                .to_string();

            let listed = listed_pedigrees(&router, &image_arn, &case).await;
            let mut expected_rows = vec![
                (FIRST_IMAGE_VERSION.to_string(), expected.clone()),
                (minted, resolved.clone()),
            ];
            expected_rows.sort();
            let mut got_rows = listed.clone();
            got_rows.sort();
            assert_eq!(
                got_rows, expected_rows,
                "case {case:?}: expected every listing row to carry its own version's \
                 pedigree, got {listed:?}"
            );
        }
    }
}
