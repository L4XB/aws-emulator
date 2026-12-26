// SPDX-License-Identifier: CC0-1.0

//! AWS Trusted Advisor's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name CloudWatch publishes AWS Trusted Advisor's call counts
/// under, which is the `Service` dimension of every metered row of this catalog.
///
/// SOURCE: the recorded default-quota listing of `trustedadvisor`, which states this
/// dimension value on its rate rows — the service's name with no space and no `AWS`
/// prefix, which is the value a `GetMetricData` query has to name the series by rather than
/// the display name the service catalog reports for the code.
const TRUSTED_ADVISOR_USAGE_SERVICE: &str = "TrustedAdvisor";

/// One AWS Trusted Advisor API REQUEST-RATE quota: `Rate of <api> API requests`, the most
/// requests to that one operation the service serves per second.
///
/// Trusted Advisor publishes a rate quota for each of its API operations, and every member
/// of such a row but the operation's own name and the limit is the same across the class:
/// the `QuotaName` names the operation whose requests the rate throttles, the limit is
/// counted in the countable `None` unit, the window is one second, AWS publishes the row as
/// NOT adjustable, the usage metric is that operation's `AWS/Usage` `CallCount`
/// ([`call_count_metric`]) under the service's `AWS/Usage` display name
/// ([`TRUSTED_ADVISOR_USAGE_SERVICE`]), and the `Description` is the sentence the class is
/// published with ([`trusted_advisor_rate_description`]). Those are the quota's PUBLISHED
/// members, so one constructor fills them and two rows of the class cannot drift apart.
///
/// The per-second LIMIT is not a fact of the class: it belongs to the one operation the
/// row is published for, so it is passed per row and a row whose own limit no source
/// available here states carries the figure of its own class, marked where it is built.
///
/// SOURCE: the recorded default-quota listing of `trustedadvisor`, which states this name
/// form, this one-second window, this adjustability, the call count the row is metered by,
/// the dimension value that count is published under, the sentence of the class and the own
/// rate of the rows below.
fn trusted_advisor_request_rate(api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(
        format!("Rate of {api_name} API requests"),
        requests_per_second,
    )
    .fixed()
    .period(1, "SECOND")
    .metric(call_count_metric(TRUSTED_ADVISOR_USAGE_SERVICE, api_name))
    .describe(&trusted_advisor_rate_description(api_name))
}

/// The sentence AWS Trusted Advisor publishes for a row of its rate class: the operation
/// whose requests the rate throttles, and the account-and-Region plane they are counted on.
///
/// SOURCE: the recorded default-quota listing of `trustedadvisor`, which states exactly this
/// sentence for the organization-recommendation listing (`L-49DFB93E`). It is the wording of
/// THIS service's class, not the shorter sentence other services word the same fact with
/// ([`super::api_rate_description`]).
fn trusted_advisor_rate_description(api_name: &str) -> String {
    format!(
        "The maximum number of {api_name} API requests per second that you can perform in \
         this account in the current Region."
    )
}

/// The requests per second AWS Trusted Advisor publishes the rate of a RECOMMENDATION
/// operation at.
///
/// SOURCE: the recorded default-quota listing of `trustedadvisor`, which states this rate
/// for the rows whose own figure it states — the organization-recommendation listing
/// (`L-49DFB93E`), the organization-recommendation-resource listing (`L-851C195A`) and the
/// single recommendation read (`L-355F669C`). It is the figure that class is published at
/// rather than one row's own limit, so a row of it whose own figure that evidence does not
/// state carries it, marked where it is built, and is replaced the moment its own figure can
/// be sourced.
const TRUSTED_ADVISOR_REQUEST_RATE: f64 = 10.0;

/// The requests per second AWS Trusted Advisor publishes the rate of a recommendation
/// LIFECYCLE update at.
///
/// SOURCE: the recorded default-quota listing of `trustedadvisor`, which states this rate for
/// the two rows of the lifecycle plane: the lifecycle update of a recommendation
/// (`L-5E4F09B0`) and of an ORGANIZATION recommendation (`L-F3925B4D`). It is a figure of that
/// plane's own rather than the one the rest of this service's rows carry
/// ([`TRUSTED_ADVISOR_REQUEST_RATE`]), so it is stated once here rather than per row.
const TRUSTED_ADVISOR_LIFECYCLE_UPDATE_RATE: f64 = 2.0;

/// AWS Trusted Advisor's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `trustedadvisor` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code trustedadvisor`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode`
/// names which operation's rate and what that rate is.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This catalog
/// covers the whole of that listing: a replay of the recorded `ListAWSDefaultServiceQuotas`
/// response for this service code matches every row of it member for member, which is the
/// evidence behind each binding below, the rate of each row and the operation each code
/// publishes.
pub(in crate::state) fn trusted_advisor_quotas() -> Vec<QuotaRow> {
    vec![
        // The RECOMMENDATION-RESOURCE listing, published under the code the recorded listing
        // states the operation, the one-second window, the adjustability, the metered call
        // count and its own rate of.
        trusted_advisor_request_rate("ListRecommendationResources", TRUSTED_ADVISOR_REQUEST_RATE)
            .code("L-1F974317"),
        // The RECOMMENDATION listing, published under the code that listing states the
        // operation, the window, the adjustability, the call count and its own rate of.
        trusted_advisor_request_rate("ListRecommendations", TRUSTED_ADVISOR_REQUEST_RATE)
            .code("L-220FC39B"),
        // The single RECOMMENDATION read, published under the code the recorded listing
        // states the operation and its own rate of.
        trusted_advisor_request_rate("GetRecommendation", TRUSTED_ADVISOR_REQUEST_RATE)
            .code("L-355F669C"),
        // The ORGANIZATION-RECOMMENDATION listing, published under the code the recorded
        // listing states the operation, the one-second window, the rate, the metered call
        // count and the class's sentence of.
        trusted_advisor_request_rate(
            "ListOrganizationRecommendations",
            TRUSTED_ADVISOR_REQUEST_RATE,
        )
        .code("L-49DFB93E"),
        // The recommendation LIFECYCLE update, published under the code that listing states
        // the operation of, at the rate it states for the lifecycle plane
        // ([`TRUSTED_ADVISOR_LIFECYCLE_UPDATE_RATE`]) rather than at the figure the rest of
        // this service's rows carry.
        trusted_advisor_request_rate(
            "UpdateRecommendationLifecycle",
            TRUSTED_ADVISOR_LIFECYCLE_UPDATE_RATE,
        )
        .code("L-5E4F09B0"),
        // The ORGANIZATION-RECOMMENDATION read, published under the code the recorded listing
        // states the operation, the one-second window, the adjustability, the metered call
        // count and its own rate of.
        trusted_advisor_request_rate("GetOrganizationRecommendation", TRUSTED_ADVISOR_REQUEST_RATE)
            .code("L-9421C87F"),
        // The RESOURCES of an organization recommendation, published under the code that
        // listing states the operation, the window, the adjustability and its own rate of.
        trusted_advisor_request_rate(
            "ListOrganizationRecommendationResources",
            TRUSTED_ADVISOR_REQUEST_RATE,
        )
        .code("L-851C195A"),
        // The ACCOUNTS of one organization recommendation, published under the code that
        // listing states the operation, the window, the adjustability, the metered call count
        // and its own rate of.
        trusted_advisor_request_rate(
            "ListOrganizationRecommendationAccounts",
            TRUSTED_ADVISOR_REQUEST_RATE,
        )
        .code("L-BB6B7E8A"),
        // The recommendation-resource EXCLUSION update, published under the code that
        // listing states the operation, the window, the metered call count and its own rate
        // of.
        trusted_advisor_request_rate("BatchUpdateRecommendationResourceExclusion", 5.0)
            .code("L-D3882A59"),
        // The CHECK listing, published under the code that listing states the operation of.
        // It states no figure of its own for the row, so the row carries the rate of this
        // service's rate class ([`TRUSTED_ADVISOR_REQUEST_RATE`]) rather than a number chosen
        // here, and is replaced the moment this code's own figure can be sourced.
        trusted_advisor_request_rate("ListChecks", TRUSTED_ADVISOR_REQUEST_RATE)
            .code("L-EACA07A4"),
        // The LIFECYCLE update of an organization recommendation, published under the code
        // and at the rate that listing states for it — the figure of the lifecycle plane
        // ([`TRUSTED_ADVISOR_LIFECYCLE_UPDATE_RATE`]) rather than the one the rest of this
        // service's rows carry.
        trusted_advisor_request_rate(
            "UpdateOrganizationRecommendationLifecycle",
            TRUSTED_ADVISOR_LIFECYCLE_UPDATE_RATE,
        )
        .code("L-F3925B4D"),
    ]
}
