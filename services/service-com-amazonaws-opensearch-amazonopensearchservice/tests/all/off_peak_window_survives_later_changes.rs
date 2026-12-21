// SPDX-License-Identifier: CC0-1.0

//! The off-peak maintenance window a domain holds, as every projection reports it AFTER the
//! domain's configuration has been changed again.
//!
//! RULE: the off-peak window is per-domain state — `OffPeakWindow` is "a custom 10-hour,
//! low-traffic window during which OpenSearch Service can perform mandatory configuration
//! changes on the domain" and `OffPeakWindow$WindowStartTime` "the desired start time"
//! (`smithy_query(query="doc",shape="com.amazonaws.opensearch#OffPeakWindow")`), carried as a
//! time of the UTC day by `WindowStartTime` (`Hours` `@range(min: 0, max: 23)`, `Minutes`
//! `@range(min: 0, max: 59)`, both required,
//! `smithy_query(query="shape",shape="com.amazonaws.opensearch#WindowStartTime")`). So the
//! window every projection of a domain reports is the one THAT domain holds, whoever last
//! wrote it, and a configuration change that names another option restates it unchanged
//! rather than re-deriving it.
//!
//! [`crate::provisioned_domain_configuration_reads`] holds that rule for the window a
//! domain's CREATE named or the service assigned it; this suite holds the other writer — a
//! window an `UpdateDomainConfig` moved — across the three projections a client reads a
//! changed domain through: the batch read (`DescribeDomains`), the answer to a further
//! `UpdateDomainConfig` that names a different option, and the authoritative config read
//! (`DescribeDomainConfig`).
//!
//! The rows differ along the window each domain is moved to — the published bounds of the
//! hours a day has, a window on the half hour, one on the hour — and one row is a control
//! whose window is never moved at all, so every row's domain lives in the SAME emulator
//! holding a DIFFERENT window: a projection serving one hour to all of them fails every row
//! but one.
//!
//! The harness, the settle poll and the batch read come from [`crate::domain_lifecycle`] and
//! [`crate::domain_batch_describe`]; this suite adds no second copy of either.

use serde_json::{json, Value};

use crate::domain_batch_describe::describe_domains;
use crate::domain_lifecycle::{settled_domain, Emulator};

/// A `TLSSecurityPolicy` other than the one a domain comes up with, so the unrelated change
/// each row makes is a real change to a DIFFERENT option
/// (`smithy_query(query="shape",shape="com.amazonaws.opensearch#TLSSecurityPolicy")`).
const UNRELATED_TLS_POLICY: &str = "Policy-Min-TLS-1-2-PFS-2023-10";

/// One domain: the name a failure reports the case by, the domain it mints, the window its
/// create named, the window a later update moves it to (`None` for the control row), and the
/// window every projection has to report once the dust has settled.
struct Row {
    case: &'static str,
    domain: &'static str,
    created_with: (i64, i64),
    moved_to: Option<(i64, i64)>,
    expected: (i64, i64),
}

/// The rows, differing along the window the domain ends up holding.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a window an update moved to the first minute of the day",
            domain: "moved-window-low",
            created_with: (6, 0),
            moved_to: Some((0, 0)),
            expected: (0, 0),
        },
        Row {
            case: "a window an update moved to the last minute of the day",
            domain: "moved-window-high",
            created_with: (6, 0),
            moved_to: Some((23, 59)),
            expected: (23, 59),
        },
        Row {
            case: "a window an update moved onto the half hour",
            domain: "moved-window-half",
            created_with: (0, 0),
            moved_to: Some((17, 30)),
            expected: (17, 30),
        },
        Row {
            case: "a window an update moved onto the hour",
            domain: "moved-window-hour",
            created_with: (23, 59),
            moved_to: Some((6, 0)),
            expected: (6, 0),
        },
        Row {
            case: "a window no update ever moved",
            domain: "kept-window",
            created_with: (9, 15),
            moved_to: None,
            expected: (9, 15),
        },
    ]
}

/// The `OffPeakWindowOptions` container a request carries for the window starting at `start`.
fn asked_for(start: (i64, i64)) -> Value {
    json!({
        "Enabled": true,
        "OffPeakWindow": {
            "WindowStartTime": { "Hours": start.0, "Minutes": start.1 },
        },
    })
}

/// The window start a `DomainStatus`-shaped `OffPeakWindowOptions` container reports, as
/// `(Hours, Minutes)` — `None` for a container that reports no start time at all.
fn window_start(options: &Value) -> Option<(i64, i64)> {
    let start = &options["OffPeakWindow"]["WindowStartTime"];
    Some((start["Hours"].as_i64()?, start["Minutes"].as_i64()?))
}

/// Hold one reader's `OffPeakWindowOptions` container against the row.
fn assert_window(row: &Row, reader: &str, options: &Value) {
    let case = row.case;
    let reported = window_start(options);
    assert_eq!(
        reported,
        Some(row.expected),
        "case {case:?} ({reader}, {}): expected the window the domain holds {:?}, got \
         {reported:?} from {options:?}",
        row.domain,
        row.expected
    );
}

/// The `DomainStatus` the batch read answered for `domain`.
fn status_of(list: &Value, domain: &str, case: &str) -> Value {
    list.as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a DomainStatusList, got {list:?}"))
        .iter()
        .find(|status| status["DomainName"].as_str() == Some(domain))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected DescribeDomains to answer for {domain:?}, got {list:?}")
        })
        .clone()
}

/// RULE: a window an update moved is the window every later projection of that domain
/// reports — the batch read, the answer to a further change of another option, and the
/// config read — while the domains beside it keep their own.
#[tokio::test]
async fn a_window_an_update_moved_is_reported_by_every_later_projection() {
    let emulator = Emulator::new();
    let rows = rows();
    let names: Vec<&str> = rows.iter().map(|row| row.domain).collect();

    // Every domain is created before any is waited on, so the provisioning spans the service
    // owes them run together rather than one after another.
    for row in &rows {
        let answer = emulator
            .create(json!({
                "DomainName": row.domain,
                "OffPeakWindowOptions": asked_for(row.created_with),
            }))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, answer.status, answer.body
        );
    }
    for row in &rows {
        settled_domain(&emulator, row.domain).await;
    }

    // The write under test: the window each row moves to.
    for row in &rows {
        let Some(moved_to) = row.moved_to else {
            continue;
        };
        let answer = emulator
            .update_config(
                row.domain,
                json!({ "OffPeakWindowOptions": asked_for(moved_to) }),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected 200 from the UpdateDomainConfig that moves the window, got {} \
             with {:?}",
            row.case, answer.status, answer.body
        );
        assert_window(
            row,
            "UpdateDomainConfig that moves the window",
            &answer.body["DomainConfig"]["OffPeakWindowOptions"]["Options"],
        );
    }
    for row in &rows {
        settled_domain(&emulator, row.domain).await;
    }

    // Projection 1: the batch read over every domain at once, so each one's own window is
    // read beside the others'.
    let listed = describe_domains(&emulator, &names).await;
    assert_eq!(
        listed.status, 200,
        "case the batch read: expected 200 from DescribeDomains, got {} with {:?}",
        listed.status, listed.body
    );
    for row in &rows {
        let status = status_of(&listed.body["DomainStatusList"], row.domain, row.case);
        assert_window(row, "DescribeDomains", &status["OffPeakWindowOptions"]);
    }

    // Projection 2: the answer to a change of a DIFFERENT option, which restates the window
    // the domain holds rather than re-deriving it.
    for row in &rows {
        let answer = emulator
            .update_config(
                row.domain,
                json!({ "DomainEndpointOptions": { "TLSSecurityPolicy": UNRELATED_TLS_POLICY } }),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected 200 from the UpdateDomainConfig that changes another option, \
             got {} with {:?}",
            row.case, answer.status, answer.body
        );
        let config = &answer.body["DomainConfig"];
        assert_eq!(
            config["DomainEndpointOptions"]["Options"]["TLSSecurityPolicy"].as_str(),
            Some(UNRELATED_TLS_POLICY),
            "case {:?}: expected the unrelated change to have been applied, got {:?}",
            row.case,
            config["DomainEndpointOptions"]
        );
        assert_window(
            row,
            "UpdateDomainConfig naming another option",
            &config["OffPeakWindowOptions"]["Options"],
        );
    }
    for row in &rows {
        settled_domain(&emulator, row.domain).await;
    }

    // Projection 3: the authoritative config read, and the batch read once more — the window
    // the domain holds outlives the change made beside it.
    let listed = describe_domains(&emulator, &names).await;
    assert_eq!(
        listed.status, 200,
        "case the batch read after the unrelated change: expected 200 from DescribeDomains, got \
         {} with {:?}",
        listed.status, listed.body
    );
    for row in &rows {
        let answer = emulator.describe_config(row.domain).await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected 200 from DescribeDomainConfig, got {} with {:?}",
            row.case, answer.status, answer.body
        );
        assert_window(
            row,
            "DescribeDomainConfig",
            &answer.body["DomainConfig"]["OffPeakWindowOptions"]["Options"],
        );
        let status = status_of(&listed.body["DomainStatusList"], row.domain, row.case);
        assert_window(
            row,
            "DescribeDomains after the unrelated change",
            &status["OffPeakWindowOptions"],
        );
    }
}
