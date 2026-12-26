// SPDX-License-Identifier: CC0-1.0

//! The TEXT a published Windows update carries, end to end through
//! `DescribeAvailablePatches`.
//!
//! RULE under test: **each record of the published patch catalogue reports the text its OWN
//! vendor article publishes — "the description of the patch" (`Patch$Description`) is that
//! article's prose and "the URL where more information can be obtained about the patch"
//! (`Patch$ContentUrl`) is that article's address, built from the record's own
//! `Patch$KbNumber` — so two records of one catalogue read carry different prose where their
//! articles do, rather than one text shared by every record of a classification.**
//!
//! The vendor publishes its standard prose in more than one wording, and which one a record
//! carries is that record's own published datum: the security prose closing on the ITEM and
//! the computer, the same prose closing on the UPDATE and the system, the issue-fix prose and
//! the service-pack prose are all published, so a client that renders or logs a patch shows
//! the text of the patch rather than of its class.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router, and the catalogue is read with `all/available_patches.rs`'s
//! helpers. Nothing reaches into the state struct.
//!
//! The rows differ along what the rule generalises over: each published wording, articles of
//! four product lines and release years a decade apart, an article published for several
//! products at once, and articles no recorded read named. That every record of the catalogue
//! addresses the article of its own Knowledge Base id is already asserted over the whole
//! catalogue by `all/published_reference_catalogs.rs`, so it is not re-asserted here.

use crate::available_patches::{all_patches, member, request};
use crate::parameter_store::router;

/// Where the article a Knowledge Base id names is published, written out here independently of
/// the service: `Patch$ContentUrl` addresses the article by the DIGITS of the record's own
/// `Patch$KbNumber`.
const KB_ARTICLE_URL: &str = "https://support.microsoft.com/en-us/kb/";

/// The filter key whose values name individual patches: "`PATCH_ID` Sample values: `KB123456`
/// | `KB4516046`" (`smithy_query(query="doc", shape="DescribeAvailablePatchesRequest",
/// member="Filters")`).
const PATCH_ID: &str = "PATCH_ID";

/// The vendor's security prose closing on the item and the computer.
const SECURITY_RESTART_COMPUTER: &str =
    "A security issue has been identified in a Microsoft software product that could affect \
     your system. You can help protect your system by installing this update from Microsoft. \
     For a complete listing of the issues that are included in this update, see the associated \
     Microsoft Knowledge Base article. After you install this item, you may have to restart \
     your computer.";

/// The same prose closing on the update and the system.
const SECURITY_RESTART_SYSTEM: &str =
    "A security issue has been identified in a Microsoft software product that could affect \
     your system. You can help protect your system by installing this update from Microsoft. \
     For a complete listing of the issues that are included in this update, see the associated \
     Microsoft Knowledge Base article. After you install this update, you may have to restart \
     your system.";

/// The prose of an update that fixes issues rather than closing a security one.
const RESOLVE_ISSUES: &str =
    "Install this update to resolve issues in Windows. For a complete listing of the issues \
     that are included in this update, see the associated Microsoft Knowledge Base article for \
     more information. After you install this item, you may have to restart your computer.";

/// The prose of a service pack, which rolls up what was published before it.
const SERVICE_PACK: &str =
    "This service pack is an important update that includes previously released security, \
     performance, and stability updates. For a complete listing of the issues that are \
     included in this update, see the associated Microsoft Knowledge Base article. After you \
     install this item, you may have to restart your computer.";

/// One row: the article a read names, and the prose every record published under it carries.
struct ArticleRow {
    case: &'static str,
    article: &'static str,
    description: &'static str,
}

/// The articles the published catalogue holds, one per wording it publishes.
///
/// Source: the published Windows catalogue this service serves
/// (`src/state/published_windows_updates.rs`), whose records carry the vendor's own article
/// ids, titles and prose.
const ARTICLE_ROWS: &[ArticleRow] = &[
    ArticleRow {
        case: "a cumulative security update of the newest server release",
        article: "KB5044030",
        description: SECURITY_RESTART_SYSTEM,
    },
    ArticleRow {
        case: "a security update published a decade earlier, for two products",
        article: "KB2032276",
        description: SECURITY_RESTART_COMPUTER,
    },
    ArticleRow {
        case: "an update published to fix issues rather than a security one",
        article: "KB5006364",
        description: RESOLVE_ISSUES,
    },
    ArticleRow {
        case: "a service pack, published for two products and three architectures",
        article: "KB976932",
        description: SERVICE_PACK,
    },
    ArticleRow {
        case: "a runtime update of a client release no recorded read named",
        article: "KB2999226",
        description: RESOLVE_ISSUES,
    },
    ArticleRow {
        case: "a security update published through a bulletin",
        article: "KB4012212",
        description: SECURITY_RESTART_COMPUTER,
    },
];

/// RULE: every record published under an article reports that article's own prose and that
/// article's own URL — so the two wordings of the vendor's security prose are both served,
/// each by the records whose article carries it.
#[tokio::test]
async fn every_published_record_reports_its_own_article_text() {
    let router = router();

    for row in ARTICLE_ROWS {
        let case = row.case;
        let patches = all_patches(&router, case, &request(&[(PATCH_ID, &[row.article])])).await;
        assert!(
            !patches.is_empty(),
            "case {case}: the catalogue publishes {}, so a read naming it reports its \
             records, got none",
            row.article
        );
        for patch in &patches {
            assert_eq!(
                member(patch, "KbNumber"),
                Some(row.article),
                "case {case}: a record selected by {} is published under it, got {patch}",
                row.article
            );
            assert_eq!(
                member(patch, "Description"),
                Some(row.description),
                "case {case}: expected the prose of {}, got {:?}",
                row.article,
                member(patch, "Description")
            );
            assert_eq!(
                member(patch, "ContentUrl"),
                Some(article_url(row.article).as_str()),
                "case {case}: expected the URL of {}, got {:?}",
                row.article,
                member(patch, "ContentUrl")
            );
        }
    }
}

/// RULE: the prose is a fact of the RECORD and not of its class — the catalogue serves more
/// than one wording of the vendor's security prose, so a read of the whole catalogue reports
/// records that differ in their description while sharing a classification.
#[tokio::test]
async fn one_classification_carries_more_than_one_published_wording() {
    let router = router();
    let case = "the two wordings of the security prose";

    let mut served: Vec<&'static str> = Vec::new();
    for (article, expected) in [
        ("KB5044030", SECURITY_RESTART_SYSTEM),
        ("KB2032276", SECURITY_RESTART_COMPUTER),
    ] {
        let patches = all_patches(&router, case, &request(&[(PATCH_ID, &[article])])).await;
        let reported: Vec<Option<&str>> = patches
            .iter()
            .map(|patch| member(patch, "Description"))
            .collect();
        assert!(
            reported.iter().all(|prose| *prose == Some(expected)),
            "case {case}: expected every record of {article} to carry its own prose, got \
             {reported:?}"
        );
        served.push(expected);
    }
    assert_ne!(
        served[0], served[1],
        "case {case}: expected the catalogue to publish two wordings, got one text twice"
    );
}

/// The address of the article `article` names: the published prefix and the id's digits.
fn article_url(article: &str) -> String {
    format!(
        "{KB_ARTICLE_URL}{}",
        article.strip_prefix("KB").unwrap_or(article)
    )
}
