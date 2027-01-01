// SPDX-License-Identifier: CC0-1.0

//! The order this service lists an enum's accepted values in when it refuses a
//! member for holding a value outside that set.
//!
//! WHICH values a refusal advertises is the model's: the value set of the enum
//! the member targets, or the wider set the service accepts on the wire where
//! there is one (`crate::state::ENROLLMENT_STATUS_WIRE_VALUES`). The ORDER they
//! are listed in is neither the order the model declares them in nor a sort of
//! them: the front door in front of this service holds the admissible values in a
//! hash table keyed on each value's own text and enumerates that table rather
//! than the type's declaration, so a set is listed in ascending bucket and a
//! bucket holding more than one value is read from the head each value was
//! pushed onto — the later-DECLARED of two colliding values first. That
//! derivation is the fleet's, not this service's
//! ([`::service_common::validation_message::hashed_enum_order`], whose doc states
//! the table's width, the chain direction and the recorded listings they come
//! from), and it is applied to EVERY enum of this model rather than to a list of
//! the ones a refusal has been recorded for: the order is computed from the
//! declared values themselves, so it belongs to the enumerated TYPE and not to a
//! member, an operation or a depth, and an enum the model gains is listed the
//! same way without anything being added here.
//!
//! The derivation reads the values in the order the MODEL declares them, which is
//! the order the boundary walk hands them over. It is the order of COLLIDING
//! values alone that depends on it, so a handler that judges a member against a
//! set it holds itself (`crate::service::not_in_enum`) hands that set over in the
//! service's own order, which for this model's two such sets is the same listing
//! either way (the unit tests below pin that).

/// `accepted` in the order this service lists it.
///
/// The one place the order is chosen, so the boundary walk's refusal and a
/// handler's own cannot list one enum two ways. Nothing about the CLAUSE moves:
/// the member path, the echoed value and the requirement's wording keep coming
/// from the one place that writes them (`crate::service::requirement`).
pub(super) fn listed<'v>(accepted: &'v [&str]) -> Vec<&'v str> {
    ::service_common::validation_message::hashed_enum_order(accepted)
}

#[cfg(test)]
mod tests {
    //! What the derivation answers for this model's enums, pinned against the
    //! listings this service's refusals are recorded carrying.

    use super::listed;

    /// One enum: its name, its values as the MODEL declares them, and the order
    /// this service lists them in.
    type Listing = (&'static str, &'static [&'static str], &'static [&'static str]);

    /// Every enum of this model that a refusal of this service is RECORDED
    /// listing, with the listing it carries — four whose listing differs from the
    /// declaration order and three it leaves alone, which is the same derivation
    /// answering both ways rather than a set of rows copied off the recordings.
    ///
    /// The declaration orders are the model's
    /// (`smithy_query(query="shape", shape="GranularityType,Order,PaymentOption,ImplementationEffort,Term,MemberAccountDiscountVisibility")`);
    /// the wire set is the service's own
    /// (`crate::state::ENROLLMENT_STATUS_WIRE_VALUES`).
    const RECORDED: &[Listing] = &[
        (
            "GranularityType",
            &["Daily", "Monthly"],
            &["Monthly", "Daily"],
        ),
        // Two values that share a bucket, so this row pins the chain direction:
        // the later-declared value is listed first.
        ("Order", &["Asc", "Desc"], &["Desc", "Asc"]),
        // Three values, all three sharing one bucket.
        (
            "PaymentOption",
            &["AllUpfront", "PartialUpfront", "NoUpfront"],
            &["NoUpfront", "PartialUpfront", "AllUpfront"],
        ),
        (
            "ImplementationEffort",
            &["VeryLow", "Low", "Medium", "High", "VeryHigh"],
            &["High", "Low", "Medium", "VeryHigh", "VeryLow"],
        ),
        ("Term", &["OneYear", "ThreeYears"], &["OneYear", "ThreeYears"]),
        (
            "MemberAccountDiscountVisibility",
            &["All", "None"],
            &["All", "None"],
        ),
        (
            "the EnrollmentStatus wire set",
            &["Active", "Inactive", "Failed"],
            &["Active", "Inactive", "Failed"],
        ),
        // The widest set of this model, and the one whose listing the
        // derivation re-orders most: eight of its thirty-two values share a
        // bucket with another, so this row pins the chain direction over the
        // order the wire enum declares them in
        // (`crate::state::RESOURCE_TYPE_WIRE_VALUES`).
        (
            "the ResourceType wire set",
            crate::state::RESOURCE_TYPE_WIRE_VALUES,
            &[
                "EcsService",
                "DocumentDBCluster",
                "ElastiCacheReservedInstances",
                "Ec2ReservedInstances",
                "NatGateway",
                "OpenSearchReservedInstances",
                "RedshiftReservedInstances",
                "ElastiCacheCluster",
                "DynamoDBTable",
                "RdsDbInstanceStorage",
                "ComputeSavingsPlans",
                "RedshiftCluster",
                "SageMakerSavingsPlans",
                "Ec2Instance",
                "DynamoDbReservedCapacity",
                "ApplicationELB",
                "DatabaseSavingsPlans",
                "SageMakerEndpoint",
                "NetworkELB",
                "EMRCluster",
                "EbsVolume",
                "RdsDbInstance",
                "MSKCluster",
                "RdsReservedInstances",
                "OpenSearchDomain",
                "MemoryDbReservedInstances",
                "Ec2InstanceSavingsPlans",
                "MemoryDBCluster",
                "Ec2AutoScalingGroup",
                "WorkSpaces",
                "AuroraDbClusterStorage",
                "LambdaFunction",
            ],
        ),
    ];

    /// Enums of this model no refusal is recorded listing, whose listing follows
    /// from the same derivation: it is a property of the TYPE, so these need no
    /// recording and no row anywhere in the service.
    const DERIVED: &[Listing] = &[
        (
            "ActionType",
            &[
                "Rightsize",
                "Stop",
                "Upgrade",
                "PurchaseSavingsPlans",
                "PurchaseReservedInstances",
                "MigrateToGraviton",
                "Delete",
                "ScaleIn",
            ],
            &[
                "Stop",
                "Delete",
                "ScaleIn",
                "MigrateToGraviton",
                "PurchaseSavingsPlans",
                "PurchaseReservedInstances",
                "Upgrade",
                "Rightsize",
            ],
        ),
        (
            "Source",
            &["ComputeOptimizer", "CostExplorer"],
            &["CostExplorer", "ComputeOptimizer"],
        ),
        (
            "SavingsEstimationMode",
            &["BeforeDiscounts", "AfterDiscounts"],
            &["BeforeDiscounts", "AfterDiscounts"],
        ),
        ("SummaryMetrics", &["SavingsPercentage"], &["SavingsPercentage"]),
    ];

    /// The listing of a value set is the one this service's refusals carry, for
    /// every enum a refusal is recorded for and for the enums no refusal is
    /// recorded for alike.
    #[test]
    fn every_value_set_is_listed_as_this_service_lists_it() {
        for (name, declared, expected) in RECORDED.iter().chain(DERIVED) {
            let answered = listed(declared);
            assert_eq!(
                answered, *expected,
                "case {name:?}: expected the listing {expected:?}, got {answered:?}"
            );
        }
    }

    /// A listing holds exactly the declared values, once each: only the order
    /// moves, so a refusal still advertises the set the member admits.
    #[test]
    fn a_listing_re_orders_the_declared_values_and_nothing_else() {
        for (name, declared, _) in RECORDED.iter().chain(DERIVED) {
            let mut held: Vec<&str> = listed(declared);
            let mut wanted: Vec<&str> = declared.to_vec();
            held.sort_unstable();
            wanted.sort_unstable();
            assert_eq!(
                held, wanted,
                "case {name:?}: expected the declared values {wanted:?}, got {held:?}"
            );
        }
    }

    /// The two value sets a HANDLER of this service judges a member against are
    /// listed the same way whichever order they arrive in, so the refusal a
    /// handler raises states the set exactly as the boundary walk's does.
    ///
    /// Neither set holds two values that share a bucket, which is the only thing
    /// the arrival order decides; a set that did would have to reach the clause
    /// in the model's declaration order.
    #[test]
    fn a_handler_held_set_is_listed_the_same_whichever_order_it_arrives_in() {
        for arrival in [
            crate::state::ENROLLMENT_STATUS_WIRE_VALUES,
            crate::ops::types::shared_types::GRANULARITY_TYPE_VALUES,
        ] {
            let mut reversed: Vec<&str> = arrival.to_vec();
            reversed.reverse();
            let mut sorted: Vec<&str> = arrival.to_vec();
            sorted.sort_unstable();
            let presented = listed(arrival);
            for order in [reversed, sorted] {
                let answered = listed(&order);
                assert_eq!(
                    answered, presented,
                    "case {arrival:?} arriving as {order:?}: expected the listing {presented:?}, \
                     got {answered:?}"
                );
            }
        }
    }
}
