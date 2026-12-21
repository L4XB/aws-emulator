// SPDX-License-Identifier: CC0-1.0

//! The request-schema check Route 53 makes before it reads a request at all.
//!
//! Route 53 is `restXml`, and its API takes a request BODY that is validated
//! against the service's request schema while it is parsed — before any
//! operation sees it. A value that breaks a FACET of the schema type its element
//! is declared with is therefore refused by the parse rather than by the
//! parameter validation in front of the handler, and the refusal is the schema
//! violation itself: an XML parse failure naming the facet, the offending value
//! in full, the facet's own value, the schema type whose facet it is, and the
//! position in the request body where that value ends. The envelope a refusal of
//! the request's PARAMETERS is stated in — `N validation error(s) detected: Value
//! '<value>' at '<member path>' …` — says none of that, and a client that
//! classifies a failure by its shape (re-serialize the document, or re-prompt for
//! a field) takes the wrong branch when a body-schema rejection arrives in it.
//!
//! Four schema rules are held to here, and the frame is the same for all of them
//! ([`frame`]). Three are FACETS of the type an element is declared with: the value
//! SET an element is enumerated over (`cvc-enumeration-valid`), the LENGTH bounds of
//! its type (`cvc-minLength-valid` and `cvc-maxLength-valid`) and its type's PATTERN
//! (`cvc-pattern-valid`), in the order a schema validator checks them — the length
//! facets, then the pattern, then the enumeration. The fourth is the CONTENT MODEL
//! of an element: how many children it admits, so a document carrying one child too
//! many is content the model has no place for
//! (`cvc-complex-type.2.4.d`), exactly as an element the schema does not declare at
//! all is (`cvc-complex-type.2.4.a`).
//!
//! The position is why the check lives here rather than in an operation's
//! handler: a handler is given the deserialized input, which no longer knows how
//! the request was spelled, while this seam is given the request. It runs for
//! every request this service serves, so a constrained element is held to its
//! facets wherever it appears, and a request that breaks none is handed on
//! untouched. The body is read with the same maintained XML reader the rest of
//! this emulator reads restXml with, never by looking at the text; an element
//! spelled with no value at all (`<RequestInterval/>`) carries no value to judge
//! against a facet, and is refused by the codec that reads the request for its
//! type instead.
//!
//! The catalogs below say WHICH elements those are. [`ENUMERATED_ELEMENTS`]
//! holds a value set that is not in the model at all — a model records the type,
//! not the service's schema — so each row names where its set comes from.
//! [`FACETED_ELEMENTS`] holds the length and pattern facets, which ARE the
//! model's: each row carries the schema TYPE its element is declared with, which
//! no generated schema can state (a member schema carries the member's own id and
//! nothing of the shape it targets), and the facets of that type as the model
//! declares them, with the member each is read off named. [`INCOMPLETE_ELEMENTS`]
//! holds the containers whose CONTENT the schema requires at least one child
//! element in, and [`BOUNDED_CONTAINERS`] the content models that bound their
//! children — the two ends of a collection's own bound, which a document breaks by
//! carrying no child or one too many rather than a wrong value. An element the
//! catalogs do not name is judged by the parameter validation in front of the
//! handler, in its own envelope.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use quick_xml::events::Event;
use quick_xml::Reader;
use smithy_server_runtime::{Refused, Service};

/// The wire error code Route 53 answers a request its schema does not accept
/// with: the `InvalidInput` (HTTP 400) its model declares for every input-level
/// refusal.
const INVALID_INPUT: &str = "InvalidInput";

/// One element of the request schema whose accepted values are ENUMERATED, so a
/// value of the right type can still be one the schema does not accept.
struct EnumeratedElement {
    /// The element as the request body spells it.
    element: &'static str,
    /// Every value the schema accepts for it, in the order the schema lists
    /// them — which is the order the refusal names them in.
    values: &'static [&'static str],
}

/// Every enumerated element of this service's request schema.
///
/// `RequestInterval` is "the number of seconds between the time that Amazon
/// Route 53 gets a response from your endpoint and the time that it sends the
/// next health check request"
/// (smithy_query(query="doc",shape="HealthCheckConfig",member="RequestInterval")),
/// and a health check is configured with EITHER the standard cadence of thirty
/// seconds or the fast one of ten — the two values the service's own schema
/// violation names as its enumeration — rather than with any number between
/// them, which is all the modelled `@range min 10 max 30` can express.
const ENUMERATED_ELEMENTS: &[EnumeratedElement] = &[EnumeratedElement {
    element: "RequestInterval",
    values: &["10", "30"],
}];

/// One element of this service's request bodies whose CONTENT the schema requires
/// at least one child element in, so a document that spells the container with
/// nothing in it is an incomplete document rather than one carrying a bad value.
struct IncompleteElement {
    /// The root element of the request document the element belongs to, which is
    /// what tells two elements of the same name apart (see [`FacetedElement`]).
    request: &'static str,
    /// The container element as the request body spells it.
    element: &'static str,
    /// The child element the schema expects inside it, which the violation names.
    expected: &'static str,
}

/// Every container element of this service's request bodies the schema requires
/// content in.
///
/// Each row is a `@required` list member whose target declares `@length min 1`,
/// with the element its items are spelled as — the `@xmlName` on the list's own
/// member, which is the element name the schema declares at that position
/// (`smithy_query(query="shape",shape="ResourceRecordSetProtectionConfigBatch,\
/// ResourceRecordSetProtectionKeyBatch")`). A minimum of one entry is a
/// requirement about the DOCUMENT: the schema declares the container to hold one
/// or more of that element, so an empty container breaks the content model and the
/// parse states which element it expected there.
const INCOMPLETE_ELEMENTS: &[IncompleteElement] = &[
    IncompleteElement {
        request: "CreateResourceRecordSetProtectionsRequest",
        element: "Protections",
        expected: "ResourceRecordSetProtectionConfig",
    },
    IncompleteElement {
        request: "DeleteResourceRecordSetProtectionsRequest",
        element: "Protections",
        expected: "ResourceRecordSetProtectionKey",
    },
];

/// One element whose value the request schema holds to the LENGTH bounds or the
/// PATTERN of the type it is declared with.
struct FacetedElement {
    /// The root element of the request document the element belongs to — which is
    /// what tells two elements of the same name apart: a `Comment` is declared with
    /// one schema type in a hosted zone's request and with another in a traffic
    /// policy's.
    request: &'static str,
    /// The element as the request body spells it, at any depth of that document.
    element: &'static str,
    /// The schema type the element is declared with, which the violation names.
    ///
    /// Usually the name of the shape the member targets, which the schema and the
    /// model spell alike; where the schema names the type otherwise, the name here
    /// is the one the service's own violation reports (see the note on
    /// [`FACETED_ELEMENTS`]).
    schema_type: &'static str,
    /// The fewest characters that type admits, where it states a minimum at all.
    min_length: Option<usize>,
    /// The most characters that type admits.
    max_length: Option<usize>,
    /// The type's pattern, as the model writes it; the violation quotes it as this
    /// service publishes it ([`service_common::validation::unanchored`]).
    ///
    /// Where the SCHEMA's own type is narrower than the model's — the coordinate
    /// types, whose schema pattern bounds the degrees to the range the coordinate
    /// has while the model's admits any one- or two-digit run — the expression is
    /// the schema's, the one the service's own violation quotes (see the note on
    /// [`FACETED_ELEMENTS`]), written with the `^`/`$` pair that makes the match
    /// account for the whole value, as a schema validator's does.
    pattern: Option<&'static str>,
}

/// The schema pattern the north–south coordinate of a geoproximity location is
/// declared with.
///
/// `Latitude` "specifies a coordinate of the north–south position of a geographic
/// point on the surface of the Earth (-90 - 90)"
/// (smithy_query(query="doc",shape="Coordinates",member="Latitude")), and the
/// schema's type bounds the value to exactly that: the poles are named by the
/// whole degree alone, and every position short of them by at most two digits
/// with at most two decimals. This is the expression the service's own violation
/// quotes, which the model's wider `^[-+]?[0-9]{1,2}(\.[0-9]{0,2})?$` is not.
const LATITUDE_PATTERN: &str = r"^[-+]?(90|[0-8]{0,1}[0-9](\.[0-9]{0,2})?)$";

/// The schema pattern the east–west coordinate of a geoproximity location is
/// declared with, as this service's refusal of a latitude lets it be read.
///
/// `Longitude` "specifies a coordinate of the east–west position of a geographic
/// point on the surface of the Earth (-180 - 180)"
/// (smithy_query(query="doc",shape="Coordinates",member="Longitude")), so this
/// is [`LATITUDE_PATTERN`]'s construction at that bound: the meridian named by
/// the whole degree alone, and every position short of it by at most three
/// digits with at most two decimals.
///
/// DERIVED, not quoted: the violation this service is recorded stating is the
/// LATITUDE one, so the expression above is the confirmed half and this one is
/// the same construction at the bound its own member publishes. A recording of
/// a longitude violation is what would settle it.
const LONGITUDE_PATTERN: &str = r"^[-+]?(180|1[0-7][0-9](\.[0-9]{0,2})?|[0-9]{1,2}(\.[0-9]{0,2})?)$";

/// Every element of this service's request bodies whose type's length bounds or
/// pattern the request schema enforces.
///
/// Each row is the model's own facets for the type its element is declared with,
/// read off that member
/// (`smithy_query(query="shape",shape="ResourceDescription,TrafficPolicyComment,\
/// CidrLocationNameDefaultNotAllowed,Nonce,SigningKeyName,SigningKeyStatus,\
/// HealthCheckNonce,\
/// TrafficPolicyName,TrafficPolicyDocument,DNSName,ResourceId,Cidr,HostedZoneConfig,\
/// CidrCollectionChange,UpdateHostedZoneCommentRequest,CreateHostedZoneRequest,\
/// CreateKeySigningKeyRequest,CreateTrafficPolicyRequest,\
/// CreateTrafficPolicyVersionRequest,UpdateTrafficPolicyCommentRequest")`), keyed by
/// the request document the element belongs to and the element as that document
/// spells it. A `@length` minimum of zero bounds nothing, so it is no facet and is
/// left out, and a member whose type declares neither bound nor pattern
/// (`CreateKeySigningKeyRequest$KeyManagementServiceArn`) has no facet to state.
///
/// A member carried OUTSIDE the body is not here and is not judged by this check at
/// all: `ListCidrBlocks$LocationName` is the same
/// `CidrLocationNameDefaultNotAllowed`, bound to a query parameter, which no document
/// carries and no schema validates; the same goes for every `@httpLabel`, whose value
/// sits in the request's URI.
///
/// The FACETS are the schema's as well wherever the schema's own type is narrower
/// than the model's: `Coordinates$Latitude` and `Coordinates$Longitude` are declared
/// with types that bound the degrees to the range each coordinate has
/// ([`LATITUDE_PATTERN`], [`LONGITUDE_PATTERN`]), which the model's wider digit-run
/// pattern does not, and it is the schema's expression the violation quotes.
///
/// The schema TYPE NAME is the schema's, not the model's: the two agree for most of
/// the rows below, and where they do not — the key-signing key's status, declared as
/// `KeySigningKeyStatus` where the model names the shape `SigningKeyStatus` — the name
/// is the one this service's own violation reports, which is the only place that name
/// exists. A model records the shape it targets; what the schema calls the type is a
/// fact of the schema, so it is reference data here rather than something derivable.
///
/// WHY THE FACETS ARE STATED HERE rather than read off the generated schemas, which
/// DO carry them: a generated member schema carries the member's own id and its
/// constraint traits and NOTHING of the shape it targets — no shape name and no member
/// list (the same limit `service_common::validation` records for rendering a nested
/// structure) — so a member reached BELOW a top-level one, which is where three of
/// these elements sit (`HostedZoneConfig$Comment`, `CidrCollectionChange$LocationName`
/// and the `Cidr` of its list), cannot be walked to from the operation's input schema
/// at all. Reading the top-level rows off the schema and keeping the nested ones here
/// would make one rule out of two mechanisms, so the catalog states every row the same
/// way, each against the member the comment above names.
const FACETED_ELEMENTS: &[FacetedElement] = &[
    FacetedElement {
        request: "UpdateHostedZoneCommentRequest",
        element: "Comment",
        schema_type: "ResourceDescription",
        min_length: None,
        max_length: Some(256),
        pattern: None,
    },
    FacetedElement {
        request: "CreateHostedZoneRequest",
        element: "Comment",
        schema_type: "ResourceDescription",
        min_length: None,
        max_length: Some(256),
        pattern: None,
    },
    FacetedElement {
        request: "CreateHostedZoneRequest",
        element: "Name",
        schema_type: "DNSName",
        min_length: None,
        max_length: Some(1024),
        pattern: None,
    },
    FacetedElement {
        request: "CreateHostedZoneRequest",
        element: "CallerReference",
        schema_type: "Nonce",
        min_length: Some(1),
        max_length: Some(128),
        pattern: None,
    },
    FacetedElement {
        request: "CreateHostedZoneRequest",
        element: "DelegationSetId",
        schema_type: "ResourceId",
        min_length: None,
        max_length: Some(32),
        pattern: None,
    },
    FacetedElement {
        request: "UpdateTrafficPolicyCommentRequest",
        element: "Comment",
        schema_type: "TrafficPolicyComment",
        min_length: None,
        max_length: Some(1024),
        pattern: None,
    },
    FacetedElement {
        request: "CreateTrafficPolicyRequest",
        element: "Comment",
        schema_type: "TrafficPolicyComment",
        min_length: None,
        max_length: Some(1024),
        pattern: None,
    },
    FacetedElement {
        request: "CreateTrafficPolicyRequest",
        element: "Name",
        schema_type: "TrafficPolicyName",
        min_length: None,
        max_length: Some(512),
        pattern: None,
    },
    FacetedElement {
        request: "CreateTrafficPolicyRequest",
        element: "Document",
        schema_type: "TrafficPolicyDocument",
        min_length: None,
        max_length: Some(102_400),
        pattern: None,
    },
    FacetedElement {
        request: "CreateTrafficPolicyVersionRequest",
        element: "Comment",
        schema_type: "TrafficPolicyComment",
        min_length: None,
        max_length: Some(1024),
        pattern: None,
    },
    FacetedElement {
        request: "CreateTrafficPolicyVersionRequest",
        element: "Document",
        schema_type: "TrafficPolicyDocument",
        min_length: None,
        max_length: Some(102_400),
        pattern: None,
    },
    FacetedElement {
        request: "CreateHealthCheckRequest",
        element: "CallerReference",
        schema_type: "HealthCheckNonce",
        min_length: Some(1),
        max_length: Some(64),
        pattern: None,
    },
    FacetedElement {
        request: "CreateKeySigningKeyRequest",
        element: "Status",
        schema_type: "KeySigningKeyStatus",
        min_length: Some(5),
        max_length: Some(150),
        pattern: None,
    },
    FacetedElement {
        request: "CreateKeySigningKeyRequest",
        element: "Name",
        schema_type: "SigningKeyName",
        min_length: Some(3),
        max_length: Some(128),
        pattern: None,
    },
    FacetedElement {
        request: "CreateKeySigningKeyRequest",
        element: "CallerReference",
        schema_type: "Nonce",
        min_length: Some(1),
        max_length: Some(128),
        pattern: None,
    },
    FacetedElement {
        request: "CreateKeySigningKeyRequest",
        element: "HostedZoneId",
        schema_type: "ResourceId",
        min_length: None,
        max_length: Some(32),
        pattern: None,
    },
    FacetedElement {
        request: "ChangeCidrCollectionRequest",
        element: "LocationName",
        schema_type: "CidrLocationNameDefaultNotAllowed",
        min_length: Some(1),
        max_length: Some(16),
        pattern: Some(r"^[0-9A-Za-z_\-]+$"),
    },
    FacetedElement {
        request: "ChangeCidrCollectionRequest",
        element: "Cidr",
        schema_type: "Cidr",
        min_length: Some(1),
        max_length: Some(50),
        pattern: Some(r"\S"),
    },
    FacetedElement {
        request: "ChangeResourceRecordSetsRequest",
        element: "Latitude",
        schema_type: "Latitude",
        // The LENGTH bounds are the model's own for this member
        // (`smithy_query(query="shape",shape="Coordinates")`: `Latitude`
        // `@length(min: 1, max: 6)`), and a schema validator asks them before the
        // pattern, so a value longer than the type admits is reported as the
        // length facet it breaks rather than as the pattern it also breaks.
        min_length: Some(1),
        max_length: Some(6),
        pattern: Some(LATITUDE_PATTERN),
    },
    FacetedElement {
        request: "ChangeResourceRecordSetsRequest",
        element: "Longitude",
        schema_type: "Longitude",
        // `Longitude` `@length(min: 1, max: 7)`, from the same shape.
        min_length: Some(1),
        max_length: Some(7),
        pattern: Some(LONGITUDE_PATTERN),
    },
];

impl FacetedElement {
    /// The facet `value` breaks, worded as a schema validator states one, or `None`
    /// when it breaks none of this element's.
    ///
    /// The facets are checked in the order a schema validator checks them: the
    /// length bounds first, then the pattern.
    fn violated_by(&self, value: &str) -> Option<String> {
        let length = value.chars().count();
        let Self {
            schema_type,
            min_length,
            max_length,
            pattern,
            ..
        } = self;
        if let Some(min) = min_length.filter(|min| length < *min) {
            return Some(format!(
                "cvc-minLength-valid: Value '{value}' with length = '{length}' is not \
                 facet-valid with respect to minLength '{min}' for type '{schema_type}'."
            ));
        }
        if let Some(max) = max_length.filter(|max| length > *max) {
            return Some(format!(
                "cvc-maxLength-valid: Value '{value}' with length = '{length}' is not \
                 facet-valid with respect to maxLength '{max}' for type '{schema_type}'."
            ));
        }
        let unsatisfied = pattern.filter(|pattern| {
            !service_common::unapplied_patterns::modelled_pattern_admits(pattern, value)
        })?;

        Some(format!(
            "cvc-pattern-valid: Value '{value}' is not facet-valid with respect to \
             pattern '{}' for type '{schema_type}'.",
            service_common::validation::unanchored(unsatisfied)
        ))
    }
}

/// One element of the request schema whose CONTENT MODEL admits only a bounded
/// number of children, so a document can carry one child too many of an element
/// every single value of which the schema accepts.
struct BoundedContainer {
    /// The root element of the request document the element belongs to, as
    /// [`FacetedElement::request`] names it.
    request: &'static str,
    /// The element whose content model bounds its children. The count starts afresh
    /// with each one, so the bound is about what ONE of them carries rather than
    /// about the document as a whole.
    container: &'static str,
    /// The most children that content model admits.
    max_occurs: usize,
}

/// The most children one `Changes` element's content model admits.
///
/// The `@length` maximum the model declares for `CidrCollectionChanges`
/// (`smithy_query(query="shape",shape="CidrCollectionChanges")`), which is the number the
/// request schema bounds that element's children at. The count of changes the API ACCEPTS
/// is narrower and is answered by the parameter validation in front of the handler
/// ([`crate::service::submitted_change_list::MAX_CHANGES`]); the two are layered, and this
/// is the one the PARSE answers.
pub const MAX_CHANGE_LIST_CHILDREN: usize = 1000;

/// Every element of this service's request bodies whose CHILDREN the request schema
/// bounds the number of.
///
/// `ChangeCidrCollectionRequest$Changes` carries `CidrCollectionChanges`, `@length
/// min 1 max 1000`
/// (`smithy_query(query="shape",shape="CidrCollectionChanges")`), and the
/// operation's own documentation states that bound in words as well: "The max
/// number of CIDR blocks included in the request is 1000. As a result, big updates
/// require multiple API calls." The schema spells that bound as the occurrence
/// bound of the element one change arrives in, so one child past it is content the
/// content model has no place for — refused while the body is PARSED, before any
/// parameter of the request is read, which is why it is answered here rather than
/// by the parameter validation in front of the handler.
///
/// The bound is on the COUNT and the refusal names the child as the body spells it:
/// the element one item of a wrapped list arrives in is the list member's own
/// `@xmlName`, and `CidrCollectionChanges`'s member declares none
/// (`smithy_query(query="shape",shape="CidrCollectionChanges")`), so the name is
/// whatever the sender wrote there — which is also the name the request's own
/// deserializer reads a list item under, whichever it is.
///
/// Every other list bound of this model is answered by the parameter validation in
/// front of the handler, in its own envelope: this catalog holds the occurrence
/// bounds this service's own refusals evidence, exactly as [`FACETED_ELEMENTS`]
/// holds the facets (see the note there).
const BOUNDED_CONTAINERS: &[BoundedContainer] = &[BoundedContainer {
    request: "ChangeCidrCollectionRequest",
    container: "Changes",
    max_occurs: MAX_CHANGE_LIST_CHILDREN,
}];

/// The container the reader is inside: the row that bounds it, the DEPTH its own
/// element sits at, and how many children it has carried so far.
struct CountedChildren {
    row: &'static BoundedContainer,
    container_depth: usize,
    seen: usize,
}

/// Where one element's value sits in a request body, as a parser reports a
/// position: the 1-based line, and the 1-based column the value ENDS at.
struct Position {
    line: usize,
    column: usize,
}

/// The position `offset` (a byte index into `body`) is reported as, or `None`
/// when `offset` is no character boundary of `body` — which the caller below
/// never produces, and which is answered rather than panicked on, because this
/// runs on a body a caller chose.
///
/// A parser's position is the place it has read UP TO, so the column is one past
/// the last character of the value — the `<` that opens the element's end tag;
/// lines are counted so a body spread over several of them is reported on the
/// line the value ends on.
fn position_of(body: &str, offset: usize) -> Option<Position> {
    let consumed = body.get(..offset)?;
    let line = consumed.matches('\n').count() + 1;
    let line_start = consumed.rfind('\n').map_or(0, |at| at + 1);
    Some(Position {
        line,
        column: consumed.get(line_start..)?.chars().count() + 1,
    })
}

/// The schema violation `body` carries, worded as the service states one, or
/// `None` when every constrained element it carries holds a value the schema
/// accepts.
///
/// The body is read with the XML reader the rest of this emulator reads restXml
/// with, one event at a time, so the element is found by its place in the
/// document rather than by looking at the text — and the position the refusal
/// names is the READER's own, the offset it has consumed up to when the value
/// ends, which is what a validating parser reports a facet violation at.
///
/// A body the reader cannot read is not this check's to refuse: the codec that
/// deserializes the request answers that, in its own words.
pub fn violation_in(body: &str) -> Option<String> {
    let mut reader = Reader::from_str(body);
    // The elements the request schema of the API version this request was sent at does not
    // define at all: an element published after that version is no element of its schema, so
    // a document carrying one is not a document that version can read (see
    // [`crate::service::api_version`]).
    let undefined = crate::service::api_version::elements_not_defined_here();
    // The request document this body is, as the catalog names it: read off the ROOT
    // element, once, and `None` for a document no row of the catalog belongs to.
    let mut request: Option<&'static str> = None;
    let mut root_read = false;
    // The catalog rows the element the reader is inside is held to, which is what
    // carries a value at all. Borrowed from the catalogs, so reading a body allocates
    // nothing per element.
    let mut faceted: Option<&'static FacetedElement> = None;
    let mut enumerated: Option<&'static EnumeratedElement> = None;
    // The container the reader is inside that the schema requires content in, held until a
    // child element of it is read: what is left when its end tag arrives is an empty
    // container, which is the incomplete document below.
    let mut incomplete: Option<&'static IncompleteElement> = None;
    // The container the reader is inside, with how many children it has carried so far
    // ([`BOUNDED_CONTAINERS`]), and how deep the reader stands — which is what tells a
    // CHILD of that container from anything deeper inside it. One container at a time,
    // which is every document of the catalog.
    let mut counted: Option<CountedChildren> = None;
    let mut depth: usize = 0;
    loop {
        let value = match reader.read_event() {
            Ok(Event::Start(start)) => {
                depth += 1;
                let local = start.local_name();
                let name = local.as_ref();
                if let Some(element) = undefined
                    .iter()
                    .find(|element| element.as_bytes() == name)
                {
                    let ends_at = usize::try_from(reader.buffer_position()).ok()?;
                    return Some(frame(
                        &position_of(body, ends_at)?,
                        &undefined_element_violated(element),
                    ));
                }
                if let Some(element) = child_past_the_bound(request, &mut counted, depth, name) {
                    let ends_at = usize::try_from(reader.buffer_position()).ok()?;
                    return Some(frame(
                        &position_of(body, ends_at)?,
                        &no_more_content_violated(element),
                    ));
                }
                if !root_read {
                    root_read = true;
                    request = FACETED_ELEMENTS
                        .iter()
                        .find_map(|faceted| {
                            (faceted.request.as_bytes() == name).then_some(faceted.request)
                        })
                        .or_else(|| {
                            INCOMPLETE_ELEMENTS.iter().find_map(|row| {
                                (row.request.as_bytes() == name).then_some(row.request)
                            })
                        });
                }
                // An element inside the container is the content the schema asks for, so
                // the container is complete whatever else the document goes on to carry.
                if incomplete.is_some_and(|row| row.element.as_bytes() != name) {
                    incomplete = None;
                }
                if incomplete.is_none() {
                    incomplete = request.and_then(|request| {
                        INCOMPLETE_ELEMENTS.iter().find(|row| {
                            row.request == request && row.element.as_bytes() == name
                        })
                    });
                }
                faceted = request.and_then(|request| {
                    FACETED_ELEMENTS.iter().find(|faceted| {
                        faceted.request == request && faceted.element.as_bytes() == name
                    })
                });
                enumerated = ENUMERATED_ELEMENTS
                    .iter()
                    .find(|enumerated| enumerated.element.as_bytes() == name);
                continue;
            }
            Ok(Event::Text(text)) => text
                .xml10_content()
                .ok()
                .and_then(|decoded| {
                    quick_xml::escape::unescape(&decoded)
                        .ok()
                        .map(|value| value.trim().to_string())
                })
                .unwrap_or_default(),
            // A value may be spelled as a CDATA section, whose content is the
            // value VERBATIM: CDATA exists to carry bytes no entity resolution
            // should touch, so it is not unescaped.
            Ok(Event::CData(cdata)) => std::str::from_utf8(cdata.as_ref())
                .map(|text| text.trim().to_string())
                .unwrap_or_default(),
            // The value of an element ends with it, so nothing after its end tag
            // is judged against that element's facets — and a container whose end
            // tag arrives with no child element read is the incomplete content the
            // schema refuses, stated where the parse found it: at that end tag.
            Ok(Event::End(end)) => {
                let local = end.local_name();
                if let Some(row) =
                    incomplete.filter(|row| row.element.as_bytes() == local.as_ref())
                {
                    let ends_at = usize::try_from(reader.buffer_position()).ok()?;
                    return Some(frame(
                        &position_of(body, ends_at)?,
                        &incomplete_element_violated(row),
                    ));
                }
                depth = depth.saturating_sub(1);
                // The container the children were counted in has closed, so its count is
                // spent: a later container of the same document starts afresh.
                if counted
                    .as_ref()
                    .is_some_and(|open| depth < open.container_depth)
                {
                    counted = None;
                }
                faceted = None;
                enumerated = None;
                continue;
            }
            // An element spelled with no content at all (`<member/>`) carries no value
            // to judge against a facet, but it IS a child: the content model counts it
            // like any other — and a CONTAINER spelled that way (`<Protections/>`) carries
            // no content at all, which is the incomplete document.
            Ok(Event::Empty(empty)) => {
                let local = empty.local_name();
                let name = local.as_ref();
                if let Some(row) = request.and_then(|request| {
                    INCOMPLETE_ELEMENTS
                        .iter()
                        .find(|row| row.request == request && row.element.as_bytes() == name)
                }) {
                    let ends_at = usize::try_from(reader.buffer_position()).ok()?;
                    return Some(frame(
                        &position_of(body, ends_at)?,
                        &incomplete_element_violated(row),
                    ));
                }
                // An empty element INSIDE a container is still an element, which is the
                // content the schema asks that container for.
                if incomplete.is_some_and(|row| row.element.as_bytes() != name) {
                    incomplete = None;
                }
                if let Some(element) = child_past_the_bound(request, &mut counted, depth + 1, name)
                {
                    let ends_at = usize::try_from(reader.buffer_position()).ok()?;
                    return Some(frame(
                        &position_of(body, ends_at)?,
                        &no_more_content_violated(element),
                    ));
                }
                continue;
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => continue,
        };
        let Some(violated) = facet_violated_by(faceted, enumerated, &value) else {
            continue;
        };
        let ends_at = usize::try_from(reader.buffer_position()).ok()?;
        return Some(frame(&position_of(body, ends_at)?, &violated));
    }
}

/// The facet `value` breaks at the element the reader is inside, or `None` when
/// neither catalog names that element or the value satisfies every facet of it.
///
/// The length and pattern facets are asked first and the enumeration last, which
/// is the order a schema validator checks them in.
fn facet_violated_by(
    faceted: Option<&'static FacetedElement>,
    enumerated: Option<&'static EnumeratedElement>,
    value: &str,
) -> Option<String> {
    if let Some(violated) = faceted.and_then(|faceted| faceted.violated_by(value)) {
        return Some(violated);
    }
    let enumerated = enumerated?;
    (!enumerated.values.contains(&value)).then(|| {
        format!(
            "cvc-enumeration-valid: Value '{value}' is not facet-valid with respect to \
             enumeration '[{}]'. It must be a value from the enumeration.",
            enumerated.values.join(", ")
        )
    })
}

/// One schema violation as the service states it: the parse failure the violation
/// arrived in, naming where in the submitted document it was found.
///
/// The ONE frame every facet of every element is stated in, so two facets cannot
/// come to be reported in two different parse failures.
fn frame(position: &Position, violated: &str) -> String {
    format!(
        "Invalid XML ; javax.xml.stream.XMLStreamException: \
         org.xml.sax.SAXParseException; lineNumber: {}; columnNumber: {}; {violated}",
        position.line, position.column
    )
}

/// The child element `name` is, when this child is one past the number its
/// container's content model admits, and `None` for every other element — which is
/// every child inside the bound, every element deeper inside a container than its
/// own children, and every element of a document no row of [`BOUNDED_CONTAINERS`]
/// belongs to.
///
/// `counted` carries the container the reader is inside and how many children it has
/// carried; `depth` is the depth of the element being read, so a child is told from
/// anything deeper by its depth alone and the bound stays about ONE container.
fn child_past_the_bound<'a>(
    request: Option<&'static str>,
    counted: &mut Option<CountedChildren>,
    depth: usize,
    name: &'a [u8],
) -> Option<&'a str> {
    let request = request?;
    if let Some(row) = BOUNDED_CONTAINERS
        .iter()
        .find(|row| row.request == request && row.container.as_bytes() == name)
    {
        *counted = Some(CountedChildren {
            row,
            container_depth: depth,
            seen: 0,
        });
        return None;
    }
    let open = counted.as_mut()?;
    if depth != open.container_depth + 1 {
        return None;
    }
    open.seen += 1;
    (open.seen > open.row.max_occurs)
        .then(|| std::str::from_utf8(name).ok())
        .flatten()
}

/// The violation an element the content model has no place for is stated as: the
/// standard schema-validator clause for content found where the model admits no
/// more of it.
fn no_more_content_violated(element: &str) -> String {
    format!(
        "cvc-complex-type.2.4.d: Invalid content was found starting with element \
         '{element}'. No child element is expected at this point."
    )
}

/// The violation an element the request's API version does not define at all is stated as:
/// the standard schema-validator clause for content found where the schema declares none.
fn undefined_element_violated(element: &str) -> String {
    format!("cvc-complex-type.2.4.a: Invalid content was found starting with element '{element}'.")
}

/// The violation a container the schema requires content in, spelled with none, is stated
/// as: the standard schema-validator clause for an incomplete content model, naming the
/// element the schema expected there.
///
/// The expected element is named as the schema names it — qualified with the document
/// namespace of the API version the request was sent at, which is the namespace that
/// version's schema declares its elements in.
fn incomplete_element_violated(row: &IncompleteElement) -> String {
    format!(
        "cvc-complex-type.2.4.b: The content of element '{}' is not complete. One of \
         '{{\"{}\":{}}}' is expected.",
        row.element,
        crate::service::api_version::document_namespace(),
        row.expected
    )
}

/// The refusal `req` earns from the request schema, or `None` when its body
/// satisfies it — which is every request with no body and every body that
/// carries no constrained element.
///
/// Rendered through the service's own refusal renderer, so the document is the
/// `<ErrorResponse>` envelope every other refusal this service answers is
/// rendered in, naming the request it answers.
pub fn refusal(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    let body = std::str::from_utf8(req.body().bytes()?).ok()?;
    let message = violation_in(body)?;
    // `Invalid` with no violation of its own: the STATUS (400) is the protocol's
    // for an input the request schema refused, and the code and message are this
    // service's, which `chosen` carries.
    Some(svc.definition().refusal_response(
        ProtocolError::Invalid(Vec::new()),
        Some(Refused {
            code: INVALID_INPUT.to_string(),
            message,
        }),
        req,
    ))
}

#[cfg(test)]
mod tests {
    //! The violation read off bodies, with the envelope and the operations it
    //! refuses covered end to end by the crate's integration suite.

    use super::*;

    /// A `CreateHealthCheck` body whose `RequestInterval` carries `interval`.
    fn body_with(interval: &str) -> String {
        format!(
            "<CreateHealthCheckRequest><CallerReference>ref</CallerReference>\
             <HealthCheckConfig><IPAddress>192.0.2.1</IPAddress><Port>80</Port>\
             <Type>HTTP</Type><RequestInterval>{interval}</RequestInterval>\
             </HealthCheckConfig></CreateHealthCheckRequest>"
        )
    }

    /// A value the schema enumerates passes; one it does not is refused, and the
    /// refusal names the value and the enumeration — whichever of the two ways a
    /// body may spell the value it arrived in.
    #[test]
    fn only_a_value_outside_the_enumeration_is_refused() {
        for accepted in ["10", "30", "<![CDATA[30]]>"] {
            assert_eq!(
                violation_in(&body_with(accepted)),
                None,
                "case {accepted:?}: an enumerated value must be accepted"
            );
        }
        for refused in ["9", "15", "31", "0", "-1"] {
            let violation = violation_in(&body_with(refused));
            let violation = violation.unwrap_or_else(|| {
                panic!("case {refused:?}: a value outside the enumeration must be refused")
            });
            assert!(
                violation.contains(&format!("Value '{refused}' is not facet-valid"))
                    && violation.contains("enumeration '[10, 30]'"),
                "case {refused:?}: expected the schema violation to name the value and the \
                 enumeration, got {violation:?}"
            );
        }
        // The same value in a CDATA section is the same value.
        let violation =
            violation_in(&body_with("<![CDATA[15]]>")).expect("a CDATA value must be judged too");
        assert!(
            violation.contains("Value '15' is not facet-valid"),
            "expected a CDATA-spelled value to be named, got {violation:?}"
        );
    }

    /// The position is the place the parser reached: the column the element's
    /// value ends at, on the line it ends on.
    #[test]
    fn the_position_is_where_the_elements_value_ends() {
        let body = body_with("15");
        let ends_at = body
            .find("</RequestInterval>")
            .expect("the body must carry the element");
        let violation = violation_in(&body).expect("the body must be refused");
        assert!(
            violation.contains(&format!("lineNumber: 1; columnNumber: {}", ends_at + 1)),
            "expected the column the value ends at ({}), got {violation:?}",
            ends_at + 1
        );

        // The same body spread over two lines is reported on the second.
        let multiline = body.replacen("<HealthCheckConfig>", "\n<HealthCheckConfig>", 1);
        let violation = violation_in(&multiline).expect("the body must be refused");
        assert!(
            violation.contains("lineNumber: 2;"),
            "expected the line the value ends on, got {violation:?}"
        );
    }

    /// A body with no constrained element, and one with none at all, are left
    /// alone.
    #[test]
    fn a_body_carrying_no_enumerated_element_is_accepted() {
        for case in [
            "",
            "<CreateHostedZoneRequest><Name>example.com</Name></CreateHostedZoneRequest>",
            "<CreateHealthCheckRequest><HealthCheckConfig><Type>CALCULATED</Type>\
             </HealthCheckConfig></CreateHealthCheckRequest>",
        ] {
            assert_eq!(
                violation_in(case),
                None,
                "case {case:?}: a body with no constrained element must be accepted"
            );
        }
    }

    /// One request document carrying `element` with `value`, as an SDK spells it.
    fn document(request: &str, element: &str, value: &str) -> String {
        format!(
            "<{request} xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <{element}>{value}</{element}></{request}>"
        )
    }

    /// A value AT a length bound is accepted and one past it is refused, with the
    /// violation naming the facet, the value in full, its length, the bound and the
    /// schema type the element is declared with.
    ///
    /// The rows differ along what the rule generalises over: the schema type and its
    /// bound, the request document the element sits in (two of them declaring the
    /// SAME element name with two different types), and which end of the bound the
    /// value broke.
    #[test]
    fn a_value_past_a_length_facet_is_refused_as_a_schema_violation() {
        // (case, request, element, schema type, the bound, the facet)
        let rows: &[(&str, &str, &str, &str, usize, &str)] = &[
            (
                "a hosted zone's comment",
                "UpdateHostedZoneCommentRequest",
                "Comment",
                "ResourceDescription",
                256,
                "maxLength",
            ),
            (
                "the comment of a zone being created",
                "CreateHostedZoneRequest",
                "Comment",
                "ResourceDescription",
                256,
                "maxLength",
            ),
            (
                "a traffic policy's comment",
                "UpdateTrafficPolicyCommentRequest",
                "Comment",
                "TrafficPolicyComment",
                1024,
                "maxLength",
            ),
            (
                "the comment of a policy version being created",
                "CreateTrafficPolicyVersionRequest",
                "Comment",
                "TrafficPolicyComment",
                1024,
                "maxLength",
            ),
            (
                "a CIDR collection location's name",
                "ChangeCidrCollectionRequest",
                "LocationName",
                "CidrLocationNameDefaultNotAllowed",
                16,
                "maxLength",
            ),
        ];

        for (case, request, element, schema_type, bound, facet) in rows {
            let at_the_bound = "n".repeat(*bound);
            assert_eq!(
                violation_in(&document(request, element, &at_the_bound)),
                None,
                "case {case:?}: a value at the bound must be accepted"
            );
            for over in [bound + 1, bound + 64] {
                let value = "n".repeat(over);
                let violation = violation_in(&document(request, element, &value))
                    .unwrap_or_else(|| panic!("case {case:?}: {over} characters must be refused"));
                let expected = format!(
                    "cvc-{facet}-valid: Value '{value}' with length = '{over}' is not \
                     facet-valid with respect to {facet} '{bound}' for type '{schema_type}'."
                );
                assert!(
                    violation.contains(&expected) && violation.starts_with("Invalid XML ;"),
                    "case {case:?}: expected the parse failure to state {expected:?}, got \
                     {violation:?}"
                );
            }
        }

        // The other end of the same facet family: a value short of a minimum.
        let violation = violation_in(&document(
            "ChangeCidrCollectionRequest",
            "LocationName",
            " ",
        ))
        .expect("a value short of the minimum must be refused");
        assert!(
            violation.contains(
                "cvc-minLength-valid: Value '' with length = '0' is not facet-valid with \
                 respect to minLength '1' for type 'CidrLocationNameDefaultNotAllowed'."
            ),
            "expected the minimum-length facet, got {violation:?}"
        );
    }

    /// A value outside its type's pattern is refused by that facet, quoting the
    /// expression this service publishes (the model's, without the anchors it makes
    /// the match total with), and a value inside it is accepted.
    #[test]
    fn a_value_outside_a_pattern_facet_is_refused_as_a_schema_violation() {
        for accepted in ["edge", "edge_a", "edge-1", "EDGE1"] {
            assert_eq!(
                violation_in(&document(
                    "ChangeCidrCollectionRequest",
                    "LocationName",
                    accepted
                )),
                None,
                "case {accepted:?}: a value inside the pattern must be accepted"
            );
        }
        for refused in ["edge.a", "edge a", "edge+1"] {
            let violation = violation_in(&document(
                "ChangeCidrCollectionRequest",
                "LocationName",
                refused,
            ))
            .unwrap_or_else(|| panic!("case {refused:?}: a value outside the pattern is refused"));
            let expected = format!(
                "cvc-pattern-valid: Value '{refused}' is not facet-valid with respect to \
                 pattern '[0-9A-Za-z_\\-]+' for type 'CidrLocationNameDefaultNotAllowed'."
            );
            assert!(
                violation.contains(&expected),
                "case {refused:?}: expected the parse failure to state {expected:?}, got \
                 {violation:?}"
            );
        }
    }

    /// An element of the catalog is judged only inside the request document that
    /// declares it: the same element name in another document, and a member of the
    /// same type carried outside a body, are left to the parameter validation.
    #[test]
    fn an_element_is_judged_only_in_the_document_that_declares_it() {
        let over_the_zone_comment_bound = "n".repeat(257);
        for case in [
            // `GetHostedZoneRequest` declares no comment at all.
            document(
                "GetHostedZoneRequest",
                "Comment",
                &over_the_zone_comment_bound,
            ),
            // A traffic policy's comment admits four times as much.
            document(
                "UpdateTrafficPolicyCommentRequest",
                "Comment",
                &over_the_zone_comment_bound,
            ),
        ] {
            assert_eq!(
                violation_in(&case),
                None,
                "case {case:?}: an element outside the document that declares it must be left \
                 alone"
            );
        }
    }

    /// One `ChangeCidrCollectionRequest` body carrying `changes` changes, each spelled as
    /// an `item` element naming `location` and one block of its own.
    fn change_cidr_collection_body(changes: usize, item: &str, location: &str) -> String {
        let carried: String = (0..changes)
            .map(|index| {
                format!(
                    "<{item}><LocationName>{location}</LocationName><Action>PUT</Action>\
                     <CidrList><Cidr>10.{}.{}.0/24</Cidr></CidrList></{item}>",
                    index / 256,
                    index % 256
                )
            })
            .collect();
        format!(
            "<ChangeCidrCollectionRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <Changes>{carried}</Changes></ChangeCidrCollectionRequest>"
        )
    }

    /// The bound the catalog states for the changes of one CIDR collection request.
    fn change_bound() -> usize {
        BOUNDED_CONTAINERS
            .iter()
            .find(|row| row.container == "Changes")
            .map(|row| row.max_occurs)
            .expect("the catalog bounds the changes container")
    }

    /// A container carrying as many children as its content model admits is accepted, and
    /// one child past that bound is refused as content the model has no place for — named
    /// as the body spells it, positioned where the parser reached it, and reported before
    /// any parameter of the request is read.
    ///
    /// The rows span what the rule generalises over: the number of children (far inside the
    /// bound, one short of it, exactly at it, one and sixty-four past it) and the element
    /// one child arrives in, which is the sender's to spell (`CidrCollectionChanges`'s
    /// member declares no `@xmlName`, and the request's own deserializer reads a list item
    /// under whatever name it finds).
    #[test]
    fn a_container_past_its_child_bound_is_refused_as_a_schema_violation() {
        let bound = change_bound();
        for item in ["member", "Change"] {
            for accepted in [1, bound - 1, bound] {
                assert_eq!(
                    violation_in(&change_cidr_collection_body(accepted, item, "edge_a")),
                    None,
                    "case {item:?} x{accepted}: a batch inside the bound must be accepted"
                );
            }
            for refused in [bound + 1, bound + 64] {
                let body = change_cidr_collection_body(refused, item, "edge_a");
                let violation = violation_in(&body).unwrap_or_else(|| {
                    panic!("case {item:?} x{refused}: the batch must be refused")
                });
                let expected = format!(
                    "cvc-complex-type.2.4.d: Invalid content was found starting with element \
                     '{item}'. No child element is expected at this point."
                );
                assert!(
                    violation.starts_with("Invalid XML ;") && violation.contains(&expected),
                    "case {item:?} x{refused}: expected the parse failure to state \
                     {expected:?}, got {violation:?}"
                );
                // The position is where the parser reached: just past the start tag of the
                // child that broke the bound, which is the (bound + 1)th one.
                let past_the_bound = body
                    .match_indices(&format!("<{item}>"))
                    .nth(bound)
                    .map(|(at, tag)| at + tag.len() + 1)
                    .expect("the body carries more children than the bound");
                assert!(
                    violation.contains(&format!("lineNumber: 1; columnNumber: {past_the_bound};")),
                    "case {item:?} x{refused}: expected the column the offending child opens \
                     at ({past_the_bound}), got {violation:?}"
                );
            }
        }
    }

    /// The count is about ONE container and about its CHILDREN: a document carrying
    /// children in each of two containers bounds each on its own, and the elements inside a
    /// child are not children of the container.
    #[test]
    fn the_child_count_is_per_container_and_counts_children_alone() {
        let within = change_cidr_collection_body(2, "member", "edge_a");
        let two_containers = within.replace(
            "</Changes>",
            "</Changes><Changes><member><LocationName>edge_b</LocationName><Action>PUT</Action>\
             <CidrList><Cidr>10.9.0.0/24</Cidr></CidrList></member></Changes>",
        );
        assert_eq!(
            violation_in(&two_containers),
            None,
            "case \"two containers\": each container is bounded on its own"
        );
        // Each child carries four elements of its own, so a batch at the bound carries far
        // more ELEMENTS than the bound and is still accepted.
        assert_eq!(
            violation_in(&change_cidr_collection_body(change_bound(), "member", "edge_a")),
            None,
            "case \"a batch at the bound\": only the container's own children are counted"
        );
    }
}
