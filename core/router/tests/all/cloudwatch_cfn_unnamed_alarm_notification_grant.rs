// SPDX-License-Identifier: CC0-1.0

//! The GRANT that decides a CloudFormation-deployed alarm's notification, over an estate whose
//! queue, topic and alarm all carry the physical names CloudFormation generated for them.
//!
//! The RULE under test: **publishing an alarm's notification to the SNS topic its `AlarmActions`
//! names is a cross-service request made as the `cloudwatch.amazonaws.com` service principal, so
//! the document in force on the DESTINATION topic decides it: the notification is handed to the
//! topic's subscriptions only where that document allows the publish action for that principal on
//! that topic, and a document that states no such grant withholds it — whoever wrote the document,
//! an `AWS::SNS::TopicPolicy` a stack declared included, which REPLACES the policy the topic came
//! up with. A withheld publish reaches no subscriber and is accounted for in the alarm's own
//! history as the authorization failure it was. None of that turns on what the estate's resources
//! are NAMED.**
//!
//! Sources: "the actions to execute when this alarm transitions to the ALARM state from any other
//! state. Each action is specified as an Amazon Resource Name (ARN). Valid Values: Amazon SNS
//! actions: arn:aws:sns:region:account-id:sns-topic-name"
//! (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="AlarmActions",model_path="services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`)
//! and the `SetAlarmState` documentation quoted by
//! [`crate::cloudwatch_cfn_generated_alarm_notification_envelope`], whose module header states the
//! whole rule and whose estate driver this suite runs on.
//!
//! The rows differ along the grant the declared document makes: no document at all (so the one the
//! topic came up with stands), a least-privilege action list that omits the publish, that same
//! list with the publish added, and the publish granted through an action wildcard. Between the
//! two least-privilege rows the ACTION SET is the only difference there is — same principal, same
//! resource, same everything else — so what decides them is the grant and not the mere presence of
//! a declared document.
//!
//! Every estate is deployed before any alarm is forced, so each row's alarm is forced with every
//! other row's estate already standing: the position a client that deploys a control stack and a
//! restricted one beside it is in. The withholding row is forced FIRST, so a refusal taken for one
//! alarm is in the dispatcher's hands before any row expecting a delivery is forced at all, and
//! each row's own `Action` history item is read before its queue, so a queue holding nothing is an
//! absence rather than a delivery still in flight.

use crate::cloudwatch_cfn_generated_alarm_notification_envelope::{
    arrived_until, assert_envelope, deploy, force_into_alarm, router, settled_action_record,
    Deployed, Grant, Row,
};

/// How the alarm's history words a publish no document allowed, as the recorded `error` carries
/// it: the action that was refused.
const REFUSED_ACTION: &str = "not authorized to perform: SNS:Publish";

/// RULE: a deployed alarm's notification reaches the queue subscribed to its topic only where the
/// document in force on that topic grants the publish for this service principal, and a withheld
/// publish is recorded in the alarm's own history instead — whatever the estate's generated names.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_declared_topic_policys_grant_decides_an_unnamed_deployed_alarms_notification() {
    let rows = [
        Row {
            case: "a stack declaring no topic policy, so the one the topic came up with stands",
            suffix: "grant-undeclared",
            named: false,
            grant: Grant::Undeclared,
        },
        Row {
            case: "a least-privilege action list that omits the publish",
            suffix: "grant-without-publish",
            named: false,
            grant: Grant::WithoutPublish,
        },
        Row {
            case: "that same action list with the publish added",
            suffix: "grant-with-publish",
            named: false,
            grant: Grant::WithPublish,
        },
        Row {
            case: "every action of the service granted through an action wildcard",
            suffix: "grant-wildcard",
            named: false,
            grant: Grant::Wildcard,
        },
    ];

    let router = router();
    let mut deployments: Vec<Deployed> = Vec::new();
    for row in &rows {
        deployments.push(deploy(&router, row).await);
    }

    // The withholding rows first, then the ones that expect a delivery.
    let withheld = rows
        .iter()
        .zip(&deployments)
        .filter(|(row, _)| row.grant.delivered() == 0);
    let delivered = rows
        .iter()
        .zip(&deployments)
        .filter(|(row, _)| row.grant.delivered() > 0);
    for (row, estate) in withheld.chain(delivered) {
        force_into_alarm(&router, row.case, &estate.alarm).await;
    }

    // And the rows that expect a delivery are READ first: their notification is the barrier that
    // makes a row expecting nothing an absence rather than a delivery still in flight.
    let delivered = rows
        .iter()
        .zip(&deployments)
        .filter(|(row, _)| row.grant.delivered() > 0);
    let withheld = rows
        .iter()
        .zip(&deployments)
        .filter(|(row, _)| row.grant.delivered() == 0);
    for (row, estate) in delivered.chain(withheld) {
        let case = row.case;
        let wanted = row.grant.delivered();
        let record = settled_action_record(&router, case, &estate.alarm).await;
        let held = arrived_until(&router, case, &estate.queue_url, wanted).await;
        assert_eq!(
            held.len(),
            wanted,
            "case {case:?}: expected {wanted} notification(s) on the subscribed queue, got \
             {held:?}"
        );
        if wanted == 0 {
            // Nothing arrived, and the alarm's own history says WHY: the publish was refused for
            // this service principal on this topic, so a client can tell a withheld notification
            // from one that was never owed.
            assert_eq!(
                record["actionState"].as_str(),
                Some("Failed"),
                "case {case:?}: a withheld action is recorded as Failed, got {record}"
            );
            let error = record["error"].as_str().unwrap_or_default();
            assert!(
                error.contains(REFUSED_ACTION) && error.contains(&estate.topic_arn),
                "case {case:?}: the recorded error must name the refused publish and the topic \
                 {:?}, got {error:?}",
                estate.topic_arn
            );
            continue;
        }
        assert_eq!(
            record["actionState"].as_str(),
            Some("Succeeded"),
            "case {case:?}: an executed action is recorded as Succeeded, got {record}"
        );
        assert_envelope(case, &held[0], estate);
    }
}
