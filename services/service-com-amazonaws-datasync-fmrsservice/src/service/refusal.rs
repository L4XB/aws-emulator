// SPDX-License-Identifier: CC0-1.0

//! How this service words a request its boundary refused — and the two halves of that
//! wording the boundary seam cannot state on its own.
//!
//! # What this service answers a refused request with
//!
//! This model declares exactly ONE client error, `InvalidRequestException` (400), carrying
//! `message` plus two code members that always hold the same value. So the CLASS of a
//! refusal travels in those code members rather than in the error's name, and a client
//! branching on "the location is gone", "the task is gone" or "that parameter is not one I
//! take" reads them.
//!
//! Two refusal classes are decided from the request itself, before any handler runs, and are
//! still the SERVICE's own rather than the validation layer's: a value that is not a
//! well-formed ARN of one of this service's resources, and an ARN of one of this service's
//! resources that names a REGION other than the one the endpoint serving the request serves.
//! Each is answered as the modelled client error — carrying the parameter class in
//! `errorCode` and a sentence about the value — serialized through the model's own schema in
//! the envelope of the protocol the request is served in, the same path a handler-raised
//! `InvalidRequestException` takes, so a caller cannot tell which layer refused it. The raw
//! expression the value had to match is not disclosed.
//!
//! # Why the Region is read before the model's bounds
//!
//! DataSync is a REGIONAL service: each endpoint holds the agents, locations and tasks of
//! its own Region, so an ARN whose Region field names another Region addresses nothing this
//! endpoint could ever resolve, whatever else is true of it. That makes it a fault in the
//! REQUEST — reported before the member's declared bounds are weighed and before any lookup
//! in this service's state, so an over-long ARN with a Region of another endpoint is refused
//! for its Region rather than for its length, and one this account holds no resource under
//! is not reported as a resource that is merely missing.
//!
//! Every OTHER refusal decided before a handler runs is the validation layer's, under the
//! code that layer answers with, and keeps its envelope clause for clause — with four
//! differences this service owns:
//!
//! * a `@required` member carrying a nested CONFIGURATION STRUCTURE that the request omitted
//!   is reported by the sentence naming that member, where a required member holding a value
//!   of its own keeps the clause about that value's absence;
//! * an enumerated type's admissible values are listed in the order the TABLE holding them
//!   is walked, in ascending bucket of each value's own string hash
//!   (`service_common::validation_message::in_hashed_enum_order`, the tree's one home for
//!   that order), whatever order the model declares them in;
//! * a clause about a COLLECTION member quotes the collection the request carried
//!   (`service_common::validation_message::quoting_the_submitted_collection`), where the
//!   framework's walk has only a summary of that collection's SIZE — which is not a value
//!   any caller sent; and
//! * the clauses about ONE member are stated with its `@pattern` requirement first
//!   (`service_common::validation_message::in_pattern_first_order`), because the expression a
//!   value must match is the shape of that value and every other requirement is a bound on
//!   it; and
//! * that expression is quoted as this service PUBLISHES it for the member's SHAPE
//!   (`service_common::validation::unanchored_where_published`, the tree's one home for that
//!   rendering): the model's own text, the `^`/`$` pair it wraps around the expression
//!   included, except for the shapes this API publishes without that pair
//!   ([`PUBLISHED_UNANCHORED`]). Which of the two a shape takes cannot be read off the
//!   expression — both are spelled `^…$` in the model — so it is reference data about the
//!   shape, keyed by the expression and therefore the same in every operation and binding
//!   carrying a value of it. The CHECK runs the model's expression as written, as it always
//!   did.
//!
//! # Why a per-operation wrapper
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations ALONE — never the request they were found in, and never the operation
//! whose input schema declares the members they name. The submitted collection and the
//! model's own spelling of an omitted member are both unreachable from there, so
//! [`StatingItsOwnRefusals`] is where this wording lives: a per-operation wrapper, which has
//! the request and can re-read it.
//!
//! Nothing is re-implemented and no check is repeated in other words: the violations come
//! from the tree's shared collecting walk
//! (`service_common::validation::refusing_violations_with_echoes`, which runs the protocol's
//! own deserializer and the framework's own `constraints::validate` and owns every bound on
//! what one clause may quote), each clause is the framework's own `Violation::message` over
//! a requirement quoted by the tree's own rendering of it, the envelope over them is the
//! framework's own
//! (`service_common::validation_message::envelope_over`), and the status and the wire
//! envelope come from the framework's refusal channel. A request that breaks nothing is
//! handed to the wrapped operation untouched.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::{Schema, ShapeType};
use aws_smithy_schema_server::constraints::path;
use aws_smithy_schema_server::ProtocolError;
use service_common::validation::{
    refusing_violations_with_mapped_echoes_and_leaves, unanchored_where_published, SubmittedEcho,
};
use service_common::validation_message::{
    envelope_over, in_hashed_enum_order, in_pattern_first_order, quoting_the_submitted_collection,
};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Refused, Service, Violation,
    ViolationKind,
};

use crate::ops::types::InvalidRequestException;

/// The wire code (`__type`) the one modelled client error of this service renders under.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The status that error declares (`httpError` 400 on
/// `com.amazonaws.datasync#InvalidRequestException`).
const REFUSED_STATUS: u16 = 400;

/// The code the framework's own refusal channel names for a value outside a modelled
/// constraint. Kept for every constraint class this service has no sentence of its own for,
/// so such a refusal reads exactly as it did before this layer existed.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The ARN namespace segment every ARN addressing one of THIS service's resources carries
/// (`arn:<partition>:datasync:<region>:<account>:<resource>`), as each of this model's
/// resource-ARN patterns spells it.
///
/// Read off the broken `@pattern` expression itself, so the model decides which members are
/// this service's own ARNs: an ARN belonging to another service (an IAM role, an S3 bucket,
/// an EFS file system) names that service's namespace instead and keeps the framework's own
/// constraint clause.
const DATASYNC_ARN_NAMESPACE: &str = ":datasync:";

/// The expressions this API publishes WITHOUT the `^`/`$` pair the model wraps around them,
/// keyed by the expression itself: what a service publishes belongs to the SHAPE, so it holds
/// for every member targeting that shape, in any operation and in whatever binding carried the
/// value. Every other expression is quoted as the model declares it.
///
/// The one row is the pagination token every paginated list of this service takes and returns
/// (`com.amazonaws.datasync#NextToken`, `smithy_query(query="shape",shape="NextToken")`),
/// whose character class this API publishes bare; the members holding a path, a credential or
/// another vendor's ARN publish the whole-value form the model declares.
const PUBLISHED_UNANCHORED: &[&str] = &["^[a-zA-Z0-9=_-]+$"];

/// How this service words a request it refuses before `Op`'s handler runs, or `None` when the
/// request earns no such refusal — in which case the operation behind this layer is served.
///
/// `endpoint_region` is the Region the endpoint that took the request serves, which the ARNs
/// the request carries are read against.
///
/// The two classes answered as the modelled client error come first — a value that is not a
/// well-formed ARN of one of this service's resources, then one that is but names another
/// Region — and both are decided ahead of the member bounds the model declares, because
/// neither depends on them. Everything else is the validation layer's envelope, restated only
/// where this service words a sentence of its own, lists an enumerated value set in its own
/// order or quotes a collection the request carried.
pub fn stated_refusal<Op: Operation>(
    svc: &dyn Service,
    req: &RtRequest,
    endpoint_region: &str,
) -> Option<RtResponse> {
    // ONE read of the request answers both halves: the violations its own modelled
    // constraints found, and the values the request carried at each member — which the
    // Region rule needs for a member the walk found nothing wrong with at all.
    //
    // That read and the input schema below are the ONLY things about `Op` here; everything
    // decided over them is [`stated_refusal_over`], which names no operation type, so this
    // service's wording is compiled once rather than once per operation served through this
    // layer.
    let (refusing, _collections, leaves) =
        refusing_violations_with_mapped_echoes_and_leaves::<Op>(svc.definition().protocol(), req);
    stated_refusal_over(
        svc,
        req,
        Op::INPUT_SCHEMA,
        endpoint_region,
        refusing,
        &leaves,
    )
}

/// [`stated_refusal`] over a request already READ, for an operation held as its input SCHEMA
/// rather than as a type: the one body of this service's refusal wording.
fn stated_refusal_over(
    svc: &dyn Service,
    req: &RtRequest,
    input_schema: &Schema,
    endpoint_region: &str,
    refusing: Vec<(Violation, SubmittedEcho)>,
    leaves: &[(String, String)],
) -> Option<RtResponse> {
    if let Some(refusal) = malformed_resource_arn(&refusing) {
        if let Some(response) = modelled_refusal_response(svc, req, refusal) {
            return Some(response);
        }
    }
    if let Some(refusal) = arn_outside_the_endpoint_region(leaves, endpoint_region) {
        if let Some(response) = modelled_refusal_response(svc, req, refusal) {
            return Some(response);
        }
    }
    if refusing.is_empty() {
        return None;
    }
    constraint_refusal(svc, req, input_schema, refusing)
}

/// The refusal an ARN addressing one of this service's resources in another Region earns, or
/// `None` when every such ARN `leaves` carries names the Region `endpoint_region` serves.
///
/// WHICH values are read: the ones that PARSE as an ARN in this service's own namespace
/// (`service_common::arn::parse_of`), wherever the request carried them — a member of its
/// own, an element of a list of them, a member of a nested configuration structure — because
/// what makes a value addressable by this API is the namespace it names and not which member
/// held it. A value of another vendor's namespace, and one that is no ARN at all, name no
/// resource of this service and are left to the clauses above.
///
/// An ARN whose Region field is EMPTY names no Region to compare, so it keeps the refusal
/// its shape earns: every resource ARN of this service is regional, and the modelled patterns
/// require that field.
///
/// The first such value decides the refusal: it is the same refusal whichever of a request's
/// ARNs named another Region, so there is nothing to choose between two of them.
fn arn_outside_the_endpoint_region(
    leaves: &[(String, String)],
    endpoint_region: &str,
) -> Option<InvalidRequestException> {
    leaves.iter().find_map(|(_at, value)| {
        let named = ::service_common::arn::parse_of(value, crate::state::ARN_NAMESPACE)?.region;
        (!named.is_empty() && named != endpoint_region).then(|| arn_region_refusal(named))
    })
}

/// The refusal an ARN naming a Region this endpoint does not serve earns: the parameter
/// class, and the sentence naming the Region the caller's own ARN carried.
///
/// The fixed text is the sentence around the single slot, which holds the ARN's Region field
/// as the request spelled it; neither the Region this endpoint serves nor the ARN itself is
/// part of it. This class carries the parameter code member alone, for the same reason the
/// clause above does: an ARN's Region is read ahead of the layer that resolves a DataSync
/// resource, and that layer is the one which sets the second code member as well.
fn arn_region_refusal(named: &str) -> InvalidRequestException {
    InvalidRequestException {
        message: Some(format!(
            "Invalid parameter: ARN region ({named}) must match service endpoint region."
        )),
        error_code: Some(crate::state::INVALID_PARAMETER_CODE.to_string()),
        datasync_error_code: None,
    }
}

/// The refusal this service states for one the framework raised with no request at hand —
/// [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal)'s seam,
/// which is handed the violations alone.
///
/// The one restatement that needs neither the request nor the operation: an enumerated
/// type's value set belongs to the TYPE, so it is listed in this service's order wherever
/// that type is carried. A clause about a collection states the framework's own value here,
/// because the collection itself is only in the request. `None` keeps the framework's whole
/// wording.
pub fn stated_violations(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let stated: Vec<Violation> = violations.iter().map(in_hashed_enum_order).collect();
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: envelope_over(&clauses_in_stated_order(&stated))?,
    })
}

/// The clauses of one refusal, in the order this service states them: a member's
/// `@pattern` requirement BEFORE that member's other requirements, the members themselves
/// in the order the validating walk found them.
///
/// The expression a value must match is the SHAPE of that value and every other requirement
/// is a bound on it, so a request that breaks two requirements of one member is refused with
/// the expression first. Only the ORDER and the RENDERING of that expression are this
/// service's: each clause is the framework's own ([`Violation::message`]) over the model's own
/// expression as this service publishes it ([`as_published`]), and the order itself is the
/// tree's one home for it ([`in_pattern_first_order`]).
fn clauses_in_stated_order(stated: &[Violation]) -> Vec<String> {
    in_pattern_first_order(stated)
        .into_iter()
        .map(|violation| as_published(violation).message())
        .collect()
}

/// `violation` with a `@pattern` requirement quoted as this service PUBLISHES the expression
/// for the member's shape: the model's own text, the `^`/`$` pair it writes around the
/// expression included, and that pair dropped for the shapes this API publishes without it
/// ([`PUBLISHED_UNANCHORED`], read by `unanchored_where_published` — the tree's one home for
/// that rendering).
///
/// Every other class is handed on untouched, and the CHECK is unaffected: the model's
/// expression as written is what the validating walk ran.
fn as_published(violation: &Violation) -> Violation {
    match &violation.kind {
        ViolationKind::Pattern(pattern) => Violation {
            kind: ViolationKind::Pattern(unanchored_where_published(pattern, PUBLISHED_UNANCHORED)),
            ..violation.clone()
        },
        _ => violation.clone(),
    }
}

/// The modelled client error a value that is not a well-formed ARN of one of this service's
/// resources earns, or `None` when `refusing` holds no such violation.
///
/// The first one decides the refusal: it is the same refusal whichever of a request's ARN
/// members held the value, so there is nothing to choose between two of them.
fn malformed_resource_arn(
    refusing: &[(Violation, SubmittedEcho)],
) -> Option<InvalidRequestException> {
    refusing
        .iter()
        .find_map(|(violation, echo)| match &violation.kind {
            ViolationKind::Pattern(expression) if expression.contains(DATASYNC_ARN_NAMESPACE) => {
                Some(datasync_arn_refusal(&submitted(violation, echo)?))
            }
            _ => None,
        })
}

/// The value the request carried at the member `violation` is about, as a sentence quoting it
/// states it: the submitted value when the collecting walk could render it, and otherwise
/// whatever the framework's own walk stored on the violation.
///
/// The walk's rendering is asked first because the framework's is elided past a ceiling of
/// its own, and a sentence that quotes an ARN quotes the ARN the request sent.
fn submitted(violation: &Violation, echo: &SubmittedEcho) -> Option<String> {
    match echo {
        SubmittedEcho::Rendered(value) => Some(value.clone()),
        _ => violation.value.clone(),
    }
}

/// The refusal a value that is not a well-formed ARN of one of this service's resources
/// earns: the parameter class, and the sentence naming the value that is not one.
///
/// The fixed text is the sentence around the single slot, which holds the value the request
/// carried; the raw expression the value had to match is not part of it, and is not
/// disclosed. This class carries the parameter code member alone: an ARN's SHAPE is read
/// ahead of the layer that resolves a DataSync resource, and that layer is the one which
/// sets the second code member as well.
fn datasync_arn_refusal(arn: &str) -> InvalidRequestException {
    InvalidRequestException {
        message: Some(format!(
            "Invalid parameter: DataSync ARN ({arn}) must match datasync resource regex."
        )),
        error_code: Some(crate::state::INVALID_PARAMETER_CODE.to_string()),
        datasync_error_code: None,
    }
}

/// The whole message a request that omitted a required CONFIGURATION STRUCTURE is refused
/// with: fixed text around the member's name, spelled as the MODEL declares it rather than
/// as a violation path spells one.
fn must_specify(member: &str) -> String {
    format!("Must specify {member}")
}

/// The member name an absent-required-member violation is reported by the sentence above
/// rather than by the validation layer's constraint clause, or `None` when no violation in
/// `violations` is one of those.
///
/// WHICH absent member is: one whose target is a nested CONFIGURATION STRUCTURE — the member
/// carries no value of its own, so there is nothing for a clause to quote and this service
/// names the member instead. A required member holding a VALUE (an ARN, a name, a list)
/// keeps the validation layer's own clause, which quotes that value's absence. Both facts are
/// read off the operation's input schema, so the model decides which members each sentence
/// covers.
///
/// A member nested inside a request structure keeps the clause too: its own shape is not
/// reachable from a member schema, so this layer cannot spell it as the model does.
fn absent_configuration(input_schema: &Schema, violations: &[Violation]) -> Option<String> {
    let absent = violations
        .iter()
        .find(|violation| matches!(violation.kind, ViolationKind::MissingRequiredMember))?;
    input_schema.members().iter().find_map(|member| {
        let name = member.member_name()?;
        (path::member(name) == absent.path && matches!(member.shape_type(), ShapeType::Structure))
            .then(|| name.to_string())
    })
}

/// `refusing` as the validation layer's own report, with the halves this service
/// states differently: the sentence an absent configuration structure is named by, an
/// enumerated type's value set in this service's order, a clause about a collection
/// quoting the collection the request carried, and a member's requirements ordered with its
/// expression first and that expression quoted as this service publishes it for its shape.
///
/// Every other clause is the framework's own sentence over the violation as stated, and the
/// envelope over them is the framework's own, so nothing else about the report moves — the
/// code stays the one that layer answers with, because this is that layer's refusal and not
/// one of the service's own modelled failures.
fn constraint_refusal(
    svc: &dyn Service,
    req: &RtRequest,
    input_schema: &Schema,
    refusing: Vec<(Violation, SubmittedEcho)>,
) -> Option<RtResponse> {
    let stated: Vec<Violation> = refusing
        .into_iter()
        .map(|(violation, echo)| {
            quoting_the_submitted_collection(in_hashed_enum_order(&violation), echo)
        })
        .collect();
    let message = match absent_configuration(input_schema, &stated) {
        Some(member) => must_specify(&member),
        None => envelope_over(&clauses_in_stated_order(&stated))?,
    };
    Some(svc.definition().refusal_response(
        ProtocolError::Invalid(stated),
        Some(Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message,
        }),
        req,
    ))
}

/// `refusal` as this service answers it: the modelled client error, serialized through the
/// model's own schema in the envelope of the protocol `req` is served in — the same path a
/// handler-raised `InvalidRequestException` takes, so both code members and the message
/// reach the wire the one way.
fn modelled_refusal_response(
    svc: &dyn Service,
    req: &RtRequest,
    refusal: InvalidRequestException,
) -> Option<RtResponse> {
    svc.definition()
        .wire_protocol(req)
        .protocol()
        .serialize_error(
            &refusal,
            &crate::ops::types::SCHEMA_INVALID_REQUEST_EXCEPTION,
            INVALID_REQUEST_EXCEPTION,
            REFUSED_STATUS,
        )
        .ok()
}

/// One modelled operation, served so that a request its own modelled constraints refuse is
/// worded the way THIS service words such a refusal.
///
/// It makes no routing decision and holds no state of its own: the operation it wraps is the
/// one the generated routing table names for the same key, built from the SAME shared engine,
/// and a request this wrapper does not refuse is handed to the framework's own per-request
/// sequence (`smithy_server_runtime::run_operation_http`) exactly as the generated
/// per-operation shim hands it — so the framework still owns the whole deserialize ->
/// validate -> handle -> serialize sequence and every status, shape and message it answers
/// with.
///
/// What it wraps is the AUDITED operation ([`super::management_events::audited_table`]), with
/// the audited call INSIDE: a record reports the operation's own input and outcome, so this
/// wrapper cannot change the document a lookup reports — and a request it refuses before the
/// handler ran is answered without the typed call a record is built from ever happening,
/// which is the one class of answer event history does not hold.
///
/// The cost is DELIBERATE: an accepted request's body is read twice, here and in the
/// operation's own sequence, because the framework hands no already-built input to an
/// operation.
pub struct StatingItsOwnRefusals<Op> {
    operation: Op,
}

impl<Op> StatingItsOwnRefusals<Op> {
    /// Wrap one operation, already constructed from the shared engine.
    pub fn new(operation: Op) -> Self {
        Self { operation }
    }
}

impl<Op> ErasedOperation for StatingItsOwnRefusals<Op>
where
    Op: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The whole refusal is decided — and the borrow of the definition it is
            // rendered through taken and dropped — BEFORE the await below:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding one across that
            // await would make this future non-`Send`.
            // The Region this endpoint serves is the one the request was signed for, the
            // same reading every handler that MINTS an ARN puts in it
            // (`crate::state::request_region`), so an ARN this service handed out always
            // names the Region of the endpoint that handed it out.
            if let Some(refused) =
                stated_refusal::<Op>(svc, req, &crate::state::request_region(ctx))
            {
                return refused;
            }
            // The envelope a FRAMEWORK-level failure of this operation renders in: the one
            // of the protocol this request is served in, which this service's two framings
            // (`smithy_query(query="service_info")` -> `awsJson1_1`, `rpcv2Cbor`) answer
            // differently. Read off the definition here, where the borrow is released at
            // the semicolon, and handed to the framework's own sequence exactly as the
            // generated per-operation shim hands it — so wrapping an operation cannot move
            // such a failure into the other framing's envelope.
            let envelope = svc.definition().wire_protocol(req).envelope();
            ::smithy_server_runtime::run_operation_http(&self.operation, svc, req, ctx, envelope)
                .await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}
