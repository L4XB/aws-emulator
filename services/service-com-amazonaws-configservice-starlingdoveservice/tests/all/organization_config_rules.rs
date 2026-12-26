// SPDX-License-Identifier: CC0-1.0

//! The organization Config rule surface, end to end over the wire.
//!
//! The rule pinned here: **`DescribeOrganizationConfigRules` reports, for every organization
//! Config rule deployed from this account, the CONFIGURATION that rule was last deployed
//! with — its name and ARN, the metadata of the one kind of rule it deploys, the accounts
//! excluded from it and when its deployment was last requested — taking every member out of
//! state rather than from the request that asked for it.** A request naming no rule reports
//! them all; a request naming rules reports those; a name this account deployed no
//! organization Config rule for is refused with `NoSuchOrganizationConfigRuleException`,
//! which names every such name the request carried; and the whole listing is paged with
//! `Limit` and the opaque `NextToken` the previous page answered, a value this service did
//! not issue — or that another paged read of this service issued — being refused with
//! `InvalidNextTokenException`.
//!
//! The rules those reads report are the ones `PutOrganizationConfigRule` deployed, so the
//! rows below drive the pair: a deployment, then the read that reports it back.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /` through
//! the same `MultiServiceRouter` the production router builds — using the `Emulator` harness
//! `config_setup_and_rule_loop` defines.

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    encode_page_token, DESCRIBE_ORGANIZATION_CONFIG_RULES_PAGE_SIZE,
};

use crate::config_setup_and_rule_loop::Emulator;

/// The one sentence AWS words `InvalidNextTokenException` with, pinned here rather than read
/// off the service's own constant so this suite holds the text.
const INVALID_NEXT_TOKEN: &str = "The nextToken provided is invalid";

/// The fixed part of `NoSuchOrganizationConfigRuleException`, before the names the request
/// asked about.
const NO_SUCH_RULE_SENTENCE: &str =
    "No such organization config rule exists. Organization Config Rule(s): ";

/// The managed-rule metadata a deployment carries when the case is not about the metadata
/// itself: "If you are adding an Config managed rule, you must specify the rule's identifier
/// for the RuleIdentifier key" (`PutOrganizationConfigRule`).
fn managed_metadata() -> Value {
    json!({ "RuleIdentifier": "IAM_PASSWORD_POLICY" })
}

/// The `PutOrganizationConfigRule` body for `name`, deploying a managed rule, with `extras`
/// merged in (a later member of the same name replacing the managed metadata).
fn deployment_of(name: &str, extras: &Value) -> Value {
    let mut request = json!({
        "OrganizationConfigRuleName": name,
        "OrganizationManagedRuleMetadata": managed_metadata(),
    });
    for (member, value) in extras
        .as_object()
        .unwrap_or_else(|| panic!("the extras are a JSON object, got {extras}"))
    {
        request[member] = value.clone();
    }
    // A deployment names exactly ONE kind of rule metadata, so extras naming a custom rule
    // replace the managed metadata rather than sitting beside it.
    for member in [
        "OrganizationCustomRuleMetadata",
        "OrganizationCustomPolicyRuleMetadata",
    ] {
        if extras.get(member).is_some() {
            request
                .as_object_mut()
                .expect("the request is a JSON object")
                .remove("OrganizationManagedRuleMetadata");
        }
    }
    request
}

/// The ARN a `PutOrganizationConfigRule` response carries.
fn arn_of(case: &str, created: &Value) -> String {
    created["OrganizationConfigRuleArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected an OrganizationConfigRuleArn, got {created}")
        })
        .to_string()
}

/// Deploy `name` with `extras` merged into the request, and answer the ARN the deployment was
/// given.
async fn deploy(case: &str, emulator: &Emulator, name: &str, extras: &Value) -> String {
    let created = emulator
        .ok("PutOrganizationConfigRule", &deployment_of(name, extras))
        .await;
    arn_of(case, &created)
}

/// The `DescribeOrganizationConfigRules` body naming `names`.
fn describe_of(names: &[&str]) -> Value {
    if names.is_empty() {
        json!({})
    } else {
        json!({ "OrganizationConfigRuleNames": names })
    }
}

/// The error code of a refusal body.
fn error_code(parsed: &Value) -> String {
    parsed["__type"]
        .as_str()
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"))
}

/// The rules a `DescribeOrganizationConfigRules` response reports.
fn reported(case: &str, body: &Value) -> Vec<Value> {
    body["OrganizationConfigRules"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected OrganizationConfigRules, got {body}"))
        .clone()
}

/// The names of the rules a response reports, in the order reported.
fn reported_names(case: &str, body: &Value) -> Vec<String> {
    reported(case, body)
        .iter()
        .map(|rule| {
            rule["OrganizationConfigRuleName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a rule carries a name, got {rule}"))
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn every_organization_rule_is_reported_with_what_it_was_deployed_with() {
    // Rows differ along the kind of rule the deployment named and what else it carried: a
    // managed rule on its own, a managed rule narrowed by scope and frequency, a Custom
    // Lambda rule with one trigger type, one with several, a Custom Policy rule, and a
    // deployment that excludes accounts.
    let cases: [(&str, &str, Value); 6] = [
        ("a managed rule on its own", "managed-rule", json!({})),
        (
            "a managed rule narrowed by scope and frequency",
            "scoped-managed-rule",
            json!({
                "OrganizationManagedRuleMetadata": {
                    "Description": "password policy, audited hourly",
                    "RuleIdentifier": "IAM_PASSWORD_POLICY",
                    "InputParameters": "{\"MinimumPasswordLength\":\"14\"}",
                    "MaximumExecutionFrequency": "One_Hour",
                    "ResourceTypesScope": ["AWS::IAM::User"],
                    "ResourceIdScope": "alice",
                    "TagKeyScope": "Owner",
                    "TagValueScope": "security",
                },
            }),
        ),
        (
            "a Custom Lambda rule with one trigger type",
            "custom-lambda-rule",
            json!({
                "OrganizationCustomRuleMetadata": {
                    "LambdaFunctionArn":
                        "arn:aws:lambda:us-east-1:000000000000:function:evaluator",
                    "OrganizationConfigRuleTriggerTypes": ["ConfigurationItemChangeNotification"],
                },
            }),
        ),
        (
            "a Custom Lambda rule with several trigger types",
            "many-trigger-rule",
            json!({
                "OrganizationCustomRuleMetadata": {
                    "Description": "an evaluator invoked on change and on schedule",
                    "LambdaFunctionArn":
                        "arn:aws:lambda:us-east-1:000000000000:function:evaluator",
                    "OrganizationConfigRuleTriggerTypes": [
                        "ConfigurationItemChangeNotification",
                        "OversizedConfigurationItemChangeNotification",
                        "ScheduledNotification",
                    ],
                    "MaximumExecutionFrequency": "TwentyFour_Hours",
                },
            }),
        ),
        (
            "a Custom Policy rule",
            "custom-policy-rule",
            json!({
                "OrganizationCustomPolicyRuleMetadata": {
                    "PolicyRuntime": "guard-2.x.x",
                    "PolicyText": "rule always_true { 1 == 1 }",
                    "OrganizationConfigRuleTriggerTypes": [
                        "ConfigurationItemChangeNotification",
                    ],
                    "DebugLogDeliveryAccounts": ["210987654321"],
                },
            }),
        ),
        (
            "a deployment excluding accounts",
            "exclusion-rule",
            json!({ "ExcludedAccounts": ["210987654321", "333344445555"] }),
        ),
    ];

    for (case, name, extras) in cases {
        let emulator = Emulator::new();
        let arn = deploy(case, &emulator, name, &extras).await;
        let request = deployment_of(name, &extras);

        let body = emulator
            .ok("DescribeOrganizationConfigRules", &describe_of(&[name]))
            .await;
        let rules = reported(case, &body);
        let [rule] = rules.as_slice() else {
            panic!("case {case:?}: expected exactly one organization rule, got {body}");
        };

        assert_eq!(
            (
                rule["OrganizationConfigRuleName"].as_str(),
                rule["OrganizationConfigRuleArn"].as_str(),
            ),
            (Some(name), Some(arn.as_str())),
            "case {case:?}: the rule is reported under the name and ARN it was deployed with, \
             got {rule}"
        );
        assert!(
            arn.starts_with(&emulator_server::emulator_arn(
                "config",
                &emulator.region,
                &format!("organization-config-rule/{name}/"),
            )),
            "case {case:?}: the ARN names this account's organization Config rule, got {arn:?}"
        );
        assert_eq!(
            rule["OrganizationManagedRuleMetadata"],
            request
                .get("OrganizationManagedRuleMetadata")
                .cloned()
                .unwrap_or(Value::Null),
            "case {case:?}: the managed metadata is the one the deployment carried, got {rule}"
        );
        assert_eq!(
            rule["OrganizationCustomRuleMetadata"],
            request
                .get("OrganizationCustomRuleMetadata")
                .cloned()
                .unwrap_or(Value::Null),
            "case {case:?}: the custom metadata is the one the deployment carried, got {rule}"
        );
        assert_eq!(
            rule["ExcludedAccounts"],
            extras
                .get("ExcludedAccounts")
                .cloned()
                .unwrap_or_else(|| json!([])),
            "case {case:?}: the excluded accounts are the ones the deployment named, got {rule}"
        );
        assert!(
            rule["LastUpdateTime"].is_number() || rule["LastUpdateTime"].is_string(),
            "case {case:?}: the rule carries the instant its deployment was requested, got {rule}"
        );

        // The read is a report: it must not change what the next reader sees.
        let again = emulator
            .ok("DescribeOrganizationConfigRules", &describe_of(&[name]))
            .await;
        assert_eq!(
            again, body,
            "case {case:?}: a second read must report the same rule, got {again}"
        );
    }
}

#[tokio::test]
async fn a_custom_policy_rule_is_reported_without_its_policy_text() {
    // This listing's member type carries the Custom Policy metadata WITHOUT the policy
    // (`OrganizationCustomPolicyRuleMetadataNoPolicy`), so the Guard policy a deployment
    // carried is never handed back here. Rows differ along the policy the deployment named.
    let cases: [(&str, &str, &str); 3] = [
        ("one rule clause", "policy-one", "rule always_true { 1 == 1 }"),
        (
            "a clause naming a resource type",
            "policy-two",
            "rule s3_versioning { AWS::S3::Bucket { versioning == \"Enabled\" } }",
        ),
        ("the empty policy", "policy-three", ""),
    ];

    for (case, name, policy_text) in cases {
        let emulator = Emulator::new();
        deploy(
            case,
            &emulator,
            name,
            &json!({
                "OrganizationCustomPolicyRuleMetadata": {
                    "PolicyRuntime": "guard-2.x.x",
                    "PolicyText": policy_text,
                    "MaximumExecutionFrequency": "Six_Hours",
                },
            }),
        )
        .await;

        let body = emulator
            .ok("DescribeOrganizationConfigRules", &describe_of(&[name]))
            .await;
        let rules = reported(case, &body);
        let [rule] = rules.as_slice() else {
            panic!("case {case:?}: expected exactly one organization rule, got {body}");
        };
        let metadata = &rule["OrganizationCustomPolicyRuleMetadata"];
        assert_eq!(
            (
                metadata["PolicyRuntime"].as_str(),
                metadata["MaximumExecutionFrequency"].as_str(),
            ),
            (Some("guard-2.x.x"), Some("Six_Hours")),
            "case {case:?}: the Custom Policy metadata is the one the deployment carried, got \
             {rule}"
        );
        assert!(
            metadata.get("PolicyText").is_none(),
            "case {case:?}: this read carries no policy text, got {rule}"
        );
        assert!(
            !body.to_string().contains("always_true"),
            "case {case:?}: nothing of the policy reaches this read, got {body}"
        );
    }
}

#[tokio::test]
async fn a_redeploy_is_reported_with_what_it_was_last_deployed_with() {
    // The rule's stored configuration is REPLACED by the next deployment of the same name,
    // while its identity is not. Rows differ along which part the redeploy changes: the
    // managed rule's identifier, the excluded accounts, a managed rule redeployed as a Custom
    // Lambda rule, and a Custom Lambda rule redeployed as a managed one.
    let custom = json!({
        "OrganizationCustomRuleMetadata": {
            "LambdaFunctionArn": "arn:aws:lambda:us-east-1:000000000000:function:evaluator",
            "OrganizationConfigRuleTriggerTypes": ["ScheduledNotification"],
            "MaximumExecutionFrequency": "Three_Hours",
        },
    });
    let cases: [(&str, Value, Value); 4] = [
        (
            "the managed rule's identifier",
            json!({
                "OrganizationManagedRuleMetadata": { "RuleIdentifier": "IAM_PASSWORD_POLICY" },
            }),
            json!({
                "OrganizationManagedRuleMetadata": {
                    "RuleIdentifier": "S3_BUCKET_VERSIONING_ENABLED",
                },
            }),
        ),
        (
            "the excluded accounts",
            json!({ "ExcludedAccounts": ["210987654321"] }),
            json!({ "ExcludedAccounts": ["333344445555", "999988887777"] }),
        ),
        (
            "a managed rule redeployed as a Custom Lambda rule",
            json!({}),
            custom.clone(),
        ),
        (
            "a Custom Lambda rule redeployed as a managed one",
            custom.clone(),
            json!({}),
        ),
    ];

    for (case, first, second) in cases {
        let emulator = Emulator::new();
        let name = "redeployed-rule";
        let arn = deploy(case, &emulator, name, &first).await;
        let before = emulator
            .ok("DescribeOrganizationConfigRules", &describe_of(&[name]))
            .await;
        let first_update = before["OrganizationConfigRules"][0]["LastUpdateTime"].clone();

        let redeployed_arn = deploy(case, &emulator, name, &second).await;
        let after = emulator
            .ok("DescribeOrganizationConfigRules", &describe_of(&[name]))
            .await;
        let expected = deployment_of(name, &second);
        let rules = reported(case, &after);
        let [rule] = rules.as_slice() else {
            panic!("case {case:?}: a redeploy leaves ONE rule of that name, got {after}");
        };

        assert_eq!(
            (
                rule["OrganizationConfigRuleArn"].as_str(),
                redeployed_arn.as_str(),
            ),
            (Some(arn.as_str()), arn.as_str()),
            "case {case:?}: a redeploy keeps the identity the rule was created with, got {rule}"
        );
        assert_eq!(
            rule["OrganizationManagedRuleMetadata"],
            expected
                .get("OrganizationManagedRuleMetadata")
                .cloned()
                .unwrap_or(Value::Null),
            "case {case:?}: the redeploy replaced the managed metadata, got {rule}"
        );
        assert_eq!(
            rule["OrganizationCustomRuleMetadata"],
            expected
                .get("OrganizationCustomRuleMetadata")
                .cloned()
                .unwrap_or(Value::Null),
            "case {case:?}: the redeploy replaced the custom metadata, got {rule}"
        );
        assert_eq!(
            rule["ExcludedAccounts"],
            second
                .get("ExcludedAccounts")
                .cloned()
                .unwrap_or_else(|| json!([])),
            "case {case:?}: the redeploy replaced the excluded accounts, got {rule}"
        );
        assert!(
            rule["LastUpdateTime"].as_f64() >= first_update.as_f64(),
            "case {case:?}: the rule reports the instant of its LAST deployment, got {rule}"
        );
    }
}

#[tokio::test]
async fn a_request_naming_no_rule_reports_them_all_and_names_select_them() {
    // Rows differ along how the request selects rules: no names at all, one name, several,
    // names sent in an order other than the rules', and the same name twice. The expected
    // column is the names the response reports, in the order reported.
    let rules = ["alpha", "bravo", "charlie", "delta"];
    let cases: [(&str, &[&str], &[&str]); 5] = [
        ("no names at all", &[], &rules),
        ("one name", &["bravo"], &["bravo"]),
        ("several names", &["alpha", "charlie"], &["alpha", "charlie"]),
        (
            "names sent out of the rules' order",
            &["delta", "alpha"],
            &["alpha", "delta"],
        ),
        ("the same name twice", &["bravo", "bravo"], &["bravo"]),
    ];

    let emulator = Emulator::new();
    for name in rules {
        deploy("the shared rules", &emulator, name, &json!({})).await;
    }

    for (case, names, expected) in cases {
        let body = emulator
            .ok("DescribeOrganizationConfigRules", &describe_of(names))
            .await;
        assert_eq!(
            reported_names(case, &body),
            expected
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the rules {expected:?}, got {body}"
        );
        // "Limit and next token are not applicable if you specify organization Config rule
        // names": a request that names rules reports them in one page.
        assert!(
            names.is_empty() || body["NextToken"].is_null(),
            "case {case:?}: a request naming rules is answered in one page, got {body}"
        );
    }
}

#[tokio::test]
async fn a_name_no_organization_rule_exists_for_is_refused_naming_every_such_name() {
    // Rows differ along which of the names the request carried resolve to no rule: one, one
    // beside a name that does resolve, two of them, a name differing from a stored one only
    // in case, and two sent in the other order — the refusal lists them as the request
    // carried them.
    let cases: [(&str, &[&str], &str); 5] = [
        ("one name no rule exists for", &["ghost"], "ghost"),
        (
            "an unknown name beside a known one",
            &["alpha", "ghost"],
            "ghost",
        ),
        ("two unknown names", &["ghost", "phantom"], "ghost, phantom"),
        (
            "a name differing from a stored one only in case",
            &["Alpha"],
            "Alpha",
        ),
        (
            "the same two unknown names in the other order",
            &["phantom", "ghost"],
            "phantom, ghost",
        ),
    ];

    let emulator = Emulator::new();
    deploy("the stored rule", &emulator, "alpha", &json!({})).await;

    for (case, names, missing) in cases {
        let (status, parsed) = emulator
            .call("DescribeOrganizationConfigRules", &describe_of(names))
            .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "NoSuchOrganizationConfigRuleException"),
            "case {case:?}: expected 400 NoSuchOrganizationConfigRuleException, got {status} \
             {parsed}"
        );
        assert_eq!(
            parsed["message"].as_str(),
            Some(format!("{NO_SUCH_RULE_SENTENCE}[{missing}]").as_str()),
            "case {case:?}: expected the refusal to name {missing:?}, got {parsed}"
        );
    }

    // The refusal leaves the rules that DO exist readable: it refused the request, it did not
    // change what this account deployed.
    let body = emulator
        .ok("DescribeOrganizationConfigRules", &json!({}))
        .await;
    assert_eq!(
        reported_names("after the refusals", &body),
        vec!["alpha".to_string()],
        "a refused request must leave the stored rules as they were, got {body}"
    );
}

#[tokio::test]
async fn the_rules_page_over_their_name_ordering() {
    // Rows differ along the page size asked for: one rule per page, several, more than the
    // account holds, and the modelled default of 0 (the documented default).
    let rules = ["alpha", "bravo", "charlie", "delta", "echo"];
    let cases: [(&str, i32, usize); 4] = [
        ("one rule per page", 1, 1),
        ("two rules per page", 2, 2),
        ("more than the account holds", 20, rules.len()),
        (
            "the modelled default",
            0,
            rules.len().min(DESCRIBE_ORGANIZATION_CONFIG_RULES_PAGE_SIZE),
        ),
    ];

    let emulator = Emulator::new();
    for name in rules {
        deploy("the shared rules", &emulator, name, &json!({})).await;
    }

    for (case, limit, expected_page) in cases {
        let mut seen: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut request = json!({ "Limit": limit });
            if let Some(token) = &next_token {
                request["NextToken"] = json!(token);
            }
            let body = emulator
                .ok("DescribeOrganizationConfigRules", &request)
                .await;
            let page = reported_names(case, &body);
            assert!(
                page.len() <= expected_page,
                "case {case:?}: a page carries at most {expected_page} rules, got {page:?}"
            );
            seen.extend(page);
            next_token = body["NextToken"].as_str().map(str::to_string);
            pages += 1;
            assert!(
                pages <= rules.len() + 1,
                "case {case:?}: the walk must end, got {seen:?} after {pages} pages"
            );
            if next_token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen,
            rules.map(str::to_string).to_vec(),
            "case {case:?}: paging reports every rule once, in the rules' name ordering, got \
             {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_next_token_this_read_did_not_issue_is_refused() {
    let emulator = Emulator::new();
    deploy("the stored rule", &emulator, "alpha", &json!({})).await;

    // A page token is opaque, so the only thing that makes a value one is that THIS read
    // issued it. The first rows differ along the FORM of the value sent as a token — not
    // base64 at all, a plausible hyphenated word, base64 of a rule name (the key this listing
    // really does resume at) without the envelope that makes it a token, base64 of the empty
    // value, and base64 of text carrying a check value of the wrong width; the rest really
    // are tokens of this service, issued by ANOTHER of its paged reads (`Operation::NAME`)
    // and resuming at a key of the same shape this read's own tokens carry.
    let refused: [(&str, String); 9] = [
        ("not base64 at all", "**not a token**".to_string()),
        ("a hyphenated word", "forged-token-abc".to_string()),
        (
            "base64 of a rule name, without the envelope",
            aws_smithy_types::base64::encode("alpha"),
        ),
        (
            "base64 of the empty value",
            aws_smithy_types::base64::encode(""),
        ),
        (
            "base64 of an envelope whose check value is not one over its key",
            aws_smithy_types::base64::encode("config-page-1:0000:alpha"),
        ),
        (
            "the Config rule listing",
            encode_page_token("DescribeConfigRules", "alpha"),
        ),
        (
            "the organization conformance pack listing",
            encode_page_token("DescribeOrganizationConformancePacks", "alpha"),
        ),
        (
            "the stored query listing",
            encode_page_token("ListStoredQueries", "alpha"),
        ),
        (
            "this listing's own status read",
            encode_page_token("DescribeOrganizationConfigRuleStatuses", "alpha"),
        ),
    ];

    for (case, token) in refused {
        let (status, parsed) = emulator
            .call(
                "DescribeOrganizationConfigRules",
                &json!({ "NextToken": token }),
            )
            .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "InvalidNextTokenException"),
            "case {case:?}: expected 400 InvalidNextTokenException, got {status} {parsed}"
        );
        assert_eq!(
            parsed["message"].as_str(),
            Some(INVALID_NEXT_TOKEN),
            "case {case:?}: expected the one fixed sentence, got {parsed}"
        );
        assert!(
            token.is_empty()
                || !parsed["message"]
                    .as_str()
                    .unwrap_or_default()
                    .contains(token.as_str()),
            "case {case:?}: the sentence echoes nothing of the token, got {parsed}"
        );
    }

    // The token THIS read issues is accepted by it: the rule is about which listing issued the
    // token, not about refusing tokens. The refusals also left the listing readable.
    deploy("the second rule", &emulator, "bravo", &json!({})).await;
    let first = emulator
        .ok("DescribeOrganizationConfigRules", &json!({ "Limit": 1 }))
        .await;
    let issued = first["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the first page of two carries a token, got {first}"));
    let second = emulator
        .ok(
            "DescribeOrganizationConfigRules",
            &json!({ "Limit": 1, "NextToken": issued }),
        )
        .await;
    assert_eq!(
        (
            reported_names("the first page", &first),
            reported_names("the token this read issued", &second),
        ),
        (vec!["alpha".to_string()], vec!["bravo".to_string()]),
        "the token this read issued resumes its own listing, got {second}"
    );
}

#[tokio::test]
async fn a_deployment_naming_no_one_kind_of_rule_metadata_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();

    // "Make sure to specify one of either OrganizationCustomPolicyRuleMetadata for Custom
    // Policy rules, OrganizationCustomRuleMetadata for Custom Lambda rules, or
    // OrganizationManagedRuleMetadata for managed rules": a request carrying NONE of the
    // three, or MORE THAN ONE, names no one rule to deploy. Rows differ along which of them
    // the request carried.
    let managed = managed_metadata();
    let custom = json!({
        "LambdaFunctionArn": "arn:aws:lambda:us-east-1:000000000000:function:evaluator",
        "OrganizationConfigRuleTriggerTypes": ["ScheduledNotification"],
    });
    let policy = json!({
        "PolicyRuntime": "guard-2.x.x",
        "PolicyText": "rule always_true { 1 == 1 }",
    });
    let cases: [(&str, Value); 6] = [
        ("none of the three", json!({})),
        (
            "none of the three, beside excluded accounts",
            json!({ "ExcludedAccounts": ["210987654321"] }),
        ),
        (
            "a managed rule and a Custom Lambda rule",
            json!({
                "OrganizationManagedRuleMetadata": managed,
                "OrganizationCustomRuleMetadata": custom,
            }),
        ),
        (
            "a managed rule and a Custom Policy rule",
            json!({
                "OrganizationManagedRuleMetadata": managed,
                "OrganizationCustomPolicyRuleMetadata": policy,
            }),
        ),
        (
            "a Custom Lambda rule and a Custom Policy rule",
            json!({
                "OrganizationCustomRuleMetadata": custom,
                "OrganizationCustomPolicyRuleMetadata": policy,
            }),
        ),
        (
            "all three at once",
            json!({
                "OrganizationManagedRuleMetadata": managed,
                "OrganizationCustomRuleMetadata": custom,
                "OrganizationCustomPolicyRuleMetadata": policy,
            }),
        ),
    ];

    for (case, body) in cases {
        let mut request = json!({ "OrganizationConfigRuleName": "metadataless-rule" });
        for (member, value) in body.as_object().expect("the case is a JSON object") {
            request[member] = value.clone();
        }
        let (status, parsed) = emulator
            .call("PutOrganizationConfigRule", &request)
            .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {parsed}"
        );
    }

    // A refused deployment leaves no rule behind for that name.
    let body = emulator
        .ok("DescribeOrganizationConfigRules", &json!({}))
        .await;
    assert!(
        reported("after the refusals", &body).is_empty(),
        "a refused deployment stores no rule, got {body}"
    );
}

#[tokio::test]
async fn the_tags_a_deployment_carries_are_the_rules_own() {
    // The tags a create carries are this resource's one tag set, reached through the ARN the
    // deployment answered. Rows differ along the tag list the deployment carried: none at all,
    // one tag, several, and a tag whose value is empty.
    let cases: [(&str, &str, Value, Value); 4] = [
        ("no tags at all", "untagged-rule", json!([]), json!([])),
        (
            "one tag",
            "one-tag-rule",
            json!([{ "Key": "Owner", "Value": "security" }]),
            json!([{ "Key": "Owner", "Value": "security" }]),
        ),
        (
            "several tags, reported in key order",
            "many-tag-rule",
            json!([
                { "Key": "Owner", "Value": "security" },
                { "Key": "Environment", "Value": "production" },
            ]),
            json!([
                { "Key": "Environment", "Value": "production" },
                { "Key": "Owner", "Value": "security" },
            ]),
        ),
        (
            "a tag whose value is empty",
            "empty-value-tag-rule",
            json!([{ "Key": "Owner", "Value": "" }]),
            json!([{ "Key": "Owner", "Value": "" }]),
        ),
    ];

    for (case, name, tags, expected) in cases {
        let emulator = Emulator::new();
        let arn = deploy(case, &emulator, name, &json!({ "Tags": tags })).await;
        let body = emulator
            .ok("ListTagsForResource", &json!({ "ResourceArn": arn }))
            .await;
        assert_eq!(
            body["Tags"], expected,
            "case {case:?}: expected the tags the deployment carried, got {body}"
        );
    }
}
