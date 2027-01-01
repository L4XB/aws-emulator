// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints a related-item write's request BODY carries at a UNION member,
//! which the centralized validating walk does not reach.
//!
//! # The gap
//!
//! The framework's deserialize -> validate -> handle sequence enforces a member's `@length`,
//! `@range`, `@pattern` and value set by reading the trait map codegen attached to that
//! member's schema. A STRUCTURE member carries one; a UNION member does not — a generated
//! union declares each member by name, type and index alone — so a constraint the model
//! declares on a union member reaches no check at all, and a request breaking it is read as
//! valid and handed to the handler.
//!
//! # Where it is enforced, and how it is stated
//!
//! A request body that breaks a modelled constraint of one of these operations is refused by
//! the layer AHEAD of the handlers, under that layer's own code and its one fixed sentence
//! ([`crate::service`] states the rule and [`crate::service::body_door`] wires it). That is
//! where a constraint a union member declares belongs too: it is a property of the REQUEST
//! alone, broken before any identifier is resolved, so stating it anywhere else would report
//! one body rejection in two voices depending on which KIND of member carried the value.
//!
//! The door reads its violations off the framework's own walk and so cannot see these, which
//! is why this is a layer of its own, served in FRONT of the door: it reads the request through
//! the protocol the service serves it in, measures the union members the model constrains, and
//! answers the door's own rejection ([`::service_common::front_door::rejection`], the one home
//! for that code and that sentence) for a body outside one. A body that breaks nothing here is
//! handed on untouched, so every other refusal — the door's own, and every modelled error
//! behind it — is unchanged.
//!
//! # What it measures
//!
//! Every union member the model constrains anywhere in the body of the operations served
//! behind it: in the two implemented related-item writes, the `content` union (and
//! `FieldValueUnion` beneath it, reached through a `Custom` content's `fields` and an `Sla`
//! content's `targetFieldValues`), the `caseIdentifier` of each batch entry, and
//! `performedBy`; in `SearchCases`, the value every clause of its `filter` compares with —
//! the same `FieldValueUnion` — and the two clause LISTS that filter union nests through.
//! Which members those are is not a
//! guess — [`tests::the_table_is_every_constrained_union_member_of_those_request_bodies`]
//! re-derives the set from the shipped model, so a member the model later constrains fails
//! there rather than going unenforced.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::service_common::front_door::FrontDoor;
use ::service_common::unapplied_patterns::modelled_pattern_admits;
use ::service_common::validation::{quoted_echo, MAX_VIOLATIONS};
use ::smithy_server_runtime::{
    BoxFuture, DeserializableStruct, ErasedOperation, Operation, OperationContext,
    OperationRoutingTable, ServerHttpProtocol, Service, Violation, ViolationKind,
};
use ::std::sync::Arc;

use crate::ops::types::{
    BatchCreateRelatedItemInput, CaseFilter, CaseIdentifierUnion, CreateRelatedItemInput,
    FieldValue, FieldValueUnion, RelatedItemInputContent, SearchCasesInput, SlaInputContent,
    UserUnion, BATCH_CREATE_RELATED_ITEM_INPUT_SCHEMA, CREATE_RELATED_ITEM_INPUT_SCHEMA,
    SEARCH_CASES_INPUT_SCHEMA,
};

/// What the model declares the value of ONE union member has to satisfy.
///
/// Keyed by the member's own Smithy shape id rather than by the operation or the path it was
/// carried at, because a constraint belongs to the MEMBER: the same union reached from two
/// operations, or at two depths, is held to one rule.
#[derive(Debug)]
struct DeclaredMember {
    /// The union member's shape id, as the model spells it.
    id: &'static str,
    /// The inclusive minimum its `@length` declares, if any.
    min_length: Option<i64>,
    /// The inclusive maximum its `@length` declares, if any.
    max_length: Option<i64>,
    /// Its `@pattern`, verbatim as the model declares it.
    pattern: Option<&'static str>,
    /// Whether the member is `@sensitive`, in which case no clause about it states its value.
    sensitive: bool,
}

/// The string value a `FieldValue` carries.
const STRING_VALUE: &str = "com.amazonaws.connectcases#FieldValueUnion$stringValue";

/// The two forms a batch entry may address its case by.
const CASE_ID: &str = "com.amazonaws.connectcases#CaseIdentifierUnion$caseId";
const REFERENCE_ID: &str = "com.amazonaws.connectcases#CaseIdentifierUnion$referenceId";

/// The two forms `performedBy` may name an entity by.
const USER_ARN: &str = "com.amazonaws.connectcases#UserUnion$userArn";
const CUSTOM_ENTITY: &str = "com.amazonaws.connectcases#UserUnion$customEntity";

/// The two clause LISTS a case filter nests through, whose `@length` the union declares on
/// the member rather than on the list shape.
const AND_ALL: &str = "com.amazonaws.connectcases#CaseFilter$andAll";
const OR_ALL: &str = "com.amazonaws.connectcases#CaseFilter$orAll";

/// Every union member the model constrains in the body of a related-item write.
///
/// Source: the union shapes those two request shapes reach —
/// `smithy_query(query="shape", shape="RelatedItemInputContent,SlaInputContent,FieldValueUnion,CaseIdentifierUnion,UserUnion")`.
/// The members of `RelatedItemInputContent` and `SlaInputContent` target structures and declare
/// no constraint of their own, so they have no entry; the five below are the whole set, which
/// [`tests::the_table_is_every_constrained_union_member_of_those_request_bodies`] re-derives
/// from the shipped model.
static DECLARED_MEMBERS: &[DeclaredMember] = &[
    DeclaredMember {
        id: STRING_VALUE,
        min_length: None,
        max_length: Some(4_100),
        pattern: None,
        sensitive: false,
    },
    DeclaredMember {
        id: CASE_ID,
        min_length: Some(1),
        max_length: Some(500),
        pattern: Some("^[A-Za-z0-9\\-._/:#=+-]*$"),
        sensitive: false,
    },
    DeclaredMember {
        id: REFERENCE_ID,
        min_length: Some(1),
        max_length: Some(50),
        pattern: Some("^[A-Za-z0-9\\-._/:#=+-]*$"),
        sensitive: false,
    },
    DeclaredMember {
        id: USER_ARN,
        min_length: Some(1),
        max_length: Some(500),
        pattern: None,
        sensitive: false,
    },
    DeclaredMember {
        id: CUSTOM_ENTITY,
        min_length: Some(1),
        max_length: Some(500),
        pattern: Some("^[a-zA-Z0-9_\\-\\.@:/ ]*[a-zA-Z0-9_\\-\\.@:/]$"),
        sensitive: true,
    },
    DeclaredMember {
        id: AND_ALL,
        min_length: None,
        max_length: Some(10),
        pattern: None,
        sensitive: false,
    },
    DeclaredMember {
        id: OR_ALL,
        min_length: None,
        max_length: Some(10),
        pattern: None,
        sensitive: false,
    },
];

/// Every modelled constraint the body of ONE request breaks at a union member, read off the
/// request the way the operation behind this layer reads it.
///
/// A plain function pointer rather than a closure or a type parameter, so this layer is ONE
/// type and one compiled body however many operations it serves: what it carries is the read,
/// not the operation's type.
type BodyViolations = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// One modelled operation, served with the constraints its body's union members declare
/// measured BEFORE the layers behind it see the request.
pub struct BoundedBody {
    /// The layers behind this one: the body-validating door and, behind it, the operation.
    served: Box<dyn ErasedOperation>,
    /// What this operation's own body has to satisfy at its union members.
    outside: BodyViolations,
}

impl BoundedBody {
    /// Serve `served` with `outside`'s constraints measured first.
    fn new(served: Box<dyn ErasedOperation>, outside: BodyViolations) -> Self {
        Self { served, outside }
    }

    /// The constraints `req` breaks, or an empty list for a body that breaks none — in which
    /// case the layers behind this one serve it.
    ///
    /// The protocol is read, used and dropped inside this one call: `&dyn
    /// ErasedServiceDefinition` is not `Sync`, so holding it across the caller's await would
    /// make that future non-`Send`. It is resolved the way the door behind this layer resolves
    /// it — the service's own codec where it replaces the model-derived one — so this layer
    /// cannot read a request differently from the walk that follows it.
    fn refused(&self, svc: &dyn Service, req: &RtRequest) -> Vec<Violation> {
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
        (self.outside)(protocol, req)
    }
}

impl ErasedOperation for BoundedBody {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let refused = self.refused(svc, req);
        match refused.is_empty() {
            // The body rejection this endpoint states, which is the door's own: the code and
            // the sentence come from the one place that owns them.
            false => ::service_common::served_future::answered(
                ::service_common::front_door::rejection(svc, req, refused),
            ),
            true => self.served.run(svc, req, ctx),
        }
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

/// Serve the two implemented related-item writes and `SearchCases` behind this layer, each
/// in front of the same front door every other operation of this service is served behind.
///
/// `UpdateRelatedItem` is not here: it is still the scaffolded 501, so no request reaches a
/// union member through it.
pub fn serve<Eng: Send + Sync + 'static>(table: &mut OperationRoutingTable, engine: &Arc<Eng>) {
    type Batch<Eng> = crate::ops::batch_create_related_item::BatchCreateRelatedItem<Eng>;
    type Single<Eng> = crate::ops::create_related_item::CreateRelatedItem<Eng>;
    type Search<Eng> = crate::ops::search_cases::SearchCases<Eng>;
    table.add_operation(
        <Batch<Eng> as Operation>::NAME,
        Box::new(BoundedBody::new(
            Box::new(FrontDoor::new(Batch::new(Arc::clone(engine)))),
            batch_create_related_item_body,
        )),
    );
    table.add_operation(
        <Single<Eng> as Operation>::NAME,
        Box::new(BoundedBody::new(
            Box::new(FrontDoor::new(Single::new(Arc::clone(engine)))),
            create_related_item_body,
        )),
    );
    table.add_operation(
        <Search<Eng> as Operation>::NAME,
        Box::new(BoundedBody::new(
            Box::new(FrontDoor::new(Search::new(Arc::clone(engine)))),
            search_cases_body,
        )),
    );
}

/// The constraints `BatchCreateRelatedItem`'s body breaks at a union member.
///
/// At most [`MAX_VIOLATIONS`] of them, the ceiling the framework's own collecting walk states,
/// so what one request can make this layer render is a constant of the shared crate rather than
/// something the request's own list lengths choose.
fn batch_create_related_item_body(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    let Some(input) = read::<BatchCreateRelatedItemInput>(
        protocol,
        req,
        BATCH_CREATE_RELATED_ITEM_INPUT_SCHEMA,
    ) else {
        return Vec::new();
    };
    let addressed = input.cases.iter().enumerate().filter_map(|(index, entry)| {
        case_identifier_violation(
            &format!("cases.{}.member.caseIdentifier", index + 1),
            &entry.case_identifier,
        )
    });
    content_violations(&input.content)
        .into_iter()
        .chain(addressed)
        .chain(performed_by_violation(input.performed_by.as_ref()))
        .take(MAX_VIOLATIONS)
        .collect()
}

/// The constraints `CreateRelatedItem`'s body breaks at a union member, under the same ceiling.
fn create_related_item_body(protocol: &dyn ServerHttpProtocol, req: &RtRequest) -> Vec<Violation> {
    let Some(input) =
        read::<CreateRelatedItemInput>(protocol, req, CREATE_RELATED_ITEM_INPUT_SCHEMA)
    else {
        return Vec::new();
    };
    content_violations(&input.content)
        .into_iter()
        .chain(performed_by_violation(input.performed_by.as_ref()))
        .take(MAX_VIOLATIONS)
        .collect()
}

/// The constraints `SearchCases`'s body breaks at a union member: the bound the model
/// declares on each clause LIST its `filter` nests through, and the one it declares on the
/// value each clause compares with.
///
/// The walk is iterative and bounded by [`MAX_CLAUSES_MEASURED`], so what one request can
/// make this layer do is a constant of this module rather than something the request's own
/// nesting chooses; the handler behind the door holds the tree to its own ceilings in its
/// own words.
fn search_cases_body(protocol: &dyn ServerHttpProtocol, req: &RtRequest) -> Vec<Violation> {
    let Some(input) = read::<SearchCasesInput>(protocol, req, SEARCH_CASES_INPUT_SCHEMA) else {
        return Vec::new();
    };
    let Some(filter) = input.filter.as_ref() else {
        return Vec::new();
    };
    let mut found: Vec<Violation> = Vec::new();
    let mut pending: Vec<(&CaseFilter, String)> = vec![(filter, "filter".to_string())];
    let mut measured: usize = 0;
    while let Some((clause, path)) = pending.pop() {
        measured += 1;
        if measured > MAX_CLAUSES_MEASURED || found.len() >= MAX_VIOLATIONS {
            break;
        }
        match clause {
            CaseFilter::Field(field) => {
                let operand = crate::state::field_filter_operand(field);
                found.extend(field_value_violation(
                    &format!("{path}.field.value"),
                    &operand.value,
                ));
            }
            CaseFilter::Tag(_) => {}
            CaseFilter::Not(inner) => pending.push((inner, format!("{path}.not"))),
            CaseFilter::andAll(clauses) => {
                found.extend(collection_violation(AND_ALL, &path, clauses.len()));
                pending.extend(
                    clauses
                        .iter()
                        .enumerate()
                        .map(|(index, clause)| {
                            (clause, format!("{path}.andAll.{}.member", index + 1))
                        }),
                );
            }
            CaseFilter::orAll(clauses) => {
                found.extend(collection_violation(OR_ALL, &path, clauses.len()));
                pending.extend(clauses.iter().enumerate().map(|(index, clause)| {
                    (clause, format!("{path}.orAll.{}.member", index + 1))
                }));
            }
        }
    }
    found.truncate(MAX_VIOLATIONS);
    found
}

/// Most filter clauses this layer measures in one request. The tree a body can carry nests
/// without a modelled bound on its DEPTH, so the walk stops here and leaves a deeper tree to
/// the handler, which refuses it in its own words.
const MAX_CLAUSES_MEASURED: usize = 100;

/// `req` read into `T` through `protocol`, or `None` when it does not read as that shape at
/// all — a body no codec can read is left to the layers behind this one, which answer it in
/// their own envelope.
///
/// Deliberately NOT validated here: every constraint the walk DOES reach is still the walk's
/// to find.
fn read<T: DeserializableStruct>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    schema: &'static Schema,
) -> Option<T> {
    let mut deserializer = protocol.deserialize_input(req, schema).ok()?;
    let read = T::deserialize(&mut *deserializer);
    drop(deserializer);
    read.ok()
}

/// Every modelled constraint a related item's `content` breaks at a union member beneath it, at
/// most [`MAX_VIOLATIONS`] of them.
///
/// `Comment`, `Contact`, `File` and `ConnectCase` content reach no constrained union member:
/// their shapes are structures, whose members the walk already holds to their bounds.
fn content_violations(content: &RelatedItemInputContent) -> Vec<Violation> {
    match content {
        RelatedItemInputContent::Custom(custom) => {
            field_value_violations("content.custom.fields", &custom.fields)
        }
        RelatedItemInputContent::Sla(SlaInputContent::slaInputConfiguration(configuration)) => {
            configuration
                .target_field_values
                .iter()
                .flatten()
                .enumerate()
                .filter_map(|(index, value)| {
                    field_value_violation(
                        &format!(
                            "content.sla.slaInputConfiguration.targetFieldValues.{}.member",
                            index + 1
                        ),
                        value,
                    )
                })
                .take(MAX_VIOLATIONS)
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Every constraint the `value` of one `fields` list breaks, each stated at the position that
/// element holds — the same path the framework's own walk spells for a list element
/// (`<list>.<1-based position>.member`) — and at most [`MAX_VIOLATIONS`] of them.
fn field_value_violations(path: &str, fields: &[FieldValue]) -> Vec<Violation> {
    fields
        .iter()
        .enumerate()
        .filter_map(|(index, field)| {
            field_value_violation(&format!("{path}.{}.member.value", index + 1), &field.value)
        })
        .take(MAX_VIOLATIONS)
        .collect()
}

/// The constraint the field value at `path` breaks, or `None` when the member it carries
/// declares none or satisfies the ones it declares.
fn field_value_violation(path: &str, value: &FieldValueUnion) -> Option<Violation> {
    match value {
        FieldValueUnion::stringValue(text) => violation(STRING_VALUE, path, text),
        _ => None,
    }
}

/// The constraint the case identifier at `path` breaks, or `None` when it breaks none.
fn case_identifier_violation(path: &str, identifier: &CaseIdentifierUnion) -> Option<Violation> {
    match identifier {
        CaseIdentifierUnion::caseId(case_id) => violation(CASE_ID, path, case_id),
        CaseIdentifierUnion::referenceId(reference_id) => {
            violation(REFERENCE_ID, path, reference_id)
        }
    }
}

/// The constraint `performedBy` breaks, or `None` when the request names no entity or the one
/// it names breaks none.
fn performed_by_violation(performed_by: Option<&UserUnion>) -> Option<Violation> {
    match performed_by? {
        UserUnion::userArn(arn) => violation(USER_ARN, "performedBy", arn),
        UserUnion::customEntity(entity) => violation(CUSTOM_ENTITY, "performedBy", entity),
    }
}

/// The violation `submitted` breaks of the constraints declared for union member `id`, stated
/// at the member's own path under `union_path`, or `None` when it breaks none.
///
/// `@length` is checked before `@pattern`, the order the framework's own walk runs them in, so
/// a value breaking both is reported on the same one either path finds it by, and `@length`
/// counts characters exactly as that walk counts them. A member no entry names declares no
/// constraint and breaks nothing.
fn violation(id: &str, union_path: &str, submitted: &str) -> Option<Violation> {
    let declared = DECLARED_MEMBERS.iter().find(|member| member.id == id)?;
    let measured = i64::try_from(submitted.chars().count()).unwrap_or(i64::MAX);
    let kind = match (declared.min_length, declared.max_length) {
        (Some(min), _) if measured < min => ViolationKind::MinLength(min),
        (_, Some(max)) if measured > max => ViolationKind::MaxLength(max),
        _ => match declared.pattern {
            Some(pattern) if !modelled_pattern_admits(pattern, submitted) => {
                ViolationKind::Pattern(pattern.to_string())
            }
            _ => return None,
        },
    };
    Some(Violation {
        path: format!("{union_path}.{}", member_name(id)),
        kind,
        // A `@sensitive` member's value never reaches a clause, exactly as the framework's own
        // walk withholds one.
        value: (!declared.sensitive).then(|| quoted_echo(submitted).into_owned()),
        sensitive: declared.sensitive,
    })
}

/// The `@length` violation a COLLECTION carried at union member `id` breaks, or `None` when
/// its length is one the member declares.
///
/// The same entry as a text member's, measured on the element count rather than on the
/// character count — which is how the framework's own walk measures a list — and stating no
/// value, there being no scalar the clause could echo.
fn collection_violation(id: &str, union_path: &str, len: usize) -> Option<Violation> {
    let declared = DECLARED_MEMBERS.iter().find(|member| member.id == id)?;
    let measured = i64::try_from(len).unwrap_or(i64::MAX);
    let kind = match (declared.min_length, declared.max_length) {
        (Some(min), _) if measured < min => ViolationKind::MinLength(min),
        (_, Some(max)) if measured > max => ViolationKind::MaxLength(max),
        _ => return None,
    };
    Some(Violation {
        path: format!("{union_path}.{}", member_name(id)),
        kind,
        value: None,
        sensitive: false,
    })
}

/// The path segment a union member reports under: the member name its shape id ends with,
/// which every union of this model already spells in lowerCamel.
fn member_name(id: &str) -> &str {
    id.rsplit('$').next().unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use ::serde_json::Value;
    use ::std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::ops::types::{CustomInputContent, SlaInputConfiguration};

    /// A `Custom` content carrying one field whose string value is `length` characters long.
    fn custom(length: usize) -> RelatedItemInputContent {
        RelatedItemInputContent::Custom(CustomInputContent {
            fields: vec![FieldValue {
                id: Some("a-field".to_string()),
                value: FieldValueUnion::stringValue("v".repeat(length)),
                name: None,
            }],
        })
    }

    /// An `Sla` content whose target values carry one string value `length` characters long.
    fn sla(length: usize) -> RelatedItemInputContent {
        RelatedItemInputContent::Sla(SlaInputContent::slaInputConfiguration(
            SlaInputConfiguration {
                name: "an sla".to_string(),
                r#type: "CaseField".to_string(),
                field_id: Some("a-field".to_string()),
                field_name: None,
                target_field_values: Some(vec![FieldValueUnion::stringValue("v".repeat(length))]),
                target_sla_minutes: 60,
            },
        ))
    }

    /// RULE: the `@length` the model declares at a union member is measured on the value the
    /// request carried, at each bound and on each path that reaches one.
    #[test]
    fn a_union_members_declared_length_is_measured_on_what_the_request_carried() {
        // (case, the content, whether the model admits it)
        let rows: Vec<(String, RelatedItemInputContent, bool)> = vec![
            ("custom content one character under the bound".to_string(), custom(4_099), true),
            ("custom content exactly at the bound".to_string(), custom(4_100), true),
            ("custom content one character over the bound".to_string(), custom(4_101), false),
            ("custom content far over the bound".to_string(), custom(9_000), false),
            ("sla target values at the bound".to_string(), sla(4_100), true),
            ("sla target values over the bound".to_string(), sla(4_101), false),
            (
                "a comment, which reaches no constrained union member".to_string(),
                RelatedItemInputContent::Comment(crate::ops::types::CommentContent {
                    body: "b".repeat(9_000),
                    content_type: "Text/Plain".to_string(),
                }),
                true,
            ),
        ];
        for (case, content, admitted) in rows {
            let found = content_violations(&content);
            assert_eq!(
                found.is_empty(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {found:?}"
            );
            if !admitted {
                assert_eq!(
                    found[0].kind,
                    ViolationKind::MaxLength(4_100),
                    "case {case:?}: expected the declared maximum, got {:?}",
                    found[0].kind
                );
            }
        }
    }

    /// RULE: the same measurement over the other union members of these bodies — each bound and
    /// each `@pattern` the model declares, at both ends.
    #[test]
    fn every_other_constrained_union_member_of_these_bodies_is_measured_too() {
        // (case, the member, what the request carried, whether the model admits it)
        let rows: Vec<(&str, &str, String, bool)> = vec![
            ("a case id at its maximum", CASE_ID, "c".repeat(500), true),
            ("a case id over its maximum", CASE_ID, "c".repeat(501), false),
            ("a case id under its minimum", CASE_ID, String::new(), false),
            (
                "a case id outside its pattern",
                CASE_ID,
                "not a case id".to_string(),
                false,
            ),
            (
                "a reference id at its maximum",
                REFERENCE_ID,
                "r".repeat(50),
                true,
            ),
            (
                "a reference id over its maximum",
                REFERENCE_ID,
                "r".repeat(51),
                false,
            ),
            ("a user arn at its maximum", USER_ARN, "u".repeat(500), true),
            (
                "a user arn over its maximum",
                USER_ARN,
                "u".repeat(501),
                false,
            ),
            (
                "a custom entity the pattern admits",
                CUSTOM_ENTITY,
                "an-entity".to_string(),
                true,
            ),
            (
                "a custom entity outside its pattern",
                CUSTOM_ENTITY,
                "trailing space ".to_string(),
                false,
            ),
        ];
        for (case, id, submitted, admitted) in rows {
            let found = violation(id, "member", &submitted);
            assert_eq!(
                found.is_none(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {found:?}"
            );
            // A `@sensitive` member's clause states no value at all, however it broke.
            if let Some(found) = found {
                let sensitive = DECLARED_MEMBERS
                    .iter()
                    .find(|member| member.id == id)
                    .is_some_and(|member| member.sensitive);
                assert_eq!(
                    found.value.is_none(),
                    sensitive,
                    "case {case:?}: expected the value withheld={sensitive}, got {found:?}"
                );
            }
        }
    }

    /// RULE: the table is the MODEL's. Every union member the model constrains anywhere in the
    /// body of these two operations has an entry stating exactly the bounds and the expression
    /// the model declares, and every entry names such a member — so a member the model later
    /// constrains fails here rather than going unenforced.
    #[test]
    fn the_table_is_every_constrained_union_member_of_those_request_bodies() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/smithy-model/com-amazonaws-connectcases-amazonconnectcases.json"
        );
        let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("read {path}: {error}"));
        let model: Value =
            serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("parse {path}: {error}"));
        let shapes = model
            .get("shapes")
            .and_then(Value::as_object)
            .expect("the model states its shapes");
        // What a member declares: the trait on the member node, else the one on the shape it
        // targets — the two places a Smithy model states a member's constraint.
        let declared = |node: &Value, name: &str| -> Option<Value> {
            node.get("traits")
                .and_then(|traits| traits.get(name))
                .cloned()
                .or_else(|| {
                    node.get("target")
                        .and_then(Value::as_str)
                        .and_then(|target| shapes.get(target))
                        .and_then(|shape| shape.get("traits"))
                        .and_then(|traits| traits.get(name))
                        .cloned()
                })
        };
        // Every shape the request bodies served behind this layer reach.
        let mut pending: Vec<String> = vec![
            "com.amazonaws.connectcases#BatchCreateRelatedItemRequest".to_string(),
            "com.amazonaws.connectcases#CreateRelatedItemRequest".to_string(),
            "com.amazonaws.connectcases#SearchCasesRequest".to_string(),
        ];
        let mut seen: BTreeSet<String> = BTreeSet::new();
        // The bounds and the expression one member declares, as the model states them.
        type Declared = (Option<i64>, Option<i64>, Option<String>);
        let mut constrained: BTreeMap<String, Declared> = BTreeMap::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id.clone()) {
                continue;
            }
            let Some(shape) = shapes.get(&id) else {
                continue;
            };
            let kind = shape.get("type").and_then(Value::as_str).unwrap_or("");
            // A list reaches its element shape; a structure or a union its members'.
            if let Some(target) = shape
                .get("member")
                .and_then(|member| member.get("target"))
                .and_then(Value::as_str)
            {
                pending.push(target.to_string());
            }
            for (name, node) in shape
                .get("members")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                if let Some(target) = node.get("target").and_then(Value::as_str) {
                    pending.push(target.to_string());
                }
                if kind != "union" {
                    continue;
                }
                let length = declared(node, "smithy.api#length");
                let pattern = declared(node, "smithy.api#pattern");
                let range = declared(node, "smithy.api#range");
                if length.is_none() && pattern.is_none() && range.is_none() {
                    continue;
                }
                assert!(
                    range.is_none(),
                    "case {id}${name}: the model declares a constraint class this module does \
                     not measure ({range:?})"
                );
                let bound = |key: &str| {
                    length
                        .as_ref()
                        .and_then(|length| length.get(key))
                        .and_then(Value::as_i64)
                };
                constrained.insert(
                    format!("{id}${name}"),
                    (
                        bound("min"),
                        bound("max"),
                        pattern
                            .as_ref()
                            .and_then(Value::as_str)
                            .map(str::to_string),
                    ),
                );
            }
        }
        let stated: BTreeMap<String, Declared> = DECLARED_MEMBERS
            .iter()
            .map(|member| {
                (
                    member.id.to_string(),
                    (
                        member.min_length,
                        member.max_length,
                        member.pattern.map(str::to_string),
                    ),
                )
            })
            .collect();
        assert_eq!(
            stated, constrained,
            "expected the table to state exactly the model's constrained union members, \
             {constrained:?}, got {stated:?}"
        );
    }

    /// Every entry's member name is the segment the clause reports under.
    #[test]
    fn a_members_segment_is_the_name_its_shape_id_ends_with() {
        for member in DECLARED_MEMBERS {
            let segment = member_name(member.id);
            assert!(
                member.id.ends_with(&format!("${segment}")) && !segment.contains('#'),
                "case {:?}: expected the member name, got {segment:?}",
                member.id
            );
        }
    }
}
