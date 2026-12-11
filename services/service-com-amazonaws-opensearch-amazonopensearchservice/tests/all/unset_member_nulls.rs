// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule of this service's published-catalog and package
//! answers, driven as real `restJson1` requests through the router: what a client sees,
//! not what a handler returns. The harness comes from [`super::domain_lifecycle`] and the
//! per-operation callers from the sibling package suites; this suite adds no second copy
//! of either.
//!
//! RULE: a modelled member whose UNSET state this service reports as a null is written on
//! EVERY answer that carries the record — as its value where the record holds one, and as
//! an explicit null where it holds none — so a client can read the member off the response
//! instead of having to tell an absent member from a null one. The members that rule covers
//! here are:
//!
//! * `ErrorDetails`, "Additional information if the package is in an error state. Null
//!   otherwise", which `PackageDetails` and `DomainPackageDetails` both declare;
//! * `PackageVersionHistory$CommitMessage`, "a message associated with the package version
//!   when it was uploaded", for a version nothing recorded a message for;
//! * `InstanceTypeDetails$AvailabilityZones`, "the supported Availability Zones for the
//!   instance type", for a catalog read that asked for no zone information.
//!
//! ```text
//! smithy_query(query="shape",shape="PackageDetails,DomainPackageDetails,PackageVersionHistory,InstanceTypeDetails",model_path="services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json")
//! ```
//!
//! The rows differ along what the rule generalises over: which record is answered, which
//! operation answers it (a create, an update, a delete, both association calls, both
//! association listings, the package listing, the version history and the instance-type
//! catalog), whether the package is one the SERVICE publishes or one the account created,
//! which `PackageType` it has, whether it carries a description, how many revisions it
//! has, which engine version the catalog is read for and whether the read asked for
//! Availability Zone information.
//!
//! Two further rules of the published PACKAGE catalog are asserted here, because the same
//! answers carry them: a plugin's published description is reported VERBATIM wherever the
//! catalog describes that plugin (the package's own description, its available plugin
//! properties, and the plugin properties of every version of its history), and every
//! `PackageID` the catalog publishes is readable under the per-package history route,
//! newest version first.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    package_version_label, DOMAIN_PACKAGE_STATUS_ACTIVE, PACKAGE_STATUS_AVAILABLE,
    PUBLISHED_PACKAGES,
};

use super::domain_lifecycle::{
    create_baseline, default_engine_version, poll_until, Answer, Emulator, PREFIX,
};
use super::instance_type_catalog::{details as instance_type_entries, list, list_type};
use super::package_associations::{create_package, PACKAGE_BUCKET, PACKAGE_CONTENT, PACKAGE_TYPES};
use super::package_dissociation::{
    dissociate_many, dissociate_one, domains_of_package, listed_status, packages_of_domain,
};
use super::package_listing_page_bounds::{associate_many, associate_one};
use super::published_package_catalog::{history, reported, service_published, whole_listing};

/// The domain the association rows put packages on.
const DOMAIN: &str = "unset-member-domain";

/// An engine release of the OTHER engine line the catalog is published for, so the
/// instance-type rows are not all read for one line. Its form is
/// `VersionString`'s own (`^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$`), and it is the last
/// Elasticsearch release this service offers.
const LEGACY_ENGINE_VERSION: &str = "Elasticsearch_7.10";

/// `DescribePackages` narrowed to one package, so a row reads back the entry of the
/// package it is about.
async fn described(emulator: &Emulator, package_id: &str, case: &str) -> Value {
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/describe"),
            Some(json!({ "Filters": [{ "Name": "PackageID", "Value": [package_id] }] })),
        )
        .await;
    let entries = reported(&answer, case);
    assert_eq!(
        entries.len(),
        1,
        "case {case}: expected exactly the one package to be reported, got {entries:?}"
    );
    entries[0].clone()
}

/// `CreatePackage` with the description the row carries, answering with the whole
/// answer so a row can assert the record the create itself reported.
///
/// The object the create imports is put at the Amazon S3 location it names first
/// ([`Emulator::given_object`]): a create whose location holds no object is refused, and
/// these rows are about the members of the answer rather than the content.
async fn create_with_description(
    emulator: &Emulator,
    name: &str,
    package_type: &str,
    description: Option<&str>,
) -> Answer {
    let key = format!("{name}.txt");
    emulator.given_object(PACKAGE_BUCKET, &key, PACKAGE_CONTENT);
    let mut body = json!({
        "PackageName": name,
        "PackageType": package_type,
        "PackageSource": { "S3BucketName": PACKAGE_BUCKET, "S3Key": key },
    });
    if let Some(description) = description {
        body["PackageDescription"] = json!(description);
    }
    emulator
        .call("POST", &format!("{PREFIX}/packages"), Some(body))
        .await
}

/// `UpdatePackage`, importing another version of a package's content under
/// `commit_message` where the row carries one.
async fn update_package(
    emulator: &Emulator,
    package_id: &str,
    commit_message: Option<&str>,
) -> Answer {
    let key = format!("{package_id}-next.txt");
    emulator.given_object(PACKAGE_BUCKET, &key, PACKAGE_CONTENT);
    let mut body = json!({
        "PackageID": package_id,
        "PackageSource": { "S3BucketName": PACKAGE_BUCKET, "S3Key": key },
    });
    if let Some(commit_message) = commit_message {
        body["CommitMessage"] = json!(commit_message);
    }
    emulator
        .call("POST", &format!("{PREFIX}/packages/update"), Some(body))
        .await
}

/// `DeletePackage`: `DELETE /2021-01-01/packages/{PackageID}`.
async fn delete_package(emulator: &Emulator, package_id: &str) -> Answer {
    emulator
        .call("DELETE", &format!("{PREFIX}/packages/{package_id}"), None)
        .await
}

/// The `PackageDetails` of an accepted answer, with the case named on failure.
fn package_details(answer: &Answer, case: &str) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    let details = answer.body["PackageDetails"].clone();
    assert!(
        details.is_object(),
        "case {case}: expected a PackageDetails object, got {:?}",
        answer.body
    );
    details
}

/// The `DomainPackageDetails` of an accepted answer, with the case named on failure.
fn association_details(answer: &Answer, case: &str) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    let details = answer.body["DomainPackageDetails"].clone();
    assert!(
        details.is_object(),
        "case {case}: expected a DomainPackageDetails object, got {:?}",
        answer.body
    );
    details
}

/// The `DomainPackageDetailsList` of an accepted answer, with the case named on failure.
fn association_list(answer: &Answer, case: &str) -> Vec<Value> {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainPackageDetailsList"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected a DomainPackageDetailsList array, got {:?}",
                answer.body
            )
        })
        .clone()
}

/// The value `record` WROTE for `member`, failing the case where the member was left out
/// of the record altogether.
///
/// A member left out says nothing at all, where a null says the record has nothing to put
/// there — which is the whole difference this suite is about, and the one
/// `record[member].is_null()` cannot see.
fn written<'a>(record: &'a Value, member: &str, case: &str) -> &'a Value {
    record
        .as_object()
        .unwrap_or_else(|| panic!("case {case}: expected a record object, got {record}"))
        .get(member)
        .unwrap_or_else(|| panic!("case {case}: expected {member} to be written, got {record}"))
}

/// Assert ONE row: `record` wrote `member`, and wrote it as a null.
fn assert_written_as_a_null(record: &Value, member: &str, case: &str) {
    let held = written(record, member, case);
    assert!(
        held.is_null(),
        "case {case}: expected {member} present and null, got {held}"
    );
}

/// Wait until `package_id`'s content is in place, which is the condition an update, a
/// delete and an association are made after — polled rather than slept for, so no row
/// depends on how fast the host runs.
async fn until_available(emulator: &Emulator, package_id: &str) {
    let case = format!("DescribePackages({package_id:?}) until available");
    poll_until(&case, || async {
        described(emulator, package_id, &case).await["PackageStatus"].as_str()
            == Some(PACKAGE_STATUS_AVAILABLE)
    })
    .await;
}

#[tokio::test]
async fn every_package_record_answer_writes_the_unset_error_state_as_a_null() {
    let emulator = Emulator::new();

    // One own package per `PackageType` value, so the rule is asserted over every type a
    // package can have, and with a description on half of them, so a reported member the
    // record HOLDS cannot be what carries the row.
    let mut ids: Vec<String> = Vec::new();
    let mut records: Vec<(String, Value)> = Vec::new();
    for (index, package_type) in PACKAGE_TYPES.iter().enumerate() {
        let name = format!("unset-member-package-{index}");
        let description = (index % 2 == 0).then(|| format!("{name} description"));
        let case = format!("the create of {name} ({package_type})");
        let answer =
            create_with_description(&emulator, &name, package_type, description.as_deref()).await;
        let record = package_details(&answer, &case);
        ids.push(
            record["PackageID"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: expected a PackageID, got {record}"))
                .to_string(),
        );
        records.push((case, record));
    }

    // Row: every entry of the whole listing — the packages the SERVICE publishes beside
    // the ones just created, each of them reported while its content is still being
    // copied or once it is in place.
    let listing = whole_listing(&emulator, "the whole package listing").await;
    assert!(
        !service_published(&listing).is_empty(),
        "expected the listing to report the packages the service publishes, got {listing:?}"
    );
    for entry in &listing {
        let id = entry["PackageID"].as_str().unwrap_or("<no PackageID>");
        records.push((format!("the listing entry for {id}"), entry.clone()));
    }

    // Row: the update's answer, for a package that now has two revisions, and the
    // delete's, for one the account is letting go.
    until_available(&emulator, &ids[0]).await;
    let updated = update_package(&emulator, &ids[0], Some("the second revision")).await;
    records.push((
        "the update".to_string(),
        package_details(&updated, "the update"),
    ));

    let released = ids[ids.len() - 1].clone();
    until_available(&emulator, &released).await;
    let deleted = delete_package(&emulator, &released).await;
    records.push((
        "the delete".to_string(),
        package_details(&deleted, "the delete"),
    ));

    for (case, record) in &records {
        assert_written_as_a_null(record, "ErrorDetails", case);
    }
}

#[tokio::test]
async fn every_association_record_answer_writes_the_unset_error_state_as_a_null() {
    let emulator = Emulator::new();
    create_baseline(&emulator, DOMAIN).await;

    // Two own packages, so the single-package calls and the batch ones are both driven,
    // and a published package, so the records of a package the SERVICE publishes are
    // covered too.
    let first = create_package(&emulator, "association-member-first", PACKAGE_TYPES[0]).await;
    let second = create_package(&emulator, "association-member-second", PACKAGE_TYPES[1]).await;
    until_available(&emulator, &first).await;
    until_available(&emulator, &second).await;

    let mut records: Vec<(String, Value)> = Vec::new();

    // Row: `AssociatePackage`, read while the link is still being put in place.
    let answer = associate_one(&emulator, DOMAIN, &first).await;
    records.push((
        "AssociatePackage".to_string(),
        association_details(&answer, "AssociatePackage"),
    ));

    // The service runs one change to a domain's associations at a time, so the next call
    // is made once this link is in place — the CONDITION, polled through the domain's own
    // listing.
    poll_until("the first association lands", || async {
        listed_status(&emulator, DOMAIN, &first, "the first association lands").await
            == Some(DOMAIN_PACKAGE_STATUS_ACTIVE.to_string())
    })
    .await;

    // Row: `AssociatePackages`, the batch form.
    let answer = associate_many(&emulator, DOMAIN, std::slice::from_ref(&second)).await;
    for (index, record) in association_list(&answer, "AssociatePackages")
        .iter()
        .enumerate()
    {
        records.push((format!("AssociatePackages entry {index}"), record.clone()));
    }

    // Rows: both association listings, which report the same records through the other
    // two read paths.
    for (index, record) in packages_of_domain(&emulator, DOMAIN, "ListPackagesForDomain")
        .await
        .iter()
        .enumerate()
    {
        records.push((
            format!("ListPackagesForDomain entry {index}"),
            record.clone(),
        ));
    }
    for (index, record) in domains_of_package(&emulator, &first, "ListDomainsForPackage")
        .await
        .iter()
        .enumerate()
    {
        records.push((
            format!("ListDomainsForPackage entry {index}"),
            record.clone(),
        ));
    }

    poll_until("the second association lands", || async {
        listed_status(&emulator, DOMAIN, &second, "the second association lands").await
            == Some(DOMAIN_PACKAGE_STATUS_ACTIVE.to_string())
    })
    .await;

    // Row: `DissociatePackage`, and then `DissociatePackages` — the records a removal
    // reports.
    let answer = dissociate_one(&emulator, DOMAIN, &first).await;
    records.push((
        "DissociatePackage".to_string(),
        association_details(&answer, "DissociatePackage"),
    ));
    poll_until("the first removal lands", || async {
        listed_status(&emulator, DOMAIN, &first, "the first removal lands")
            .await
            .is_none()
    })
    .await;

    let answer = dissociate_many(
        &emulator,
        json!({ "DomainName": DOMAIN, "PackageList": [second.clone()] }),
    )
    .await;
    for (index, record) in association_list(&answer, "DissociatePackages")
        .iter()
        .enumerate()
    {
        records.push((format!("DissociatePackages entry {index}"), record.clone()));
    }

    assert!(
        records.len() >= 6,
        "expected a record from every answer that carries one, got {records:?}"
    );
    for (case, record) in &records {
        assert_written_as_a_null(record, "ErrorDetails", case);
    }
}

#[tokio::test]
async fn every_version_history_entry_writes_a_commit_message_it_has_none_of_as_a_null() {
    let emulator = Emulator::new();

    // Rows: every version of every package the SERVICE publishes — nothing uploads one,
    // so no version of one carries a message.
    let listing = whole_listing(&emulator, "the whole package listing").await;
    let published = service_published(&listing);
    assert!(
        !published.is_empty(),
        "expected the listing to report the packages the service publishes, got {listing:?}"
    );
    for entry in &published {
        let id = entry["PackageID"].as_str().unwrap_or("<no PackageID>");
        let case = format!("the history of the published package {id}");
        let answer = history(&emulator, id, "").await;
        let entries = version_history(&answer, &case);
        assert!(
            !entries.is_empty(),
            "case {case}: expected a version history, got {entries:?}"
        );
        for (index, version) in entries.iter().enumerate() {
            assert_written_as_a_null(version, "CommitMessage", &format!("{case}, entry {index}"));
        }
    }

    // Rows: a package of the account's own — the version its create recorded, which
    // carries no message, and the version an update recorded WITH one, so the member is
    // asserted in both states on one history.
    let own = create_package(&emulator, "commit-message-package", PACKAGE_TYPES[0]).await;
    until_available(&emulator, &own).await;
    let message = "the second revision of this package";
    let answer = update_package(&emulator, &own, Some(message)).await;
    package_details(&answer, "the update that records a message");
    until_available(&emulator, &own).await;

    let case = format!("the history of {own}");
    let answer = history(&emulator, &own, "").await;
    let entries = version_history(&answer, &case);
    assert_eq!(
        entries.len(),
        2,
        "case {case}: expected the two versions this suite recorded, got {entries:?}"
    );
    assert_eq!(
        written(&entries[0], "CommitMessage", &case),
        &json!(message),
        "case {case}: the newest version carries the message its update gave it, got {:?}",
        entries[0]
    );
    assert_written_as_a_null(&entries[1], "CommitMessage", &format!("{case}, the first version"));
}

/// The `PackageVersionHistoryList` of an accepted history read.
fn version_history(answer: &Answer, case: &str) -> Vec<Value> {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageVersionHistoryList"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected a PackageVersionHistoryList array, got {:?}",
                answer.body
            )
        })
        .clone()
}

#[tokio::test]
async fn every_instance_type_entry_writes_the_zones_it_was_not_asked_for_as_a_null() {
    let emulator = Emulator::new();

    // Rows: the catalog read for a release of each engine line, with the zone flag left
    // out, sent as false, and sent as true — the member is written in every one of them,
    // as the Region's zones only where the read asked for them.
    for engine_version in [default_engine_version(), LEGACY_ENGINE_VERSION] {
        for (query, asked_for_zones) in [("", false), ("retrieveAZs=false", false), ("retrieveAZs=true", true)] {
            let case = format!("the catalog of {engine_version} read with {query:?}");
            let answer = list(&emulator, engine_version, query).await;
            let entries = instance_type_entries(&answer, &case);
            assert!(
                !entries.is_empty(),
                "case {case}: expected the published catalog, got {entries:?}"
            );
            for entry in &entries {
                let instance_type = entry["InstanceType"].as_str().unwrap_or("<no InstanceType>");
                let case = format!("{case}, entry {instance_type}");
                let held = written(entry, "AvailabilityZones", &case);
                if asked_for_zones {
                    let zones = held.as_array().unwrap_or_else(|| {
                        panic!("case {case}: expected the Region's zones, got {held}")
                    });
                    assert!(
                        !zones.is_empty(),
                        "case {case}: expected the Region's zones, got {held}"
                    );
                } else {
                    assert!(
                        held.is_null(),
                        "case {case}: expected AvailabilityZones present and null, got {held}"
                    );
                }
            }
        }

        // Row: a read NARROWED to one instance type, which has to ask for the zones.
        let listing = instance_type_entries(
            &list(&emulator, engine_version, "").await,
            "the catalog to narrow",
        );
        let instance_type = listing[listing.len() / 2]["InstanceType"]
            .as_str()
            .unwrap_or_else(|| panic!("expected an InstanceType, got {:?}", listing[0]))
            .to_string();
        let case = format!("the catalog of {engine_version} narrowed to {instance_type}");
        let answer = list_type(&emulator, engine_version, &instance_type).await;
        for entry in instance_type_entries(&answer, &case) {
            let held = written(&entry, "AvailabilityZones", &case);
            assert!(
                held.as_array().is_some_and(|zones| !zones.is_empty()),
                "case {case}: expected the zones the narrowed read asked for, got {held}"
            );
        }
    }
}

#[tokio::test]
async fn the_published_catalog_reports_the_plugins_own_description_wherever_it_describes_one() {
    let emulator = Emulator::new();
    let listing = whole_listing(&emulator, "the whole package listing").await;
    let published = service_published(&listing);
    assert!(
        !published.is_empty(),
        "expected the listing to report the packages the service publishes, got {listing:?}"
    );

    for entry in &published {
        let id = entry["PackageID"].as_str().unwrap_or("<no PackageID>");
        let case = format!("the published package {id}");
        let name = entry["PackageName"].as_str().unwrap_or("<no PackageName>");

        // The text the catalog publishes for this plugin, read off the catalog's own row
        // rather than restated here: the rule is that the SAME published text is reported
        // wherever the catalog describes the plugin, never a summary of it written per
        // answer.
        let row = PUBLISHED_PACKAGES
            .iter()
            .find(|row| row.name == name)
            .unwrap_or_else(|| panic!("case {case}: the catalog publishes a row for {name}"));
        let description = json!(row.description);

        assert_eq!(
            written(entry, "PackageDescription", &case),
            &description,
            "case {case}: expected the plugin's published description, got {entry:?}"
        );
        assert_eq!(
            written(
                written(entry, "AvailablePluginProperties", &case),
                "Description",
                &case,
            ),
            &description,
            "case {case}: expected the plugin's published description in its plugin \
             properties, got {entry:?}"
        );

        for (index, version) in version_history(&history(&emulator, id, "").await, &case)
            .iter()
            .enumerate()
        {
            let case = format!("{case}, version entry {index}");
            assert_eq!(
                written(
                    written(version, "PluginProperties", &case),
                    "Description",
                    &case,
                ),
                &description,
                "case {case}: expected the plugin's published description, got {version:?}"
            );
        }
    }
}

#[tokio::test]
async fn every_published_package_id_is_readable_under_the_history_route() {
    let emulator = Emulator::new();
    let listing = whole_listing(&emulator, "the whole package listing").await;
    let published = service_published(&listing);
    assert!(
        !published.is_empty(),
        "expected the listing to report the packages the service publishes, got {listing:?}"
    );

    for entry in &published {
        let id = entry["PackageID"]
            .as_str()
            .unwrap_or_else(|| panic!("expected a PackageID, got {entry:?}"))
            .to_string();
        let case = format!("the history of {id}");
        let answer = history(&emulator, &id, "").await;
        assert_eq!(
            answer.status, 200,
            "case {case}: an id the catalog publishes is readable here, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["PackageID"].as_str(),
            Some(id.as_str()),
            "case {case}: the answer echoes the id it was asked for, got {:?}",
            answer.body
        );

        // Newest version first, which is what makes the entry a client reads off the top
        // the version an association would put on a domain.
        let versions: Vec<String> = version_history(&answer, &case)
            .iter()
            .map(|version| {
                version["PackageVersion"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case}: expected a PackageVersion, got {version:?}"))
                    .to_string()
            })
            .collect();
        let newest_first: Vec<String> = (1..=versions.len())
            .rev()
            .map(|version| package_version_label(u32::try_from(version).unwrap_or(1)))
            .collect();
        assert_eq!(
            versions, newest_first,
            "case {case}: expected the history newest version first, got {versions:?}"
        );
        assert_eq!(
            entry["AvailablePackageVersion"].as_str(),
            versions.first().map(String::as_str),
            "case {case}: the listing's available version is the newest of the history, got \
             {entry:?}"
        );
    }
}
