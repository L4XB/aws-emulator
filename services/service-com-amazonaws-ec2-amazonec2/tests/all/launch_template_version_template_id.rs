// SPDX-License-Identifier: CC0-1.0

//! `CreateLaunchTemplateVersion` answers with the id of the template it versioned, driven over
//! the wire the service speaks (`ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness).
//!
//! THE RULE: `LaunchTemplateVersion$LaunchTemplateId` is "The ID of the launch template"
//! (`smithy_query(query="doc",shape="LaunchTemplateVersion",member="LaunchTemplateId")`), and a
//! version is created ON a template the request names — by `LaunchTemplateId` or by
//! `LaunchTemplateName` — so the id the response carries is the STORED id of that template and
//! never a newly minted one. It is the id a client then chains on, so every later read of the
//! version reports the same id, and the template's own reads report the version under it.
//!
//! The rows differ along what the rule generalises over: which key the request names the
//! template by, how many versions have been added to it, and whether the new version inherits
//! from a source version — none of which changes the template a version belongs to.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::call;
use super::wire::document;

/// The Region every call here is signed for. A launch template carries no Region member, so the
/// Region only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// The AMI the templates here name, so each version carries launch parameters of its own.
const TEMPLATE_AMI: &str = "ami-00000000000000011";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `LaunchTemplateData.<member>` parameter.
fn data(member: &str, value: impl Into<String>) -> (String, String) {
    p(&format!("LaunchTemplateData.{member}"), value)
}

/// One call that must succeed, as its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Every `<name>` element anywhere in `body`, read through the XML parser rather than off the
/// text, so a member is never read out of a shape that merely shares its name.
fn every(case: &str, body: &str, name: &str) -> Vec<String> {
    document(case, body)
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == name)
        .map(|node| node.text().unwrap_or_default().to_string())
        .collect()
}

/// The one value of `name` in `body`, or a panic naming the case.
fn one(case: &str, body: &str, name: &str) -> String {
    let found = every(case, body, name);
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one <{name}>, got {found:?} in {body}"
    );
    found.into_iter().next().expect("one value")
}

/// How a request names the launch template it versions: by the id the create minted, or by the
/// name it was created under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Names {
    Id,
    Name,
}

/// One row of the table: the case, how the request names the template, how many versions are
/// added before the one under test, and whether the new version inherits from version 1.
struct Row {
    case: &'static str,
    names: Names,
    earlier_versions: usize,
    inherits: bool,
}

/// The rows: each key the template can be named by, a template with several versions already on
/// it, and a version that inherits its parameters from an earlier one.
const ROWS: [Row; 4] = [
    Row {
        case: "named by its id",
        names: Names::Id,
        earlier_versions: 0,
        inherits: false,
    },
    Row {
        case: "named by its name",
        names: Names::Name,
        earlier_versions: 0,
        inherits: false,
    },
    Row {
        case: "named by its id, with two versions already added",
        names: Names::Id,
        earlier_versions: 2,
        inherits: false,
    },
    Row {
        case: "named by its name, inheriting from the first version",
        names: Names::Name,
        earlier_versions: 1,
        inherits: true,
    },
];

/// Rule: the `launchTemplateId` a new version reports is the id of the template the request
/// named, so a client that chains on it addresses the template it created — and reading the
/// version back reports that same id.
#[tokio::test]
async fn a_new_version_reports_the_id_of_the_template_it_was_created_on() {
    let (router, _engine) = super::ec2_query::emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // A name of this row's own, so no two rows share a template.
        let name = format!("sim2real-probe-lt-{index}");
        let created = ok(
            &router,
            case,
            "CreateLaunchTemplate",
            &[
                p("LaunchTemplateName", name.clone()),
                data("ImageId", TEMPLATE_AMI),
            ],
        )
        .await;
        let template_id = one(case, &created, "launchTemplateId");

        let key = match row.names {
            Names::Id => p("LaunchTemplateId", template_id.clone()),
            Names::Name => p("LaunchTemplateName", name.clone()),
        };
        for earlier in 0..row.earlier_versions {
            let body = ok(
                &router,
                case,
                "CreateLaunchTemplateVersion",
                &[key.clone(), data("ImageId", TEMPLATE_AMI)],
            )
            .await;
            let reported = one(case, &body, "launchTemplateId");
            assert_eq!(
                reported, template_id,
                "case {case:?}: version {} reports the id of the template it was created on, \
                 got {reported:?}",
                earlier + 2
            );
        }

        let mut params = vec![key.clone(), data("InstanceType", "m7i.large")];
        if row.inherits {
            params.push(p("SourceVersion", "1"));
        }
        let body = ok(&router, case, "CreateLaunchTemplateVersion", &params).await;
        let reported = one(case, &body, "launchTemplateId");
        assert_eq!(
            reported, template_id,
            "case {case:?}: expected the stored id {template_id:?}, got {reported:?}"
        );
        let version_number = one(case, &body, "versionNumber");

        // The id the version reports resolves to the template the client created: the version
        // reads back under it, with the same id and the same version number.
        let described = ok(
            &router,
            case,
            "DescribeLaunchTemplateVersions",
            &[
                p("LaunchTemplateId", reported.clone()),
                p("LaunchTemplateVersion.1", version_number.clone()),
            ],
        )
        .await;
        let read_back = one(case, &described, "launchTemplateId");
        assert_eq!(
            read_back, template_id,
            "case {case:?}: the version reads back under the template's own id, got \
             {read_back:?}"
        );
        assert_eq!(
            one(case, &described, "versionNumber"),
            version_number,
            "case {case:?}: expected version {version_number} read back, got {described}"
        );
        // And the template itself reports that version as its latest, so the id and the version
        // the create answered name one resource of this account.
        let templates = ok(
            &router,
            case,
            "DescribeLaunchTemplates",
            &[p("LaunchTemplateId.1", template_id.clone())],
        )
        .await;
        assert_eq!(
            one(case, &templates, "latestVersionNumber"),
            version_number,
            "case {case:?}: expected the template's latest version {version_number}, got \
             {templates}"
        );
    }
}
