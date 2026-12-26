// SPDX-License-Identifier: CC0-1.0

//! AWS Certificate Manager's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name Amazon CloudWatch publishes AWS Certificate Manager's
/// call counts under, which is the `Service` dimension of every metered ACM quota.
const ACM_USAGE_SERVICE: &str = "Certificate Manager";

/// One ACM API REQUEST-RATE quota: `Rate of <api> API requests`, the most requests to
/// that one operation ACM serves per second.
///
/// ACM publishes a rate quota for each of its API operations, and every member of such
/// a row but the operation's own name and the limit is the same across the class: the
/// `QuotaName` names the operation whose requests the rate throttles, the window is one
/// second, the usage metric is that operation's `AWS/Usage` `CallCount`
/// ([`call_count_metric`]) under the service's `AWS/Usage` display name, and the
/// `Description` is the sentence the class is published with ([`api_rate_description`],
/// the one construction of that sentence in this catalog). Those are the quota's
/// PUBLISHED members, so one constructor fills them and two rows of the class cannot
/// drift apart.
///
/// The per-second LIMIT is not a fact of the class: it belongs to the one operation the
/// row is published for, so it is passed per row and a row whose own limit no source
/// available here states is left unpublished rather than filled in from a neighbour's —
/// with the one exception the sub-class rates state ([`ACME_READ_REQUEST_RATE`],
/// [`ACME_WRITE_REQUEST_RATE`], [`ACME_CERTIFICATE_AUTHORITY_REQUEST_RATE`]), where every
/// cited row of a sub-class is published at the SAME rate.
///
/// SOURCE: the recorded default-quota listing of `acm`, which this catalog's
/// `L-DD60D132` and `L-E8DE0414` rows are cited from — the rows that recording matches
/// member for member —
/// for the class's name form, its one-second window, its call-count metric, the sentence
/// above and that row's own rate.
fn acm_api_request_rate(api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(
        format!("Rate of {api_name} API requests"),
        requests_per_second,
    )
    .period(1, "SECOND")
    .metric(call_count_metric(ACM_USAGE_SERVICE, api_name))
    .describe(&api_rate_description(api_name))
}

/// One ACM request-rate quota of an operation served by a CERTIFICATE AUTHORITY of a
/// named kind: `Rate of <api> requests (<ca>)`, the most requests to that one operation
/// an ACME endpoint of that CA kind serves per second.
///
/// ACM publishes a second form of its rate class for the operations an ACME endpoint
/// serves on behalf of a certificate authority: the `QuotaName` and the published
/// sentence both name the CA the endpoint fronts beside the operation, while the rest of
/// the class is what [`acm_api_request_rate`] fills — the one-second window, the
/// operation's `AWS/Usage` `CallCount` and the countable `None` unit. Those are the
/// quota's PUBLISHED members, so one constructor fills them and two rows of the class
/// cannot drift apart.
///
/// `certificate_authority` is the CA kind as the row's own NAME publishes it, letter for
/// letter, because that qualifier is part of the name rather than something derived here:
/// the evidence behind this catalog states it capitalised on one row of the class and in
/// lower case on another, so each row passes its own. The class's SENTENCE names the same
/// CA kind CAPITALISED whichever case the name states it in: the recorded listing states
/// the sentence of both cited rows with it capitalised (`Public CA`) while the name of one
/// of the two publishes the kind in lower case, so the sentence's qualifier is the name's
/// with its first letter raised ([`super::capitalised`]) rather than a second qualifier
/// stated per row.
///
/// SOURCE: the recorded default-quota listing of `acm`, which states this name form and
/// this sentence for the `RevokeCertificate` row of the class (`L-4C8B8B5F`) member for
/// member, beside its one-second window, its call count and its rate, and states the
/// sentence of the `ChangeAccountKey` row (`L-67CE8F15`) with the CA kind capitalised
/// while that row's own name states it in lower case. The rate of the sub-class is
/// [`ACME_CERTIFICATE_AUTHORITY_REQUEST_RATE`].
fn acm_ca_request_rate(
    api_name: &str,
    certificate_authority: &str,
    requests_per_second: f64,
) -> QuotaRow {
    let in_sentence = capitalised(certificate_authority);
    quota(
        format!("Rate of {api_name} requests ({certificate_authority})"),
        requests_per_second,
    )
    .period(1, "SECOND")
    .metric(call_count_metric(ACM_USAGE_SERVICE, api_name))
    .describe(&format!(
        "The maximum number of {api_name} requests per second to an ACME endpoint \
         ({in_sentence})."
    ))
}

/// The `Description` ACM publishes for a row of its THROTTLE class — the row named
/// `Throttle rate limit for <api>` rather than for the rate of an API's requests: the
/// operation the throttle limits, and the per-second, per-account plane its requests are
/// counted on, with the Region worded in lower case after a comma and no closing stop.
///
/// SOURCE: the recorded default-quota listing of `acm`, which states exactly this sentence
/// for the `CreateTimeStamp` row of that class (`L-274E3CDD`). It is a wording of this
/// service's own, not the sentence its `Rate of <api> API requests` class carries
/// ([`super::api_rate_description`]), so a row carries whichever its own name form is
/// published with.
fn acm_throttle_rate_description(api_name: &str) -> String {
    format!(
        "The maximum number of {api_name} requests you can make per second per account, in \
         the current region"
    )
}

/// One ACM ACME-plane COUNT quota: `<counted> per <plane>`, the most resources of that one
/// plane an account or one ACME endpoint may hold.
///
/// It is the shared counted-plane constructor ([`resource_count_plane`]) with the SENTENCE this
/// service words such a row with: the recorded listing states the plane alone (`... per ACME
/// endpoint.`) where the shared class words the account and the Region, so the sentence is the
/// plane's own phrase in the counted form ([`maximum_number_phrase`], closed with a full stop)
/// and every other member — the countable `None` unit, the plane's `AWS/Usage` `ResourceCount`
/// series under the service's display name and the five-minute window those counts are
/// published over — comes from that one constructor.
///
/// `resource` is the series CloudWatch publishes the plane's count under, which is the resource
/// the plane counts rather than the quota's whole name.
///
/// SOURCE: the recorded default-quota listing of `acm`, which states this name form, this
/// sentence, this unit, this five-minute window and this resource-count metric for the
/// domain-validation plane of an ACME endpoint (`L-69D109B1`) member for member, and states the
/// same name form and window for the account's endpoint plane (`L-8E212782`).
fn acme_plane_count(code: &str, counted_plane: &str, resource: &str, resources: f64) -> QuotaRow {
    resource_count_plane(
        code,
        counted_plane,
        resources,
        ACM_USAGE_SERVICE,
        resource,
        counted_plane,
    )
    .describe(&format!("{}.", maximum_number_phrase(counted_plane)))
}

/// The requests per second ACM publishes the rate of an ACME-endpoint READ at.
///
/// SOURCE: the recorded default-quota listing of `acm`, which states this rate for the one
/// read of the class the evidence behind this catalog cites a figure for — the
/// domain-validation listing `L-DD60D132`, the row that recording matches member for
/// member. It is the figure that sub-class is published at rather than one row's own
/// limit, so a read whose own figure that evidence does not state carries it, marked where
/// it is built, and is replaced the moment its own figure can be sourced.
const ACME_READ_REQUEST_RATE: f64 = 30.0;

/// The requests per second ACM publishes the rate of an ACME-endpoint WRITE at — a write
/// of the endpoint itself or of one of its external account bindings.
///
/// SOURCE: the recorded default-quota listing of `acm`, which states this rate for the
/// endpoint update `L-8849A1A8`. It is the figure that sub-class is published at rather
/// than one row's own limit, so a write whose own figure that evidence does not state
/// carries it, marked where it is built, and is replaced the moment its own figure can be
/// sourced. The DOMAIN-VALIDATION create (`L-74BB4A99`) is published at a figure of its
/// own, which is why that row states its rate rather than taking this one.
const ACME_WRITE_REQUEST_RATE: f64 = 20.0;

/// The requests per second ACM publishes the rate of an operation an ACME endpoint serves
/// on behalf of a CERTIFICATE AUTHORITY at.
///
/// SOURCE: the recorded default-quota listing of `acm`, which states this rate for the
/// certificate revocation of that sub-class (`L-4C8B8B5F`). It is the figure the sub-class
/// is published at rather than one row's own limit, so its other row carries it, marked
/// where it is built, and is replaced the moment that row's own figure can be sourced.
const ACME_CERTIFICATE_AUTHORITY_REQUEST_RATE: f64 = 1.0;

/// The requests per second ACM publishes the rate of an ORDER-READING operation an ACME
/// endpoint serves on behalf of a certificate authority at.
///
/// SOURCE: the recorded default-quota listing of `acm`, which states this rate for the order
/// read of that sub-class (`L-E5BD64C4`). The endpoint's order operations are published at a
/// figure of their own rather than at the rate its certificate operations carry
/// ([`ACME_CERTIFICATE_AUTHORITY_REQUEST_RATE`]), so the order LISTING of the same sub-class
/// carries this one, marked where it is built, and is replaced the moment its own figure can
/// be sourced.
const ACME_ORDER_READ_REQUEST_RATE: f64 = 25.0;

/// The requests per second ACM publishes the rate of the ACCOUNT-KEY change of an ACME
/// endpoint at.
///
/// SOURCE: the recorded default-quota listing of `acm`, which states the operation this
/// row's code publishes but a figure other than the one the certificate revocation of the
/// same sub-class is published at ([`ACME_CERTIFICATE_AUTHORITY_REQUEST_RATE`]), so the row
/// carries the rate this service publishes for the WRITES of that endpoint
/// ([`ACME_WRITE_REQUEST_RATE`]) rather than its neighbour's, marked here, and is replaced
/// the moment its own figure can be sourced.
const ACME_ACCOUNT_KEY_REQUEST_RATE: f64 = ACME_WRITE_REQUEST_RATE;

/// The resources ACM publishes the count of an ACME plane at.
///
/// SOURCE: the recorded default-quota listing of `acm`, which states this figure for the one
/// counted plane of this service whose own limit it states — the domain validations of an
/// ACME endpoint (`L-69D109B1`). It is the figure that class is published at rather than one
/// row's own limit, so a counted plane whose own figure that evidence does not state carries
/// it, marked where it is built, and is replaced the moment its own figure can be sourced.
const ACME_PLANE_COUNT: f64 = 1500.0;

/// AWS Certificate Manager's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `acm` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code acm` reports, which is
/// the "Quotas" page of the AWS Certificate Manager User Guide), and the recorded
/// default-quota listing of that code for which `QuotaCode` names which operation's
/// rate and what that rate is.
///
/// Every row is published under the `L-` code AWS mints for it, in code order, and at the
/// rate published under that code: the domain-validation listing (`L-DD60D132`), the
/// endpoint update (`L-8849A1A8`), the domain-validation create (`L-74BB4A99`), the
/// certificate revocation an ACME endpoint serves for a public CA (`L-4C8B8B5F`), the
/// endpoint's NEW-ORDER request for that same CA (`L-201D91CA`), the external-account-binding
/// create (`L-E8DE0414`), the domain-validation DELETE (`L-A1BB525F`), the order READ the
/// endpoint serves for a public CA (`L-E5BD64C4`) and the `CreateTimeStamp` throttle
/// (`L-274E3CDD`, whose own
/// published sentence that evidence states too) are the rows whose own figure the evidence
/// behind this catalog states, and each of the others — the order LISTING of that same
/// sub-class (`L-B54E258B`) with them — carries the figure of its own
/// sub-class, marked where it is built. The account-reading rate (`L-12943EEB`), the
/// endpoint-listing rate (`L-EF1F514F`), the second rate of an operation served for a
/// certificate authority (`L-67CE8F15`), the domain-validation read (`L-A7EF109F`) and the
/// three rates of the endpoint's EXTERNAL
/// ACCOUNT BINDING operations (`L-2F0B3882`, `L-A25FF1B0`, `L-C71B9553`) are rows that
/// evidence states the operation, the one-second window and the call count of, and so are
/// the two rates of the ACME ENDPOINT's own read and delete (`L-08DCE28B`, `L-62A479C6`)
/// and the rate of the endpoint's external-account-binding LISTING (`L-E9F88106`, whose
/// window, call count, sentence and adjustability that evidence states member for member).
/// The certificate-COUNT quotas this catalog used to publish under descriptive stand-in
/// codes (`ACMCertificates`, `ImportedCertificates`) are reported by that recording as
/// surplus entries and it states no AWS code for either quota, so those rows are dropped
/// rather than paired with a code this catalog would be guessing at. Beside the rates, that
/// recording states two COUNTED planes of the service's ACME surface — the domain validations
/// of one endpoint (`L-69D109B1`), member for member, and the endpoints of the account
/// (`L-8E212782`), whose plane and five-minute window it states — so each is published under
/// its own code ([`acme_plane_count`]). The rest of the
/// service's rate codes name no operation this catalog can cite — ACM publishes one rate
/// quota per API operation and the code is the only thing that says which operation a row
/// is for — so they stay in the default-quota-set gap rather than being bound to an
/// operation guessed at here.
pub(in crate::state) fn acm_quotas() -> Vec<QuotaRow> {
    vec![
        // The ACME-endpoint operations' rates, each published under the code AWS mints
        // for that one operation, at the figure its own sub-class is published at: the
        // READS at [`ACME_READ_REQUEST_RATE`], the endpoint and binding WRITES at
        // [`ACME_WRITE_REQUEST_RATE`], and the operations an endpoint serves on behalf of a
        // CERTIFICATE AUTHORITY at [`ACME_CERTIFICATE_AUTHORITY_REQUEST_RATE`]. A row whose
        // own figure the evidence behind this catalog states carries that figure instead.
        //
        // The two rows whose operation is served on behalf of a CERTIFICATE AUTHORITY
        // name that CA in the row's own NAME as the evidence states that name —
        // capitalised on the first, in lower case on the second — while the class's
        // sentence names the same CA kind capitalised on both.
        //
        // The ACME ENDPOINT's own read and the ACCOUNT read, published under the codes the
        // evidence behind this catalog states the operation of, at the rate the reads of
        // that endpoint are published at.
        acm_api_request_rate("DescribeAcmeEndpoint", ACME_READ_REQUEST_RATE).code("L-08DCE28B"),
        acm_api_request_rate("DescribeAcmeAccount", ACME_READ_REQUEST_RATE).code("L-12943EEB"),
        // The ACME endpoint's NEW-ORDER request, served on behalf of a public CA: published
        // under the code the evidence behind this catalog states the operation, the CA kind
        // the row's own name qualifies it with and its own rate of.
        acm_ca_request_rate("NewOrder", "Public CA", 20.0).code("L-201D91CA"),
        // The NONCE request an ACME endpoint serves for a public CA, published under the code
        // the evidence behind this catalog states the operation, the CA kind, the one-second
        // window and its own rate of.
        acm_ca_request_rate("NewNonce", "Public CA", 25.0).code("L-24E5E876"),
        // The TIMESTAMP create, the one rate row of this service the evidence behind this
        // catalog states under a name of the `Throttle rate limit for <api>` form rather
        // than of the class's — published under that name, at the rate, over the window,
        // with the call count, as the hard limit and with the sentence that evidence states
        // for the code, which words the per-second, per-account plane of the throttle rather
        // than the rate class's own ([`acm_throttle_rate_description`]).
        quota("Throttle rate limit for CreateTimeStamp", 1000.0)
            .code("L-274E3CDD")
            .fixed()
            .period(1, "SECOND")
            .metric(call_count_metric(ACM_USAGE_SERVICE, "CreateTimeStamp"))
            .describe(&acm_throttle_rate_description("CreateTimeStamp")),
        // The credential read of an ACME endpoint's EXTERNAL ACCOUNT BINDINGS, published
        // under the code the evidence behind this catalog states the operation, the
        // one-second window, the call count and the sentence of member for member.
        acm_api_request_rate(
            "GetAcmeExternalAccountBindingCredentials",
            ACME_READ_REQUEST_RATE,
        )
        .code("L-2F0B3882"),
        // The certificate REVOCATION an ACME endpoint serves for a public CA, the row of
        // that sub-class whose own rate the evidence states.
        acm_ca_request_rate(
            "RevokeCertificate",
            "Public CA",
            ACME_CERTIFICATE_AUTHORITY_REQUEST_RATE,
        )
        .code("L-4C8B8B5F"),
        acm_api_request_rate("DescribeAcmeExternalAccountBinding", ACME_READ_REQUEST_RATE)
            .code("L-535A8003"),
        // The ACME ENDPOINT's DELETE, published under the code the evidence behind this
        // catalog states the operation of, at the rate that endpoint's writes are published
        // at.
        acm_api_request_rate("DeleteAcmeEndpoint", ACME_WRITE_REQUEST_RATE).code("L-62A479C6"),
        acm_ca_request_rate(
            "ChangeAccountKey",
            "public CA",
            ACME_ACCOUNT_KEY_REQUEST_RATE,
        )
        .code("L-67CE8F15"),
        // The DOMAIN VALIDATIONS of one ACME endpoint, the counted plane of this service
        // whose name, sentence, unit, five-minute window, resource count and own limit the
        // evidence behind this catalog states member for member.
        acme_plane_count(
            "L-69D109B1",
            "ACME domain validations per ACME endpoint",
            "AcmeDomainValidation",
            ACME_PLANE_COUNT,
        ),
        // The DOMAIN-VALIDATION create, published at the rate the evidence behind this
        // catalog states for its own code rather than at the figure the endpoint's other
        // writes carry.
        acm_api_request_rate("CreateAcmeDomainValidation", 5.0).code("L-74BB4A99"),
        // The endpoint UPDATE, the row of the write sub-class whose own rate that evidence
        // states.
        acm_api_request_rate("UpdateAcmeEndpoint", ACME_WRITE_REQUEST_RATE).code("L-8849A1A8"),
        // The ACME ENDPOINTS of the account, published under the code the evidence behind
        // this catalog states the plane and the five-minute window of. It states no figure of
        // its own for the row, so it carries the figure this service publishes its counted
        // ACME planes at ([`ACME_PLANE_COUNT`]) rather than a number chosen here, and is
        // replaced the moment this code's own figure can be sourced.
        acme_plane_count(
            "L-8E212782",
            "ACME endpoints per account",
            "AcmeEndpoint",
            ACME_PLANE_COUNT,
        ),
        // The DOMAIN-VALIDATION delete, published at the rate the evidence behind this
        // catalog states for its own code — the figure that evidence states for the
        // domain-validation create too, rather than the one the endpoint's other writes
        // carry.
        acm_api_request_rate("DeleteAcmeDomainValidation", 5.0).code("L-A1BB525F"),
        // The two WRITE operations of the external-account-binding sub-class, each
        // published under the code the evidence behind this catalog states the operation
        // of, at the rate the endpoint's writes are published at.
        acm_api_request_rate("DeleteAcmeExternalAccountBinding", ACME_WRITE_REQUEST_RATE)
            .code("L-A25FF1B0"),
        acm_api_request_rate("CreateAcmeEndpoint", ACME_WRITE_REQUEST_RATE).code("L-A7230D7D"),
        // The DOMAIN-VALIDATION read, published under the code the evidence behind this
        // catalog states the operation of, at the rate the reads of that endpoint are
        // published at.
        acm_api_request_rate("DescribeAcmeDomainValidation", ACME_READ_REQUEST_RATE)
            .code("L-A7EF109F"),
        // The ORDER LISTING an ACME endpoint serves for a public CA, published under the
        // code the evidence behind this catalog states the operation and the CA kind of. It
        // states no figure of its own for the row, so the row carries the rate that
        // endpoint's ORDER reads are published at ([`ACME_ORDER_READ_REQUEST_RATE`]) rather
        // than the figure its certificate operations carry, and is replaced the moment this
        // code's own figure can be sourced.
        acm_ca_request_rate("ListOrders", "Public CA", ACME_ORDER_READ_REQUEST_RATE)
            .code("L-B54E258B"),
        acm_api_request_rate("RevokeAcmeExternalAccountBinding", ACME_WRITE_REQUEST_RATE)
            .code("L-C71B9553"),
        // The domain-validation LISTING, the row of the read sub-class the recorded
        // listing matches member for member and whose rate the rest of that sub-class is
        // published at.
        acm_api_request_rate("ListAcmeDomainValidations", ACME_READ_REQUEST_RATE)
            .code("L-DD60D132"),
        // The ORDER READ an ACME endpoint serves for a public CA, the row of that sub-class
        // whose name, CA kind, window, call count, sentence, adjustability and own rate the
        // evidence behind this catalog states member for member.
        acm_ca_request_rate("GetOrder", "Public CA", ACME_ORDER_READ_REQUEST_RATE)
            .code("L-E5BD64C4"),
        // The external-account-binding CREATE, the row of the write sub-class whose name,
        // window, call count, sentence, adjustability and own rate the evidence behind this
        // catalog states member for member — the rate that sub-class is published at.
        acm_api_request_rate("CreateAcmeExternalAccountBinding", ACME_WRITE_REQUEST_RATE)
            .code("L-E8DE0414"),
        // The LISTING of an ACME endpoint's external account bindings, the row of the
        // sub-class whose window, call count, sentence and adjustability the evidence
        // behind this catalog states member for member.
        acm_api_request_rate("ListAcmeExternalAccountBindings", ACME_READ_REQUEST_RATE)
            .code("L-E9F88106"),
        acm_api_request_rate("ListAcmeEndpoints", ACME_READ_REQUEST_RATE).code("L-EF1F514F"),
    ]
}
