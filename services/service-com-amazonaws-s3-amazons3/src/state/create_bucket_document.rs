// SPDX-License-Identifier: CC0-1.0

//! The schema a `CreateBucketConfiguration` DOCUMENT has to validate against before any of it
//! is read.
//!
//! `CreateBucket`'s payload IS the container, and what it names decides where the bucket is
//! placed, which KIND of bucket it is and which tags it comes into being with. A codec reads an
//! element it does not know by IGNORING it, so a document that misspells, misnests or invents
//! one — or that names a single member of a container twice, or that names another container
//! of this API as its root — parses to a configuration MISSING what that element was meant to
//! carry, and the parsed input no longer says the caller spelled it. What S3 answers such a
//! document is that the document did not validate, not that the configuration it parsed to
//! places the bucket wrongly: a client told its placement is invalid re-sends the same
//! misspelled element forever.
//!
//! Read from the BYTES the request carried (`crate::service::wire::request_document`), which is
//! the only place an element the codec ignored still exists, and walked by the one reading of
//! that question this service has ([`super::document_fault`]) — the same walk every other
//! document of this service is judged by, so none of them drift apart on what "validates"
//! means.

use super::*;

/// Every element the published `CreateBucketConfiguration` schema declares, with the elements
/// each one may contain — the ROOT element FIRST.
///
/// Source: the `CreateBucketConfiguration` shape closure
/// (`smithy_query(query="closure",operation="CreateBucket",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`).
/// Each structure's children are its members under the element name restXml spells them with:
/// the four members of the container, the two of `LocationInfo` (`Location`) and the two of
/// `BucketInfo` (`Bucket`), the tag list's entries under its member's `xmlName` (`Tag`), and
/// the two members of a tag. A member whose target is an enum or a plain string is a LEAF, so
/// it declares no child element.
///
/// The ORDER children arrive in is no part of this reading: recorded behaviour serves a create
/// whose `Location` states its two members either way round, and one whose `Bucket` does.
pub const CREATE_BUCKET_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    (
        "CreateBucketConfiguration",
        &["LocationConstraint", "Location", "Bucket", "Tags"],
    ),
    ("Location", &["Type", "Name"]),
    ("Bucket", &["DataRedundancy", "Type"]),
    ("Tags", &["Tag"]),
    ("Tag", &["Key", "Value"]),
];

/// The children [`CREATE_BUCKET_DOCUMENT_SCHEMA`]'s containers REQUIRE.
///
/// `Tag$Key` and `Tag$Value` are the `required` members of a tag in the closure above: a tag
/// naming neither of them states no key-value pair at all.
///
/// The `Tags` container owes NOTHING: recorded behaviour SERVES a create whose configuration
/// carries a `Tags` element holding no `Tag`, which asks for the empty tag set every untagged
/// bucket comes into being with.
///
/// The `Bucket` container's `Type` is NOT here, though a directory create has to state it: a
/// configuration whose `Bucket` names no type is refused by NAMING that member
/// (`crate::ops::create_bucket`, recorded behaviour, the same answer a configuration missing
/// either placement container earns) rather than as a document that did not validate — the
/// document is well formed and what it is missing is an element the caller adds.
pub const CREATE_BUCKET_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] =
    &[("Tag", "Key"), ("Tag", "Value")];

/// The one child of [`CREATE_BUCKET_DOCUMENT_SCHEMA`] a container may name MORE THAN ONCE: the
/// tags of the tag list, which are its one LIST member.
///
/// Every other child is a single member of the structure it arrives in, which a document may
/// state once — restXml writes a single member one element, so a second element of that name is
/// a child the published schema does not declare there a second time.
pub const CREATE_BUCKET_DOCUMENT_REPEATABLE_ELEMENTS: &[(&str, &str)] = &[("Tags", "Tag")];

/// The three tables above as the one schema a create's configuration document is walked
/// against.
const CREATE_BUCKET_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: CREATE_BUCKET_DOCUMENT_SCHEMA,
    required: CREATE_BUCKET_DOCUMENT_REQUIRED_ELEMENTS,
    repeatable: CREATE_BUCKET_DOCUMENT_REPEATABLE_ELEMENTS,
    numeric: &[],
    // Recorded behaviour SERVES a create whose configuration names one of its members twice
    // over with ONE value: the codec binds that member once and the document says exactly what
    // one occurrence says. Occurrences stating two different values still do not validate.
    repeats_that_agree: true,
};

/// Whether S3 would refuse the create's configuration `document` for its SHAPE: an element the
/// published schema does not declare where it arrived — a root naming another container of this
/// API included — a single member named twice, a container naming none of a child it requires,
/// a `LocationConstraint` stated beside the `Location` that places the bucket in a zone, or bytes
/// no XML reader can walk at all.
///
/// The refusal such a document earns is the one S3 answers every document that does not
/// validate ([`MALFORMED_XML_CODE`] at [`MALFORMED_XML_STATUS`], under that code's own FIXED
/// published sentence), so this reports WHETHER the document validates and the handler words
/// the one refusal — exactly as [`ownership_controls_document_is_malformed`] does.
#[must_use]
pub fn create_bucket_document_is_malformed(document: &[u8]) -> bool {
    document_fault(&CREATE_BUCKET_DOCUMENT, document).is_some()
        || create_bucket_configuration_states_two_locations(document)
        || create_bucket_configuration_states_character_data(document)
}

/// Whether `document` states CHARACTER DATA inside an element the published schema declares
/// child ELEMENTS for.
///
/// A container of the published schema carries the elements that schema declares inside it and
/// nothing else ([`CREATE_BUCKET_DOCUMENT_SCHEMA`] names them container by container), so text
/// standing in one — `<CreateBucketConfiguration>us-east-1</CreateBucketConfiguration>`, which
/// states a Region where the schema declares the element that carries one — is content the schema
/// does not declare there, exactly as an undeclared ELEMENT is. The codec reads such text by
/// ignoring it, so the configuration it parses to is missing what the text was meant to carry and
/// the parsed input no longer says the caller wrote it; what S3 answers is that the document did
/// not validate ([`MALFORMED_XML_CODE`]), not something about the placement it parsed to.
///
/// The WHITESPACE that surrounds markup is not content: a document written over several lines
/// carries it between every pair of tags, and it states nothing at all. Read through the one
/// reading of an element's character data this service has
/// ([`super::document_schema::character_data`]), so the three forms XML writes a value in are
/// read here exactly as they are where a value is judged.
///
/// The walk is BOUNDED at [`MAX_CREATE_BUCKET_DOCUMENT_ELEMENTS`] elements, as every other walk
/// of a caller's document in this service is.
fn create_bucket_configuration_states_character_data(document: &[u8]) -> bool {
    let declares_elements = |name: &str| {
        CREATE_BUCKET_DOCUMENT_SCHEMA
            .iter()
            .any(|(element, children)| *element == name && !children.is_empty())
    };
    let mut reader = ::quick_xml::Reader::from_reader(document);
    let mut open: Vec<String> = Vec::new();
    let mut read = 0usize;
    loop {
        let event = match reader.read_event() {
            Ok(::quick_xml::events::Event::Eof) | Err(_) => return false,
            Ok(event) => event,
        };
        match event {
            ::quick_xml::events::Event::Start(ref start) => {
                open.push(String::from_utf8_lossy(start.local_name().as_ref()).into_owned());
            }
            ::quick_xml::events::Event::End(_) => {
                open.pop();
            }
            ::quick_xml::events::Event::Text(_)
            | ::quick_xml::events::Event::CData(_)
            | ::quick_xml::events::Event::GeneralRef(_) => {
                let stated = super::document_schema::character_data(&event);
                if !stated.trim().is_empty()
                    && open.last().is_some_and(|holder| declares_elements(holder))
                {
                    return true;
                }
            }
            _ => {}
        }
        read += 1;
        if read > MAX_CREATE_BUCKET_DOCUMENT_ELEMENTS {
            return false;
        }
    }
}

/// Whether the create's configuration `document` NAMES a TAG — a `Tag` element of the `Tags`
/// container the published schema declares ([`CREATE_BUCKET_DOCUMENT_SCHEMA`] declares it
/// nowhere else, and a document naming one anywhere else does not validate at all
/// ([`create_bucket_document_is_malformed`], which is judged first)).
///
/// Read from the BYTES rather than from the parsed configuration because a configuration whose
/// `LocationConstraint` named no published Region is WITHHELD from the codec WHOLE
/// (`crate::service::wire::rejected_location_constraint` replaces the container with an empty
/// one), so the tags such a create asked for exist only in the document it sent — and whether
/// the create asks for tags is what decides WHICH location refusal it earns
/// (`crate::ops::create_bucket`).
///
/// The walk is BOUNDED at [`MAX_CREATE_BUCKET_DOCUMENT_ELEMENTS`] elements, as every other walk
/// of a caller's document in this service is: a document that buries its first tag behind more
/// elements than that states nothing this reading reports, which is the same answer as naming no
/// tag at all.
#[must_use]
pub fn create_bucket_document_names_a_tag(document: &[u8]) -> bool {
    let mut reader = ::quick_xml::Reader::from_reader(document);
    let mut read = 0usize;
    loop {
        let name = match reader.read_event() {
            Ok(::quick_xml::events::Event::Eof) | Err(_) => return false,
            Ok(::quick_xml::events::Event::Start(start)) => {
                String::from_utf8_lossy(start.local_name().as_ref()).into_owned()
            }
            Ok(::quick_xml::events::Event::Empty(empty)) => {
                String::from_utf8_lossy(empty.local_name().as_ref()).into_owned()
            }
            Ok(_) => continue,
        };
        if name == TAG_ELEMENT {
            return true;
        }
        read += 1;
        if read > MAX_CREATE_BUCKET_DOCUMENT_ELEMENTS {
            return false;
        }
    }
}

/// The element one TAG of a create's configuration arrives in — the tag list's entries under its
/// member's `xmlName`, as [`CREATE_BUCKET_DOCUMENT_SCHEMA`] declares them.
const TAG_ELEMENT: &str = "Tag";

/// How many elements [`create_bucket_document_names_a_tag`] reads before it answers.
///
/// This emulator's own ceiling on the work ONE call may do, not an AWS quota — the counterpart
/// of the ceilings every other walk of a caller's document keeps, and set well above the
/// documents the published schema admits: a configuration carries at most the bucket's own tag
/// set ([`CREATED_BUCKET_TAG_SET_LIMITS`] bounds it) beside its three placement containers, and
/// its first `Tag` is the fourth element of the largest such document.
const MAX_CREATE_BUCKET_DOCUMENT_ELEMENTS: usize = 256;

/// Whether `document` states a `LocationConstraint` BESIDE a `Location`.
///
/// Both elements say WHERE the bucket is created, and they say it of different things: the
/// constraint "specifies the Region where the bucket will be created", and "this functionality is
/// not supported for directory buckets" (`CreateBucketConfiguration$LocationConstraint`), while
/// the `Location` "specifies the location where the bucket will be created" as a ZONE and "is
/// only supported by directory buckets" (`CreateBucketConfiguration$Location`). A document
/// stating both states two placements for one bucket, each of a kind the other is not supported
/// for, which is no configuration the published schema declares — and what S3 answers such a
/// document is that it did not validate (recorded behaviour) rather than something about the
/// placement it parsed to: a codec reads the members it knows and leaves the contradiction
/// invisible to the handler, which is why this reads the document's own elements.
///
/// Read over the root's children alone — both are members of the container the payload IS, and
/// either name nested deeper is an element the schema does not declare there, which
/// [`document_fault`] already reports.
fn create_bucket_configuration_states_two_locations(document: &[u8]) -> bool {
    create_bucket_configuration_states(document, b"LocationConstraint")
        && create_bucket_configuration_states(document, b"Location")
}

/// Whether the create's configuration `document` states `element` among the ROOT's children.
///
/// Read over the root's children alone: every member of the container the payload IS arrives
/// there, and the same name nested deeper is an element the schema does not declare in that
/// position, which [`document_fault`] already reports.
///
/// `pub`: a create whose `LocationConstraint` names a Region the model publishes no value for has
/// that value WITHHELD from the codec, and the stand-in document the codec is handed carries none
/// of the container's members (`crate::service::wire`), so the parsed input cannot say which
/// members the caller spelled — the bytes are the only place they still exist.
#[must_use]
pub fn create_bucket_configuration_states(document: &[u8], element: &[u8]) -> bool {
    let mut stated = false;
    let mut reader = ::quick_xml::Reader::from_reader(document);
    let mut depth = 0usize;
    loop {
        let (name, descends) = match reader.read_event() {
            Ok(::quick_xml::events::Event::Start(start)) => (start.name().as_ref().to_vec(), true),
            Ok(::quick_xml::events::Event::Empty(empty)) => (empty.name().as_ref().to_vec(), false),
            Ok(::quick_xml::events::Event::End(_)) => {
                depth = depth.saturating_sub(1);
                continue;
            }
            Ok(::quick_xml::events::Event::Eof) | Err(_) => return stated,
            Ok(_) => continue,
        };
        if depth == 1 && name.as_slice() == element {
            stated = true;
        }
        if descends {
            depth += 1;
        }
    }
}
