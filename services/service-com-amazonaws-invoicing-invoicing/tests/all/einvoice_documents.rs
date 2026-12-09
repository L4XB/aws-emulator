// SPDX-License-Identifier: CC0-1.0

//! `GetEinvoiceDocument`: the e-invoice document this service returns, driven end to end
//! over its wire protocol.
//!
//! Every call here goes through the same `MultiServiceRouter` the production router uses:
//! `POST /` with `X-Amz-Target: Invoicing.GetEinvoiceDocument` and an awsJson1_0 body, so
//! what these tests see is what an SDK client sees.
//!
//! The one thing these tests reach into the state struct for is SEEDING the invoice
//! registry: an invoice — and the e-invoice issued for it — comes out of a billing period's
//! activity and no operation of this service's API creates one, so there is no request that
//! could put one there (the same shape as `invoice_pdf_documents.rs`).
//!
//! RULE under test: **the document a read returns is the STORED invoice the requested
//! `EinvoiceId` was issued for, rendered as a well-formed XML document in the standard
//! format the request named — UBL 2.1 or cXML 1.2 — carrying the members that invoice holds
//! and none it does not; an `EinvoiceId` no stored invoice carries is the modelled
//! `ResourceNotFoundException` (HTTP 404) naming the id that was asked about; an e-invoice
//! whose billing period starts before the first period the operation serves is the modelled
//! `ValidationException` (HTTP 400); and the read changes nothing a later caller sees.**
//!
//! The rows span what the rule generalises over: both formats the model declares, how much
//! of the invoice's summary is stored, the billing period (the published first served
//! period, the month before it, a much earlier one, a later one and none at all) and the
//! form of the e-invoice id (both ends of the length the model gives it, and ids one of
//! which is a prefix of another).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use service_com_amazonaws_invoicing_invoicing::ops::types::{
    BillingPeriod, Entity, InvoiceCurrencyAmount, InvoiceSummary, DOCUMENT_FORMAT_VALUES,
};
use service_com_amazonaws_invoicing_invoicing::state::StoredInvoice;

/// The account every seeded invoice below is issued to.
const ACCOUNT: &str = "111111111111";

/// The invoicing entity the richer rows store, which the document names as the supplier.
const INVOICING_ENTITY: &str = "Amazon Web Services, Inc.";

/// The purchase order number the richer rows store.
const PURCHASE_ORDER: &str = "PO-4421";

/// The total and currency the richer rows store.
const TOTAL_AMOUNT: &str = "1234.56";
const CURRENCY: &str = "USD";

/// The first billing period an e-invoice is served for, as the operation documents it
/// (`smithy_query(query="doc", shape="GetEinvoiceDocument")`: "E-invoices for billing
/// periods that start before January 1, 2024 (UTC) aren't supported, and you receive a
/// ValidationException"), which is the bound the rows below straddle.
const FIRST_SERVED_PERIOD: (i32, i32) = (2024, 1);

/// The model's own bounds for `EinvoiceId` (`smithy_query(query="operation",
/// operation="GetEinvoiceDocument")`: `EinvoiceIdString`, `len 1..255`, `pattern ^\S+$`), so
/// the table covers both published ends of the id's length.
const EINVOICE_ID_MIN_LENGTH: usize = 1;
const EINVOICE_ID_MAX_LENGTH: usize = 255;

/// One invoice to seed, and what a read of its e-invoice then owes.
#[derive(Debug, Clone)]
struct Row {
    case: String,
    /// The id the e-invoice of this invoice was issued under, which a request names.
    einvoice_id: String,
    /// The id the registry keys the invoice under.
    invoice_id: String,
    /// `(year, month)` of the stored billing period, or `None` for an invoice that carries
    /// none.
    billing_period: Option<(i32, i32)>,
    /// Whether the stored summary carries the dated, entity, order and amount members as
    /// well as the account id, so a document is shown to follow the record rather than a
    /// fixed layout.
    detailed: bool,
}

impl Row {
    fn new(
        case: &str,
        einvoice_id: &str,
        invoice_id: &str,
        billing_period: Option<(i32, i32)>,
        detailed: bool,
    ) -> Self {
        Self {
            case: case.to_string(),
            einvoice_id: einvoice_id.to_string(),
            invoice_id: invoice_id.to_string(),
            billing_period,
            detailed,
        }
    }

    /// Whether this row's billing period is one the operation serves an e-invoice for: the
    /// period does not start before [`FIRST_SERVED_PERIOD`]. An invoice carrying no period
    /// states none that starts before it.
    fn served(&self) -> bool {
        match self.billing_period {
            None => true,
            Some((year, month)) => (year, month) >= FIRST_SERVED_PERIOD,
        }
    }

    /// The invoice as the registry holds it, with the e-invoice issued for it.
    fn to_stored(&self) -> StoredInvoice {
        let mut summary = InvoiceSummary {
            account_id: Some(ACCOUNT.to_string()),
            invoice_id: Some(self.invoice_id.clone()),
            ..Default::default()
        };
        if let Some((year, month)) = self.billing_period {
            summary.billing_period = Some(BillingPeriod { month, year });
        }
        if self.detailed {
            summary.issued_date = Some(::aws_smithy_types::DateTime::from_secs(secs(
                "2024-08-03T00:00:00Z",
            )));
            summary.due_date = Some(::aws_smithy_types::DateTime::from_secs(secs(
                "2024-09-02T00:00:00Z",
            )));
            summary.invoice_type = Some("INVOICE".to_string());
            summary.purchase_order_number = Some(PURCHASE_ORDER.to_string());
            summary.entity = Some(Entity {
                invoicing_entity: Some(INVOICING_ENTITY.to_string()),
                billing_entity: Some("AWS".to_string()),
            });
            summary.base_currency_amount = Some(InvoiceCurrencyAmount {
                total_amount: Some(TOTAL_AMOUNT.to_string()),
                currency_code: Some(CURRENCY.to_string()),
                ..Default::default()
            });
        }
        StoredInvoice::new(summary).with_einvoice_id(self.einvoice_id.clone())
    }
}

/// The invoices every test below seeds.
fn rows() -> Vec<Row> {
    let (served_year, served_month) = FIRST_SERVED_PERIOD;
    vec![
        // The published bound itself, and the month below it.
        Row::new(
            "the first billing period the operation serves",
            "EINV-BOUND",
            "INV-BOUND",
            Some((served_year, served_month)),
            true,
        ),
        Row::new(
            "the month before the first period the operation serves",
            "EINV-BELOW-BOUND",
            "INV-BELOW-BOUND",
            Some((served_year - 1, 12)),
            true,
        ),
        // A period well inside the served range, and one well below it.
        Row::new(
            "a period well after the bound",
            "EINV-LATER",
            "INV-LATER",
            Some((2025, 8)),
            true,
        ),
        Row::new(
            "a period years before the bound",
            "EINV-MUCH-EARLIER",
            "INV-MUCH-EARLIER",
            Some((2010, 6)),
            false,
        ),
        // An invoice carrying no billing period at all: it states no period that starts
        // before the bound.
        Row::new(
            "an invoice with no billing period",
            "EINV-NO-PERIOD",
            "INV-NO-PERIOD",
            None,
            true,
        ),
        // A summary holding nothing beyond the account and the invoice id, so the document
        // states nothing for the members the issuer did not state.
        Row::new(
            "a sparse summary",
            "EINV-SPARSE",
            "INV-SPARSE",
            Some((2024, 7)),
            false,
        ),
        // Both published ends of the id's length.
        Row::new(
            "an e-invoice id at the length minimum",
            &"E".repeat(EINVOICE_ID_MIN_LENGTH),
            "INV-MIN-ID",
            Some((2024, 2)),
            false,
        ),
        Row::new(
            "an e-invoice id at the length maximum",
            &"E".repeat(EINVOICE_ID_MAX_LENGTH),
            "INV-MAX-ID",
            Some((2024, 3)),
            true,
        ),
        // Two ids one of which is a prefix of the other, so a read that matched loosely
        // would answer with the other invoice.
        Row::new(
            "an e-invoice id another id extends",
            "EINV-PREFIX",
            "INV-PREFIX",
            Some((2024, 4)),
            true,
        ),
        Row::new(
            "an e-invoice id extending another",
            "EINV-PREFIX-AND-MORE",
            "INV-PREFIX-AND-MORE",
            Some((2024, 5)),
            true,
        ),
    ]
}

/// The epoch second an ISO-8601 instant names, so the dates above read as dates.
fn secs(instant: &str) -> i64 {
    ::chrono::DateTime::parse_from_rfc3339(instant)
        .unwrap_or_else(|error| panic!("case {instant:?}: a valid instant, got {error}"))
        .timestamp()
}

/// A router carrying only this service, over one shared engine — the same assembly the
/// production router performs, minus the other services. The engine comes back so a test
/// can seed the invoice registry the service reads.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signing is the router's concern, not this slice's: drive the operations unsigned.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_invoicing_invoicing::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// Put the table's invoices in the service's registry, keyed by invoice id.
fn seed(engine: &engine::InMemoryEngine, rows: &[Row]) {
    let state = service_com_amazonaws_invoicing_invoicing::state::service_state(engine)
        .expect("the shared engine holds this service's state");
    let mut store = state.lock();
    for row in rows {
        store.invoices.insert(row.invoice_id.clone(), row.to_stored());
    }
}

/// The e-invoice ids the registry holds, so a read can be shown not to change them.
fn held_einvoice_ids(engine: &engine::InMemoryEngine) -> Vec<String> {
    let state = service_com_amazonaws_invoicing_invoicing::state::service_state(engine)
        .expect("the shared engine holds this service's state");
    let store = state.lock();
    store
        .invoices
        .values()
        .filter_map(|invoice| invoice.einvoice_id.clone())
        .collect()
}

/// One `GetEinvoiceDocument` call, returning the HTTP status and the parsed body.
async fn get_einvoice_document(
    router: &MultiServiceRouter,
    einvoice_id: &str,
    document_format: &str,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("x-amz-target", "Invoicing.GetEinvoiceDocument")
        .header("content-type", "application/x-amz-json-1.0")
        .body(bytes::Bytes::from(
            serde_json::to_vec(&json!({
                "EinvoiceId": einvoice_id,
                "DocumentFormat": document_format,
            }))
            .expect("the request body serializes"),
        ))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The error code a body carries.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The explanatory text a body carries.
fn error_text(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The document a successful read returned.
fn document(body: &Value) -> String {
    body.get("Document")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a Document in {body}"))
        .to_string()
}

/// The document as a tree of elements, read with the maintained XML reader — which is also
/// what proves the document is well-formed XML rather than text shaped like it.
fn parsed(case: &str, xml: &str) -> ::service_common::xml_document::Element {
    ::service_common::xml_document::read(xml.as_bytes())
        .unwrap_or_else(|error| panic!("case {case}: expected a well-formed document, got {error}"))
}

/// The text of the element at `path` — each step a LOCAL element name, which is how the
/// reader reports a namespaced document's elements.
fn text_at(root: &::service_common::xml_document::Element, path: &[&str]) -> Option<String> {
    let mut element = root;
    for step in path {
        element = element.child(step)?;
    }
    Some(element.text.clone())
}

/// Every `(element, attribute, value)` triple the document carries, read with the
/// maintained pull parser: the reader above reports element text, and a cXML document
/// states most of what it carries in attributes.
fn attributes(case: &str, xml: &str) -> Vec<(String, String, String)> {
    use ::quick_xml::events::Event;

    let mut reader = ::quick_xml::Reader::from_str(xml);
    let mut found = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(start) | Event::Empty(start)) => {
                let element = String::from_utf8_lossy(start.name().as_ref()).to_string();
                for attribute in start.attributes() {
                    let attribute = attribute.unwrap_or_else(|error| {
                        panic!("case {case}: expected readable attributes, got {error}")
                    });
                    found.push((
                        element.clone(),
                        String::from_utf8_lossy(attribute.key.as_ref()).to_string(),
                        String::from_utf8_lossy(&attribute.value).to_string(),
                    ));
                }
            }
            Ok(_) => {}
            Err(error) => panic!("case {case}: expected a readable document, got {error}"),
        }
    }
    found
}

/// The value of `attribute` on the first `element` of the document.
fn attribute_of(
    found: &[(String, String, String)],
    element: &str,
    attribute: &str,
) -> Option<String> {
    found
        .iter()
        .find(|(name, key, _)| name == element && key == attribute)
        .map(|(_, _, value)| value.clone())
}

/// The names of every party a cXML document states, in document order: each
/// `InvoicePartner`'s contact name.
fn cxml_partner_names(root: &::service_common::xml_document::Element) -> Vec<String> {
    let Some(header) = root
        .child("Request")
        .and_then(|request| request.child("InvoiceDetailRequest"))
        .and_then(|request| request.child("InvoiceDetailRequestHeader"))
    else {
        return Vec::new();
    };
    header
        .each("InvoicePartner")
        .filter_map(|partner| {
            partner
                .child("Contact")
                .and_then(|contact| contact.child("Name"))
                .map(|name| name.text.clone())
        })
        .collect()
}

/// RULE, the served half: for every e-invoice the registry holds whose period the operation
/// serves, a read in each modelled format echoes the id and the format and returns the
/// stored invoice as a well-formed document of that format.
#[tokio::test]
async fn a_read_returns_the_stored_invoice_in_the_requested_format() {
    let (router, engine) = emulator();
    let rows = rows();
    seed(&engine, &rows);

    for row in rows.iter().filter(|row| row.served()) {
        for format in DOCUMENT_FORMAT_VALUES {
            let case = format!("{} in {format}", row.case);
            let (status, body) = get_einvoice_document(&router, &row.einvoice_id, format).await;
            assert_eq!(
                status, 200,
                "case {case}: expected HTTP 200 for an e-invoice the registry holds, got \
                 {status} {body}"
            );
            assert_eq!(
                body.get("EinvoiceId").and_then(Value::as_str),
                Some(row.einvoice_id.as_str()),
                "case {case}: expected the e-invoice the document was generated for, got {body}"
            );
            assert_eq!(
                body.get("DocumentFormat").and_then(Value::as_str),
                Some(*format),
                "case {case}: expected the format the document was generated in, got {body}"
            );
            let xml = document(&body);
            let root = parsed(&case, &xml);
            let found = attributes(&case, &xml);
            match *format {
                "UBL_2_1" => {
                    assert_eq!(
                        root.name, "Invoice",
                        "case {case}: expected a UBL Invoice document, got {:?}",
                        root.name
                    );
                    assert_eq!(
                        text_at(&root, &["UBLVersionID"]),
                        Some("2.1".to_string()),
                        "case {case}: expected the version of the standard, got {xml}"
                    );
                    assert_eq!(
                        text_at(&root, &["ID"]),
                        Some(row.invoice_id.clone()),
                        "case {case}: expected the stored invoice's own id, got {xml}"
                    );
                    assert_eq!(
                        text_at(&root, &["UUID"]),
                        Some(row.einvoice_id.clone()),
                        "case {case}: expected the e-invoice's own id, got {xml}"
                    );
                    assert_eq!(
                        text_at(
                            &root,
                            &["AccountingCustomerParty", "Party", "PartyIdentification", "ID"]
                        ),
                        Some(ACCOUNT.to_string()),
                        "case {case}: expected the account the invoice is issued to, got {xml}"
                    );
                }
                "CXML_1_2" => {
                    assert_eq!(
                        root.name, "cXML",
                        "case {case}: expected a cXML document, got {:?}",
                        root.name
                    );
                    assert_eq!(
                        attribute_of(&found, "cXML", "payloadID"),
                        Some(row.einvoice_id.clone()),
                        "case {case}: expected the e-invoice's own id as the payload id, got \
                         {xml}"
                    );
                    assert_eq!(
                        attribute_of(&found, "InvoiceDetailRequestHeader", "invoiceID"),
                        Some(row.invoice_id.clone()),
                        "case {case}: expected the stored invoice's own id, got {xml}"
                    );
                    assert!(
                        cxml_partner_names(&root).contains(&ACCOUNT.to_string()),
                        "case {case}: expected the account the invoice is issued to among the \
                         document's partners, got {xml}"
                    );
                }
                other => panic!("case {case}: the table must cover the format {other:?}"),
            }
        }
    }
}

/// RULE, the stored-members half: what a document states is what the invoice HOLDS. The
/// richer rows' stored amount, order number and supplier are in their documents; the sparse
/// rows, which hold none of them, state none.
#[tokio::test]
async fn a_document_states_the_members_the_invoice_holds_and_no_others() {
    let (router, engine) = emulator();
    let rows = rows();
    seed(&engine, &rows);

    for row in rows.iter().filter(|row| row.served()) {
        for format in DOCUMENT_FORMAT_VALUES {
            let case = format!("{} in {format}", row.case);
            let (status, body) = get_einvoice_document(&router, &row.einvoice_id, format).await;
            assert_eq!(status, 200, "case {case}: expected HTTP 200, got {status} {body}");
            let xml = document(&body);
            let root = parsed(&case, &xml);
            let found = attributes(&case, &xml);

            // The total, under each format's own member for it.
            let reported_total = match *format {
                "UBL_2_1" => text_at(&root, &["LegalMonetaryTotal", "PayableAmount"]),
                _ => text_at(
                    &root,
                    &["Request", "InvoiceDetailRequest", "InvoiceDetailSummary", "Total", "Money"],
                ),
            };
            let reported_currency = match *format {
                "UBL_2_1" => attribute_of(&found, "cbc:PayableAmount", "currencyID"),
                _ => attribute_of(&found, "Money", "currency"),
            };
            let reported_order = match *format {
                "UBL_2_1" => text_at(&root, &["OrderReference", "ID"]),
                _ => attribute_of(&found, "OrderReference", "orderID"),
            };
            if row.detailed {
                assert_eq!(
                    reported_total,
                    Some(TOTAL_AMOUNT.to_string()),
                    "case {case}: expected the stored total, got {xml}"
                );
                assert_eq!(
                    reported_currency,
                    Some(CURRENCY.to_string()),
                    "case {case}: expected the stored currency, got {xml}"
                );
                assert_eq!(
                    reported_order,
                    Some(PURCHASE_ORDER.to_string()),
                    "case {case}: expected the stored purchase order number, got {xml}"
                );
                assert!(
                    xml.contains(INVOICING_ENTITY),
                    "case {case}: expected the stored invoicing entity, got {xml}"
                );
            } else {
                assert_eq!(
                    reported_total, None,
                    "case {case}: an invoice holding no amount states none, got {xml}"
                );
                assert_eq!(
                    reported_order, None,
                    "case {case}: an invoice holding no order number states none, got {xml}"
                );
                assert!(
                    !xml.contains(INVOICING_ENTITY),
                    "case {case}: an invoice holding no entity states none, got {xml}"
                );
            }

            // The billing period the invoice holds, where the format carries one.
            if *format == "UBL_2_1" {
                let reported_period = text_at(&root, &["InvoicePeriod", "StartDate"]);
                let expected = row
                    .billing_period
                    .map(|(year, month)| format!("{year:04}-{month:02}-01"));
                assert_eq!(
                    reported_period, expected,
                    "case {case}: expected the stored billing period's first day, got {xml}"
                );
            }
        }
    }
}

/// RULE, the refused halves: an `EinvoiceId` no stored invoice carries is the modelled 404
/// naming the id that was asked about, and an e-invoice whose period starts before the first
/// one the operation serves is the modelled 400.
#[tokio::test]
async fn an_einvoice_the_registry_does_not_serve_is_the_modelled_refusal() {
    let (router, engine) = emulator();
    let rows = rows();
    seed(&engine, &rows);

    // Rows: the forms an id that names no e-invoice takes — one nothing was issued under,
    // the INVOICE id of a stored invoice (an `InvoiceId` is not an `EinvoiceId`), a stored
    // id in another case, and a prefix and an extension of a stored id.
    let missing = [
        "EINV-NOTHING-ISSUED".to_string(),
        "INV-BOUND".to_string(),
        "einv-bound".to_string(),
        "EINV-PREFI".to_string(),
        "EINV-PREFIX-AND-MORE-STILL".to_string(),
    ];
    for einvoice_id in &missing {
        for format in DOCUMENT_FORMAT_VALUES {
            let case = format!("{einvoice_id:?} in {format}");
            let (status, body) = get_einvoice_document(&router, einvoice_id, format).await;
            assert_eq!(
                status, 404,
                "case {case}: expected HTTP 404 for an id no e-invoice was issued under, got \
                 {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case}: expected the modelled 404, got {body}"
            );
            let text = error_text(&body);
            assert!(
                text.contains(einvoice_id),
                "case {case}: the refusal names the e-invoice that was asked about, got {text:?}"
            );
        }
    }

    // And the period half: every row below the first served period is refused, while the row
    // ON that period is served (asserted by the suite above). The sentence names that first
    // period the way the operation's own documentation spells it ("start before January 1,
    // 2024 (UTC)"), built here from the same `(year, month)` the rows straddle.
    let (year, month) = FIRST_SERVED_PERIOD;
    let bound = ::chrono::NaiveDate::from_ymd_opt(year, u32::try_from(month).expect("a month"), 1)
        .expect("the first served period is a date")
        .format("%B %-d, %Y")
        .to_string();
    for row in rows.iter().filter(|row| !row.served()) {
        for format in DOCUMENT_FORMAT_VALUES {
            let case = format!("{} in {format}", row.case);
            let (status, body) = get_einvoice_document(&router, &row.einvoice_id, format).await;
            assert_eq!(
                status, 400,
                "case {case}: expected HTTP 400 for a period before the first served one, got \
                 {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case}: expected the modelled 400, got {body}"
            );
            let text = error_text(&body);
            assert!(
                text.contains(&bound),
                "case {case}: the refusal states the first period the operation serves, got \
                 {text:?}"
            );
        }
    }
}

/// RULE, the read half: the read reports and changes nothing — two reads of one e-invoice
/// return the same document, and the registry holds exactly the e-invoices it held before.
#[tokio::test]
async fn a_read_changes_nothing_a_later_caller_sees() {
    let (router, engine) = emulator();
    let rows = rows();
    seed(&engine, &rows);
    let before = held_einvoice_ids(&engine);

    for row in &rows {
        for format in DOCUMENT_FORMAT_VALUES {
            let case = format!("{} in {format}", row.case);
            let (first_status, first) =
                get_einvoice_document(&router, &row.einvoice_id, format).await;
            let (second_status, second) =
                get_einvoice_document(&router, &row.einvoice_id, format).await;
            assert_eq!(
                (first_status, &first),
                (second_status, &second),
                "case {case}: expected a second read to answer exactly as the first did"
            );
        }
    }

    let after = held_einvoice_ids(&engine);
    assert_eq!(
        after, before,
        "expected the registry to hold the e-invoices it held before the reads, got {after:?}"
    );
}
