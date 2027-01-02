// SPDX-License-Identifier: CC0-1.0

//! The ONE success document that STATES every body member of its output shape, for every
//! service of that class — so two of them cannot answer one absent value two ways.
//!
//! # The rule
//!
//! A success body carries the output shape's own body members — every one of them — and a
//! member the service has no value for is stated as JSON `null` rather than left out. An SDK
//! reading such a document reports "no value" for a key whose value is `null` and substitutes
//! nothing at all for a key the document does not carry, so dropping the key loses the one
//! fact such a response is about.
//!
//! The rule keys on the SHAPE, not on a member name, an operation or what one answer happened
//! to carry: whatever a model declares as a body member of a shape the rule covers is stated,
//! so one output shape always renders with the same key set. Members bound to the
//! REQUEST/RESPONSE envelope rather than to the JSON object (a header, the query string, the
//! status code, the raw payload) are not part of the document and are left exactly as the
//! renderer wrote them, and so is every nested shape inside a member that does carry a value.
//!
//! Recorded behaviour is what fixes the rule for a service, never a guess: only a service
//! whose own recorded success bodies state their members takes this codec, and [`StatedOutputs`]
//! is WHICH of its output shapes that recorded behaviour covers — every one of them, or the
//! ones whose whole document is a SINGLE member, which a body that dropped it would leave
//! stating nothing at all.
//!
//! # Why a service needs this
//!
//! The generated serializer writes an absent optional member by writing NOTHING
//! (`vendor/smithy-macros` emits `if let Some(v) = …`), and the shared `restJson1` renderer
//! has no say in it. `vendor/` is read-only, so the correction lives at the one seam a
//! service owns over the documents it writes: [`Service::override_protocol`], which drives
//! the modelled sequence's `serialize_output`.
//!
//! Nothing else about a response changes: the status, the headers, the content type, a
//! modelled failure's envelope and the value of every member the service DID supply stay as
//! the inner codec wrote them.
//!
//! What it costs is one stack frame and the member NAMES of the output shape: both are fixed
//! by the model, so no request can choose the work, and nothing of a caller's own size is
//! copied or buffered here.
//!
//! # Where a service takes it
//!
//! At `Service::override_protocol`, which hands back a borrow, so the service holds one
//! [`StatedOutputRestJson`] in a field and builds it in its constructor:
//!
//! ```ignore
//! fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
//!     Some(&self.protocol)
//! }
//! ```
//!
//! [`StatedOutputRestJson::new`] wraps the model's own `restJson1` and covers every output
//! shape. A service that applies a SECOND rule to its documents — an error document that keeps
//! its `message` member, say — holds that codec as the INNER one with
//! [`StatedOutputRestJson::over`], so each rule is still stated once, and a service whose
//! recordings fix the rule for its single-member documents alone takes
//! [`StatedOutputRestJson::over_one_member_documents`].
//!
//! [`MembersAllStated`] is the member-stating wrapper on its own, for a service that renders
//! a success body from an output shape's schema itself.
//!
//! [`Service::override_protocol`]: smithy_server_runtime::Service::override_protocol

use aws_smithy_runtime_api::http::{Request, Response};
use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer};
use aws_smithy_schema::{Schema, ShapeId};
use aws_smithy_schema_server::protocol::{ProtocolError, ServerProtocol};
use aws_smithy_schema_server::RestJsonServerProtocol;
use aws_smithy_types::{BigDecimal, BigInteger, DateTime, Document};

/// Whether `member` is part of the JSON DOCUMENT a success is rendered as, rather than of the
/// response envelope around it.
///
/// A member bound to a header, to the query string, to the status code or to the raw payload
/// is written somewhere else entirely, and a `null` for it would mean something else; only a
/// plain body member is subject to the rule above.
#[must_use]
pub fn is_a_document_member(member: &Schema) -> bool {
    member.member_name().is_some()
        && member.http_header().is_none()
        && member.http_prefix_headers().is_none()
        && member.http_query().is_none()
        && member.http_query_params().is_none()
        && member.http_label().is_none()
        && member.http_payload().is_none()
        && member.http_response_code().is_none()
}

/// Whether the whole rule applies to `output_schema`: a shape whose body IS one member's
/// value (`@httpPayload`) has no object to state a key in, so it is rendered untouched.
#[must_use]
pub fn states_its_members(output_schema: &Schema) -> bool {
    output_schema
        .members()
        .iter()
        .all(|member| member.http_payload().is_none())
}

/// How many members of `output_schema` the JSON document is made of.
#[must_use]
pub fn document_members(output_schema: &Schema) -> usize {
    output_schema
        .members()
        .iter()
        .filter(|member| is_a_document_member(member))
        .count()
}

/// WHICH of a service's output shapes its recorded success bodies state the members of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatedOutputs {
    /// Every output shape whose body is a JSON object.
    Every,
    /// The shapes whose whole document is ONE member: such a body IS that member, so an
    /// answer that dropped it would state nothing at all, where one that states it empty of
    /// a value still names what the answer is about. A shape declaring several members is
    /// left to the inner codec.
    OneMemberDocuments,
}

impl StatedOutputs {
    /// Whether the member-stating rule covers `output_schema`.
    #[must_use]
    pub fn cover(self, output_schema: &Schema) -> bool {
        if !states_its_members(output_schema) {
            return false;
        }
        match self {
            Self::Every => true,
            Self::OneMemberDocuments => document_members(output_schema) == 1,
        }
    }
}

/// One output shape serialized with its own members, plus a JSON `null` for each body member
/// the service supplied no value for.
pub struct MembersAllStated<'a> {
    inner: &'a dyn SerializableStruct,
    output_schema: &'a Schema,
}

impl<'a> MembersAllStated<'a> {
    /// The answer `inner` states under `output_schema`, with every body member of that shape
    /// stated.
    #[must_use]
    pub fn new(inner: &'a dyn SerializableStruct, output_schema: &'a Schema) -> Self {
        Self {
            inner,
            output_schema,
        }
    }
}

impl SerializableStruct for MembersAllStated<'_> {
    fn serialize_members(&self, serializer: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        // The borrow of `serializer` ends with the tracker, so the nulls below are written
        // through the same serializer the members went to — after them, which is where a key
        // the shape declares last belongs in the object.
        let written = {
            let mut tracker = TrackWritten {
                inner: &mut *serializer,
                written: Vec::new(),
            };
            self.inner.serialize_members(&mut tracker)?;
            tracker.written
        };
        for member in self.output_schema.members() {
            if !is_a_document_member(member) {
                continue;
            }
            let Some(name) = member.member_name() else {
                continue;
            };
            if written.iter().any(|already| already == name) {
                continue;
            }
            serializer.write_null(member)?;
        }
        Ok(())
    }
}

/// The serializer an output's members are written through: every write is the wrapped
/// serializer's own, and the member each one wrote is noted, so the wrapper above knows which
/// keys still have to be stated as `null`.
///
/// A nested shape is handed to the codec whole, so nothing inside a member that carries a
/// value is reached by the rule.
struct TrackWritten<'a> {
    inner: &'a mut dyn ShapeSerializer,
    written: Vec<String>,
}

impl TrackWritten<'_> {
    /// Note a write of whichever member `schema` names.
    fn note(&mut self, schema: &Schema) {
        if let Some(name) = schema.member_name() {
            self.written.push(name.to_string());
        }
    }
}

impl ShapeSerializer for TrackWritten<'_> {
    fn write_struct(
        &mut self,
        schema: &Schema,
        value: &dyn SerializableStruct,
    ) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_struct(schema, value)
    }

    fn write_list(
        &mut self,
        schema: &Schema,
        write_elements: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_list(schema, write_elements)
    }

    fn write_map(
        &mut self,
        schema: &Schema,
        write_entries: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_map(schema, write_entries)
    }

    fn write_boolean(&mut self, schema: &Schema, value: bool) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_boolean(schema, value)
    }

    fn write_byte(&mut self, schema: &Schema, value: i8) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_byte(schema, value)
    }

    fn write_short(&mut self, schema: &Schema, value: i16) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_short(schema, value)
    }

    fn write_integer(&mut self, schema: &Schema, value: i32) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_integer(schema, value)
    }

    fn write_long(&mut self, schema: &Schema, value: i64) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_long(schema, value)
    }

    fn write_float(&mut self, schema: &Schema, value: f32) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_float(schema, value)
    }

    fn write_double(&mut self, schema: &Schema, value: f64) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_double(schema, value)
    }

    fn write_big_integer(&mut self, schema: &Schema, value: &BigInteger) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_big_integer(schema, value)
    }

    fn write_big_decimal(&mut self, schema: &Schema, value: &BigDecimal) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_big_decimal(schema, value)
    }

    fn write_string(&mut self, schema: &Schema, value: &str) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_string(schema, value)
    }

    fn write_blob(&mut self, schema: &Schema, value: &[u8]) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_blob(schema, value)
    }

    fn write_timestamp(&mut self, schema: &Schema, value: &DateTime) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_timestamp(schema, value)
    }

    fn write_document(&mut self, schema: &Schema, value: &Document) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_document(schema, value)
    }

    fn write_null(&mut self, schema: &Schema) -> Result<(), SerdeError> {
        self.note(schema);
        self.inner.write_null(schema)
    }
}

/// The `restJson1` codec whose success document states the body members of the output shapes
/// [`StatedOutputs`] covers: the inner codec's in every other respect.
#[derive(Debug)]
pub struct StatedOutputRestJson<Inner = RestJsonServerProtocol> {
    inner: Inner,
    stated: StatedOutputs,
}

impl StatedOutputRestJson<RestJsonServerProtocol> {
    /// Build the protocol once, at service construction, over the model's own `restJson1` and
    /// across every output shape: `Service::override_protocol` hands back a borrow of it and
    /// must never build one per request.
    ///
    /// The route table is EMPTY by design. A protocol's routes are read by
    /// [`ServerProtocol::routing_key`] alone, and the router resolves a request's operation
    /// through the generated service definition's own protocol (whose table is the model's);
    /// an author-overridden protocol drives only the modelled sequence.
    #[must_use]
    pub fn new() -> Self {
        Self::over(RestJsonServerProtocol::new(&[]))
    }
}

impl Default for StatedOutputRestJson<RestJsonServerProtocol> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Inner> StatedOutputRestJson<Inner> {
    /// Build the protocol over `inner`, across every output shape, for a service that applies
    /// a second rule of its own to its documents: every other part of the sequence is then
    /// that codec's.
    #[must_use]
    pub fn over(inner: Inner) -> Self {
        Self {
            inner,
            stated: StatedOutputs::Every,
        }
    }

    /// The same, for a service whose recordings fix the rule for the shapes whose whole
    /// document is ONE member ([`StatedOutputs::OneMemberDocuments`]).
    #[must_use]
    pub fn over_one_member_documents(inner: Inner) -> Self {
        Self {
            inner,
            stated: StatedOutputs::OneMemberDocuments,
        }
    }
}

impl<Inner> ServerProtocol for StatedOutputRestJson<Inner>
where
    Inner: ServerProtocol<Request = Request, Response = Response>,
{
    type Request = Request;
    type Response = Response;

    fn protocol_id(&self) -> &ShapeId {
        self.inner.protocol_id()
    }

    fn routing_key<'a>(&self, request: &'a Self::Request) -> Result<&'a str, ProtocolError> {
        self.inner.routing_key(request)
    }

    fn deserialize_input<'a>(
        &self,
        request: &'a Self::Request,
        input_schema: &Schema,
    ) -> Result<Box<dyn ShapeDeserializer + 'a>, ProtocolError> {
        // Nothing about a REQUEST changes: it is read by the inner codec.
        self.inner.deserialize_input(request, input_schema)
    }

    fn serialize_output(
        &self,
        output: &dyn SerializableStruct,
        output_schema: &Schema,
        operation_name: &str,
        success_status: u16,
    ) -> Result<Self::Response, ProtocolError> {
        if !self.stated.cover(output_schema) {
            return self
                .inner
                .serialize_output(output, output_schema, operation_name, success_status);
        }
        self.inner.serialize_output(
            &MembersAllStated::new(output, output_schema),
            output_schema,
            operation_name,
            success_status,
        )
    }

    fn serialize_error(
        &self,
        error: &dyn SerializableStruct,
        error_schema: &Schema,
        error_code: &str,
        http_status: u16,
    ) -> Result<Self::Response, ProtocolError> {
        // A FAILURE is the inner codec's own: this rule is about the success document.
        self.inner
            .serialize_error(error, error_schema, error_code, http_status)
    }

    fn serialize_event_stream_message(
        &self,
        event_type: &str,
        is_exception: bool,
        event: &dyn SerializableStruct,
        event_schema: &Schema,
    ) -> Result<Self::Response, ProtocolError> {
        self.inner
            .serialize_event_stream_message(event_type, is_exception, event, event_schema)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        document_members, is_a_document_member, states_its_members, StatedOutputRestJson,
        StatedOutputs,
    };
    use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
    use aws_smithy_schema::{Schema, ShapeId, ShapeType};
    use aws_smithy_schema_server::protocol::ServerProtocol;
    use serde_json::Value;

    /// A list member of a read's output, as a model declares one.
    static LISTED: Schema = Schema::new_member(
        ShapeId::from_static("example#Read$Listed", "example", "Listed"),
        ShapeType::List,
        "Listed",
        0,
    );

    /// A string member beside it.
    static NAMED: Schema = Schema::new_member(
        ShapeId::from_static("example#Read$Named", "example", "Named"),
        ShapeType::String,
        "Named",
        1,
    );

    /// A read's output shape: the two members above.
    static READ_SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static("example#Read", "example", "Read"),
        ShapeType::Structure,
        &[&LISTED, &NAMED],
    );

    /// A read's output shape whose whole document is ONE member.
    static ONE_MEMBER_SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static("example#Listing", "example", "Listing"),
        ShapeType::Structure,
        &[&LISTED],
    );

    /// An output shape declaring no member at all, as a write's `Unit` output is.
    static MEMBERLESS_SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static("example#Acknowledged", "example", "Acknowledged"),
        ShapeType::Structure,
        &[],
    );

    /// A member bound to a response HEADER, which no body states.
    static IN_A_HEADER: Schema = Schema::new_member(
        ShapeId::from_static("example#Served$Kind", "example", "Kind"),
        ShapeType::String,
        "Kind",
        0,
    )
    .with_http_header("x-kind");

    /// A member that IS the body, which leaves no object to state a key in.
    static IS_THE_BODY: Schema = Schema::new_member(
        ShapeId::from_static("example#Served$Payload", "example", "Payload"),
        ShapeType::Blob,
        "Payload",
        1,
    )
    .with_http_payload();

    /// An output shape whose body is one member's value, beside a header-bound member.
    static SERVED_SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static("example#Served", "example", "Served"),
        ShapeType::Structure,
        &[&IN_A_HEADER, &IS_THE_BODY],
    );

    /// What a handler answered: the members it had a value for.
    struct Answer {
        listed: Option<Vec<&'static str>>,
        named: Option<&'static str>,
    }

    impl SerializableStruct for Answer {
        fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
            if let Some(listed) = self.listed.as_ref() {
                s.write_list(&LISTED, &|element| {
                    for value in listed {
                        element.write_string(&LISTED, value)?;
                    }
                    Ok(())
                })?;
            }
            if let Some(named) = self.named {
                s.write_string(&NAMED, named)?;
            }
            Ok(())
        }
    }

    /// The body the codec renders for `answer` under `schema`, parsed.
    fn rendered(answer: &Answer, schema: &'static Schema) -> Value {
        rendered_by(&StatedOutputRestJson::new(), answer, schema)
    }

    /// The body `protocol` renders for `answer` under `schema`, parsed.
    fn rendered_by(
        protocol: &impl ServerProtocol<
            Request = aws_smithy_runtime_api::http::Request,
            Response = aws_smithy_runtime_api::http::Response,
        >,
        answer: &Answer,
        schema: &'static Schema,
    ) -> Value {
        let response = protocol
            .serialize_output(answer, schema, "Read", 200)
            .expect("the answer must render");
        let body = response.body().bytes().expect("an in-memory body");
        if body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(body).expect("the body must be JSON")
    }

    /// One row of the table below: the case, what the handler answered, and the value the
    /// body must state for each member of the shape.
    type Row = (&'static str, Answer, Value, Value);

    /// RULE: a success body states every body member of its output shape — the value the
    /// service supplied, or JSON `null` where it supplied none — whatever the other members
    /// carry. The rows differ along what the rule generalises over: how many members the
    /// answer has a value for, which of them, and whether a supplied collection is empty.
    #[test]
    fn a_success_body_states_every_body_member_of_its_output() {
        let rows: Vec<Row> = vec![
            (
                "no member supplied at all",
                Answer {
                    listed: None,
                    named: None,
                },
                Value::Null,
                Value::Null,
            ),
            (
                "an EMPTY collection, which is not the same as none",
                Answer {
                    listed: Some(Vec::new()),
                    named: None,
                },
                Value::Array(Vec::new()),
                Value::Null,
            ),
            (
                "a collection with elements, the other member unsupplied",
                Answer {
                    listed: Some(vec!["first", "second"]),
                    named: None,
                },
                Value::Array(vec![
                    Value::String("first".to_string()),
                    Value::String("second".to_string()),
                ]),
                Value::Null,
            ),
            (
                "the other member alone",
                Answer {
                    listed: None,
                    named: Some("named"),
                },
                Value::Null,
                Value::String("named".to_string()),
            ),
            (
                "both members supplied",
                Answer {
                    listed: Some(vec!["first"]),
                    named: Some("named"),
                },
                Value::Array(vec![Value::String("first".to_string())]),
                Value::String("named".to_string()),
            ),
        ];

        for (case, answer, listed, named) in rows {
            let document = rendered(&answer, &READ_SCHEMA);
            for (member, expected) in [("Listed", &listed), ("Named", &named)] {
                assert_eq!(
                    document.get(member),
                    Some(expected),
                    "case {case:?}: expected the member {member:?} to be {expected:?}, got {document}"
                );
            }
        }
    }

    /// RULE: an output shape declaring no body member has none to state, so its answer is the
    /// inner codec's own — no key is invented for it.
    #[test]
    fn an_output_declaring_no_member_gains_none() {
        let document = rendered(
            &Answer {
                listed: None,
                named: None,
            },
            &MEMBERLESS_SCHEMA,
        );
        assert_eq!(
            document,
            Value::Object(serde_json::Map::new()),
            "an output declaring no member is answered as the inner codec answers it, got {document}"
        );
    }

    /// RULE: only a plain member of the BODY is stated, and a shape whose body IS a member's
    /// value is left alone altogether. The rows differ along the binding a member carries.
    #[test]
    fn the_envelope_is_not_part_of_the_document() {
        // (case, the member, whether the document states it)
        for (case, member, stated) in [
            ("a plain list member", &LISTED, true),
            ("a plain string member", &NAMED, true),
            ("a member bound to a header", &IN_A_HEADER, false),
            ("a member that is the body", &IS_THE_BODY, false),
        ] {
            assert_eq!(
                is_a_document_member(member),
                stated,
                "case {case:?}: expected the document to state it: {stated}"
            );
        }

        // (case, the shape, whether the rule applies to it)
        for (case, schema, applies) in [
            ("a read's two body members", &READ_SCHEMA, true),
            ("an output declaring no member", &MEMBERLESS_SCHEMA, true),
            ("an output whose body is a payload", &SERVED_SCHEMA, false),
        ] {
            assert_eq!(
                states_its_members(schema),
                applies,
                "case {case:?}: expected the rule to apply: {applies}"
            );
        }
    }

    /// RULE: which output shapes the rule covers is the service's own recorded behaviour,
    /// stated once as [`StatedOutputs`] — every shape, or the ones whose whole document is a
    /// single member — and never what one answer happened to carry, so one output shape always
    /// renders with the same key set. The rows differ along how many body members the shape
    /// declares and along the binding those members carry.
    #[test]
    fn which_shapes_are_covered_is_the_services_own_rule() {
        // (case, the shape, how many members the document is made of, covered by Every,
        //  covered by OneMemberDocuments)
        for (case, schema, members, every, one) in [
            ("two body members", &READ_SCHEMA, 2, true, false),
            ("one body member", &ONE_MEMBER_SCHEMA, 1, true, true),
            ("no member at all", &MEMBERLESS_SCHEMA, 0, true, false),
            ("a body that is a payload", &SERVED_SCHEMA, 0, false, false),
        ] {
            assert_eq!(
                document_members(schema),
                members,
                "case {case:?}: expected {members} document member(s)"
            );
            assert_eq!(
                StatedOutputs::Every.cover(schema),
                every,
                "case {case:?}: expected Every to cover it: {every}"
            );
            assert_eq!(
                StatedOutputs::OneMemberDocuments.cover(schema),
                one,
                "case {case:?}: expected OneMemberDocuments to cover it: {one}"
            );
        }

        // And the codec follows its own rule: the single-member document states its member
        // empty of a value, while the two-member shape the same answer is rendered under is
        // left to the inner codec.
        let answer = Answer {
            listed: None,
            named: None,
        };
        let one_member = StatedOutputRestJson::over_one_member_documents(
            aws_smithy_schema_server::RestJsonServerProtocol::new(&[]),
        );
        assert_eq!(
            rendered_by(&one_member, &answer, &ONE_MEMBER_SCHEMA).get("Listed"),
            Some(&Value::Null),
            "a single-member document states its member"
        );
        assert_eq!(
            rendered_by(&one_member, &answer, &READ_SCHEMA),
            Value::Object(serde_json::Map::new()),
            "a shape declaring several members is left to the inner codec"
        );
    }
}
