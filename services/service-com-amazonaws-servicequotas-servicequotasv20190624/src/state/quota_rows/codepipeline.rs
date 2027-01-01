// SPDX-License-Identifier: CC0-1.0

//! AWS CodePipeline's published default-quota catalog.

use super::*;

/// One CodePipeline quota description for what a STAGE, a PIPELINE or a CONDITION may
/// hold: the service states what is "allowed in" that plane, as a sentence.
///
/// SOURCE: the recorded default-quota listing of `codepipeline`, which words every row
/// counted on one of those planes this way (the parallel-execution ceiling among them)
/// while its ACCOUNT-wide planes are counted "per region in an AWS account". One
/// constructor fills the class so two rows of it cannot drift apart.
fn allowed_in(counted: &str, plane: &str) -> String {
    maximum_number_phrase(&format!("{counted} allowed in a {plane}."))
}

/// [`allowed_in`] for a row AWS publishes with NO closing full stop.
///
/// SOURCE: the recorded default-quota listing of `codepipeline`, which carries the stop on
/// some rows of this class and not on others, so whether a row's sentence ends in one is a
/// published fact of that row rather than of the class.
fn allowed_in_unstopped(counted: &str, plane: &str) -> String {
    maximum_number_phrase(&format!("{counted} allowed in a {plane}"))
}

/// What a plane HOLDS, for a row AWS words without the "allowed" of [`allowed_in`]: the
/// parallel and sequential actions of a stage are published as being IN it.
///
/// SOURCE: the recorded default-quota listing of `codepipeline`, which words those two rows
/// this way and carries no closing stop on either.
fn held_in_unstopped(counted: &str, plane: &str) -> String {
    maximum_number_phrase(&format!("{counted} in a {plane}"))
}

/// The LOWER bound of what a stage or a pipeline may hold, in the same voice as
/// [`allowed_in`].
fn least_allowed_in(counted: &str, plane: &str) -> String {
    the_minimum_number_of(&format!("{counted} allowed in a {plane}."))
}

/// [`least_allowed_in`] for a row AWS publishes with no closing full stop, as
/// [`allowed_in_unstopped`] is to [`allowed_in`].
fn least_allowed_in_unstopped(counted: &str, plane: &str) -> String {
    the_minimum_number_of(&format!("{counted} allowed in a {plane}"))
}

/// One CodePipeline quota description for a LOWER bound: the fewest of something a pipeline
/// or a stage may hold, which the service publishes beside its upper bounds.
fn the_minimum_number_of(counted: &str) -> String {
    format!("The minimum number of {counted}")
}

/// One CodePipeline ACTION TIMEOUT: the span an action of one kind may run for before the
/// service times it out.
///
/// CodePipeline publishes a timeout as a plain COUNT — the recorded listing reports `Unit`
/// `None` on this class, which is why the span's unit is named in the row's own sentence
/// rather than in its `Unit` — so one constructor fills the class and no row of it states a
/// measured unit the service does not publish.
fn action_timeout(code: &str, quota_name: &str, hours: f64, description: &str) -> QuotaRow {
    quota(quota_name, hours).code(code).describe(description)
}

/// AWS CodePipeline's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `codepipeline` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code codepipeline` reports,
/// which is the "Quotas in AWS CodePipeline" page of the AWS CodePipeline User Guide), and
/// the recorded default-quota listing of that code for which `QuotaCode` names which quota,
/// for the `Total …` / `Minimum …` / `Maximum …` wording its rows carry and for each row's
/// unit and adjustability. CodePipeline publishes LOWER bounds beside its upper ones — the
/// fewest stages and actions a pipeline may have — so a row names which bound it is.
///
/// The account's pipeline plane (`L-78D200AD`) is the one row of this catalog the recorded
/// listing publishes as RAISABLE; the rest are published as ceilings that cannot be lifted.
///
/// The recorded listing names the code of the per-stage action ceiling (`L-570F1605`), of
/// the per-stage SEQUENTIAL action ceiling (`L-8DF1BAAD`) and of the CodeBuild action
/// timeout (`L-F7192911`, at the hours it publishes for that action), so those rows are
/// published under those codes; the triggers plane the first displaced is published under the
/// code the second vacated, the pipeline-structure size the third displaced is published
/// under the code it vacated, and the manual-approval timeout `L-8DF1BAAD` displaced is left
/// with no code of its own and is published under no row.
///
/// That listing states the quota published under eight further codes this catalog had bound
/// to other planes: the Amazon S3 DEPLOYMENT action timeout (`L-ABB870A7`), the source
/// artifact an Amazon EBS deployment may take (`L-F2AD11A6`, in megabytes, with the sentence
/// it states for it), the AWS
/// CodeDeploy action timeout (`L-CE1F2EE9`), the JSON object a CloudFormation action's
/// parameter overrides may reach (`L-F8F56C9F`, one KILOBYTE, with the sentence it states for
/// it), the AWS CodeCommit or GitHub
/// source artifact (`L-1E23CE75`, one GIGABYTE, with the sentence it states for it), the image
/// definitions JSON file
/// (`L-DCBA35EE`, a hundred KILOBYTES, with the sentence it states for it), the length of an
/// action configuration KEY (`L-182AE5D8`, at 50) and the length of an action configuration
/// VALUE (`L-6F95DA01`, at 1000). Each is published under its own code with the members
/// that listing states for it, and each published member it does not state is the code's own
/// — a code's sourced adjustability holds whichever plane the row carries. The deploy-action
/// and source-action timeouts, the per-pipeline tag plane, the
/// pipeline-structure size, the action types of a Region, the V2-type pipelines of an account
/// and the conditions of one stage those bindings displaced name no
/// code any source available here states, so they are published under no row rather than
/// under another quota's code. (The EXECUTION-HISTORY span those bindings also displaced is
/// the quota the listing publishes under `L-31A751EC`, below.)
///
/// That listing states four further bindings and two further sentences: the AWS LAMBDA action
/// timeout is the quota published under `L-912817AD` (worded with no commas round its unit,
/// unlike the rest of the class), the AWS CLOUDFORMATION action timeout the quota published
/// under `L-447DD651` (3 DAYS), the span of pipeline EXECUTION HISTORY a caller may look back
/// over the quota published under `L-31A751EC` (12 months, a span published as a plain count)
/// and the INPUT ARTIFACTS of an AWS CloudFormation action the quota published under
/// `L-3ECA8567` (256 MEGABYTES); and the sentences published under `L-182AE5D8` and
/// `L-6F95DA01` count the characters ALLOWED IN an action configuration key and value. The
/// custom-action timeout, the variables of one pipeline, the triggers of one pipeline and the
/// per-stage action ceiling those bindings displaced name no code any source available here
/// states, so they too are published under no row.
///
/// It states three further bindings and two further sentences again: the APPROVAL action
/// timeout is the quota published under `L-A95CB60D` (7 DAYS, with the sentence it states for
/// it), the Amazon S3 SOURCE ARTIFACT size the quota published under `L-9D72EF0D` (7
/// GIGABYTES, with the sentence that words it as the artifacts of a source stage using Amazon
/// S3 artifact buckets) and the AWS CodeDeploy ECS (Blue/Green) action timeout the quota
/// published under `L-87C878A5`; and the sentence published under `L-5AA45A27` is the one of
/// ANY OTHER action's timeout, counted in HOURS, while the row published under `L-3ECA8567`
/// is named for AWS CloudFormation DEPLOYMENTS and its sentence names the Lambda functions
/// those actions deploy. The test-action timeout, the Lambda invoke action timeout, the source
/// revision size and the rules of one condition those bindings displaced name no code any
/// source available here states, so they are published under no row.
///
/// It states one further binding and one further sentence: the ACTION TIMEOUT is the quota
/// published under `L-5AA45A27` (ONE of the hours its sentence counts in, under the name that
/// states the plane it bounds), and the sentence published under `L-87C878A5` words its plane
/// as the days before an AWS CodeDeploy ECS (Blue/Green) ACTION times out rather than before a
/// deployment of it does.
pub(in crate::state) fn codepipeline_quotas() -> Vec<QuotaRow> {
    vec![
        // The ceiling on executions in flight at once, which applies to a pipeline whose
        // execution mode runs them in PARALLEL.
        quota("Active executions per pipeline", 50.0)
            .code("L-0097A9B4")
            .fixed()
            .describe(&allowed_in(
                "active executions",
                "PARALLEL execution mode pipeline",
            )),
        quota("Total actions per pipeline", 1000.0)
            .code("L-1402209C")
            .fixed()
            .describe(&allowed_in_unstopped("actions", "pipeline")),
        // The length of an action configuration KEY, which the recorded listing publishes
        // under THIS code at 50 — a length counted in characters, so the row states no
        // measured unit. The V2-type pipelines of an account this code had carried name no
        // code any source available here states, so they are published under no row (see the
        // catalog header).
        quota("Action configuration key length", 50.0)
            .code("L-182AE5D8")
            .fixed()
            .describe(&maximum_number_phrase(
                "characters allowed in an action configuration key",
            )),
        // The AWS CodeCommit or GitHub SOURCE ARTIFACT a pipeline may take in, which the
        // recorded listing publishes under THIS code, measures in GIGABYTES, publishes at
        // one and words as the artifacts of a SOURCE STAGE that uses either repository. The
        // pipeline-structure size this code had carried
        // names no code any source available here states, so it is published under no row.
        quota("Total AWS CodeCommit or GitHub source artifact size", 1.0)
            .code("L-1E23CE75")
            .unit("Gigabytes")
            .fixed()
            .describe(
                "The maximum size (in GB) of artifacts in a source stage that uses AWS \
                 CodeCommit or GitHub repositories",
            ),
        quota("Total parallel actions per stage", 100.0)
            .code("L-2B3011E2")
            .fixed()
            .describe(&held_in_unstopped("parallel actions", "stage")),
        // The span of pipeline EXECUTION HISTORY a caller may look back over, which the
        // recorded listing publishes under THIS code at 12 — a span published as a plain
        // count, the months being named in the row's own sentence — with the sentence it
        // states for the plane. The triggers of one pipeline this code had carried name no
        // code any source available here states, so they are published under no row (see the
        // catalog header).
        quota("Total period for execution history", 12.0)
            .code("L-31A751EC")
            .fixed()
            .describe(&maximum_number_phrase(
                "previous months for which pipeline execution history information can be \
                 viewed",
            )),
        // The INPUT ARTIFACTS an AWS CloudFormation action may read, which the recorded listing
        // publishes under THIS code at 256 and measures in MEGABYTES, under the name that words
        // the plane as the input artifact size of CloudFormation DEPLOYMENTS and with the
        // sentence it states for it, which names the Lambda functions those actions deploy. The
        // per-stage action ceiling this code had carried names no code any source available
        // here states, so it is published under no row (see the catalog header).
        quota(
            "Total input artifact size for AWS CloudFormation deployments",
            256.0,
        )
        .code("L-3ECA8567")
        .unit("Megabytes")
        .fixed()
        .describe(
            "The maximum size (in MB) of input artifacts for AWS CloudFormation actions when \
             deploying Lambda functions",
        ),
        // The AWS CLOUDFORMATION action timeout, which the recorded listing publishes under
        // THIS code at the DAYS it states for the action, in the same voice as the Amazon S3,
        // AWS CodeDeploy and CodeBuild action timeouts. The variables of one pipeline this
        // code had carried name no code any source available here states, so they are
        // published under no row (see the catalog header).
        action_timeout(
            "L-447DD651",
            "AWS CloudFormation action timeout",
            3.0,
            "The length of time, in days, before an AWS CloudFormation deployment action \
             times out",
        ),
        quota("Total custom actions", 50.0)
            .code("L-519D5A90")
            .describe(&maximum_number_phrase(
                "custom actions per region in an AWS account",
            )),
        quota("Total actions per stage", 100.0)
            .code("L-570F1605")
            .fixed()
            .describe(&allowed_in_unstopped("actions", "stage")),
        // The ACTION TIMEOUT, which the recorded listing publishes under THIS code under the
        // name that states the plane it bounds, at ONE of the hours its sentence counts in.
        // That sentence is the one that listing states for this code — the timeout of ANY
        // OTHER action, counted in HOURS — so the row keeps it. The rules of one condition this
        // code had carried name no code any source available here states, so they are published
        // under no row (see the catalog header).
        action_timeout(
            "L-5AA45A27",
            "Action timeout",
            1.0,
            "The length of time in hours before any other action times out",
        ),
        // The length of an action configuration VALUE, which the recorded listing publishes
        // under THIS code at 1000 — a length counted in characters beside the KEY length
        // published under `L-182AE5D8` above, so the row states no measured unit. The
        // conditions of one stage this code had carried name no code any source available
        // here states, so they are published under no row (see the catalog header).
        quota("Action configuration value length", 1000.0)
            .code("L-6F95DA01")
            .fixed()
            .describe(&maximum_number_phrase(
                "characters allowed in an action configuration value",
            )),
        quota("Total pipelines", 1000.0)
            .code("L-78D200AD")
            .describe("The maximum number of pipelines per AWS Region in an AWS account."),
        // The AWS CodeDeploy ECS (BLUE/GREEN) action timeout, which the recorded listing
        // publishes under THIS code under the name that states the action it belongs to and
        // with the sentence it states for it: the days before that ACTION — not a deployment of
        // it — times out. The source revision size this code had carried names no code any
        // source available here states, so it is published under no row (see the catalog
        // header).
        action_timeout(
            "L-87C878A5",
            "AWS CodeDeploy ECS (Blue/Green) action timeout",
            5.0,
            "The length of time, in days, before an AWS CodeDeploy ECS (Blue/Green) action \
             times out",
        ),
        quota("Total sequential actions per stage", 100.0)
            .code("L-8DF1BAAD")
            .fixed()
            .describe(&held_in_unstopped("sequential actions", "stage")),
        // The AWS LAMBDA action timeout, which the recorded listing publishes under THIS code
        // under the name that states the action it belongs to, with the sentence it states
        // for it — the one row of this class AWS words with no commas round the unit. The
        // custom-action timeout this code had carried names no code any source available here
        // states, so it is published under no row (see the catalog header).
        action_timeout(
            "L-912817AD",
            "AWS Lambda action timeout",
            24.0,
            "The length of time in hours before an AWS Lambda invoke action times out",
        ),
        // The Amazon S3 SOURCE ARTIFACT a pipeline may take in, which the recorded listing
        // publishes under THIS code, measures in GIGABYTES, publishes at seven and words as the
        // artifacts of a SOURCE STAGE that uses Amazon S3 artifact buckets — the same voice as
        // the CodeCommit/GitHub source artifact published under `L-1E23CE75`. The Lambda invoke
        // action timeout this code had carried names no code any source available here states,
        // so it is published under no row (see the catalog header).
        quota("Total Amazon S3 source artifact size", 7.0)
            .code("L-9D72EF0D")
            .unit("Gigabytes")
            .fixed()
            .describe(
                "The maximum size (in GB) of artifacts in a source stage that uses Amazon S3 \
                 artifact buckets",
            ),
        quota("Total stages per pipeline", 50.0)
            .code("L-A0A99E23")
            .fixed()
            .describe(&allowed_in_unstopped("stages", "pipeline")),
        // The APPROVAL action timeout, which the recorded listing publishes under THIS code at
        // seven with the sentence it states for it — a span counted in DAYS, like the
        // CloudFormation and CodeDeploy deployment timeouts published beside it. The test-action
        // timeout this code had carried names no code any source available here states, so it is
        // published under no row (see the catalog header).
        action_timeout(
            "L-A95CB60D",
            "Approval action timeout",
            7.0,
            "The length of time, in days, before an approval action times out",
        )
        .fixed(),
        // The Amazon S3 DEPLOYMENT action timeout, which the recorded listing publishes
        // under THIS code at the minutes it states for the action. Its sentence is the one
        // this service words a NAMED action's timeout with — the sourced `L-F7192911` row
        // below states it for the CodeBuild action — around this action and the unit its own
        // limit is counted in. The deploy-action timeout this code had carried names no code
        // any source available here states, so it is published under no row (see the catalog
        // header).
        action_timeout(
            "L-ABB870A7",
            "Amazon S3 deployment action timeout",
            90.0,
            "The length of time, in minutes, before an Amazon S3 deployment action times out",
        ),
        quota("Minimum actions", 1.0)
            .code("L-C57FFB43")
            .fixed()
            .describe(&least_allowed_in_unstopped("actions", "stage")),
        quota(
            "Total pipelines with change detection set to periodically checking for source \
             changes",
            300.0,
        )
        .code("L-C5885C1C")
        .fixed()
        .describe(&maximum_number_phrase(
            "pipelines per region with change detection set to periodically checking for \
             source changes",
        )),
        quota("Minimum stages per pipeline", 2.0)
            .code("L-C8CB041B")
            .fixed()
            .describe(&least_allowed_in("stages", "pipeline")),
        // The AWS CodeDeploy action timeout, which the recorded listing publishes under THIS
        // code at the days it states for the action, in the same voice as the Amazon S3 and
        // CodeBuild action timeouts. The per-pipeline tag plane this code had carried names
        // no code any source available here states, so it is published under no row (see the
        // catalog header).
        action_timeout(
            "L-CE1F2EE9",
            "AWS CodeDeploy action timeout",
            5.0,
            "The length of time, in days, before an AWS CodeDeploy deployment action times \
             out",
        ),
        // The IMAGE DEFINITIONS JSON file an Amazon ECS deployment action reads, which the
        // recorded listing publishes under THIS code, measures in KILOBYTES, publishes at
        // a hundred and words as the file the pipelines that deploy Amazon ECS containers and
        // images use. The action types of a Region this
        // code had carried name no code any source available here states, so they are
        // published under no row.
        quota("Total image definitions JSON file size", 100.0)
            .code("L-DCBA35EE")
            .unit("Kilobytes")
            .fixed()
            .describe(
                "The maximum size (in KB) of the image definitions file JSON file used in \
                 pipelines that deploy Amazon ECS containers and images",
            ),
        // The source artifact an Amazon EBS deployment may take in, which the recorded
        // listing publishes under THIS code, measures in MEGABYTES — a measured size
        // published with a unit, unlike the revision size this service publishes as a plain
        // count — and words as the artifacts of a SOURCE STAGE of a pipeline that deploys
        // with Amazon EBS. The source-action timeout this code
        // had carried names no code any source available here states, so it is published
        // under no row (see the catalog header).
        quota("Total source artifact size for Amazon EBS deployments", 512.0)
            .code("L-F2AD11A6")
            .unit("Megabytes")
            .fixed()
            .describe(
                "The maximum size (in MB) of artifacts in a source stage for a pipeline \
                 that uses Amazon EBS to deploy applications",
            ),
        // The CodeBuild action timeout: the hours a build or test action run by AWS
        // CodeBuild may take before CodePipeline times it out. The recorded listing
        // publishes it under this code.
        action_timeout(
            "L-F7192911",
            "AWS CodeBuild action timeout",
            36.0,
            "The length of time, in hours, before an AWS CodeBuild build action or test \
             action times out",
        )
        .fixed(),
        // The JSON object a CloudFormation action's parameter overrides may reach, which the
        // recorded listing publishes under THIS code, measures in KILOBYTES, publishes at
        // one and words as the object stored in the action's `ParameterOverrides` property.
        // The execution-history span this code
        // had carried names no code any source available here states, so it is published
        // under no row (see the catalog header).
        quota("Total JSON object size for Parameter Overrides", 1.0)
            .code("L-F8F56C9F")
            .unit("Kilobytes")
            .fixed()
            .describe(
                "The maximum size (in KB) of the JSON object that can be stored in the \
                 ParameterOverrides property",
            ),
        quota("Total webhooks", 300.0)
            .code("L-FE939BB2")
            .describe(&maximum_number_phrase(
                "webhooks per region in an AWS account",
            )),
    ]
}
