// SPDX-License-Identifier: CC0-1.0

//! What a request whose body states a value outside an enumerated member's value set
//! answers where the refusal seam cannot word it.
//!
//! Most of those refusals are worded from the violation alone, in
//! [`crate::service::EmulatedService::override_refusal`], out of the one table of
//! codes and sentences ([`crate::state::enum_member_refusals`]). TWO of them cannot
//! be:
//!
//! * the action taken on the original environment after a successful blue/green
//!   deployment, whose error names the compute platform the deployment group runs on
//!   — the application's, held in this service's store, and carried by no member of
//!   the request. That reading is [`blue_green`];
//! * the instances a blue/green deployment takes as its replacement environment,
//!   whose `InvalidTargetInstancesException` carries NO SENTENCE AT ALL. The refusal
//!   seam renders a code together with a message
//!   (`vendor/smithy-server-runtime/src/pre_dispatch.rs` writes both into the
//!   envelope), so an error with no message member set can only be answered by
//!   serializing the modelled shape, which is what [`super::precedence::Answer`]
//!   does.
//!
//! This layer answers both in the one seam a service has BEFORE dispatch
//! (`smithy_server_runtime::Service::override_operation`, through
//! [`super::precedence`]), and it claims a request only when ALL of:
//!
//! * the operation it was sent to takes the member — `CreateDeploymentGroup` and
//!   `UpdateDeploymentGroup` write a group's blue/green configuration,
//!   `CreateDeployment` takes the replacement environment's instances — and models
//!   the error the answer carries;
//! * the framework's walk would refuse the body, and the member it would name is one
//!   of those two, for being outside its value set. Every other refusal is answered
//!   exactly as it is today, the error code for the rest of the blue/green
//!   configuration's options included;
//! * the answer can be worded at all: the blue/green one needs the application the
//!   group belongs to, so a request naming one this emulator does not hold falls
//!   through to the modelled operation, which answers for that application.
//!
//! The two layers that run ahead of this one keep their precedence: a service role
//! the group cannot run as ([`super::role_precedence`]) and an application the
//! account does not hold ([`super::application_precedence`]) are both answered first.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use smithy_server_runtime::{
    BoxFuture, DeserializableStruct, ErasedOperation, OperationContext, ServerHttpProtocol, Service,
    Violation, ViolationKind,
};

use super::precedence::{refused_input, serve, Answer};
use crate::ops::types::{
    CreateDeploymentGroupInput, CreateDeploymentInput, InvalidTargetInstancesException,
    UpdateDeploymentGroupInput, CREATE_DEPLOYMENT_GROUP_INPUT_SCHEMA,
    CREATE_DEPLOYMENT_INPUT_SCHEMA, SCHEMA_INVALID_TARGET_INSTANCES_EXCEPTION,
    UPDATE_DEPLOYMENT_GROUP_INPUT_SCHEMA,
};
use crate::state::enum_member_refusals::INVALID_TARGET_INSTANCES;

/// The blue/green half of this layer: which violation it answers, and the sentence
/// it reads from the deployment group's application. It sits in its own file beside
/// this one, as the one member it is about.
#[path = "blue_green_precedence.rs"]
mod blue_green;

/// The operation that creates a deployment group, as its routing key names it.
const CREATE_DEPLOYMENT_GROUP: &str = "CreateDeploymentGroup";
/// The operation that updates one.
const UPDATE_DEPLOYMENT_GROUP: &str = "UpdateDeploymentGroup";
/// The operation that creates a deployment.
const CREATE_DEPLOYMENT: &str = "CreateDeployment";

/// The input member carrying the instances a blue/green deployment takes as its
/// replacement environment (`smithy_query(query="shape",shape="TargetInstances")`:
/// the tag filters, the Auto Scaling groups and the tag set it selects them by), as
/// the walk roots a path at it.
const TARGET_INSTANCES_MEMBER: &str = "targetInstances";

/// The question one claimed request carries.
#[derive(Debug)]
enum Question {
    /// The action the request stated for the original environment, with the
    /// application whose compute platform the sentence names.
    TerminationAction {
        /// The action the request stated, as the walk reported it.
        action: String,
        /// The application the deployment group belongs to.
        application_name: String,
    },
    /// A value outside its set under the replacement environment's instances: the
    /// error this service answers carries no sentence, whichever member of that
    /// structure it was.
    TargetInstances,
}

/// Read one claimed operation's request and name the question it carries, or `None`
/// when the walk accepts the body (so there is no question), the body cannot be read
/// at all, or the refusal is one the seam words from the violation alone.
fn question_of<T: DeserializableStruct + ::aws_smithy_schema::serde::SerializableStruct>(
    protocol: &dyn ServerHttpProtocol,
    schema: &'static Schema,
    req: &RtRequest,
    question: impl FnOnce(&T, &Violation) -> Option<Question>,
) -> Option<Question> {
    let (input, violations) = refused_input::<T>(protocol, schema, req)?;
    // The FIRST violation is the one the service names, so it is the only one this
    // layer is about.
    question(&input, violations.first()?)
}

/// The question the operation `key` names carries, for this request.
///
/// The three operations here are this layer's whole scope: they are the ones that
/// take the two members above and model the errors the answers carry. `None` for
/// every other operation, which keeps the generated routing table as its only
/// source. On every wire format this service declares a routing key is the
/// operation's own shape name, so one table of keys serves them all.
fn question(key: &str, protocol: &dyn ServerHttpProtocol, req: &RtRequest) -> Option<Question> {
    match key {
        CREATE_DEPLOYMENT_GROUP => question_of(
            protocol,
            CREATE_DEPLOYMENT_GROUP_INPUT_SCHEMA,
            req,
            |input: &CreateDeploymentGroupInput, violation| {
                termination_action(violation, &input.application_name)
            },
        ),
        UPDATE_DEPLOYMENT_GROUP => question_of(
            protocol,
            UPDATE_DEPLOYMENT_GROUP_INPUT_SCHEMA,
            req,
            |input: &UpdateDeploymentGroupInput, violation| {
                termination_action(violation, &input.application_name)
            },
        ),
        CREATE_DEPLOYMENT => question_of(
            protocol,
            CREATE_DEPLOYMENT_INPUT_SCHEMA,
            req,
            |_input: &CreateDeploymentInput, violation| {
                target_instances(violation).then_some(Question::TargetInstances)
            },
        ),
        _ => None,
    }
}

/// The blue/green question `violation` carries for the group of `application_name`,
/// or `None` when it is about another member or another constraint.
fn termination_action(violation: &Violation, application_name: &str) -> Option<Question> {
    Some(Question::TerminationAction {
        action: blue_green::termination_action(violation)?,
        application_name: application_name.to_string(),
    })
}

/// Whether `violation` reports a value outside its set anywhere under the
/// replacement environment's instances.
fn target_instances(violation: &Violation) -> bool {
    violation.path.split('.').next() == Some(TARGET_INSTANCES_MEMBER)
        && matches!(violation.kind, ViolationKind::EnumValue(_))
}

/// The operation this service serves for a request whose refused member is one of
/// the two above.
///
/// An [`ErasedOperation`] rather than a response built in
/// `Service::override_operation`, because that seam hands the router a BORROWED
/// operation. It holds the shared engine, because the platform one of the two
/// sentences names is read from this service's own store.
pub struct EnumRefusalPrecedence<Eng> {
    engine: Arc<Eng>,
}

impl<Eng> EnumRefusalPrecedence<Eng> {
    /// Hold the shared engine, the same one every operation of this service is
    /// constructed from — never a store of its own.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> std::fmt::Debug for EnumRefusalPrecedence<Eng> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnumRefusalPrecedence")
            .finish_non_exhaustive()
    }
}

impl<Eng: Send + Sync + 'static> EnumRefusalPrecedence<Eng> {
    /// Whether this layer has a question about the request `key` names — the
    /// decision `crate::service::EmulatedService::override_operation` makes.
    ///
    /// It is the WHOLE decision: the layer claims a request only when it has an
    /// answer for it, so a request it claims is never handed back to the modelled
    /// operation. [`super::precedence::serve`] re-derives the answer from the same
    /// request and falls through to that operation if there is none after all.
    pub fn has_a_question(
        &self,
        key: &str,
        protocol: &dyn ServerHttpProtocol,
        req: &RtRequest,
    ) -> bool {
        self.answer_for(key, protocol, req).is_some()
    }

    /// The answer this layer owes the request `key` names, or `None` when it owes
    /// none and the modelled operation serves it as it always did.
    fn answer_for(
        &self,
        key: &str,
        protocol: &dyn ServerHttpProtocol,
        req: &RtRequest,
    ) -> Option<Answer> {
        self.answer(&question(key, protocol, req)?)
    }

    /// The answer this layer owes `question`, or `None` when it cannot be worded
    /// after all.
    fn answer(&self, question: &Question) -> Option<Answer> {
        match question {
            Question::TerminationAction {
                action,
                application_name,
            } => blue_green::answer(&*self.engine, action, application_name),
            // The shape carries NO message member, so the answer states the error
            // and nothing else; the string beside it is only what an envelope that
            // cannot render a shape at all would have carried.
            Question::TargetInstances => Some(Answer::new(
                InvalidTargetInstancesException { message: None },
                &SCHEMA_INVALID_TARGET_INSTANCES_EXCEPTION,
                INVALID_TARGET_INSTANCES,
                String::new(),
            )),
        }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for EnumRefusalPrecedence<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        serve(svc, req, ctx, |key, protocol, req| {
            self.answer_for(key, protocol, req)
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so this
        // layer cannot weaken the schemes the model declares for it.
        None
    }
}
