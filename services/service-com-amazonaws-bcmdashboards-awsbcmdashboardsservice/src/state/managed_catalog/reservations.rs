// SPDX-License-Identifier: CC0-1.0

//! The panels the `Reservations` entry publishes.
//!
//! Recorded here are: the thirteen `WidgetId`s this entry publishes; the EC2
//! cost-by-instance-type panel in full — its published title and description, its wider
//! layout, its `BAR` graph of unblended cost and the `costAndUsage` query grouped by instance
//! type over the EC2 services; the EC2 reservation-coverage and reservation-utilization
//! panels' published descriptions, their wider layout and the one `SERVICE` value each is
//! narrowed to; the RDS cost-by-instance-type panel in full (a `BAR` graph of unblended
//! cost over a MONTHLY `costAndUsage` query grouped by instance type and narrowed to the
//! relational-database charge, and NOT a coverage query); the Redshift cost-by-instance-type
//! panel in full (its published title and description, its `INSTANCE_TYPE` grouping and the
//! one `SERVICE` value it is narrowed to) and the Redshift reservation-coverage panel in full
//! (its published title and description and the one `SERVICE` value it is narrowed to); the
//! OpenSearch cost-by-instance-type panel in full (its published title and description, its
//! `BAR` graph of unblended cost, its `INSTANCE_TYPE` grouping and the one `SERVICE` value it
//! is narrowed to); the OpenSearch reservation-coverage panel in full (its published title
//! and description, the one `SERVICE` value it is narrowed to and its grouping by nothing);
//! and the MemoryDB and ElastiCache cost panels and the MemoryDB reservation-coverage panel
//! in full, each narrowed to the one charge its reservations are sold for. Four of this
//! entry's panels are the EC2 and database reservation panels the catalog also publishes on
//! the dashboard of the spend they cover, so they are defined once in
//! [`super::shared_panels`].
//!
//! What the record shows this entry publishing is one cost panel and one coverage panel per
//! charge a reservation is sold for, beside the EC2 utilization panel: the charge each pair
//! names is the panel's scope, and the cost one reads it instance type by instance type. Every
//! panel of this entry is therefore a published one — the record spells each of them out.

use crate::ops::types::Widget;

use super::panels::{
    dimension_filter, graph_display, monthly_cost, reservation_coverage, table_display,
    trailing_year, wide_panel, DIMENSION_INSTANCE_TYPE, DIMENSION_SERVICE, METRIC_UNBLENDED_COST,
    PANEL_WIDTH_WIDE, VISUAL_TYPE_BAR,
};
use super::scopes::{
    EC2_SERVICES, ELASTICACHE_SERVICE, MEMORYDB_SERVICE, OPENSEARCH_SERVICE, RDS_SERVICE,
    REDSHIFT_SERVICE,
};
use super::shared_panels::{
    ec2_reservation_coverage, ec2_reservation_utilization, elasticache_reservation_coverage,
    rds_reservation_coverage,
};

/// The published `WidgetId`s of this entry's own panels, from its recorded detail read.
const WIDGET_ID_EC2_COST_PER_INSTANCE_TYPE: &str = "77e82a3edc9e977a00c56ba2e80842af";
const WIDGET_ID_RDS_COST_PER_INSTANCE_TYPE: &str = "c9f6e32918eb4dac492753fcaead75d4";
const WIDGET_ID_MEMORYDB_COST_PER_INSTANCE_TYPE: &str = "539c389259acdcf07bec62ac4161446e";
const WIDGET_ID_MEMORYDB_RESERVATION_COVERAGE: &str = "ad7743135629887f412539aba11687a7";
const WIDGET_ID_OPENSEARCH_COST_PER_INSTANCE_TYPE: &str = "c1cf6a66575e56af84757e176f34bf0e";
const WIDGET_ID_ELASTICACHE_COST_PER_INSTANCE_TYPE: &str = "cea32ea06a810136bfe98f419c077616";
const WIDGET_ID_OPENSEARCH_RESERVATION_COVERAGE: &str = "dbd67a9ddce0bf151bc13d92f6d64170";
const WIDGET_ID_REDSHIFT_RESERVATION_COVERAGE: &str = "e405c05549af8c0591a81d7d63f10c24";
const WIDGET_ID_REDSHIFT_COST_PER_INSTANCE_TYPE: &str = "e5c0db177b28e60f14ff86415df385fb";

/// The thirteen panels this entry publishes.
pub(super) fn widgets() -> Vec<Widget> {
    let ec2 = || dimension_filter(DIMENSION_SERVICE, &EC2_SERVICES);
    let opensearch = || dimension_filter(DIMENSION_SERVICE, &OPENSEARCH_SERVICE);
    let memorydb = || dimension_filter(DIMENSION_SERVICE, &MEMORYDB_SERVICE);
    vec![
        // The cost of the usage a reservation applies to, instance type by instance type:
        // one panel per charge a Reserved Instance is sold for.
        wide_panel(
            WIDGET_ID_EC2_COST_PER_INSTANCE_TYPE,
            "EC2 Cost By Instance Type",
            "Monthly unblended EC2 cost by instance type.",
            PANEL_WIDTH_WIDE,
            monthly_cost(
                METRIC_UNBLENDED_COST,
                &[DIMENSION_INSTANCE_TYPE],
                Some(ec2()),
            ),
            graph_display(METRIC_UNBLENDED_COST, VISUAL_TYPE_BAR),
        ),
        wide_panel(
            WIDGET_ID_RDS_COST_PER_INSTANCE_TYPE,
            "RDS Cost By Instance Type",
            "Monthly unblended RDS cost by instance type.",
            PANEL_WIDTH_WIDE,
            monthly_cost(
                METRIC_UNBLENDED_COST,
                &[DIMENSION_INSTANCE_TYPE],
                Some(dimension_filter(DIMENSION_SERVICE, &RDS_SERVICE)),
            ),
            graph_display(METRIC_UNBLENDED_COST, VISUAL_TYPE_BAR),
        ),
        wide_panel(
            WIDGET_ID_REDSHIFT_COST_PER_INSTANCE_TYPE,
            "Redshift Cost By Instance Type",
            "Monthly unblended Redshift cost by instance type.",
            PANEL_WIDTH_WIDE,
            monthly_cost(
                METRIC_UNBLENDED_COST,
                &[DIMENSION_INSTANCE_TYPE],
                Some(dimension_filter(DIMENSION_SERVICE, &REDSHIFT_SERVICE)),
            ),
            graph_display(METRIC_UNBLENDED_COST, VISUAL_TYPE_BAR),
        ),
        // The fourth charge a reservation is sold for: the search-and-analytics one, read
        // instance type by instance type like the three above it.
        wide_panel(
            WIDGET_ID_OPENSEARCH_COST_PER_INSTANCE_TYPE,
            "OpenSearch Cost By Instance Type",
            "Monthly unblended OpenSearch cost by instance type.",
            PANEL_WIDTH_WIDE,
            monthly_cost(
                METRIC_UNBLENDED_COST,
                &[DIMENSION_INSTANCE_TYPE],
                Some(opensearch()),
            ),
            graph_display(METRIC_UNBLENDED_COST, VISUAL_TYPE_BAR),
        ),
        wide_panel(
            WIDGET_ID_MEMORYDB_COST_PER_INSTANCE_TYPE,
            "MemoryDB Cost By Instance Type",
            "Monthly unblended MemoryDB cost by instance type.",
            PANEL_WIDTH_WIDE,
            monthly_cost(
                METRIC_UNBLENDED_COST,
                &[DIMENSION_INSTANCE_TYPE],
                Some(memorydb()),
            ),
            graph_display(METRIC_UNBLENDED_COST, VISUAL_TYPE_BAR),
        ),
        wide_panel(
            WIDGET_ID_ELASTICACHE_COST_PER_INSTANCE_TYPE,
            "ElastiCache Cost By Instance Type",
            "Monthly unblended ElastiCache cost by instance type.",
            PANEL_WIDTH_WIDE,
            monthly_cost(
                METRIC_UNBLENDED_COST,
                &[DIMENSION_INSTANCE_TYPE],
                Some(dimension_filter(DIMENSION_SERVICE, &ELASTICACHE_SERVICE)),
            ),
            graph_display(METRIC_UNBLENDED_COST, VISUAL_TYPE_BAR),
        ),
        // The coverage readings: how much of the eligible usage the reservations cover,
        // overall and broken down, each a `reservationCoverage` query drawn as a table. A
        // coverage reading is only defined over usage a reservation is sold for, so each is
        // narrowed to that charge rather than run over the whole bill.
        wide_panel(
            WIDGET_ID_REDSHIFT_RESERVATION_COVERAGE,
            "Redshift Reservation Coverage",
            "Shows percentage of eligible Redshift usage covered by Reserved Instances.",
            PANEL_WIDTH_WIDE,
            reservation_coverage(
                trailing_year(),
                &[],
                Some(dimension_filter(DIMENSION_SERVICE, &REDSHIFT_SERVICE)),
            ),
            table_display(),
        ),
        // The coverage reading of the search-and-analytics charge: the record shows it
        // narrowed to that one charge and grouped by nothing, so it reports the covered share
        // of the whole eligible OpenSearch usage.
        wide_panel(
            WIDGET_ID_OPENSEARCH_RESERVATION_COVERAGE,
            "OpenSearch Reservation Coverage",
            "Shows percentage of eligible OpenSearch usage covered by Reserved Instances.",
            PANEL_WIDTH_WIDE,
            reservation_coverage(trailing_year(), &[], Some(opensearch())),
            table_display(),
        ),
        wide_panel(
            WIDGET_ID_MEMORYDB_RESERVATION_COVERAGE,
            "MemoryDB Reservation Coverage",
            "Shows percentage of eligible MemoryDB usage covered by Reserved Instances.",
            PANEL_WIDTH_WIDE,
            reservation_coverage(trailing_year(), &[], Some(memorydb())),
            table_display(),
        ),
        // The reservation panels this entry shares with the dashboards of the spend the
        // reservations cover.
        ec2_reservation_utilization(),
        ec2_reservation_coverage(),
        rds_reservation_coverage(),
        elasticache_reservation_coverage(),
    ]
}
