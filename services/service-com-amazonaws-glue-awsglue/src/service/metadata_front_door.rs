// SPDX-License-Identifier: CC0-1.0

//! How the front end serving this service's business-metadata CATALOG states the two members a
//! refusal of that catalog carries its text in.
//!
//! # The rule
//!
//! The catalog behind this front end answers a refusal in a DOCUMENT of its own, whose one member
//! states the refusal's sentence ([`crate::state::form_type_not_found_message`] and the wordings
//! beside it), and for the operations this front end serves ([`serves`]) it carries that whole
//! document out in the one `Message` member every error shape these operations raise declares —
//! RECORDED: the `Message` a refusal of one of THOSE operations is answered with is
//! `{"Message":"<sentence>"}` ([`crate::state::catalog_refusal_document`]), the document, and not
//! the bare sentence inside it. A refusal of one of the catalog's OTHER operations states that
//! sentence in the modelled member itself, exactly as this service's every other surface does.
//!
//! What a CLIENT is told is the sentence that document states, and the front end states it under a
//! lowercase `message` member beside the modelled one. The lowercase member is the one an SDK
//! reads a JSON error's text out of FIRST (botocore fills `Error.Message` from
//! `body.get("message", body.get("Message", ""))`), so the text every client surfaces for one of
//! these refusals is that sentence, while the modelled member states the document the catalog
//! answered.
//!
//! The one refusal of this catalog that states NO sentence — the attachment delete of a name
//! the asset holds nothing under, whose error class is the whole statement — is carried out as
//! the document stating nothing, `{}` ([`crate::state::empty_catalog_refusal_document`]), in both
//! members: there is no sentence inside it to state, so that document is what a client is told as
//! well, RECORDED: that refusal reaches an SDK as that document rather than as no text at all.
//!
//! # Which answers it owns
//!
//! The front end carries what the catalog BEHIND it answered, so only a body that catalog
//! wrote is carried out: a failure whose class is one of the error shapes those operations
//! model ([`MODELLED_ERROR_SHAPES`]). A refusal the front end answers ITSELF — the constraint
//! envelope it renders for a request it will not pass on, which carries its own lowercase
//! `message` — is its own answer and is left exactly as it was written, which is also why this
//! layer never overwrites a lowercase `message` a body already carries.
//!
//! RECORDED, per OPERATION, for the reason every other table of this service's surfaces is:
//! WHICH front end answers for an operation is a property of the operation and not of the error
//! set the model declares for it — every operation of this API models the same error shapes — so
//! it cannot be read off the model. Per operation rather than per surface, because the
//! recordings of this one catalog disagree with each other: the reads, the creates and the
//! attachment writes are recorded carrying the document, while the glossary update, the
//! glossary-term update and the asset's glossary-term disassociation are recorded stating the
//! bare SENTENCE in the modelled member ([`SENTENCE_STATING_OPERATIONS`]). No class of call
//! separates the two — the attachment write and delete change a stored asset exactly as the
//! disassociation does and are still recorded carrying the document — so which of them an
//! operation belongs to is read off its recording and nothing else.
//!
//! # What it leaves alone
//!
//! The status, the `__type` discriminator, the `x-amzn-errortype` header and every other
//! member stay with the renderer that owns them, and a SUCCESS is answered byte for byte as
//! that renderer wrote it.

use aws_smithy_runtime_api::http::Response as RtResponse;

/// The operations of the business-metadata surface this front end stands in front of: the
/// assets with their attachments and iterable forms, the asset types, the metadata form types,
/// the business glossaries and their terms — the ONE list this service keeps of that surface's
/// operations ([`super::METADATA_CATALOG_OPERATIONS`]), so the surface a refusal of the catalog
/// travels out through and the dialect that refusal is worded in cannot disagree about which
/// operations the catalog serves.
///
/// WHICH of them this front end carries the catalog's own DOCUMENT out for is read per
/// operation ([`serves`], which subtracts [`SENTENCE_STATING_OPERATIONS`]) — see this module's
/// documentation.
pub(super) const FRONT_DOOR_OPERATIONS: &[&str] = &super::METADATA_CATALOG_OPERATIONS;

/// The operations of that surface whose refusals state the refusal's SENTENCE in the modelled
/// member itself, with no document around it and no lowercase member beside it — the answer the
/// operation's own renderer wrote, left exactly as it stands.
///
/// RECORDED, per operation — see this module's documentation. The recordings behind it are the
/// glossary update and the glossary-term update addressing an identifier that resolves to
/// nothing, and the disassociation of an asset's glossary terms naming an asset that does not
/// exist: each is recorded at HTTP 400 under the operation's own `EntityNotFoundException` with
/// `$.Message` stating the bare sentence, where the reads and creates of the same catalog are
/// recorded stating the catalog's document there.
const SENTENCE_STATING_OPERATIONS: [&str; 3] = [
    "DisassociateGlossaryTerms",
    "UpdateGlossary",
    "UpdateGlossaryTerm",
];

/// Every error shape the operations above model, by the wire code (`__type`) it renders
/// under (`smithy_query(query="operation", operation="GetGlossary,CreateGlossaryTerm,
/// PutFormType,DeleteAttachment,ListGlossaries")`, whose error sets are these eight shapes).
///
/// The rule is keyed on THIS set, so a failure the front end itself answered — the
/// constraint validator's envelope, an authentication refusal, the scaffold's 501 — is
/// answered as its own renderer wrote it.
const MODELLED_ERROR_SHAPES: [&str; 8] = [
    "AccessDeniedException",
    "AlreadyExistsException",
    "ConcurrentModificationException",
    "ConflictException",
    "EntityNotFoundException",
    "InternalServiceException",
    "InvalidInputException",
    "ThrottlingException",
];

/// The member the catalog's answered document is carried in beside the modelled one: the
/// lowercase spelling of a JSON error's detail member, which no error shape of this model
/// declares — the modelled one is [`MODELLED_DETAIL_MEMBER`] — and which an SDK reads before
/// that one.
const CARRIED_DETAIL_MEMBER: &str = "message";

/// The member the model's own error shapes declare their detail text in, which is where the
/// sentence this layer carries is read from.
const MODELLED_DETAIL_MEMBER: &str = "Message";

/// The lowest status an answer of this service carries a refusal at, below which a response is
/// a success and nothing here reads it.
const FIRST_FAILURE_STATUS: u16 = 400;

/// Whether the front end that carries the catalog's answered DOCUMENT serves `operation`: an
/// operation of the business-metadata surface ([`FRONT_DOOR_OPERATIONS`]) that is not one of
/// those recorded stating the sentence itself ([`SENTENCE_STATING_OPERATIONS`]), whose answers
/// this layer therefore leaves exactly as their own renderer wrote them.
pub(super) fn serves(operation: &str) -> bool {
    FRONT_DOOR_OPERATIONS.contains(&operation)
        && !SENTENCE_STATING_OPERATIONS.contains(&operation)
}

/// `resp` as the front end serving this surface carries it: the DOCUMENT the catalog behind it
/// answered reported in the modelled `Message` member, and the SENTENCE that document states
/// under the lowercase `message` member beside it.
///
/// A success, a streamed body and a failure whose class is none of [`MODELLED_ERROR_SHAPES`] are
/// answered byte for byte as the renderer wrote them — which is also what keeps a refusal the
/// front end worded itself in its own words. Carrying one answer out twice carries it once: an
/// answer whose modelled member already states one of the catalog's documents has already
/// travelled out through this front end, so it is answered exactly as it stands.
#[must_use]
pub(super) fn as_the_front_door_carries_it(resp: RtResponse) -> RtResponse {
    let stated = stated_text(&resp);
    if stated.as_deref().is_some_and(states_a_document) {
        return resp;
    }
    let (sentence, document) = carried_answer(stated);
    // The restatement is what the sentence the catalog stated is CARRIED OUT by: it takes the
    // member the renderer wrote that sentence in and leaves the document in its place, which is
    // why the member it is read from and the member it is written to are the same one. A refusal
    // that states no sentence carries no such member, so that reading answers nothing for it and
    // the write below is what states the document stating nothing — which is why both members are
    // listed there. Were the restatement ever to leave a sentence where it found one, this
    // surface would answer the bare sentence again, which the suites named in this module's
    // documentation are what report.
    let stating_the_document = ::service_common::error_detail_member::with_restated_detail_member(
        resp,
        &MODELLED_ERROR_SHAPES,
        MODELLED_DETAIL_MEMBER,
        MODELLED_DETAIL_MEMBER,
        &document,
    );
    ::service_common::error_detail_member::with_error_body_members(
        stating_the_document,
        &MODELLED_ERROR_SHAPES,
        &[
            (MODELLED_DETAIL_MEMBER, &document),
            (CARRIED_DETAIL_MEMBER, &sentence),
        ],
    )
}

/// The two texts the front end carries out for the answer the catalog behind it wrote: the
/// SENTENCE that answer `stated`, and the DOCUMENT that catalog states it in
/// ([`crate::state::catalog_refusal_document`]).
///
/// Where the answer states no sentence at all — a refusal whose class is the whole statement —
/// both are the document stating nothing ([`crate::state::empty_catalog_refusal_document`]): there
/// is no sentence inside it to state, so that document is what a client is told either way.
///
/// A response neither member is written on at all — a success, a body that is not read back in
/// memory, one that is not a JSON object, one whose class this surface does not model — is
/// [`::service_common::error_detail_member::with_error_body_members`]'s decision, so nothing
/// this reading answers for such a body reaches the wire.
fn carried_answer(stated: Option<String>) -> (String, String) {
    match stated {
        Some(sentence) => {
            let document = crate::state::catalog_refusal_document(&sentence);
            (sentence, document)
        }
        None => {
            let nothing = crate::state::empty_catalog_refusal_document();
            (nothing.clone(), nothing)
        }
    }
}

/// Whether `text` is already a document of the catalog's own rather than a sentence it states:
/// the refusals of this surface are SENTENCES, which state a resource and what is wrong with it
/// and never parse as a JSON object, so a text that does parse as one is an answer this front end
/// has already carried out.
fn states_a_document(text: &str) -> bool {
    ::serde_json::from_str::<::serde_json::Value>(text)
        .ok()
        .as_ref()
        .is_some_and(::serde_json::Value::is_object)
}

/// The TEXT the answer in `resp` states in its modelled member, or `None` where it states none.
fn stated_text(resp: &RtResponse) -> Option<String> {
    if resp.status().as_u16() < FIRST_FAILURE_STATUS {
        return None;
    }
    let document: ::serde_json::Value = ::serde_json::from_slice(resp.body().bytes()?).ok()?;
    document
        .get(MODELLED_DETAIL_MEMBER)
        .and_then(::serde_json::Value::as_str)
        .map(ToString::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;
    use serde_json::Value;

    /// The member an awsJson error body names its error shape in, which belongs to the
    /// PROTOCOL's envelope and not to the body the service behind the front end wrote.
    const SHAPE_DISCRIMINATOR: &str = "__type";

    /// A response at `status` carrying `body`.
    fn response(status: u16, body: &str) -> RtResponse {
        RtResponse::new(
            aws_smithy_runtime_api::http::StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(body.to_string()),
        )
    }

    /// The body of `resp` as JSON.
    fn decoded(resp: &RtResponse) -> Value {
        serde_json::from_slice(resp.body().bytes().expect("an in-memory body"))
            .expect("the body is JSON")
    }

    /// RULE: a refusal the catalog behind the front end answered is carried out in the modelled
    /// `Message` as the DOCUMENT that catalog states its sentence in,
    /// `{"Message":"<sentence>"}`, with the SENTENCE that document states under the lowercase
    /// `message` member beside it — the member an SDK reads a JSON error's text out of first.
    ///
    /// Each row states the BODY the catalog behind the front end wrote; the body the
    /// renderer produced is that one inside the protocol's envelope, which is the
    /// discriminator beside it. The rows differ along what the rule generalises over: which
    /// modelled class the refusal is, what the sentence carries (a quote, a backslash, a brace
    /// — the characters a JSON string has to escape), how many members the body holds, and the
    /// status the failure is answered at.
    #[test]
    fn a_refusal_is_carried_out_as_the_document_the_catalog_stated() {
        // (case, status, the class, the sentence, the body the catalog behind the front end
        // wrote)
        let rows: Vec<(&str, u16, &str, &str, Value)> = vec![
            (
                "an identifier that resolves to nothing",
                400,
                "EntityNotFoundException",
                "Business glossary abc not found.",
                serde_json::json!({ "Message": "Business glossary abc not found." }),
            ),
            (
                "a name already taken, whose sentence quotes it",
                400,
                "AlreadyExistsException",
                "A glossary with name 'g' already exists.",
                serde_json::json!({ "Message": "A glossary with name 'g' already exists." }),
            ),
            (
                "a clause quoting an expression, whose backslash a document escapes",
                400,
                "InvalidInputException",
                r"1 validation error detected: Value at 'name' failed to satisfy \
                        constraint: Member must satisfy regular expression pattern: ^[A-Z]\w*$",
                serde_json::json!({
                    "Message": r"1 validation error detected: Value at 'name' failed to satisfy \
                        constraint: Member must satisfy regular expression pattern: ^[A-Z]\w*$",
                }),
            ),
            (
                "a refusal carrying a second member beside its sentence",
                400,
                "EntityNotFoundException",
                "Business glossary term t not found.",
                serde_json::json!({
                    "FromFederationSource": false,
                    "Message": "Business glossary term t not found.",
                }),
            ),
            (
                "an asset miss whose sentence carries a brace",
                400,
                "EntityNotFoundException",
                "Asset not found: a{b}",
                serde_json::json!({ "Message": "Asset not found: a{b}" }),
            ),
            (
                "a server fault",
                500,
                "InternalServiceException",
                "the Glue glossary store is unavailable",
                serde_json::json!({ "Message": "the Glue glossary store is unavailable" }),
            ),
        ];

        for (case, status, class, sentence, written) in rows {
            let mut rendered = written.clone();
            rendered
                .as_object_mut()
                .expect("the row's body is an object")
                .insert(SHAPE_DISCRIMINATOR.to_string(), Value::String(class.to_string()));
            let answered = as_the_front_door_carries_it(response(status, &rendered.to_string()));
            assert_eq!(
                answered.status().as_u16(),
                status,
                "case {case:?}: the status is the renderer's own"
            );
            let document = decoded(&answered);
            let stated = crate::state::catalog_refusal_document(sentence);
            assert_eq!(
                document.get(CARRIED_DETAIL_MEMBER).and_then(Value::as_str),
                Some(sentence),
                "case {case:?}: expected the sentence {sentence:?}, got {document}"
            );
            assert_eq!(
                document.get(MODELLED_DETAIL_MEMBER).and_then(Value::as_str),
                Some(stated.as_str()),
                "case {case:?}: the modelled Message carries the document {stated:?}, \
                 got {document}"
            );
            assert_eq!(
                document.get(SHAPE_DISCRIMINATOR).and_then(Value::as_str),
                Some(class),
                "case {case:?}: the discriminator is the protocol's own, got {document}"
            );
            // Carrying the same answer out twice carries it once.
            let again = as_the_front_door_carries_it(as_the_front_door_carries_it(response(
                status,
                &rendered.to_string(),
            )));
            assert_eq!(
                decoded(&again),
                document,
                "case {case:?}: carrying the answer out twice must carry it once"
            );
        }
    }

    /// RULE: a refusal whose class is the whole statement — one the catalog answered with no
    /// sentence at all — is carried out as the document that states nothing, `{}`, in both
    /// members, rather than as a stand-in for a sentence it does not have.
    #[test]
    fn a_refusal_stating_no_sentence_is_carried_out_as_the_empty_document() {
        // (case, the body the renderer produced)
        let rows: &[(&str, &str)] = &[
            (
                "a class carrying no member at all",
                r#"{"__type":"EntityNotFoundException"}"#,
            ),
            (
                "a class carrying another member and no sentence",
                r#"{"__type":"EntityNotFoundException","FromFederationSource":false}"#,
            ),
        ];

        for (case, body) in rows {
            let answered = as_the_front_door_carries_it(response(400, body));
            let document = decoded(&answered);
            assert_eq!(
                document.get(CARRIED_DETAIL_MEMBER).and_then(Value::as_str),
                Some(crate::state::empty_catalog_refusal_document().as_str()),
                "case {case:?}: expected the document stating nothing, got {document}"
            );
            assert_eq!(
                document.get(MODELLED_DETAIL_MEMBER).and_then(Value::as_str),
                Some(crate::state::empty_catalog_refusal_document().as_str()),
                "case {case:?}: the modelled Message carries the same document, got {document}"
            );
            // Carrying the same answer out twice carries it once.
            let again =
                as_the_front_door_carries_it(as_the_front_door_carries_it(response(400, body)));
            assert_eq!(
                decoded(&again),
                document,
                "case {case:?}: carrying the answer out twice must carry it once"
            );
        }
    }

    /// RULE: a body this layer does not own is answered byte for byte as its renderer wrote it
    /// — a success, a failure whose class these operations do not model (the constraint
    /// envelope the front end itself answers, the scaffold's 501) and one that already carries
    /// the member.
    #[test]
    fn a_body_the_front_door_does_not_own_is_answered_unchanged() {
        // (case, status, the body)
        let rows: &[(&str, u16, &str)] = &[
            (
                "a success whose members are the modelled output's",
                200,
                r#"{"Id":"abc","Name":"glossary"}"#,
            ),
            (
                "the constraint envelope the front end answers itself",
                400,
                r#"{"__type":"ValidationException","message":"1 validation error detected: Value at 'identifier' failed to satisfy constraint: Member must have length less than or equal to 256"}"#,
            ),
            (
                "a class these operations do not model",
                501,
                r#"{"__type":"NotImplemented","message":"not implemented in this emulator"}"#,
            ),
            (
                "a body already carrying the catalog's document beside its sentence",
                400,
                r#"{"Message":"{\"Message\":\"Business glossary abc not found.\"}","__type":"EntityNotFoundException","message":"Business glossary abc not found."}"#,
            ),
            (
                "a body that is not a JSON object",
                400,
                r#"["not an object"]"#,
            ),
        ];

        for (case, status, body) in rows {
            let answered = as_the_front_door_carries_it(response(*status, body));
            assert_eq!(
                answered.body().bytes().expect("an in-memory body"),
                body.as_bytes(),
                "case {case:?}: expected the body unchanged"
            );
        }
    }

    /// RULE: the front end reports the sentence for the operations of the business-metadata
    /// catalog recorded carrying that catalog's own refusal document — its assets and asset
    /// types among them — and for no other operation: neither the operations of the same
    /// catalog recorded stating the bare sentence, nor any operation of another surface.
    #[test]
    fn the_front_door_serves_the_recorded_carrying_operations_alone() {
        for &operation in FRONT_DOOR_OPERATIONS {
            assert_eq!(
                serves(operation),
                !SENTENCE_STATING_OPERATIONS.contains(&operation),
                "case {operation:?}: the surface's own operation is served by this front end \
                 exactly where it is not recorded stating the sentence itself"
            );
        }
        // The catalog's ASSET and ASSET TYPE operations are that surface's too, named here as
        // well as in the list above: a refusal about one of them is the same catalog's answer
        // as a refusal about a glossary.
        for operation in [
            "GetAsset",
            "GetAssetType",
            "PutAsset",
            "UpdateAsset",
            "DeleteAsset",
            "ListAssetTypes",
            "BatchGetIterableForms",
            "AssociateGlossaryTerms",
        ] {
            assert!(
                serves(operation),
                "case {operation:?}: the catalog's asset surface is served by the same front end"
            );
        }
        // The operations of that same catalog whose refusals are recorded stating the bare
        // sentence: the answer their own renderer wrote travels out untouched.
        for operation in SENTENCE_STATING_OPERATIONS {
            assert!(
                !serves(operation),
                "case {operation:?}: an operation recorded stating the sentence itself keeps \
                 the answer its own renderer wrote"
            );
        }
        // One operation per OTHER surface of this service, each answering its own refusals.
        // `SearchAssets` is the catalog's own operation that is NOT among them: it is served
        // by the front end that answers in its own media type.
        for operation in [
            "GetDatabase",
            "GetTable",
            "SearchAssets",
            "GetJob",
            "ListRegistries",
        ] {
            assert!(
                !serves(operation),
                "case {operation:?}: an operation of another surface states its own refusals"
            );
        }
    }
}
