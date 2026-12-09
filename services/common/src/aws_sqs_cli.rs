// SPDX-License-Identifier: CC0-1.0

//! The AWS CLI's `aws sqs` commands, as a program a caller-supplied command line can ask for:
//! what one command line asks of the CLI, and the call that carries the queue work it names.
//!
//! # The rule this module implements
//!
//! Several emulated services run a command line a client supplied — a container's `command`, a
//! cluster step's arguments, the script a managed node's Run Command invocation performs — and
//! such a line reaches a service of the account through the AWS CLI, which "provides direct
//! access to the public APIs of Amazon Web Services" one command at a time. The `aws sqs`
//! command group is that access to Amazon SQS, and it is the universal shape of a QUEUE WORKER
//! a client ships to a machine: a loop that takes a message off a queue, does the work the
//! message names, writes its result, and deletes the message — or lets it come back, so the
//! queue redrives it to its dead-letter queue. Every pass of that loop is one `aws sqs` line.
//!
//! So a command line that receives a message really receives it (its visibility timeout starts
//! running, and a second worker asking at the same instant does not get it), one that deletes a
//! message really deletes it, and one that sends a message really sends it: the status the
//! command exits with is the status of that call — "0 -- Command was successful" when the
//! service answered it and "254 -- … the service returned an error" when it refused it (AWS CLI
//! return codes). WHO made the call is whichever principal the session running the line signs
//! with, so the service judges it against the policies in force on that principal and the
//! command reports the refusal it answered, verbatim as the CLI words a service's own refusal.
//!
//! That is ONE rule, so it lives here once rather than per service, beside the object-store,
//! notification, parameter and identity command groups of [`crate::aws_s3_cli`],
//! [`crate::aws_sns_cli`], [`crate::aws_ssm_cli`] and [`crate::aws_sts_cli`]: two services
//! running the same command line must not move a different message or answer a different
//! status. What each service keeps is its own — the SESSION the line runs in and WHICH
//! credential the call is signed with.
//!
//! This module holds the two halves nothing about a caller makes different:
//!
//! * what one command line ASKS for ([`requested_queue_command`]) — the command group, the
//!   command and the members of the call, each read as the CLI reads them (the one reading of a
//!   line's named parameters and of the options every command takes,
//!   [`crate::aws_cli_options`]). Every other command group, every other command of this group,
//!   and every FORM of these commands this program does not perform (a parameter it does not
//!   take, a line missing the members the call requires, a number that is no number) is
//!   answered `None`, which the caller's session reports as a command it could not run rather
//!   than as a call;
//! * the CALL that carries it ([`performed`]), made with the in-process Amazon SQS client the
//!   caller hands over ([`crate::sqs_client`]) — so the message a command took is the message
//!   that queue no longer hands anybody else — and the document the CLI prints for it. A
//!   command whose call answers no member at all prints nothing, which is what the CLI writes
//!   for one.
//!
//! Nothing here opens a socket, resolves a name or starts a process: the client is the caller's
//! in-process hop, and the queue a command line names is a queue of this emulator.

/// The CLI's command GROUP this program answers for: `aws sqs`, the commands of Amazon Simple
/// Queue Service.
pub const SQS_COMMAND_GROUP: &str = "sqs";

/// `send-message`, "delivers a message to the specified queue".
const SEND_MESSAGE_COMMAND: &str = "send-message";

/// `receive-message`, "retrieves one or more messages (up to 10), from the specified queue".
const RECEIVE_MESSAGE_COMMAND: &str = "receive-message";

/// `delete-message`, "deletes the specified message from the specified queue".
const DELETE_MESSAGE_COMMAND: &str = "delete-message";

/// `change-message-visibility`, "changes the visibility timeout of a specified message in a
/// queue to a new value".
const CHANGE_VISIBILITY_COMMAND: &str = "change-message-visibility";

/// `get-queue-url`, "returns the URL of an existing Amazon SQS queue".
const GET_QUEUE_URL_COMMAND: &str = "get-queue-url";

/// `get-queue-attributes`, "gets attributes for the specified queue".
const GET_QUEUE_ATTRIBUTES_COMMAND: &str = "get-queue-attributes";

/// The commands of that group this program performs, as the CLI spells them. SOURCE: the
/// `aws sqs` command reference. Every other command of the group — and every other group — is
/// one this program performs nothing of.
pub const PERFORMED_SQS_COMMANDS: [&str; 6] = [
    SEND_MESSAGE_COMMAND,
    RECEIVE_MESSAGE_COMMAND,
    DELETE_MESSAGE_COMMAND,
    CHANGE_VISIBILITY_COMMAND,
    GET_QUEUE_URL_COMMAND,
    GET_QUEUE_ATTRIBUTES_COMMAND,
];

/// The status one of these commands answers when the call was made: "0 -- Command was
/// successful" (AWS CLI return codes), held once in this workspace.
pub use crate::aws_s3_cli::TRANSFER_SUCCEEDED as COMMAND_SUCCEEDED;

/// The status it answers when the service REFUSED the call: "254 -- … the service returned an
/// error" (AWS CLI return codes), held once in this workspace. It is the status a shell reads,
/// so a worker written `if aws sqs delete-message …; then … else … fi` takes its other branch.
pub use crate::aws_s3_cli::API_SERVICE_ERROR as COMMAND_SERVICE_ERROR;

/// The status it answers when the CLI itself could not carry the command out — no credential to
/// sign with among them: "255 -- General error" (AWS CLI return codes), held once in this
/// workspace.
pub use crate::aws_s3_cli::API_COMMAND_ERROR as COMMAND_ERROR;

/// What a call a SERVICE refused reports, as the CLI words it: "An error occurred (<code>) when
/// calling the <operation> operation: <message>" — the workspace's one spelling of that
/// sentence.
pub use crate::aws_s3_cli::store_answered as service_answered;

/// What the CLI prints the answer to one call as, which `--output` selects: the workspace's one
/// reading of that option.
pub use crate::aws_cli_options::OutputFormat;

/// What ONE `aws sqs` command line asks for: the call, and what the CLI does with its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueCommand {
    /// The call the line names.
    pub call: QueueCall,
    /// `--region`, "the region to use", which overrides the one the environment holds, and
    /// `None` for a line naming none — addressed to the Region its environment is in.
    pub region: Option<String>,
    /// `--output`, the format the answer is printed in.
    pub output: OutputFormat,
    /// `--query`, the selection of the answer that is printed, and `None` for a line naming
    /// none — whose answer is printed whole.
    pub query: Option<crate::aws_cli_options::ResponseQuery>,
}

/// WHICH call of Amazon SQS one command line names, with the members it carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueCall {
    /// `send-message`: the message `--message-body` carries, delivered to `--queue-url`.
    SendMessage {
        /// `--queue-url`, "the URL of the Amazon SQS queue to which a message is sent"
        /// (`SendMessage$QueueUrl`, required).
        queue_url: String,
        /// `--message-body`, "the message to send" (`SendMessage$MessageBody`, required).
        message_body: String,
        /// `--delay-seconds`, "the length of time, in seconds, for which to delay a specific
        /// message" (`SendMessage$DelaySeconds`).
        delay_seconds: Option<i32>,
        /// `--message-group-id`, which applies to FIFO queues
        /// (`SendMessage$MessageGroupId`).
        message_group_id: Option<String>,
        /// `--message-deduplication-id`, which applies to the same queues
        /// (`SendMessage$MessageDeduplicationId`).
        message_deduplication_id: Option<String>,
    },
    /// `receive-message`: the messages `--queue-url`'s queue hands over.
    ReceiveMessage {
        /// `--queue-url` (`ReceiveMessage$QueueUrl`, required).
        queue_url: String,
        /// `--max-number-of-messages`, "the maximum number of messages to return"
        /// (`ReceiveMessage$MaxNumberOfMessages`).
        max_number_of_messages: Option<i32>,
        /// `--visibility-timeout`, "the duration (in seconds) that the received messages are
        /// hidden from subsequent retrieve requests" (`ReceiveMessage$VisibilityTimeout`).
        visibility_timeout: Option<i32>,
        /// `--wait-time-seconds`, "the duration (in seconds) for which the call waits for a
        /// message to arrive in the queue before returning"
        /// (`ReceiveMessage$WaitTimeSeconds`).
        wait_time_seconds: Option<i32>,
        /// `--receive-request-attempt-id`, which applies to FIFO queues
        /// (`ReceiveMessage$ReceiveRequestAttemptId`).
        receive_request_attempt_id: Option<String>,
        /// `--attribute-names` and `--message-system-attribute-names`, "a list of attributes
        /// that need to be returned along with each message" — the deprecated member and the
        /// one that replaced it, which name the same attributes.
        system_attribute_names: Vec<String>,
        /// `--message-attribute-names`, "the name of the message attribute"
        /// (`ReceiveMessage$MessageAttributeNames`).
        message_attribute_names: Vec<String>,
    },
    /// `delete-message`: the message `--receipt-handle` names, deleted from `--queue-url`.
    DeleteMessage {
        /// `--queue-url` (`DeleteMessage$QueueUrl`, required).
        queue_url: String,
        /// `--receipt-handle`, "the receipt handle associated with the message to delete"
        /// (`DeleteMessage$ReceiptHandle`, required).
        receipt_handle: String,
    },
    /// `change-message-visibility`: a new visibility timeout for the message
    /// `--receipt-handle` names.
    ChangeMessageVisibility {
        /// `--queue-url` (`ChangeMessageVisibility$QueueUrl`, required).
        queue_url: String,
        /// `--receipt-handle` (`ChangeMessageVisibility$ReceiptHandle`, required).
        receipt_handle: String,
        /// `--visibility-timeout`, "the new value for the message's visibility timeout"
        /// (`ChangeMessageVisibility$VisibilityTimeout`, required).
        visibility_timeout: i32,
    },
    /// `get-queue-url`: the URL of the queue `--queue-name` names.
    GetQueueUrl {
        /// `--queue-name`, "the name of the queue whose URL must be fetched"
        /// (`GetQueueUrl$QueueName`, required).
        queue_name: String,
        /// `--queue-owner-aws-account-id`, "the Amazon Web Services account ID of the account
        /// that created the queue" (`GetQueueUrl$QueueOwnerAWSAccountId`).
        queue_owner_account_id: Option<String>,
    },
    /// `get-queue-attributes`: the attributes `--attribute-names` asks for.
    GetQueueAttributes {
        /// `--queue-url` (`GetQueueAttributes$QueueUrl`, required).
        queue_url: String,
        /// `--attribute-names`, "a list of attributes for which to retrieve information"
        /// (`GetQueueAttributes$AttributeNames`).
        attribute_names: Vec<String>,
    },
}

impl QueueCall {
    /// The API operation this call makes, as the CLI names it in its account of a refusal
    /// ([`service_answered`]).
    #[must_use]
    pub fn operation(&self) -> &'static str {
        match self {
            Self::SendMessage { .. } => "SendMessage",
            Self::ReceiveMessage { .. } => "ReceiveMessage",
            Self::DeleteMessage { .. } => "DeleteMessage",
            Self::ChangeMessageVisibility { .. } => "ChangeMessageVisibility",
            Self::GetQueueUrl { .. } => "GetQueueUrl",
            Self::GetQueueAttributes { .. } => "GetQueueAttributes",
        }
    }
}

/// What the command line `arguments` — the words AFTER the program name — asks of the CLI's
/// queue commands, or `None` for every invocation this program performs nothing of.
///
/// The line is read by this workspace's one reading of a command line
/// ([`crate::aws_cli_options::CommandLine`]), so one emulated CLI reads a line the same way
/// whichever group it belongs to. Every other command of the group, every parameter a command
/// does not take (each changes what the command does, so a line carrying one is not this
/// invocation), a line missing the members the call requires, and a number that is no number,
/// is answered nothing for.
#[must_use]
pub fn requested_queue_command(arguments: &[String]) -> Option<QueueCommand> {
    let mut words = arguments.iter().map(String::as_str);
    if words.next()? != SQS_COMMAND_GROUP {
        return None;
    }
    let command = words.next()?;
    if !PERFORMED_SQS_COMMANDS.contains(&command) {
        return None;
    }
    // The parameters of these commands that take a LIST of values ("(list)" in the command
    // reference): the attribute names a receive and an attribute read ask for.
    let lists = [
        "attribute-names",
        "message-attribute-names",
        "message-system-attribute-names",
    ];
    let line = crate::aws_cli_options::CommandLine::read(
        words,
        &crate::aws_cli_options::switches_of(&[]),
        &lists,
    )?;
    let mut taken: Vec<&str> = parameters_of(command);
    taken.extend(crate::aws_cli_options::GLOBAL_PARAMETERS);
    if !line.names_only(&taken) {
        return None;
    }
    let call = read_call(command, &line)?;
    let (output, query) = crate::aws_cli_options::requested_printing(&line)?;
    Some(QueueCommand {
        call,
        region: line.region(),
        output,
        query,
    })
}

/// The parameters each command takes beside the options every command does. SOURCE: the
/// `aws sqs <command>` command reference, one entry per command of
/// [`PERFORMED_SQS_COMMANDS`].
fn parameters_of(command: &str) -> Vec<&'static str> {
    match command {
        SEND_MESSAGE_COMMAND => vec![
            "queue-url",
            "message-body",
            "delay-seconds",
            "message-group-id",
            "message-deduplication-id",
        ],
        RECEIVE_MESSAGE_COMMAND => vec![
            "queue-url",
            "attribute-names",
            "message-system-attribute-names",
            "message-attribute-names",
            "max-number-of-messages",
            "visibility-timeout",
            "wait-time-seconds",
            "receive-request-attempt-id",
        ],
        DELETE_MESSAGE_COMMAND => vec!["queue-url", "receipt-handle"],
        CHANGE_VISIBILITY_COMMAND => vec!["queue-url", "receipt-handle", "visibility-timeout"],
        GET_QUEUE_URL_COMMAND => vec!["queue-name", "queue-owner-aws-account-id"],
        GET_QUEUE_ATTRIBUTES_COMMAND => vec!["queue-url", "attribute-names"],
        _ => Vec::new(),
    }
}

/// The call `command` makes with the members `line` carries, or `None` for a line that names no
/// such call: one missing a member the call requires, or giving a number that is no number.
fn read_call(command: &str, line: &crate::aws_cli_options::CommandLine) -> Option<QueueCall> {
    match command {
        SEND_MESSAGE_COMMAND => Some(QueueCall::SendMessage {
            queue_url: line.one("queue-url")?.to_string(),
            message_body: line.one("message-body")?.to_string(),
            delay_seconds: number(line, "delay-seconds")?,
            message_group_id: line.one("message-group-id").map(ToString::to_string),
            message_deduplication_id: line
                .one("message-deduplication-id")
                .map(ToString::to_string),
        }),
        RECEIVE_MESSAGE_COMMAND => {
            // The deprecated member and the one that replaced it name the same attributes, so a
            // line writing either asks for those attributes.
            let mut system_attribute_names = names(line, "attribute-names");
            system_attribute_names.extend(names(line, "message-system-attribute-names"));
            Some(QueueCall::ReceiveMessage {
                queue_url: line.one("queue-url")?.to_string(),
                max_number_of_messages: number(line, "max-number-of-messages")?,
                visibility_timeout: number(line, "visibility-timeout")?,
                wait_time_seconds: number(line, "wait-time-seconds")?,
                receive_request_attempt_id: line
                    .one("receive-request-attempt-id")
                    .map(ToString::to_string),
                system_attribute_names,
                message_attribute_names: names(line, "message-attribute-names"),
            })
        }
        DELETE_MESSAGE_COMMAND => Some(QueueCall::DeleteMessage {
            queue_url: line.one("queue-url")?.to_string(),
            receipt_handle: line.one("receipt-handle")?.to_string(),
        }),
        CHANGE_VISIBILITY_COMMAND => Some(QueueCall::ChangeMessageVisibility {
            queue_url: line.one("queue-url")?.to_string(),
            receipt_handle: line.one("receipt-handle")?.to_string(),
            // The new timeout is a member this call REQUIRES, so a line naming none, and one
            // naming something that is no number, is not this invocation.
            visibility_timeout: number(line, "visibility-timeout")??,
        }),
        GET_QUEUE_URL_COMMAND => Some(QueueCall::GetQueueUrl {
            queue_name: line.one("queue-name")?.to_string(),
            queue_owner_account_id: line
                .one("queue-owner-aws-account-id")
                .map(ToString::to_string),
        }),
        GET_QUEUE_ATTRIBUTES_COMMAND => Some(QueueCall::GetQueueAttributes {
            queue_url: line.one("queue-url")?.to_string(),
            attribute_names: names(line, "attribute-names"),
        }),
        _ => None,
    }
}

/// The number `parameter` was given, as the integer member it fills: `Some(None)` for a line
/// naming it not at all, and `None` for a value that is no integer — which is a line the CLI
/// refuses rather than a call with a member of this program's choosing.
fn number(
    line: &crate::aws_cli_options::CommandLine,
    parameter: &str,
) -> Option<Option<i32>> {
    match line.one(parameter) {
        None => Some(None),
        Some(written) => written.parse::<i32>().ok().map(Some),
    }
}

/// The values the list parameter `parameter` was given, and none at all for a line naming it
/// not at all.
fn names(line: &crate::aws_cli_options::CommandLine, parameter: &str) -> Vec<String> {
    line.many(parameter).unwrap_or_default().to_vec()
}

/// Make the call `command` names through `client`, and answer what the CLI prints for it: the
/// members the service answered, in the format the line asked for.
///
/// The Region the line named ([`QueueCommand::region`]) is the CALLER's to apply: it addresses
/// the client it hands over, exactly as a caller does for the other command groups — a client
/// is where a Region is configured, so one is not built here.
///
/// `Err` carries what the CLI reports about a call the service refused — its own error code and
/// message, in the CLI's words for one ([`service_answered`]).
pub async fn performed(
    client: &::aws_sdk_sqs::Client,
    command: &QueueCommand,
) -> Result<String, String> {
    let answered = answered(client, &command.call).await?;
    crate::aws_cli_options::printed_selection(&answered, command.output, command.query.as_ref())
}

/// The response document of one call, as its members come back from the service — the empty
/// document for a call that answers no member at all, which the CLI prints nothing for.
async fn answered(
    client: &::aws_sdk_sqs::Client,
    call: &QueueCall,
) -> Result<::serde_json::Value, String> {
    let operation = call.operation();
    match call {
        QueueCall::SendMessage {
            queue_url,
            message_body,
            delay_seconds,
            message_group_id,
            message_deduplication_id,
        } => {
            let mut request = client
                .send_message()
                .queue_url(queue_url)
                .message_body(message_body)
                .set_delay_seconds(*delay_seconds);
            if let Some(group) = message_group_id {
                request = request.message_group_id(group);
            }
            if let Some(deduplication) = message_deduplication_id {
                request = request.message_deduplication_id(deduplication);
            }
            let sent = request
                .send()
                .await
                .map_err(|error| service_answered(operation, &error))?;
            Ok(document(&[
                ("MD5OfMessageBody", sent.md5_of_message_body().map(ToString::to_string)),
                (
                    "MD5OfMessageAttributes",
                    sent.md5_of_message_attributes().map(ToString::to_string),
                ),
                ("MessageId", sent.message_id().map(ToString::to_string)),
                (
                    "SequenceNumber",
                    sent.sequence_number().map(ToString::to_string),
                ),
            ]))
        }
        QueueCall::ReceiveMessage {
            queue_url,
            max_number_of_messages,
            visibility_timeout,
            wait_time_seconds,
            receive_request_attempt_id,
            system_attribute_names,
            message_attribute_names,
        } => {
            let mut request = client
                .receive_message()
                .queue_url(queue_url)
                .set_max_number_of_messages(*max_number_of_messages)
                .set_visibility_timeout(*visibility_timeout)
                .set_wait_time_seconds(*wait_time_seconds);
            if let Some(attempt) = receive_request_attempt_id {
                request = request.receive_request_attempt_id(attempt);
            }
            for name in system_attribute_names {
                request = request.message_system_attribute_names(
                    ::aws_sdk_sqs::types::MessageSystemAttributeName::from(name.as_str()),
                );
            }
            for name in message_attribute_names {
                request = request.message_attribute_names(name);
            }
            let received = request
                .send()
                .await
                .map_err(|error| service_answered(operation, &error))?;
            let messages: Vec<::serde_json::Value> =
                received.messages().iter().map(received_message).collect();
            // "If there are no messages available, the call returns immediately" with no
            // `Messages` member at all, and the CLI prints nothing for such an answer: a
            // worker's loop reads the empty output as "nothing to do".
            if messages.is_empty() {
                return Ok(::serde_json::json!({}));
            }
            Ok(::serde_json::json!({ "Messages": messages }))
        }
        QueueCall::DeleteMessage {
            queue_url,
            receipt_handle,
        } => {
            client
                .delete_message()
                .queue_url(queue_url)
                .receipt_handle(receipt_handle)
                .send()
                .await
                .map_err(|error| service_answered(operation, &error))?;
            // `DeleteMessage` answers no member, so there is nothing for the CLI to print.
            Ok(::serde_json::json!({}))
        }
        QueueCall::ChangeMessageVisibility {
            queue_url,
            receipt_handle,
            visibility_timeout,
        } => {
            client
                .change_message_visibility()
                .queue_url(queue_url)
                .receipt_handle(receipt_handle)
                .visibility_timeout(*visibility_timeout)
                .send()
                .await
                .map_err(|error| service_answered(operation, &error))?;
            Ok(::serde_json::json!({}))
        }
        QueueCall::GetQueueUrl {
            queue_name,
            queue_owner_account_id,
        } => {
            let mut request = client.get_queue_url().queue_name(queue_name);
            if let Some(owner) = queue_owner_account_id {
                request = request.queue_owner_aws_account_id(owner);
            }
            let located = request
                .send()
                .await
                .map_err(|error| service_answered(operation, &error))?;
            Ok(document(&[(
                "QueueUrl",
                located.queue_url().map(ToString::to_string),
            )]))
        }
        QueueCall::GetQueueAttributes {
            queue_url,
            attribute_names,
        } => {
            let mut request = client.get_queue_attributes().queue_url(queue_url);
            for name in attribute_names {
                request = request
                    .attribute_names(::aws_sdk_sqs::types::QueueAttributeName::from(name.as_str()));
            }
            let read = request
                .send()
                .await
                .map_err(|error| service_answered(operation, &error))?;
            let attributes: ::serde_json::Map<String, ::serde_json::Value> = read
                .attributes()
                .map(|held| {
                    held.iter()
                        .map(|(name, value)| {
                            (
                                name.as_str().to_string(),
                                ::serde_json::Value::String(value.clone()),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            if attributes.is_empty() {
                return Ok(::serde_json::json!({}));
            }
            Ok(::serde_json::json!({ "Attributes": attributes }))
        }
    }
}

/// One message a receive took, as the CLI prints it: the members Amazon SQS answered for it, and
/// no member it answered none for.
fn received_message(message: &::aws_sdk_sqs::types::Message) -> ::serde_json::Value {
    let mut members = document(&[
        ("MessageId", message.message_id().map(ToString::to_string)),
        (
            "ReceiptHandle",
            message.receipt_handle().map(ToString::to_string),
        ),
        ("MD5OfBody", message.md5_of_body().map(ToString::to_string)),
        ("Body", message.body().map(ToString::to_string)),
    ]);
    // The ATTRIBUTES the receive asked for, which the service answers per message under the
    // name each one is published as.
    if let Some(attributes) = message.attributes() {
        if !attributes.is_empty() {
            let held: ::serde_json::Map<String, ::serde_json::Value> = attributes
                .iter()
                .map(|(name, value)| {
                    (
                        name.as_str().to_string(),
                        ::serde_json::Value::String(value.clone()),
                    )
                })
                .collect();
            if let Some(object) = members.as_object_mut() {
                object.insert("Attributes".to_string(), ::serde_json::Value::Object(held));
            }
        }
    }
    // ... and the MESSAGE ATTRIBUTES the sender put on it, which the receive asked for by name:
    // each one as the type and the value it carries ("the message attribute name" and
    // `MessageAttributeValue`), which is how a worker takes the settings of a job off the
    // message carrying it.
    let message_attributes = message.message_attributes();
    if let Some(attributes) = message_attributes.filter(|held| !held.is_empty()) {
        let held: ::serde_json::Map<String, ::serde_json::Value> = attributes
            .iter()
            .map(|(name, value)| (name.clone(), message_attribute(value)))
            .collect();
        if let Some(object) = members.as_object_mut() {
            object.insert(
                "MD5OfMessageAttributes".to_string(),
                message
                    .md5_of_message_attributes()
                    .map_or(::serde_json::Value::Null, |held| {
                        ::serde_json::Value::String(held.to_string())
                    }),
            );
            object.insert(
                "MessageAttributes".to_string(),
                ::serde_json::Value::Object(held),
            );
        }
    }
    members
}

/// One message attribute as the CLI prints it: the members `MessageAttributeValue` carries that
/// the sender filled — its `DataType` and whichever of its values it holds, a string value as
/// the text it is and a binary one as the base64 a document carries bytes in.
fn message_attribute(value: &::aws_sdk_sqs::types::MessageAttributeValue) -> ::serde_json::Value {
    let mut members = vec![
        (
            "StringValue",
            value.string_value().map(ToString::to_string),
        ),
        (
            "BinaryValue",
            value.binary_value().map(|held| {
                ::base64::Engine::encode(
                    &::base64::engine::general_purpose::STANDARD,
                    held.as_ref(),
                )
            }),
        ),
        ("DataType", Some(value.data_type().to_string())),
    ];
    members.retain(|(_, held)| held.is_some());
    document(&members)
}

/// The response document `members` make: the ones the service answered a value for, in the
/// order they are stated — the workspace's one building of a response document out of a known
/// member list (the one [`crate::aws_s3_cli::printed_document`] builds its own from).
fn document(members: &[(&str, Option<String>)]) -> ::serde_json::Value {
    crate::aws_s3_cli::answered_document(members)
}

#[cfg(test)]
mod tests {
    use super::{requested_queue_command, OutputFormat, QueueCall, QueueCommand};

    /// The words of a command line after the program name, as a session hands them to a
    /// program.
    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(ToString::to_string).collect()
    }

    /// The URL of a queue, as a command line addresses one.
    fn url(name: &str) -> String {
        format!("https://sqs.us-west-2.amazonaws.com/000000000000/{name}")
    }

    /// One command with nothing but the call named, which is the shortest form of each
    /// invocation this program performs.
    fn command(call: QueueCall) -> QueueCommand {
        QueueCommand {
            call,
            region: None,
            output: OutputFormat::Json,
            query: None,
        }
    }

    /// RULE: the queue commands of [`super::PERFORMED_SQS_COMMANDS`], over the parameters each
    /// one takes, are what this program performs of the queue group — and every other
    /// invocation is one it answers nothing for, so the session reports it as a command it
    /// could not run rather than as a call.
    ///
    /// The rows differ along which command is written, which members it names, the two forms a
    /// parameter's value is written in, a list parameter with one value and with several, the
    /// format asked for, and the forms that are not an invocation of these commands at all.
    #[test]
    fn the_invocations_this_program_performs() {
        // (case, the arguments after `aws`, what it asks for)
        let rows: [(&str, String, Option<QueueCommand>); 16] = [
            (
                "a send of a body to a queue",
                format!("sqs send-message --queue-url {} --message-body work", url("jobs")),
                Some(command(QueueCall::SendMessage {
                    queue_url: url("jobs"),
                    message_body: "work".to_string(),
                    delay_seconds: None,
                    message_group_id: None,
                    message_deduplication_id: None,
                })),
            ),
            (
                "a send whose values are written with equals signs, held back and ordered",
                format!(
                    "sqs send-message --queue-url={} --message-body=work --delay-seconds=5 \
                     --message-group-id=one --message-deduplication-id=two",
                    url("jobs.fifo")
                ),
                Some(command(QueueCall::SendMessage {
                    queue_url: url("jobs.fifo"),
                    message_body: "work".to_string(),
                    delay_seconds: Some(5),
                    message_group_id: Some("one".to_string()),
                    message_deduplication_id: Some("two".to_string()),
                })),
            ),
            (
                "a receive of one message with nothing else named",
                format!("sqs receive-message --queue-url {}", url("jobs")),
                Some(command(QueueCall::ReceiveMessage {
                    queue_url: url("jobs"),
                    max_number_of_messages: None,
                    visibility_timeout: None,
                    wait_time_seconds: None,
                    receive_request_attempt_id: None,
                    system_attribute_names: Vec::new(),
                    message_attribute_names: Vec::new(),
                })),
            ),
            (
                "a receive as a worker writes one: a batch, a timeout and a wait",
                format!(
                    "sqs receive-message --queue-url {} --max-number-of-messages 10 \
                     --visibility-timeout 30 --wait-time-seconds 20",
                    url("jobs")
                ),
                Some(command(QueueCall::ReceiveMessage {
                    queue_url: url("jobs"),
                    max_number_of_messages: Some(10),
                    visibility_timeout: Some(30),
                    wait_time_seconds: Some(20),
                    receive_request_attempt_id: None,
                    system_attribute_names: Vec::new(),
                    message_attribute_names: Vec::new(),
                })),
            ),
            (
                "a receive asking for attributes, the deprecated member and the new one",
                format!(
                    "sqs receive-message --queue-url {} --attribute-names All \
                     --message-system-attribute-names ApproximateReceiveCount SentTimestamp \
                     --message-attribute-names All",
                    url("jobs")
                ),
                Some(command(QueueCall::ReceiveMessage {
                    queue_url: url("jobs"),
                    max_number_of_messages: None,
                    visibility_timeout: None,
                    wait_time_seconds: None,
                    receive_request_attempt_id: None,
                    system_attribute_names: vec![
                        "All".to_string(),
                        "ApproximateReceiveCount".to_string(),
                        "SentTimestamp".to_string(),
                    ],
                    message_attribute_names: vec!["All".to_string()],
                })),
            ),
            (
                "a delete of the message a receive handed over",
                format!(
                    "sqs delete-message --queue-url {} --receipt-handle AQEBhandle",
                    url("jobs")
                ),
                Some(command(QueueCall::DeleteMessage {
                    queue_url: url("jobs"),
                    receipt_handle: "AQEBhandle".to_string(),
                })),
            ),
            (
                "a message put back for another worker at once",
                format!(
                    "sqs change-message-visibility --queue-url {} --receipt-handle AQEBhandle \
                     --visibility-timeout 0",
                    url("jobs")
                ),
                Some(command(QueueCall::ChangeMessageVisibility {
                    queue_url: url("jobs"),
                    receipt_handle: "AQEBhandle".to_string(),
                    visibility_timeout: 0,
                })),
            ),
            (
                "a lookup of a queue by name",
                "sqs get-queue-url --queue-name jobs".to_string(),
                Some(command(QueueCall::GetQueueUrl {
                    queue_name: "jobs".to_string(),
                    queue_owner_account_id: None,
                })),
            ),
            (
                "a lookup of another account's queue, printed as one word",
                "sqs get-queue-url --queue-name jobs --queue-owner-aws-account-id 111111111111 \
                 --query QueueUrl --output text"
                    .to_string(),
                Some(QueueCommand {
                    output: OutputFormat::Text,
                    query: crate::aws_cli_options::ResponseQuery::read("QueueUrl"),
                    ..command(QueueCall::GetQueueUrl {
                        queue_name: "jobs".to_string(),
                        queue_owner_account_id: Some("111111111111".to_string()),
                    })
                }),
            ),
            (
                "an attribute read of one attribute, in another Region",
                format!(
                    "sqs get-queue-attributes --queue-url {} --attribute-names QueueArn \
                     --region eu-west-1",
                    url("jobs")
                ),
                Some(QueueCommand {
                    region: Some("eu-west-1".to_string()),
                    ..command(QueueCall::GetQueueAttributes {
                        queue_url: url("jobs"),
                        attribute_names: vec!["QueueArn".to_string()],
                    })
                }),
            ),
            (
                "another command of the group",
                format!("sqs purge-queue --queue-url {}", url("jobs")),
                None,
            ),
            (
                "another command group",
                "sns publish --topic-arn arn:aws:sns:us-west-2:000000000000:alerts --message up"
                    .to_string(),
                None,
            ),
            (
                "a send naming no body, which that call requires",
                format!("sqs send-message --queue-url {}", url("jobs")),
                None,
            ),
            (
                "a delete naming no receipt handle, which that call requires",
                format!("sqs delete-message --queue-url {}", url("jobs")),
                None,
            ),
            (
                "a visibility change naming no new timeout, which that call requires",
                format!(
                    "sqs change-message-visibility --queue-url {} --receipt-handle AQEBhandle",
                    url("jobs")
                ),
                None,
            ),
            (
                "a batch size that is no number",
                format!(
                    "sqs receive-message --queue-url {} --max-number-of-messages all",
                    url("jobs")
                ),
                None,
            ),
        ];
        for (case, line, expected) in rows {
            let asked = requested_queue_command(&words(&line));
            assert_eq!(
                asked, expected,
                "case {case:?}: expected {expected:?}, got {asked:?}"
            );
        }
    }

    /// RULE: a parameter a command does not take, one with no value after it, one given twice,
    /// and an operand are each a line the CLI refuses — so none of them becomes a call with a
    /// member missing or a member of this program's choosing.
    #[test]
    fn the_forms_that_name_no_call() {
        // (case, the arguments after `aws`)
        let rows: [(&str, String); 5] = [
            (
                "a parameter this command does not take",
                format!(
                    "sqs send-message --queue-url {} --message-body work \
                     --message-attributes file:///tmp/attributes.json",
                    url("jobs")
                ),
            ),
            (
                "a parameter of another command of the group",
                format!(
                    "sqs send-message --queue-url {} --message-body work --receipt-handle AQEB",
                    url("jobs")
                ),
            ),
            (
                "a parameter with no value after it",
                format!("sqs send-message --queue-url {} --message-body", url("jobs")),
            ),
            (
                "a parameter given twice",
                format!(
                    "sqs send-message --queue-url {} --message-body one --message-body two",
                    url("jobs")
                ),
            ),
            (
                "an operand, which these commands take none of",
                format!("sqs send-message {} work", url("jobs")),
            ),
        ];
        for (case, line) in rows {
            let asked = requested_queue_command(&words(&line));
            assert!(
                asked.is_none(),
                "case {case:?}: expected no call, got {asked:?}"
            );
        }
    }
}
