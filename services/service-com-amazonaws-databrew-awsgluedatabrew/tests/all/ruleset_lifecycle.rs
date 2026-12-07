// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the RULESET surface: `CreateRuleset`, `DescribeRuleset`,
//! `UpdateRuleset`, `ListRulesets` and `DeleteRuleset`.
//!
//! The rules pinned here:
//!
//! * A ruleset is associated with the DATASET its `TargetArn` names (model:
//!   `smithy_query(query="operation", operation="CreateRuleset")` — `TargetArn` is
//!   required and documented as "the ARN of a resource (dataset) that the ruleset is
//!   associated with"), so the create resolves that dataset: a target this account holds
//!   no dataset under is refused 404 `ResourceNotFoundException` naming it, and stores
//!   nothing; a target that is not a DataBrew dataset ARN at all is refused 400
//!   `ValidationException`.
//! * A stored ruleset is read back with what the write carried — its rules, the dataset it
//!   targets, its description and its tags — plus the server-derived ARN and audit pair
//!   every DataBrew resource reports; `UpdateRuleset` REPLACES the definition members it
//!   carries, and `ListRulesets` reports the rulesets of the account, narrowed to one
//!   target when the request names one.
//! * Every lookup of a ruleset this account does not hold is refused 404 with the ruleset
//!   sentence DataBrew words WITHOUT a terminating period, which is a property of the
//!   resource kind and therefore the same from the read, the update and the delete.
//!
//! The tables span what those rules generalise over rather than one recorded request:
//! every form a name takes, how many rules a ruleset carries and which members each rule
//! carries, whether the write carried a description or tags, and every way a target or a
//! ruleset name can fail to resolve.
//!
//! Every case drives the real wire path (`MultiServiceRouter::dispatch` with a restJson1
//! request), so what is asserted is the HTTP status, the error code and the JSON body a
//! client sees.

use serde_json::{json, Value};

use crate::databrew_harness::{
    create_dataset, label, s3_input, Emulator, Reply, ARN_PREFIX, CALLER_PRINCIPAL,
};

/// The ARN of a DataBrew dataset of this account and Region, which is what a ruleset's
/// `TargetArn` carries.
fn dataset_arn(dataset: &str) -> String {
    format!("{ARN_PREFIX}dataset/{dataset}")
}

/// `CreateRuleset`: `POST /rulesets` (model: `smithy_query(query="operation",
/// operation="CreateRuleset")`), carrying only the members the row asks for, so an omitted
/// one is genuinely absent from the request.
async fn create_ruleset(
    emulator: &Emulator,
    name: &str,
    target_arn: &str,
    rules: &Value,
    description: Option<&str>,
    tags: Option<Value>,
) -> Reply {
    let mut body = json!({"Name": name, "TargetArn": target_arn, "Rules": rules.clone()});
    if let Some(description) = description {
        body["Description"] = json!(description);
    }
    if let Some(tags) = tags {
        body["Tags"] = tags;
    }
    emulator.call("POST", "/rulesets", Some(body)).await
}

/// `DescribeRuleset`: `GET /rulesets/{Name}`.
async fn describe_ruleset(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .call("GET", &format!("/rulesets/{}", label(name)), None)
        .await
}

/// `UpdateRuleset`: `PUT /rulesets/{Name}`, with `Rules` required and `Description`
/// optional.
async fn update_ruleset(
    emulator: &Emulator,
    name: &str,
    rules: &Value,
    description: Option<&str>,
) -> Reply {
    let mut body = json!({"Rules": rules.clone()});
    if let Some(description) = description {
        body["Description"] = json!(description);
    }
    emulator
        .call("PUT", &format!("/rulesets/{}", label(name)), Some(body))
        .await
}

/// `DeleteRuleset`: `DELETE /rulesets/{Name}`.
async fn delete_ruleset(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .call("DELETE", &format!("/rulesets/{}", label(name)), None)
        .await
}

/// `ListRulesets`: `GET /rulesets`, with the query parameters the model binds
/// (`targetArn`, `maxResults`, `nextToken`).
async fn list_rulesets(emulator: &Emulator, query: &str) -> Reply {
    let uri = if query.is_empty() {
        "/rulesets".to_string()
    } else {
        format!("/rulesets?{query}")
    };
    emulator.call("GET", &uri, None).await
}

/// One rule naming a column check, the shape `Rule` takes with nothing but its required
/// members (model: `smithy_query(query="shape", shape="Rule")` — `Name` and
/// `CheckExpression` required).
fn simple_rule(name: &str, expression: &str) -> Value {
    json!({"Name": name, "CheckExpression": expression})
}

/// The `Name`s of the rules a reply reports, in the order it reports them.
fn rule_names(reply: &Reply) -> Vec<String> {
    reply
        .member("Rules")
        .as_array()
        .map(|rules| {
            rules
                .iter()
                .map(|rule| {
                    rule.get("Name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `Name`s a listing reports, in the order it reports them.
fn listed_names(reply: &Reply) -> Vec<String> {
    reply
        .member("Rulesets")
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.get("Name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Seed one dataset of `name` so a ruleset has a target that resolves.
async fn given_dataset(emulator: &Emulator, name: &str) {
    let created = create_dataset(emulator, name, s3_input("orders.csv")).await;
    assert_eq!(
        created.status, 200,
        "the dataset {name:?} a ruleset targets must be created, got {} {:?}",
        created.status, created.body
    );
}

/// One row of the round-trip table: the ruleset a write stores and the shape of its
/// definition.
struct RulesetCase {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The ruleset's name, which is also the label a read travels under.
    name: &'static str,
    /// The name of the dataset this ruleset targets.
    dataset: &'static str,
    /// The rules the create carries.
    rules: Value,
    /// The description the create carries, if any.
    description: Option<&'static str>,
    /// The tags the create carries, if any.
    tags: Option<Value>,
}

/// A created ruleset is read back with everything the create carried, under an ARN and an
/// audit pair the service derived.
///
/// The rows differ along the form of the name, the dataset targeted, how many rules the
/// ruleset carries and which members each rule carries, and whether the create carried a
/// description or tags; what comes out of each one is the same ruleset the create
/// described.
#[tokio::test]
async fn a_created_ruleset_is_read_back_with_what_the_create_carried() {
    let cases = [
        RulesetCase {
            case: "one rule, no description, no tags",
            name: "plain",
            dataset: "orders",
            rules: json!([simple_rule("amount-positive", ":col1 > :val1")]),
            description: None,
            tags: None,
        },
        RulesetCase {
            case: "a hyphenated name, a rule carrying a substitution map and a description",
            name: "with-hyphen",
            dataset: "orders",
            rules: json!([{
                "Name": "amount-positive",
                "CheckExpression": ":col1 > :val1",
                "SubstitutionMap": {":col1": "`amount`", ":val1": "0"},
            }]),
            description: Some("the amount must be positive"),
            tags: None,
        },
        RulesetCase {
            case: "a name with a space, three rules and tags",
            name: "with space",
            dataset: "with space",
            rules: json!([
                simple_rule("first", ":col1 > :val1"),
                simple_rule("second", ":col1 < :val1"),
                {
                    "Name": "third",
                    "CheckExpression": ":col1 >= :val1",
                    "Disabled": true,
                },
            ]),
            description: None,
            tags: Some(json!({"team": "data"})),
        },
        RulesetCase {
            case: "a name with a period, a rule carrying a threshold and column selectors",
            name: "with.period",
            dataset: "orders",
            rules: json!([{
                "Name": "mostly-filled",
                "CheckExpression": ":col1 is_not_missing",
                "Threshold": {"Value": 95.5, "Type": "GREATER_THAN_OR_EQUAL", "Unit": "PERCENTAGE"},
                "ColumnSelectors": [{"Name": "amount"}],
            }]),
            description: Some("coverage"),
            tags: Some(json!({"team": "data", "env": "test"})),
        },
        RulesetCase {
            case: "a mixed-case name and two rules",
            name: "MiXeD123",
            dataset: "MiXeD123",
            rules: json!([
                simple_rule("alpha", ":col1 is :val1"),
                simple_rule("beta", ":col1 is_not :val1"),
            ]),
            description: Some(""),
            tags: None,
        },
    ];

    let emulator = Emulator::new();
    for dataset in ["orders", "with space", "MiXeD123"] {
        given_dataset(&emulator, dataset).await;
    }

    for row in cases {
        let RulesetCase {
            case,
            name,
            dataset,
            rules,
            description,
            tags,
        } = row;
        let target = dataset_arn(dataset);

        let created = create_ruleset(
            &emulator,
            name,
            &target,
            &rules,
            description,
            tags.clone(),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateRuleset to answer 200, got {} {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.text("Name"),
            name,
            "case {case:?}: the create must answer the ruleset's name, got {:?}",
            created.body
        );

        let described = describe_ruleset(&emulator, name).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected DescribeRuleset to answer 200, got {} {:?}",
            described.status, described.body
        );
        assert_eq!(
            described.text("Name"),
            name,
            "case {case:?}: unexpected Name, got {:?}",
            described.body
        );
        assert_eq!(
            described.text("TargetArn"),
            target,
            "case {case:?}: the read must report the dataset the ruleset targets, got {:?}",
            described.body["TargetArn"]
        );
        let expected_names: Vec<String> = rules
            .as_array()
            .expect("the row's rules are a list")
            .iter()
            .map(|rule| rule["Name"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            rule_names(&described),
            expected_names,
            "case {case:?}: the read must report the rules the create carried, got {:?}",
            described.body["Rules"]
        );
        for (index, rule) in rules.as_array().unwrap().iter().enumerate() {
            let served = &described.member("Rules")[index];
            assert_eq!(
                served.get("CheckExpression"),
                rule.get("CheckExpression"),
                "case {case:?}: rule {index} must keep its CheckExpression, got {served:?}"
            );
            assert_eq!(
                served.get("SubstitutionMap"),
                rule.get("SubstitutionMap"),
                "case {case:?}: rule {index} must keep its SubstitutionMap, got {served:?}"
            );
            assert_eq!(
                served.get("Threshold"),
                rule.get("Threshold"),
                "case {case:?}: rule {index} must keep its Threshold, got {served:?}"
            );
            assert_eq!(
                served.get("ColumnSelectors"),
                rule.get("ColumnSelectors"),
                "case {case:?}: rule {index} must keep its ColumnSelectors, got {served:?}"
            );
        }
        match description {
            Some(description) => assert_eq!(
                described.text("Description"),
                description,
                "case {case:?}: unexpected Description, got {:?}",
                described.body["Description"]
            ),
            None => assert!(
                described.is_absent("Description"),
                "case {case:?}: a ruleset created with no description must report none, got {:?}",
                described.body["Description"]
            ),
        }
        match tags {
            Some(tags) => assert_eq!(
                described.member("Tags"),
                tags,
                "case {case:?}: unexpected Tags, got {:?}",
                described.body["Tags"]
            ),
            None => assert!(
                described.is_absent("Tags"),
                "case {case:?}: an untagged ruleset must report no Tags, got {:?}",
                described.body["Tags"]
            ),
        }
        // Server-derived, never client-supplied: the ARN of this account's ruleset of that
        // name, the principal that created it, and a create date.
        assert_eq!(
            described.text("ResourceArn"),
            format!("{ARN_PREFIX}ruleset/{name}"),
            "case {case:?}: unexpected ResourceArn, got {:?}",
            described.body["ResourceArn"]
        );
        assert_eq!(
            described.text("CreatedBy"),
            CALLER_PRINCIPAL,
            "case {case:?}: expected CreatedBy to name the calling principal, got {:?}",
            described.body["CreatedBy"]
        );
        assert!(
            described.body["CreateDate"].as_f64().unwrap_or_default() > 0.0,
            "case {case:?}: expected a CreateDate, got {:?}",
            described.body["CreateDate"]
        );
        // A ruleset nothing has modified reports no modification.
        for member in ["LastModifiedBy", "LastModifiedDate"] {
            assert!(
                described.is_absent(member),
                "case {case:?}: a ruleset that was only created must report no {member}, got {:?}",
                described.body[member]
            );
        }

        // The listing reports the same ruleset, with the number of rules it holds.
        let listed = list_rulesets(&emulator, "").await;
        let item = listed
            .member("Rulesets")
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item["Name"].as_str() == Some(name))
                    .cloned()
            })
            .unwrap_or(Value::Null);
        assert_eq!(
            item["RuleCount"].as_i64(),
            Some(expected_names.len() as i64),
            "case {case:?}: the listing must count the ruleset's rules, got {item:?}"
        );
        assert_eq!(
            item["TargetArn"].as_str(),
            Some(target.as_str()),
            "case {case:?}: the listing must report the target, got {item:?}"
        );
    }
}

/// A ruleset validates the dataset it is associated with, so a `TargetArn` this account
/// holds no dataset under is refused 404 `ResourceNotFoundException` — naming the dataset
/// the ARN carried — and stores no ruleset; a target that is not a DataBrew dataset ARN at
/// all is a bad input and refused 400 `ValidationException`.
///
/// The rows differ along the way the target fails: a dataset nobody created, one a delete
/// removed, a name that belongs to a resource of another kind, and ARNs that name no
/// dataset of this service at all.
#[tokio::test]
async fn a_ruleset_cannot_be_created_against_a_target_that_does_not_resolve() {
    let emulator = Emulator::new();
    given_dataset(&emulator, "deleted-dataset").await;
    assert_eq!(
        emulator
            .call("DELETE", "/datasets/deleted-dataset", None)
            .await
            .status,
        200,
        "the dataset the delete removes must be deleted"
    );
    // A recipe exists under this name; it is not a dataset.
    assert_eq!(
        emulator
            .call(
                "POST",
                "/recipes",
                Some(json!({
                    "Name": "a-recipe",
                    "Steps": [{"Action": {"Operation": "UPPER_CASE",
                                          "Parameters": {"sourceColumn": "name"}}}],
                })),
            )
            .await
            .status,
        200,
        "the recipe whose name is tried as a dataset's must be created"
    );

    let rules = json!([simple_rule("amount-positive", ":col1 > :val1")]);
    let missing = [
        ("a dataset nobody created", "ghost"),
        ("a dataset a delete removed", "deleted-dataset"),
        ("a recipe's name", "a-recipe"),
        ("a dataset name with a space", "no such dataset"),
    ];
    for (case, dataset) in missing {
        let refused = create_ruleset(
            &emulator,
            "refused-ruleset",
            &dataset_arn(dataset),
            &rules,
            None,
            None,
        )
        .await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected 404, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            refused.error_type
        );
        assert_eq!(
            refused.error_message(),
            format!("Dataset {dataset} was not found"),
            "case {case:?}: unexpected message, got {:?}",
            refused.body
        );
        assert_eq!(
            describe_ruleset(&emulator, "refused-ruleset").await.status,
            404,
            "case {case:?}: the refused create must store no ruleset"
        );
    }

    // A value that is not the ARN of a DataBrew dataset names no dataset to be refused
    // ABOUT, so it is refused as the bad input it is. Each is within the modelled
    // `len 20..2048` of `TargetArn`.
    let not_a_dataset = [
        (
            "a DataBrew recipe's ARN",
            format!("{ARN_PREFIX}recipe/a-recipe"),
        ),
        (
            "a DataBrew ruleset's ARN",
            format!("{ARN_PREFIX}ruleset/other"),
        ),
        (
            "another service's ARN",
            "arn:aws:s3:::a-bucket-of-rows".to_string(),
        ),
        (
            "a DataBrew ARN with no resource name",
            format!("{ARN_PREFIX}dataset/"),
        ),
        (
            "a value that is no ARN at all",
            "not-an-arn-at-all-value".to_string(),
        ),
    ];
    for (case, target) in not_a_dataset {
        let refused =
            create_ruleset(&emulator, "refused-ruleset", &target, &rules, None, None).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            refused.error_type
        );
        assert_eq!(
            describe_ruleset(&emulator, "refused-ruleset").await.status,
            404,
            "case {case:?}: the refused create must store no ruleset"
        );
    }
}

/// `UpdateRuleset` is a PUT carrying the ruleset's whole definition, so it REPLACES the
/// rules and the description with what the request carries — an omitted description
/// leaving the ruleset with none — stamps the last-modified pair, and leaves the name, the
/// ARN, the tags and the dataset the ruleset targets alone.
///
/// The rows differ along how many rules the update carries, whether it carries a
/// description, and how many updates the ruleset has already had.
#[tokio::test]
async fn an_update_replaces_the_definition_and_leaves_the_rest_alone() {
    let emulator = Emulator::new();
    given_dataset(&emulator, "orders").await;
    let name = "updated ruleset";
    let target = dataset_arn("orders");
    let created = create_ruleset(
        &emulator,
        name,
        &target,
        &json!([simple_rule("first", ":col1 > :val1")]),
        Some("as created"),
        Some(json!({"team": "data"})),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the ruleset the updates are applied to must be created, got {} {:?}",
        created.status, created.body
    );

    let updates = [
        (
            "two rules and a description",
            json!([
                simple_rule("alpha", ":col1 is :val1"),
                simple_rule("beta", ":col1 is_not :val1"),
            ]),
            Some("after the first update"),
        ),
        (
            "one rule and no description",
            json!([simple_rule("only", ":col1 < :val1")]),
            None,
        ),
        (
            "three rules and an empty description",
            json!([
                simple_rule("one", ":col1 > :val1"),
                simple_rule("two", ":col1 < :val1"),
                simple_rule("three", ":col1 is :val1"),
            ]),
            Some(""),
        ),
    ];

    for (case, rules, description) in updates {
        let updated = update_ruleset(&emulator, name, &rules, description).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected UpdateRuleset to answer 200, got {} {:?}",
            updated.status, updated.body
        );
        assert_eq!(
            updated.text("Name"),
            name,
            "case {case:?}: the update must answer the ruleset's name, got {:?}",
            updated.body
        );

        let described = describe_ruleset(&emulator, name).await;
        let expected: Vec<String> = rules
            .as_array()
            .unwrap()
            .iter()
            .map(|rule| rule["Name"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            rule_names(&described),
            expected,
            "case {case:?}: the read must serve the rules the update wrote, got {:?}",
            described.body["Rules"]
        );
        match description {
            Some(description) => assert_eq!(
                described.text("Description"),
                description,
                "case {case:?}: unexpected Description, got {:?}",
                described.body["Description"]
            ),
            None => assert!(
                described.is_absent("Description"),
                "case {case:?}: an update carrying no description must leave none, got {:?}",
                described.body["Description"]
            ),
        }
        assert_eq!(
            described.text("LastModifiedBy"),
            CALLER_PRINCIPAL,
            "case {case:?}: expected LastModifiedBy to name the calling principal, got {:?}",
            described.body["LastModifiedBy"]
        );
        assert!(
            described.body["LastModifiedDate"].as_f64().unwrap_or_default()
                >= described.body["CreateDate"].as_f64().unwrap_or_default(),
            "case {case:?}: expected a LastModifiedDate at or after the CreateDate, got {:?} and \
             {:?}",
            described.body["LastModifiedDate"],
            described.body["CreateDate"]
        );
        // What the request carries no member for is not the update's to change.
        assert_eq!(
            described.text("TargetArn"),
            target,
            "case {case:?}: the update must leave the targeted dataset alone, got {:?}",
            described.body["TargetArn"]
        );
        assert_eq!(
            described.member("Tags"),
            json!({"team": "data"}),
            "case {case:?}: the update must leave the tags alone, got {:?}",
            described.body["Tags"]
        );
        assert_eq!(
            described.text("ResourceArn"),
            format!("{ARN_PREFIX}ruleset/{name}"),
            "case {case:?}: the update must leave the ARN alone, got {:?}",
            described.body["ResourceArn"]
        );
    }
}

/// Every lookup of a ruleset this account does not hold is refused 404
/// `ResourceNotFoundException`, in the ruleset sentence DataBrew words WITHOUT a
/// terminating period — the same sentence from the read, the update and the delete,
/// because the wording belongs to the resource kind rather than to the operation.
///
/// The rows differ along the way the name fails to resolve: never created, removed by a
/// delete, and a name that belongs to a resource of another kind.
#[tokio::test]
async fn a_ruleset_that_does_not_resolve_is_refused_by_every_lookup() {
    let emulator = Emulator::new();
    given_dataset(&emulator, "orders").await;
    let rules = json!([simple_rule("first", ":col1 > :val1")]);
    assert_eq!(
        create_ruleset(
            &emulator,
            "deleted-ruleset",
            &dataset_arn("orders"),
            &rules,
            None,
            None
        )
        .await
        .status,
        200,
        "the ruleset the delete removes must be created"
    );
    let deleted = delete_ruleset(&emulator, "deleted-ruleset").await;
    assert_eq!(
        deleted.status, 200,
        "expected DeleteRuleset to answer 200, got {} {:?}",
        deleted.status, deleted.body
    );
    assert_eq!(
        deleted.text("Name"),
        "deleted-ruleset",
        "the delete must answer the name it removed, got {:?}",
        deleted.body
    );

    let cases = [
        ("a ruleset nobody created", "ghost"),
        ("a ruleset a delete removed", "deleted-ruleset"),
        ("a dataset's name", "orders"),
    ];
    for (case, name) in cases {
        for (lookup, reply) in [
            ("DescribeRuleset", describe_ruleset(&emulator, name).await),
            (
                "UpdateRuleset",
                update_ruleset(&emulator, name, &rules, None).await,
            ),
            ("DeleteRuleset", delete_ruleset(&emulator, name).await),
        ] {
            assert_eq!(
                reply.status, 404,
                "case {case:?} ({lookup}): expected 404, got {} {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error_type.as_deref(),
                Some("ResourceNotFoundException"),
                "case {case:?} ({lookup}): expected ResourceNotFoundException, got {:?}",
                reply.error_type
            );
            assert_eq!(
                reply.error_message(),
                format!("Ruleset {name} wasn't found"),
                "case {case:?} ({lookup}): unexpected message, got {:?}",
                reply.body
            );
        }
    }

    // A create that names a ruleset this account already holds conflicts, and the held
    // ruleset is left as it was.
    assert_eq!(
        create_ruleset(
            &emulator,
            "held",
            &dataset_arn("orders"),
            &rules,
            None,
            None
        )
        .await
        .status,
        200,
        "the ruleset the second create conflicts with must be created"
    );
    let conflicted = create_ruleset(
        &emulator,
        "held",
        &dataset_arn("orders"),
        &json!([simple_rule("other", ":col1 < :val1")]),
        None,
        None,
    )
    .await;
    assert_eq!(
        conflicted.status, 409,
        "case \"a name this account already holds\": expected 409, got {} {:?}",
        conflicted.status, conflicted.body
    );
    assert_eq!(
        conflicted.error_type.as_deref(),
        Some("ConflictException"),
        "case \"a name this account already holds\": expected ConflictException, got {:?}",
        conflicted.error_type
    );
    assert_eq!(
        rule_names(&describe_ruleset(&emulator, "held").await),
        vec!["first".to_string()],
        "case \"a name this account already holds\": the refused create must leave the held \
         ruleset alone"
    );
}

/// A ruleset's `TargetArn` names its dataset, and AWS writes a resource in either form —
/// `<type>/<id>` and `<type>:<id>` — so both forms of a dataset ARN resolve the SAME
/// dataset: the create is admitted against a dataset that exists and refused about one that
/// does not, whichever separator the ARN carries.
#[tokio::test]
async fn both_resource_forms_of_a_dataset_arn_name_the_same_dataset() {
    let emulator = Emulator::new();
    given_dataset(&emulator, "orders").await;
    let rules = json!([simple_rule("amount-positive", ":col1 > :val1")]);

    for (case, separator, name) in [
        ("the slash form", '/', "ruleset-slash-form"),
        ("the colon form", ':', "ruleset-colon-form"),
    ] {
        let target = format!("{ARN_PREFIX}dataset{separator}orders");
        let created = create_ruleset(&emulator, name, &target, &rules, None, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateRuleset to answer 200, got {} {:?}",
            created.status, created.body
        );
        assert_eq!(
            describe_ruleset(&emulator, name).await.text("TargetArn"),
            target,
            "case {case:?}: the read must report the target the create carried"
        );

        // And the same form names the missing dataset the refusal is about.
        let missing = format!("{ARN_PREFIX}dataset{separator}ghost");
        let refused = create_ruleset(&emulator, "refused", &missing, &rules, None, None).await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected 404 for a dataset nobody created, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_message(),
            "Dataset ghost was not found",
            "case {case:?}: unexpected message, got {:?}",
            refused.body
        );
    }
}

/// `ListRulesets` reports the rulesets of the account, narrowed to those associated with
/// the dataset a `TargetArn` names, and pages what it reports: a page carries at most the
/// `maxResults` asked for and a token that resumes after it.
///
/// The rows differ along the target asked for — none, each of two datasets a ruleset
/// targets, and one nothing targets — and along the page size.
#[tokio::test]
async fn a_listing_reports_the_rulesets_of_the_target_it_names() {
    let emulator = Emulator::new();
    for dataset in ["orders", "returns", "empty"] {
        given_dataset(&emulator, dataset).await;
    }
    let rules = json!([simple_rule("first", ":col1 > :val1")]);
    for (name, dataset) in [
        ("a-orders", "orders"),
        ("b-returns", "returns"),
        ("c-orders", "orders"),
        ("d-returns", "returns"),
    ] {
        assert_eq!(
            create_ruleset(&emulator, name, &dataset_arn(dataset), &rules, None, None)
                .await
                .status,
            200,
            "the ruleset {name} the listing reports must be created"
        );
    }

    let cases = [
        (
            "no target: every ruleset of the account",
            String::new(),
            vec!["a-orders", "b-returns", "c-orders", "d-returns"],
        ),
        (
            "the first dataset's ARN",
            format!("targetArn={}", label(&dataset_arn("orders"))),
            vec!["a-orders", "c-orders"],
        ),
        (
            "the second dataset's ARN",
            format!("targetArn={}", label(&dataset_arn("returns"))),
            vec!["b-returns", "d-returns"],
        ),
        (
            "a dataset no ruleset targets",
            format!("targetArn={}", label(&dataset_arn("empty"))),
            Vec::new(),
        ),
    ];
    for (case, query, expected) in cases {
        let listed = list_rulesets(&emulator, &query).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected ListRulesets to answer 200, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case:?}: unexpected listing, got {:?}",
            listed.body["Rulesets"]
        );
        assert!(
            listed.is_absent("NextToken"),
            "case {case:?}: a listing that served everything must carry no token, got {:?}",
            listed.body["NextToken"]
        );
    }

    // A page carries at most what was asked for, and the token resumes after it.
    let first = list_rulesets(&emulator, "maxResults=2").await;
    assert_eq!(
        listed_names(&first),
        vec!["a-orders", "b-returns"],
        "case \"the first page of two\": unexpected page, got {:?}",
        first.body["Rulesets"]
    );
    let token = first.text("NextToken");
    assert!(
        !token.is_empty(),
        "case \"the first page of two\": expected a NextToken, got {:?}",
        first.body
    );
    let second = list_rulesets(&emulator, &format!("maxResults=2&nextToken={token}")).await;
    assert_eq!(
        listed_names(&second),
        vec!["c-orders", "d-returns"],
        "case \"the page after the token\": unexpected page, got {:?}",
        second.body["Rulesets"]
    );
    assert!(
        second.is_absent("NextToken"),
        "case \"the page after the token\": the last page must carry no token, got {:?}",
        second.body["NextToken"]
    );
}
