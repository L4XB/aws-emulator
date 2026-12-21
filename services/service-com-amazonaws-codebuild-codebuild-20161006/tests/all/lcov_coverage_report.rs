// SPDX-License-Identifier: CC0-1.0

//! The code-coverage report a build mints from an LCOV TRACEFILE, driven end to end over the
//! wire the router serves.
//!
//! RULE under test: the `file-format` a buildspec's `reports` section declares is one of the
//! words the CodeBuild buildspec reference lists for that section, and `LCOVINFO` is one of
//! its CODE COVERAGE formats — so a build whose section declares it mints a report in the
//! declared group exactly as one declaring any other coverage format does: the group holds the
//! run, `Build$reportArns` names it, its `codeCoverageSummary` is what the tracefile's records
//! counted, and `DescribeCodeCoverages` reports one entry per source file those records named.
//!
//! The rows differ along what the rule generalises over: which dimensions a record states,
//! whether the counts come from the per-datum lines or from the record's own totals, and how
//! many source files the tracefile names.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{call, create_project, emulator, settled_build};
use super::report_group_lifecycle::create_report_group_body;

/// The `ReportType` of a group whose runs are code coverage reports, from the model's own
/// `ReportType` catalogue.
const TYPE_CODE_COVERAGE: &str = "CODE_COVERAGE";

/// The directory the build writes its tracefile into, so the section's `base-directory`
/// selects it from a subdirectory rather than from the tree's root.
const COVERAGE_DIRECTORY: &str = "coverage";

/// The tracefile's own name, which is the `.info` file `geninfo` writes.
const TRACEFILE: &str = "lcov.info";

/// Create the report group `name`, asserting it succeeded, and hand back its ARN.
async fn create_group(router: &MultiServiceRouter, name: &str) -> String {
    let body = create_report_group_body(
        name,
        TYPE_CODE_COVERAGE,
        json!({"exportConfigType": "NO_EXPORT"}),
        None,
    );
    let (status, response) = call(router, "CreateReportGroup", body).await;
    assert_eq!(
        status, 200,
        "CreateReportGroup {name:?}: expected 200, got {status} with {response}"
    );
    response["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// A buildspec whose build writes `tracefile` under [`COVERAGE_DIRECTORY`] and declares it as
/// the `LCOVINFO` raw data of `group`.
///
/// The file is written with `printf`, whose format string is what turns the `\n` separators
/// into the LINES a tracefile is read as.
fn buildspec(group: &str, tracefile: &str) -> String {
    let escaped = tracefile.replace('\n', "\\n");
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      \
         - \"mkdir -p {COVERAGE_DIRECTORY}\"\n      \
         - \"printf '{escaped}' > {COVERAGE_DIRECTORY}/{TRACEFILE}\"\n\
         reports:\n  \"{group}\":\n    files:\n      - \"{TRACEFILE}\"\n    \
         base-directory: {COVERAGE_DIRECTORY}\n    file-format: LCOVINFO\n"
    )
}

/// The report runs `group` holds, as `ListReportsForReportGroup` reports them.
async fn listed(router: &MultiServiceRouter, group: &str) -> Vec<String> {
    let (status, response) = call(
        router,
        "ListReportsForReportGroup",
        json!({"reportGroupArn": group}),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListReportsForReportGroup {group:?}: expected 200, got {status} with {response}"
    );
    response["reports"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|arn| arn.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The report `arn` as `BatchGetReports` reports it.
async fn read_report(router: &MultiServiceRouter, arn: &str) -> Value {
    let (status, response) = call(router, "BatchGetReports", json!({"reportArns": [arn]})).await;
    assert_eq!(
        status, 200,
        "BatchGetReports {arn:?}: expected 200, got {status} with {response}"
    );
    response["reports"][0].clone()
}

/// The per-file coverage `DescribeCodeCoverages` reports for `arn`.
async fn described(router: &MultiServiceRouter, arn: &str) -> Vec<Value> {
    let (status, response) = call(router, "DescribeCodeCoverages", json!({"reportArn": arn})).await;
    assert_eq!(
        status, 200,
        "DescribeCodeCoverages {arn:?}: expected 200, got {status} with {response}"
    );
    response["codeCoverages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// RULE: a build whose `reports` section declares `LCOVINFO` mints the group's run from the
/// tracefile its commands wrote, counting what that tracefile's records counted.
#[tokio::test]
async fn a_build_mints_the_coverage_report_its_lcov_tracefile_declares() {
    /// One row: the case, the tracefile the build writes, the `codeCoverageSummary` the run
    /// must carry, and the `(filePath, linesCovered, linesMissed)` entries a read of its files
    /// must report.
    type Row = (
        &'static str,
        &'static str,
        Value,
        Vec<(&'static str, i64, i64)>,
    );
    let rows: Vec<Row> = vec![
        (
            "one record counting its lines per datum",
            "TN:\nSF:src/app.js\nDA:1,4\nDA:2,0\nDA:3,1\nLF:3\nLH:2\nend_of_record\n",
            json!({
                "lineCoveragePercentage": 66.67,
                "linesCovered": 2,
                "linesMissed": 1,
            }),
            vec![("src/app.js", 2, 1)],
        ),
        (
            "one record counting lines and branches",
            "SF:src/router.js\nDA:1,1\nDA:2,1\nBRDA:1,0,0,2\nBRDA:1,0,1,-\n\
             end_of_record\n",
            json!({
                "lineCoveragePercentage": 100.0,
                "linesCovered": 2,
                "linesMissed": 0,
                "branchCoveragePercentage": 50.0,
                "branchesCovered": 1,
                "branchesMissed": 1,
            }),
            vec![("src/router.js", 2, 0)],
        ),
        (
            "a record stating only its own totals",
            "SF:src/totals.js\nLF:10\nLH:6\nend_of_record\n",
            json!({
                "lineCoveragePercentage": 60.0,
                "linesCovered": 6,
                "linesMissed": 4,
            }),
            vec![("src/totals.js", 6, 4)],
        ),
        (
            "two records, one per source file",
            "SF:src/a.js\nDA:1,1\nend_of_record\nSF:src/b.js\nDA:1,0\nDA:2,0\n\
             end_of_record\n",
            json!({
                "lineCoveragePercentage": 33.33,
                "linesCovered": 1,
                "linesMissed": 2,
            }),
            vec![("src/a.js", 1, 0), ("src/b.js", 0, 2)],
        ),
    ];

    for (index, (case, tracefile, summary, files)) in rows.iter().enumerate() {
        let router = emulator();
        let group = create_group(&router, &format!("lcov-group-{index:02}")).await;
        let project = format!("lcov-proj-{index:02}");
        create_project(
            &router,
            &project,
            json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec(&group, tracefile)}}),
        )
        .await;

        let build = settled_build(&router, &project, json!({})).await;
        assert_eq!(
            build["buildStatus"],
            json!("SUCCEEDED"),
            "case {case:?}: the build's own commands all exited zero, got {build}"
        );

        let arns = listed(&router, &group).await;
        assert_eq!(
            arns.len(),
            1,
            "case {case:?}: expected exactly one run in the declared group, got {arns:?}"
        );
        assert_eq!(
            build["reportArns"],
            json!(arns),
            "case {case:?}: the build must name the run it minted, got {build}"
        );

        let report = read_report(&router, &arns[0]).await;
        assert_eq!(
            report["type"],
            json!(TYPE_CODE_COVERAGE),
            "case {case:?}: the declared format decides the kind of report, got {report}"
        );
        assert_eq!(
            report["status"],
            json!("SUCCEEDED"),
            "case {case:?}: a coverage run that counted something succeeded, got {report}"
        );
        assert_eq!(
            report["codeCoverageSummary"], *summary,
            "case {case:?}: expected the summary {summary}, got {report}"
        );

        let described = described(&router, &arns[0]).await;
        let reported: Vec<(String, i64, i64)> = described
            .iter()
            .map(|entry| {
                (
                    entry["filePath"].as_str().unwrap_or_default().to_string(),
                    entry["linesCovered"].as_i64().unwrap_or_default(),
                    entry["linesMissed"].as_i64().unwrap_or_default(),
                )
            })
            .collect();
        let expected: Vec<(String, i64, i64)> = files
            .iter()
            .map(|&(path, covered, missed)| (path.to_string(), covered, missed))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected one entry per source file the tracefile named, \
             {expected:?}, got {described:?}"
        );
    }
}
