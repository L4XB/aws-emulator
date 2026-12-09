// SPDX-License-Identifier: CC0-1.0

//! The E-INVOICE of an invoice: which invoice an `EinvoiceId` names, which billing periods
//! an e-invoice is served for, and the standard-format document this emulator renders one
//! as.
//!
//! `GetEinvoiceDocument` "returns one of your e-invoices as a document in a standard
//! e-invoicing format … that accept Universal Business Language (UBL) 2.1 or Commerce
//! eXtensible Markup Language (cXML) 1.2" (`smithy_query(query="doc",
//! shape="GetEinvoiceDocument")`), so an e-invoice is the electronic form of an invoice this
//! emulator holds rather than a resource of its own: it is held WITH its invoice
//! ([`StoredInvoice::einvoice_id`]), beside the documents `GetInvoicePDF` hands out
//! addresses for, so there is one copy of an invoice and no e-invoice can exist without the
//! invoice it was issued for.
//!
//! No operation of this service's API issues an invoice or an e-invoice (see the
//! `crate::state` module docs), so what a reader reports is exactly what the registry
//! holds: an `EinvoiceId` no stored invoice carries is the modelled
//! `ResourceNotFoundException` ([`no_such_einvoice`]), which is also the answer the
//! operation documents for an e-invoice that belongs to another account — this emulator
//! holds one account's invoices, so the two are the same registry miss.
//!
//! The document is RENDERED from the stored invoice on each read ([`einvoice_document`])
//! rather than held as text, so what a caller downloads is the invoice the registry holds
//! at that moment and two reads of one e-invoice cannot disagree. Only members the stored
//! invoice carries appear in it: an absent member is one the issuer did not state, so the
//! document states nothing for it rather than a value nothing holds. The XML is written by
//! the maintained writer ([`::quick_xml`]) rather than assembled as text here.

use super::*;
use crate::ops::types::InvoiceCurrencyAmount;

/// The first billing period an e-invoice is served for, as the `(year, month, day)` the
/// operation documents it with (`smithy_query(query="doc", shape="GetEinvoiceDocument")`:
/// "E-invoices for billing periods that start before January 1, 2024 (UTC) aren't
/// supported, and you receive a ValidationException").
const EINVOICE_PERIOD_START: (i32, u32, u32) = (2024, 1, 1);

/// Whether the e-invoice of `summary` is one this operation serves: its billing period
/// does not START before [`EINVOICE_PERIOD_START`].
///
/// The period a `BillingPeriod` names begins on the first day of its month, which is the
/// instant the rule is about. An invoice that carries NO billing period states no period
/// that begins before anything, so it is served: the rule refuses the periods it names,
/// not the invoices that name none.
#[must_use]
pub fn einvoice_period_is_served(summary: &InvoiceSummary) -> bool {
    let Some(period) = summary.billing_period.as_ref() else {
        return true;
    };
    let begins_on = u32::try_from(period.month)
        .ok()
        .and_then(|month| ::chrono::NaiveDate::from_ymd_opt(period.year, month, 1));
    let (year, month, day) = EINVOICE_PERIOD_START;
    match begins_on.zip(::chrono::NaiveDate::from_ymd_opt(year, month, day)) {
        // A month no calendar holds begins before nothing: the boundary walk already held
        // the two members to the ranges the model gives them.
        None => true,
        Some((begins_on, served_from)) => begins_on >= served_from,
    }
}

/// The 400 a read of an e-invoice whose billing period begins before
/// [`EINVOICE_PERIOD_START`] is refused with, worded as the operation documents the rule
/// — the date spelled the way that sentence spells it, from the constant rather than
/// written out here.
#[must_use]
pub fn einvoice_period_not_served() -> ValidationException {
    let (year, month, day) = EINVOICE_PERIOD_START;
    let starts_before = ::chrono::NaiveDate::from_ymd_opt(year, month, day)
        .map(|date| date.format("%B %-d, %Y").to_string())
        .unwrap_or_else(|| format!("{year:04}-{month:02}-{day:02}"));
    ValidationException {
        message: Some(crate::service::validation::bounded_message(format!(
            "E-invoices for billing periods that start before {starts_before} (UTC) aren't \
             supported"
        ))),
        // `invalidInput` is one of the model's `ValidationExceptionReason` values
        // ([`crate::ops::types::VALIDATION_EXCEPTION_REASON_VALUES`]): the request names an
        // e-invoice this operation does not serve a document for.
        reason: Some("invalidInput".to_string()),
        ..Default::default()
    }
}

/// The kind of resource an `EinvoiceId` names, as a refusal about one states it — spelled
/// as this operation's own documentation spells the resource (`smithy_query(query="doc",
/// shape="GetEinvoiceDocument")`: "If the e-invoice doesn't exist or belongs to another
/// account, you receive a ResourceNotFoundException").
const EINVOICE_KIND: &str = "E-invoice";

/// The 404 this reader answers for an `EinvoiceId` no stored invoice carries — which is
/// also the answer the operation documents for an e-invoice of another account.
///
/// Worded from the REQUEST the way the rest of the invoice registry's refusals are
/// ([`no_such_invoice`]), so a client that fans a read out over a list of e-invoice ids can
/// tell WHICH id was rejected, and held to the bound the model gives the member it travels
/// in ([`crate::service::validation::bounded_message`]).
///
/// `resourceName` is left ABSENT: the model types it as an `InvoiceUnitArnString`, whose
/// `@pattern` admits only an ARN (`smithy_query(query="shape",
/// shape="ResourceNotFoundException")`), and an `EinvoiceId` is not one.
#[must_use]
pub fn no_such_einvoice(einvoice_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(crate::service::validation::bounded_message(format!(
            "{EINVOICE_KIND} {einvoice_id} does not exist"
        ))),
        resource_name: None,
    }
}

impl ComAmazonawsInvoicingInvoicingState {
    /// The invoice the e-invoice `einvoice_id` was issued for — its registry key and the
    /// invoice itself — or `None` when no stored invoice carries that e-invoice id.
    ///
    /// The e-invoice is held with its invoice ([`StoredInvoice::einvoice_id`]), so this is a
    /// read of the one invoice registry rather than of a second copy that could disagree
    /// with it.
    #[must_use]
    pub fn einvoice(&self, einvoice_id: &str) -> Option<(&String, &StoredInvoice)> {
        self.invoices
            .iter()
            .find(|(_, invoice)| invoice.einvoice_id.as_deref() == Some(einvoice_id))
    }
}

/// The standard formats an e-invoice document is rendered in: the values
/// `DocumentFormat` admits (`smithy_query(query="shape", shape="DocumentFormat")`).
pub const DOCUMENT_FORMAT_UBL_2_1: &str = "UBL_2_1";
/// See [`DOCUMENT_FORMAT_UBL_2_1`].
pub const DOCUMENT_FORMAT_CXML_1_2: &str = "CXML_1_2";

/// The 500 this reader answers when the document of an e-invoice it holds could not be
/// written ([`einvoice_document`]).
///
/// A read of an e-invoice this emulator holds owes the caller the document, so a document
/// that cannot be produced is a failure of the read rather than a success carrying none:
/// the sentence is the one the model documents `InternalServerException` with ("The
/// processing request failed because of an unknown error, exception, or failure",
/// `smithy_query(query="shape", shape="InternalServerException")`), because nothing about
/// the request explains it.
#[must_use]
pub fn einvoice_document_unrenderable() -> InternalServerException {
    InternalServerException {
        message: Some(
            "The processing request failed because of an unknown error, exception, or failure."
                .to_string(),
        ),
        retry_after_seconds: None,
    }
}

/// The e-invoice `einvoice_id` of the invoice `invoice_id` as an XML document in
/// `document_format`, or `None` when that is not a format this renderer writes — which the
/// boundary's own enum walk already refused, so a handler reaching it answers the modelled
/// refusal rather than a document in a format nobody asked for.
#[must_use]
pub fn einvoice_document(
    document_format: &str,
    einvoice_id: &str,
    invoice_id: &str,
    invoice: &StoredInvoice,
) -> Option<String> {
    let document = match document_format {
        DOCUMENT_FORMAT_UBL_2_1 => ubl_invoice(einvoice_id, invoice_id, invoice),
        DOCUMENT_FORMAT_CXML_1_2 => cxml_invoice_detail(einvoice_id, invoice_id, invoice),
        _ => return None,
    };
    write_document(&document, document_format)
}

/// The note every document this plane renders carries, so nothing reading one takes it for
/// the e-invoice AWS itself issues.
const EMULATOR_NOTE: &str = "Rendered by the AWS Invoicing emulator from the invoice this \
                             account holds. The document the real service issues is AWS's \
                             own and is not reproduced here.";

/// One element of a document this module writes: its name, its attributes in document
/// order, the text it carries directly, and the elements nested inside it.
#[derive(Debug, Default, Clone)]
struct Element {
    name: String,
    attributes: Vec<(String, String)>,
    text: Option<String>,
    children: Vec<Element>,
}

impl Element {
    /// An empty element named `name`.
    fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            ..Default::default()
        }
    }

    /// The same element carrying `text`.
    fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// The same element carrying the attribute `name="value"`.
    fn attribute(mut self, name: &str, value: impl Into<String>) -> Self {
        self.attributes.push((name.to_string(), value.into()));
        self
    }

    /// The same element carrying the attribute only when the invoice holds a value for it,
    /// so an absent member states nothing rather than an empty attribute.
    fn optional_attribute(self, name: &str, value: Option<String>) -> Self {
        match value {
            Some(value) => self.attribute(name, value),
            None => self,
        }
    }

    /// The same element with `child` nested inside it.
    fn child(mut self, child: Element) -> Self {
        self.children.push(child);
        self
    }

    /// The same element with `child` nested inside it when there is one: a member the
    /// stored invoice does not carry is left out of the document entirely.
    fn optional_child(self, child: Option<Element>) -> Self {
        match child {
            Some(child) => self.child(child),
            None => self,
        }
    }

    /// `name` carrying `text`, when the invoice holds that text.
    fn optional(name: &str, text: Option<String>) -> Option<Element> {
        text.map(|text| Element::new(name).text(text))
    }
}

/// The DOCTYPE declaration a format's document carries, if its standard publishes one:
/// cXML documents are validated against the published DTD of their version, while a UBL
/// 2.1 document is schema-validated and carries none.
const CXML_DOCTYPE: &str =
    r#"cXML SYSTEM "http://xml.cxml.org/schemas/cXML/1.2.014/InvoiceDetail.dtd""#;

/// `document` as the XML text of `document_format`: the declaration, the format's DOCTYPE
/// where its standard publishes one, and the element tree.
///
/// `None` only when the writer could not produce the document, which a handler answers as
/// its modelled server error rather than as a success carrying no document.
fn write_document(document: &Element, document_format: &str) -> Option<String> {
    use ::quick_xml::events::{BytesDecl, BytesText, Event};

    let mut writer = ::quick_xml::Writer::new_with_indent(Vec::new(), b' ', 2);
    writer
        .write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))
        .ok()?;
    if document_format == DOCUMENT_FORMAT_CXML_1_2 {
        writer
            .write_event(Event::DocType(BytesText::from_escaped(CXML_DOCTYPE)))
            .ok()?;
    }
    write_element(&mut writer, document)?;
    String::from_utf8(writer.into_inner()).ok()
}

/// One element and everything inside it.
fn write_element(writer: &mut ::quick_xml::Writer<Vec<u8>>, element: &Element) -> Option<()> {
    use ::quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};

    let mut start = BytesStart::new(element.name.as_str());
    for (name, value) in &element.attributes {
        start.push_attribute((name.as_str(), value.as_str()));
    }
    if element.text.is_none() && element.children.is_empty() {
        writer.write_event(Event::Empty(start)).ok()?;
        return Some(());
    }
    writer.write_event(Event::Start(start)).ok()?;
    if let Some(text) = element.text.as_deref() {
        writer.write_event(Event::Text(BytesText::new(text))).ok()?;
    }
    for child in &element.children {
        write_element(writer, child)?;
    }
    writer
        .write_event(Event::End(BytesEnd::new(element.name.as_str())))
        .ok()?;
    Some(())
}

/// The stored instant as a CALENDAR DATE, which is what a UBL date member and a cXML date
/// attribute carry.
fn date_text(instant: &DateTime) -> Option<String> {
    ::chrono::DateTime::from_timestamp(instant.secs(), 0)
        .map(|instant| instant.format("%Y-%m-%d").to_string())
}

/// The stored instant as the ISO-8601 instant a cXML `timestamp` carries.
fn instant_text(instant: &DateTime) -> Option<String> {
    instant
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .ok()
}

/// The first day of a stored billing period, and the last — the period a document states
/// the invoice covers. `None` for a `(year, month)` no calendar holds.
fn billing_period_dates(period: &BillingPeriod) -> Option<(String, String)> {
    let month = u32::try_from(period.month).ok()?;
    let first = ::chrono::NaiveDate::from_ymd_opt(period.year, month, 1)?;
    let last = first
        .checked_add_months(::chrono::Months::new(1))?
        .pred_opt()?;
    Some((
        first.format("%Y-%m-%d").to_string(),
        last.format("%Y-%m-%d").to_string(),
    ))
}

/// The currency and total of a stored amount, each only where the stored amount carries it.
fn amount(stored: &InvoiceCurrencyAmount) -> Option<(Option<String>, String)> {
    Some((stored.currency_code.clone(), stored.total_amount.clone()?))
}

/// The amount a document reports as the invoice's total: the payment currency's where the
/// invoice carries one, otherwise the base currency's — the two the stored summary states
/// the invoice's own total in.
fn reported_total(summary: &InvoiceSummary) -> Option<(Option<String>, String)> {
    summary
        .payment_currency_amount
        .as_ref()
        .and_then(amount)
        .or_else(|| summary.base_currency_amount.as_ref().and_then(amount))
}

/// The e-invoice as an OASIS UBL 2.1 `Invoice` document, built from the stored invoice.
///
/// The namespaces are UBL 2.1's own, so a system that accepts UBL 2.1 reads the document
/// with the bindings it already has: the document namespace of `Invoice-2` and the
/// `cbc`/`cac` component namespaces its members sit in.
fn ubl_invoice(einvoice_id: &str, invoice_id: &str, invoice: &StoredInvoice) -> Element {
    const INVOICE_NAMESPACE: &str = "urn:oasis:names:specification:ubl:schema:xsd:Invoice-2";
    const BASIC_NAMESPACE: &str =
        "urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2";
    const AGGREGATE_NAMESPACE: &str =
        "urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2";
    /// The version of the standard the document is written to, which `cbc:UBLVersionID`
    /// states.
    const UBL_VERSION: &str = "2.1";

    let summary = &invoice.summary;
    let mut document = Element::new("Invoice")
        .attribute("xmlns", INVOICE_NAMESPACE)
        .attribute("xmlns:cbc", BASIC_NAMESPACE)
        .attribute("xmlns:cac", AGGREGATE_NAMESPACE)
        .child(Element::new("cbc:UBLVersionID").text(UBL_VERSION))
        // "Your unique invoice ID" is the invoice's own identifier; the e-invoice's id is
        // the identifier of this DOCUMENT, which is what `cbc:UUID` carries.
        .child(Element::new("cbc:ID").text(invoice_id))
        .child(Element::new("cbc:UUID").text(einvoice_id))
        .optional_child(Element::optional(
            "cbc:IssueDate",
            summary.issued_date.as_ref().and_then(date_text),
        ))
        .optional_child(Element::optional(
            "cbc:DueDate",
            summary.due_date.as_ref().and_then(date_text),
        ))
        .optional_child(Element::optional(
            "cbc:InvoiceTypeCode",
            summary.invoice_type.clone(),
        ))
        .child(Element::new("cbc:Note").text(EMULATOR_NOTE));
    if let Some((currency, _)) = reported_total(summary) {
        document = document.optional_child(Element::optional(
            "cbc:DocumentCurrencyCode",
            currency,
        ));
    }
    if let Some((first, last)) = summary
        .billing_period
        .as_ref()
        .and_then(billing_period_dates)
    {
        document = document.child(
            Element::new("cac:InvoicePeriod")
                .child(Element::new("cbc:StartDate").text(first))
                .child(Element::new("cbc:EndDate").text(last)),
        );
    }
    if let Some(entity) = summary
        .entity
        .as_ref()
        .and_then(|entity| entity.invoicing_entity.clone())
    {
        document = document.child(
            Element::new("cac:AccountingSupplierParty").child(
                Element::new("cac:Party").child(
                    Element::new("cac:PartyName").child(Element::new("cbc:Name").text(entity)),
                ),
            ),
        );
    }
    if let Some(account_id) = summary.account_id.clone() {
        document = document.child(
            Element::new("cac:AccountingCustomerParty").child(
                Element::new("cac:Party").child(
                    Element::new("cac:PartyIdentification")
                        .child(Element::new("cbc:ID").text(account_id)),
                ),
            ),
        );
    }
    if let Some(order) = summary.purchase_order_number.clone() {
        document = document
            .child(Element::new("cac:OrderReference").child(Element::new("cbc:ID").text(order)));
    }
    if let Some((currency, total)) = reported_total(summary) {
        document = document.child(Element::new("cac:LegalMonetaryTotal").child(
            Element::new("cbc:PayableAmount")
                .optional_attribute("currencyID", currency)
                .text(total),
        ));
    }
    document
}

/// The e-invoice as a cXML 1.2 `InvoiceDetailRequest` document, built from the stored
/// invoice.
///
/// `payloadID` is the e-invoice's own id and `timestamp` the invoice's issued date, both
/// stored: a document two reads of one e-invoice produce is the same document, which a
/// value drawn per call would not be.
fn cxml_invoice_detail(einvoice_id: &str, invoice_id: &str, invoice: &StoredInvoice) -> Element {
    /// The version of the standard the document is written to, which the `version`
    /// attribute states and the DOCTYPE above names.
    const CXML_VERSION: &str = "1.2.014";
    /// The language a cXML document states its prose in.
    const CXML_LANGUAGE: &str = "en-US";

    let summary = &invoice.summary;
    let issued = summary.issued_date.as_ref();
    let mut header = Element::new("InvoiceDetailRequestHeader")
        .attribute("invoiceID", invoice_id)
        .optional_attribute("invoiceDate", issued.and_then(instant_text))
        // "new" and "standard": a cXML invoice that is neither a correction nor a
        // credit memo of an earlier one.
        .attribute("operation", "new")
        .attribute("purpose", "standard")
        .child(Element::new("InvoiceDetailHeaderIndicator"))
        .child(Element::new("InvoiceDetailLineIndicator"));
    if let Some(entity) = summary
        .entity
        .as_ref()
        .and_then(|entity| entity.invoicing_entity.clone())
    {
        // The party the invoice is to be paid to, which is the entity that issued it.
        header = header.child(
            Element::new("InvoicePartner").child(
                Element::new("Contact")
                    .attribute("role", "remitTo")
                    .child(
                        Element::new("Name")
                            .attribute("xml:lang", CXML_LANGUAGE)
                            .text(entity),
                    ),
            ),
        );
    }
    if let Some(account_id) = summary.account_id.clone() {
        header = header.child(
            Element::new("InvoicePartner").child(
                Element::new("Contact")
                    .attribute("role", "billTo")
                    .child(
                        Element::new("Name")
                            .attribute("xml:lang", CXML_LANGUAGE)
                            .text(account_id),
                    ),
            ),
        );
    }
    if let Some(order) = summary.purchase_order_number.clone() {
        header = header.child(
            Element::new("InvoiceDetailOrderInfo").child(
                Element::new("OrderReference").attribute("orderID", order).child(
                    Element::new("DocumentReference").attribute("payloadID", einvoice_id),
                ),
            ),
        );
    }
    header = header.child(
        Element::new("Extrinsic")
            .attribute("name", "EmulatorNote")
            .text(EMULATOR_NOTE),
    );
    let mut request = Element::new("InvoiceDetailRequest").child(header);
    if let Some((currency, total)) = reported_total(summary) {
        let money = |amount: &str| {
            Element::new("Money")
                .optional_attribute("currency", currency.clone())
                .text(amount)
        };
        request = request.child(
            Element::new("InvoiceDetailSummary")
                .child(Element::new("SubtotalAmount").child(money(&total)))
                .child(Element::new("Total").child(money(&total))),
        );
    }
    Element::new("cXML")
        .attribute("payloadID", einvoice_id)
        .optional_attribute("timestamp", issued.and_then(instant_text))
        .attribute("version", CXML_VERSION)
        .attribute("xml:lang", CXML_LANGUAGE)
        .child(Element::new("Request").child(request))
}
