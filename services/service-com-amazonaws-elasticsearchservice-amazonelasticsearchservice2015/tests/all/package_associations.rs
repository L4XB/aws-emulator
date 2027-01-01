// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the package/domain **association** surface —
//! `AssociatePackage` and the two reads of it, `ListPackagesForDomain` and
//! `ListDomainsForPackage` — driven as real restJson1 requests through the
//! router.
//!
//! The rules under test, each asserted over a SET of inputs rather than one
//! recorded call:
//!
//! 1. A domain takes a package only once it is on the latest service software,
//!    which a domain still provisioning a change is not: that associate is
//!    refused with the modelled 400 `ValidationException` and writes nothing, so
//!    both lists still report an empty `DomainPackageDetailsList`.
//! 2. An accepted associate PERSISTS the association and answers with the stored
//!    record's own `DomainPackageDetails`; both lists answer from that same
//!    record, so the three cannot disagree.
//! 3. The association is `ASSOCIATING` for a non-zero span and then settles on
//!    `ACTIVE`, and no read moves it.
//! 4. Each list reports only the associations of the resource it names, in a
//!    stable order, and `MaxResults`/`NextToken` page that set.
//! 5. A package or a domain the Region does not hold resolves to nothing: an
//!    unresolvable `PackageID` is refused as invalid input with the service's fixed
//!    sentence, and an unresolvable `DomainName` with the domain's own
//!    software-version precondition, which the control plane cannot confirm for a
//!    name it holds no domain under.
//! 6. An associate naming a package the domain ALREADY holds asks for no change
//!    and is refused with the modelled 409 `ConflictException`, whatever status
//!    the held association is in.
//! 7. That refusal WRITES NOTHING and is stable: however many times it is
//!    repeated, the held association's stored members are exactly what they
//!    were — `LastUpdated` included, so no repeat re-stamps the record — and the
//!    association still settles on the schedule its own install started.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::state::PACKAGE_NOT_FOUND_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// The refusal AWS gives an associate against a domain that is not yet on the
/// latest service software. The sentence pair is the whole message, trailing
/// space included; nothing is interpolated into it.
const NOT_ON_LATEST_SOFTWARE: &str =
    "The domain is not on the latest software version. Upgrade the domain to start using this \
     feature. ";

/// The refusal AWS gives an associate that asks for an association the domain
/// already holds. Fixed text for the condition: it is about the REQUEST rather
/// than the values it carried, so neither the package nor the domain appears in
/// it.
const ALREADY_IN_DESIRED_STATE: &str = "Package is already in desired state";

async fn create_domain(router: &MultiServiceRouter, name: &str) -> Answer {
    call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/es/domain",
        Some(&json!({
            "DomainName": name,
            "ElasticsearchVersion": "7.10",
            "ElasticsearchClusterConfig": {
                "InstanceType": "t2.small.elasticsearch",
                "InstanceCount": 1
            },
            "EBSOptions": {"EBSEnabled": true, "VolumeType": "gp2", "VolumeSize": 10}
        })),
    )
    .await
}

/// A created domain's name, asserted to have been stored.
async fn domain(router: &MultiServiceRouter, name: &str) -> String {
    let created = create_domain(router, name).await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: the domain create must answer 200, got {} {}",
        created.status, created.body
    );
    name.to_string()
}

/// A created package's minted id.
async fn package(router: &MultiServiceRouter, name: &str) -> String {
    let created = call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages",
        Some(&json!({
            "PackageName": name,
            "PackageType": "TXT-DICTIONARY",
            "PackageSource": {"S3BucketName": "pkg-bucket", "S3Key": "pkg.txt"}
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: the package create must answer 200, got {} {}",
        created.status, created.body
    );
    created.text(name, "/PackageDetails/PackageID")
}

async fn associate(router: &MultiServiceRouter, package_id: &str, domain_name: &str) -> Answer {
    call_in(
        router,
        REGION,
        "POST",
        &format!("/2015-01-01/packages/associate/{package_id}/{domain_name}"),
        None,
    )
    .await
}

async fn packages_for_domain(
    router: &MultiServiceRouter,
    domain_name: &str,
    query: &str,
) -> Answer {
    call_in(
        router,
        REGION,
        "GET",
        &format!("/2015-01-01/domain/{domain_name}/packages{query}"),
        None,
    )
    .await
}

async fn domains_for_package(router: &MultiServiceRouter, package_id: &str, query: &str) -> Answer {
    call_in(
        router,
        REGION,
        "GET",
        &format!("/2015-01-01/packages/{package_id}/domains{query}"),
        None,
    )
    .await
}

/// The `DomainPackageDetails` entries a list reported, in the order it gave
/// them.
fn listed(answer: &Answer, case: &str) -> Vec<Value> {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: a list must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer
        .at(case, "/DomainPackageDetailsList")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: DomainPackageDetailsList is not a list, got {body}",
                body = answer.body
            )
        })
        .clone()
}

/// A GENEROUS deadline for a move the clock owes: far above the emulator's own
/// span, because what a poll waits for is the CONDITION and not a duration.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long one poll waits before looking again.
const POLL_PAUSE: Duration = Duration::from_millis(25);

/// Associate `package_id` with `domain_name` once the domain is on its service
/// software: the associate is refused while the domain's own create is still
/// provisioning, so the call is retried until it is SERVED (or anything other
/// than that refusal comes back), rather than waited out for a fixed time.
async fn associate_when_ready(
    router: &MultiServiceRouter,
    package_id: &str,
    domain_name: &str,
) -> Answer {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let answer = associate(router, package_id, domain_name).await;
        let provisioning = answer.status == 400
            && answer
                .body
                .pointer("/message")
                .and_then(Value::as_str)
                .is_some_and(|message| message == NOT_ON_LATEST_SOFTWARE);
        if !provisioning || std::time::Instant::now() >= deadline {
            return answer;
        }
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Look at the packages of `domain_name` until the association reports `status`,
/// or [`SETTLE_DEADLINE`] passes, and hand back what it last reported.
async fn poll_until_status(
    router: &MultiServiceRouter,
    domain_name: &str,
    status: &str,
) -> Vec<String> {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let listing = packages_for_domain(router, domain_name, "").await;
        let reported = member_of(&listed(&listing, "the poll"), "DomainPackageStatus");
        if reported.iter().all(|held| held == status) || std::time::Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The value of `member` in every entry a list reported.
fn member_of(entries: &[Value], member: &str) -> Vec<String> {
    entries
        .iter()
        .map(|entry| {
            entry
                .pointer(&format!("/{member}"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// RULE 1: a domain that has not finished provisioning a change is not on the
/// latest service software, so the associate is refused and nothing is written.
#[tokio::test]
async fn an_associate_on_a_domain_that_is_still_provisioning_is_refused_and_writes_nothing() {
    // A domain's CREATE settles with the call that asks for it, so what a later
    // call can find in flight is an IN-PLACE change; the rows differ along what
    // that change touches, because none of that decides the gate.
    let changes: &[(&str, Value)] = &[
        (
            "while a cluster resize is provisioning",
            json!({"ElasticsearchClusterConfig": {
                "InstanceType": "t2.small.elasticsearch",
                "InstanceCount": 2
            }}),
        ),
        (
            "while a storage change is provisioning",
            json!({"EBSOptions": {"EBSEnabled": true, "VolumeType": "gp2", "VolumeSize": 20}}),
        ),
        (
            "while an advanced option is provisioning",
            json!({"AdvancedOptions": {"rest.action.multi.allow_explicit_index": "true"}}),
        ),
    ];
    for (case, change) in changes {
        let router = router();
        let package_id = package(&router, "assoc-gate-dict").await;
        let domain_name = domain(&router, "assoc-gate-domain").await;

        // The gate is about the domain being mid-change, so the change is
        // started here and the associate below arrives while it is in flight.
        let updated = call_in(
            &router,
            REGION,
            "POST",
            &format!("/2015-01-01/es/domain/{domain_name}/config"),
            Some(change),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the config update must answer 200, got {} {}",
            updated.status, updated.body
        );

        let refused = associate(&router, &package_id, &domain_name).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: the associate must be refused with 400, got {} {}",
            refused.status, refused.body
        );
        assert!(
            refused.error_type.contains("ValidationException"),
            "case {case:?}: the error must be ValidationException, got {:?} / {}",
            refused.error_type,
            refused.body
        );
        assert_eq!(
            refused.body.pointer("/message").and_then(Value::as_str),
            Some(NOT_ON_LATEST_SOFTWARE),
            "case {case:?}: expected the latest-software sentence pair, got {:?}",
            refused.body.pointer("/message")
        );

        // The refused call is a no-op on BOTH sides of the association.
        let on_domain = packages_for_domain(&router, &domain_name, "").await;
        let on_package = domains_for_package(&router, &package_id, "").await;
        assert!(
            listed(&on_domain, case).is_empty(),
            "case {case:?}: the domain must report no associated package, got {}",
            on_domain.body
        );
        assert!(
            listed(&on_package, case).is_empty(),
            "case {case:?}: the package must report no associated domain, got {}",
            on_package.body
        );
    }
}

/// RULES 2 and 3: an accepted associate persists the association, both lists
/// answer from it, and the clock alone moves it from ASSOCIATING to ACTIVE.
#[tokio::test]
async fn an_accepted_associate_persists_and_both_lists_answer_from_the_store() {
    let router = router();
    let package_id = package(&router, "assoc-live-dict").await;
    let domain_name = domain(&router, "assoc-live-domain").await;

    // Served once the domain's create has landed, which the call itself reports.
    let associated = associate_when_ready(&router, &package_id, &domain_name).await;
    assert_eq!(
        associated.status, 200,
        "the associate must answer 200, got {} {}",
        associated.status, associated.body
    );
    let details = "/DomainPackageDetails";
    for (member, value) in [
        ("PackageID", package_id.clone()),
        ("PackageName", "assoc-live-dict".to_string()),
        ("PackageType", "TXT-DICTIONARY".to_string()),
        ("DomainName", domain_name.clone()),
        ("DomainPackageStatus", "ASSOCIATING".to_string()),
        ("PackageVersion", "v1".to_string()),
        ("ReferencePath", format!("analyzers/{package_id}")),
    ] {
        assert_eq!(
            associated.at("the accepted associate", &format!("{details}/{member}")),
            &json!(value),
            "case {member:?}: expected {value:?}, got {:?}",
            associated.body.pointer(&format!("{details}/{member}"))
        );
    }
    assert!(
        !associated.missing(&format!("{details}/LastUpdated")),
        "LastUpdated must be reported, got {}",
        associated.body
    );

    // Two reads inside the install span agree: a read must not move the status.
    for case in ["first read while associating", "second read while associating"] {
        for entries in [
            listed(&packages_for_domain(&router, &domain_name, "").await, case),
            listed(&domains_for_package(&router, &package_id, "").await, case),
        ] {
            assert_eq!(
                member_of(&entries, "DomainPackageStatus"),
                vec!["ASSOCIATING".to_string()],
                "case {case:?}: the association must still be ASSOCIATING, got {entries:?}"
            );
            assert_eq!(
                member_of(&entries, "PackageID"),
                vec![package_id.clone()],
                "case {case:?}: the entry must name the associated package, got {entries:?}"
            );
            assert_eq!(
                member_of(&entries, "DomainName"),
                vec![domain_name.clone()],
                "case {case:?}: the entry must name the associated domain, got {entries:?}"
            );
        }
    }

    // The transition is the clock's own: the reads below look until it has
    // landed rather than moving it.
    assert_eq!(
        poll_until_status(&router, &domain_name, "ACTIVE").await,
        vec!["ACTIVE".to_string()],
        "the install must settle on ACTIVE"
    );
    for case in ["first read once installed", "second read once installed"] {
        for entries in [
            listed(&packages_for_domain(&router, &domain_name, "").await, case),
            listed(&domains_for_package(&router, &package_id, "").await, case),
        ] {
            assert_eq!(
                member_of(&entries, "DomainPackageStatus"),
                vec!["ACTIVE".to_string()],
                "case {case:?}: the install is due, so the association must be ACTIVE, got \
                 {entries:?}"
            );
        }
    }

    // Associating the same pair again asks for no change: the package is
    // already installed, so the call is refused as a conflict with the state the
    // association is already in and adds no second entry.
    let again = associate(&router, &package_id, &domain_name).await;
    assert_eq!(
        again.status, 409,
        "a repeated associate must be refused 409, got {} {}",
        again.status, again.body
    );
    assert_eq!(
        again.error_type, "ConflictException",
        "a repeated associate must name ConflictException, got {:?} {}",
        again.error_type, again.body
    );
    assert_eq!(
        again.text("the repeated associate", "/message"),
        ALREADY_IN_DESIRED_STATE,
        "a repeated associate must carry the service's own sentence, got {}",
        again.body
    );
    assert_eq!(
        listed(
            &packages_for_domain(&router, &domain_name, "").await,
            "after the repeat"
        )
        .len(),
        1,
        "a repeated associate must not add a second entry"
    );
    assert_eq!(
        member_of(
            &listed(
                &packages_for_domain(&router, &domain_name, "").await,
                "after the repeat"
            ),
            "DomainPackageStatus"
        ),
        vec!["ACTIVE".to_string()],
        "a refused repeat must leave the stored association exactly as it was"
    );
}

/// RULE 4: each list reports the associations of the resource it names, in a
/// stable order, and pages them.
#[tokio::test]
async fn each_list_reports_its_own_resources_associations_and_pages_them() {
    let router = router();
    // Three packages and two domains, associated in a cross pattern: every
    // package on the first domain, and only the first package on the second.
    let mut package_ids = Vec::new();
    for name in ["assoc-dict-one", "assoc-dict-two", "assoc-dict-three"] {
        package_ids.push(package(&router, name).await);
    }
    let first = domain(&router, "assoc-domain-first").await;
    let second = domain(&router, "assoc-domain-second").await;

    for package_id in &package_ids {
        let answer = associate(&router, package_id, &first).await;
        assert_eq!(
            answer.status, 200,
            "associating {package_id} with {first} must answer 200, got {} {}",
            answer.status, answer.body
        );
    }
    let answer = associate(&router, &package_ids[0], &second).await;
    assert_eq!(
        answer.status, 200,
        "associating the shared package with {second} must answer 200, got {} {}",
        answer.status, answer.body
    );

    // Rows: each resource, with the set it must report.
    let on_first = listed(&packages_for_domain(&router, &first, "").await, "the first domain");
    let mut ids_on_first = member_of(&on_first, "PackageID");
    let mut expected_ids = package_ids.clone();
    ids_on_first.sort();
    expected_ids.sort();
    assert_eq!(
        ids_on_first, expected_ids,
        "the first domain must report every package associated with it"
    );

    let on_second = listed(
        &packages_for_domain(&router, &second, "").await,
        "the second domain",
    );
    assert_eq!(
        member_of(&on_second, "PackageID"),
        vec![package_ids[0].clone()],
        "the second domain must report only its own association"
    );

    let shared = listed(
        &domains_for_package(&router, &package_ids[0], "").await,
        "the shared package",
    );
    let mut domains_of_shared = member_of(&shared, "DomainName");
    domains_of_shared.sort();
    assert_eq!(
        domains_of_shared,
        vec![first.clone(), second.clone()],
        "the shared package must report both domains"
    );

    let lone = listed(
        &domains_for_package(&router, &package_ids[1], "").await,
        "a package on one domain",
    );
    assert_eq!(
        member_of(&lone, "DomainName"),
        vec![first.clone()],
        "a package associated once must report that one domain"
    );

    // A list reports the same order twice, which is what lets a token name a
    // place in the set.
    let repeated = listed(
        &packages_for_domain(&router, &first, "").await,
        "the same request twice",
    );
    assert_eq!(
        member_of(&repeated, "PackageID"),
        member_of(&on_first, "PackageID"),
        "two identical lists must report the same order"
    );

    // Rows differ along the page size, including one past the set's own size.
    for page_size in [1_usize, 2, 3, 5] {
        let case = format!("page size {page_size}");
        let mut walked: Vec<Value> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let query = match &token {
                Some(token) => format!("?maxResults={page_size}&nextToken={token}"),
                None => format!("?maxResults={page_size}"),
            };
            let page = packages_for_domain(&router, &first, &query).await;
            let entries = listed(&page, &case);
            assert!(
                entries.len() <= page_size,
                "case {case:?}: a page must not exceed the page size, got {} entries",
                entries.len()
            );
            walked.extend(entries);
            pages += 1;
            assert!(
                pages <= 4,
                "case {case:?}: paging must terminate, walked {pages} pages"
            );
            token = page
                .body
                .pointer("/NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            member_of(&walked, "PackageID"),
            member_of(&on_first, "PackageID"),
            "case {case:?}: paging must walk the whole set in order"
        );
    }

    for (case, query) in [
        (
            "a token this service never minted",
            "?nextToken=pkg-not-a-real-token",
        ),
        ("an empty token", "?nextToken="),
    ] {
        let refused = packages_for_domain(&router, &first, query).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a token naming no entry must be refused with 400, got {} {}",
            refused.status, refused.body
        );
        assert!(
            refused.error_type.contains("ValidationException"),
            "case {case:?}: the error must be ValidationException, got {:?} / {}",
            refused.error_type,
            refused.body
        );
    }
}

/// RULE 2 (lifetime): an association belongs to the domain it is on, so
/// deleting the domain takes the association with it.
#[tokio::test]
async fn deleting_a_domain_takes_its_associations_with_it() {
    let router = router();
    let package_id = package(&router, "assoc-deleted-dict").await;
    let kept = domain(&router, "assoc-kept-domain").await;
    let doomed = domain(&router, "assoc-doomed-domain").await;

    for domain_name in [&kept, &doomed] {
        let answer = associate(&router, &package_id, domain_name).await;
        assert_eq!(
            answer.status, 200,
            "associating with {domain_name} must answer 200, got {} {}",
            answer.status, answer.body
        );
    }
    let before = listed(
        &domains_for_package(&router, &package_id, "").await,
        "before the delete",
    );
    assert_eq!(
        before.len(),
        2,
        "the package must report both domains first, got {before:?}"
    );

    let deleted = call_in(
        &router,
        REGION,
        "DELETE",
        &format!("/2015-01-01/es/domain/{doomed}"),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "the delete must answer 200, got {} {}",
        deleted.status, deleted.body
    );

    let after = listed(
        &domains_for_package(&router, &package_id, "").await,
        "after the delete",
    );
    assert_eq!(
        member_of(&after, "DomainName"),
        vec![kept.clone()],
        "the package must report only the domain that still exists, got {after:?}"
    );
}

/// RULE 5: a package or domain this Region does not hold resolves to nothing, each
/// refused in the class this API answers for THAT resource, and the refusal writes
/// nothing.
#[tokio::test]
async fn a_resource_the_region_does_not_hold_is_not_found() {
    let router = router();
    let package_id = package(&router, "assoc-missing-dict").await;
    let domain_name = domain(&router, "assoc-missing-dom").await;

    // Rows differ along WHICH half of the pair is absent, and in one row the
    // pair exists but in another Region. The two halves are refused differently:
    // an id resolving to no package is a bad input VALUE, while a name this Region
    // holds no domain under is one the control plane cannot confirm is on the
    // latest service software, which is the precondition the associate reports
    // about a domain (`super::package_feature_precondition`).
    for (case, id, name, region, status, class, message) in [
        (
            "a package id nothing minted",
            "pkg-0000000000000000".to_string(),
            domain_name.clone(),
            REGION,
            400,
            "ValidationException",
            PACKAGE_NOT_FOUND_MESSAGE.to_string(),
        ),
        (
            "a domain that was never created",
            package_id.clone(),
            "assoc-absent-dom".to_string(),
            REGION,
            400,
            "ValidationException",
            NOT_ON_LATEST_SOFTWARE.to_string(),
        ),
        (
            // The package is resolved first, so the Region that holds neither
            // answers for the package.
            "both halves in a Region that holds neither",
            package_id.clone(),
            domain_name.clone(),
            "eu-west-1",
            400,
            "ValidationException",
            PACKAGE_NOT_FOUND_MESSAGE.to_string(),
        ),
    ] {
        let refused = call_in(
            &router,
            region,
            "POST",
            &format!("/2015-01-01/packages/associate/{id}/{name}"),
            None,
        )
        .await;
        assert_eq!(
            refused.status, status,
            "case {case:?}: the associate must be refused with {status}, got {} {}",
            refused.status, refused.body
        );
        assert!(
            refused.error_type.contains(class),
            "case {case:?}: the error must be {class}, got {:?} / {}",
            refused.error_type,
            refused.body
        );
        assert_eq!(
            refused.text(case, "/message"),
            message,
            "case {case:?}: unexpected message, got {}",
            refused.body
        );
    }

    for (case, status, class, answer) in [
        (
            "a domain that was never created",
            404,
            "ResourceNotFoundException",
            packages_for_domain(&router, "assoc-absent-dom", "").await,
        ),
        (
            "a package id nothing minted",
            400,
            "ValidationException",
            domains_for_package(&router, "pkg-0000000000000000", "").await,
        ),
    ] {
        assert_eq!(
            answer.status, status,
            "case {case:?}: the list must be refused with {status}, got {} {}",
            answer.status, answer.body
        );
        assert!(
            answer.error_type.contains(class),
            "case {case:?}: the error must be {class}, got {:?} / {}",
            answer.error_type,
            answer.body
        );
    }

    let after = packages_for_domain(&router, &domain_name, "").await;
    assert!(
        listed(&after, "after every refusal").is_empty(),
        "a refused associate must write nothing, got {}",
        after.body
    );
}

/// RULE 6: an associate naming a package the domain ALREADY holds asks for no
/// change and is refused with the modelled 409 `ConflictException`, whatever
/// status the held association is in — while a pair the domain does NOT hold is
/// still associated normally.
///
/// The rows span the class the rule is about: the number of packages the domain
/// already holds, WHICH of the domain's packages the repeat names, and whether
/// the held association is still installing or has settled. The one recorded
/// case (a settled single association, repeated) is one row of it.
#[tokio::test]
async fn an_associate_of_a_package_the_domain_already_holds_is_refused() {
    let router = router();
    let first = package(&router, "assoc-repeat-one").await;
    let second = package(&router, "assoc-repeat-two").await;
    let holder = domain(&router, "assoc-repeat-dom").await;
    let other = domain(&router, "assoc-repeat-other").await;

    // The domain takes the first package; the repeat below is issued at once,
    // while that association is still installing: what the domain HOLDS is what
    // the call asks for, so there is nothing left to ask for.
    let installed = associate_when_ready(&router, &first, &holder).await;
    assert_eq!(
        installed.status, 200,
        "the first associate must answer 200, got {} {}",
        installed.status, installed.body
    );
    let in_flight = associate(&router, &first, &holder).await;
    assert_refused_as_held(&in_flight, "the repeat while the install is still in flight");

    // The same repeat once the install has SETTLED: the status the association
    // rests in does not change the answer, because the condition is about the
    // domain already holding the package.
    assert_eq!(
        poll_until_status(&router, &holder, "ACTIVE").await,
        vec!["ACTIVE".to_string()],
        "the install must settle on ACTIVE before the settled row runs"
    );
    let settled = associate(&router, &first, &holder).await;
    assert_refused_as_held(&settled, "the repeat of the only package the domain holds");

    // A pair the domain does NOT hold is a different request: the second package
    // installs on the same domain, and the first package installs on the other
    // domain, both answering with their own stored details.
    for (case, package_id, domain_name) in [
        ("a second package on the same domain", &second, &holder),
        ("the same package on another domain", &first, &other),
    ] {
        let accepted = associate_when_ready(&router, package_id, domain_name).await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: expected 200, got {} {}",
            accepted.status, accepted.body
        );
        assert_eq!(
            &accepted.text(case, "/DomainPackageDetails/PackageID"),
            package_id,
            "case {case:?}: the answer must name the package it associated, got {}",
            accepted.body
        );
    }
    // And each repeat of THOSE pairs is refused in turn, so the rule holds for
    // every pair a domain holds rather than only for the first one.
    for (case, package_id, domain_name) in [
        ("the repeat of the second package", &second, &holder),
        ("the repeat on the other domain", &first, &other),
    ] {
        let refused = associate(&router, package_id, domain_name).await;
        assert_refused_as_held(&refused, case);
    }

    // Nothing a refusal did grew either list: the holder reports its two
    // packages and the other domain its one.
    assert_eq!(
        member_of(
            &listed(&packages_for_domain(&router, &holder, "").await, "the holder"),
            "PackageID"
        )
        .len(),
        2,
        "the refusals must leave the holder with exactly the two packages it took"
    );
    assert_eq!(
        member_of(
            &listed(
                &packages_for_domain(&router, &other, "").await,
                "the other domain"
            ),
            "PackageID"
        ),
        vec![first.clone()],
        "the refusals must leave the other domain with exactly the package it took"
    );
}

/// Assert ONE refused repeat: the modelled conflict, its status and the
/// service's own sentence for a request asking for the state the resource is
/// already in.
fn assert_refused_as_held(answer: &Answer, case: &str) {
    assert_eq!(
        answer.status, 409,
        "case {case:?}: expected 409, got {} {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_type, "ConflictException",
        "case {case:?}: expected ConflictException, got {:?} {}",
        answer.error_type, answer.body
    );
    assert_eq!(
        answer.text(case, "/message"),
        ALREADY_IN_DESIRED_STATE,
        "case {case:?}: expected the service's own sentence, got {}",
        answer.body
    );
}

/// How many repeats one row of RULE 7 issues against the held association.
///
/// The rows differ along the repeat COUNT, so a refusal that wrote on the first
/// call and one that wrote only on a later call are both caught; the recorded
/// case (a single repeat) is the first row.
const REPEAT_COUNTS: [usize; 3] = [1, 3, 5];

/// RULE 7: the refusal of a repeat is WRITE-FREE and stable — the held
/// association keeps every stored member it had, `LastUpdated` included, and
/// still settles on the schedule its own install started.
#[tokio::test]
async fn a_refused_repeat_leaves_the_held_association_exactly_as_it_was() {
    let router = router();
    for repeats in REPEAT_COUNTS {
        let case = format!("{repeats} repeat(s)");
        let package_id = package(&router, &format!("assoc-stable-dict-{repeats}")).await;
        let domain_name = domain(&router, &format!("assoc-stable-dom-{repeats}")).await;
        let installed = associate_when_ready(&router, &package_id, &domain_name).await;
        assert_eq!(
            installed.status, 200,
            "case {case:?}: the install must answer 200, got {} {}",
            installed.status, installed.body
        );

        // The record the store holds the instant the install returned: every
        // later read of this association is a projection of it.
        let before = held_entry(&router, &domain_name, &case).await;
        assert!(
            before.iter().any(|(member, _)| member == "LastUpdated"),
            "case {case:?}: the stored record must carry LastUpdated for this rule to bite, \
             got {before:?}"
        );

        // Every repeat is refused, and none of them touches the record: a
        // refusal that re-stamped `LastUpdated` or re-versioned the association
        // would show up here as a difference from what the install stored.
        for round in 1..=repeats {
            let refused = associate(&router, &package_id, &domain_name).await;
            assert_refused_as_held(&refused, &format!("{case}: repeat {round}"));
            assert_eq!(
                held_entry(&router, &domain_name, &case).await,
                before,
                "case {case:?}: repeat {round} must leave the stored association as it was"
            );
        }

        // The clock still owes the move the install started: the refusals
        // neither restarted the span nor cancelled it.
        assert_eq!(
            poll_until_status(&router, &domain_name, "ACTIVE").await,
            vec!["ACTIVE".to_string()],
            "case {case:?}: the install must still settle on ACTIVE"
        );
        let settled = associate(&router, &package_id, &domain_name).await;
        assert_refused_as_held(&settled, &format!("{case}: the repeat once settled"));
        assert_eq!(
            held_entry(&router, &domain_name, &case).await,
            before,
            "case {case:?}: the settled association must still carry the install's own members"
        );

        // Both reads answer from that one record, so the package is still on
        // exactly the one domain that installed it.
        assert_eq!(
            member_of(
                &listed(&domains_for_package(&router, &package_id, "").await, &case),
                "DomainName"
            ),
            vec![domain_name.clone()],
            "case {case:?}: the refusals must leave the package on exactly the domain that \
             installed it"
        );
    }
}

/// The members of the ONE association `domain_name` holds, minus the single
/// member the clock moves (`DomainPackageStatus`): what a call that writes
/// nothing must leave exactly as it found it.
async fn held_entry(
    router: &MultiServiceRouter,
    domain_name: &str,
    case: &str,
) -> Vec<(String, Value)> {
    let entries = listed(&packages_for_domain(router, domain_name, "").await, case);
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: expected exactly one held association, got {entries:?}"
    );
    entries[0]
        .as_object()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: an association entry must be an object, got {entry}",
                entry = entries[0]
            )
        })
        .iter()
        .filter(|(member, _)| member.as_str() != "DomainPackageStatus")
        .map(|(member, value)| (member.clone(), value.clone()))
        .collect()
}
