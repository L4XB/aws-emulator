// SPDX-License-Identifier: CC0-1.0

//! Amazon Textract's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name CloudWatch publishes Amazon Textract's call counts under,
/// which is the `Service` dimension of every metered row of this catalog.
///
/// SOURCE: the recorded default-quota listing of `textract`, which states this dimension
/// value on the rows it states a usage metric for.
const TEXTRACT_USAGE_SERVICE: &str = "Textract";

/// One Amazon Textract API THROTTLE-LIMIT quota: `<api> throttle limit in transactions
/// per second`, the most calls of that one operation the service serves per second.
///
/// Textract publishes a throttle limit for each of its API operations, and every member
/// of such a row but the operation's own name and the limit is the same across the class:
/// the `QuotaName` is the operation's name followed by `throttle limit in transactions
/// per second`, the limit is counted in the countable `None` unit, the window is one
/// second, the usage metric is that operation's `AWS/Usage` `CallCount`
/// ([`call_count_metric`]) under the service's `AWS/Usage` display name, and AWS publishes
/// the row as adjustable. Those are the quota's PUBLISHED members, so one constructor fills
/// them and two rows of the class cannot drift apart.
///
/// The per-second LIMIT is not a fact of the class: it belongs to the one operation the
/// row is published for, so it is passed per row and a row whose own limit no source
/// available here states carries the figure of its own plane
/// ([`TEXTRACT_ANALYSIS_TRANSACTION_RATE`] for a document read,
/// [`TEXTRACT_MANAGEMENT_TRANSACTION_RATE`] for an adapter operation), marked where it is
/// built. So is the `Description`, which this service words around the plane the
/// transactions are counted on ([`textract_async_api_description`],
/// [`textract_sync_api_description`], [`textract_api_description`]), and the adjustability,
/// which this service publishes as a hard limit on the adapter plane.
///
/// SOURCE: the recorded default-quota listing of `textract`, which states this name form,
/// this one-second window, the call count each row is metered by and the limit of each row
/// below.
fn textract_throttle_limit(api_name: &str, transactions_per_second: f64) -> QuotaRow {
    quota(
        format!("{api_name} throttle limit in transactions per second"),
        transactions_per_second,
    )
    .period(1, "SECOND")
    .metric(call_count_metric(TEXTRACT_USAGE_SERVICE, api_name))
}

/// The sentence Amazon Textract publishes for the throttle limit of one API operation: the
/// transactions per second of that operation, the plane it belongs to and the
/// account-and-region plane they are counted on.
///
/// `plane` is the qualifier the row's own plane is published with — `asynchronous` for the
/// jobs a caller starts and collects, `synchronous` for the document reads it waits on, and
/// EMPTY for the adapter operations, whose sentence names the operation with no article and no
/// qualifier before `API`. The three wordings are one fixed text around that qualifier, so
/// they are built here rather than written out per plane and cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `textract`, which states the asynchronous
/// wording for the text-detection start (`L-AE9E2453`) and the lending-analysis read
/// (`L-78993479`), the synchronous wording for the expense analysis (`L-80A81B07`), and the
/// bare wording for the adapter-version create (`L-F94EF855`) and the adapter update
/// (`L-7FCF1C0F`).
fn textract_throttle_description(api_name: &str, plane: &str) -> String {
    let operation = if plane.is_empty() {
        api_name.to_string()
    } else {
        format!("the {api_name} {plane}")
    };
    format!(
        "The maximum number of transactions per second for {operation} API that you can \
         perform in this account in the current region."
    )
}

/// The sentence of one of this service's ASYNCHRONOUS APIs: the jobs a caller starts and
/// collects.
fn textract_async_api_description(api_name: &str) -> String {
    textract_throttle_description(api_name, "asynchronous")
}

/// The sentence of one of this service's SYNCHRONOUS APIs: the document reads a caller waits
/// on.
fn textract_sync_api_description(api_name: &str) -> String {
    textract_throttle_description(api_name, "synchronous")
}

/// The sentence of one of this service's ADAPTER operations, which belong to neither
/// document-reading plane: the operation's name with no qualifier before `API`.
fn textract_api_description(api_name: &str) -> String {
    textract_throttle_description(api_name, "")
}

/// The second sentence Amazon Textract publishes after the throttle sentence of a document
/// plane a caller can have raised: where a caller works out the value it needs.
///
/// SOURCE: the recorded default-quota listing of `textract`, which states it under the
/// asynchronous text-detection start (`L-AE9E2453`), the asynchronous analysis start
/// (`L-5E3A5D59`) and the expense analysis (`L-80A81B07`), and under no other code of this
/// catalog — the adapter planes and the lending-analysis read publish the class's sentence
/// alone — which is why it is added to the rows that publish it ([`with_quota_calculator`])
/// rather than to the class.
const TEXTRACT_QUOTA_CALCULATOR_SENTENCE: &str =
    "You can use Textract Service quota calculator \
     (https://console.aws.amazon.com/textract/home#/quotaCalculator) to estimate the \
     required value of this limit.";

/// One row's throttle sentence followed by the quota-calculator sentence, as Amazon Textract
/// publishes the `Description` of a row it states that guidance for.
fn with_quota_calculator(throttle_sentence: String) -> String {
    format!("{throttle_sentence} {TEXTRACT_QUOTA_CALCULATOR_SENTENCE}")
}

/// The transactions per second Amazon Textract publishes the throttle of one of its ADAPTER
/// operations at.
///
/// SOURCE: the recorded default-quota listing of `textract`, which states this figure for the
/// two rows of that plane whose own limit it states — the adapter-version create
/// (`L-F94EF855`) and the adapter update (`L-7FCF1C0F`) — and publishes both as hard limits.
/// It is the figure that plane is published at rather than one row's own limit, so a row of
/// it whose own figure that evidence does not state carries it, marked where it is built, and
/// is replaced the moment its own figure can be sourced.
const TEXTRACT_MANAGEMENT_TRANSACTION_RATE: f64 = 1.0;

/// The transactions per second Amazon Textract publishes the throttle of a DOCUMENT-ANALYSIS
/// operation at.
///
/// SOURCE: the recorded default-quota listing of `textract`, which states this figure for the
/// two analysis rows whose own limit it states — the asynchronous analysis start
/// (`L-5E3A5D59`) and the lending-analysis read (`L-78993479`). It is the figure that class
/// is published at rather than one row's own limit, so an analysis row whose own figure no
/// source available here states carries it, marked where it is built, and is replaced the
/// moment its own figure can be sourced.
const TEXTRACT_ANALYSIS_TRANSACTION_RATE: f64 = 25.0;

/// Amazon Textract's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `textract` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code textract` reports, which
/// is the "Quotas" page of the Amazon Textract Developer Guide), and the recorded
/// default-quota listing of that code for which `QuotaCode` names which operation's
/// throttle limit, what that limit is and what the row's own sentence states.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// that listing's codes name no operation this catalog can cite — Textract publishes one
/// throttle row per API operation and the code is the only thing that says which operation
/// a row is for — so they are left to the default-quota-set gap rather than bound to an
/// operation guessed at here.
///
/// WHICH SENTENCE A ROW CARRIES is the row's own plane: that listing states the
/// `asynchronous API` wording for the asynchronous starts and reads, the `synchronous API`
/// wording for the document reads a caller waits on, and the bare `API` wording for the
/// adapter operations, so each row takes the one its own plane is published with. The
/// quota-calculator sentence follows the throttle sentence on the three codes that listing
/// states it for, and on no other.
pub(in crate::state) fn textract_quotas() -> Vec<QuotaRow> {
    vec![
        // The asynchronous DOCUMENT-ANALYSIS start, published under the code the recorded
        // listing states the operation, the one-second window, the limit, the call count and
        // the row's own text of — one of this service's asynchronous APIs, so its sentence is
        // the class's with that qualifier in it, followed by the guidance sentence that
        // listing states for this code.
        textract_throttle_limit("StartDocumentAnalysis", TEXTRACT_ANALYSIS_TRANSACTION_RATE)
            .code("L-5E3A5D59")
            .describe(&with_quota_calculator(textract_async_api_description(
                "StartDocumentAnalysis",
            ))),
        // The LENDING-ANALYSIS read, published under the code the recorded listing states
        // the operation, the limit, the call count and the row's own sentence of — one of
        // this service's asynchronous APIs, and one it states the class's sentence ALONE for.
        textract_throttle_limit("GetLendingAnalysis", TEXTRACT_ANALYSIS_TRANSACTION_RATE)
            .code("L-78993479")
            .describe(&textract_async_api_description("GetLendingAnalysis")),
        // The ADAPTER update, published under the code the recorded listing states the
        // operation, the one-second window, the limit, the call count, the hard limit and the
        // bare `API` sentence of, member for member.
        textract_throttle_limit("UpdateAdapter", TEXTRACT_MANAGEMENT_TRANSACTION_RATE)
            .code("L-7FCF1C0F")
            .fixed()
            .describe(&textract_api_description("UpdateAdapter")),
        // The EXPENSE analysis, published under the code, at the limit and with the text that
        // listing states for it: the sentence of this service's SYNCHRONOUS plane followed by
        // the guidance sentence, and a figure of its own rather than the one the rest of that
        // plane carries.
        textract_throttle_limit("AnalyzeExpense", 5.0)
            .code("L-80A81B07")
            .describe(&with_quota_calculator(textract_sync_api_description(
                "AnalyzeExpense",
            ))),
        // The asynchronous TEXT-DETECTION start, published under the code that listing
        // states the operation, the one-second window, the limit, the call count and the
        // row's own text of — the class's sentence followed by the guidance sentence.
        textract_throttle_limit("StartDocumentTextDetection", 50.0)
            .code("L-AE9E2453")
            .describe(&with_quota_calculator(textract_async_api_description(
                "StartDocumentTextDetection",
            ))),
        // The ADAPTER-VERSION create, published under the code that listing states the
        // operation, the one-second window, the limit, the call count, the hard limit and
        // the row's own sentence of — the bare `API` sentence of this service's adapter
        // plane, which names the operation without a plane qualifier
        // ([`textract_api_description`]).
        textract_throttle_limit("CreateAdapterVersion", TEXTRACT_MANAGEMENT_TRANSACTION_RATE)
            .code("L-F94EF855")
            .fixed()
            .describe(&textract_api_description("CreateAdapterVersion")),
    ]
}
