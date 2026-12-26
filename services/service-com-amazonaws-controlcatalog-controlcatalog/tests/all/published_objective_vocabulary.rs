// SPDX-License-Identifier: CC0-1.0

//! The common controls an objective publishes are a MEMBERSHIP, keyed by the catalog's own
//! identifiers: `ListCommonControls` narrowed to an objective serves the records the
//! library publishes under that objective, each under the identifier the library names it
//! by, and nothing else.
//!
//! `ListCommonControls` "[r]eturns a paginated list of common controls from the Amazon Web
//! Services Control Catalog", and its `CommonControlFilter` "narrows the results to a
//! specific objective"; `CommonControlSummary` requires `Arn` (a `CommonControlArn`,
//! `^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$`), `Name`,
//! `Description`, `Domain`, `Objective`, `CreateTime` and `LastUpdateTime`
//! (`smithy_query(query="operation", operation="ListCommonControls",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`
//! and `query="shape", shape="CommonControlSummary"`). None of those members has a
//! request-derived or account-derived part: the catalog is a global, read-only
//! publication, so the identifier an entry is served under is the library's own for it.
//! An identifier this emulator derives therefore names no catalog entity — a client that
//! harvests it from a page and feeds it back to another catalog read resolves nothing —
//! and must not appear on a page at all, whether beside a published record or in place of
//! one.
//!
//! The table below is the rule's rows: one per objective whose published common-control
//! set a recorded `ListCommonControls` page fixes. Source: those recorded pages, as this
//! crate records them in `src/state/published_ontology.rs`
//! (`PUBLISHED_CATALOG_IDENTIFIERS`, whose comments carry each set's provenance). The rows
//! span what the rule generalises over: published sets of two, three, four, five and
//! eleven records, four published domains, objectives whose whole published set this crate
//! can name, and records whose published paragraph is one sentence, two, three, four, or
//! not held here at all.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::control_catalog::{at_path, catalog_kind_arn, drain, Emulator};

/// The resource segment an objective's ARN carries, as the modeled `ObjectiveArn` pattern
/// spells it.
const OBJECTIVE: &str = "objective";
/// The resource segment a common control's ARN carries, as the modeled `CommonControlArn`
/// pattern spells it.
const COMMON_CONTROL: &str = "common-control";

/// One common control whose published name — and, where the recording quotes it in full,
/// paragraph — the library publishes under a given identifier.
struct PublishedRecord {
    /// The opaque identifier the record's published ARN carries.
    identifier: &'static str,
    name: &'static str,
    /// The published paragraph, or `None` where the recording quotes only its opening.
    description: Option<&'static str>,
}

/// One objective whose published common-control set is known: the objective's own
/// published identity, every identifier that set holds, and the records inside it whose
/// published wording is known.
struct PublishedSet {
    /// The opaque identifier the objective's published ARN carries.
    objective_identifier: &'static str,
    objective_name: &'static str,
    /// Every identifier the library publishes a common control under for this objective.
    published_identifiers: &'static [&'static str],
    /// The records of that set this crate can name.
    named_records: &'static [PublishedRecord],
}

/// The published common-control sets this suite drives the rule over.
const PUBLISHED_SETS: &[PublishedSet] = &[
    // The authentication objective: eleven published identifiers, every one of them named
    // by the recorded page and ten of them quoted in full — the published set is the whole
    // membership the page may carry, and the named records are the ones whose published
    // text is known.
    PublishedSet {
        objective_identifier: "ed77in07qyp1nr2ccgkcrz7km",
        objective_name: "Authentication and access control",
        published_identifiers: &[
            "9706hq18za0bapf4n1bdyhxrs",
            "8vtkbmh266wkjbvuxcy20tfa2",
            "1rkm6gzvv1izjv6bl49xfezey",
            "54f38wcns10dy8fgjoqvr4qhq",
            "78507vps26hk5pt0o5ognwi0g",
            "7cabi7byfosy229jxo2v6k7ig",
            "7qgw19gs6o1qgzro6vxbz6x47",
            "7rwdt7vcuamw163zh2nawowhx",
            "8yxptsa95v8m5ix1zmnadd4q2",
            "9ch3lky4z93wpq0nr30mlp0do",
            "ae752lw2nxmap2m7cr6j3pygu",
        ],
        named_records: &[
            PublishedRecord {
                identifier: "9706hq18za0bapf4n1bdyhxrs",
                name: "Secrets complexity requirements policies",
                description: Some(
                    "Define and technically enforce a specific password and secret strength \
                     equivalent to the security level of the environment for which access is \
                     provided. Disallow commonly used passwords and secrets and enforce \
                     length and complexity, such as using a combination of uppercase \
                     letters, lowercase letters, numbers, and special characters.",
                ),
            },
            PublishedRecord {
                identifier: "8vtkbmh266wkjbvuxcy20tfa2",
                name: "Risk-based authentication",
                description: Some(
                    "Dynamically adjust the level of authentication required based on data \
                     sensitivity and the risk associated with a particular access request or \
                     user activity.",
                ),
            },
            PublishedRecord {
                identifier: "1rkm6gzvv1izjv6bl49xfezey",
                name: "Non-privileged account permissions and management",
                description: Some(
                    "Manage and control non-privileged access and permissions to systems, \
                     applications, and data to authorized personnel, based on their job \
                     functions and responsibilities. Maintain an updated list of all users \
                     and accounts.",
                ),
            },
            PublishedRecord {
                identifier: "7cabi7byfosy229jxo2v6k7ig",
                name: "Segregation of duties (SoD)",
                description: Some(
                    "Enforce segregation of duties to prevent a single user from performing \
                     conflicting or incompatible duties.",
                ),
            },
            PublishedRecord {
                identifier: "8yxptsa95v8m5ix1zmnadd4q2",
                name: "Administrative account password management",
                description: Some(
                    "Implement processes to manage, store, and rotate passwords and secrets \
                     for privileged accounts, like breakglass or root, to enforce user \
                     attribution. Automate password rotation where possible per defined \
                     policies to prevent sharing between users.",
                ),
            },
            PublishedRecord {
                identifier: "7rwdt7vcuamw163zh2nawowhx",
                name: "Privileged account permissions and management",
                description: Some(
                    "Manage and control privileged access and permissions to systems, \
                     applications, and data to authorized personnel, based on their job \
                     functions and responsibilities. Maintain an updated list of all \
                     privileged users and accounts.",
                ),
            },
            PublishedRecord {
                identifier: "7qgw19gs6o1qgzro6vxbz6x47",
                name: "Secrets expiration and rotation policies",
                description: Some(
                    "Define and technically enforce password and secret expiration, reuse, \
                     and first-time use policies. Require users to change their passwords \
                     within a specifically defined timeframe or immediately after first-time \
                     use, and disallows reuse of a specified number of previous passwords.",
                ),
            },
            // The three records of this set whose published wording the recording settles
            // beyond the seven above: a page that keys any of them to a neighbouring
            // record's row, or clips a paragraph to its opening clause, re-publishes control
            // text the library never published under that ARN.
            PublishedRecord {
                identifier: "9ch3lky4z93wpq0nr30mlp0do",
                name: "Multi-factor authentication (MFA)",
                description: Some(
                    "Require multi-factor authentication for user identity verification \
                     using multiple evidence types: something they know (password), have \
                     (token/smartcard), or are (biometrics). Use to layer defense between \
                     networks, systems, or applications.",
                ),
            },
            PublishedRecord {
                identifier: "78507vps26hk5pt0o5ognwi0g",
                name: "Secrets generation and vaulting",
                description: Some(
                    "Define and implement unique password and secret generation processes, \
                     and implement vaulting mechanisms for secure storage and retrieval.",
                ),
            },
            PublishedRecord {
                identifier: "54f38wcns10dy8fgjoqvr4qhq",
                name: "Access control segmentation",
                description: Some(
                    "Restrict access to data and resources by applying identity and access \
                     management controls to further segment environments based on user \
                     identity, device type, or other identity and authentication criteria.",
                ),
            },
            // The one record of this set the recording names without quoting its paragraph
            // in full, so only its published name is read back here.
            PublishedRecord {
                identifier: "ae752lw2nxmap2m7cr6j3pygu",
                name: "Secure session management",
                description: None,
            },
        ],
    },
    // The identity-governance objective of the same domain: five published identifiers,
    // every one of them named and quoted by the recorded page that carries the set.
    PublishedSet {
        objective_identifier: "9ucn0zcov6v75qgybs43bqlb8",
        objective_name: "Identity governance and administration (IGA)",
        published_identifiers: &[
            "7cxtmfjcqbt9mnab6rtvbk6cw",
            "eu2s4xn412uoa702trgzc1r4w",
            "3ewm1v3v8alvsjq59enbaubpd",
            "3qh8ua1f3crgbqq5o5oacp183",
            "4szpn1bel7rlb23itzc3twr04",
        ],
        named_records: &[
            PublishedRecord {
                identifier: "7cxtmfjcqbt9mnab6rtvbk6cw",
                name: "User and system access reviews, audits, and inactive accounts",
                description: Some(
                    "Perform periodic reviews and verification of user, system, and \
                     application accounts, and their access entitlements to ensure access \
                     remains appropriate for the function being performed. Address any \
                     inappropriate access or inactive accounts that have exceeded the \
                     defined threshold.",
                ),
            },
            PublishedRecord {
                identifier: "eu2s4xn412uoa702trgzc1r4w",
                name: "Role mining and entitlement analysis",
                description: Some(
                    "Identify, document and periodically affirm roles and entitlements \
                     within an organization. This information will be used to support \
                     role-based access control (RBAC) policies.",
                ),
            },
            PublishedRecord {
                identifier: "3ewm1v3v8alvsjq59enbaubpd",
                name: "Access request and approval workflows",
                description: Some(
                    "Require and enable mechanisms that allow users to request access to \
                     resources or information to ensure that access requests are properly \
                     logged, reviewed, and approved.",
                ),
            },
            // The two remaining records of this set: one with the longest published
            // paragraph in the suite — four sentences, a length a clipped paragraph is
            // visible at — and one the page keys to the identifier beside it.
            PublishedRecord {
                identifier: "3qh8ua1f3crgbqq5o5oacp183",
                name: "Access control policies and permissions management",
                description: Some(
                    "Implement and manage centralized access control systems for managing \
                     user and system-level access policies and permissions to \
                     infrastructure, systems, applications, and data. Configure settings, \
                     behaviors, and privileges for users and computers, including remote \
                     user access settings and user account lockout policies based on an \
                     organization defined number of failed logon attempts. Permissions \
                     should be set to deny-all by default unless explicitly allowed ensuring \
                     least privilege is enforced. Document, implement and enforce strong \
                     user and system-level access and entitlement policies using technical \
                     automations and workflows where feasible.",
                ),
            },
            PublishedRecord {
                identifier: "4szpn1bel7rlb23itzc3twr04",
                name: "System-level account interactive logon",
                description: Some(
                    "Implement policies allowing interactive login for system and \
                     application accounts only by exception with business justification. \
                     Enforce limited usage times, user attribution controls, and management \
                     approval. Prevent hard-coded passwords or secrets in code, scripts, and \
                     configurations.",
                ),
            },
        ],
    },
    // The incident-response-planning objective of the incident management domain: two
    // published identifiers, the record under each of them named and quoted by the recorded
    // page.
    PublishedSet {
        objective_identifier: "asbzma1bnognuxjbc67dbbbxb",
        objective_name: "Incident response planning",
        published_identifiers: &["e2xifa36cto8h9fqplre8f531", "e5fr27p85axx3uaywzsi3bpcx"],
        named_records: &[
            PublishedRecord {
                identifier: "e2xifa36cto8h9fqplre8f531",
                name: "Incident response plans",
                description: Some(
                    "Develop, document, and maintain plans for responding to security \
                     incidents. This includes mechanisms to support and/or facilitate prompt \
                     forensic investigations in the event of a suspected or confirmed \
                     security incident. Define roles and responsibilities and train incident \
                     response personnel. Test and update incident response plans \
                     periodically.",
                ),
            },
            PublishedRecord {
                identifier: "e5fr27p85axx3uaywzsi3bpcx",
                name: "Incident response team",
                description: Some(
                    "Identify and assemble a team to respond to security incidents (Security \
                     Incident Response Team SIRT) that is available to respond to security \
                     alerts at all times.",
                ),
            },
        ],
    },
    // The containment objective of the incident management domain: two published
    // identifiers, the record under each of them named and quoted by the recorded page.
    PublishedSet {
        objective_identifier: "q5m8ag0ewo2q1gj2egt0oiw6",
        objective_name: "Incident containment and mitigation",
        published_identifiers: &["511q9ualrmwboau2nkgfa6i84", "ep7zosvj6gg2vuascya563pts"],
        named_records: &[
            PublishedRecord {
                identifier: "511q9ualrmwboau2nkgfa6i84",
                name: "Incident containment and response",
                description: Some(
                    "Define, document, and implement processes for responding to, and \
                     containing / limiting the impact of, security incidents such as \
                     automated responses, isolating affected systems, blocking network \
                     traffic, or disabling user accounts.",
                ),
            },
            PublishedRecord {
                identifier: "ep7zosvj6gg2vuascya563pts",
                name: "Root cause mitigation",
                description: Some(
                    "Define, document, and implement processes for determining and \
                     mitigating root causes of security incidents.",
                ),
            },
        ],
    },
    // The investigation objective of the incident management domain: four published
    // identifiers, every one of them named by the recorded page.
    PublishedSet {
        objective_identifier: "h9ksc6g04mhzx2ewthrtktco",
        objective_name: "Incident investigation and response",
        published_identifiers: &[
            "4wx2pl6xtkg0ughh18kg8tbyi",
            "8gmrhp0xmc5azuccgm97ghztz",
            "62rkueuxm8sp2x7q91ipkft6a",
            "2bszf09njsuc63yca8q0adybi",
        ],
        named_records: &[
            PublishedRecord {
                identifier: "4wx2pl6xtkg0ughh18kg8tbyi",
                name: "Evidence analysis",
                description: Some(
                    "Define, document, and implement techniques for analysis of systems, \
                     devices, and evidence collected during incident response activities to \
                     identify cause and scope of any security incident. This includes \
                     forensic analysis where applicable.",
                ),
            },
            PublishedRecord {
                identifier: "8gmrhp0xmc5azuccgm97ghztz",
                name: "Incident remediation measures",
                description: Some(
                    "Develop, document, and implement measures to remediate security \
                     incidents and prevent similar incidents from reoccurring.",
                ),
            },
            PublishedRecord {
                identifier: "62rkueuxm8sp2x7q91ipkft6a",
                name: "Evidence preservation procedures and chain of custody",
                description: Some(
                    "Develop, document, and implement procedures for identifying and \
                     preserving digital and physical evidence, and maintaining chain of \
                     custody during a security incident response activity.",
                ),
            },
            // The fourth record of this set, whose published paragraph runs past the
            // sentence that opens it.
            PublishedRecord {
                identifier: "2bszf09njsuc63yca8q0adybi",
                name: "Root cause analysis and interviews",
                description: Some(
                    "Conduct and document stakeholder interviews and analyze relevant \
                     evidence to identify and understand security incident root causes. \
                     Document all analysis and root cause findings and make available to \
                     relevant teams.",
                ),
            },
        ],
    },
    // The identity-management objective: five published identifiers, every one of them
    // named by the recorded page that carries the set.
    PublishedSet {
        objective_identifier: "8z4woj2af765fxhlxc1cn7u4y",
        objective_name: "Identity management",
        published_identifiers: &[
            "7vr7xm03nj4wqp8ihz1stt8qe",
            "dpxoc5djlpbcjf7ozson9va1c",
            "c7bwq3g3wz18ex8m2xqgr77lj",
            "4gywlbmv92f1ni0q3bs9xhmfp",
            "70b0wfs9xvqey2um7ev7ipm5i",
        ],
        named_records: &[
            PublishedRecord {
                identifier: "7vr7xm03nj4wqp8ihz1stt8qe",
                name: "User and system account provisioning and de-provisioning",
                description: Some(
                    "Implement procedures for creating and removing user and system accounts \
                     using identity management to enforce unique identities with minimum \
                     necessary entitlements for duties (least privilege). Enforce user \
                     attribution and accountability. Automate de-provisioning workflows \
                     where possible. Enforce identity re-use controls.",
                ),
            },
            PublishedRecord {
                identifier: "dpxoc5djlpbcjf7ozson9va1c",
                name: "Identity verification and proofing",
                description: Some(
                    "Verify the identity of users before establishing, creating, modifying, \
                     or resetting access credentials, including user identities/accounts, \
                     tokens, passwords, pins, etc.",
                ),
            },
            PublishedRecord {
                identifier: "c7bwq3g3wz18ex8m2xqgr77lj",
                name: "Temporary and just-in-time (JIT) access provisioning",
                description: Some(
                    "Grant temporary, minimally necessary access to resources only when \
                     explicitly requested and approved for each use. Automate the access \
                     request and approval process based on defined rules and policies where \
                     possible. Log all requests for access and user activity while in use.",
                ),
            },
            PublishedRecord {
                identifier: "4gywlbmv92f1ni0q3bs9xhmfp",
                name: "Role-based access control (RBAC)",
                description: Some(
                    "Restrict access to sensitive information and resources based on an \
                     individual's role within the organization.",
                ),
            },
            PublishedRecord {
                identifier: "70b0wfs9xvqey2um7ev7ipm5i",
                name: "Identity federation and single sign-on",
                description: Some(
                    "Enable users to access multiple applications and resources using a \
                     single set of login credentials using identify federation or single \
                     sign-on solutions.",
                ),
            },
        ],
    },
    // The de-identification objective of the data protection domain: three published
    // identifiers, every one of them named by the recorded page.
    PublishedSet {
        objective_identifier: "3azzgv15si1e2ccfnil9nev0p",
        objective_name: "Data anonymization, tokenization, masking, and redaction",
        published_identifiers: &[
            "y9o7z5n7c1ddywbqm32d7mdc",
            "asgdyk4huc2ld6cparhji9b9k",
            "7hlznelc19pgpar3vet4oikw2",
        ],
        named_records: &[
            PublishedRecord {
                identifier: "y9o7z5n7c1ddywbqm32d7mdc",
                name: "Data anonymization",
                description: Some(
                    "Enforce data sanitization techniques to render sensitive information \
                     useless by de-identifying it through anonymization and minimization \
                     strategies including generalization, suppression, and pseudonymization.",
                ),
            },
            PublishedRecord {
                identifier: "asgdyk4huc2ld6cparhji9b9k",
                name: "Tokenization",
                description: Some(
                    "Render sensitive data useless by enforcing the use of tokens to \
                     represent sensitive data.",
                ),
            },
            PublishedRecord {
                identifier: "7hlznelc19pgpar3vet4oikw2",
                name: "Masking techniques",
                description: Some(
                    "Render sensitive data useless by enforcing appropriate techniques for \
                     masking sensitive data, including when viewing or displayed on screen.",
                ),
            },
        ],
    },
    // The change-management objective of the secure development lifecycle domain: four
    // published identifiers, named by the recorded page that carries them.
    PublishedSet {
        objective_identifier: "14qj3s9axkdma059lhktc14dx",
        objective_name: "Change management",
        published_identifiers: &[
            "1nxqoydhsjdyboc4frsrrmev",
            "8xy67kb7kojr38ozqpmrm60d7",
            "2o50zyyv219ir9r7brjq0y37f",
            "bgzs5hpn3gsbmtvdzi7vuu7nb",
        ],
        named_records: &[
            PublishedRecord {
                identifier: "1nxqoydhsjdyboc4frsrrmev",
                name: "Change request and approval",
                description: None,
            },
            PublishedRecord {
                identifier: "8xy67kb7kojr38ozqpmrm60d7",
                name: "Change deployment and automation",
                description: None,
            },
            PublishedRecord {
                identifier: "2o50zyyv219ir9r7brjq0y37f",
                name: "Rollback and recovery procedures",
                description: None,
            },
            PublishedRecord {
                identifier: "bgzs5hpn3gsbmtvdzi7vuu7nb",
                name: "Change management processes",
                description: None,
            },
        ],
    },
];

/// The page sizes each walk is made with: the listing's own page, one record per page (so
/// the membership has to survive a resumed walk) and a size that splits a set unevenly.
const PAGE_SIZES: [Option<u32>; 3] = [None, Some(1), Some(2)];

/// The common controls `ListCommonControls` serves for one objective, at `page_size`.
async fn served_for(emulator: &Emulator, objective_arn: &str, page_size: Option<u32>) -> Vec<Value> {
    let body =
        format!(r#"{{"CommonControlFilter":{{"Objectives":[{{"Arn":"{objective_arn}"}}]}}}}"#);
    drain(emulator, "/common-controls", "CommonControls", page_size, &body).await
}

/// The record served under `arn`, or a panic naming the case.
fn served<'a>(records: &'a [Value], arn: &str, case: &str) -> &'a Value {
    records
        .iter()
        .find(|record| at_path(record, &["Arn"]) == Some(arn))
        .unwrap_or_else(|| {
            let arns: BTreeSet<&str> = records
                .iter()
                .filter_map(|record| at_path(record, &["Arn"]))
                .collect();
            panic!("case {case}: the page must carry {arn}, got {arns:?}")
        })
}

/// A member of a served record, as a string, or a panic naming the case.
fn member<'a>(record: &'a Value, path: &[&str], case: &str) -> &'a str {
    at_path(record, path)
        .unwrap_or_else(|| panic!("case {case}: {path:?} is missing or not a string in {record:?}"))
}

/// A page narrowed to an objective carries only common controls the library publishes under
/// that objective — never a record served under an identifier this emulator derived.
#[tokio::test]
async fn an_objectives_page_carries_only_its_published_identifiers() {
    let emulator = Emulator::new();

    for row in PUBLISHED_SETS {
        let objective_arn = catalog_kind_arn(OBJECTIVE, row.objective_identifier);
        let published: BTreeSet<String> = row
            .published_identifiers
            .iter()
            .map(|identifier| catalog_kind_arn(COMMON_CONTROL, identifier))
            .collect();

        for page_size in PAGE_SIZES {
            let case = format!(
                "objective {} ({}) maxResults={page_size:?}",
                row.objective_identifier, row.objective_name
            );
            let records = served_for(&emulator, &objective_arn, page_size).await;
            assert!(
                !records.is_empty(),
                "case {case}: the objective's published common controls must be served"
            );

            let unpublished: Vec<&str> = records
                .iter()
                .filter_map(|record| at_path(record, &["Arn"]))
                .filter(|arn| !published.contains(*arn))
                .collect();
            assert!(
                unpublished.is_empty(),
                "case {case}: every record served must carry one of the {} identifiers the \
                 library publishes under this objective, got {unpublished:?} outside them",
                published.len()
            );
        }
    }
}

/// A page narrowed to an objective carries EVERY common control the library publishes under
/// it: the published set is the membership, so a published record left out of the page is a
/// control a client enumerating the objective never sees and a catalog diff reports as
/// removed on every poll.
#[tokio::test]
async fn an_objectives_page_carries_every_published_identifier() {
    let emulator = Emulator::new();

    for row in PUBLISHED_SETS {
        let objective_arn = catalog_kind_arn(OBJECTIVE, row.objective_identifier);
        let published: BTreeSet<String> = row
            .published_identifiers
            .iter()
            .map(|identifier| catalog_kind_arn(COMMON_CONTROL, identifier))
            .collect();

        for page_size in PAGE_SIZES {
            let case = format!(
                "objective {} ({}) maxResults={page_size:?}",
                row.objective_identifier, row.objective_name
            );
            let served: BTreeSet<String> = served_for(&emulator, &objective_arn, page_size)
                .await
                .iter()
                .filter_map(|record| at_path(record, &["Arn"]).map(str::to_string))
                .collect();
            let missing: Vec<&String> = published.difference(&served).collect();
            assert!(
                missing.is_empty(),
                "case {case}: expected every one of the {} published identifiers on the \
                 page, got {missing:?} missing from {served:?}",
                published.len()
            );
        }
    }
}

/// Every record whose published identity is known is served under its own identifier, with
/// the library's own name — and its paragraph where the recording quotes it in full — and
/// reports the objective the library publishes it under.
#[tokio::test]
async fn every_named_record_is_served_under_its_published_identifier() {
    let emulator = Emulator::new();

    for row in PUBLISHED_SETS {
        let objective_arn = catalog_kind_arn(OBJECTIVE, row.objective_identifier);

        for page_size in PAGE_SIZES {
            let records = served_for(&emulator, &objective_arn, page_size).await;

            for record in row.named_records {
                let arn = catalog_kind_arn(COMMON_CONTROL, record.identifier);
                let case = format!(
                    "common control {} under objective {} maxResults={page_size:?}",
                    record.identifier, row.objective_identifier
                );
                let served = served(&records, &arn, &case);

                assert_eq!(
                    member(served, &["Name"], &case),
                    record.name,
                    "case {case}: expected the published name {:?}, got {:?}",
                    record.name,
                    served["Name"]
                );
                if let Some(description) = record.description {
                    assert_eq!(
                        member(served, &["Description"], &case),
                        description,
                        "case {case}: expected the published paragraph {description:?}, got \
                         {:?}",
                        served["Description"]
                    );
                }
                assert_eq!(
                    member(served, &["Objective", "Arn"], &case),
                    objective_arn,
                    "case {case}: expected the objective it was filtered by, got {:?}",
                    served["Objective"]
                );
                assert_eq!(
                    member(served, &["Objective", "Name"], &case),
                    row.objective_name,
                    "case {case}: expected the objective's published name {:?}, got {:?}",
                    row.objective_name,
                    served["Objective"]
                );
            }
        }
    }
}

/// A published record is served under the identifier the library publishes it for and under
/// no other common-control ARN, in the unfiltered listing as well as the filtered one.
///
/// The other direction of the same rule: a record re-used under a second identifier, or a
/// published name carried by a neighbouring record, is invisible to a per-ARN lookup but
/// hands a client that joins its own records on the text two entries where the library
/// publishes one.
#[tokio::test]
async fn a_published_name_is_served_under_its_own_arn_only() {
    let emulator = Emulator::new();
    let whole = drain(&emulator, "/common-controls", "CommonControls", None, "{}").await;

    for row in PUBLISHED_SETS {
        for record in row.named_records {
            let case = format!("common control {}", record.identifier);
            let published = catalog_kind_arn(COMMON_CONTROL, record.identifier);
            let carrying: Vec<&str> = whole
                .iter()
                .filter(|served| at_path(served, &["Name"]) == Some(record.name))
                .filter_map(|served| at_path(served, &["Arn"]))
                .collect();
            assert_eq!(
                carrying,
                vec![published.as_str()],
                "case {case}: the published name {:?} must be served under {published} and \
                 nothing else, got {carrying:?}",
                record.name
            );
        }
    }
}
