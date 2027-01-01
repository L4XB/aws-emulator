// SPDX-License-Identifier: CC0-1.0

//! A web ACL's CLIENT-APPLICATION integration, end to end over the wire: the
//! `AssociationConfig` a save carries and the `ApplicationIntegrationURL` a read reports.
//!
//! Two rules are asserted here.
//!
//! 1. A web ACL's `AssociationConfig` is state of the web ACL, so every setting a save
//!    carries in it is stored and answered back by `GetWebACL` — including
//!    `ChallengeJavascriptSdkInjection`, which asks WAF to inject the challenge JavaScript
//!    SDK into the responses of the resource types it names (recorded behaviour: the
//!    member is accepted by a save and echoed under
//!    `$.WebACL.AssociationConfig.ChallengeJavascriptSdkInjection` with the resource-type
//!    keys the save supplied; it is declared in this crate's own model from those recorded
//!    responses). A read-modify-write that hands back what it read must therefore keep the
//!    setting rather than strip it.
//! 2. `GetWebACLResponse$ApplicationIntegrationURL` is "the URL to use in SDK integrations
//!    with Amazon Web Services managed rule groups … This is only populated if you are
//!    using a rule group in your web ACL that integrates with your applications in this
//!    way" (`smithy_query(query="doc",shape="GetWebACLResponse",member="ApplicationIntegrationURL")`),
//!    so the read reports the account's integration URL for a web ACL that integrates with
//!    the application it protects — one that has WAF inject the SDK, or one whose rules run
//!    a managed rule group in a configuration that asks the application to run WAF's own
//!    client SDK ("your web ACL must also contain at least one of the following qualifying
//!    managed rule groups. WAF Bot Control qualifies only at the `TARGETED` inspection
//!    level, not at `COMMON`",
//!    `smithy_query(query="doc",shape="AssociationConfig",member="ChallengeJavascriptSdkInjection")`)
//!    — and leaves the member out for one that does not. The URL itself is this emulator's
//!    own address for the account's integration, which the sibling suite
//!    `crate::captcha_integration_endpoint` is the one reading of.
//!
//! Each rule is asserted over a TABLE spanning the class rather than the one request that
//! exposed it: the association rows differ in WHICH setting the configuration carries, in
//! whether it also carries `RequestBody`, in the empty injection map that names no resource
//! type at all, and in the web ACL's scope; the integration-URL rows are the WHOLE published
//! managed-rule-group catalogue, one row per group, so the groups no recorded request
//! mentions are covered beside the one it does.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::ops::types::INSPECTION_LEVEL_VALUES;
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    ManagedRuleGroupDescriptor, MANAGED_RULE_GROUP_CATALOGUE,
};

use crate::captcha_integration_endpoint::{asserted_published_form, captcha_form, sdk_form};
use crate::managed_rule_groups::{managed_statement, required_group_configs};
use crate::web_acl_lifecycle::{endpoint_region, visibility, Waf};

/// The `host[:port]` of this emulator's own the published integration labels stand in front of
/// for an emulator mounted in a test process and served on no port of its own: the host its
/// unserved base names (`smithy_server_runtime::UNSERVED_URL_BASE`), which is no address at all
/// and so carries no port. It is the address every call of the rows that use [`Waf::new`] is
/// answered at.
const UNSERVED_DOMAIN: &str = "emulator.invalid";

/// How many lowercase hex characters the account's integration id carries — the width the
/// recorded `ApplicationIntegrationURL` publishes it at, spelled out here independently of
/// the service's own constant.
const INTEGRATION_ID_LENGTH: usize = 12;

/// The base address the emulator of
/// [`a_web_acl_integration_url_is_the_accounts_integration_address`] is served at, which is
/// the address the URL it publishes is written over: the member names an integration this
/// emulator SERVES, so it is published over the address the read was answered at.
const SERVED_BASE: &str = "https://wafv2-integration.invalid";

/// The `host[:port]` of this emulator's own the published labels stand in front of for a call
/// answered at [`SERVED_BASE`]: a name an operator serves this emulator under is a zone of its
/// own, and that base names no port.
const SERVED_DOMAIN: &str = "wafv2-integration.invalid";

/// One `AssociationConfig` to save and read back.
struct AssociationRow {
    case: &'static str,
    scope: &'static str,
    /// The `AssociationConfig` the save carries, or `None` to leave the member out.
    association_config: Option<Value>,
    /// Whether the web ACL that carries it integrates with the application, and so whether
    /// the read must report the integration URL.
    integrates: bool,
}

/// The rows: no `AssociationConfig` at all, one carrying only `RequestBody`, the SDK
/// injection on its own and beside `RequestBody`.
///
/// An injection map that names NO resource type is not among them: the model bounds
/// `ChallengeJavascriptSdkInjection` at `length(min 1)`
/// (`smithy_query(query="shape",shape="ChallengeJavascriptSdkInjection")`), so a save
/// carrying one is refused rather than stored
/// ([`an_injection_map_naming_no_resource_type_is_refused`]). Neither is one keyed for any
/// other resource type, or written on a regional web ACL: "you can configure this setting
/// only for CloudFront distributions, using the `CLOUDFRONT` map key… the setting is not
/// available for regional resources"
/// (`smithy_query(query="doc",shape="AssociationConfig",member="ChallengeJavascriptSdkInjection")`),
/// which the sibling suite `crate::challenge_sdk_injection_qualifying_rule` is the reading
/// of.
///
/// The resource-type keys come from `AssociatedResourceType`
/// (`smithy_query(query="shape",shape="AssociatedResourceType")` → `CLOUDFRONT`,
/// `API_GATEWAY`, `COGNITO_USER_POOL`, `APP_RUNNER_SERVICE`, `VERIFIED_ACCESS_INSTANCE`,
/// `AGENTCORE_GATEWAY`), and the `RequestBody` limits from `SizeInspectionLimit`
/// (`smithy_query(query="shape",shape="SizeInspectionLimit")` → `KB_16`, `KB_32`, `KB_48`,
/// `KB_64`).
fn association_rows() -> Vec<AssociationRow> {
    vec![
        AssociationRow {
            case: "no AssociationConfig at all",
            scope: "REGIONAL",
            association_config: None,
            integrates: false,
        },
        AssociationRow {
            case: "an AssociationConfig carrying only RequestBody",
            scope: "REGIONAL",
            association_config: Some(json!({
                "RequestBody": { "API_GATEWAY": { "DefaultSizeInspectionLimit": "KB_48" } },
            })),
            integrates: false,
        },
        AssociationRow {
            case: "an AssociationConfig carrying only RequestBody, CLOUDFRONT scope",
            scope: "CLOUDFRONT",
            association_config: Some(json!({
                "RequestBody": { "CLOUDFRONT": { "DefaultSizeInspectionLimit": "KB_32" } },
            })),
            integrates: false,
        },
        AssociationRow {
            case: "SDK injection for the one resource type it may name",
            scope: "CLOUDFRONT",
            association_config: Some(json!({
                "ChallengeJavascriptSdkInjection": { "CLOUDFRONT": {} },
            })),
            integrates: true,
        },
        AssociationRow {
            case: "SDK injection beside a RequestBody limit",
            scope: "CLOUDFRONT",
            association_config: Some(json!({
                "ChallengeJavascriptSdkInjection": { "CLOUDFRONT": {} },
                "RequestBody": {
                    "CLOUDFRONT": { "DefaultSizeInspectionLimit": "KB_64" },
                },
            })),
            integrates: true,
        },
    ]
}

/// A `CreateWebACL` request for `name` in `scope`, carrying `association_config` and
/// `rules`.
fn create_request(
    name: &str,
    scope: &str,
    association_config: Option<&Value>,
    rules: Value,
) -> Value {
    let mut request = json!({
        "Name": name,
        "Scope": scope,
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": rules,
    });
    if let Some(association_config) = association_config {
        request["AssociationConfig"] = association_config.clone();
    }
    request
}

/// A rule that RUNS a rule group: such a rule carries `OverrideAction` rather than `Action`
/// ("you can only use this for rule statements that reference a rule group, like
/// `RuleGroupReferenceStatement` and `ManagedRuleGroupStatement`", `OverrideAction`'s own
/// doc).
fn managed_rule(name: &str, statement: Value) -> Value {
    json!({
        "Name": name,
        "Priority": 1,
        "Statement": statement,
        "OverrideAction": { "None": {} },
        "VisibilityConfig": visibility(name),
    })
}

/// The rule list that QUALIFIES a web ACL for challenge SDK injection: one rule running the
/// Bot Control managed rule group at `InspectionLevel` `TARGETED`, which the setting
/// requires of the web ACL that carries it
/// (`service_…::state::challenge_sdk_injection_refusal`).
pub(crate) fn targeted_bot_control_rules() -> Value {
    json!([managed_rule(
        "targeted-bot-control",
        json!({
            "ManagedRuleGroupStatement": {
                "VendorName": "AWS",
                "Name": "AWSManagedRulesBotControlRuleSet",
                "ManagedRuleGroupConfigs": [{
                    "AWSManagedRulesBotControlRuleSet": { "InspectionLevel": "TARGETED" }
                }],
            }
        })
    )])
}

/// The web ACL and its lock token, as `GetWebACL` answers them, together with the
/// `ApplicationIntegrationURL` it reported.
async fn get_web_acl(waf: &Waf, scope: &str, name: &str, id: &str) -> Value {
    waf.ok(
        "GetWebACL",
        json!({ "Name": name, "Scope": scope, "Id": id }),
    )
    .await
}

/// The integration id the URL `url` publishes, asserting the published form through the
/// sibling suite's own reading of it: WAF's integration host grammar for the endpoint Region of
/// `scope` over the address `domain` this emulator announced for the read, then the account's
/// integration id twice, which is the SDK form `GetWebACL` publishes.
fn asserted_integration_id(url: &str, scope: &str, domain: &str, case: &str) -> String {
    let id = asserted_published_form(url, &sdk_form(endpoint_region(scope), domain), case);
    assert_eq!(
        id.chars().count(),
        INTEGRATION_ID_LENGTH,
        "case {case:?}: the integration id must be {INTEGRATION_ID_LENGTH} characters wide, \
         got {id:?} in {url:?}"
    );
    id
}

/// An injection map that names no resource type is refused, and nothing is stored.
///
/// `ChallengeJavascriptSdkInjection` is bounded at `length(min 1)`
/// (`smithy_query(query="shape",shape="ChallengeJavascriptSdkInjection")`) and the member's
/// own doc states what an absent setting means instead — "if you omit this setting,
/// CloudFront does not insert the SDK" — so the empty map is a member-constraint failure,
/// refused in the request validator's own envelope before any web ACL is written.
#[tokio::test]
async fn an_injection_map_naming_no_resource_type_is_refused() {
    let case = "CreateWebACL with an injection map naming no resource type";
    let waf = Waf::new();
    let name = "empty-injection-acl";
    waf.refused(
        "CreateWebACL",
        create_request(
            name,
            "REGIONAL",
            Some(&json!({ "ChallengeJavascriptSdkInjection": {} })),
            json!([]),
        ),
        "ValidationException",
        case,
    )
    .await;
    let listed = waf
        .ok("ListWebACLs", json!({ "Scope": "REGIONAL" }))
        .await;
    assert_eq!(
        listed["WebACLs"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: a refused save must store no web ACL, got {listed}"
    );
}

/// Every `AssociationConfig` a save carries reads back exactly as it was saved, and the
/// integration URL is reported for a web ACL that has WAF inject the SDK and left out for
/// one that does not.
#[tokio::test]
async fn an_association_config_reads_back_as_it_was_saved() {
    for (index, row) in association_rows().into_iter().enumerate() {
        let waf = Waf::new();
        let name = format!("association-acl-{index}");
        let case = row.case;
        let created = waf
            .ok(
                "CreateWebACL",
                create_request(
                    &name,
                    row.scope,
                    row.association_config.as_ref(),
                    // A web ACL that has WAF inject the SDK has to carry the rule the
                    // setting requires, which is the same set of rows the integration URL
                    // is reported for.
                    if row.integrates {
                        targeted_bot_control_rules()
                    } else {
                        json!([])
                    },
                ),
            )
            .await;
        let id = created["Summary"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create must answer an Id, got {created}"))
            .to_string();

        let read = get_web_acl(&waf, row.scope, &name, &id).await;
        assert_eq!(
            read["WebACL"]["AssociationConfig"],
            row.association_config
                .clone()
                .unwrap_or(Value::Null),
            "case {case:?}: the AssociationConfig must read back as it was saved, got {read}"
        );
        assert_eq!(
            read["ApplicationIntegrationURL"].is_null(),
            !row.integrates,
            "case {case:?}: a web ACL that {} the application must {} an integration URL, \
             got {read}",
            if row.integrates {
                "integrates with"
            } else {
                "does not integrate with"
            },
            if row.integrates { "carry" } else { "carry no" },
        );
        if row.integrates {
            let url = read["ApplicationIntegrationURL"]
                .as_str()
                .unwrap_or_default();
            asserted_integration_id(url, row.scope, UNSERVED_DOMAIN, case);
        }
    }
}

/// A read-modify-write that hands back the `AssociationConfig` it read keeps every setting
/// in it, so the SDK-injection setting survives the cycle a reconciling client makes.
#[tokio::test]
async fn a_read_modify_write_keeps_the_sdk_injection_setting() {
    let case = "GetWebACL then UpdateWebACL with what was read";
    let waf = Waf::new();
    let name = "read-modify-write-acl";
    let scope = "CLOUDFRONT";
    let association_config = json!({
        "ChallengeJavascriptSdkInjection": { "CLOUDFRONT": {} },
    });
    let created = waf
        .ok(
            "CreateWebACL",
            create_request(
                name,
                scope,
                Some(&association_config),
                targeted_bot_control_rules(),
            ),
        )
        .await;
    let id = created["Summary"]["Id"].as_str().expect("Summary.Id").to_string();

    let read = get_web_acl(&waf, scope, name, &id).await;
    assert_eq!(
        read["WebACL"]["AssociationConfig"], association_config,
        "case {case:?}: the setting must be there to be handed back, got {read}"
    );

    // The write a client makes from what it read: the configuration it was answered,
    // unchanged, together with the lock token that read reported.
    let mut update = create_request(
        name,
        scope,
        Some(&read["WebACL"]["AssociationConfig"]),
        targeted_bot_control_rules(),
    );
    update["Id"] = json!(id);
    update["LockToken"] = read["LockToken"].clone();
    update["Description"] = json!("reconciled from what the read answered");
    waf.ok("UpdateWebACL", update).await;

    let again = get_web_acl(&waf, scope, name, &id).await;
    assert_eq!(
        again["WebACL"]["AssociationConfig"], association_config,
        "case {case:?}: the write must keep the setting it was handed, got {again}"
    );
    assert!(
        !again["ApplicationIntegrationURL"].is_null(),
        "case {case:?}: the web ACL still integrates with the application, so the read must \
         still carry an integration URL, got {again}"
    );
}

/// A web ACL whose rules run a managed rule group in a configuration that asks the
/// application to run WAF's own client SDK integrates with that application, so `GetWebACL`
/// reports the integration URL for it — and for a group run in any other configuration, or in
/// none at all, it does not.
///
/// Two tables. The first is the WHOLE published catalogue
/// (`service_…::state::MANAGED_RULE_GROUP_CATALOGUE`), one row per group, each run with NO
/// `ManagedRuleGroupConfigs`: nothing in such a web ACL asks a page to load the SDK, whichever
/// group it runs. The second is the configurations that DO ask for it — "your web ACL must
/// also contain at least one of the following qualifying managed rule groups. WAF Bot Control
/// qualifies only at the `TARGETED` inspection level, not at `COMMON`"
/// (`smithy_query(query="doc",shape="AssociationConfig",member="ChallengeJavascriptSdkInjection")`)
/// — crossed with every `InspectionLevel` the model declares, so the level that qualifies is
/// told from the one that does not by the table rather than by a single row.
#[tokio::test]
async fn the_integration_url_follows_the_rule_groups_a_web_acl_runs() {
    let waf = Waf::new();
    let scope = "REGIONAL";
    for (index, group) in MANAGED_RULE_GROUP_CATALOGUE.iter().enumerate() {
        let ManagedRuleGroupDescriptor {
            vendor_name,
            name: group_name,
            ..
        } = group;
        let case = format!("{vendor_name}/{group_name} run with no configuration");
        // A group whose statement cannot be SAVED without its own configuration is no row
        // of this table at all: that refusal is pinned by
        // [`crate::managed_rule_group_required_configuration`], and the configurations such
        // a group does take are rows of the second table below.
        if required_group_configs(vendor_name, group_name).is_some() {
            continue;
        }
        let name = format!("integration-group-acl-{index}");
        let created = waf
            .ok(
                "CreateWebACL",
                create_request(
                    &name,
                    scope,
                    None,
                    json!([managed_rule(
                        "runs-the-group",
                        managed_statement(vendor_name, group_name)
                    )]),
                ),
            )
            .await;
        let id = created["Summary"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create must answer an Id, got {created}"))
            .to_string();

        let read = get_web_acl(&waf, scope, &name, &id).await;
        assert!(
            read["ApplicationIntegrationURL"].is_null(),
            "case {case:?}: a group run with no configuration asks no page to load the SDK, \
             so the read must carry no integration URL, got {read}"
        );
    }

    // The configurations a group that cannot run without one takes, and the ones that DO
    // put a qualifying group in force, each on its own web ACL.
    let mut rows: Vec<(String, &str, Value, bool)> = vec![
        (
            "the account-takeover-prevention group".to_string(),
            "AWSManagedRulesATPRuleSet",
            json!({ "AWSManagedRulesATPRuleSet": { "LoginPath": "/login" } }),
            true,
        ),
        (
            "the account-creation-fraud-prevention group".to_string(),
            "AWSManagedRulesACFPRuleSet",
            json!({
                "AWSManagedRulesACFPRuleSet": {
                    "CreationPath": "/signup",
                    "RegistrationPagePath": "/register",
                    "RequestInspection": {
                        "PayloadType": "JSON",
                        "UsernameField": { "Identifier": "/user" },
                        "PasswordField": { "Identifier": "/password" },
                    },
                }
            }),
            true,
        ),
        (
            "the anti-DDoS group, which asks no page to load the SDK".to_string(),
            "AWSManagedRulesAntiDDoSRuleSet",
            json!({
                "AWSManagedRulesAntiDDoSRuleSet": {
                    "ClientSideActionConfig": {
                        "Challenge": { "UsageOfAction": "DISABLED" }
                    }
                }
            }),
            false,
        ),
    ];
    for level in INSPECTION_LEVEL_VALUES {
        rows.push((
            format!("Bot Control at InspectionLevel {level}"),
            "AWSManagedRulesBotControlRuleSet",
            json!({ "AWSManagedRulesBotControlRuleSet": { "InspectionLevel": level } }),
            *level == "TARGETED",
        ));
    }
    for (index, (case, group_name, config, integrates)) in rows.into_iter().enumerate() {
        let name = format!("integration-config-acl-{index}");
        let mut statement = managed_statement("AWS", group_name);
        statement["ManagedRuleGroupStatement"]["ManagedRuleGroupConfigs"] = json!([config]);
        let created = waf
            .ok(
                "CreateWebACL",
                create_request(
                    &name,
                    scope,
                    None,
                    json!([managed_rule("runs-the-group", statement)]),
                ),
            )
            .await;
        let id = created["Summary"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create must answer an Id, got {created}"))
            .to_string();
        let read = get_web_acl(&waf, scope, &name, &id).await;
        assert_eq!(
            !read["ApplicationIntegrationURL"].is_null(),
            integrates,
            "case {case:?}: a web ACL running this configuration must {} an integration URL, \
             got {read}",
            if integrates { "carry" } else { "carry no" }
        );
        if integrates {
            asserted_integration_id(
                read["ApplicationIntegrationURL"].as_str().unwrap_or_default(),
                scope,
                UNSERVED_DOMAIN,
                &case,
            );
        }
    }
}

/// The integration URL a read publishes names the ACCOUNT's one integration — the same
/// integration id whichever emulator answered and whichever operation reported it — served on
/// the address the read was answered at.
///
/// The second emulator is served at ANOTHER address: the integration is the account's, so the
/// id does not move with the endpoint that answered the read, while the address the member
/// publishes it at is each emulator's own, because that is where the integration is served.
#[tokio::test]
async fn a_web_acl_integration_url_is_the_accounts_integration_address() {
    let case = "an emulator served at its own base address";
    let waf = Waf::served_at(SERVED_BASE);
    let name = "served-integration-acl";
    let scope = "CLOUDFRONT";
    let created = waf
        .ok(
            "CreateWebACL",
            create_request(
                name,
                scope,
                Some(&json!({
                    "ChallengeJavascriptSdkInjection": { "CLOUDFRONT": {} },
                })),
                targeted_bot_control_rules(),
            ),
        )
        .await;
    let id = created["Summary"]["Id"].as_str().expect("Summary.Id").to_string();

    let read = get_web_acl(&waf, scope, name, &id).await;
    let url = read["ApplicationIntegrationURL"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the read must report an URL, got {read}"));
    let id_in_url = asserted_integration_id(url, scope, SERVED_DOMAIN, case);

    // An emulator served at ANOTHER address publishes the SAME integration, at its own
    // address: the integration is the account's, and where this process answers is where
    // that integration is loaded from.
    let elsewhere_case = "an emulator served at another address";
    let elsewhere = Waf::new();
    let created_elsewhere = elsewhere
        .ok(
            "CreateWebACL",
            create_request(
                name,
                scope,
                Some(&json!({
                    "ChallengeJavascriptSdkInjection": { "CLOUDFRONT": {} },
                })),
                targeted_bot_control_rules(),
            ),
        )
        .await;
    let id_elsewhere = created_elsewhere["Summary"]["Id"]
        .as_str()
        .expect("Summary.Id")
        .to_string();
    let read_elsewhere = get_web_acl(&elsewhere, scope, name, &id_elsewhere).await;
    let url_elsewhere = read_elsewhere["ApplicationIntegrationURL"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {elsewhere_case:?}: the read must report an URL, got {read_elsewhere}")
        });
    let id_elsewhere_in_url =
        asserted_integration_id(url_elsewhere, scope, UNSERVED_DOMAIN, elsewhere_case);
    assert_eq!(
        id_elsewhere_in_url, id_in_url,
        "case {elsewhere_case:?}: the integration the URL names is the account's, got \
         {id_elsewhere_in_url:?} against {id_in_url:?}"
    );

    // The same account, so the same integration: both operations that report the member
    // name it, each in the form its own caller loads — the SDK form for the web ACL, the
    // CAPTCHA form for the key listing.
    let listed = waf
        .ok("ListAPIKeys", json!({ "Scope": scope }))
        .await;
    let listed_url = listed["ApplicationIntegrationURL"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the listing must report an URL, got {listed}"));
    assert_eq!(
        asserted_published_form(listed_url, &captcha_form(endpoint_region(scope), SERVED_DOMAIN), case),
        id_in_url,
        "case {case:?}: both operations report the account's one integration, got \
         {listed_url:?} against {url:?}"
    );
    assert_eq!(
        id_in_url.chars().count(),
        INTEGRATION_ID_LENGTH,
        "case {case:?}: the id must keep its published width, got {id_in_url:?}"
    );
}
