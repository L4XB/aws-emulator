// SPDX-License-Identifier: CC0-1.0

//! The panels the catalog publishes on MORE THAN ONE dashboard.
//!
//! A panel's `WidgetId` is the identity of the panel itself, not of its place on a
//! dashboard: the recorded catalog publishes the same id on two entries wherever both show
//! the same reading — the EC2 reservation panels appear on the compute dashboard and on the
//! reservation one, the database reservation panels on the database dashboard and on the
//! reservation one, and the commitment-utilization panels on the dashboard of the spend they
//! cover and on the Savings Plans one. Each of those panels is therefore defined HERE once
//! and listed by both entries, so the two reads of it cannot drift apart.
//!
//! One of them the record shows published with the SCOPE of the dashboard carrying it: the
//! compute commitment-utilization panel reports both kinds of plan sold for compute usage on
//! the compute entry, and the compute kind alone on the Savings Plans entry, where the panel
//! for each other kind reads beside it. Its id, title and layout are the same on both, so the
//! one definition below takes that scope from the entry publishing it.
//!
//! Every panel here reports a COMMITMENT rather than a bill, so each runs the
//! `QueryParameters` member for that reading — `reservationCoverage`,
//! `reservationUtilization` or `savingsPlansUtilization` — narrowed to the commitment it
//! reports: a reservation panel to the ONE service charge the reservation is sold for, and a
//! Savings Plans utilization panel to the KINDS of plan by the `SAVINGS_PLANS_TYPE` dimension.
//! Each is drawn as a table, across twice the narrow span. The recorded descriptions, the
//! one-value EC2 filter and the recorded plan-type filters below are the record's; see the
//! entry modules for which of each panel's members the record spells out.

use crate::ops::types::Widget;

use super::panels::dimension_filter;
use super::panels::{
    reservation_coverage, reservation_utilization, savings_plans_utilization, table_display,
    trailing_year, wide_panel, DIMENSION_SAVINGS_PLANS_TYPE, DIMENSION_SERVICE, PANEL_WIDTH_WIDE,
};
use super::scopes::{
    EC2_COMPUTE_SERVICE, ELASTICACHE_SERVICE, RDS_SERVICE, SAVINGS_PLANS_TYPE_COMPUTE,
    SAVINGS_PLANS_TYPE_COMPUTE_AND_EC2_INSTANCE, SAVINGS_PLANS_TYPE_DATABASE,
};

/// The published `WidgetId` of each panel this module defines, carried by every entry that
/// publishes it.
pub(super) const WIDGET_ID_EC2_RESERVATION_COVERAGE: &str = "c5465ef3f521aa1c1be28b07625cff5d";
pub(super) const WIDGET_ID_EC2_RESERVATION_UTILIZATION: &str = "083532331e8f5e5e1487aa7ae50c74f7";
pub(super) const WIDGET_ID_RDS_RESERVATION_COVERAGE: &str = "51f0badeb0ddc3d0e5a76fdc7baa53b8";
pub(super) const WIDGET_ID_ELASTICACHE_RESERVATION_COVERAGE: &str =
    "fb17570c6dda591b0e782b79fbb56440";
pub(super) const WIDGET_ID_COMPUTE_SAVINGS_PLANS_UTILIZATION: &str =
    "434a31f03b942d9ce04a675c01c0a6f3";
pub(super) const WIDGET_ID_DATABASE_SAVINGS_PLANS_UTILIZATION: &str =
    "4e40df2d0f9cb3ac7abb5d3688003be8";

/// The share of the eligible EC2 usage that reservations cover, as a table.
///
/// This panel's configuration is the recorded one: its published description, its wider
/// layout, and a `reservationCoverage` query reporting cost and hours, monthly over the
/// trailing year, narrowed to the EC2 compute charge, drawn as a table.
pub(super) fn ec2_reservation_coverage() -> Widget {
    wide_panel(
        WIDGET_ID_EC2_RESERVATION_COVERAGE,
        "EC2 Reservation Coverage",
        "Shows percentage of eligible EC2 usage covered by Reserved Instances.",
        PANEL_WIDTH_WIDE,
        reservation_coverage(
            trailing_year(),
            &[],
            Some(dimension_filter(DIMENSION_SERVICE, &EC2_COMPUTE_SERVICE)),
        ),
        table_display(),
    )
}

/// How far the EC2 reservations the account holds are used, as a table.
///
/// Recorded: its published description, its wider layout, and that its
/// `reservationUtilization` query is narrowed to the one EC2 compute charge.
pub(super) fn ec2_reservation_utilization() -> Widget {
    wide_panel(
        WIDGET_ID_EC2_RESERVATION_UTILIZATION,
        "EC2 Reservation Utilization",
        "Shows whether purchased EC2 Reserved Instances are being fully used.",
        PANEL_WIDTH_WIDE,
        reservation_utilization(
            trailing_year(),
            &[],
            Some(dimension_filter(DIMENSION_SERVICE, &EC2_COMPUTE_SERVICE)),
        ),
        table_display(),
    )
}

/// The share of the eligible relational-database usage that reservations cover, as a table.
///
/// A reservation is sold for ONE service's usage, so a coverage panel is narrowed to that
/// one charge rather than to every service the dashboard publishing it covers.
pub(super) fn rds_reservation_coverage() -> Widget {
    wide_panel(
        WIDGET_ID_RDS_RESERVATION_COVERAGE,
        "RDS Reservation Coverage",
        "Shows percentage of eligible RDS usage covered by Reserved Instances.",
        PANEL_WIDTH_WIDE,
        reservation_coverage(
            trailing_year(),
            &[],
            Some(dimension_filter(DIMENSION_SERVICE, &RDS_SERVICE)),
        ),
        table_display(),
    )
}

/// The share of the eligible in-memory-cache usage that reserved nodes cover, as a table:
/// the second reservable database charge the catalog publishes a coverage panel for.
pub(super) fn elasticache_reservation_coverage() -> Widget {
    wide_panel(
        WIDGET_ID_ELASTICACHE_RESERVATION_COVERAGE,
        "ElastiCache Reservation Coverage",
        "Shows percentage of eligible ElastiCache usage covered by Reserved Instances.",
        PANEL_WIDTH_WIDE,
        reservation_coverage(
            trailing_year(),
            &[],
            Some(dimension_filter(DIMENSION_SERVICE, &ELASTICACHE_SERVICE)),
        ),
        table_display(),
    )
}

/// How far the Savings Plans that cover compute usage are used, as a table, as the SAVINGS
/// PLANS entry publishes that panel: narrowed to the compute kind of plan by the
/// `SAVINGS_PLANS_TYPE` dimension, beside that entry's panel for each other kind.
pub(super) fn compute_commitment_utilization_on_savings_plans_entry() -> Widget {
    compute_commitment_utilization_panel(
        "Shows whether purchased Compute Savings Plans are being fully used.",
        &SAVINGS_PLANS_TYPE_COMPUTE,
    )
}

/// The same panel as the COMPUTE entry publishes it: that dashboard reports the commitments
/// against the compute bill as a whole, so the record shows its panel narrowed to BOTH kinds
/// of plan sold for compute usage, and its description naming both.
pub(super) fn compute_commitment_utilization_on_compute_entry() -> Widget {
    compute_commitment_utilization_panel(
        "Shows whether purchased Compute and EC2 Instance Savings Plans are being fully used.",
        &SAVINGS_PLANS_TYPE_COMPUTE_AND_EC2_INSTANCE,
    )
}

/// The compute commitment-utilization panel, as the entry publishing it scopes it: the record
/// shows the same `WidgetId`, title and layout on both entries that publish it, each narrowed
/// to the kinds of plan THAT dashboard reports.
fn compute_commitment_utilization_panel(description: &str, plan_kinds: &[&str]) -> Widget {
    wide_panel(
        WIDGET_ID_COMPUTE_SAVINGS_PLANS_UTILIZATION,
        "Compute Savings Plans Utilization",
        description,
        PANEL_WIDTH_WIDE,
        savings_plans_utilization(
            trailing_year(),
            Some(dimension_filter(DIMENSION_SAVINGS_PLANS_TYPE, plan_kinds)),
        ),
        table_display(),
    )
}

/// How far the database Savings Plans the account holds are used, as a table, narrowed to
/// that kind of plan as the record shows it.
pub(super) fn database_savings_plans_utilization() -> Widget {
    wide_panel(
        WIDGET_ID_DATABASE_SAVINGS_PLANS_UTILIZATION,
        "Database Savings Plans Utilization",
        "Shows whether purchased Database Savings Plans are being fully used.",
        PANEL_WIDTH_WIDE,
        savings_plans_utilization(
            trailing_year(),
            Some(dimension_filter(
                DIMENSION_SAVINGS_PLANS_TYPE,
                &SAVINGS_PLANS_TYPE_DATABASE,
            )),
        ),
        table_display(),
    )
}
