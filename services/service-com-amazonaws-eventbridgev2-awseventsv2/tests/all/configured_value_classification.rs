// SPDX-License-Identifier: CC0-1.0

//! A configured value of a target's parameters block: a LITERAL or a JSONata
//! EXPRESSION, and which of the two a value is.
//!
//! RULE: every string member of a target's parameters block "accepts a literal
//! or a JSONata expression (e.g. `{% $events.Data.executionName %}`)"
//! (`smithy_query(query="shape", shape="StepFunctionsParameters")`), and the
//! language delimits ONE expression with `{%` and `%}`, so a value is an
//! expression exactly when those delimiters enclose the WHOLE value — such a
//! value has to be a text the language admits, and a create or update carrying
//! one it does not is refused `InvalidInputException` (400) naming the member.
//! Every other value is the literal it is written as and is accepted as it
//! stands, including one that merely EMBEDS the delimiters inside surrounding
//! text: the language splices no produced value into text around it, so such a
//! value is text.
//!
//! The rows span what the rule generalises over: where the delimiters sit in the
//! value (around the whole of it, embedded in text, opening it only, closing it
//! only, absent), whether the enclosed text parses, and which member of which
//! parameters block carries it — so the classification is one rule across the
//! blocks rather than a case of the member the report was filed about.

use engine::InMemoryEngine;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::describe_subscriber::DescribeSubscriber;
use eventsv2::ops::types::{
    DescribeSubscriberInput, InvokeConfiguration, SnsParameters, SqsParameters,
    StepFunctionsParameters,
};

use crate::modelled_input_refusal::{
    create_subscriber, fresh_client_token, refusal, rendered, Wire, INVALID_INPUT_EXCEPTION,
    REGION,
};
use crate::webhook_event_source::ACCOUNT;

/// An X-Ray trace header with an expression EMBEDDED in it, the form a client
/// splices a value into surrounding text with — a literal, because the
/// delimiters enclose only part of the value.
const EMBEDDED_IN_TEXT: &str =
    "Root=1-5759e988-bd862e3fe1be46a994272793;Sampled=0;Note=run-{% $events[0].x %}-end";

/// Which parameters block a row's value is carried in, and the member path a
/// refusal names it by.
#[derive(Clone, Copy)]
enum Member {
    /// `StepFunctionsParameters$TraceHeader`, on a state-machine target.
    StateMachineTraceHeader,
    /// `StepFunctionsParameters$Name`, on the same target.
    StateMachineName,
    /// `SqsParameters$MessageGroupId`, on a queue target.
    QueueGroupId,
    /// `SnsParameters$Subject`, on a topic target.
    TopicSubject,
}

impl Member {
    /// The member path a refusal of this member opens with.
    fn path(self) -> &'static str {
        match self {
            Self::StateMachineTraceHeader => "StepFunctionsParameters.TraceHeader",
            Self::StateMachineName => "StepFunctionsParameters.Name",
            Self::QueueGroupId => "SqsParameters.MessageGroupId",
            Self::TopicSubject => "SnsParameters.Subject",
        }
    }

    /// The `InvokeConfiguration` carrying `value` in this member, on the target
    /// that takes the block it belongs to.
    fn configured(self, role_arn: &str, value: &str) -> InvokeConfiguration {
        let mut configuration = InvokeConfiguration {
            role_arn: role_arn.to_string(),
            ..Default::default()
        };
        match self {
            Self::StateMachineTraceHeader => {
                configuration.target_arn =
                    format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:classified");
                configuration.step_functions_parameters = Some(StepFunctionsParameters {
                    trace_header: Some(value.to_string()),
                    ..Default::default()
                });
            }
            Self::StateMachineName => {
                configuration.target_arn =
                    format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:classified");
                configuration.step_functions_parameters = Some(StepFunctionsParameters {
                    name: Some(value.to_string()),
                    ..Default::default()
                });
            }
            Self::QueueGroupId => {
                configuration.target_arn = format!("arn:aws:sqs:{REGION}:{ACCOUNT}:classified");
                configuration.sqs_parameters = Some(SqsParameters {
                    message_group_id: Some(value.to_string()),
                    ..Default::default()
                });
            }
            Self::TopicSubject => {
                configuration.target_arn = format!("arn:aws:sns:{REGION}:{ACCOUNT}:classified");
                configuration.sns_parameters = Some(SnsParameters {
                    subject: Some(value.to_string()),
                    ..Default::default()
                });
            }
        }
        configuration
    }

    /// The value this member reads back off the created subscriber.
    fn read_back(self, configuration: &InvokeConfiguration) -> Option<String> {
        match self {
            Self::StateMachineTraceHeader => configuration
                .step_functions_parameters
                .as_ref()
                .and_then(|parameters| parameters.trace_header.clone()),
            Self::StateMachineName => configuration
                .step_functions_parameters
                .as_ref()
                .and_then(|parameters| parameters.name.clone()),
            Self::QueueGroupId => configuration
                .sqs_parameters
                .as_ref()
                .and_then(|parameters| parameters.message_group_id.clone()),
            Self::TopicSubject => configuration
                .sns_parameters
                .as_ref()
                .and_then(|parameters| parameters.subject.clone()),
        }
    }
}

/// The whole `Message` of the refusal a value the delimiters enclose but the
/// language does not admit is answered with, written out here so this suite pins
/// the sentence a client reads.
fn not_an_expression(path: &str) -> String {
    format!(
        "{path} is not a valid JSONata expression. It must be wrapped in {{% %}} delimiters and \
         parse as JSONata."
    )
}

#[tokio::test]
async fn a_configured_value_is_an_expression_only_when_the_delimiters_enclose_it() {
    let wire = Wire::new();
    let bus = wire
        .active_bus("the bus every row is created on", "classified-bus")
        .await;

    // (case, the member the value is carried in, the value, whether the create
    // is served)
    let rows: [(&str, Member, &str, bool); 12] = [
        (
            "an expression embedded in surrounding text",
            Member::StateMachineTraceHeader,
            EMBEDDED_IN_TEXT,
            true,
        ),
        (
            "the same embedding in another block's member",
            Member::QueueGroupId,
            "group-{% $events.Data.detail.groupId %}-tail",
            true,
        ),
        (
            "a whole expression",
            Member::StateMachineName,
            "{% $events.Data.detail.runName %}",
            true,
        ),
        (
            // The delivery reads a padded value as the one expression it
            // encloses, so the create admits it as one too: the two
            // classifications are the same reading.
            "a whole expression with whitespace around it",
            Member::StateMachineName,
            "  {% $events.Data.detail.runName %}  ",
            true,
        ),
        (
            "a padded value the language does not admit",
            Member::QueueGroupId,
            "  {% $events.Data. %}  ",
            false,
        ),
        (
            "a whole expression the language does not admit",
            Member::StateMachineName,
            "{% $events.Data. %}",
            false,
        ),
        (
            "a whole expression the language does not admit, in another block",
            Member::TopicSubject,
            "{% $events.Data. %}",
            false,
        ),
        (
            "text that opens with the delimiters and never closes them",
            Member::TopicSubject,
            "{% $events.Data.detail.subject",
            true,
        ),
        (
            "text that closes with the delimiters and never opens them",
            Member::QueueGroupId,
            "group-1 %}",
            true,
        ),
        (
            "empty delimiters, which enclose no expression at all",
            Member::StateMachineName,
            "{%%}",
            true,
        ),
        (
            "a plain literal",
            Member::StateMachineTraceHeader,
            "Root=1-5759e988-bd862e3fe1be46a994272793;Sampled=1",
            true,
        ),
        (
            "a literal naming the delimiters' characters apart",
            Member::QueueGroupId,
            "100% of {everything}",
            true,
        ),
    ];

    for (index, (case, member, value, served)) in rows.into_iter().enumerate() {
        let name = format!("classified-{index}");
        let mut input = create_subscriber(&name, &bus, Some(&fresh_client_token()));
        let role_arn = input.invoke_configuration.role_arn.clone();
        input.invoke_configuration = member.configured(&role_arn, value);

        if !served {
            let (status, body) = wire.call::<CreateSubscriber<InMemoryEngine>>(&input).await;
            assert_eq!(
                status,
                400,
                "case {case:?}: the create must be refused 400, got {status} with {:?}",
                rendered(&body)
            );
            let (code, message) = refusal(case, &body);
            let wanted = not_an_expression(member.path());
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_INPUT_EXCEPTION, wanted.as_str()),
                "case {case:?}: expected {INVALID_INPUT_EXCEPTION} saying {wanted:?}, got \
                 {code:?} saying {message:?}"
            );
            continue;
        }
        // A served create stores the value as the caller wrote it, which is what
        // the delivery is later made with: every later read reports it back.
        let created = wire
            .ok::<CreateSubscriber<InMemoryEngine>>(case, &input)
            .await;
        let arn = created
            .subscriber_arn
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports a SubscriberArn"));
        let described = wire
            .ok::<DescribeSubscriber<InMemoryEngine>>(
                case,
                &DescribeSubscriberInput {
                    subscriber_arn: arn,
                },
            )
            .await;
        let configuration = described
            .invoke_configuration
            .as_ref()
            .unwrap_or_else(|| panic!("case {case:?}: the read reports the InvokeConfiguration"));
        assert_eq!(
            member.read_back(configuration).as_deref(),
            Some(value),
            "case {case:?}: the stored value must be the text the create carried, got \
             {configuration:?}"
        );
    }
}
