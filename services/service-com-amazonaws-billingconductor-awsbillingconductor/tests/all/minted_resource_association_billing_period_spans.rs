// SPDX-License-Identifier: CC0-1.0

//! The billing period stretches a MINTED resource association holds, end to end over the
//! wire: `CreateBillingGroup` -> `CreateCustomLineItem` (-> `DeleteCustomLineItem`) ->
//! `CreateCustomLineItem` with `ChargeDetails.Percentage.AssociatedValues` /
//! `BatchAssociateResourcesToCustomLineItem` -> `ListCustomLineItems` /
//! `ListResourcesAssociatedToCustomLineItem`.
//!
//! RULE: an association record is in effect over the fewest disjoint ascending stretches
//! of billing periods that cover exactly the periods the call put it in effect in, and
//! over at most `MAX_BILLING_PERIOD_SPANS` of them — ONE bound on the stretches a store
//! holds, whether the call MINTS the record or widens one the item already holds. So a
//! mint is ONE record however many stretches the periods it is in effect over come to, and
//! a mint whose stretches would come to more than that many is refused and writes nothing.
//!
//! Both calls that mint such a record are driven here: the create, whose
//! `AssociatedValues` entry mints one, and the batch association, which mints one for a
//! resource the target does not hold yet. The bound a WIDENING call answers with the
//! modelled `SERVICE_LIMIT_EXCEEDED` reason is pinned by
//! `tests/all/resource_re_association_restores_billing_periods.rs`; a mint cannot be
//! driven to it over the wire, because the billing periods a call may take away from a
//! custom line item begin in the current period or the previous one
//! (`tests/all/custom_line_item_billing_period_window.rs`), so the last suite here asks
//! the shared constructor the two minting sites go through for the stretches at and past
//! the bound directly.
//!
//! The rows span what the rule generalises over rather than one recorded call: which call
//! mints the record, whether the resource's own periods are carved into a hole, whether
//! the target item's periods are carved instead (so bounding the request to them leaves
//! the same two stretches from the other side), how the minting call's range is bounded
//! (none at all / open-ended / bounded at both ends), and how many stretches the mint
//! comes to — never along a renaming.

use crate::bounded_delete_narrows_resource_associations::{
    associated_arns, association_size, range,
};
use crate::percentage_custom_line_item_resource_associations::{
    failures, period, reported, Emulator,
};
use serde_json::{json, Value};
use service_com_amazonaws_billingconductor_awsbillingconductor::state::{
    billing_period_key, BillingPeriodSpan, ResourceAssociationRecord,
    MAX_BILLING_PERIOD_SPANS as MAX_RANGES,
};

/// `DeleteCustomLineItem` bounded to the months `hole` names, asserted to be applied:
/// what carves a hole in the periods an item applies in, so the periods a later mint is
/// in effect over come to SEVERAL stretches rather than one.
async fn carve(emulator: &Emulator, case: &str, arn: &str, hole: (i64, i64)) {
    let (inclusive_start, exclusive_end) = hole;
    let (status, body) = emulator
        .send(
            "POST",
            "/delete-custom-line-item",
            &json!({
                "Arn": arn,
                "BillingPeriodRange": range(
                    &period(inclusive_start),
                    Some(&period(exclusive_end)),
                ),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the bounded delete of {} to {} to answer HTTP 200, got {status} \
         with {body}",
        period(inclusive_start),
        period(exclusive_end)
    );
}

/// The resource a mint names: a FLAT custom line item of `group` applying from the
/// previous billing period on — the earliest a create may reach back to — carved into the
/// hole `hole` names, if any.
async fn named_resource(
    emulator: &Emulator,
    case: &str,
    group: &str,
    hole: Option<(i64, i64)>,
) -> String {
    let (status, body) = emulator
        .send(
            "POST",
            "/create-custom-line-item",
            &json!({
                "Name": "named",
                "Description": "the resource a mint names",
                "BillingGroupArn": group,
                "ChargeDetails": { "Type": "FEE", "Flat": { "ChargeValue": 100.0 } },
                "BillingPeriodRange": range(&period(-1), None),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the create of the named resource to answer HTTP 200, got \
         {status} with {body}"
    );
    let named = arn_of(&body, case);
    if let Some(hole) = hole {
        carve(emulator, case, &named, hole).await;
    }
    named
}

/// The `BillingPeriodRange` a minting call names, in month offsets — `None` for the call
/// that names none.
fn mint_range(bounds: Option<(i64, Option<i64>)>) -> Option<Value> {
    bounds.map(|(inclusive_start, exclusive_end)| {
        range(
            &period(inclusive_start),
            exclusive_end.map(period).as_deref(),
        )
    })
}

/// The `Arn` a create answered with.
fn arn_of(body: &Value, case: &str) -> String {
    body.get("Arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an Arn member, got {body}"))
        .to_string()
}

/// How many times the read of the billing period `offset` months on reports an association
/// to `resource` for `holder` — zero for a period no association of it is in effect in,
/// and for one the holder itself applies in no version of.
async fn associations_to(
    emulator: &Emulator,
    case: &str,
    holder: &str,
    resource: &str,
    offset: i64,
) -> usize {
    associated_arns(emulator, case, holder, &period(offset))
        .await
        .unwrap_or_default()
        .iter()
        .filter(|arn| *arn == resource)
        .count()
}

/// Which call mints the association record.
#[derive(Clone, Copy, Debug)]
enum Mint {
    /// `CreateCustomLineItem`, from a `ChargeDetails.Percentage.AssociatedValues` entry.
    Create,
    /// `BatchAssociateResourcesToCustomLineItem`, for a resource the target does not hold.
    Batch,
}

/// One row: how the resource and the target were carved, the range the minting call
/// names, and what every probed billing period must report afterwards.
struct Row {
    case: &'static str,
    mint: Mint,
    /// The hole (inclusive start, exclusive end) in month offsets carved out of the NAMED
    /// resource before the mint.
    named_hole: Option<(i64, i64)>,
    /// The hole carved out of the TARGET item before the mint. Only a STORED target has
    /// one, so the rows minting through a create carve none: the item that will hold the
    /// association is the one that call creates.
    target_hole: Option<(i64, i64)>,
    /// The `BillingPeriodRange` the minting call names, in month offsets.
    range: Option<(i64, Option<i64>)>,
    /// (the month offset a read asks about, is the minted association in effect there)
    probes: &'static [(i64, bool)],
}

/// THE RULE: whichever call mints the record, it is in effect in exactly the billing
/// periods the minting call's range, the item HOLDING it and the resource it NAMES all
/// share — however many separate stretches that comes to — and it is ONE record there, so
/// every period it is in effect in reports the resource once and counts it once.
#[tokio::test]
async fn a_minted_association_holds_every_stretch_the_mint_leaves() {
    let rows: &[Row] = &[
        Row {
            case: "a create naming a resource with a hole in the middle of its periods",
            mint: Mint::Create,
            named_hole: Some((0, 1)),
            target_hole: None,
            range: Some((-1, None)),
            probes: &[(-1, true), (0, false), (1, true), (5, true)],
        },
        Row {
            case: "a create bounded at both ends naming a carved resource",
            mint: Mint::Create,
            named_hole: Some((0, 1)),
            target_hole: None,
            range: Some((-1, Some(3))),
            probes: &[
                (-1, true),
                (0, false),
                (1, true),
                (2, true),
                // The new item's own exclusive end: the resource applies there and the
                // association does not reach it.
                (3, false),
            ],
        },
        Row {
            case: "a create naming a resource with no hole at all",
            mint: Mint::Create,
            named_hole: None,
            target_hole: None,
            range: None,
            probes: &[(-1, false), (0, true), (3, true)],
        },
        Row {
            case: "a batch association minting a record over a carved resource",
            mint: Mint::Batch,
            named_hole: Some((0, 1)),
            target_hole: None,
            range: Some((-1, None)),
            probes: &[(-1, true), (0, false), (1, true), (6, true)],
        },
        Row {
            case: "a batch association whose TARGET is the carved one",
            mint: Mint::Batch,
            named_hole: None,
            target_hole: Some((0, 1)),
            range: Some((-1, None)),
            probes: &[(-1, true), (0, false), (1, true), (4, true)],
        },
        Row {
            case: "a batch association bounded at both ends over a carved resource",
            mint: Mint::Batch,
            named_hole: Some((0, 1)),
            target_hole: None,
            range: Some((-1, Some(2))),
            probes: &[(-1, true), (0, false), (1, true), (2, false)],
        },
        Row {
            case: "a batch association naming no range at all",
            mint: Mint::Batch,
            named_hole: None,
            target_hole: None,
            range: None,
            probes: &[(-1, false), (0, true), (2, true)],
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let group = emulator.billing_group("payer").await;
        let named = named_resource(&emulator, case, &group, row.named_hole).await;

        let holder = match row.mint {
            Mint::Create => {
                let mut body = json!({
                    "Name": "parent",
                    "Description": "an item minting an association",
                    "BillingGroupArn": group,
                    "ChargeDetails": {
                        "Type": "FEE",
                        "Percentage": {
                            "PercentageValue": 10.0,
                            "AssociatedValues": [named.clone()],
                        },
                    },
                });
                if let Some(range) = mint_range(row.range) {
                    body["BillingPeriodRange"] = range;
                }
                let (status, answered) = emulator
                    .send("POST", "/create-custom-line-item", &body)
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the create minting the association to answer HTTP \
                     200, got {status} with {answered}"
                );
                arn_of(&answered, case)
            }
            Mint::Batch => {
                let target = emulator
                    .percentage_item_from(&group, "target", &period(-1))
                    .await;
                if let Some(hole) = row.target_hole {
                    carve(&emulator, case, &target, hole).await;
                }
                let (status, answered) = emulator
                    .associate(
                        &target,
                        std::slice::from_ref(&named),
                        mint_range(row.range),
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the batch association to answer HTTP 200, got \
                     {status} with {answered}"
                );
                assert_eq!(
                    failures(&answered),
                    Vec::new(),
                    "case {case:?}: expected no failed resource, got {answered}"
                );
                assert_eq!(
                    reported(&answered, "SuccessfullyAssociatedResources"),
                    vec![named.clone()],
                    "case {case:?}: expected the resource reported associated, got {answered}"
                );
                target
            }
        };

        for (offset, expected) in row.probes {
            let billing_period = period(*offset);
            let held = associations_to(&emulator, case, &holder, &named, *offset).await;
            assert_eq!(
                held,
                usize::from(*expected),
                "case {case:?}: expected the read of {billing_period} to report the association \
                 to the resource {} time(s), got {held}",
                usize::from(*expected)
            );

            // One record however many stretches it is in effect over, so the derived
            // `AssociationSize` counts the resource once in each period the association
            // is in effect in and not at all in the others — and a period the holder
            // applies in no version of reports no size at all.
            let size = association_size(&emulator, case, &holder, &billing_period).await;
            let expected_size = i64::from(*expected);
            assert!(
                size == Some(expected_size) || (!*expected && size.is_none()),
                "case {case:?}: expected the holder's AssociationSize in {billing_period} to be \
                 {expected_size} (or no version of it at all), got {size:?}"
            );
        }
    }
}

/// A span of the billing periods from `inclusive_start` months on to `exclusive_end`
/// months on, exclusive — open-ended when the row names no end.
fn span(inclusive_start: i64, exclusive_end: Option<i64>) -> BillingPeriodSpan {
    BillingPeriodSpan::new(Some(period(inclusive_start)), exclusive_end.map(period))
}

/// `count` stretches of one billing period each, every other month from the current one:
/// the stretches a mint is in effect over as the store holds them, disjoint and with a
/// period between each pair so none of them runs on from the one before.
fn separate_stretches(count: usize) -> Vec<BillingPeriodSpan> {
    (0..count)
        .map(|index| {
            let month = 2 * i64::try_from(index).expect("a stretch index fits in i64");
            span(month, Some(month + 1))
        })
        .collect()
}

/// `count` stretches of one billing period each, each beginning exactly where the one
/// before it ends: stretches that run on from one another, which the store holds as the
/// ONE stretch they cover.
fn contiguous_stretches(count: usize) -> Vec<BillingPeriodSpan> {
    (0..count)
        .map(|index| {
            let month = i64::try_from(index).expect("a stretch index fits in i64");
            span(month, Some(month + 1))
        })
        .collect()
}

/// THE RULE at its bound, asked of the constructor both minting calls go through: the
/// bound is on the stretches the record is LEFT in effect over, so stretches that run on
/// from one another count as the one stretch they cover, a record of exactly
/// `MAX_BILLING_PERIOD_SPANS` of them is minted, and one of a stretch more is refused
/// rather than stored past the bound.
///
/// The bound is the same quantity whether a call mints a record or widens one, and the
/// stretches are stored disjoint and ascending whatever order they arrive in.
#[test]
fn the_stretch_bound_on_a_minted_association_is_on_the_stretches_it_is_left_in_effect_over() {
    // (case, the stretches handed to the constructor, how many stretches the record is
    // left in effect over — none at all for the mint refused at the bound)
    let rows: Vec<(String, Vec<BillingPeriodSpan>, Option<usize>)> = vec![
        ("one stretch".to_string(), vec![span(0, Some(1))], Some(1)),
        (
            "an open-ended stretch".to_string(),
            vec![span(0, None)],
            Some(1),
        ),
        (
            "two separate stretches".to_string(),
            separate_stretches(2),
            Some(2),
        ),
        (
            "two separate stretches, the later one first".to_string(),
            vec![span(4, Some(5)), span(0, Some(1))],
            Some(2),
        ),
        (
            "two stretches that run on from one another".to_string(),
            contiguous_stretches(2),
            Some(1),
        ),
        (
            format!("{} separate stretches, one short of the bound", MAX_RANGES - 1),
            separate_stretches(MAX_RANGES - 1),
            Some(MAX_RANGES - 1),
        ),
        (
            format!("{MAX_RANGES} separate stretches, exactly the bound"),
            separate_stretches(MAX_RANGES),
            Some(MAX_RANGES),
        ),
        (
            format!("{} separate stretches, one past the bound", MAX_RANGES + 1),
            separate_stretches(MAX_RANGES + 1),
            None,
        ),
        (
            format!("{} stretches past the bound", MAX_RANGES * 2),
            separate_stretches(MAX_RANGES * 2),
            None,
        ),
        (
            format!(
                "{} stretches that run on from one another, so they cover one",
                MAX_RANGES + 1
            ),
            contiguous_stretches(MAX_RANGES + 1),
            Some(1),
        ),
    ];

    for (case, stretches, expected) in rows {
        let covered: Vec<String> = stretches
            .iter()
            .filter_map(|stretch| stretch.inclusive_start.clone())
            .collect();
        let minted = ResourceAssociationRecord::over("arn:resource".to_string(), stretches.clone());
        assert_eq!(
            minted.as_ref().map(|record| record.spans.len()),
            expected,
            "case {case:?}: expected a record over {expected:?} stretch(es), got {:?}",
            minted.as_ref().map(|record| &record.spans)
        );
        let Some(record) = minted else {
            continue;
        };
        // Every billing period the stretches named is in effect, and the stretches are
        // ascending: the record holds exactly the periods it was minted over.
        for billing_period in &covered {
            assert!(
                record.covers(billing_period),
                "case {case:?}: expected the minted record to be in effect in \
                 {billing_period:?}, got {:?}",
                record.spans
            );
        }
        let starts: Vec<Option<i64>> = record
            .spans
            .iter()
            .map(|stretch| stretch.inclusive_start.as_deref().and_then(billing_period_key))
            .collect();
        assert!(
            starts.windows(2).all(|pair| pair[0] < pair[1]),
            "case {case:?}: expected the stretches stored disjoint and ascending, got {starts:?}"
        );
    }
}
