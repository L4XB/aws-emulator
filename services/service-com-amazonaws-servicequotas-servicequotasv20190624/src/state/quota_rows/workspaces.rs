// SPDX-License-Identifier: CC0-1.0

//! Amazon WorkSpaces' published default-quota catalog.

use super::*;

/// Amazon WorkSpaces' published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `workspaces` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code workspaces` reports,
/// which is the "Amazon WorkSpaces quotas" page of its administration guide), and the
/// `QuotaCode`s that catalog is keyed on.
///
/// WorkSpaces publishes a quota PER HARDWARE BUNDLE class — the WorkSpaces of each
/// graphics family start at zero for a new account, so running one at all needs an
/// increase — beside the image, directory and access-control planes of the account and
/// the request rate of each of its APIs. A rate row is built by [`request_rate`], so it
/// carries the one-second window AWS publishes it over and the `AWS/Usage` `CallCount` of
/// the API it throttles; a plane row is metered instead by the `AWS/Usage` `ResourceCount`
/// of that plane's own series, which carries the window those counts are published over,
/// and is described by the sentence AWS publishes for a counted plane
/// ([`resource_count_plane`]).
///
/// The recorded listing states the quota published under `L-40A36AF9`
/// (`Graphics.g6.4xlarge WorkSpaces`), under `L-BD784BE1` (`Graphics.g6.16xlarge
/// WorkSpaces`), under `L-63F14199` (`Graphics.g7.2xlarge WorkSpaces`), under
/// `L-F64A92CF` (`Graphics.g7.4xlarge WorkSpaces`), under `L-6E205E73`
/// (`Graphics.g6f.2xlarge WorkSpaces`), under `L-EF6817EC` (`Graphics.gr6.4xlarge
/// WorkSpaces`), under `L-8C70C791` (the General
/// Purpose Value streaming instances of the account's WorkSpaces Pools, 50) and under
/// `L-9A67B5CB` (the account's `Standby WorkSpaces`, 5), under `L-F7854FE2` (the General
/// Purpose PowerPro streaming instances of its WorkSpaces Pools, 10) and under
/// `L-F61D0B79` (the IP access control groups of ONE DIRECTORY, 25, with the sentence that
/// words that plane as a per-directory count of this account in the current Region), under
/// `L-2F7BEDD3` (the General Purpose PERFORMANCE streaming instances of its WorkSpaces
/// Pools, 50) and under `L-337DA39D` (`Graphics.gr6.8xlarge WorkSpaces`), under
/// `L-925915DC` (`Graphics.g6.2xlarge WorkSpaces`, 0) and under `L-465DA8AF` (the
/// GeneralPurpose 4xlarge streaming instances of the account's WorkSpaces), and under
/// `L-254B485B` (`GraphicsPro WorkSpaces`, 0) and `L-9C1F7EB2` (`Graphics.g7.8xlarge
/// WorkSpaces`, whose count is published under the series that spelling gives), and under
/// `L-07C6D3A5` (the General Purpose POWER streaming instances of the account's WorkSpaces
/// Pools, 10), under `L-5782CB4D` (the RULES of ONE IP ACCESS CONTROL GROUP, 10, with the
/// sentence that words that plane as a per-group count of this account in the current
/// Region) and under `L-34D55C89` (`Graphics.g6f.4xlarge WorkSpaces`, a RESOURCE plane of a
/// hardware family rather than a request rate, so it is published over the window those
/// counts are published over). It states two further bindings: the GeneralPurpose 8XLARGE
/// streaming instances of the account's WorkSpaces are the quota published under
/// `L-C266A5F4` (zero, the figure a plane an account has no allowance for until it asks for
/// one is published at, metered by that plane's own resource count under the series the
/// listing names for it) and the `Graphics.g6.xlarge` bundle plane the quota published under
/// `L-3AC69A9E` (a counted plane of the account like the other bundle rows, published over
/// the window those counts are published over and under the series that spelling gives),
/// every one of them
/// metered by that
/// plane's resource count and described by that plane's own sentence — except the
/// per-directory plane, which is counted on one directory rather than on the account and
/// is therefore metered by no account-level series and published over no window. It states
/// three further bindings: the account's WorkSpaces POOLS are the quota published under
/// `L-D6CFBE96`, the Graphics.g4dn 4XLARGE streaming instances of those pools the quota
/// published under `L-0B7D5CA2` and the `Graphics.g6f.large` bundle plane the quota published
/// under `L-18F1706C` — each a counted plane of the account, so each is metered by that
/// plane's own resource count over the window those counts are published over rather than by
/// the call count of an API, and the figure of none of the three is among the data available
/// here. The connection-alias
/// association count, the `DescribeAccount` and `CreateTags` rates, the per-directory
/// certificate count, the `StartWorkspaces`, `AssociateIpGroups`, `RebootWorkspaces`,
/// `StopWorkspaces`, `CreateWorkspaces` and `DeleteTags`
/// rates and the image copy requests in progress
/// this catalog used to key on those
/// codes are NOT published here: no source available here states AWS's code for them, so
/// they are left to the default-quota-set gap rather than served under another quota's
/// code. A row whose published `Description` no source available here states carries none,
/// rather than a sentence this emulator words itself.
///
/// It states three further bindings again: the account's WORKSPACES are the quota published
/// under `L-34278094`, the DIRECTORIES registered for use with the service the quota
/// published under `L-EEB759DE` (50, with the sentence that words the plane as the
/// directories that can be REGISTERED FOR USE WITH Amazon WorkSpaces) — each a counted plane
/// of the account, metered by that plane's own resource count over the window those counts
/// are published over, never as a per-second call count of an API — and the series the
/// `Graphics.g6f.large` bundle count is published under spells the bundle's size
/// `large` in lower case (`GraphicsG6flargeWorkSpace`), the spelling CloudWatch publishes the
/// dimension value under. The `RebuildWorkspaces` and `ModifyWorkspaceProperties` rates those
/// two bindings displaced name no code any source available here states, so they are
/// published under no row.
///
/// A ROW'S MEASUREMENT BLOCK FOLLOWS ITS CLASS, which those bindings are the source for: a
/// counted plane OF THE ACCOUNT — its WorkSpaces, the WorkSpaces of one hardware family,
/// its pools, its streaming instances — is metered by that plane's `AWS/Usage`
/// `ResourceCount`, at its `Maximum`, under the `Resource` usage type and over the
/// five-minute window those counts are published over, never as a per-second `CallCount` of
/// an API; the series is the plane's own words joined with its final noun singular, the
/// spelling the recorded bundle and streaming-instance rows carry
/// (`GeneralPurposeValueStreamingInstancesForWorkSpacesPool`,
/// `GraphicsG64xlargeWorkSpace`, `StandbyWorkSpace`).
///
/// THE ADJUSTABILITY OF A CODE is reported by the recorded listing per CODE rather than per
/// plane, so every row below carries the adjustability recorded for ITS code rather than
/// one its plane would imply.
///
/// THE CODES NO SOURCE BINDS. `L-158CE743` is a code this catalog publishes whose own quota
/// no source available here names: the recording fixes its limit (0) and its adjustability
/// and nothing else, so the row keeps that limit and carries the plane the `L-9A67B5CB`
/// binding displaced — the `DeleteIpGroup` rate — for the members no source states, as the
/// module header says such a row does. `L-BCACAEBC` is another: the recording reports a
/// counted plane of the account under it, so the code carries the account's WorkSpaces
/// IMAGES — the counted plane the `L-0E312A12` binding displaced — rather than the
/// `DeleteWorkspaceImage` rate it had carried.
/// `L-18CE281C` is a third: the recording reports a counted plane of the
/// account under it, so the code carries the `Graphics.g4dn` bundle plane the `L-D6CFBE96`
/// binding displaced — a counted plane rather than a rate — at this code's own recorded
/// adjustability and the limit recorded for that code. No such row is a claim that AWS
/// publishes that quota under that code.
///
/// It states two further bindings again: the `GraphicsPro.g4dn` bundle plane is the quota
/// published under `L-BE9A8466` (zero, under the series that spelling gives) and the General
/// Purpose STANDARD streaming instances of the account's WorkSpaces Pools the quota published
/// under `L-011B3C20` (50, under the series that plane's own words give) — each a counted
/// plane of the account, metered by that plane's own resource count over the window those
/// counts are published over, never as a per-second call count of an API. The
/// `DescribeIpGroups` rate the first of those displaced names no code any source available
/// here states, so it is published under no row.
///
/// WHAT IS STILL UNBOUND. The recorded listing shows that the quota published under each of
/// this catalog's REMAINING codes is not the row served under it here, but states neither
/// the quota nor any of its members, so no pairing for them can be sourced. Each of those
/// codes therefore keeps the row it carries until a source binds it, since minting a pairing
/// here would publish one quota's metadata under another quota's code, which is the fault
/// this rule exists to prevent. The TAGS of one resource,
/// which this catalog used to key on `L-5782CB4D`, the `DescribeTags` rate,
/// which it used to key on `L-C266A5F4`, and the account's CONNECTION ALIASES, which it used
/// to key on `L-3AC69A9E`, the `DescribeWorkspaces` rate, which it used to key on
/// `L-D6CFBE96`, and the account's custom WorkSpaces Personal BUNDLES, which it used to key
/// on `L-18F1706C`, are left with no code of
/// their own — the bindings above take those codes to the quotas AWS publishes under them,
/// and vacate two, which the displaced RATE and the displaced BUNDLE plane take — and are
/// therefore published under no row.
///
/// It states two further bindings and one further sentence: the IP ACCESS CONTROL GROUPS of
/// the account's Region are the quota published under `L-0E312A12` (a hundred, under the
/// series that listing names for the plane) and the `Graphics.gr6f.4xlarge` bundle plane the
/// quota published under `L-C76331EA` (a counted plane of the account like the other bundle
/// rows, published over the window those counts are published over rather than as an API's
/// call rate); and the `Description` published under `L-011B3C20` counts the General Purpose
/// Standard INSTANCES that can be used for WorkSpaces Pools, where that row's own name calls
/// them streaming instances. The account's WorkSpaces IMAGES the first of those bindings
/// displaced are published under `L-BCACAEBC`, a code the recording reports a counted plane
/// for; the `DescribeWorkspaceBundles` rate the second displaced names no code any source
/// available here states, so it is published under no row.
pub(in crate::state) fn workspaces_quotas() -> Vec<QuotaRow> {
    let rate = |code: &str, api: &str, per_second: f64| {
        request_rate(code, WORKSPACES_USAGE_SERVICE, api, per_second)
    };
    vec![
        // The WorkSpaces of the account and of each hardware family: counted planes of the
        // account, so each is metered by that plane's own `AWS/Usage` RESOURCE count over
        // the window those counts are published over, the way the recorded bundle rows
        // below are ([`graphics_bundle`]).
        // The General Purpose STANDARD streaming instances of the account's WorkSpaces Pools,
        // which the recorded listing publishes under THIS code at 50 under the series that
        // plane's own words give — the sibling of the Value, Power, PowerPro and Performance
        // streaming-instance planes published beside it, so it is metered by that plane's own
        // `AWS/Usage` RESOURCE count over the window those counts are published over. Its own
        // sentence is not among the data available here, so the row carries the class's wording
        // with the plane its own name states ([`resource_count_plane`]). The account's
        // WorkSpaces IMAGES this code had carried are published under `L-0E312A12` below, a
        // code the recording reports a counted plane for (see the header).
        resource_count_plane(
            "L-011B3C20",
            "General Purpose Standard streaming instances for WorkSpaces Pools",
            50.0,
            WORKSPACES_USAGE_SERVICE,
            "GeneralPurposeStandardStreamingInstancesForWorkSpacesPool",
            "General Purpose Standard instances that can be used for WorkSpaces Pools",
        ),
        resource_count_plane(
            "L-0798A2C9",
            "Graphics WorkSpaces",
            0.0,
            WORKSPACES_USAGE_SERVICE,
            "GraphicsWorkSpace",
            "Graphics WorkSpaces",
        )
        .fixed(),
        // The General Purpose POWER streaming instances of the account's WorkSpaces Pools,
        // which the recorded listing publishes under this code at 10: a counted plane of the
        // account, so it is metered by that plane's own resource count over the window those
        // counts are published over, like its sourced sibling planes, and the sentence the
        // service describes it with names the instances as ones that CAN BE USED FOR its pools.
        // The account's WorkSpaces IMAGES this code had carried are published under
        // `L-0E312A12` below, a code the recording reports a counted plane for (see the
        // header).
        resource_count_plane(
            "L-07C6D3A5",
            "General Purpose Power streaming instances for WorkSpaces Pools",
            10.0,
            WORKSPACES_USAGE_SERVICE,
            "GeneralPurposePowerStreamingInstancesForWorkSpacesPool",
            "General Purpose Power streaming instances that can be used for WorkSpaces Pools",
        ),
        // The Graphics.g4dn 4XLARGE STREAMING INSTANCES of the account's WorkSpaces Pools,
        // which the recorded listing publishes under this code: a counted plane of the account,
        // so it is metered by that plane's own resource count over the window those counts are
        // published over, and the sentence the service describes it with names the instances as
        // ones that CAN BE USED FOR its pools, like its sourced sibling planes. Its published
        // figure is not among the data available here, so the row keeps the limit recorded for
        // THIS code. The `Graphics.g4dn` bundle plane this code had carried is published under
        // `L-18CE281C` below, the code the `L-D6CFBE96` binding vacated.
        resource_count_plane(
            "L-0B7D5CA2",
            "Graphics.g4dn 4xlarge streaming instances for WorkSpaces Pools",
            0.0,
            WORKSPACES_USAGE_SERVICE,
            "GraphicsG4dn4xlargeStreamingInstancesForWorkSpacesPool",
            "Graphics.g4dn 4xlarge streaming instances that can be used for WorkSpaces Pools",
        ),
        // The IP ACCESS CONTROL GROUPS of the account's Region, which the recorded listing
        // publishes under THIS code at a hundred: a counted plane of the account, so it is
        // metered by that plane's own `AWS/Usage` RESOURCE count over the window those counts
        // are published over, under the series that listing names for it, and described by the
        // counted-plane sentence with the plane its own name states. The account's WorkSpaces
        // IMAGES this code had carried are published under `L-BCACAEBC` below, a code the
        // recording reports a counted plane for (see the header).
        resource_count_plane(
            "L-0E312A12",
            "IP access control groups",
            100.0,
            WORKSPACES_USAGE_SERVICE,
            "IPAccessControlGroup",
            "IP access control groups",
        )
        .fixed(),
        // A code whose own published quota no source available here states. The recorded
        // listing fixes its LIMIT and its adjustability but not WHICH quota it publishes,
        // so the row keeps the sourced limit (0, adjustable) and carries the plane the
        // `L-9A67B5CB` binding displaced for the members no source states: the name, the
        // sentence, the one-second window and the `DeleteIpGroup` call count (see the
        // header). That is not a claim that AWS publishes that rate under this code.
        rate("L-158CE743", "DeleteIpGroup", SOURCED_L158CE743_LIMIT),
        // A code whose own published quota no source available here states, carrying the plane
        // the `L-D6CFBE96` binding displaced — the `Graphics.g4dn` bundle plane, a counted plane
        // of the account like the other bundle rows — at this code's own recorded adjustability
        // and the limit recorded for THIS code (see the header). The account's WorkSpaces POOLS
        // this code had carried are published under `L-D6CFBE96` below, the code the recorded
        // listing binds them to.
        resource_count_plane(
            "L-18CE281C",
            "Graphics.g4dn WorkSpaces",
            0.0,
            WORKSPACES_USAGE_SERVICE,
            "GraphicsG4dnWorkSpace",
            "Graphics.g4dn WorkSpaces",
        ),
        // The `Graphics.g6f.large` bundle plane, which the recorded listing publishes under
        // this code like the other bundle rows: a counted plane of the account, metered by that
        // plane's own resource count over the window those counts are published over, never a
        // bare count with no window at all. The account's custom WorkSpaces Personal BUNDLES
        // this code had carried are left with no code of their own and are therefore published
        // under no row (see the header).
        graphics_bundle(
            "L-18F1706C",
            "Graphics.g6f.large",
            "GraphicsG6flargeWorkSpace",
        ),
        // The `GraphicsPro` bundle plane, which the recorded listing publishes under this code
        // like the other bundle rows: a counted plane of the account, metered by that plane's
        // own resource count over the window those counts are published over. The account's
        // IMAGES this code had carried are published under `L-07C6D3A5` above, the code this
        // binding vacated.
        resource_count_plane(
            "L-254B485B",
            "GraphicsPro WorkSpaces",
            HARDWARE_FAMILY_LIMIT,
            WORKSPACES_USAGE_SERVICE,
            "GraphicsProWorkSpace",
            "GraphicsPro WorkSpaces",
        ),
        // The General Purpose PERFORMANCE streaming instances of the account's WorkSpaces
        // Pools, which the recorded listing publishes under this code at 50: a counted plane
        // of the account, so it is metered by that plane's own resource count over the
        // window those counts are published over, like its sourced sibling planes. The image
        // copy requests in progress this code had carried are left with no code of their own
        // and are therefore published under no row (see the header).
        resource_count_plane(
            "L-2F7BEDD3",
            "General Purpose Performance streaming instances for WorkSpaces Pools",
            50.0,
            WORKSPACES_USAGE_SERVICE,
            "GeneralPurposePerformanceStreamingInstancesForWorkSpacesPool",
            "General Purpose Performance streaming instances that can be used for \
             WorkSpaces Pools",
        ),
        // The `Graphics.gr6.8xlarge` bundle plane, which the recorded listing publishes
        // under this code like the other bundle rows. The per-Region IP access control
        // groups this code had carried are left with no code of their own and are therefore
        // published under no row (see the header).
        graphics_bundle(
            "L-337DA39D",
            "Graphics.gr6.8xlarge",
            "GraphicsGr68xlargeWorkSpace",
        ),
        // The WORKSPACES of the account, which the recorded listing publishes under THIS
        // code: a counted plane of the account, so it is metered by that plane's own
        // `AWS/Usage` RESOURCE count over the window those counts are published over, never as
        // a per-second call count of an API. The `RebuildWorkspaces` rate this code had
        // carried is left with no code of its own and is therefore published under no row
        // (see the header). The rules of one IP access control group this code had carried
        // are published under `L-5782CB4D` below, the code the recorded listing binds them to.
        resource_count_plane(
            "L-34278094",
            "WorkSpaces",
            1.0,
            WORKSPACES_USAGE_SERVICE,
            "WorkSpace",
            "WorkSpaces",
        ),
        // The `Graphics.g6f.4xlarge` bundle plane, which the recorded listing publishes under
        // this code like the other bundle rows: a counted plane of the account, metered by that
        // plane's own resource count over the window those counts are published over, never as
        // a per-second call count of an API. The `RebuildWorkspaces` rate this code had carried
        // is left with no code of its own and is therefore published under no row (see the
        // header).
        graphics_bundle(
            "L-34D55C89",
            "Graphics.g6f.4xlarge",
            "GraphicsG6f4xlargeWorkSpace",
        ),
        // The `Graphics.g6.xlarge` bundle plane, which the recorded listing publishes under
        // this code like the other bundle rows: a counted plane of the account, metered by
        // that plane's own resource count over the window those counts are published over,
        // never as a per-second call count of an API. The account's CONNECTION ALIASES this
        // code had carried are left with no code of their own and are therefore published
        // under no row (see the header).
        graphics_bundle("L-3AC69A9E", "Graphics.g6.xlarge", "GraphicsG6xlargeWorkSpace"),
        graphics_bundle("L-40A36AF9", "Graphics.g6.4xlarge", "GraphicsG64xlargeWorkSpace"),
        // The GeneralPurpose 4xlarge streaming instances of the account's WorkSpaces, which
        // the recorded listing publishes under this code: a counted plane of the account, so
        // it is metered by that plane's own `AWS/Usage` RESOURCE count over the window those
        // counts are published over, under the series the listing names for it. Its
        // published figure is not among the data available here, so the row carries the
        // figure of this catalog's single-hardware-family capacity class
        // ([`HARDWARE_FAMILY_LIMIT`]), marked here rather than cited. The account's registered
        // directories this code had carried are left with no code of their own and are
        // therefore published under no row (see the header).
        resource_count_plane(
            "L-465DA8AF",
            "GeneralPurpose 4xlarge streaming instances for WorkSpaces",
            HARDWARE_FAMILY_LIMIT,
            WORKSPACES_USAGE_SERVICE,
            "GeneralPurpose4xlargeStreamingInstancesForWorkSpace",
            "GeneralPurpose 4xlarge streaming instances that can be used for WorkSpaces",
        ),
        // The RULES of ONE IP ACCESS CONTROL GROUP, which the recorded listing publishes under
        // this code at 10: a plane counted on one access control group rather than on the
        // account, so it is metered by no account-level `AWS/Usage` series and carries no
        // window, with the sentence that words it as a per-group count of this account in the
        // current Region. The tags of one resource this code had carried are left with no code
        // of their own and are therefore published under no row (see the header).
        quota("Rules per IP access control group", 10.0)
            .code("L-5782CB4D")
            .fixed()
            .describe(
                "The maximum number of rules per IP access control group in this account in \
                 the current Region.",
            ),
        // The Graphics.g7.2xlarge bundle plane, published like the other bundle rows:
        // the series its count is published under follows the one the recorded
        // `Graphics.g6.4xlarge` and `Graphics.g6.16xlarge` rows carry.
        graphics_bundle("L-63F14199", "Graphics.g7.2xlarge", "GraphicsG72xlargeWorkSpace"),
        // The Graphics.g6f.2xlarge bundle plane, which the recorded listing publishes
        // under this code like the other bundle rows.
        graphics_bundle(
            "L-6E205E73",
            "Graphics.g6f.2xlarge",
            "GraphicsG6f2xlargeWorkSpace",
        ),
        rate("L-70A02F17", "AuthorizeIpRules", 5.0),
        rate("L-843E43DA", "CreateIpGroup", 5.0).fixed(),
        // The streaming-instance plane of the account's WorkSpaces Pools, metered by that
        // plane's own resource count rather than by a call count. The sentence the service
        // describes it with names the instances as ones that CAN BE USED FOR its pools,
        // which is why the counted text is not the quota's own name.
        resource_count_plane(
            "L-8C70C791",
            "General Purpose Value streaming instances for WorkSpaces Pools",
            50.0,
            WORKSPACES_USAGE_SERVICE,
            "GeneralPurposeValueStreamingInstancesForWorkSpacesPool",
            "General Purpose Value streaming instances that can be used for WorkSpaces \
             Pools",
        ),
        // The `Graphics.g6.2xlarge` bundle plane, which the recorded listing publishes under
        // this code like the other bundle rows — a counted plane of the account, metered by
        // that plane's own resource count over the window those counts are published over,
        // never as a per-second call count of an API. The `CreateWorkspaces` rate this code
        // had carried is left with no code of its own and is therefore published under no row
        // (see the header).
        graphics_bundle(
            "L-925915DC",
            "Graphics.g6.2xlarge",
            "GraphicsG62xlargeWorkSpace",
        ),
        // The STANDBY WorkSpaces of the account, which the recorded listing publishes
        // under this code, metered by that plane's own resource count.
        resource_count_plane(
            "L-9A67B5CB",
            "Standby WorkSpaces",
            5.0,
            WORKSPACES_USAGE_SERVICE,
            "StandbyWorkSpace",
            "Standby WorkSpaces",
        ),
        // The `Graphics.g7.8xlarge` bundle plane, which the recorded listing publishes under
        // this code like the other bundle rows — a counted plane of the account, metered by
        // that plane's own resource count over the window those counts are published over,
        // never as a per-second call count of an API. The `DeleteTags` rate this code had
        // carried is left with no code of its own and is therefore published under no row (see
        // the header).
        graphics_bundle(
            "L-9C1F7EB2",
            "Graphics.g7.8xlarge",
            "GraphicsG78xlargeWorkSpace",
        ),
        // A code whose own published quota no source available here states. The recording
        // reports a counted plane of the account under it — a RESOURCE count over the window
        // those counts are published over rather than an API's call rate — so the code carries
        // the account's WorkSpaces IMAGES, the counted plane the `L-0E312A12` binding
        // displaced, at the limit and in the words that plane is published with. The
        // `DeleteWorkspaceImage` rate this code had carried is left with no code of its own and
        // is therefore published under no row (see the header).
        resource_count_plane(
            "L-BCACAEBC",
            "WorkSpaces Images",
            1.0,
            WORKSPACES_USAGE_SERVICE,
            "WorkSpaceImage",
            "WorkSpaces images",
        ),
        graphics_bundle(
            "L-BD784BE1",
            "Graphics.g6.16xlarge",
            "GraphicsG616xlargeWorkSpace",
        ),
        // The `GraphicsPro.g4dn` bundle plane, which the recorded listing publishes under THIS
        // code at zero under the series that spelling gives: a counted plane of the account like
        // the other bundle rows, so it is metered by that plane's own `AWS/Usage` RESOURCE count
        // over the window those counts are published over, never as a per-second call count of
        // an API, and its sentence is the counted-plane one with the bundle its own name states.
        // The `DescribeIpGroups` rate this code had carried is left with no code of its own and
        // is therefore published under no row (see the header).
        resource_count_plane(
            "L-BE9A8466",
            "GraphicsPro.g4dn WorkSpaces",
            0.0,
            WORKSPACES_USAGE_SERVICE,
            "GraphicsProG4dnWorkSpace",
            "GraphicsPro.g4dn WorkSpaces",
        ),
        // The GeneralPurpose 8xlarge streaming instances of the account's WorkSpaces, which
        // the recorded listing publishes under this code at zero: a counted plane of the
        // account, so it is metered by that plane's own `AWS/Usage` RESOURCE count over the
        // window those counts are published over, under the series the listing names for it
        // — the sibling of the 4xlarge plane published under `L-465DA8AF`, never a per-second
        // call count of an API. The `DescribeTags` rate this code had carried is left with no
        // code of its own and is therefore published under no row (see the header).
        resource_count_plane(
            "L-C266A5F4",
            "GeneralPurpose 8xlarge streaming instances for WorkSpaces",
            SOURCED_GENERAL_PURPOSE_8XLARGE_LIMIT,
            WORKSPACES_USAGE_SERVICE,
            "GeneralPurpose8xlargeStreamingInstancesForWorkSpace",
            "GeneralPurpose 8xlarge streaming instances that can be used for WorkSpaces",
        ),
        // The `Graphics.gr6f.4xlarge` bundle plane, which the recorded listing publishes under
        // THIS code like the other bundle rows: a counted plane of the account, metered by that
        // plane's own `AWS/Usage` RESOURCE count over the window those counts are published
        // over, never as a per-second call count of an API. The `DescribeWorkspaceBundles` rate
        // this code had carried is left with no code of its own and is therefore published
        // under no row (see the header).
        graphics_bundle(
            "L-C76331EA",
            "Graphics.gr6f.4xlarge",
            "GraphicsGr6f4xlargeWorkSpace",
        ),
        rate("L-D34D6523", "DescribeWorkspaceDirectories", 10.0),
        // The account's WorkSpaces POOLS, which the recorded listing publishes under this
        // code: a counted plane of the account, so it is metered by that plane's own
        // `AWS/Usage` RESOURCE count over the window those counts are published over, never as
        // a per-second call count of an API. Its published figure is not among the data
        // available here, so the row keeps the limit recorded for THIS code. The
        // `DescribeWorkspaces` rate this code had carried is left with no code of its own and
        // is therefore published under no row (see the header).
        resource_count_plane(
            "L-D6CFBE96",
            "WorkSpaces Pools",
            10.0,
            WORKSPACES_USAGE_SERVICE,
            "WorkSpacesPool",
            "WorkSpaces Pools",
        ),
        rate("L-E2CD2905", "DescribeWorkspacesConnectionStatus", 10.0),
        // The DIRECTORIES registered for use with Amazon WorkSpaces, which the recorded
        // listing publishes under THIS code at 50: a counted plane of the account, so it is
        // metered by that plane's own `AWS/Usage` RESOURCE count over the window those counts
        // are published over, never as a per-second call count of an API, and its sentence
        // words the plane as the directories that can be REGISTERED FOR USE WITH the service.
        // The `ModifyWorkspaceProperties` rate this code had carried is left with no code of
        // its own and is therefore published under no row (see the header).
        resource_count_plane(
            "L-EEB759DE",
            "Directories",
            50.0,
            WORKSPACES_USAGE_SERVICE,
            "Directory",
            "directories that can be registered for use with Amazon WorkSpaces",
        )
        .fixed(),
        // The Graphics.gr6.4xlarge bundle plane, which the recorded listing publishes
        // under this code like the other bundle rows.
        graphics_bundle(
            "L-EF6817EC",
            "Graphics.gr6.4xlarge",
            "GraphicsGr64xlargeWorkSpace",
        ),
        // The IP access control groups of ONE DIRECTORY, which the recorded listing
        // publishes under this code at 25: a plane counted on one directory rather than on
        // the account, so it is metered by no account-level `AWS/Usage` series and carries
        // no window.
        quota("IP access control groups per directory", 25.0)
            .code("L-F61D0B79")
            .fixed()
            .describe(
                "The maximum number of IP access control groups per directory in this \
                 account in the current Region.",
            ),
        graphics_bundle("L-F64A92CF", "Graphics.g7.4xlarge", "GraphicsG74xlargeWorkSpace"),
        // The General Purpose PowerPro streaming instances of the account's WorkSpaces
        // Pools, which the recorded listing publishes under this code at 10: a counted
        // plane of the account, metered by that plane's own resource count over the window
        // those counts are published over rather than as a call rate. The `StopWorkspaces`
        // rate this code had carried is left with no code of its own and is therefore
        // published under no row (see the header).
        resource_count_plane(
            "L-F7854FE2",
            "General Purpose PowerPro streaming instances for WorkSpaces Pools",
            10.0,
            WORKSPACES_USAGE_SERVICE,
            "GeneralPurposePowerProStreamingInstancesForWorkSpacesPool",
            "General Purpose PowerPro streaming instances that can be used for WorkSpaces \
             Pools",
        ),
    ]
}

/// The name `AWS/Usage` publishes Amazon WorkSpaces' API call counts under.
///
/// It is the `Service` dimension value a `GetMetricData` query has to name for one of
/// these counts, so it is held once here rather than spelled at each row.
const WORKSPACES_USAGE_SERVICE: &str = "WorkSpaces";

/// The `Value` the recorded listing publishes under `L-158CE743`.
///
/// SOURCE: the recorded default-quota listing of `workspaces`, which reports that code's
/// limit as 0 while naming no quota for it. It is the one member of that row a source
/// states, so it is kept whatever plane the row carries for the members no source states
/// (see [`workspaces_quotas`]). It is a fact of that one CODE, not the class figure
/// [`HARDWARE_FAMILY_LIMIT`] states, which is why the two are stated separately.
const SOURCED_L158CE743_LIMIT: f64 = 0.0;

/// The `Value` the recorded listing publishes under `L-C266A5F4`.
///
/// SOURCE: the recorded default-quota listing of `workspaces`, which publishes the
/// GeneralPurpose 8xlarge streaming instances of the account's WorkSpaces at this figure: an
/// account has no allowance for them until it asks for one. It is a fact of that one plane,
/// not the class figure [`HARDWARE_FAMILY_LIMIT`] states, which is why the two are stated
/// separately.
const SOURCED_GENERAL_PURPOSE_8XLARGE_LIMIT: f64 = 0.0;

/// The limit AWS publishes for the capacity plane of ONE hardware family.
///
/// SOURCE: the recorded default-quota listing of `workspaces`, whose capacity rows of a
/// single hardware family — every `<Bundle> WorkSpaces` row ([`graphics_bundle`]) — are
/// published at this figure: an account has no allowance for such a family until it asks for
/// one. It is the figure of the CLASS rather than one chosen for a row, so one constant
/// states it for every row of the class, including the row whose own figure no source
/// available here states. It is NOT [`SOURCED_L158CE743_LIMIT`], which is the limit recorded
/// for one code whose quota no source names and which coincides with it.
const HARDWARE_FAMILY_LIMIT: f64 = 0.0;

/// One Amazon WorkSpaces GRAPHICS BUNDLE quota: how many WorkSpaces of that hardware
/// bundle the account may run in the Region.
///
/// SOURCE: the recorded default-quota listing of `workspaces`, which publishes such a row
/// under the name `<Bundle> WorkSpaces`, at the zero a new account starts at, described as
/// a count of those WorkSpaces and metered like every other plane of the account
/// ([`resource_count_plane`]). Those are the quota's published members, so one constructor
/// fills them and two rows of the class cannot drift apart.
fn graphics_bundle(code: &str, bundle: &str, usage_resource: &str) -> QuotaRow {
    let counted = format!("{bundle} WorkSpaces");
    resource_count_plane(
        code,
        &counted,
        HARDWARE_FAMILY_LIMIT,
        WORKSPACES_USAGE_SERVICE,
        usage_resource,
        &counted,
    )
}
