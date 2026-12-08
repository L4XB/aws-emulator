// SPDX-License-Identifier: CC0-1.0

//! The Control Catalog serves an OBJECTIVE's published identity and paragraph verbatim.
//!
//! The rule under test: **the Control Catalog is an Amazon Web Services-owned
//! PUBLICATION, so an objective is served under the opaque identifier the publication
//! assigns it and with the publication's own `Name` and `Description` text — no
//! paraphrase of its subject, and no part of either text derived from the request, the
//! session or the run**. `ObjectiveSummary` declares `Arn`, `Name`, `Description`,
//! `Domain`, `CreateTime` and `LastUpdateTime` all `@required`, `Arn` carries the
//! catalog-assigned identifier (`@pattern
//! ^arn:(aws(?:[-a-z]*)?):controlcatalog:::objective/[0-9a-z]+$`), and `ListObjectives`
//! takes no input beyond `MaxResults`/`NextToken`, which page the publication, and
//! `ObjectiveFilter`, which only "narrows the results to a specific domain"
//! (`smithy_query(query="operation", operation="ListObjectives",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`,
//! `query="shape", shape="ObjectiveSummary"`). None of the three changes what an
//! objective says, so one objective has one text, wherever and however often it is read.
//!
//! The owning crate's `tests/all/published_catalog_identity.rs` pins the recorded identity
//! of entries of all three kinds; what this suite pins is the objective layer end to end
//! over what the rule generalises over: the objective (one row per published objective
//! whose identity this project holds, across four published domains, including objectives
//! no report cited), whether the publication's paragraph is held for it or not, the listing
//! it is read through (the whole publication and the page its own domain filter narrows
//! to), the page size the listing is walked with, and a second read of the same listing.
//!
//! This suite lives here, beside the other suites of the assembled emulator, because the
//! owning crate declares its suites in a hand-written `tests/all.rs`, which a fix may not
//! edit; the router's `tests/all/` picks a new suite up with nothing to declare. The
//! session, the ARN form and the paginated walk come from the sibling
//! `controlcatalog_published_asset_library` suite rather than a second copy of them.

use serde_json::Value;

use crate::controlcatalog_published_asset_library::{
    catalog_arn, domain_filter, emulator, listed_by_arn, member, PAGE_SIZES,
};

/// The instant the catalog published the common-control library, in seconds since the Unix
/// epoch, as a recorded `ListObjectives` response carries it on every entry: the library is
/// published as a whole, so `CreateTime` and `LastUpdateTime` are that one instant for
/// every objective until a revision moves the latter.
const LIBRARY_PUBLICATION_TIME: f64 = 1_710_288_000.0;

/// One objective the catalog publishes: its published identifier, the published identifier
/// of the domain it belongs to, its published name, and its published paragraph where this
/// project holds that text.
///
/// Source: the Control Catalog's own published objective set, as a recorded
/// `ListObjectives` response carries it — the opaque identifier an objective's ARN holds,
/// the name it is published under, the domain it belongs to, and the paragraph quoted for
/// it. `paragraph` is `None` for an objective the publication identifies and names while
/// this project does not hold its wording: such a row pins the objective's IDENTITY only,
/// and its `Description` is checked for presence alone — it does NOT pin the published text,
/// which for `14qj3s9axkdma059lhktc14dx` is itself an open divergence, because no source in
/// this project states that paragraph and none is reconstructed here.
struct PublishedObjective {
    identifier: &'static str,
    domain: &'static str,
    name: &'static str,
    paragraph: Option<&'static str>,
}

/// The published identifier of the asset management domain.
const ASSET_MANAGEMENT: &str = "d4msesd9vvmzmmuvlv06m92uq";
/// The published identifier of the business continuity and recovery domain.
const BUSINESS_CONTINUITY_AND_RECOVERY: &str = "33mjpzadrlwo1by3c1012ai5i";
/// The published identifier of the data protection domain.
const DATA_PROTECTION: &str = "884eyhr622uy73h6i1mjb9lfb";
/// The published identifier of the secure development lifecycle and change management
/// domain.
const SECURE_DEVELOPMENT_LIFECYCLE: &str = "eyrstdrz8kmo28x5j8vgal6au";

/// The published objectives this project holds the identity of, spanning four published
/// domains and both objectives whose published paragraph this project holds and objectives
/// it does not.
const PUBLISHED_OBJECTIVES: &[PublishedObjective] = &[
    PublishedObjective {
        identifier: "ad11p1961s8erra9m185wa1nn",
        domain: ASSET_MANAGEMENT,
        name: "Asset inventory management",
        paragraph: Some(
            "This control objective focuses on maintaining an accurate and up-to-date \
             inventory of assets, including hardware, software, and data, to protect \
             organization investments from harm or loss.",
        ),
    },
    PublishedObjective {
        identifier: "90gifwthorhxhxq7m0rtss98u",
        domain: ASSET_MANAGEMENT,
        name: "Asset classification",
        paragraph: Some(
            "This control objective focuses on classifying assets based on their value, \
             sensitivity, and criticality to the organization to manage investment risk \
             and unauthorized access to assets and information.",
        ),
    },
    PublishedObjective {
        identifier: "3frxxgl64u9kzttiuheywykf7",
        domain: ASSET_MANAGEMENT,
        name: "Asset maintenance",
        paragraph: Some(
            "This control objective focuses on maintaining the availability and integrity \
             of assets, including performance management, regular maintenance, and repairs \
             to protect and extract the maximum value of the organization's IT investments.",
        ),
    },
    PublishedObjective {
        identifier: "5ve4jodybrg8wnky75fp50sbf",
        domain: ASSET_MANAGEMENT,
        name: "Asset lifecycle management",
        paragraph: Some(
            "This control objective focuses on managing assets throughout their entire \
             lifecycle, including acquisition, deployment, use, and retirement. This helps \
             manage risks associated with asset costs by ensuring optimum asset \
             productivity, performance, efficiency, and profitability.",
        ),
    },
    PublishedObjective {
        identifier: "ags5wgkyvwriix77zegtwhyo9",
        domain: ASSET_MANAGEMENT,
        name: "Asset loss prevention, response, and recovery",
        paragraph: Some(
            "This control objective focuses on preventing asset loss, and responding to \
             and recovering lost, stolen, or damaged assets to contribute to the \
             organization's profitability by reducing losses.",
        ),
    },
    PublishedObjective {
        identifier: "9l3arklghxiyc6ehiknf70gti",
        domain: BUSINESS_CONTINUITY_AND_RECOVERY,
        name: "Business continuity",
        paragraph: Some(
            "This control objective focuses on developing and maintaining plans, \
             procedures, and protocols that support an organization's ability to recover \
             critical business functions in the event of a disruption, including backup \
             and recovery and business impact analysis.",
        ),
    },
    PublishedObjective {
        identifier: "8fub2rjbldjmrseky5zqny6b0",
        domain: BUSINESS_CONTINUITY_AND_RECOVERY,
        name: "Disaster recovery",
        paragraph: Some(
            "This control objective focuses on the steps and technologies necessary to \
             recover critical information resources in the event of a natural disaster, \
             security event and/or incident, and/or system outage and ensure critical \
             business functions can continue.",
        ),
    },
    PublishedObjective {
        identifier: "3s5p8yvz8hb972himz4wdvag5",
        domain: BUSINESS_CONTINUITY_AND_RECOVERY,
        name: "Crisis and emergency management",
        paragraph: Some(
            "This control objective focuses on the development and maintenance of plans \
             and procedures to mitigate the effects of and recover from a crisis or \
             emergency, and ensure that critical business functions can continue.",
        ),
    },
    PublishedObjective {
        identifier: "ckq1iu6726fp2eyp3zhbctae4",
        domain: DATA_PROTECTION,
        name: "Data classification and handling",
        paragraph: Some(
            "This control objective focuses on the classification of data based on its \
             sensitivity and implementation of appropriate controls for handling and \
             protecting data based on its classification. This includes data handling \
             procedures, access controls, and data loss prevention (DLP) solutions to \
             minimize the risk of data loss, corruption, or compromise.",
        ),
    },
    PublishedObjective {
        identifier: "6zexoeom75aipfqx1qfamrld7",
        domain: DATA_PROTECTION,
        name: "Data encryption",
        paragraph: Some(
            "This control objective focuses on the use of encryption to protect data both \
             in transit and at rest minimize the risk of data loss, corruption, or \
             compromise. This includes using encryption for email, file transfer, and \
             storage encryption.",
        ),
    },
    PublishedObjective {
        identifier: "bfdbiwlvw3h0qvaeom9s1hrha",
        domain: DATA_PROTECTION,
        name: "Cryptographic key management",
        paragraph: Some(
            "This control objective focuses on processes for managing cryptographic keys \
             throughout their lifecycle, from creation to destruction, to minimize the risk \
             of data loss, corruption, or compromise.",
        ),
    },
    PublishedObjective {
        identifier: "520c82jer41cccy0v1yk0y2b4",
        domain: DATA_PROTECTION,
        name: "Data backup and recovery",
        paragraph: Some(
            "This control objective focuses on the implementation of backup and recovery \
             procedures to ensure that data can be restored in the event of a data loss \
             incident. This includes regular backups, offsite storage, and testing of \
             backup and recovery procedures.",
        ),
    },
    PublishedObjective {
        identifier: "b25jm3r1yz5pci8y4xkc95aeu",
        domain: DATA_PROTECTION,
        name: "Data integrity",
        paragraph: Some(
            "This control objective focuses on data integrity, such as data validation, \
             checksum verification, and digital signing, to ensure data is reliable and \
             traceable to origin.",
        ),
    },
    PublishedObjective {
        identifier: "dn3wq6cvz5qfa1wjmjmtq6daq",
        domain: DATA_PROTECTION,
        name: "Data retention and disposal",
        paragraph: Some(
            "This control objective focuses on the implementation of policies for \
             retaining and disposing of data in a secure and compliant manner. This \
             includes securely deleting data from storage devices, wiping data from \
             devices before disposal, and establishing retention periods for different \
             types of data.",
        ),
    },
    // The row whose published paragraph this project does NOT hold: the publication
    // identifies and names the objective, so its identity is pinned here while its
    // `Description` is only required to be present — the published paragraph for this ARN is
    // an open divergence, and no reconstruction of it is written or asserted.
    PublishedObjective {
        identifier: "14qj3s9axkdma059lhktc14dx",
        domain: SECURE_DEVELOPMENT_LIFECYCLE,
        name: "Change management",
        paragraph: None,
    },
];

/// A timestamp member of a served entry, or a panic naming the case.
fn instant(entry: &Value, path: &str, case: &str) -> f64 {
    entry[path]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case}: {path} is missing or not a number in {entry:?}"))
}

/// Every published objective comes back under its published ARN, with its published name
/// and — where this project holds it — its published paragraph, through the whole
/// publication and through its own domain's filter, at every page size.
#[tokio::test]
async fn every_published_objective_is_served_with_its_published_name_and_paragraph() {
    let router = emulator();

    for page_size in PAGE_SIZES {
        let case = format!("publication maxResults={page_size:?}");
        let whole = listed_by_arn(&router, "/objectives", "Objectives", page_size, "{}", &case)
            .await;
        assert!(
            !whole.is_empty(),
            "case {case}: ListObjectives must serve the published objectives"
        );

        for row in PUBLISHED_OBJECTIVES {
            let arn = catalog_arn("objective", row.identifier);
            let domain_arn = catalog_arn("domain", row.domain);
            let case = format!("objective {} maxResults={page_size:?}", row.identifier);
            let filtered = listed_by_arn(
                &router,
                "/objectives",
                "Objectives",
                page_size,
                &domain_filter(&domain_arn),
                &case,
            )
            .await;

            for (listing, served) in [("domain filter", &filtered), ("unfiltered", &whole)] {
                let case = format!("{case} {listing}");
                let objective = served.get(&arn).unwrap_or_else(|| {
                    panic!(
                        "case {case}: the publication must serve {arn}, got {:?}",
                        served.keys()
                    )
                });
                assert_eq!(
                    member(objective, &["Name"], &case),
                    row.name,
                    "case {case}: expected the published name {:?}, got {:?}",
                    row.name,
                    objective["Name"]
                );
                let description = member(objective, &["Description"], &case);
                match row.paragraph {
                    Some(paragraph) => assert_eq!(
                        description, paragraph,
                        "case {case}: expected the published paragraph {paragraph:?}, got \
                         {description:?}"
                    ),
                    // Required on `ObjectiveSummary`, so an objective whose published
                    // paragraph this project does not hold is still served with one.
                    None => assert!(
                        !description.is_empty(),
                        "case {case}: Description is required, got {description:?}"
                    ),
                }
                assert_eq!(
                    member(objective, &["Domain", "Arn"], &case),
                    domain_arn,
                    "case {case}: expected the published domain {domain_arn}, got {:?}",
                    objective["Domain"]
                );
                let create_time = instant(objective, "CreateTime", &case);
                let last_update_time = instant(objective, "LastUpdateTime", &case);
                assert_eq!(
                    create_time, LIBRARY_PUBLICATION_TIME,
                    "case {case}: expected the library's publication instant \
                     {LIBRARY_PUBLICATION_TIME}, got {create_time}"
                );
                assert_eq!(
                    last_update_time, LIBRARY_PUBLICATION_TIME,
                    "case {case}: an objective the publication has not revised reports its \
                     publication instant as LastUpdateTime, got {last_update_time}"
                );
            }

            assert_eq!(
                filtered.get(&arn),
                whole.get(&arn),
                "case {case}: the filtered and the unfiltered listing must report one record"
            );
        }
    }
}

/// Reading the publication twice reports the same objectives, member for member: nothing
/// an objective carries is derived from the request, the session or the run, so the catalog
/// does not look as though it changed between two polls.
#[tokio::test]
async fn two_reads_of_the_publication_report_the_same_objectives() {
    let router = emulator();
    let case = "the published objective population, read twice";

    let first = listed_by_arn(&router, "/objectives", "Objectives", None, "{}", case).await;
    let second = listed_by_arn(&router, "/objectives", "Objectives", None, "{}", case).await;

    assert!(
        !first.is_empty(),
        "case {case}: ListObjectives must serve the published objectives"
    );
    assert_eq!(
        first, second,
        "case {case}: a reporting operation serves one publication, so two reads must \
         report the same objectives"
    );
    // Every row of the table is in that population, so the comparison above covers the
    // objectives this suite names rather than whatever the listing happened to serve.
    for row in PUBLISHED_OBJECTIVES {
        let arn = catalog_arn("objective", row.identifier);
        assert!(
            first.contains_key(&arn),
            "case {case}: expected the published objective {arn}, got {:?}",
            first.keys()
        );
    }
}
