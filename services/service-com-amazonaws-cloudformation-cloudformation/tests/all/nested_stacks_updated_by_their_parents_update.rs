// SPDX-License-Identifier: CC0-1.0

//! What a parent stack's UPDATE does to the nested stacks it declares, end to end over the
//! awsQuery wire.
//!
//! RULE: an update of a stack is an update of every stack its `AWS::CloudFormation::Stack`
//! resources declare. Each child is put through an update of its own — whether the template
//! and the parameters it is handed are a revision or exactly the ones it already carries — so
//! once the deployment has settled EVERY stack of the hierarchy reports `UPDATE_COMPLETE` and
//! a `LastUpdatedTime`, under the stack id it already had and with nothing about it replaced:
//! the resources of a child the deployment merely restated keep the physical identities they
//! had.
//!
//! What that leaves a client able to tell is whether a deployment reached every stack of a
//! tree: a child still reporting the status its own CREATION ended in is one no later
//! deployment of its parent reconciled.
//!
//! The rows differ along what the rule generalises over: WHICH stacks of the tree the
//! deployment states differently (one of two siblings, and none of them at all — only a
//! resource of the parent's own), and the SHAPE the untouched stacks sit in (two siblings at
//! one level, and a chain two levels deep, where the level below an untouched child is
//! untouched too).
//!
//! The other half of the rule has a case of its own: what a child takes from its parent's
//! deployment is not what a CLIENT may ask of a stack, so a client restating a parent exactly
//! as it stands is still refused "No updates are to be performed." and nothing of the tree is
//! deployed for it.
//!
//! Every observation is one a client makes over a service's own wire: the stack operations
//! through CloudFormation's awsQuery endpoint, the topic the producing child created read back
//! through Amazon SNS's own `GetTopicAttributes`, and the parameter the consuming child created
//! out of what was passed down read back through AWS Systems Manager's own `GetParameter`.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::dynamic_references::ssm;
use crate::harness::{
    call, create_stack, member, physical_resource_id, router_with_engine, settled_stack, xml_text,
    REGION,
};
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::stack_lifecycle::sns;
use crate::stack_outputs::{output_for, wire_outputs};
use crate::template_by_reference::{create_staging_bucket, stage};

/// The staged keys of the child templates: the producing child's two revisions, the consuming
/// child's, and the middle level of the chain row.
const PRODUCER_FIRST: &str = "parent-update-producer-v1.json";
const PRODUCER_SECOND: &str = "parent-update-producer-v2.json";
const CONSUMER: &str = "parent-update-consumer.json";
const MIDDLE: &str = "parent-update-middle.json";

/// The logical ids the templates of this suite declare: the parent's own resource, the
/// producing and consuming nested stacks of the sibling rows, the middle level of the chain
/// row and the nested stack that level declares.
const OWN: &str = "Own";
const PRODUCER: &str = "Producer";
const CONSUMER_ID: &str = "Consumer";
const MIDDLE_ID: &str = "Middle";
const DEEPEST: &str = "Deepest";

/// The output key the stack holding the topic publishes, and the one the consuming child
/// publishes for the parameter it created.
const TOPIC_ARN: &str = "TopicArn";
const HELD_NAME: &str = "HeldName";

/// The `DisplayName` the producing child's topic carries as created, and the one its REVISED
/// template states — the one thing a revision of that child changes.
const DISPLAY_FIRST: &str = "the first display name";
const DISPLAY_SECOND: &str = "the second display name";

/// The value the parent's OWN resource holds as created, and the one the revision states.
const OWN_FIRST: &str = "held-by-the-parent-first";
const OWN_SECOND: &str = "held-by-the-parent-second";

/// The producing child's template: one topic, and the output a sibling is wired to.
fn producer_template(display_name: &str) -> String {
    json!({
        "Resources": {
            "Topic": {
                "Type": "AWS::SNS::Topic",
                "Properties": {"DisplayName": display_name}
            }
        },
        "Outputs": {TOPIC_ARN: {"Value": {"Ref": "Topic"}}}
    })
    .to_string()
}

/// The consuming child's template: it takes what the parent passes down as a `String`
/// parameter and really creates a resource out of it, so what the parent resolved is readable
/// in the service that owns that resource.
fn consumer_template() -> String {
    json!({
        "Parameters": {"Wired": {"Type": "String"}, "Label": {"Type": "String"}},
        "Resources": {
            "Held": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": {"Ref": "Label"},
                    "Type": "String",
                    "Value": {"Ref": "Wired"}
                }
            }
        },
        "Outputs": {HELD_NAME: {"Value": {"Ref": "Held"}}}
    })
    .to_string()
}

/// The middle level of the chain row: a stack whose only resource is the stack below it, which
/// is where that row's topic lives.
fn middle_template() -> String {
    json!({
        "Resources": {
            DEEPEST: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": staged_url(PRODUCER_FIRST)}
            }
        },
        "Outputs": {
            TOPIC_ARN: {"Value": {"Fn::GetAtt": [DEEPEST, format!("Outputs.{TOPIC_ARN}")]}}
        }
    })
    .to_string()
}

/// The shape of the hierarchy one row deploys.
#[derive(Debug, Clone, Copy)]
enum Shape {
    /// Two SIBLING children at one level: a producer holding the topic, and a consumer wired
    /// to the output it publishes.
    Siblings,
    /// One child holding a child of its OWN, so the level below an untouched child is
    /// untouched too.
    Chain,
}

/// What the second deployment states differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Changed {
    /// The producing child's own template: the one child of the tree whose rendered template
    /// moved, its siblings' being exactly what they were.
    TheProducersTemplate,
    /// A resource of the PARENT's own alone: no child's declaration or template moved at all.
    TheParentsResource,
}

/// One row: the hierarchy a parent deploys, and what its second deployment changes.
struct Row {
    case: &'static str,
    stack: &'static str,
    shape: Shape,
    changed: Changed,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape of the defect: a producer/consumer pair, re-deployed with
            // only the producer changed.
            case: "two siblings, only the producer's template changed",
            stack: "parent-update-producer-only",
            shape: Shape::Siblings,
            changed: Changed::TheProducersTemplate,
        },
        Row {
            case: "two siblings, nothing but a resource of the parent's own changed",
            stack: "parent-update-parent-only",
            shape: Shape::Siblings,
            changed: Changed::TheParentsResource,
        },
        Row {
            case: "a chain two levels deep, nothing but a resource of the parent's own changed",
            stack: "parent-update-chain",
            shape: Shape::Chain,
            changed: Changed::TheParentsResource,
        },
    ]
}

impl Row {
    /// The name Systems Manager holds the parameter the parent's OWN resource creates under,
    /// which is also what says WHICH row a read of that service is about.
    fn own_name(&self) -> String {
        format!("/{}/own", self.stack)
    }

    /// ...and the name the consuming child holds its own parameter under.
    fn label(&self) -> String {
        format!("/{}/wired", self.stack)
    }

    /// The `DisplayName` the topic of this row carries after the deployment named by
    /// `revised`: only a row that revises the producing child's template moves it.
    fn display_name(&self, revised: bool) -> &'static str {
        if revised && self.changed == Changed::TheProducersTemplate {
            DISPLAY_SECOND
        } else {
            DISPLAY_FIRST
        }
    }

    /// The value the parent's own resource holds after that deployment.
    fn own_value(&self, revised: bool) -> &'static str {
        if revised && self.changed == Changed::TheParentsResource {
            OWN_SECOND
        } else {
            OWN_FIRST
        }
    }

    /// The parent's template for one of the two deployments: its own resource, and the nested
    /// stacks of its shape.
    fn parent_template(&self, revised: bool) -> String {
        let mut resources = Map::new();
        resources.insert(
            OWN.to_string(),
            json!({
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": self.own_name(),
                    "Type": "String",
                    "Value": self.own_value(revised)
                }
            }),
        );
        match self.shape {
            Shape::Siblings => {
                let producer_key = if revised && self.changed == Changed::TheProducersTemplate {
                    PRODUCER_SECOND
                } else {
                    PRODUCER_FIRST
                };
                resources.insert(
                    PRODUCER.to_string(),
                    json!({
                        "Type": STACK_RESOURCE_TYPE,
                        "Properties": {"TemplateURL": staged_url(producer_key)}
                    }),
                );
                resources.insert(
                    CONSUMER_ID.to_string(),
                    json!({
                        "Type": STACK_RESOURCE_TYPE,
                        "Properties": {
                            "TemplateURL": staged_url(CONSUMER),
                            "Parameters": {
                                "Wired": {
                                    "Fn::GetAtt": [PRODUCER, format!("Outputs.{TOPIC_ARN}")]
                                },
                                "Label": self.label()
                            }
                        }
                    }),
                );
            }
            Shape::Chain => {
                resources.insert(
                    MIDDLE_ID.to_string(),
                    json!({
                        "Type": STACK_RESOURCE_TYPE,
                        "Properties": {"TemplateURL": staged_url(MIDDLE)}
                    }),
                );
            }
        }
        json!({"Resources": resources}).to_string()
    }

    /// Whether this row's tree carries a consuming child, which is what a read of the
    /// parameter it created is about.
    fn has_a_consumer(&self) -> bool {
        matches!(self.shape, Shape::Siblings)
    }
}

/// Every stack of one row's hierarchy, the parent first, each named by what it is: a child is
/// the `PhysicalResourceId` the stack above it reports for its nested-stack resource, which is
/// the documented way to follow a parent to the stack it provisioned.
async fn hierarchy(case: &str, router: &MultiServiceRouter, row: &Row) -> Vec<(String, String)> {
    let mut stacks = vec![("the parent".to_string(), row.stack.to_string())];
    match row.shape {
        Shape::Siblings => {
            for (what, logical_id) in [
                ("the producing sibling", PRODUCER),
                ("the consuming sibling", CONSUMER_ID),
            ] {
                stacks.push((
                    what.to_string(),
                    physical_resource_id(router, case, row.stack, logical_id).await,
                ));
            }
        }
        Shape::Chain => {
            let middle = physical_resource_id(router, case, row.stack, MIDDLE_ID).await;
            let deepest = physical_resource_id(router, case, &middle, DEEPEST).await;
            stacks.push(("the child".to_string(), middle));
            stacks.push(("the grandchild".to_string(), deepest));
        }
    }
    stacks
}

/// What one stack of the tree reports once it has settled: its status, its stack id and
/// whether it reports a `LastUpdatedTime` at all.
#[derive(Debug, Clone)]
struct Reported {
    what: String,
    status: String,
    stack_id: String,
    last_updated: Option<String>,
    body: String,
}

/// Poll every stack of the hierarchy to a settled status and report what each one says.
async fn reported(case: &str, router: &MultiServiceRouter, row: &Row) -> Vec<Reported> {
    let mut answers = Vec::new();
    for (what, stack) in hierarchy(case, router, row).await {
        let body = settled_stack(case, router, REGION, &stack).await;
        assert!(
            !body.is_empty(),
            "case {case:?}: DescribeStacks({stack}) must answer for {what}"
        );
        answers.push(Reported {
            what,
            status: xml_text(&body, "StackStatus").unwrap_or_default(),
            stack_id: xml_text(&body, "StackId").unwrap_or_default(),
            last_updated: xml_text(&body, "LastUpdatedTime"),
            body,
        });
    }
    answers
}

/// The identity of the topic this row's tree created, read off the outputs of whichever stack
/// of it publishes that key — the producing sibling in one shape, the deepest level in the
/// other.
fn topic_arn(case: &str, answers: &[Reported]) -> String {
    answers
        .iter()
        .filter_map(|answer| {
            output_for(&wire_outputs(&answer.body), TOPIC_ARN)
                .and_then(|output| output.value.clone())
        })
        .next()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: one stack of the tree must publish {TOPIC_ARN:?}, got {:?}",
                answers
                    .iter()
                    .map(|answer| (answer.what.clone(), answer.body.clone()))
                    .collect::<Vec<_>>()
            )
        })
}

/// The `DisplayName` Amazon SNS reports for the topic the tree created — the service that OWNS
/// it, so a change the deployment carried through really landed there.
async fn display_name_in_sns(case: &str, router: &MultiServiceRouter, arn: &str) -> String {
    let (code, body) = sns(router, "GetTopicAttributes", &[("TopicArn", arn)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: Amazon SNS must answer for {arn}, got {code} {body}"
    );
    crate::harness::xml_blocks(&body, "entry")
        .iter()
        .filter_map(|entry| {
            Some((
                xml_text(entry, "key")?,
                xml_text(entry, "value").unwrap_or_default(),
            ))
        })
        .find(|(name, _)| name == "DisplayName")
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("case {case:?}: SNS reports no DisplayName for {arn}: {body}"))
}

/// The value Systems Manager holds under `name`, or `None` where it holds no such parameter.
async fn parameter_value(router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (code, body) = ssm(router, "GetParameter", &json!({"Name": name})).await;
    if code != 200 {
        return None;
    }
    body.pointer("/Parameter/Value")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The output value one stack of the tree published under `key`.
fn published(answers: &[Reported], what: &str, key: &str) -> Option<String> {
    answers
        .iter()
        .find(|answer| answer.what == what)
        .and_then(|answer| {
            output_for(&wire_outputs(&answer.body), key).and_then(|output| output.value.clone())
        })
}

#[tokio::test]
async fn a_parents_update_updates_every_nested_stack_it_declares() {
    let (router, _engine) = router_with_engine();
    create_staging_bucket(&router).await;
    stage(&router, PRODUCER_FIRST, &producer_template(DISPLAY_FIRST)).await;
    stage(&router, PRODUCER_SECOND, &producer_template(DISPLAY_SECOND)).await;
    stage(&router, CONSUMER, &consumer_template()).await;
    stage(&router, MIDDLE, &middle_template()).await;

    for row in rows() {
        let case = row.case;
        let (code, body) =
            create_stack(&router, row.stack, &row.parent_template(false), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {body}"
        );

        // The premise: the whole tree came up, and NOTHING of it has been updated — every
        // stack rests in the status its creation ended in and reports no `LastUpdatedTime`.
        let created = reported(case, &router, &row).await;
        for answer in &created {
            assert_eq!(
                answer.status,
                status::CREATE_COMPLETE,
                "case {case:?}: expected {} created, got {:?} in {}",
                answer.what,
                answer.status,
                answer.body
            );
            assert_eq!(
                answer.last_updated, None,
                "case {case:?}: a stack nothing has updated reports no LastUpdatedTime, got \
                 {:?} for {}",
                answer.last_updated, answer.what
            );
        }
        let created_arn = topic_arn(case, &created);
        assert_eq!(
            display_name_in_sns(case, &router, &created_arn).await,
            row.display_name(false),
            "case {case:?}: this case's premise is the topic as the first deployment created it"
        );
        if row.has_a_consumer() {
            assert_eq!(
                parameter_value(&router, &row.label()).await.as_deref(),
                Some(created_arn.as_str()),
                "case {case:?}: the consuming sibling must have been created with what its \
                 sibling published"
            );
        }

        // The second deployment, which states differently exactly what this row changes.
        let (code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", row.stack),
                member("TemplateBody", &row.parent_template(true)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must be accepted, got {code} {body}"
        );

        // THE RULE: every stack of the tree took an update of its own — the ones this
        // deployment restated unchanged included — under the stack id it already had.
        let updated = reported(case, &router, &row).await;
        for answer in &updated {
            assert_eq!(
                answer.status,
                status::UPDATE_COMPLETE,
                "case {case:?}: expected {} to report {} after its parent's update, got {:?} \
                 in {}",
                answer.what,
                status::UPDATE_COMPLETE,
                answer.status,
                answer.body
            );
            assert!(
                answer.last_updated.is_some(),
                "case {case:?}: expected {} to report a LastUpdatedTime after the update, got \
                 {}",
                answer.what,
                answer.body
            );
        }
        let before: Vec<(String, String)> = created
            .iter()
            .map(|answer| (answer.what.clone(), answer.stack_id.clone()))
            .collect();
        let after: Vec<(String, String)> = updated
            .iter()
            .map(|answer| (answer.what.clone(), answer.stack_id.clone()))
            .collect();
        assert_eq!(
            after, before,
            "case {case:?}: expected the same stacks under the same ids, got {after:?} after \
             {before:?}"
        );

        // ...and nothing was replaced by it: the resources of the tree keep the identities
        // they had, with the one change this row asked for in force in the service that owns
        // the resource it was asked of.
        let updated_arn = topic_arn(case, &updated);
        assert_eq!(
            updated_arn, created_arn,
            "case {case:?}: expected the topic to keep its identity across the update, got \
             {updated_arn:?} after {created_arn:?}"
        );
        assert_eq!(
            display_name_in_sns(case, &router, &updated_arn).await,
            row.display_name(true),
            "case {case:?}: expected Amazon SNS to report the display name the deployment \
             asked for"
        );
        assert_eq!(
            parameter_value(&router, &row.own_name()).await.as_deref(),
            Some(row.own_value(true)),
            "case {case:?}: expected the parent's own resource to hold what the deployment \
             asked for"
        );
        if row.has_a_consumer() {
            assert_eq!(
                parameter_value(&router, &row.label()).await.as_deref(),
                Some(updated_arn.as_str()),
                "case {case:?}: expected the consuming sibling's parameter to be the one it \
                 held, with the value its sibling still publishes"
            );
            assert_eq!(
                published(&updated, "the consuming sibling", HELD_NAME).as_deref(),
                Some(row.label().as_str()),
                "case {case:?}: expected the consuming sibling to publish the parameter it \
                 created, got {updated:?}"
            );
        }
    }
}

/// The other half of the rule, which is what keeps it from being "every update is carried
/// out": what a child takes from its PARENT's deployment is not what a CLIENT may ask of a
/// stack. A client that restates a parent exactly as it now stands is refused, in
/// CloudFormation's own words, and the deployment it asked for does not happen — the tree is
/// left reporting the deployment it last took part in.
#[tokio::test]
async fn a_clients_own_restatement_of_a_parent_is_still_refused() {
    let (router, _engine) = router_with_engine();
    create_staging_bucket(&router).await;
    stage(&router, PRODUCER_FIRST, &producer_template(DISPLAY_FIRST)).await;
    stage(&router, PRODUCER_SECOND, &producer_template(DISPLAY_SECOND)).await;
    stage(&router, CONSUMER, &consumer_template()).await;

    let case = "a client restating the parent it already deployed";
    let row = Row {
        case,
        stack: "parent-update-restated",
        shape: Shape::Siblings,
        changed: Changed::TheProducersTemplate,
    };
    let (code, body) = create_stack(&router, row.stack, &row.parent_template(false), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must be accepted, got {code} {body}"
    );
    let created = reported(case, &router, &row).await;
    for answer in &created {
        assert_eq!(
            answer.status,
            status::CREATE_COMPLETE,
            "case {case:?}: expected {} created, got {:?} in {}",
            answer.what,
            answer.status,
            answer.body
        );
    }

    // The same template, the same parameters, the same configuration: there is nothing for
    // this request to deploy.
    let (code, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", row.stack),
            member("TemplateBody", &row.parent_template(false)),
        ],
    )
    .await;
    assert_eq!(
        code, 400,
        "case {case:?}: a client's no-op update must be refused, got {code} {body}"
    );
    assert_eq!(
        xml_text(&body, "Message").as_deref(),
        Some("No updates are to be performed."),
        "case {case:?}: expected CloudFormation's own refusal, got {body}"
    );

    // ...and nothing was deployed for it: every stack of the tree still reports what it did
    // before the refused request.
    let after = reported(case, &router, &row).await;
    for answer in &after {
        assert_eq!(
            answer.status,
            status::CREATE_COMPLETE,
            "case {case:?}: a refused update deploys nothing, so {} must be unchanged, got \
             {:?} in {}",
            answer.what,
            answer.status,
            answer.body
        );
        assert_eq!(
            answer.last_updated, None,
            "case {case:?}: a refused update leaves {} with no LastUpdatedTime, got {:?}",
            answer.what, answer.last_updated
        );
    }
}
