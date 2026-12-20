// SPDX-License-Identifier: CC0-1.0

//! A selected vault notification reaches the native SNS subscriber once.
//! The negative cases still settle the same job and keep the topic readable.

use crate::job_state_change_events::{
    delivered, delivered_at_least, emulator_with_engine, given_unpolicied_queue, set_queue_policy,
};
use crate::plan_and_selection_refusals::create_role;
use crate::recovery_point_state_change_events::{element, sns};
use crate::vault_and_backup_job::{create_vault, settled_backup_job, start_job, string_at, REGION};
use crate::vault_notifications::put_notifications;
use serde_json::json;

#[tokio::test]
async fn backup_job_transitions_respect_the_vault_mask_and_topic_policy() {
    for (event, principal, expected) in [
        ("BACKUP_JOB_FAILED", "backup.amazonaws.com", true),
        ("BACKUP_JOB_SUCCESSFUL", "backup.amazonaws.com", false),
        ("BACKUP_JOB_FAILED", "events.amazonaws.com", false),
    ] {
        let (mut router, engine) = emulator_with_engine();
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                engine.clone(),
            ),
        );
        router.register_service(
            service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(engine),
        );
        let name = "vault-alerts";
        assert_eq!(create_vault(&router, name, "{}").await.0, 200);
        let (url, arn) = given_unpolicied_queue(&router, event, "inbox").await;
        let topic = element(
            &sns(&router, "CreateTopic", &[("Name", "vault-alerts")]).await,
            "TopicArn",
        );
        let grant = |action: &str, service: &str, resource: &str| {
            json!({"Version":"2012-10-17",
            "Statement":[{"Effect":"Allow","Principal":{"Service":service},"Action":action,"Resource":resource}]}).to_string()
        };
        set_queue_policy(
            &router,
            event,
            &url,
            &grant("sqs:SendMessage", "sns.amazonaws.com", &arn),
        )
        .await;
        sns(
            &router,
            "SetTopicAttributes",
            &[
                ("TopicArn", &topic),
                ("AttributeName", "Policy"),
                ("AttributeValue", &grant("sns:Publish", principal, &topic)),
            ],
        )
        .await;
        sns(
            &router,
            "Subscribe",
            &[
                ("TopicArn", &topic),
                ("Protocol", "sqs"),
                ("Endpoint", &arn),
            ],
        )
        .await;
        assert_eq!(
            put_notifications(&router, name, &topic, &[event]).await.0,
            200
        );
        let trust =
            json!({"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeRole",
            "Principal":{"Service":"backup.amazonaws.com"}}]})
            .to_string();
        let role = create_role(&router, "/", "alerts-job", &trust).await;
        let resource = engine::emulator_arn("dynamodb", REGION, "table/orders-bare");
        let body =
            json!({"BackupVaultName":name,"IamRoleArn":role,"ResourceArn":resource}).to_string();
        let (status, result) = start_job(&router, &body).await;
        assert_eq!(status, 200, "{result}");
        let id = string_at(&result, "BackupJobId");
        assert_eq!(
            settled_backup_job(&router, event, &id).await["State"],
            "FAILED"
        );
        if expected {
            let notices = delivered_at_least(&router, event, &url, 1).await;
            assert_eq!(notices.len(), 1);
            let notice = &notices[0];
            assert_eq!(notice["TopicArn"], topic);
            let message = string_at(notice, "Message");
            assert!(message.contains(&id) && message.contains(&resource));
            for (key, value) in [
                ("EventType", "BACKUP_JOB"),
                ("State", "FAILED"),
                ("Id", id.as_str()),
            ] {
                assert_eq!(notice["MessageAttributes"][key]["Value"], value);
            }
        }
        assert_eq!(
            settled_backup_job(&router, event, &id).await["State"],
            "FAILED"
        );
        assert!(delivered(&router, event, &url).await.is_empty());
    }
}
