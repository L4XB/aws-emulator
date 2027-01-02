// SPDX-License-Identifier: CC0-1.0

//! Amazon CodeCatalyst's published default-quota catalog.

use super::*;

/// The sentence Amazon CodeCatalyst publishes for a MEASURED plane: the largest size the
/// measured thing may reach, with the unit the size is reported in parenthesised before it.
///
/// `unit` is the unit as the sentence spells it (`KiB`, `MiB`) and `measured` the thing whose
/// size the quota bounds, as the sentence words it. The service publishes both of its
/// measured planes in exactly this form, so one constructor fills the class and two such rows
/// cannot drift apart — the counterpart of [`super::maximum_number_phrase`] for a size rather
/// than a count.
///
/// SOURCE: the recorded default-quota listing of `codecatalyst`, which states this sentence
/// under the workflow-definition file-size code and under the per-commit metadata code, with
/// only the unit and the measured thing differing between them.
fn maximum_size_phrase(unit: &str, measured: &str) -> String {
    format!("The maximum size (in {unit}) of {measured}.")
}

/// The sentence Amazon CodeCatalyst publishes for a FILE whose size it bounds: the largest a
/// single file of the named kind may be, with the unit the size is reported in parenthesised
/// before the file the quota bounds.
///
/// `unit` is the unit as the sentence spells it (`MiB`, `GiB`) and `measured` the file whose
/// size the quota bounds, as the sentence words it, WITHOUT a closing stop: a row published
/// with one closes the phrase itself, because the stop is a fact of the row rather than of the
/// service.
///
/// SOURCE: the recorded default-quota listing of `codecatalyst`, which states this sentence
/// under the package-asset file-size code and under the web-console file-size code, with only
/// the unit and the file differing between them.
fn maximum_file_size_phrase(unit: &str, measured: &str) -> String {
    format!("The maximum file size (in {unit}) for {measured}")
}

/// Amazon CodeCatalyst's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `codecatalyst` service code, which
/// states which quota each `QuotaCode` names and the facts published under it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order: the
/// SSO-group plane of a team (`L-1EE0DDBE`), the team plane (`L-5047C089`) and the
/// package-repository plane (`L-FBB0CB2B`) are published beside the package and
/// membership planes this catalog already carried, each with the limit that listing
/// states for its own code. That listing also states the PROJECT-BLUEPRINT plane
/// (`L-4C7E2CDD`) and the package-asset FILE-SIZE plane (`L-6FC3E6A1`, which it publishes
/// as not adjustable), each at the limit it carries for the code.
///
/// That listing also states the COMMENT plane of a pull request (`L-32F74AB5`) and the
/// input-artifact plane of one workflow action (`L-9C14627A`), each with the limit it
/// publishes under that code, and two planes this catalog published no row for at all: the
/// ASSIGNEES of one issue (`L-3BD88BCE`, at the limit and with the sentence it states for
/// the plane) and the MEMBERS of one project (`L-13707A17`, at the limit and with the
/// sentence it states), both
/// of which it publishes as ADJUSTABLE.
///
/// It states five more planes this catalog published no row for: the WORKFLOW DEFINITION
/// file size (`L-3A718BEC`, in kilobits, at the limit it states), the account's TOTAL PULL
/// REQUESTS per space (`L-401675F7`, at the limit and with the adjustability it states), the
/// SECRETS of a space (`L-54710612`, at the limit and with the adjustability it states), the
/// quality reports of one workflow action
/// (`L-A3E5B517`, at the limit, with the adjustability and with the sentence it states) and
/// the WORKFLOWS of a space (`L-D7D81B65`, at the limit it states).
///
/// It states three further planes this catalog published no row for at all, each published
/// below under the code it names and at the limit it states: the PROJECTS of a space
/// (`L-109E3AB2`, with the adjustability it states for the row), the SLACK CHANNELS of a
/// space (`L-45B15694`) and the METADATA one commit may carry (`L-66F8F842`, measured in the
/// megabits it states the size in).
///
/// It states the SENTENCE published under each of those seven codes too (`L-109E3AB2`,
/// `L-3A718BEC`, `L-401675F7`, `L-45B15694`, `L-54710612`, `L-66F8F842` and `L-D7D81B65`),
/// which is what each row below now publishes; and two planes this catalog published no row
/// for at all, each published below under the code it names, at the limit and with the
/// adjustability it states: the REFERENCES one push may carry (`L-079FC7E0`, as fixed, with
/// the sentence it states under that code) and the source REPOSITORIES of a space
/// (`L-16D06E6F`, as adjustable, with the sentence it states).
///
/// It states four more planes this catalog published no row for at all, each published below
/// under the code it names, at the limit, in the unit and with the sentence it states there,
/// and every one of them as NOT adjustable: the OPEN PULL REQUESTS of one source repository
/// (`L-06773CC7`), the size one file may reach and still be VIEWABLE IN THE WEB CONSOLE
/// (`L-2B1585B9`, in the megabits it reports that size in), the REVIEWERS of one pull request
/// (`L-78EDDBFF`) and the INVITATIONS one email address may be sent in a day (`L-83827088`).
///
/// It states four further planes this catalog published no row for at all, each published
/// below under the code it names and at the limit and adjustability it states there: the
/// SPACES one user may create (`L-ED5AD0F3`, as adjustable, with the sentence it states), the
/// size of one GIT BLOB (`L-2C23F8E7`, in the gigabits it reports that size in, with the
/// sentence it states), the total size of one workflow action's OUTPUT VARIABLES
/// (`L-8DC0AB7E`, in the kilobits it reports that size in, with the sentence it states) and
/// the OUTPUT ARTIFACTS of one workflow action (`L-F1F2445C`, with the sentence it states
/// under that code — the counted phrase of that plane rather than the INPUT-artifact row's
/// text with the direction swapped).
///
/// It states five further planes this catalog published no row for at all, each published
/// below under the code it names: the MEMBERS of a space (`L-C2FE829E`, at the limit and with
/// the adjustability it states — one of the few planes this service publishes as ADJUSTABLE),
/// the COMMENTS of one issue (`L-E32C40D7`), the LABELS of one issue (`L-C026D5A5`, at the
/// limit and with the adjustability it states), the TEST CASES of one test report
/// (`L-28BEA8AE`) and the TOTAL PULL REQUESTS of one project (`L-CD08C7EB`, the per-project
/// half of the pair whose per-SPACE half is published under `L-401675F7`). That listing states
/// no sentence for any of the five, so each carries none, as the codes whose own sentence it
/// states none for do; it states no limit for the last, so that row carries the one this
/// service publishes for the same plane counted per SPACE, which is this catalog's choice
/// rather than a published fact and is marked where the row is built.
///
/// The rest of that listing's codes are left to the default-quota-set gap rather than
/// published under a guessed name or value, the way [`super::access_analyzer_quotas`]
/// leaves the rest of that service's catalog.
///
/// The SENTENCE each row publishes is the one the recorded listing states under that row's
/// own code. For the counted planes it is the plane's own phrase in the
/// `The maximum number of …` form ([`super::maximum_number_phrase`]) — some rows published
/// with a closing stop and some without, which is a fact of the row rather than of the
/// service — and for the FILE-SIZE planes it is a `The maximum file size …` phrase
/// ([`maximum_file_size_phrase`]) that names the unit the size is measured in, which is why
/// the package-asset row's `Unit` stays the catalog's `None` while the web-console row reports
/// the unit that listing states for it. A row whose own sentence that listing states none for
/// carries no sentence rather than one worded here: the same form around another row's own
/// phrase is not what this service publishes for it, and the replay rejected it for the rest.
///
/// Every COUNTED row this service publishes is published as NOT adjustable EXCEPT the planes
/// the recorded listing states adjustability for the other way round (`L-109E3AB2`,
/// `L-13707A17`, `L-16D06E6F`, `L-3BD88BCE`, `L-401675F7`, `L-54710612`, `L-C2FE829E` and
/// `L-ED5AD0F3`): the
/// quotas are otherwise fixed by the product's own structure, so each row states that rather
/// than taking the adjustable shape most published quotas have.
pub(in crate::state) fn codecatalyst_quotas() -> Vec<QuotaRow> {
    vec![
        // The PROJECT plane of a space, under the code the recorded listing binds that plane
        // to, at the limit and with the adjustability it states for it — one of the planes
        // this service publishes as ADJUSTABLE where the rest of its counted rows are fixed.
        // That listing states the sentence published under the code too: the plane's own
        // counted phrase in this service's [`super::maximum_number_phrase`] form, which this
        // row publishes WITH a closing stop.
        quota("Projects per space", 100.0)
            .code("L-109E3AB2")
            .describe(&format!(
                "{}.",
                maximum_number_phrase("projects per space")
            )),
        // The OPEN PULL REQUESTS of one source repository, under the code the recorded
        // listing binds that plane to, at the limit, with the adjustability and with the
        // sentence it states for it — the counted phrase in this service's
        // [`super::maximum_number_phrase`] form, closed with a stop, whose counted plane names
        // the SOURCE repository the open requests are counted per rather than the package
        // repositories this service's package rows count.
        quota("Open pull requests per repository", 1000.0)
            .code("L-06773CC7")
            .fixed()
            .describe(&format!(
                "{}.",
                maximum_number_phrase("open pull requests per source repository")
            )),
        // The REFERENCES one push may carry, under the code the recorded listing binds that
        // plane to, at the limit, with the adjustability and with the sentence it states for
        // it — the counted phrase in this service's [`super::maximum_number_phrase`] form,
        // closed with a stop, whose counted plane names the three kinds of reference change
        // a push's references cover.
        quota("References per push", 4000.0)
            .code("L-079FC7E0")
            .fixed()
            .describe(&format!(
                "{}.",
                maximum_number_phrase(
                    "references per push, including create, delete, and update"
                )
            )),
        // The source REPOSITORIES of a space, under the code the recorded listing binds that
        // plane to, at the limit, with the adjustability and with the sentence it states for
        // it — one of the planes this service publishes as ADJUSTABLE, whose sentence counts
        // the SOURCE repositories the plane bounds rather than the package repositories the
        // rows further down count.
        quota("Repositories per space", 5000.0)
            .code("L-16D06E6F")
            .describe(&format!(
                "{}.",
                maximum_number_phrase("source repositories per space")
            )),
        // The MEMBERS of one project, under the code the recorded listing binds that plane
        // to, at the limit, with the adjustability and with the sentence it states for it —
        // the counted phrase in this service's [`super::maximum_number_phrase`] form, which
        // that row publishes WITH a closing stop.
        quota("Project members", 10_000.0)
            .code("L-13707A17")
            .describe(&format!(
                "{}.",
                maximum_number_phrase("members that can belong to a project")
            )),
        // The identity planes of a team: the SSO groups it may draw members from, beside
        // the members themselves further down. The sentence is the one the recorded listing
        // states under this code, which words the plane by what may be ADDED to a team.
        quota("Number of SSO groups in a team", 5.0)
            .code("L-1EE0DDBE")
            .fixed()
            .describe(&maximum_number_phrase(
                "SSO groups that can be added to a team",
            )),
        // The size one file may reach and still be VIEWABLE IN THE WEB CONSOLE, under the code
        // the recorded listing binds that plane to, in the MEGABITS it states the size in, at
        // the limit and with the adjustability it states for the code, and with the sentence it
        // states for the row — this service's FILE-size form ([`maximum_file_size_phrase`]),
        // which names the mebibytes the sentence reports the size in and the individual file
        // the size is measured over, closed with a stop.
        quota("File size viewable in the web console", 6.0)
            .code("L-2B1585B9")
            .unit("Megabits")
            .fixed()
            .describe(&format!(
                "{}.",
                maximum_file_size_phrase("MiB", "any individual file when using the web console")
            )),
        // The size one GIT BLOB may reach, under the code the recorded listing binds that
        // plane to, in the GIGABITS it states the size in, at the limit and with the
        // adjustability it states for the code, and with the sentence it states for the row —
        // this service's measured-plane form ([`maximum_size_phrase`]), which names the
        // gibibytes the sentence reports the size in and the COMMIT the blob is measured per.
        quota("Git blob size", 2.0)
            .code("L-2C23F8E7")
            .unit("Gigabits")
            .fixed()
            .describe(&maximum_size_phrase("GiB", "a single git blob per commit")),
        // The COMMENT plane of one pull request, under the code the recorded listing binds
        // that plane to, at the limit, with the adjustability and with the sentence it
        // states for it — the counted phrase in this service's
        // [`super::maximum_number_phrase`] form, which that row publishes WITH a closing
        // stop.
        quota("Comments per pull request", 1000.0)
            .code("L-32F74AB5")
            .fixed()
            .describe(&format!(
                "{}.",
                maximum_number_phrase("comments per pull request")
            )),
        // The size one WORKFLOW DEFINITION file may reach, under the code the recorded
        // listing binds that plane to, in the KILOBITS it states the size in and at the limit
        // it states for the code, with the sentence it states for the row — this service's
        // measured-plane form ([`maximum_size_phrase`]), which names the kibibytes the
        // sentence reports the size in.
        quota("Workflow definition file size", 256.0)
            .code("L-3A718BEC")
            .unit("Kilobits")
            .fixed()
            .describe(&maximum_size_phrase("KiB", "a workflow definition file")),
        // The ASSIGNEES of one issue, under the code the recorded listing binds that plane
        // to, at the limit, with the adjustability and with the sentence it states for it,
        // which that row publishes WITH a closing stop.
        quota("Assignees per issue", 10.0)
            .code("L-3BD88BCE")
            .describe(&format!(
                "{}.",
                maximum_number_phrase("assignees per issue")
            )),
        // The PULL REQUESTS of a space, counted in total, under the code the recorded
        // listing binds that plane to, at the limit and with the adjustability it states for
        // it — one of the few counted rows this service publishes as ADJUSTABLE. Its sentence
        // is the one that listing states under the code: the counted phrase in this service's
        // [`super::maximum_number_phrase`] form, whose counted plane names the pull requests
        // of EVERY state the total covers.
        quota("Total pull requests per space", 10_000.0)
            .code("L-401675F7")
            .describe(&format!(
                "{}.",
                maximum_number_phrase("(open or otherwise) pull requests per space")
            )),
        // The SLACK CHANNELS of a space, under the code the recorded listing binds that plane
        // to and at the limit it states for it. It states no adjustability for the row, so the
        // row carries the one this service's counted rows are published with, and the sentence
        // it states under the code — the counted phrase in this service's
        // [`super::maximum_number_phrase`] form, which this row publishes with NO closing stop.
        quota("Slack channels per space", 500.0)
            .code("L-45B15694")
            .fixed()
            .describe(&maximum_number_phrase("Slack channels per space")),
        // The PROJECT BLUEPRINTS of the product, under the code the recorded listing binds
        // that plane to, at the limit it states for it and with the sentence it states for
        // the plane, which words it by what may be APPLIED TO a project.
        quota("Number of project blueprints", 100.0)
            .code("L-4C7E2CDD")
            .fixed()
            .describe(&maximum_number_phrase(
                "blueprints that can be applied to a project",
            )),
        // The TEAM plane of the product itself, whose sentence the recorded listing words by
        // the SPACE the teams are counted in.
        quota("Number of teams", 100.0)
            .code("L-5047C089")
            .fixed()
            .describe(&maximum_number_phrase("teams in a space")),
        // The SECRETS of a space, under the code the recorded listing binds that plane to, at
        // the limit and with the adjustability it states for the row — one of the few counted
        // rows this service publishes as ADJUSTABLE — and with the sentence it states under
        // the code, the counted phrase in this service's [`super::maximum_number_phrase`]
        // form.
        quota("Secrets per space", 500_000.0)
            .code("L-54710612")
            .describe(&format!(
                "{}.",
                maximum_number_phrase("secrets per space")
            )),
        // The METADATA one commit may carry, under the code the recorded listing binds that
        // plane to, in the MEGABITS it states the size in and at the limit it states for the
        // code. It states no adjustability for the row, so the row carries the one this
        // service's counted rows are published with, and the sentence it states under the code
        // — this service's measured-plane form ([`maximum_size_phrase`]), which names the
        // mebibytes the sentence reports the size in and the COMBINED metadata it measures.
        quota("Metadata per commit", 6.0)
            .code("L-66F8F842")
            .unit("Megabits")
            .fixed()
            .describe(&maximum_size_phrase("MiB", "the combined metadata per commit")),
        // The size ONE package asset's file may reach, under the code the recorded listing
        // binds that plane to, at the limit, with the adjustability and with the sentence it
        // states for it. The catalog's own `None` is the unit: this service publishes the
        // measure of a sized plane in the row's sentence rather than in `Unit`, the way the
        // capacity planes of [`super::fsx_quotas`] are published, and that sentence names
        // the gibibytes the size is measured in.
        quota("Package asset file size", 5.0)
            .code("L-6FC3E6A1")
            .fixed()
            .describe(&maximum_file_size_phrase(
                "GiB",
                "an asset in a package version",
            )),
        // The REVIEWERS one pull request may carry, under the code the recorded listing binds
        // that plane to, at the limit, with the adjustability and with the sentence it states
        // for it — the counted phrase in this service's [`super::maximum_number_phrase`] form,
        // closed with a stop, whose counted plane names both kinds of reviewer it counts.
        quota("Reviewers per pull request", 100.0)
            .code("L-78EDDBFF")
            .fixed()
            .describe(&format!(
                "{}.",
                maximum_number_phrase("reviewers (optional or required) per pull request")
            )),
        // The asset plane of ONE package version, with the sentence the recorded listing
        // states for the row — which words the plane by the PACKAGE version it counts in.
        quota("Number of assets in a version", 150.0)
            .code("L-861435F6")
            .fixed()
            .describe(&maximum_number_phrase("assets in a package version")),
        // The INVITATIONS one email address may be sent in a day, under the code the recorded
        // listing binds that plane to, at the limit, with the adjustability and with the
        // sentence it states for it — the counted phrase in this service's
        // [`super::maximum_number_phrase`] form, published with NO closing stop, whose counted
        // plane names the DAY the invitations are counted over.
        quota("Invitations per email address", 25.0)
            .code("L-83827088")
            .fixed()
            .describe(&maximum_number_phrase(
                "invitations sent to an email address in a given day",
            )),
        // The total size ONE workflow action's OUTPUT VARIABLES may reach together, under the
        // code the recorded listing binds that plane to, in the KILOBITS it states the size
        // in, at the limit and with the adjustability it states for the code. The sentence it
        // states under the code is a measured phrase of its own, naming the TOTAL size the
        // plane bounds rather than taking this service's plain measured form
        // ([`maximum_size_phrase`]), so the row publishes it as stated rather than as that
        // form would word it.
        quota("Workflows output variables size", 120.0)
            .code("L-8DC0AB7E")
            .unit("Kilobits")
            .fixed()
            .describe("The maximum total size (in KiB) of a single action's output variables."),
        // The INPUT ARTIFACTS one workflow action may take, under the code the recorded
        // listing binds that plane to, at the limit and with the sentence it states for it,
        // which words the plane by the WORKFLOW the action belongs to and closes with a
        // stop.
        quota("Workflows input artifacts per action", 10.0)
            .code("L-9C14627A")
            .fixed()
            .describe(&format!(
                "{}.",
                maximum_number_phrase("input artifacts per action in a workflow")
            )),
        // The quality reports of ONE workflow action, under the code the recorded listing
        // binds that plane to, at the limit, with the adjustability and with the sentence it
        // states for it — the counted phrase in this service's
        // [`super::maximum_number_phrase`] form, which this row publishes with NO closing
        // stop, around the software quality reports it counts.
        quota("Quality reports per action", 50.0)
            .code("L-A3E5B517")
            .fixed()
            .describe(&maximum_number_phrase(
                "software quality reports per action",
            )),
        // How many package repositories one search of this service's package plane
        // reaches, with the sentence the recorded listing states for the row, which names
        // the resolution the search is part of.
        quota("Upstream package repositories searched", 25.0)
            .code("L-AF962739")
            .fixed()
            .describe(&maximum_number_phrase(
                "upstream repositories searched when resolving a package",
            )),
        // The membership plane of a team, with the sentence the recorded listing states for
        // the row.
        quota("Number of users in a team", 1000.0)
            .code("L-B22DB613")
            .fixed()
            .describe(&maximum_number_phrase("users in a team")),
        // How many repositories one package repository may draw directly from, with the
        // sentence the recorded listing states for the row — the counted phrase in this
        // service's [`super::maximum_number_phrase`] form, which this row publishes with no
        // closing stop, worded by the package REPOSITORY the upstreams are counted for.
        quota("Number of direct upstream repositories", 10.0)
            .code("L-C5F8A35A")
            .fixed()
            .describe(&maximum_number_phrase(
                "direct upstream repositories for a package repository",
            )),
        // The WORKFLOWS of a space, under the code the recorded listing binds that plane to,
        // at the limit it states for it and with the adjustability this service's counted rows
        // are published with, beside the sentence that listing states under the code — the
        // counted phrase in this service's [`super::maximum_number_phrase`] form.
        quota("Workflows per space", 800.0)
            .code("L-D7D81B65")
            .fixed()
            .describe(&format!(
                "{}.",
                maximum_number_phrase("workflows per space")
            )),
        // The SPACES one user may create, under the code the recorded listing binds that
        // plane to, at the limit and with the adjustability it states for it — one of the
        // planes this service publishes as ADJUSTABLE where the rest of its counted rows are
        // fixed — and with the sentence it states under the code: the counted phrase in this
        // service's [`super::maximum_number_phrase`] form, closed with a stop, whose counted
        // plane names the calendar month the creations are counted over.
        quota("Spaces per user", 5.0)
            .code("L-ED5AD0F3")
            .describe(&format!(
                "{}.",
                maximum_number_phrase("spaces a user can create in a calendar month")
            )),
        // The OUTPUT ARTIFACTS one workflow action may produce, under the code the recorded
        // listing binds that plane to, at the limit, with the adjustability and with the
        // sentence it states for it — the counted phrase of THIS plane in the service's
        // [`super::maximum_number_phrase`] form, closed with a stop, which is the sibling
        // input-artifact row's sentence with this plane's own counted phrase in it rather than
        // that row's text.
        quota("Workflows output artifacts per action", 10.0)
            .code("L-F1F2445C")
            .fixed()
            .describe(&format!(
                "{}.",
                maximum_number_phrase("output artifacts per action in a workflow")
            )),
        // The package-repository plane of the product, whose sentence the recorded listing
        // words by the SPACE the repositories are counted for.
        quota("Number of package repositories", 1000.0)
            .code("L-FBB0CB2B")
            .fixed()
            .describe(&maximum_number_phrase("package repositories for a space")),
        // The MEMBERS of a space, under the code the recorded listing binds that plane to, at
        // the limit and with the adjustability it states for it — one of the few planes this
        // service publishes as ADJUSTABLE. That listing states no sentence under the code, so
        // the row carries none.
        quota("Space members", 10_000.0).code("L-C2FE829E"),
        // The COMMENTS of one ISSUE, under the code the recorded listing binds that plane to
        // and at the limit it states for it — the issue half of the pair whose PULL-REQUEST
        // half is published under `L-32F74AB5` above. That listing states neither a sentence
        // nor an adjustability under the code, so the row carries no sentence and the
        // adjustability this service's counted rows are published with.
        quota("Comments per issue", 1000.0)
            .code("L-E32C40D7")
            .fixed(),
        // The LABELS of one ISSUE, under the code the recorded listing binds that plane to, at
        // the limit and with the adjustability it states for it, and with no sentence, which
        // is what that listing states for the code.
        quota("Labels per issue", 50.0)
            .code("L-C026D5A5")
            .fixed(),
        // The TEST CASES of one TEST REPORT, under the code the recorded listing binds that
        // plane to and at the limit it states for it, with no sentence and at the
        // adjustability this service's counted rows are published with, neither of which that
        // listing states under the code.
        quota("Test cases per test report", 20_000.0)
            .code("L-28BEA8AE")
            .fixed(),
        // The PULL REQUESTS of one PROJECT, counted in total, under the code the recorded
        // listing binds that plane to: the per-project half of the pair whose per-SPACE half
        // is published under `L-401675F7` above. That listing states neither the limit, the
        // adjustability nor a sentence under the code, so the row carries no sentence, the
        // adjustability this service's counted rows are published with and the limit this
        // service publishes for the same plane counted per space — a choice of this catalog
        // rather than a published fact, replaced the moment the row's own figure can be
        // sourced.
        quota("Total pull requests per project", 10_000.0)
            .code("L-CD08C7EB")
            .fixed(),
    ]
}
