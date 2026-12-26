// SPDX-License-Identifier: CC0-1.0

//! The identifiers a Control Catalog page carries are the PUBLICATION's, for the objectives
//! of one domain and for the common controls under each of them.
//!
//! The rule under test: **the Control Catalog is an Amazon Web Services-owned read-only
//! publication whose opaque identifiers it assigns itself, so a listing carries a row only
//! under an identifier the publication assigns — an objective's page holds no common control
//! the publication does not put under that objective, and a domain's page holds no objective
//! it does not put under that domain** — `ListObjectives` returns objectives "from the Amazon
//! Web Services Control Catalog" and its filter only "narrows the results to a specific
//! domain", `ListCommonControls` the same for an objective, and `Arn`, `Name` and
//! `Description` are `@required` on both summaries
//! (`smithy_query(query="operation", operation="ListObjectives,ListCommonControls",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`).
//! A row served under an identifier of this emulator's own making both takes a published
//! row's place in the page and hands the client a reference no other call of the catalog
//! resolves, so a client joining the catalog to its own records joins on nothing.
//!
//! The rows below span what the rule generalises over: the objective (four of one domain),
//! the SIZE of its published common-control set (two, two, two and four rows), whether the
//! publication's name for a row is held by this project, the listing the row is read through
//! (its own filter and the whole unfiltered listing) and the page size the listing is walked
//! with. The objective rows span, in the same way, an objective whose page this project can
//! name in full and one the publication puts a further record under.
//!
//! The session, the ARN form, the page sizes and the paginated walk come from the
//! `controlcatalog_published_asset_library` suite rather than a second copy of them.

use std::collections::BTreeSet;

use crate::controlcatalog_published_asset_library::{
    catalog_arn, domain_filter, emulator, listed_by_arn, member, PAGE_SIZES,
};

/// The published identifier and name of the incident management domain.
///
/// Source: the Control Catalog's own published ontology, as a recorded `ListDomains` page
/// carries it (the table `src/state/published_ontology.rs` seeds records the same
/// identifier).
const INCIDENT_MANAGEMENT: (&str, &str) = ("acslzu9jr992jv4hjejegjnf0", "Incident management");

/// Every objective identifier the publication assigns under that domain.
///
/// Source: a recorded `ListObjectives` page, which carries these five identifiers with this
/// domain. The names this project holds are pinned by the sibling
/// `controlcatalog_published_objective_text` suite; what is pinned here is that the page
/// carries NO objective identifier outside this set.
const PUBLISHED_OBJECTIVES: &[&str] = &[
    // Incident response planning.
    "asbzma1bnognuxjbc67dbbbxb",
    // Incident containment and mitigation.
    "q5m8ag0ewo2q1gj2egt0oiw6",
    // Incident investigation and response.
    "h9ksc6g04mhzx2ewthrtktco",
    // Incident reporting and communication.
    "a6ihee17qsvu28p9orr72ri00",
    // Incident metrics and continuous improvement, whose paragraph and common-control set no
    // source in this project states, so this project does not serve it: the set here is what
    // the page may carry, not what it must.
    "710tiwdcbaqxcewwfhpfu40xx",
];

/// One common control the publication puts under an objective: its published identifier and
/// the name the publication holds for it, where this project holds that name.
struct PublishedRow {
    identifier: &'static str,
    name: Option<&'static str>,
}

/// One objective of that domain and the whole common-control set the publication puts under
/// it.
struct PublishedSet {
    objective: &'static str,
    objective_name: &'static str,
    rows: &'static [PublishedRow],
    /// Does this project hold the publication for every row of the set? When it does, the
    /// objective's page is exactly the set; when it does not, the page is what this project
    /// can serve of it, and only the absence of a row the publication does not put here is
    /// a fact about the page.
    served_in_full: bool,
}

/// The published common-control sets of the incident management domain.
///
/// Source: a recorded `ListCommonControls` page narrowed to each objective, which carries
/// exactly these identifiers and names the record served under each of the named ones. A row
/// whose published name this project does not hold is pinned for MEMBERSHIP only; nothing is
/// written here that the publication's own response does not carry.
const PUBLISHED_SETS: &[PublishedSet] = &[
    PublishedSet {
        objective: "asbzma1bnognuxjbc67dbbbxb",
        objective_name: "Incident response planning",
        rows: &[
            PublishedRow {
                identifier: "e2xifa36cto8h9fqplre8f531",
                name: Some("Incident response plans"),
            },
            PublishedRow {
                identifier: "e5fr27p85axx3uaywzsi3bpcx",
                name: Some("Incident response team"),
            },
        ],
        served_in_full: true,
    },
    PublishedSet {
        objective: "q5m8ag0ewo2q1gj2egt0oiw6",
        objective_name: "Incident containment and mitigation",
        rows: &[
            PublishedRow {
                identifier: "511q9ualrmwboau2nkgfa6i84",
                name: Some("Incident containment and response"),
            },
            PublishedRow {
                identifier: "ep7zosvj6gg2vuascya563pts",
                name: Some("Root cause mitigation"),
            },
        ],
        served_in_full: true,
    },
    PublishedSet {
        objective: "h9ksc6g04mhzx2ewthrtktco",
        objective_name: "Incident investigation and response",
        rows: &[
            PublishedRow {
                identifier: "4wx2pl6xtkg0ughh18kg8tbyi",
                name: Some("Evidence analysis"),
            },
            PublishedRow {
                identifier: "8gmrhp0xmc5azuccgm97ghztz",
                name: Some("Incident remediation measures"),
            },
            PublishedRow {
                identifier: "62rkueuxm8sp2x7q91ipkft6a",
                name: Some("Evidence preservation procedures and chain of custody"),
            },
            PublishedRow {
                identifier: "2bszf09njsuc63yca8q0adybi",
                name: Some("Root cause analysis and interviews"),
            },
        ],
        served_in_full: true,
    },
    PublishedSet {
        objective: "a6ihee17qsvu28p9orr72ri00",
        objective_name: "Incident reporting and communication",
        rows: &[
            PublishedRow {
                identifier: "5faq4ylu6ir80rp91fh70eus1",
                name: Some("Incident response communications"),
            },
            PublishedRow {
                identifier: "5j4xcurtuph26uwk18jdaup5v",
                name: Some("Incident reporting"),
            },
        ],
        served_in_full: true,
    },
];

/// The body that narrows `ListCommonControls` to one objective ARN.
fn objective_filter(objective_arn: &str) -> String {
    format!(r#"{{"CommonControlFilter":{{"Objectives":[{{"Arn":"{objective_arn}"}}]}}}}"#)
}

/// A domain's objective page carries only objectives the publication puts under that domain,
/// each under the publication's own identifier, at every page size and identically through
/// the unfiltered listing.
#[tokio::test]
async fn a_domain_serves_only_objectives_the_publication_puts_under_it() {
    let router = emulator();
    let (domain, domain_name) = INCIDENT_MANAGEMENT;
    let domain_arn = catalog_arn("domain", domain);
    let published: BTreeSet<String> = PUBLISHED_OBJECTIVES
        .iter()
        .map(|identifier| catalog_arn("objective", identifier))
        .collect();

    for page_size in PAGE_SIZES {
        let case = format!("domain {domain} maxResults={page_size:?}");
        let whole = listed_by_arn(&router, "/objectives", "Objectives", page_size, "{}", &case)
            .await;
        let served = listed_by_arn(
            &router,
            "/objectives",
            "Objectives",
            page_size,
            &domain_filter(&domain_arn),
            &case,
        )
        .await;
        assert!(
            !served.is_empty(),
            "case {case}: the publication puts objectives under this domain, got none"
        );

        let foreign: Vec<&String> = served.keys().filter(|arn| !published.contains(*arn)).collect();
        assert!(
            foreign.is_empty(),
            "case {case}: expected only objectives of the published set {published:?}, got \
             {foreign:?} beside them"
        );

        for (arn, objective) in &served {
            let case = format!("{case} / objective {arn}");
            assert_eq!(
                member(objective, &["Domain", "Arn"], &case),
                domain_arn,
                "case {case}: expected the domain filtered on, got {:?}",
                objective["Domain"]
            );
            assert_eq!(
                member(objective, &["Domain", "Name"], &case),
                domain_name,
                "case {case}: expected the domain's published name {domain_name:?}, got {:?}",
                objective["Domain"]
            );
            assert_eq!(
                whole.get(arn),
                Some(objective),
                "case {case}: the filtered and the unfiltered listing must report one record"
            );
        }
    }
}

/// An objective's page carries only common controls the publication puts under that
/// objective, each under the publication's own identifier and — where this project holds it
/// — its published name, at every page size and identically through the unfiltered library.
#[tokio::test]
async fn an_objective_serves_only_common_controls_the_publication_puts_under_it() {
    let router = emulator();
    let (domain, domain_name) = INCIDENT_MANAGEMENT;
    let domain_arn = catalog_arn("domain", domain);

    for page_size in PAGE_SIZES {
        let library_case = format!("library maxResults={page_size:?}");
        let whole = listed_by_arn(
            &router,
            "/common-controls",
            "CommonControls",
            page_size,
            "{}",
            &library_case,
        )
        .await;
        assert!(
            !whole.is_empty(),
            "case {library_case}: the catalog must publish its common controls"
        );

        for set in PUBLISHED_SETS {
            let objective_arn = catalog_arn("objective", set.objective);
            let case = format!("objective {} maxResults={page_size:?}", set.objective);
            let served = listed_by_arn(
                &router,
                "/common-controls",
                "CommonControls",
                page_size,
                &objective_filter(&objective_arn),
                &case,
            )
            .await;
            assert!(
                !served.is_empty(),
                "case {case}: the publication puts common controls under this objective, got \
                 none"
            );

            let published: BTreeSet<String> = set
                .rows
                .iter()
                .map(|row| catalog_arn("common-control", row.identifier))
                .collect();
            let foreign: Vec<&String> =
                served.keys().filter(|arn| !published.contains(*arn)).collect();
            assert!(
                foreign.is_empty(),
                "case {case}: expected only common controls of the published set \
                 {published:?}, got {foreign:?} beside them"
            );
            if set.served_in_full {
                let actual: BTreeSet<String> = served.keys().cloned().collect();
                assert_eq!(
                    actual, published,
                    "case {case}: expected exactly the published common controls \
                     {published:?}, got {actual:?}"
                );
            }

            for row in set.rows {
                let arn = catalog_arn("common-control", row.identifier);
                let case = format!("{} under {case}", row.identifier);
                let Some(entry) = served.get(&arn) else {
                    // A row whose publication this project cannot name is not served under
                    // the published identifier either: membership is pinned above, and the
                    // text rules below apply to what IS served.
                    continue;
                };
                if let Some(name) = row.name {
                    assert_eq!(
                        member(entry, &["Name"], &case),
                        name,
                        "case {case}: expected the published name {name:?}, got {:?}",
                        entry["Name"]
                    );
                }
                assert!(
                    !member(entry, &["Description"], &case).is_empty(),
                    "case {case}: a served common control carries a paragraph, got {entry:?}"
                );
                assert_eq!(
                    member(entry, &["Objective", "Arn"], &case),
                    objective_arn,
                    "case {case}: expected the objective filtered on, got {:?}",
                    entry["Objective"]
                );
                assert_eq!(
                    member(entry, &["Objective", "Name"], &case),
                    set.objective_name,
                    "case {case}: expected the objective's published name {:?}, got {:?}",
                    set.objective_name,
                    entry["Objective"]
                );
                assert_eq!(
                    member(entry, &["Domain", "Arn"], &case),
                    domain_arn,
                    "case {case}: expected the owning domain {domain_arn}, got {:?}",
                    entry["Domain"]
                );
                assert_eq!(
                    member(entry, &["Domain", "Name"], &case),
                    domain_name,
                    "case {case}: expected the domain's published name {domain_name:?}, got \
                     {:?}",
                    entry["Domain"]
                );
                assert_eq!(
                    whole.get(&arn),
                    Some(entry),
                    "case {case}: the filtered and the unfiltered listing must report one \
                     record"
                );
            }
        }
    }
}
