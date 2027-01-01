// SPDX-License-Identifier: CC0-1.0

//! AWS CodeDeploy's published default-quota catalog.

use super::*;

// The `Description` AWS CodeDeploy publishes for a quota that COUNTS something — `Maximum
// number of <what the quota counts>`, with no trailing full stop and no sentence about the
// account around it — is [`super::maximum_number_of`], the form this service shares with the
// other catalog that opens its sentences with the maximum itself.
//
// SOURCE: the recorded default-quota listing of `codedeploy`, which carries exactly this form
// on the rows this catalog can cite it for (the event-notification-trigger and the ECS
// traffic-route listener rows), so every row of the service is described through that one
// function rather than in a voice written per row.

/// The same form for a limit CodeDeploy states as a SHARE of something rather than as a
/// count of it: the traffic a deployment may shift is published as a maximum percentage.
///
/// SOURCE: the recorded default-quota listing of `codedeploy`, which words the
/// traffic-shifting row this way; what a row counts is a published fact of it, so the
/// service's one count voice is not stretched over a percentage.
fn maximum_percentage_of(shared: &str) -> String {
    format!("Maximum percentage of {shared}")
}

/// One CodeDeploy quota of a SPAN: the minutes or hours something may take.
///
/// CodeDeploy publishes a span as a plain COUNT — the recorded listing reports `Unit` `None`
/// on the lifecycle-event start timeout, whose minutes are named by the quota's own text —
/// so the span's unit is named in the row's name and sentence and no row of the class states
/// a measured unit. One constructor fills the class so two spans cannot drift apart.
fn span(code: &str, quota_name: &str, value: f64, counted: &str) -> QuotaRow {
    quota(quota_name, value)
        .code(code)
        .describe(&maximum_number_of(counted))
}

/// AWS CodeDeploy's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `codedeploy` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code codedeploy` reports, which
/// is the "CodeDeploy quotas" page of the AWS CodeDeploy User Guide), and the recorded
/// default-quota listing of that code for which `QuotaCode` names which quota, for the
/// wording its rows carry ([`maximum_number_of`]) and for each row's unit and adjustability.
/// CodeDeploy counts its planes per ACCOUNT, per APPLICATION, per DEPLOYMENT GROUP and per
/// DEPLOYMENT, and publishes time limits beside those counts, so a row names the plane it is
/// counted on.
///
/// The recorded listing names the quota published under twelve codes this catalog had bound to
/// other planes: the account's GitHub connection tokens (`L-B0CB7B38`, with the sentence it
/// states for the plane), the seconds a lifecycle event has to complete in (`L-BB837EF6`, in
/// SECONDS), the hours a blue/green deployment waits before traffic shifts to the replacement
/// instances (`L-B8C6A115`), the size of a tag KEY (`L-696A9A65`, at 128 characters), the size
/// of a tag VALUE (`L-B2AEFF5A`, at 256), the deployment groups one Amazon ECS service may be
/// associated with (`L-0CB3C26F`, at one), the hours the original instances of a blue/green
/// deployment are kept for (`L-A58C473C`, at 48, under the name that states the two events
/// those hours run between), the APPLICATIONS of an account's Region (`L-3F19B6A5`), the hours
/// an EC2/On-Premises IN-PLACE deployment may run for (`L-F0A94AA0`, at 12) and the CONCURRENT
/// DEPLOYMENTS of an account (`L-AB125F0B`). Each is published under its own code with
/// the members that listing states for it, and each published member it does not state is the
/// code's own — a code's sourced adjustability holds whichever plane the row carries.
///
/// The code the GitHub-token plane vacated (`L-DC0E5D95`) carries the plane that binding
/// displaced, the deployments in progress to one instance; the lifecycle-event hooks of a
/// deployment, the deployment groups an on-premises instance may be in, the EC2 tag filters of
/// a deployment group, the applications of an AWS account, the alarms of a deployment group,
/// the revisions kept for an application and the hours a deployment may run
/// the other bindings displaced name no code any source available here states, so they are
/// published under no row rather than under another quota's code.
///
/// That listing states four further bindings and one further sentence: the hours an AWS
/// LAMBDA deployment may run are the quota published under `L-604B54B8` (50, with the
/// sentence that sets that figure out as the traffic-shift window plus an hour for each of
/// two lifecycle hooks), the Amazon EC2 AUTO SCALING GROUPS of one deployment group the quota
/// published under `L-6DACB4EE` (10, with the sentence that names the groups as Amazon EC2
/// ones), the TAGS of one deployment group the quota published under `L-826E27D8` and the
/// CONCURRENT DEPLOYMENTS of an account are published at 1300 under `L-AB125F0B`; and the
/// `Description` published under `L-3F19B6A5` counts the applications associated WITH AN AWS
/// ACCOUNT IN A SINGLE REGION, in this service's other description voice
/// ([`super::maximum_number_phrase`]). The on-premises instances registered in an account, the
/// Amazon ECS services of a deployment group and the AWS Lambda functions of a deployment
/// group those bindings displaced name no code any source available here states, so they too
/// are published under no row.
///
/// It states three further bindings and one further sentence again: the CUSTOM DEPLOYMENT
/// CONFIGURATIONS of an account are the quota published under `L-5AD34096` (50, with the
/// sentence that counts the configurations ASSOCIATED WITH an AWS account), the hours an
/// EC2/On-Premises BLUE/GREEN deployment may run the quota published under `L-DC0E5D95` (109,
/// with the sentence that sets that figure out as the two 48-hour spans beside it plus an hour
/// for each of thirteen lifecycle events) and the ALARMS ASSOCIATED WITH one deployment group
/// the quota published under `L-9F835576` (50, with the sentence that counts them in this
/// service's ARTICLE voice [`super::maximum_number_phrase`]); and the `Description` published
/// under `L-AB125F0B` counts the concurrent deployments associated WITH AN AWS ACCOUNT and
/// states how a deployment to a scaled-up Amazon EC2 instance of an Auto Scaling group is
/// counted. The tags of an on-premises instance, the deployments in progress to a single
/// instance and the target groups of a traffic route during an Amazon ECS deployment those
/// three bindings displaced name no code any source available here states, so they are
/// published under no row.
///
/// It states one further binding: the minutes between the FIRST and the LAST TRAFFIC SHIFT of
/// an AWS Lambda canary or linear deployment are the quota published under `L-86A1A2E1` (2880,
/// the window the AWS Lambda deployment run published under `L-604B54B8` sets out as those
/// minutes plus an hour for each of two lifecycle hooks). The minutes one deployment lifecycle
/// event may run, which that binding displaced, name no code any source available here states,
/// so they are published under no row.
pub(in crate::state) fn codedeploy_quotas() -> Vec<QuotaRow> {
    vec![
        // The deployment groups ONE Amazon ECS SERVICE may be associated with, which the
        // recorded listing publishes under THIS code at one. Its sentence is the one this
        // service words a count with ([`maximum_number_of`]) around the plane its own name
        // names. The applications of an AWS account this code had carried name no code any
        // source available here states, so they are published under no row (see the catalog
        // header).
        quota(
            "Number of deployment groups that can be associated with an Amazon ECS service",
            1.0,
        )
        .code("L-0CB3C26F")
        .fixed()
        .describe(&maximum_number_of(
            "deployment groups that can be associated with an Amazon ECS service",
        )),
        // The batch read of on-premises instances: the API action's own page size, which is
        // what a caller sizes a batch of instance ids against.
        quota(
            "Number of instances that can be passed to the BatchGetOnPremisesInstances API \
             action",
            100.0,
        )
        .code("L-31E782CD")
        .fixed()
        .describe(&maximum_number_of(
            "instances that can be passed to the BatchGetOnPremisesInstances API action",
        )),
        // The APPLICATIONS of an account's Region, which the recorded listing publishes under
        // THIS code under the name that states the plane they are counted on and with the
        // sentence it states for the plane — worded in the catalog's shared `The maximum
        // number of` voice ([`super::maximum_number_phrase`]) and counting the applications
        // associated WITH AN
        // AWS ACCOUNT in a SINGLE REGION. The concurrent
        // deployments of an AWS account this code had carried are published under
        // `L-AB125F0B`.
        quota("Applications associated per account per region", 1000.0)
            .code("L-3F19B6A5")
            .describe(&maximum_number_phrase(
                "applications associated with an AWS account in a single region",
            )),
        quota(
            "Number of instances used by concurrent deployments that are in progress per \
             account",
            1000.0,
        )
        .code("L-464411D9")
        .describe(&maximum_number_of(
            "instances that can be used by concurrent deployments that are in progress and \
             associated with one account",
        )),
        // The CUSTOM DEPLOYMENT CONFIGURATIONS of one account, which the recorded listing
        // publishes under THIS code at 50 with the sentence it states for the plane — this
        // service's one count voice ([`maximum_number_of`]) around the configurations
        // ASSOCIATED WITH an AWS account. The tags an on-premises instance may hold, which this
        // code had carried, name no code any source available here states, so they are
        // published under no row (see the catalog header).
        quota("Custom deployment configurations per account", 50.0)
            .code("L-5AD34096")
            .fixed()
            .describe(&maximum_number_of(
                "custom deployment configurations associated with an AWS account",
            )),
        // The traffic an AWS Lambda deployment may shift at once, which CodeDeploy
        // publishes as a PERCENTAGE of the function's traffic rather than as a count: the
        // whole of it cannot be shifted in one increment, so the limit is 99 percent.
        quota(
            "Traffic that can be shifted in one increment during an AWS Lambda deployment",
            99.0,
        )
        .code("L-5FB5F09F")
        .fixed()
        .describe(&maximum_percentage_of(
            "traffic that can be shifted in one increment during an AWS Lambda deployment",
        )),
        // The hours an AWS LAMBDA deployment may run for, which the recorded listing publishes
        // under THIS code at 50 — a span published as a plain count, like every other span of
        // this service ([`span`]) — with the sentence it states for the plane, which sets the
        // figure out as the traffic-shift window plus an hour for each of the two lifecycle
        // hooks such a deployment may run. The on-premises instances registered in an account
        // this code had carried name no code any source available here states, so they are
        // published under no row (see the catalog header).
        span(
            "L-604B54B8",
            "AWS Lambda deployment run in hours",
            50.0,
            "hours an AWS Lambda deployment can run (48 hours for the maximum time between \
             the first and last traffic shift plus one hour for each of two possible \
             lifecycle hooks)",
        )
        .fixed(),
        // The blue/green termination wait: the minutes such a deployment may wait after a
        // successful deployment before the instances of the original deployment are
        // terminated. The recorded listing publishes it under this code.
        quota(
            "Minutes a blue/green deployment can wait after a successful deployment before \
             terminating instances from the original deployment",
            2800.0,
        )
        .code("L-69184564")
        .fixed()
        .describe(&maximum_number_of(
            "minutes a blue/green deployment can wait after a successful deployment before \
             terminating instances from the original deployment",
        )),
        // The size of a tag KEY, which the recorded listing publishes under THIS code at 128
        // characters, counted the way the deployment-group name length below is counted, so
        // the row states no measured unit. The EC2 tag filters of a deployment group this
        // code had carried name no code any source available here states, so they are
        // published under no row (see the catalog header).
        quota("Size of tag key", 128.0)
            .code("L-696A9A65")
            .fixed()
            .describe(&maximum_number_of("characters in a tag key")),
        // The instances ONE deployment may take in, which CodeDeploy publishes per
        // deployment rather than per deployment group, and publishes as raisable. The
        // Auto-Scaling-groups plane a hand-keyed table had given this code is left with no
        // code of its own and is published under no row.
        quota("Instances count per deployment", 2000.0)
            .code("L-6BCCFC85")
            .describe(&maximum_number_of("instances in a single deployment")),
        // The Amazon EC2 AUTO SCALING GROUPS one deployment group may take in, which the
        // recorded listing publishes under THIS code at 10, with the sentence it states for
        // the plane — which names the groups as Amazon EC2 ones where the quota's own name
        // does not. The Amazon ECS services in a deployment group this code had carried name
        // no code any source available here states, so they are published under no row (see
        // the catalog header).
        quota("Auto Scaling groups in a deployment group", 10.0)
            .code("L-6DACB4EE")
            .describe(&maximum_number_of(
                "Amazon EC2 Auto Scaling groups in a deployment group",
            )),
        // The TAGS one deployment group may hold, which the recorded listing publishes under
        // THIS code at ten, with the sentence it states for the plane. The AWS Lambda
        // functions in a deployment group this code had carried name no code any source
        // available here states, so they are published under no row (see the catalog header).
        quota("Tags in a deployment group", 10.0)
            .code("L-826E27D8")
            .fixed()
            .describe(&maximum_number_of("tags in a deployment group")),
        // The AWS LAMBDA TRAFFIC-SHIFT window: the minutes between the first and the last
        // traffic shift of a canary or linear deployment, which the recorded listing publishes
        // under THIS code at 2880 — the 48 hours the AWS Lambda deployment run published under
        // `L-604B54B8` sets out as that window plus its two lifecycle hooks. The minutes one
        // deployment lifecycle event may run this code had carried name no code any source
        // available here states, so they are published under no row (see the catalog header).
        span(
            "L-86A1A2E1",
            "Minutes between the first and last traffic shift during an AWS Lambda canary or \
             linear deployment",
            2880.0,
            "minutes between the first and last traffic shift during an AWS Lambda canary or \
             linear deployment",
        )
        .fixed(),
        quota("Event notification triggers in a deployment group", 10.0)
            .code("L-877B748B")
            .describe(&maximum_number_of(
                "event notification triggers in a deployment group",
            )),
        // The lifecycle-event start timeout, published as a COUNT like every other span of
        // this service, with the two events the timeout is counted FROM in its sentence.
        quota(
            "Minutes until a deployment fails if a lifecycle event doesn't start",
            5.0,
        )
        .code("L-9231961D")
        .fixed()
        .describe(&maximum_number_of(
            "minutes until a deployment fails if a lifecycle event doesn't start after (1) a \
             deployment is triggered by using the console or the AWS CLI create-deployment \
             command, or (2) the previous lifecycle event is completed.",
        )),
        // The ALARMS one deployment group may have associated with it, which the recorded
        // listing publishes under THIS code at 50 with the sentence it states for the plane —
        // this service's OTHER count voice, the one that opens with the article
        // ([`super::maximum_number_phrase`]), rather than the bare one its spans are published
        // in. The target groups of a traffic route during an Amazon ECS deployment, which
        // this code had carried, name no code any source available here states, so they are
        // published under no row (see the catalog header).
        quota("Associated alarms per deployment group", 50.0)
            .code("L-9F835576")
            .describe(&maximum_number_phrase(
                "alarms associated with a deployment group",
            )),
        // The hours the instances of the original deployment are kept for after a blue/green
        // deployment completes, which the recorded listing publishes under THIS code at 48 —
        // a span published as a plain count, like every other span of this service
        // ([`span`]). The alarms of a deployment group this code had carried name no code any
        // source available here states, so they are published under no row (see the catalog
        // header).
        span(
            "L-A58C473C",
            "Hours between the completion of a deployment and the termination of the \
             original instances during an EC2/On-Premises blue/green deployment",
            48.0,
            "hours between the completion of a deployment and the termination of the \
             original instances during an EC2/On-Premises blue/green deployment",
        )
        .fixed(),
        // The per-deployment-group concurrency ceiling, whose published sentence states
        // what the limit is FOR beside the count itself.
        quota("Concurrent deployments per deployment group", 1.0)
            .code("L-A8B8B32B")
            .fixed()
            .describe(&maximum_number_of(
                "concurrent deployments to a deployment group. This limit prevents \
                 concurrent deployments of the same application to the same deployment \
                 group.",
            )),
        // The CONCURRENT DEPLOYMENTS of one account, which the recorded listing publishes
        // under THIS code at 1300 under the name that counts them per account — the plane the
        // `L-3F19B6A5` binding displaced, at the figure that listing states for this code. The
        // hours a
        // deployment may run, which this code had carried, name no code any source available
        // here states, so they are published under no row (see the catalog header).
        quota("Concurrent deployments per account", 1300.0)
            .code("L-AB125F0B")
            .describe(&maximum_number_of(
                "concurrent deployments associated with an AWS account. Each deployment to a \
                 scaled-up Amazon EC2 instance in an Amazon EC2 Auto Scaling group counts as a \
                 single concurrent deployment for each application that the EC2 instance is \
                 associated with.",
            )),
        // The account's GitHub connection tokens, which the recorded listing publishes under
        // THIS code, at its published default and with the sentence it states for the plane,
        // which counts the tokens of a SINGLE AWS account.
        quota("GitHub connection tokens per account", 25.0)
            .code("L-B0CB7B38")
            .fixed()
            .describe(&maximum_number_of(
                "GitHub connection tokens for a single AWS account",
            )),
        // The size of a tag VALUE, which the recorded listing publishes under THIS code at
        // 256 characters, beside the tag KEY size published under `L-696A9A65` above and
        // counted the same way, so the row states no measured unit. The hours the original
        // instances of a blue/green deployment are kept for, which this code had carried, are
        // published under `L-A58C473C`.
        quota("Size of tag value", 256.0)
            .code("L-B2AEFF5A")
            .fixed()
            .describe(&maximum_number_of("characters in a tag value")),
        // The wait between a revision's deployment and the traffic shift to the replacement
        // instances of an EC2/On-Premises blue/green deployment, which the recorded listing
        // publishes under THIS code in HOURS — a span published as a plain count, like every
        // other span of this service ([`span`]). The lifecycle-event hooks of a deployment
        // this code had carried name no code any source available here states, so they are
        // published under no row (see the catalog header).
        span(
            "L-B8C6A115",
            "Hours between the deployment of a revision and when traffic shifts to the \
             replacement instances during an EC2/On-Premises blue/green deployment",
            48.0,
            "hours between the deployment of a revision and when traffic shifts to the \
             replacement instances during an EC2/On-Premises blue/green deployment",
        )
        .fixed(),
        // The span a deployment lifecycle event has to complete in, which the recorded
        // listing publishes under THIS code and measures in SECONDS — the one span of this
        // service published with a measured unit rather than as a plain count. The
        // deployment groups an on-premises instance may be in, which this code had carried,
        // name no code any source available here states, so they are published under no row
        // (see the catalog header).
        quota(
            "Seconds until a deployment lifecycle event fails if not completed",
            3600.0,
        )
        .code("L-BB837EF6")
        .unit("Seconds")
        .fixed()
        .describe(&maximum_number_of(
            "seconds until a deployment lifecycle event fails if not completed",
        )),
        quota(
            "Number of listeners for a traffic route during an Amazon ECS deployment",
            1.0,
        )
        .code("L-C77AFF36")
        .fixed()
        .describe(&maximum_number_of(
            "listeners for a traffic route during an Amazon ECS deployment",
        )),
        quota("Size of deployment group name", 100.0)
            .code("L-D4ED2A8C")
            .fixed()
            .describe(&maximum_number_of(
                "characters in a deployment group name",
            )),
        quota("Deployment groups associated with a single application", 1000.0)
            .code("L-D9088B77")
            .describe(&maximum_number_of(
                "deployment groups associated with a single application",
            )),
        // The hours an EC2/On-Premises BLUE/GREEN deployment may run for, which the recorded
        // listing publishes under THIS code at 109 — a span published as a plain count, like
        // every other span of this service ([`span`]) — with the sentence it states for the
        // plane, which sets that figure out as the two 48-hour spans published beside it plus
        // an hour for each of the thirteen lifecycle events such a deployment may run. The
        // deployments in progress to a single instance, which this code had carried, name no
        // code any source available here states, so they are published under no row (see the
        // catalog header).
        span(
            "L-DC0E5D95",
            "EC2/On-Premises blue/green deployment run in hours",
            109.0,
            "hours an EC2/On-Premises blue/green deployment can run (48 hours for each of the \
             above two limits plus one hour for each of 13 possible lifecycle events)",
        )
        .fixed(),
        // The hours an EC2/On-Premises IN-PLACE deployment may run for, which the recorded
        // listing publishes under THIS code at 12 — a span published as a plain count, like
        // every other span of this service ([`span`]). The revisions kept for an application
        // this code had carried name no code any source available here states, so they are
        // published under no row (see the catalog header).
        span(
            "L-F0A94AA0",
            "EC2/On-Premises in-place deployment run in hours",
            12.0,
            "hours an EC2/On-Premises in-place deployment can run",
        )
        .fixed(),
    ]
}
