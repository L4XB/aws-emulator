// SPDX-License-Identifier: CC0-1.0

//! Amazon CodeCatalyst's published default-quota catalog.

use super::*;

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
/// The rest of that listing's codes are left to the default-quota-set gap rather than
/// published under a guessed name or value, the way [`super::access_analyzer_quotas`]
/// leaves the rest of that service's catalog.
///
/// The SENTENCE each row publishes is the one the recorded listing states under that row's
/// own code. For the counted planes it is the plane's own phrase in the
/// `The maximum number of …` form ([`super::maximum_number_phrase`]) — some rows published
/// with a closing stop and some without, which is a fact of the row rather than of the
/// service — and for the package-asset FILE-SIZE plane it is a `The maximum file size …`
/// phrase that names the unit the size is measured in, which is why that row's `Unit` stays
/// the catalog's `None`. A row whose own sentence that listing states none for carries no
/// sentence rather than one worded here: the same form around another row's own phrase is
/// not what this service publishes for it, and the replay rejected it for the rest.
///
/// Every COUNTED row this service publishes is published as NOT adjustable EXCEPT the five
/// planes the recorded listing states adjustability for the other way round (`L-109E3AB2`,
/// `L-3BD88BCE`, `L-13707A17`, `L-401675F7` and `L-54710612`): the quotas are otherwise fixed
/// by the product's own structure, so each row states that rather than taking the adjustable
/// shape most published quotas have.
pub(in crate::state) fn codecatalyst_quotas() -> Vec<QuotaRow> {
    vec![
        // The PROJECT plane of a space, under the code the recorded listing binds that plane
        // to, at the limit and with the adjustability it states for it — one of the planes
        // this service publishes as ADJUSTABLE where the rest of its counted rows are fixed.
        // That listing states no sentence this catalog can cite for the row, so it publishes
        // none rather than one worded here, the way the other rows of this service whose own
        // sentence no source states do.
        quota("Projects per space", 100.0).code("L-109E3AB2"),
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
        // it states for the code. That listing states no sentence for the row, so it
        // publishes none rather than one worded here.
        quota("Workflow definition file size", 256.0)
            .code("L-3A718BEC")
            .unit("Kilobits")
            .fixed(),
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
        // it — one of the few counted rows this service publishes as ADJUSTABLE. That listing
        // states no sentence for the row, so it publishes none rather than one worded here.
        quota("Total pull requests per space", 10_000.0).code("L-401675F7"),
        // The SLACK CHANNELS of a space, under the code the recorded listing binds that plane
        // to and at the limit it states for it. That listing states no sentence for the row,
        // so it publishes none rather than one worded here, and no adjustability, so the row
        // carries the one this service's counted rows are published with.
        quota("Slack channels per space", 500.0)
            .code("L-45B15694")
            .fixed(),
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
        // rows this service publishes as ADJUSTABLE. That listing states no sentence for the
        // row, so it publishes none rather than one worded here.
        quota("Secrets per space", 500_000.0).code("L-54710612"),
        // The METADATA one commit may carry, under the code the recorded listing binds that
        // plane to, in the MEGABITS it states the size in and at the limit it states for the
        // code. That listing states no sentence for the row, so it publishes none rather than
        // one worded here, and no adjustability, so the row carries the one this service's
        // counted rows are published with.
        quota("Metadata per commit", 6.0)
            .code("L-66F8F842")
            .unit("Megabits")
            .fixed(),
        // The size ONE package asset's file may reach, under the code the recorded listing
        // binds that plane to, at the limit, with the adjustability and with the sentence it
        // states for it. The catalog's own `None` is the unit: this service publishes the
        // measure of a sized plane in the row's sentence rather than in `Unit`, the way the
        // capacity planes of [`super::fsx_quotas`] are published, and that sentence names
        // the gibibytes the size is measured in.
        quota("Package asset file size", 5.0)
            .code("L-6FC3E6A1")
            .fixed()
            .describe("The maximum file size (in GiB) for an asset in a package version"),
        // The asset plane of ONE package version, with the sentence the recorded listing
        // states for the row — which words the plane by the PACKAGE version it counts in.
        quota("Number of assets in a version", 150.0)
            .code("L-861435F6")
            .fixed()
            .describe(&maximum_number_phrase("assets in a package version")),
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
        // are published with. That listing states no sentence for the row, so it publishes
        // none rather than one worded here.
        quota("Workflows per space", 800.0)
            .code("L-D7D81B65")
            .fixed(),
        // The package-repository plane of the product, whose sentence the recorded listing
        // words by the SPACE the repositories are counted for.
        quota("Number of package repositories", 1000.0)
            .code("L-FBB0CB2B")
            .fixed()
            .describe(&maximum_number_phrase("package repositories for a space")),
    ]
}
