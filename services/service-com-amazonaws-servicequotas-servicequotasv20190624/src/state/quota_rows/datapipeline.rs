// SPDX-License-Identifier: CC0-1.0

//! AWS Data Pipeline's published default-quota catalog.

use super::*;

/// One UTF-8 BYTE-SIZE plane of a pipeline definition: how many UTF-8 bytes one part of a
/// definition may hold.
///
/// Every member of such a row but the part's own name is the same across the class — the
/// count is unitless (the measure is stated in the quota's own name, so the listing
/// reports no byte unit), the quota is published as NOT adjustable, the name is
/// `Number of UTF8 bytes per <part>` and the sentence is the one this service publishes for
/// the class, which states the maximum around that same part — so one constructor fills it
/// and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of this service code, which states that name
/// and that sentence for the class's per-field row, with only the part differing between
/// the rows of the class.
fn utf8_bytes_plane(code: &str, part: &str, bytes: f64) -> QuotaRow {
    quota(format!("Number of UTF8 bytes per {part}"), bytes)
        .code(code)
        .fixed()
        .describe(&format!("The maximum number of UTF8 bytes per {part}."))
}

/// AWS Data Pipeline's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `datapipeline` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, the
/// sentence AWS publishes for it where that listing states one, its limit, its unit and
/// its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, with the members that
/// listing states for it — the `Period` of the one plane this service publishes as a RATE
/// included, since without it a client cannot tell a rate from a plain count. The other
/// quotas that listing carries — the ones under a code whose published name and limit no
/// source available here states — are left to the default-quota-set gap rather than
/// published under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the
/// rest of that service's catalog.
pub(in crate::state) fn datapipeline_quotas() -> Vec<QuotaRow> {
    vec![
        // The FIELD-size planes of a pipeline definition, counted in UTF-8 bytes: one per
        // part of a definition the service publishes a size for, both built by the one
        // class constructor.
        utf8_bytes_plane("L-F1DEF7D4", "field", 10_240.0),
        utf8_bytes_plane("L-064F8D6F", "field name or identifier", 256.0),
        // The ACTIVE-INSTANCE plane of one pipeline object, which AWS publishes as
        // adjustable — the one row of this service published that way — with the counted
        // sentence that names the per-object plane.
        quota("Number of active instances per object", 5.0)
            .code("L-38666D85")
            .describe("The maximum number of active instances per object."),
        // The PIPELINE plane of the account: how many pipelines a caller may create, which
        // AWS publishes as adjustable, with the sentence the recorded listing states under
        // its code.
        quota("Number of pipelines you can create", 100.0)
            .code("L-F826FAFA")
            .describe("The maximum number of pipelines that you can create."),
        // The STRUCTURE planes of one pipeline object: the fields it may carry and the
        // roll-ups it may gather, both published as NOT adjustable the way this service
        // publishes the other structural planes of a definition (the byte-size class
        // above), and both with the counted sentence the recorded listing states under
        // their own codes. The field count is the figure AWS's published Data Pipeline
        // limits state for that same plane.
        quota("Number of fields per object", 50.0)
            .code("L-3CF04A5A")
            .fixed()
            .describe("The maximum number of fields per object."),
        quota("Number of roll-ups into a single object", 32.0)
            .code("L-1DC02F93")
            .fixed()
            .describe("The maximum number of roll-ups into a single object."),
        // The one plane this service publishes as a RATE: the instances one object may be
        // instantiated into per window. The window is part of the quota — the name states
        // the plane but not the five minutes it is counted over — and its own published
        // sentence names that window too.
        quota("Rate of creation of an instance from an object", 1.0)
            .code("L-D6EAA5E9")
            .fixed()
            .period(5, "MINUTE")
            .describe("The rate of creation of an instance from an object per 5 minutes."),
        // The RETRY and SCHEDULING floors this service publishes beside its size planes:
        // the delay it waits between two attempts, the attempts one task makes, and the
        // shortest interval a pipeline may be scheduled at. All three are published as NOT
        // adjustable and unitless — each name states its own measure, in minutes where the
        // plane is a duration — and each carries the sentence AWS publishes under its own
        // code, worded around the floor it states rather than a count.
        quota("Minimum delay between retry attempts in minutes", 2.0)
            .code("L-FB27F190")
            .fixed()
            .describe("The minimum delay between retry attempts in minutes."),
        quota("Retries of a pipeline activity per task", 5.0)
            .code("L-6F30EEA5")
            .fixed()
            .describe("The maximum number of retries of a pipeline activity per task."),
        quota("Minimum scheduling interval in minutes", 15.0)
            .code("L-8BA2F77F")
            .fixed()
            .describe("The minimum scheduling interval in minutes."),
    ]
}
