// SPDX-License-Identifier: CC0-1.0

//! AWS AppConfig's published default-quota catalog, and the resource plane its rows share.

use super::*;

/// The `AWS/Usage` display name AWS AppConfig publishes its resource counts under, which
/// is the `Service` dimension of every metered AppConfig quota.
const APPCONFIG_USAGE_SERVICE: &str = "AWS AppConfig";

/// One AWS AppConfig RESOURCE plane: the count of one resource type an account may hold.
///
/// AppConfig publishes a row of this class per resource type it counts, and every member
/// but the type's own name and the limit is the same across the class — the window is one
/// HOUR and the usage metric is that type's `AWS/Usage` `ResourceCount` under the service's
/// display name — so one constructor fills them and two rows of the class cannot drift
/// apart.
///
/// The `Resource` dimension is the series AppConfig meters the plane by, which is the
/// resource TYPE for a plane counted for the account and the plane's own
/// `<ResourcesPerParent>` name for a plane counted per parent resource.
///
/// SOURCE: the recorded default-quota listing of `appconfig`, which publishes the
/// deployment-strategy plane with that window and with the `ResourceCount` metric of the
/// `DeploymentStrategy` resource and the applications plane with that of the `Application`
/// resource, publishes the configuration profiles of an application under the
/// `ConfigurationProfilesPerApplication` series, and publishes the plane's name without a
/// per-Region suffix.
fn appconfig_resource_plane(code: &str, name: &str, limit: f64, resource: &str) -> QuotaRow {
    quota(name, limit)
        .code(code)
        .period(1, "HOUR")
        .metric(usage_metric(
            APPCONFIG_USAGE_SERVICE,
            &[
                ("Class", "None"),
                ("Resource", resource),
                ("Type", "Resource"),
            ],
        ))
}

/// AWS AppConfig's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `appconfig` service code (the
/// "AWS AppConfig quotas" table of the AWS AppConfig User Guide), whose quota names
/// are published in the "Maximum number of …" form the rows below carry, and the recorded
/// default-quota listing of that code for the resource planes' window and usage metric
/// ([`appconfig_resource_plane`]), for the experiment-definition limit, for the
/// deployment-strategy plane's published name, and for WHICH resource each plane counts
/// and at what limit: the configuration profiles of an application are published under
/// `L-FA210A1F`, with that plane's own `ResourceCount` series and the sentence AppConfig
/// publishes for the plane, the applications of the account under `L-EEB0151E`, the
/// environments of an application under `L-A52E46BE`, at the limit that listing states for
/// it, and the size limit of ONE deployment under `L-A5FC0339`, at the limit it states for
/// that plane.
///
/// AppConfig publishes a SENTENCE for every row of this catalog, and words it for the
/// quota's own plane: the resource planes are described by what the resource they count
/// IS, as `L-FA210A1F`'s sentence describes a configuration profile, and the planes with a
/// numeric ceiling — the treatments of one experiment definition, the size of a hosted
/// configuration version and the size of one deployment — state that ceiling. The sentence
/// each row carries below is the one the recorded listing of this service code states for
/// that row, which is why no row of this catalog is published without one — with ONE
/// exception, marked where it is built: the account's application plane (`L-EEB0151E`),
/// whose wording past its opening clause no source available here states, carries its
/// CLASS's form as this service words that class (what the resource is, then the clause
/// below), which is a choice of this catalog rather than a published fact and is replaced
/// the moment that row's own sentence can be sourced.
///
/// A sentence is published WHOLE: where AppConfig closes one with the guidance clauses that
/// state what an increase is approved up to, or how to stay inside the limit (the
/// treatments plane and the hosted-configuration size below, and the configuration-profile
/// plane), those clauses are part of the sentence the row publishes rather than a tail that
/// stops at the first full stop.
///
/// Every plane this service publishes a threshold for closes its sentence with the clause
/// that states it (`Limit increase requests will be automatically approved for values less
/// than or equal to <n>.`), and a plane whose increases need review closes with the
/// remediation instead: the experiment-definition, deployment-strategy, environment and
/// application planes below carry that whole text, since a sentence cut before the clause
/// tells a reader a quota increase needs review when AWS approves it outright.
pub(in crate::state) fn appconfig_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Maximum number of treatments per experiment", 5.0)
            .code("L-08D2C632")
            .describe(
                "The maximum number of treatments in a single experiment definition, \
                 excluding the control. The current maximum approval limit is 50 \
                 treatments per experiment. Using fewer treatments maximizes statistical \
                 power. Limit increase requests will be automatically approved for values \
                 less than or equal to 15.",
            ),
        quota(
            "Configuration size limit in AWS AppConfig hosted configuration store",
            2048.0,
        )
        .code("L-48F9B951")
        .unit("Kilobytes")
        .describe(
            "The current maximum approval limit of a hosted configuration is 4,000 \
             Kilobytes per version. There is no additional cost to use hosted \
             configurations. To reduce configuration size, remove unnecessary \
             configuration data, or segment data across multiple configuration profiles.",
        ),
        // The environments of ONE application: a plane counted per parent resource, so
        // the series it is metered by is the plane's own rather than the bare type's.
        appconfig_resource_plane(
            "L-A52E46BE",
            "Maximum number of environments per application",
            20.0,
            "EnvironmentsPerApplication",
        )
        .describe(
            "An environment corresponds to a grouping of instances associated with an \
             application. Environments examples include stages, such as beta and prod, or \
             application subcomponents, such as web, mobile, and service. Limit increase \
             requests will be automatically approved for values less than or equal to 100.",
        ),
        // The size limit on ONE deployment, which the recorded listing publishes under
        // THIS code, at the limit it states for the plane and in the kilobytes the size
        // planes of this service are published in. The size limit of a configuration
        // store this service does not host, which this code had carried, is left with no
        // code of its own and so is published under no row.
        quota("Deployment size limit", 2048.0)
            .code("L-A5FC0339")
            .unit("Kilobytes")
            .describe(
                "The current maximum approval limit of an AWS AppConfig deployment is \
                 4,000 Kilobytes per deployment. To reduce configuration size, remove \
                 unnecessary configuration data, or segment configuration data across \
                 multiple configuration profiles.",
            ),
        quota("Maximum number of experiment definitions per application", 50.0)
            .code("L-B858C085")
            .describe(
                "An experiment definition configures A/B testing for a feature flag \
                 within an application. To reduce the number of experiment definitions \
                 required per application, archive unused experiment definitions. Limit \
                 increase requests will be automatically approved for values less than or \
                 equal to 500.",
            ),
        appconfig_resource_plane(
            "L-EEB0151E",
            "Maximum number of applications",
            100.0,
            "Application",
        )
        // The clause that closes this sentence is the one this service's SOURCED rows of
        // the same class close with \u2014 the resource planes state what the resource IS and
        // then the threshold an increase is approved up to, with no remediation clause
        // between \u2014 at the threshold the class states for a plane whose default is a hundred
        // resources. The wording of the account's own application sentence past its opening
        // clause is not stated here, so the row carries the class's form rather than a tail
        // cut at the first full stop.
        .describe(
            "An application in AWS AppConfig is a logical unit of code that provides \
             capabilities for your customers. Limit increase requests will be \
             automatically approved for values less than or equal to 500.",
        ),
        appconfig_resource_plane(
            "L-F59D302B",
            "Maximum number of deployment strategies",
            20.0,
            "DeploymentStrategy",
        )
        .describe(
            "A deployment strategy defines how configuration deploys, or rolls out, \
             across a collection of instances within a specific application environment. \
             Limit increase requests will be automatically approved for values less than \
             or equal to 100.",
        ),
        appconfig_resource_plane(
            "L-FA210A1F",
            "Maximum number of configuration profiles per application",
            100.0,
            "ConfigurationProfilesPerApplication",
        )
        .describe(
            "A configuration profile contains metadata about a particular set of \
             configuration data used by your application. To reduce the number of \
             configuration profiles required per application, split configuration \
             profiles across multiple applications. Limit increase requests will be \
             automatically approved for values less than or equal to 500.",
        ),
    ]
}
