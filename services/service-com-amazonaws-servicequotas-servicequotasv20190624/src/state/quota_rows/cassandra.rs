// SPDX-License-Identifier: CC0-1.0

//! Amazon Keyspaces (for Apache Cassandra)'s published default-quota catalog.

use super::*;

/// The page Amazon Keyspaces publishes its quotas on, which the service's own quota
/// descriptions point a reader at.
///
/// Keyspaces describes a limit and then REFERS to its quotas page for the detail, so the
/// rows whose text the recorded listing shows carrying that reference are built through
/// [`with_quotas_reference`] rather than each repeating the sentence and the URL.
const KEYSPACES_QUOTAS_PAGE: &str = "https://docs.aws.amazon.com/keyspaces/latest/devguide/quotas.html";

/// One Amazon Keyspaces description with the service's quotas-page reference on the end.
fn with_quotas_reference(limit: &str) -> String {
    format!("{limit} For more information, see {KEYSPACES_QUOTAS_PAGE}")
}

/// One Amazon Keyspaces description that points at the quotas page for the DETAIL of the
/// limit rather than for more information about it.
///
/// SOURCE: the recorded default-quota listing of `cassandra`, which refers the reader to the
/// same page in two voices; which voice a row carries is a published fact of that row, so
/// each is a constructor of its own rather than one being reworded into the other.
fn with_quotas_detail_reference(limit: &str) -> String {
    format!("{limit} For details see {KEYSPACES_QUOTAS_PAGE}")
}

/// One Amazon Keyspaces THROUGHPUT quota: the throughput one plane may have allocated to
/// it.
///
/// Keyspaces states a throughput limit PER SECOND and in both of the units a table is
/// measured in — the capacity units of a provisioned table and the request units of an
/// on-demand one (`RCUs`/`RRUs` for reads, `WCUs`/`WRUs` for writes) — names the plane the
/// throughput can be ALLOCATED to, and then refers the reader to its quotas page, so one
/// constructor fills the whole class and two throughput rows cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `cassandra`, which publishes the
/// table-level read row (`L-17766544`) with exactly this sentence for the plane `a table in
/// the region`.
///
/// `allocated_to` is the plane the throughput is allocated to, as the quota's own text names
/// it.
fn throughput(
    code: &str,
    quota_name: &str,
    value: f64,
    read: bool,
    allocated_to: &str,
) -> QuotaRow {
    let (direction, capacity_units, request_units) = if read {
        ("read", "RCUs", "RRUs")
    } else {
        ("write", "WCUs", "WRUs")
    };
    quota(quota_name, value)
        .code(code)
        .describe(&with_quotas_reference(&format!(
            "The maximum {direction} throughput ({capacity_units} & {request_units} per \
             second) that can be allocated to {allocated_to}."
        )))
}

/// Amazon Keyspaces (for Apache Cassandra)'s published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `cassandra` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code cassandra` reports, which
/// is the "Quotas for Amazon Keyspaces" page of the Amazon Keyspaces Developer Guide), and
/// the recorded default-quota listing of that code for which `QuotaCode` names which
/// quota, for the `Max …` wording the service publishes its rows under and for each row's
/// unit and adjustability. Every row carries the `L-` code AWS publishes the quota under,
/// so a client that read a code out of AWS's catalog resolves the same quota here.
///
/// Keyspaces publishes most of its limits as RAISABLE — the recorded listing reports the
/// sizes, depths and counts of the data model as adjustable, not only the throughput and
/// resource planes — so a row is fixed here only where that listing shows the service
/// publishes it as one that cannot be raised.
///
/// That listing also states the quota published under nine codes this catalog had bound to
/// other planes: the PARTITION-KEY size (`L-324B5396`, in bytes, with the sentence it states
/// for the plane), the data an add-Region operation may restore CONCURRENTLY (`L-7F2EAE05`,
/// in terabytes, with the sentence it states for it), the concurrent imports from Amazon S3
/// (`L-FDBA801F`, with the sentence it states for the plane), the published NAME of the
/// UDT-name length (`L-964C49BD`), the concurrent table restores point-in-time recovery may
/// run (`L-F41E662B`, four of them), the TOTAL IMPORT SOURCE size from Amazon S3
/// (`L-50DCCF0B`, in terabytes, with the sentence it states for the plane), the data
/// point-in-time recovery may restore (`L-4C49F3DB`, in TERABYTES, at five, with the sentence
/// it states for it) and the STATIC DATA of one logical partition (`L-5823D982`). Each of
/// those rows is published under its own code with the
/// members that listing states for it, and the published members it does not state are the
/// code's own: a code's sourced `Unit` and adjustability hold whichever plane the row
/// carries, which is why the partition-key size is published as NOT adjustable under
/// `L-324B5396` where this catalog had published it as raisable.
///
/// That listing also states the quota published under `L-2C5B14BD` — the ACCOUNT-level write
/// throughput of PROVISIONED tables, at 80,000, under the name that states the capacity mode
/// and with the sentence it states for the plane — and the sentence published under three
/// codes whose quota is already bound here: the partition-key size (`L-324B5396`) is worded
/// as the COMPOUND partition key with the metadata overhead of each column INCLUDED IN it,
/// the static data of a logical partition (`L-5823D982`) closes with the quotas-page
/// reference in the DETAIL voice, and the concurrent PITR restores (`L-F41E662B`) are counted
/// PER SUBSCRIBER with the figure stated in the sentence and no closing stop. The table-level
/// write throughput the first of those bindings displaced is published under `L-3D8ED127`, the
/// code the recorded listing binds it to.
///
/// The nested-UDT depth, the partition-key column count, the simultaneous CQL connections,
/// the tables of a Region and the columns of one table the other bindings displaced name no
/// code any source available here states, so they are published under no row rather than
/// under another quota's code.
///
/// That listing states four further bindings: the TABLE-level WRITE throughput is the quota
/// published under `L-3D8ED127` (40,000, with the sentence it states for the plane, which
/// words it as a table PER REGION), the SCHEMA size the quota published under `L-E08A04C1`
/// (358,400 BYTES), the TABLES one UDT may be referenced by the quota published under
/// `L-089904FB` (a hundred) and the size of a single Amazon S3 OBJECT an import may read the
/// quota published under `L-D5E49767` (with the sentence it states for the plane). The
/// resource TAG plane the first of those displaced is published under `L-29E90199`, the code
/// that binding vacated; the CQL statements of one batch, the ACCOUNT-level READ throughput
/// and the size of a single COLUMN VALUE the other three displaced name no code any source
/// available here states, so they too are published under no row.
///
/// That listing states three further bindings of this catalog and the sentence of two codes it
/// had already bound: the KEYSPACES of a Region are the quota published under `L-677FFD22`
/// (256, as a bare count, with the sentence that words the plane as the keyspaces that may be
/// created per region), the DIRECT PARENT UDTs of one UDT the quota published under
/// `L-C63C913D` (ten, the figure the child side of the same nesting relationship is published
/// at) and the size of a single Amazon S3 OBJECT an import may read the quota published under
/// `L-D5E49767` (a hundred GIGABYTES, under the name that states the plane it bounds); the
/// SCHEMA size (`L-E08A04C1`) is worded as the size FOR a table schema and closes with the
/// service's quotas-page reference, and the tables one UDT may be referenced by (`L-089904FB`)
/// are worded as the tables that may REFER TO A PARTICULAR UDT, with the count capitalised in
/// the sentence as that listing capitalises it. The multi-Region replica plane the second of
/// those bindings displaced is published under `L-2FC1B9A1`, the code this chain vacated; the
/// Time-to-Live ceiling the first displaced names no code any source available here states, so
/// it is published under no row.
pub(in crate::state) fn cassandra_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Max clustering key size", 850.0)
            .code("L-0659E12E")
            .unit("Bytes")
            .fixed()
            .describe(&with_quotas_reference(
                "The maximum combined size of all clustering columns. Up to 4 bytes of \
                 additional storage are added to the raw size of each clustering column for \
                 metadata.",
            )),
        // The TABLES ONE UDT may be referenced by, which the recorded listing publishes under
        // THIS code at a hundred — the mirror of the per-table UDT plane published under
        // `L-96FEFC6D` — with the sentence it states for the plane: Keyspaces words this side
        // of the reference as the tables that may REFER TO A PARTICULAR UDT, and capitalises
        // the count in it. The ACCOUNT-level READ throughput this code had carried is left
        // with no code of its own and is therefore published under no row (see the module
        // header).
        quota("Max number of tables per UDT", 100.0)
            .code("L-089904FB")
            .describe("The Maximum number of tables that can refer to a particular UDT."),
        throughput(
            "L-17766544",
            "Table-level read throughput quota",
            40_000.0,
            true,
            "a table in the region",
        ),
        // UNSOURCED BINDING: no source names the quota Keyspaces publishes under
        // `L-29E90199` — the TABLE-level write throughput it had carried is published under
        // `L-3D8ED127` below, the code the recorded listing binds it to — so this code carries
        // the resource TAG plane that binding displaced rather than resolving to nothing. The
        // adjustability is this code's own published member, which the row it carries does not
        // change.
        quota("Max number of tags per resource", 50.0)
            .code("L-29E90199")
            .fixed()
            .describe("The maximum number of tags that a keyspace or table can have."),
        // The ACCOUNT-level write throughput of PROVISIONED tables, which the recorded
        // listing publishes under THIS code at 80,000 under the name that states the capacity
        // mode the default applies in. Keyspaces words this plane OUTSIDE the
        // allocated-to voice of [`throughput`]: its sentence states the AGGREGATE capacity
        // units allocated FOR THE ACCOUNT per region and the one capacity mode they apply in,
        // and then refers the reader to the service's quotas page. The table-level write
        // throughput this code had carried is published under `L-29E90199` above, the code
        // this binding vacated.
        quota(
            "Account-level write throughput quota (Provisioned mode)",
            80_000.0,
        )
        .code("L-2C5B14BD")
        .describe(&with_quotas_reference(
            "The maximum number of aggregate write capacity units (WCUs) allocated for the \
             account per region; applicable only for tables in provisioned read/write \
             capacity mode.",
        )),
        // UNSOURCED BINDING: no source names the quota Keyspaces publishes under
        // `L-2FC1B9A1` — the KEYSPACES of a Region it had carried are published under
        // `L-677FFD22`, the code the recorded listing binds them to — so this code carries the
        // multi-Region replica plane that chain displaced, at the limit and in the words that
        // plane is published with, rather than resolving to nothing.
        quota("Max number of multi-Region replicas per table", 6.0)
            .code("L-2FC1B9A1")
            .describe("The maximum number of Regions that a table can be replicated to."),
        // The PARTITION-KEY size, which the recorded listing publishes under THIS code, in
        // bytes and as NOT adjustable — the adjustability is this code's own published
        // member, which the row it carries does not change. Its sentence is the one that
        // listing states for the plane: Keyspaces words the partition key as the COMPOUND
        // key rather than as the columns it combines, names the metadata overhead each column
        // INCLUDED IN it adds, and closes with the service's quotas-page reference — the same
        // three parts the clustering-key row above carries, in this plane's own words.
        quota("Max partition key size", 2048.0)
            .code("L-324B5396")
            .unit("Bytes")
            .fixed()
            .describe(&with_quotas_reference(
                "The maximum size of the compound partition key. Up to 3 bytes of additional \
                 storage are added to the raw size of each column included in the partition \
                 key for metadata.",
            )),
        // The TABLE-level WRITE throughput, which the recorded listing publishes under THIS
        // code at 40,000 with the sentence it states for the plane — the throughput voice of
        // [`throughput`] around the plane this row is allocated to, which this row words as a
        // table PER REGION. The resource TAG plane this code had carried is published under
        // `L-29E90199` above, the code this binding vacated. The adjustability is this code's
        // own published member, which the row it carries does not change.
        throughput(
            "L-3D8ED127",
            "Table-level write throughput quota",
            40_000.0,
            false,
            "a table per region",
        ),
        // The data POINT-IN-TIME RECOVERY may restore, which the recorded listing publishes
        // under THIS code, measures in TERABYTES, publishes at five and words with the
        // sentence it states for the plane — the window the restore is bounded by included.
        // The tables of a Region this code had carried name no code any source available here
        // states, so they are published under no row (see the module header).
        quota(
            "Max amount of data restored using Point-in-time Recovery (PITR)",
            5.0,
        )
        .code("L-4C49F3DB")
        .unit("Terabytes")
        .describe(
            "The maximum size of data that can be restored using PITR within 24 hours.",
        ),
        // The TOTAL IMPORT SOURCE size: the data an import from Amazon S3 may read, which
        // the recorded listing publishes under THIS code, measures in TERABYTES rather
        // than in the megabytes the static-data plane this code had carried is measured in,
        // and words as the source data of ALL the concurrent import operations of the
        // account's Region plane. The static data of a logical partition that binding
        // displaced is published under `L-5823D982`.
        quota("Max total import source size from Amazon S3", 15.0)
            .code("L-50DCCF0B")
            .unit("Terabytes")
            .describe(
                "The maximum total size of source data across all concurrent import \
                 operations per account per region.",
            ),
        // The STATIC DATA of ONE LOGICAL PARTITION, which the recorded listing publishes
        // under THIS code: the aggregate size of a partition's static columns, measured in
        // MEGABYTES like the row and single-column sizes of the same data model. The columns
        // of one table this code had carried name no code any source available here states,
        // so they are published under no row (see the module header).
        quota("Max static data per logical partition", 1.0)
            .code("L-5823D982")
            .unit("Megabytes")
            .fixed()
            .describe(&with_quotas_detail_reference(
                "The maximum aggregate size of static data in a logical partition.",
            )),
        // The change-data-capture plane's write ceiling. Keyspaces publishes it OUTSIDE the
        // throughput voice of the table and account planes: its sentence states the capacity
        // of a CDC-enabled table and the one capacity mode the default applies in, and
        // refers the reader to no page.
        quota(
            "Max write capacity for a table using change-data-capture (CDC)",
            40_000.0,
        )
        .code("L-6632AD49")
        .describe(
            "The maximum write capacity for Amazon Keyspaces tables with CDC enabled. This \
             default quota only applies to tables in provisioned read/write capacity mode.",
        ),
        // The row-size ceiling, which the recorded listing publishes as one that CANNOT be
        // raised, unlike the sizes and depths of the data model around it.
        quota("Max row size", 1.0)
            .code("L-66AD5703")
            .unit("Megabytes")
            .fixed()
            .describe(&with_quotas_detail_reference(
                "The maximum size of a row, excluding static column data.",
            )),
        // The IMPORT plane: the Amazon S3 objects one import operation may read, which
        // Keyspaces publishes under this code.
        quota("Max S3 objects per import from Amazon S3", 50_000.0)
            .code("L-66D0104D")
            .fixed()
            .describe("The maximum number of Amazon S3 objects per import operation."),
        // The KEYSPACES of one Region, which the recorded listing publishes under THIS code:
        // at 256, as a bare count (`Unit` `None`), under the name that states the plane they
        // are counted on and with the sentence it states for that plane. The Time-to-Live
        // ceiling this code had carried names no code any source available here states, so it
        // is published under no row (see the module header).
        quota("Keyspaces per region", 256.0)
            .code("L-677FFD22")
            .describe("The maximum number of keyspaces that can be created per region."),
        quota("Max number of UDTs per AWS Region", 256.0)
            .code("L-7A88D508")
            .describe(
                "The maximum number of UDTs that can be created per region across all \
                 keyspaces.",
            ),
        // The data ONE add-Region operation may restore, which the recorded listing publishes
        // under THIS code, measures in TERABYTES and words as the data restored
        // CONCURRENTLY by those operations. The nested-UDT depth this code had carried names
        // no code any source available here states, so it is published under no row (see the
        // module header).
        quota("Max amount of data restored using add Region operations", 10.0)
            .code("L-7F2EAE05")
            .unit("Terabytes")
            .describe(
                "The maximum size of data that can be concurrently restored by add Region \
                 operations.",
            ),
        // The UDT NAME length, which Keyspaces publishes under this code and counts in
        // CHARACTERS, so the row states no unit of its own. The recorded listing states the
        // name it is published under.
        quota("Max UDT name length", 48.0)
            .code("L-964C49BD")
            .describe("The maximum number of characters in the UDT name."),
        quota("Max number of UDTs per table", 50.0)
            .code("L-96FEFC6D")
            .describe("The maximum number of UDTs that a table can reference."),
        // UNSOURCED BINDING: no source names the quota Keyspaces publishes under
        // `L-BF48748A` — the UDT-name length it had carried is published under
        // `L-964C49BD` — so the code carries the UDT plane that binding displaced rather
        // than resolving to nothing.
        quota("Max number of fields per UDT", 100.0)
            .code("L-BF48748A")
            .describe("The maximum number of fields supported for a UDT."),
        // The DIRECT PARENT UDTs of one UDT, which the recorded listing publishes under THIS
        // code at ten — the other side of the nesting relationship whose child plane is
        // published under `L-F90953AC`. Its own sentence is not among the data available here,
        // so the row carries the UDT-nesting class's wording with the plane its own name states
        // (the sentence `L-F90953AC` states for the child side of the same relationship),
        // marked here rather than cited. The multi-Region replicas this code had carried are
        // published under `L-2FC1B9A1` above, the code this binding chain vacated.
        quota("Max amount of direct parent UDTs per UDT", 10.0)
            .code("L-C63C913D")
            .describe("The maximum number of parent UDTs supported for a UDT."),
        // The size of ONE Amazon S3 OBJECT an import operation may read, which the recorded
        // listing publishes under THIS code: under the name that states the plane it bounds,
        // measured in GIGABYTES at a hundred of them, with the sentence it states for the
        // plane. The single-column value size this code had carried is left with no code of its
        // own and is therefore published under no row (see the module header).
        quota("Max S3 object size for import from Amazon S3", 100.0)
            .code("L-D5E49767")
            .unit("Gigabytes")
            .fixed()
            .describe(
                "The maximum size of a single Amazon S3 object in an import operation.",
            ),
        // The SCHEMA size, which the recorded listing publishes under THIS code in BYTES at
        // 358,400 — the one plane of this data model Keyspaces measures in bytes beside the
        // clustering- and partition-key sizes — with the sentence it states for the plane: the
        // size FOR a table schema, closed with the service's quotas-page reference. The CQL
        // statements of one batch this code had carried are left with no code of their own and
        // are therefore published under no row (see the module header).
        quota("Max Schema size", 358_400.0)
            .code("L-E08A04C1")
            .unit("Bytes")
            .fixed()
            .describe(&with_quotas_reference("The maximum size for a table schema.")),
        quota("Max number of partition keys per IN clause", 100.0)
            .code("L-E7DB0CFF")
            .describe("The maximum number of partition keys supported in an IN clause."),
        // The concurrent RESTORE plane of point-in-time recovery: the table restores PITR may
        // run at once, which the recorded listing publishes under THIS code at four with the
        // sentence it states for the plane — Keyspaces words this one as a count PER
        // SUBSCRIBER and states the figure in the sentence itself, closing with no full stop.
        // The simultaneous CQL connections this code had carried name no code any source
        // available here states, so they are published under no row (see the module header).
        quota(
            "Max concurrent table restores using Point-in-time Recovery (PITR)",
            4.0,
        )
        .code("L-F41E662B")
        .describe(
            "The maximum number of concurrent table restores using PITR per subscriber is 4",
        ),
        quota("Max amount of direct child UDTs per UDT", 10.0)
            .code("L-F90953AC")
            .describe("The maximum number of child UDTs supported for a UDT."),
        // The concurrent IMPORT plane, which the recorded listing publishes under THIS code
        // with the sentence it states for the plane. The partition-key column count this
        // code had carried names no code any source available here states, so it is
        // published under no row (see the module header).
        quota("Max concurrent imports from Amazon S3", 10.0)
            .code("L-FDBA801F")
            .describe(
                "The maximum number of concurrent import operations per account per region.",
            ),
    ]
}
