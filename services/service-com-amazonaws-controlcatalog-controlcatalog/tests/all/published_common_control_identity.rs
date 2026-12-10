// SPDX-License-Identifier: CC0-1.0

//! The published identity of the common-control library, and the set an objective
//! filter enumerates.
//!
//! The rule under test: the common-control library is an Amazon Web Services-published,
//! account- and Region-independent read-only publication — a `CommonControlArn` carries
//! neither an account nor a Region
//! (`smithy_query(query="shape", shape="CommonControlArn,CommonControlSummary",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`)
//! — so each entry is served under the catalog's OWN published opaque identifier, and a
//! listing narrowed to one objective enumerates exactly the common controls published
//! under that objective, each reporting its own published name and the domain and
//! objective that own it. An identifier of the emulator's own making resolves nowhere
//! for a client holding the published one, so a client that walks domain -> objective ->
//! common control, or that joins a harvested ARN to its own records, must get the
//! published identity back.
//!
//! Each test is a TABLE rather than one entry picked by hand. The rows span the
//! objectives whose published sets the catalog records, and differ in the SIZE of that
//! set (two, three, four, five and seven common controls) and in the domain that owns it
//! (asset management, business continuity and recovery, secure development lifecycle and
//! change management, data protection — five of whose objectives' sets are recorded);
//! the per-entry rows additionally cover an entry published under an objective whose whole
//! set is not recorded, and every page size the set is walked with.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::control_catalog::{at_path, catalog_kind_arn, drain, Emulator};

/// The `common-control` kind, as a catalog ARN spells it.
const COMMON_CONTROL: &str = "common-control";
/// The `objective` kind, as a catalog ARN spells it.
const OBJECTIVE: &str = "objective";
/// The `domain` kind, as a catalog ARN spells it.
const DOMAIN: &str = "domain";

/// One objective of the library, with the common controls published under it.
///
/// Source: the Control Catalog's own published ontology — the published opaque
/// identifiers it names the objective, its domain and each common control by, and the name
/// each is served under (the same table `src/state/published_ontology.rs` records, whose
/// header carries that provenance and says which entries' wording follows the published
/// library rather than being quoted from it).
struct PublishedObjective {
    identifier: &'static str,
    name: &'static str,
    domain_identifier: &'static str,
    domain_name: &'static str,
    /// `(published common-control identifier, published name)`, the WHOLE set published
    /// under this objective.
    common_controls: &'static [(&'static str, &'static str)],
}

/// The name of the domain the asset objectives below belong to.
const ASSET_MANAGEMENT: &str = "Asset management";
/// The published identifier of that domain.
const ASSET_MANAGEMENT_ID: &str = "d4msesd9vvmzmmuvlv06m92uq";
/// The name of the domain the data-classification objective below belongs to.
const DATA_PROTECTION: &str = "Data protection";
/// The published identifier of that domain.
const DATA_PROTECTION_ID: &str = "884eyhr622uy73h6i1mjb9lfb";
/// The name of the domain the continuity and recovery objectives below belong to.
const BUSINESS_CONTINUITY_AND_RECOVERY: &str = "Business continuity and recovery";
/// The published identifier of that domain.
const BUSINESS_CONTINUITY_AND_RECOVERY_ID: &str = "33mjpzadrlwo1by3c1012ai5i";

/// The objectives whose whole published common-control set the catalog records, spanning
/// set sizes from two to seven and four different owning domains.
///
/// The ARN SET of each row is the rule under test, and every identifier below is the
/// catalog's own. A row's `Name` values are the names the catalog publishes where this
/// crate has the publication's wording for them — "Asset acquisition", "Asset deployment",
/// "Secure asset management", "Asset retirement and disposition", "Asset performance
/// management", "Asset maintenance scheduling", "Change request and approval", "Change
/// deployment and automation", "Rollback and recovery procedures", "Change management
/// processes", "Asset valuation", "Asset sensitivity", "Asset criticality", "Asset
/// classification and categorization", "Asset labeling", "Inventory of authorized assets
/// and automated discovery", "Asset inventory reconciliation and audit", "Unauthorized
/// asset management", "Asset tracking", "Asset inventory analysis and reporting", "Asset
/// status tracking", "Asset ownership", "Asset loss prevention, recovery, and response",
/// "Asset damage prevention and response", "Asset security incident response", "Data
/// classification", "Monitoring for sensitive data", "Control access to data", "Data
/// handling procedures", "Data
/// error checking and correction", "Data version control", "Data integrity and
/// non-repudiation", "Data retention and records management policies", "Secure disposal
/// of data", "Emergency planning", "Emergency
/// communications systems", "Emergency training", "Emergency response procedures",
/// "Crisis management planning", "Disaster
/// recovery and planning", "High
/// availability architecture", "Fault tolerance and redundancy", "Business continuity and
/// planning", "Business impact analysis" and "Backup and recovery procedures and testing"
/// — and
/// otherwise the entry's subject written in the library's voice (as
/// `src/state/published_ontology.rs`'s header records); for the latter the name assertion
/// pins the catalog against its own table rather than against the publication, which is
/// why the set, paging and filtered-versus-unfiltered assertions are what carry this
/// suite.
const PUBLISHED_OBJECTIVES: &[PublishedObjective] = &[
    PublishedObjective {
        identifier: "5ve4jodybrg8wnky75fp50sbf",
        name: "Asset lifecycle management",
        domain_identifier: ASSET_MANAGEMENT_ID,
        domain_name: ASSET_MANAGEMENT,
        // One common control per stage of the lifecycle this objective's published
        // paragraph enumerates: acquisition, deployment, use and retirement.
        common_controls: &[
            ("aaaq1vhzpslfrk1o4hvgk3ti4", "Asset acquisition"),
            ("eboqkjlzo44e0ia5wba1770tw", "Asset deployment"),
            ("76akwzuoa1j6cxqfsorr12e9k", "Secure asset management"),
            (
                "bme9uq29isv0jdrdy4yj2c702",
                "Asset retirement and disposition",
            ),
        ],
    },
    PublishedObjective {
        identifier: "ags5wgkyvwriix77zegtwhyo9",
        name: "Asset loss prevention, response, and recovery",
        domain_identifier: ASSET_MANAGEMENT_ID,
        domain_name: ASSET_MANAGEMENT,
        // The three common controls published under this objective: losing an asset,
        // damaging one, and the security incident either becomes.
        common_controls: &[
            (
                "4kdrp1fqw2zy6shq95defui2y",
                "Asset loss prevention, recovery, and response",
            ),
            (
                "6rxe3eaojbhyha52wtvahsjxn",
                "Asset damage prevention and response",
            ),
            (
                "6i6o73iaofk1dk6h4rgm6sccd",
                "Asset security incident response",
            ),
        ],
    },
    PublishedObjective {
        identifier: "3frxxgl64u9kzttiuheywykf7",
        name: "Asset maintenance",
        domain_identifier: ASSET_MANAGEMENT_ID,
        domain_name: ASSET_MANAGEMENT,
        common_controls: &[
            ("ez1ccu4xkxrmlekcvjqo3jk59", "Asset performance management"),
            ("ez4hcdf2fpirhuyojurkval9w", "Asset maintenance scheduling"),
        ],
    },
    PublishedObjective {
        identifier: "14qj3s9axkdma059lhktc14dx",
        name: "Change management",
        domain_identifier: "eyrstdrz8kmo28x5j8vgal6au",
        domain_name: "Secure development lifecycle and change management",
        common_controls: &[
            ("1nxqoydhsjdyboc4frsrrmev", "Change request and approval"),
            ("8xy67kb7kojr38ozqpmrm60d7", "Change deployment and automation"),
            (
                "2o50zyyv219ir9r7brjq0y37f",
                "Rollback and recovery procedures",
            ),
            ("bgzs5hpn3gsbmtvdzi7vuu7nb", "Change management processes"),
        ],
    },
    PublishedObjective {
        identifier: "90gifwthorhxhxq7m0rtss98u",
        name: "Asset classification",
        domain_identifier: ASSET_MANAGEMENT_ID,
        domain_name: ASSET_MANAGEMENT,
        common_controls: &[
            ("7encqm6cfsw704eoahh3ujr7y", "Asset valuation"),
            ("3t7xstyxx02pdwx9qas1h0quh", "Asset sensitivity"),
            ("dlukqke1ha1ean2txc1juehes", "Asset criticality"),
            (
                "5m9jk2j28m8m4nr53u4c3br0h",
                "Asset classification and categorization",
            ),
            ("gr180qll01cux9k41amnf002", "Asset labeling"),
        ],
    },
    PublishedObjective {
        identifier: "ad11p1961s8erra9m185wa1nn",
        name: "Asset inventory management",
        domain_identifier: ASSET_MANAGEMENT_ID,
        domain_name: ASSET_MANAGEMENT,
        common_controls: &[
            (
                "1ukpmkewk4i92tjmhsvewi4y7",
                "Inventory of authorized assets and automated discovery",
            ),
            (
                "d4s7ik8fgv8082v3x31hifzcc",
                "Asset inventory reconciliation and audit",
            ),
            ("c0qrxhefhmxkbq22tiejp3enn", "Unauthorized asset management"),
            (
                "1tejgq26c0djpzgskw31uscm4",
                "Asset inventory analysis and reporting",
            ),
            ("5u2qgwuw3z1y0lrof60yf6264", "Asset tracking"),
            ("ec1fxlvgtcxlf2nzremqcca7r", "Asset status tracking"),
            ("eg1hxxu2e77a7w2wv79quwaxl", "Asset ownership"),
        ],
    },
    // The objective the catalog publishes under the data protection domain for the
    // classification of data and the handling that follows from it, with the four common
    // controls published under it, each under the name the catalog publishes for its
    // identifier.
    PublishedObjective {
        identifier: "ckq1iu6726fp2eyp3zhbctae4",
        name: "Data classification and handling",
        domain_identifier: DATA_PROTECTION_ID,
        domain_name: DATA_PROTECTION,
        common_controls: &[
            ("32yq7wk3um50mmjw839j9hcbj", "Data classification"),
            ("6tf0qav5855yz3g2lqn9dajnp", "Monitoring for sensitive data"),
            ("epec2gl08tc9h34eje10vywyo", "Control access to data"),
            ("k4b8tmnadiv915jzngfb56ck", "Data handling procedures"),
        ],
    },
    // The objective the catalog publishes under the data protection domain for the
    // integrity of the data itself, with the three common controls published under it,
    // each under the name the catalog publishes for its identifier.
    PublishedObjective {
        identifier: "b25jm3r1yz5pci8y4xkc95aeu",
        name: "Data integrity",
        domain_identifier: DATA_PROTECTION_ID,
        domain_name: DATA_PROTECTION,
        common_controls: &[
            (
                "dvuethdn6sc68qllzn7bi1ngz",
                "Data error checking and correction",
            ),
            ("5yzdn1jhn60588yu7iqnu8x1r", "Data version control"),
            (
                "dvee4q3r972gq3dj8tt4r4c42",
                "Data integrity and non-repudiation",
            ),
        ],
    },
    // The objective the catalog publishes under the data protection domain for keeping
    // data for its period and disposing of it afterwards, with the two common controls
    // published under it.
    PublishedObjective {
        identifier: "dn3wq6cvz5qfa1wjmjmtq6daq",
        name: "Data retention and disposal",
        domain_identifier: DATA_PROTECTION_ID,
        domain_name: DATA_PROTECTION,
        common_controls: &[
            (
                "cka0tukunopu3vqts04wqfq2z",
                "Data retention and records management policies",
            ),
            ("2x8lnap9dmj8q5mw1d7eig0d1", "Secure disposal of data"),
        ],
    },
    // The two objectives the catalog publishes under the data protection domain for
    // encryption and for backup and recovery, with the common controls published under
    // each, every one of them under the identifier and the name the catalog publishes for
    // it: three for the encryption objective (stored data, data on the wire, and the
    // protocols either is carried out with) and two for the backup objective (backing data
    // up, and restoring it).
    PublishedObjective {
        identifier: "6zexoeom75aipfqx1qfamrld7",
        name: "Data encryption",
        domain_identifier: DATA_PROTECTION_ID,
        domain_name: DATA_PROTECTION,
        common_controls: &[
            ("8h6ihjjoy6hwwk7sba1ex4yr4", "Encrypt data at rest"),
            ("9z28p820q5jdcbs4l6u0jrbjs", "Encrypt data in transit"),
            ("6mn0c6gjithof5ehkf20ot45", "Secure encryption protocols"),
        ],
    },
    PublishedObjective {
        identifier: "520c82jer41cccy0v1yk0y2b4",
        name: "Data backup and recovery",
        domain_identifier: DATA_PROTECTION_ID,
        domain_name: DATA_PROTECTION,
        common_controls: &[
            ("69j1wukdrzz7wubby8863bwed", "Data backup procedures"),
            ("jqoy5yap29a2hykfswp7t5ka", "Data recovery procedures"),
        ],
    },
    // The three objectives the catalog publishes under the business continuity and
    // recovery domain, with the common controls published under each: the crisis and
    // emergency set under the four names the catalog publishes for it and the one
    // remaining identifier it publishes for that objective, and the recovery and
    // continuity sets under the catalog's own names.
    PublishedObjective {
        identifier: "3s5p8yvz8hb972himz4wdvag5",
        name: "Crisis and emergency management",
        domain_identifier: BUSINESS_CONTINUITY_AND_RECOVERY_ID,
        domain_name: BUSINESS_CONTINUITY_AND_RECOVERY,
        common_controls: &[
            ("7s3t061xlrf2pg0ku4uc9ies2", "Emergency planning"),
            ("v4vb6zir7567vnkcna9ioze", "Emergency communications systems"),
            ("djyqf4shcydocdojrlplpu7jj", "Emergency training"),
            ("4jj2lwgcq96fupk1uakercj4k", "Emergency response procedures"),
            ("f23qb01nmegwilcco67p4dv7k", "Crisis management planning"),
        ],
    },
    PublishedObjective {
        identifier: "8fub2rjbldjmrseky5zqny6b0",
        name: "Disaster recovery",
        domain_identifier: BUSINESS_CONTINUITY_AND_RECOVERY_ID,
        domain_name: BUSINESS_CONTINUITY_AND_RECOVERY,
        common_controls: &[
            ("44eolncpedpd3w78z60ick63v", "Disaster recovery and planning"),
            ("23cq38u90eg87yoc8ctsc25qv", "High availability architecture"),
            ("dchokxd0zjgz3nmih9mal12jw", "Fault tolerance and redundancy"),
        ],
    },
    PublishedObjective {
        identifier: "9l3arklghxiyc6ehiknf70gti",
        name: "Business continuity",
        domain_identifier: BUSINESS_CONTINUITY_AND_RECOVERY_ID,
        domain_name: BUSINESS_CONTINUITY_AND_RECOVERY,
        common_controls: &[
            (
                "3rcyajov1qp7dmyuxhty4la9z",
                "Business continuity and planning",
            ),
            ("4ac15bmhrj54hzbgrl8dq36go", "Business impact analysis"),
            (
                "5nzyjix1vm9734750ghlfxew7",
                "Backup and recovery procedures and testing",
            ),
        ],
    },
];

/// A common control published under an objective whose whole set the catalog does not
/// record: the same published-identity rule holds for it, so it is checked by the
/// per-entry test even though no exact-set assertion can be made for its objective.
///
/// Source: the Control Catalog's own published ontology, which names this entry
/// `arn:{PARTITION}:controlcatalog:::common-control/blplx8cx7l3qy5jd6eryax5e7`
/// "Development testing".
const PUBLISHED_ENTRY_OF_AN_UNRECORDED_SET: (&str, &str) =
    ("blplx8cx7l3qy5jd6eryax5e7", "Development testing");

/// Every page size a published set is walked with: the whole set at once, one entry at a
/// time (so the filter's `NextToken` is resumed), and a size that splits the larger rows'
/// sets across pages unevenly.
const PAGE_SIZES: [Option<u32>; 3] = [None, Some(1), Some(2)];

/// The common controls an objective filter returns, drained across pages.
async fn common_controls_of(
    emulator: &Emulator,
    objective_arn: &str,
    page_size: Option<u32>,
) -> Vec<Value> {
    let body =
        format!(r#"{{"CommonControlFilter":{{"Objectives":[{{"Arn":"{objective_arn}"}}]}}}}"#);
    drain(emulator, "/common-controls", "CommonControls", page_size, &body).await
}

/// The `Arn` of every item, as a set.
fn arns(items: &[Value]) -> BTreeSet<&str> {
    items
        .iter()
        .filter_map(|item| at_path(item, &["Arn"]))
        .collect()
}

/// An objective filter enumerates EXACTLY the common controls published under that
/// objective, each under its published ARN and name and reporting the domain and
/// objective that own it — at every page size.
#[tokio::test]
async fn an_objective_filter_enumerates_exactly_its_published_common_controls() {
    let emulator = Emulator::new();

    for row in PUBLISHED_OBJECTIVES {
        let objective_arn = catalog_kind_arn(OBJECTIVE, row.identifier);
        let domain_arn = catalog_kind_arn(DOMAIN, row.domain_identifier);
        let expected: BTreeSet<String> = row
            .common_controls
            .iter()
            .map(|(identifier, _)| catalog_kind_arn(COMMON_CONTROL, identifier))
            .collect();

        for page_size in PAGE_SIZES {
            let case = format!("objective {} maxResults={page_size:?}", row.identifier);
            let served = common_controls_of(&emulator, &objective_arn, page_size).await;
            let served_arns: BTreeSet<String> =
                arns(&served).into_iter().map(str::to_string).collect();
            assert_eq!(
                served_arns, expected,
                "case {case}: expected exactly the published common controls {expected:?}, \
                 got {served_arns:?}"
            );

            for (identifier, name) in row.common_controls {
                let arn = catalog_kind_arn(COMMON_CONTROL, identifier);
                let entry = served
                    .iter()
                    .find(|item| at_path(item, &["Arn"]) == Some(arn.as_str()))
                    .unwrap_or_else(|| {
                        panic!("case {case}: {arn} is served, so it can be looked up")
                    });
                assert_eq!(
                    at_path(entry, &["Name"]),
                    Some(*name),
                    "case {case} {identifier}: expected the published name {name:?}, got {:?}",
                    entry["Name"]
                );
                assert!(
                    at_path(entry, &["Description"]).is_some_and(|text| !text.is_empty()),
                    "case {case} {identifier}: a published common control carries its \
                     description, got {:?}",
                    entry["Description"]
                );
                assert_eq!(
                    at_path(entry, &["Objective", "Arn"]),
                    Some(objective_arn.as_str()),
                    "case {case} {identifier}: expected the objective filtered on, got {:?}",
                    entry["Objective"]
                );
                assert_eq!(
                    at_path(entry, &["Objective", "Name"]),
                    Some(row.name),
                    "case {case} {identifier}: expected the objective's published name {:?}, \
                     got {:?}",
                    row.name,
                    entry["Objective"]
                );
                assert_eq!(
                    at_path(entry, &["Domain", "Arn"]),
                    Some(domain_arn.as_str()),
                    "case {case} {identifier}: expected the owning domain {domain_arn}, got {:?}",
                    entry["Domain"]
                );
                assert_eq!(
                    at_path(entry, &["Domain", "Name"]),
                    Some(row.domain_name),
                    "case {case} {identifier}: expected the domain's published name {:?}, got {:?}",
                    row.domain_name,
                    entry["Domain"]
                );
            }
        }
    }
}

/// Every recorded published common control is served under its published ARN by the
/// UNFILTERED listing too, identically to the filtered one: the ARN a client harvests
/// resolves to one entry wherever it reads the library.
#[tokio::test]
async fn a_published_common_control_arn_resolves_across_the_whole_library() {
    let emulator = Emulator::new();
    let whole = drain(&emulator, "/common-controls", "CommonControls", None, "{}").await;
    assert!(
        !whole.is_empty(),
        "case library: the catalog must publish its common controls"
    );

    // Every recorded entry: the four objectives' sets, plus one entry published under an
    // objective whose whole set the catalog does not record.
    let recorded = PUBLISHED_OBJECTIVES
        .iter()
        .flat_map(|row| row.common_controls.iter().copied())
        .chain(std::iter::once(PUBLISHED_ENTRY_OF_AN_UNRECORDED_SET));

    for (identifier, name) in recorded {
        let arn = catalog_kind_arn(COMMON_CONTROL, identifier);
        let case = format!("common control {identifier}");
        let entry = whole
            .iter()
            .find(|item| at_path(item, &["Arn"]) == Some(arn.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: the unfiltered library must publish {arn}, got {:?}",
                    arns(&whole)
                )
            });
        assert_eq!(
            at_path(entry, &["Name"]),
            Some(name),
            "case {case}: expected the published name {name:?}, got {:?}",
            entry["Name"]
        );
        // The identifier the served ARN carries is lower-case alphanumeric, as the modeled
        // `CommonControlArn` pattern (`common-control/[0-9a-z]+`) admits.
        let served = at_path(entry, &["Arn"]).unwrap_or_default();
        let served_identifier = served
            .strip_prefix("arn:aws:controlcatalog:::common-control/")
            .unwrap_or_else(|| panic!("case {case}: expected the global form, got {served:?}"));
        assert!(
            served_identifier
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
            "case {case}: a published identifier is lower-case alphanumeric, got \
             {served_identifier:?}"
        );

        // The entry the objective filter serves is the same record, member for member.
        let objective_arn = at_path(entry, &["Objective", "Arn"])
            .unwrap_or_else(|| panic!("case {case}: the entry reports its objective"))
            .to_string();
        let filtered = common_controls_of(&emulator, &objective_arn, None).await;
        let through_filter = filtered
            .iter()
            .find(|item| at_path(item, &["Arn"]) == Some(arn.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: the objective {objective_arn} it reports must serve it, got {:?}",
                    arns(&filtered)
                )
            });
        assert_eq!(
            through_filter, entry,
            "case {case}: the filtered and the unfiltered listing must report one record"
        );
    }
}

/// A common control's `Name` and `Description` are the catalog's PUBLISHED text for that
/// ARN, served byte for byte: the catalog is a publication, so the seeded record holds
/// the published string and the handler and serializer pass it through — neither clipped
/// to its first sentence, nor re-worded, nor composed from the entry's name — identically
/// through the unfiltered listing and through its objective's filter, at every page size.
///
/// The rows are the common-control rows of `published_catalog_identity`'s
/// `PUBLISHED_ENTRIES`, the one table of published catalog text this test target holds
/// (which is where the published wording is checked for the domain and objective kinds);
/// what this test adds for them is the objective-filter cross-check a client that walks
/// the taxonomy depends on.
#[tokio::test]
async fn a_recorded_common_control_is_served_with_the_published_text_for_its_arn() {
    let emulator = Emulator::new();
    let recorded: Vec<_> = crate::published_catalog_identity::PUBLISHED_ENTRIES
        .iter()
        .filter(|row| row.kind == COMMON_CONTROL)
        .collect();
    assert!(
        !recorded.is_empty(),
        "case table: the published catalog text table must record common controls"
    );

    // The per-objective sets above carry the identifier SET each objective publishes and
    // name its entries; the published text lives in the one table. Every recorded record
    // belongs to one of those sets and the two must name it identically, so the tables
    // cannot drift apart unnoticed.
    for row in &recorded {
        let case = format!("common control {}", row.identifier);
        let in_a_set = PUBLISHED_OBJECTIVES
            .iter()
            .flat_map(|objective| objective.common_controls.iter())
            .find(|(identifier, _)| *identifier == row.identifier);
        let (_, name) = in_a_set.unwrap_or_else(|| {
            panic!(
                "case {case}: a recorded common control belongs to one of the objectives' \
                 published sets"
            )
        });
        assert_eq!(
            *name, row.name,
            "case {case}: the objective's set and the published text table must name one \
             record, got {name:?} and {:?}",
            row.name
        );
    }

    for page_size in PAGE_SIZES {
        let whole = drain(
            &emulator,
            "/common-controls",
            "CommonControls",
            page_size,
            "{}",
        )
        .await;

        for row in &recorded {
            let arn = catalog_kind_arn(COMMON_CONTROL, row.identifier);
            let case = format!("common control {} maxResults={page_size:?}", row.identifier);
            let entry = whole
                .iter()
                .find(|item| at_path(item, &["Arn"]) == Some(arn.as_str()))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case}: the library must publish {arn}, got {:?}",
                        arns(&whole)
                    )
                });

            assert_eq!(
                at_path(entry, &["Name"]),
                Some(row.name),
                "case {case}: expected the published name {:?}, got {:?}",
                row.name,
                entry["Name"]
            );
            match row.description {
                Some(published) => assert_eq!(
                    at_path(entry, &["Description"]),
                    Some(published),
                    "case {case}: expected the published description {published:?}, got {:?}",
                    entry["Description"]
                ),
                None => assert!(
                    at_path(entry, &["Description"]).is_some_and(|text| !text.is_empty()),
                    "case {case}: a published common control carries its description, \
                     got {:?}",
                    entry["Description"]
                ),
            }

            // The same text, read the way a client that walks the taxonomy reads it: the
            // objective filter must report the one record, member for member.
            let objective_arn = at_path(entry, &["Objective", "Arn"])
                .unwrap_or_else(|| panic!("case {case}: the entry reports its objective"))
                .to_string();
            let filtered = common_controls_of(&emulator, &objective_arn, page_size).await;
            let through_filter = filtered
                .iter()
                .find(|item| at_path(item, &["Arn"]) == Some(arn.as_str()))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case}: the objective {objective_arn} it reports must serve it, \
                         got {:?}",
                        arns(&filtered)
                    )
                });
            assert_eq!(
                through_filter, entry,
                "case {case}: the filtered and the unfiltered listing must report one record"
            );
        }
    }
}

/// The UNFILTERED library carries, for an objective whose published set the catalog
/// records, exactly that set: one row per published identifier, each reporting that
/// objective, and no further row — so a row under an identifier the catalog does not
/// publish cannot ride along in the whole-library enumeration either.
///
/// The filtered counterpart above pins what the objective's own page holds; this is the
/// same rule read the other way round, which is what catches a record the catalog serves
/// under an identifier of its own making (it would appear as an extra row of that
/// objective) and a published record served twice. The rows span every objective whose
/// published set the catalog records: set sizes from two to seven, across four owning
/// domains.
#[tokio::test]
async fn the_whole_library_holds_exactly_the_published_set_of_a_recorded_objective() {
    let emulator = Emulator::new();
    let whole = drain(&emulator, "/common-controls", "CommonControls", None, "{}").await;
    assert!(
        !whole.is_empty(),
        "case library: the catalog must publish its common controls"
    );

    for row in PUBLISHED_OBJECTIVES {
        let objective_arn = catalog_kind_arn(OBJECTIVE, row.identifier);
        let case = format!("objective {}", row.identifier);
        let expected: BTreeSet<String> = row
            .common_controls
            .iter()
            .map(|(identifier, _)| catalog_kind_arn(COMMON_CONTROL, identifier))
            .collect();
        let under_objective: Vec<&Value> = whole
            .iter()
            .filter(|item| at_path(item, &["Objective", "Arn"]) == Some(objective_arn.as_str()))
            .collect();
        let served: BTreeSet<String> = under_objective
            .iter()
            .filter_map(|item| at_path(item, &["Arn"]))
            .map(str::to_string)
            .collect();
        assert_eq!(
            served, expected,
            "case {case}: the whole library must hold exactly the published set {expected:?}, \
             got {served:?}"
        );
        assert_eq!(
            under_objective.len(),
            expected.len(),
            "case {case}: each published common control is served once, got {} rows for {} \
             identifiers",
            under_objective.len(),
            expected.len()
        );

        for (identifier, name) in row.common_controls {
            let arn = catalog_kind_arn(COMMON_CONTROL, identifier);
            let entry = under_objective
                .iter()
                .find(|item| at_path(item, &["Arn"]) == Some(arn.as_str()))
                .unwrap_or_else(|| panic!("case {case}: {arn} is served, so it can be looked up"));
            assert_eq!(
                at_path(entry, &["Name"]),
                Some(*name),
                "case {case} {identifier}: expected the published name {name:?}, got {:?}",
                entry["Name"]
            );
        }
    }
}

/// Published common-control identifiers the catalog's own published controls are mapped
/// against: a control published over a surface that encrypts stored data, or data on the
/// wire, implements the library's record for that subject.
///
/// Source: the Control Catalog's own published ontology — the identifiers it names the
/// common controls of its data-encryption objective by, as
/// `src/state/published_ontology.rs` records them (that module's header carries their
/// provenance).
const MAPPED_PUBLISHED_COMMON_CONTROLS: &[&str] =
    &["8h6ihjjoy6hwwk7sba1ex4yr4", "9z28p820q5jdcbs4l6u0jrbjs"];

/// A `COMMON_CONTROL` mapping names the library's PUBLISHED ARN for the common control a
/// control implements, so the ARN a client harvests from `ListCommonControls` is the ARN it
/// can look the implementing controls up by.
///
/// The sibling mapping suites compare the mapping listing against the catalog's own state,
/// which agrees with itself whatever identifier the record carries; what is asserted here
/// is the identifier itself — every mapped common control is one the library serves, and
/// the rows above are served under the identifier the library publishes rather than one
/// derived in this project, which would make the join a client builds from a harvested ARN
/// resolve to nothing. Walked at the listing's own page size and two rows per page, so a
/// resumed filtered walk reports the same ARNs.
#[tokio::test]
async fn a_common_control_mapping_names_the_librarys_published_arn() {
    let emulator = Emulator::new();
    let library = drain(&emulator, "/common-controls", "CommonControls", None, "{}").await;
    let served: BTreeSet<&str> = arns(&library);
    assert!(
        !served.is_empty(),
        "case library: the catalog must publish its common controls"
    );

    let mappings = drain(
        &emulator,
        crate::control_mappings::MAPPINGS_PATH,
        crate::control_mappings::MAPPINGS_KEY,
        None,
        r#"{"Filter":{"MappingTypes":["COMMON_CONTROL"]}}"#,
    )
    .await;
    assert!(
        !mappings.is_empty(),
        "case mappings: the catalog must map its controls to the common controls they \
         implement"
    );

    let mapped: BTreeSet<&str> = mappings
        .iter()
        .filter_map(|row| at_path(row, &["Mapping", "CommonControl", "CommonControlArn"]))
        .collect();
    for arn in &mapped {
        assert!(
            served.contains(arn),
            "case mapping to {arn}: a mapped common control must be one the library serves, \
             got {served:?}"
        );
    }

    for identifier in MAPPED_PUBLISHED_COMMON_CONTROLS {
        let arn = catalog_kind_arn(COMMON_CONTROL, identifier);
        assert!(
            mapped.contains(arn.as_str()),
            "case {identifier}: the controls that implement this published common control \
             must map to {arn}, got {mapped:?}"
        );
        for page_size in [None, Some(2u32)] {
            let case = format!("{identifier} maxResults={page_size:?}");
            let body = format!(r#"{{"Filter":{{"CommonControlArns":["{arn}"]}}}}"#);
            let narrowed = drain(
                &emulator,
                crate::control_mappings::MAPPINGS_PATH,
                crate::control_mappings::MAPPINGS_KEY,
                page_size,
                &body,
            )
            .await;
            assert!(
                !narrowed.is_empty(),
                "case {case}: the published ARN must narrow the mapping listing to the \
                 controls published against it"
            );
            for row in &narrowed {
                assert_eq!(
                    at_path(row, &["Mapping", "CommonControl", "CommonControlArn"]),
                    Some(arn.as_str()),
                    "case {case}: expected the common control filtered on, got {row:?}"
                );
            }
        }
    }
}

/// The common controls of the business continuity and recovery domain: `(published
/// identifier, published name)`.
///
/// Source: the Control Catalog's own published common-control library — a recorded
/// `ListCommonControls` page narrowed to each of the three objectives that domain
/// publishes, which is where `src/state/published_ontology.rs` carries these records from
/// (that module's header states which entries' wording follows the publication's own and
/// which is its subject written in the library's voice). The paragraph each row is checked
/// against is read from the one table of published catalog text this test target holds
/// (`published_catalog_identity::PUBLISHED_ENTRIES`), by [`published_paragraph`], rather
/// than written a second time here; a record that table does not record a paragraph for is
/// asserted only to carry a paragraph of its own, which
/// [`every_common_control_row_carries_its_own_name_and_paragraph`] pins.
///
/// The rows are the WHOLE domain rather than the entries one page named: three objectives,
/// published sets of five and of three, and paragraphs of one, two, three and five
/// sentences.
const BUSINESS_CONTINUITY_WORDING: &[(&str, &str)] = &[
    ("7s3t061xlrf2pg0ku4uc9ies2", "Emergency planning"),
    (
        "v4vb6zir7567vnkcna9ioze",
        "Emergency communications systems",
    ),
    ("djyqf4shcydocdojrlplpu7jj", "Emergency training"),
    (
        "4jj2lwgcq96fupk1uakercj4k",
        "Emergency response procedures",
    ),
    ("f23qb01nmegwilcco67p4dv7k", "Crisis management planning"),
    ("44eolncpedpd3w78z60ick63v", "Disaster recovery and planning"),
    ("23cq38u90eg87yoc8ctsc25qv", "High availability architecture"),
    ("dchokxd0zjgz3nmih9mal12jw", "Fault tolerance and redundancy"),
    (
        "3rcyajov1qp7dmyuxhty4la9z",
        "Business continuity and planning",
    ),
    ("4ac15bmhrj54hzbgrl8dq36go", "Business impact analysis"),
    (
        "5nzyjix1vm9734750ghlfxew7",
        "Backup and recovery procedures and testing",
    ),
];

/// The paragraph the catalog publishes for the common control `identifier` names, read
/// from the ONE table of published catalog text this test target holds, or `None` when
/// that table does not record it.
fn published_paragraph(identifier: &str) -> Option<&'static str> {
    crate::published_catalog_identity::PUBLISHED_ENTRIES
        .iter()
        .find(|row| row.kind == COMMON_CONTROL && row.identifier == identifier)
        .and_then(|row| row.description)
}

/// Page sizes the wording is read at: the listing's own page, and a size that splits every
/// one of the sets below across pages so a resumed walk carries the same text.
const WORDING_PAGE_SIZES: [Option<u32>; 2] = [None, Some(2)];

/// A common control is served with the name and the paragraph the catalog publishes for
/// ITS identifier, through the unfiltered listing and through its objective's filter
/// alike: the text is published content carried by the record the ARN names, so it is
/// neither re-worded nor taken from a neighbouring record.
#[tokio::test]
async fn a_published_common_control_is_served_with_the_wording_published_for_its_arn() {
    let emulator = Emulator::new();

    for page_size in WORDING_PAGE_SIZES {
        let whole = drain(
            &emulator,
            "/common-controls",
            "CommonControls",
            page_size,
            "{}",
        )
        .await;

        for (identifier, name) in BUSINESS_CONTINUITY_WORDING {
            let paragraph = published_paragraph(identifier);
            let arn = catalog_kind_arn(COMMON_CONTROL, identifier);
            let case = format!("common control {identifier} maxResults={page_size:?}");
            let entry = whole
                .iter()
                .find(|item| at_path(item, &["Arn"]) == Some(arn.as_str()))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case}: the library must publish {arn}, got {:?}",
                        arns(&whole)
                    )
                });
            assert_eq!(
                at_path(entry, &["Name"]),
                Some(*name),
                "case {case}: expected the published name {name:?}, got {:?}",
                entry["Name"]
            );
            match paragraph {
                Some(published) => assert_eq!(
                    at_path(entry, &["Description"]),
                    Some(published),
                    "case {case}: expected the published paragraph {published:?}, got {:?}",
                    entry["Description"]
                ),
                None => assert!(
                    at_path(entry, &["Description"]).is_some_and(|text| !text.is_empty()),
                    "case {case}: a published common control carries its paragraph, got {:?}",
                    entry["Description"]
                ),
            }

            // The same record, read the way a client that walked the taxonomy reads it.
            let objective_arn = at_path(entry, &["Objective", "Arn"])
                .unwrap_or_else(|| panic!("case {case}: the entry reports its objective"))
                .to_string();
            let filtered = common_controls_of(&emulator, &objective_arn, page_size).await;
            let through_filter = filtered
                .iter()
                .find(|item| at_path(item, &["Arn"]) == Some(arn.as_str()))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case}: the objective {objective_arn} it reports must serve it, \
                         got {:?}",
                        arns(&filtered)
                    )
                });
            assert_eq!(
                through_filter, entry,
                "case {case}: the filtered and the unfiltered listing must report one record"
            );
        }
    }
}

/// Every row of the WHOLE common-control population describes itself: no two rows share a
/// `Name`, and no two share a `Description`.
///
/// The model documents `CommonControlSummary.Name` as "The name of the common control" and
/// `.Description` as "The description of the common control"
/// (`smithy_query(query="shape", shape="CommonControlSummary",
/// model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`),
/// so a name and a paragraph belong to the one record the catalog publishes them for. This
/// is the half of the rule a per-record assertion cannot cover, and the failure mode a
/// client sees as the wrong requirement under a resolved ARN: one record's text served
/// under another's identifier. The rows are generated from every common control the
/// library serves, so the whole published population is spanned rather than the records
/// whose published text this project holds.
#[tokio::test]
async fn every_common_control_row_carries_its_own_name_and_paragraph() {
    let emulator = Emulator::new();
    let whole = drain(&emulator, "/common-controls", "CommonControls", None, "{}").await;
    assert!(
        !whole.is_empty(),
        "case library: the catalog must publish its common controls"
    );

    for member in ["Name", "Description"] {
        let mut by_text: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for item in &whole {
            let arn = at_path(item, &["Arn"])
                .unwrap_or_else(|| panic!("case {member}: every row carries its ARN, got {item:?}"));
            let text = at_path(item, &[member]).unwrap_or_else(|| {
                panic!("case {member} of {arn}: the member is required, got {item:?}")
            });
            assert!(
                !text.is_empty(),
                "case {member} of {arn}: expected the published text, got an empty string"
            );
            by_text.entry(text).or_default().push(arn);
        }

        for (text, holders) in &by_text {
            assert_eq!(
                holders.len(),
                1,
                "case {member} {text:?}: expected one record to carry it, got {holders:?}"
            );
        }
    }
}

/// A client that WALKS the taxonomy — `ListDomains`, then each domain ARN through
/// `ListObjectives`, then each objective ARN through `ListCommonControls` — reaches every
/// record whose published text the catalog records, and reads that published `Name` and
/// `Description` for it, character for character, under the ARN the catalog publishes it
/// under.
///
/// The published text belongs to the record its ARN names, so a record reached this way
/// carries the publication's own wording rather than a re-wording, a clipped sentence or a
/// paragraph composed from the entry's subject: a client that republishes the catalog to
/// its auditors, or that diffs it on each poll, is reading exactly those strings. This is
/// the rule read along the third access path a client has (the two listing paths are
/// covered above), and it checks the domain back-reference the walk arrived through at the
/// same time.
///
/// The rows are every common-control row of the one published-text table whose paragraph
/// that table records — spanning the objectives of four owning domains, paragraphs of one,
/// two, three and five sentences, and records published under objectives whose whole set
/// the catalog records as well as ones it does not.
#[tokio::test]
async fn the_taxonomy_walk_reaches_a_recorded_record_with_its_published_text() {
    let emulator = Emulator::new();
    let recorded: Vec<_> = crate::published_catalog_identity::PUBLISHED_ENTRIES
        .iter()
        .filter(|row| row.kind == COMMON_CONTROL && row.description.is_some())
        .collect();
    assert!(
        !recorded.is_empty(),
        "case table: the published catalog text table must record common-control paragraphs"
    );

    // The walk: every published domain, every objective that domain publishes, every
    // common control that objective publishes — each listing narrowed by the ARN the
    // previous one served, and paged so a resumed walk is covered too.
    let mut walked: BTreeMap<String, Value> = BTreeMap::new();
    let domains = drain(&emulator, "/domains", "Domains", None, "{}").await;
    assert!(
        !domains.is_empty(),
        "case walk: the catalog must publish its domains"
    );
    for domain in &domains {
        let domain_arn = at_path(domain, &["Arn"])
            .unwrap_or_else(|| panic!("case walk: every domain carries its ARN, got {domain:?}"));
        let objectives = drain(
            &emulator,
            "/objectives",
            "Objectives",
            Some(2),
            &format!(r#"{{"ObjectiveFilter":{{"Domains":[{{"Arn":"{domain_arn}"}}]}}}}"#),
        )
        .await;
        for objective in &objectives {
            let objective_arn = at_path(objective, &["Arn"])
                .unwrap_or_else(|| {
                    panic!("case walk {domain_arn}: every objective carries its ARN, got {objective:?}")
                })
                .to_string();
            for entry in common_controls_of(&emulator, &objective_arn, Some(2)).await {
                let arn = at_path(&entry, &["Arn"])
                    .unwrap_or_else(|| {
                        panic!(
                            "case walk {objective_arn}: every common control carries its ARN, \
                             got {entry:?}"
                        )
                    })
                    .to_string();
                walked.insert(arn, entry);
            }
        }
    }

    for row in &recorded {
        let arn = catalog_kind_arn(COMMON_CONTROL, row.identifier);
        let case = format!("common control {}", row.identifier);
        let entry = walked.get(&arn).unwrap_or_else(|| {
            panic!(
                "case {case}: the domain -> objective -> common control walk must reach {arn}, \
                 reached {:?}",
                walked.keys().collect::<Vec<_>>()
            )
        });
        assert_eq!(
            at_path(entry, &["Name"]),
            Some(row.name),
            "case {case}: expected the published name {:?}, got {:?}",
            row.name,
            entry["Name"]
        );
        assert_eq!(
            at_path(entry, &["Description"]),
            row.description,
            "case {case}: expected the published description {:?}, got {:?}",
            row.description,
            entry["Description"]
        );
        if let Some(domain_name) = row.domain {
            assert_eq!(
                at_path(entry, &["Domain", "Name"]),
                Some(domain_name),
                "case {case}: expected the publishing domain {domain_name:?}, got {:?}",
                entry["Domain"]
            );
        }
    }
}
