// SPDX-License-Identifier: CC0-1.0

//! AWS Amplify's published default-quota catalog.

use super::*;

/// The `Description` AWS Amplify publishes for a plane of resources counted on its
/// parent — the resources one app may have, and the subdomains one domain may have.
///
/// SOURCE: the recorded default-quota listing of `amplify`, which carries this sentence
/// for the BRANCH plane of an app with that plane's own published name read as the
/// phrase it counts ("The maximum number of branches per app that you can create in this
/// account in the current Region."). The sentence is fixed text around the row's own
/// `QuotaName`, so every row of the class is described through this one function and two
/// rows of it cannot drift apart. A row whose published name does NOT read as such a
/// phrase — the app planes of the account and the size rows below — carries the sentence
/// that listing states for its own code instead ([`amplify_console_app_description`],
/// [`amplify_size_description`]).
fn amplify_app_plane_description(quota_name: &str) -> String {
    format!(
        "{} that you can create in this account in the current Region.",
        maximum_number_phrase(&quota_name.to_lowercase())
    )
}

/// The `Description` AWS Amplify publishes for the APPS of an account, which its
/// sentences name the console they are created in: `The maximum number of apps that you
/// can create in AWS Amplify Console<window> in this account in the current Region.`
///
/// SOURCE: the recorded default-quota listing of `amplify`, which states this sentence
/// for the APP plane of the account (`L-1BED97F3`, with no window: the apps it may hold
/// at once) and for the hourly app-creation rate (`L-2FC3A2FA`, over ` per hour`). The
/// two differ only in the window, so both are described through this one function and
/// they cannot drift apart.
///
/// `window` is the phrase the row counts over, EMPTY for the plane that counts over none.
fn amplify_console_app_description(window: &str) -> String {
    format!(
        "The maximum number of apps that you can create in AWS Amplify Console{window} in \
         this account in the current Region."
    )
}

/// The `Description` AWS Amplify publishes for a SIZE plane: how large, in gigabytes,
/// the artifact or archive the row counts may be.
///
/// SOURCE: the recorded default-quota listing of `amplify`, which states this sentence
/// for the environment cache artifact (`L-A0FC4951`), for the app cache artifact
/// (`L-EC4C0FC7`), for the build artifact (`L-895E890C`, which closes with a second
/// sentence of its own) and for the manual deploy ZIP (`L-D95E5509`) alike, each around
/// the thing that row sizes. It is fixed text around that subject, so every size row of
/// this catalog is described through this one function and two rows of the class cannot
/// drift apart.
///
/// `subject` is the phrase the row sizes AS PUBLISHED — the rows above state the article
/// they are published with (`the environment cache artifact`, `a manual deploy ZIP file`,
/// `a cache artifact`, `an app build artifact`) — so it is passed per row rather than
/// derived from the row's name here.
fn amplify_size_description(subject: &str) -> String {
    format!("The maximum size (in GB) of {subject}.")
}

/// One AWS Amplify plane counted on its parent: the resources of one kind an app — or a
/// domain — may have.
///
/// Amplify publishes a row of this class per resource a parent holds, with the plane's
/// own name and limit; the class's published members — the countable `None` unit and the
/// sentence above — are the same across it. `Adjustable` is NOT a fact of the class: the
/// evidence behind this catalog publishes the branch plane as fixed and the webhook
/// plane as adjustable, so each row states its own.
fn amplify_app_plane(code: &str, quota_name: &str, value: f64) -> QuotaRow {
    quota(quota_name, value)
        .code(code)
        .describe(&amplify_app_plane_description(quota_name))
}

/// AWS Amplify's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `amplify` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code amplify` reports, which
/// is the "Quotas" table of the AWS Amplify Hosting User Guide), and the recorded
/// default-quota listing of that code for which `QuotaCode` names which plane, its
/// published name, unit, default, adjustability and — for the branch plane — its own
/// published sentence.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The
/// descriptive stand-ins this catalog once published two of these planes under
/// (`AppsPerRegion`, `BranchesPerApp`) are reported by that listing as surplus entries:
/// both planes are published under AWS's own codes below. The further codes that listing
/// carries name no plane this catalog can cite, or state no default for the plane they
/// publish, so they are left to the default-quota-set gap rather than bound to a plane
/// guessed at here.
///
/// The planes that listing does state are published under its codes: the APP plane of the
/// account (`L-1BED97F3`), the CONCURRENT-JOB plane (`L-2A8ABB91`), the SUBDOMAIN plane
/// of a domain (`L-85685B2E`), the build and cache artifact sizes (`L-895E890C`,
/// `L-EC4C0FC7`), the request tokens an app serves per second (`L-CE88B60E`, a quota
/// counted on the APP — so every record of it reports the `RESOURCE` scope and the app's
/// resource type) and the size of a manually deployed ZIP (`L-D95E5509`, published in
/// gigabytes). Each carries the sentence that evidence states for its own code, worded
/// through the class it belongs to so two rows of a class cannot drift apart.
pub(in crate::state) fn amplify_quotas() -> Vec<QuotaRow> {
    vec![
        // The APP plane of the account, RE-KEYED onto AWS's own code: the evidence behind
        // this catalog states the code AWS publishes the plane under, its default, that
        // AWS publishes it as adjustable and its own sentence, which names the console the
        // apps are created in rather than reading the plane off the row's name.
        quota("Apps", 25.0)
            .code("L-1BED97F3")
            .describe(&amplify_console_app_description("")),
        // The jobs one account may run at once: a CONCURRENCY plane, and one the recorded
        // listing states the counted-plane class's sentence for around its own name read
        // as the phrase it counts.
        amplify_app_plane("L-2A8ABB91", "Concurrent jobs", 5.0),
        // How fast apps may be created, which AWS publishes as not adjustable: the app
        // plane of the account counted over an HOUR, so it carries that plane's sentence
        // over its own window.
        quota("Maximum app creations per hour", 25.0)
            .code("L-2FC3A2FA")
            .fixed()
            .describe(&amplify_console_app_description(" per hour")),
        amplify_app_plane("L-4113FC04", "Webhooks per app", 50.0),
        // The SUBDOMAIN plane of a domain: the same counted-plane class as the per-app
        // planes, so it carries that class's sentence around its own name, and AWS
        // publishes it as NOT adjustable.
        amplify_app_plane("L-85685B2E", "Subdomains per domain", 50.0).fixed(),
        // The build artifact one job may produce, published in GIGABYTES and as not
        // adjustable: a size, so it carries the size class's sentence around the artifact
        // it sizes, closed with the second sentence the recorded listing states for this
        // code — which names what becomes of a build artifact.
        quota("Build artifact size", 5.0)
            .code("L-895E890C")
            .unit("Gigabytes")
            .fixed()
            .describe(&format!(
                "{} A build artifact is deployed by AWS Amplify Console after a build.",
                amplify_size_description("an app build artifact")
            )),
        // The build cache one environment may hold, published in GIGABYTES and as not
        // adjustable: a size, so it carries the size class's sentence around the artifact
        // it sizes, as the recorded listing states it for this code.
        quota("Environment cache artifact size", 5.0)
            .code("L-A0FC4951")
            .unit("Gigabytes")
            .fixed()
            .describe(&amplify_size_description("the environment cache artifact")),
        // The branch plane of an app, RE-KEYED onto AWS's own code: the recorded default
        // listing of this service reports the descriptive stand-in this catalog used
        // (`BranchesPerApp`) as a surplus entry and states the code AWS publishes the
        // quota under, that AWS publishes it as NOT adjustable, and its own sentence.
        amplify_app_plane("L-A6716586", "Branches per app", 50.0).fixed(),
        amplify_app_plane("L-AD277529", "Domains per app", 5.0),
        // The request tokens ONE APP serves per second: a quota counted on the app, so
        // every record of it reports the `RESOURCE` scope and the app's resource type,
        // and an increase may be asked for either account-wide or for one app. Its
        // published sentence states the plane it counts and the app it is counted on, and
        // then what Amplify Hosting spends those tokens on, as the evidence behind this
        // catalog states it for this code.
        quota("Request tokens per second", 20_000.0)
            .code("L-CE88B60E")
            .adjustable_at(LEVEL_ALL, "AWS::Amplify::App")
            .counted_per_resource()
            .describe(
                "The maximum number of request tokens per second for an app. Amplify \
                 Hosting allocates tokens to requests based on the amount of resources \
                 (processing time and data transfer) that they consume.",
            ),
        // The manual-deploy archive, published in GIGABYTES like the cache artifact and,
        // like it, as NOT adjustable: a size, so it carries the size class's sentence
        // around the archive it sizes, as the evidence states it for this code.
        quota("Manual deploy ZIP file size", 5.0)
            .code("L-D95E5509")
            .unit("Gigabytes")
            .fixed()
            .describe(&amplify_size_description("a manual deploy ZIP file")),
        // The build cache one app may hold, beside the ENVIRONMENT cache above: the same
        // size class in gigabytes and not adjustable, carrying that class's sentence
        // around the artifact it sizes as the recorded listing states it for this code.
        quota("Cache artifact size", 5.0)
            .code("L-EC4C0FC7")
            .unit("Gigabytes")
            .fixed()
            .describe(&amplify_size_description("a cache artifact")),
    ]
}
