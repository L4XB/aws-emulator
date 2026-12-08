// SPDX-License-Identifier: CC0-1.0

//! `UpdateCustomLineItem` over an item whose applied billing periods have a GAP, end to
//! end over the wire: `CreateBillingGroup` -> `CreateCustomLineItem` ->
//! `DeleteCustomLineItem` -> `UpdateCustomLineItem` -> `ListCustomLineItems` /
//! `ListCustomLineItemVersions` / `GetBillingGroupCostReport`.
//!
//! RULE: a write that re-states a billing-period-scoped resource over a range acts only in
//! billing periods the resource already applies in, and those periods are a LIST of
//! stretches rather than one unbroken run — a bounded delete takes a range out of the
//! middle of them — so the range is bounded to EVERY stretch before anything is written, a
//! period between two stretches goes on holding no version of the resource, and a range
//! naming no period the resource applies in at all is refused with the modelled 400
//! `ValidationException` (`ILLEGAL_BILLING_PERIOD_RANGE`) while the stored resource is left
//! exactly as it was.
//!
//! `tests/all/update_custom_line_item_never_backdates_before_the_item.rs` asserts the same
//! bound where the periods the item applies in are one unbroken stretch, and
//! `tests/all/bounded_delete_narrows_resource_associations.rs` the bounded delete that
//! carves the gap; here the two meet.
//!
//! The rows span what the rule generalises over rather than one recorded call: where the
//! gap sits (the current billing period, the previous one), how many gaps the item has (one
//! / two / none at all), how the update's range meets them (naming a gap alone, starting in
//! one and running on, spanning a gap and the stretches on both sides, bounded inside one
//! stretch, ending at the first period the item applies in), how the range is bounded (open
//! ended / bounded), how the month is spelled (zero-padded / one-digit), the charge kind of
//! the item (flat / percentage) and which operation does the reading (the item listing, the
//! version history, the cost report).

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_billingconductor_awsbillingconductor::state::BillingPeriodSpan;
use service_com_amazonaws_billingconductor_awsbillingconductor::{
    ComAmazonawsBillingconductorAwsbillingconductorState as BillingConductorState, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// An AWS-managed pricing plan every billing group here computes with: the
/// `PricingPlanFullArn` pattern enumerates it, so no plan has to be created first
/// (`smithy_query(query="shape",shape="PricingPlanFullArn")`).
const MANAGED_PRICING_PLAN: &str = "arn:aws:billingconductor::aws:pricingplan/BasicPricingPlan";

/// The `Name` every item here is created with: what a period the update did not reach — and
/// every period at all, after a refused update — must go on reporting.
const CREATED_NAME: &str = "as_created";

/// The `Name` an accepted update leaves.
const UPDATED_NAME: &str = "restated";

/// The flat charge value every flat item here is created with.
const FLAT_CHARGE_VALUE: f64 = 10.0;

/// The flat charge value the cost-report case updates the item to, so a bill priced from
/// the restated generation is recognisable from one priced from the generation before it.
const RESTATED_CHARGE_VALUE: f64 = 25.0;

/// How far two reported amounts may differ and still be the same amount.
const TOLERANCE: f64 = 1e-6;

/// The `BillingPeriod` `months` after the CURRENT billing period (negative for earlier), in
/// the zero-padded spelling the modelled `BillingPeriod` pattern `^\d{4}-(0?[1-9]|1[012])$`
/// allows.
///
/// Which month is the current billing period the wall clock decides, so every period here is
/// named as an offset from it rather than as a fixed month.
fn period(months: i64) -> String {
    let current =
        service_com_amazonaws_billingconductor_awsbillingconductor::state::current_billing_period();
    let (year, month) = current
        .split_once('-')
        .expect("the current billing period is spelled YYYY-MM");
    let total = year.parse::<i64>().expect("a four-digit year") * 12
        + month.parse::<i64>().expect("a month")
        - 1
        + months;
    format!("{:04}-{:02}", total.div_euclid(12), total.rem_euclid(12) + 1)
}

/// The same billing period with its month spelled without a leading zero — the other
/// spelling the modelled `BillingPeriod` pattern allows. A month from October on has only
/// the one spelling, so for those this is the value it was given.
fn one_digit_month(billing_period: &str) -> String {
    let (year, month) = billing_period
        .split_once('-')
        .expect("a billing period is spelled YYYY-MM");
    format!("{year}-{}", month.trim_start_matches('0'))
}

/// The billing period as a cost report NAMES it in a breakdown attribute: the month by name
/// and the four-digit year. `tests/all/billing_group_cost_report_period_attribute.rs` owns
/// that rule; here it is only how the row a bill is read off names its period.
fn period_as_reported(billing_period: &str) -> String {
    service_com_amazonaws_billingconductor_awsbillingconductor::state::reported_billing_period(
        billing_period,
    )
}

/// A `CustomLineItemBillingPeriodRange` over the month offsets given, as the model shapes it
/// (`smithy_query(query="shape",shape="CustomLineItemBillingPeriodRange")`: `@required
/// InclusiveStartBillingPeriod`, optional `ExclusiveEndBillingPeriod`).
fn range(inclusive_start: i64, exclusive_end: Option<i64>) -> Value {
    let mut value = json!({ "InclusiveStartBillingPeriod": period(inclusive_start) });
    if let Some(end) = exclusive_end {
        value["ExclusiveEndBillingPeriod"] = json!(period(end));
    }
    value
}

/// The same range with every month spelled WITHOUT its leading zero — one month has two
/// spellings and both name the same billing period.
fn one_digit_range(inclusive_start: i64, exclusive_end: Option<i64>) -> Value {
    let mut value = range(inclusive_start, exclusive_end);
    for member in ["InclusiveStartBillingPeriod", "ExclusiveEndBillingPeriod"] {
        if let Some(spelled) = value.get(member).and_then(Value::as_str) {
            let one_digit = one_digit_month(spelled);
            value[member] = json!(one_digit);
        }
    }
    value
}

/// A FLAT charge of [`FLAT_CHARGE_VALUE`], the kind most rows use.
fn flat_charge() -> Value {
    json!({ "Type": "FEE", "Flat": { "ChargeValue": FLAT_CHARGE_VALUE } })
}

/// A PERCENTAGE charge, the other kind a custom line item can be.
fn percentage_charge() -> Value {
    json!({ "Type": "CREDIT", "Percentage": { "PercentageValue": 12.5 } })
}

/// A live emulator holding only this service.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    /// A router over ONE shared engine, with the emulated account designated the
    /// organization's PAYER account — the world in which this service's control plane is
    /// reachable at all (`tests/all/payer_account_gate.rs` owns the denial every other
    /// caller gets).
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        engine
            .state::<BillingConductorState>()
            .lock()
            .payer_account_id = Some(::engine::emulator_account_id().to_string());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine.clone()));
        Self { router, engine }
    }

    /// Send a JSON body to one of this service's routes and return the status and the
    /// parsed body.
    async fn send(&self, path: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!(
                "https://billingconductor.us-east-1.amazonaws.com{path}"
            ))
            .header("host", "billingconductor.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/us-east-1/billingconductor/aws4_request, \
                 SignedHeaders=host, Signature=00",
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create a billing group and return its ARN.
    async fn billing_group(&self, case: &str) -> String {
        let (status, body) = self
            .send(
                "/create-billing-group",
                &json!({
                    "Name": "payer",
                    "AccountGrouping": { "LinkedAccountIds": [] },
                    "ComputationPreference": { "PricingPlanArn": MANAGED_PRICING_PLAN },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the billing group create to answer HTTP 200, got {status} \
             with {body}"
        );
        member_str(&body, "Arn", case)
    }

    /// Create a custom line item of `charge` applying over `create_range` — or, where the
    /// row names none, over whatever the create itself decides — and return its ARN.
    async fn custom_line_item(
        &self,
        case: &str,
        group: &str,
        charge: &Value,
        create_range: Option<Value>,
    ) -> String {
        let mut body = json!({
            "Name": CREATED_NAME,
            "Description": "the item a bounded delete carved a gap in",
            "BillingGroupArn": group,
            "ChargeDetails": charge,
        });
        if let Some(create_range) = create_range {
            body["BillingPeriodRange"] = create_range;
        }
        let (status, response) = self.send("/create-custom-line-item", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to answer HTTP 200, got {status} with {response}"
        );
        member_str(&response, "Arn", case)
    }

    /// `DeleteCustomLineItem` bounded to the months the offsets name, asserted to be served:
    /// what carves the gap in the periods the item applies in.
    async fn carve(&self, case: &str, arn: &str, inclusive_start: i64, exclusive_end: i64) {
        let (status, body) = self
            .send(
                "/delete-custom-line-item",
                &json!({
                    "Arn": arn,
                    "BillingPeriodRange": range(inclusive_start, Some(exclusive_end)),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the bounded delete of {} to {} to answer HTTP 200, got \
             {status} with {body}",
            period(inclusive_start),
            period(exclusive_end)
        );
    }

    /// Put the stretches the offsets name into the STORED item as the periods it applies
    /// in.
    ///
    /// A create may name no billing period earlier than the previous one, so an item whose
    /// gap lies further back than a bounded delete could carve it from a created item is
    /// seeded here — the way the other period-scoped suites of this crate seed state no
    /// request of the window can reach (`tests/all/list_custom_line_items.rs`).
    fn seed_stretches(&self, case: &str, arn: &str, stretches: &[(i64, Option<i64>)]) {
        let state = self.engine.state::<BillingConductorState>();
        let mut state = state.lock();
        let item = state
            .custom_line_items
            .get_mut(arn)
            .unwrap_or_else(|| panic!("case {case:?}: expected {arn} to be stored"));
        item.spans = stretches
            .iter()
            .map(|(inclusive_start, exclusive_end)| {
                BillingPeriodSpan::new(Some(period(*inclusive_start)), exclusive_end.map(period))
            })
            .collect();
    }

    /// `UpdateCustomLineItem` on `arn`, restating its `Name` over the range given.
    async fn update(&self, arn: &str, update_range: &Value) -> (u16, Value) {
        self.send(
            "/update-custom-line-item",
            &json!({
                "Arn": arn,
                "Name": UPDATED_NAME,
                "BillingPeriodRange": update_range,
            }),
        )
        .await
    }

    /// The `Name` `ListCustomLineItems` reports the item with for the billing period
    /// `offset` months on, or `None` when the read reports no such item there at all.
    async fn name_in(&self, case: &str, arn: &str, offset: i64) -> Option<String> {
        let billing_period = period(offset);
        let (status, body) = self
            .send(
                "/list-custom-line-items",
                &json!({ "BillingPeriod": billing_period, "Filters": { "Arns": [arn] } }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the read for {billing_period} to answer HTTP 200, got \
             {status} with {body}"
        );
        body.get("CustomLineItems")
            .and_then(Value::as_array)
            .and_then(|elements| elements.first().cloned())
            .map(|item| member_str(&item, "Name", case))
    }

    /// The `Name` of every generation `ListCustomLineItemVersions` reports as applied in the
    /// billing period `offset` months on — none for a period the item applies in no version
    /// of.
    async fn version_names_in(&self, case: &str, arn: &str, offset: i64) -> Vec<String> {
        let (status, body) = self
            .send(
                "/list-custom-line-item-versions",
                &json!({
                    "Arn": arn,
                    "Filters": {
                        "BillingPeriodRange": {
                            "StartBillingPeriod": period(offset),
                            "EndBillingPeriod": period(offset + 1),
                        },
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the version history for {} to answer HTTP 200, got {status} \
             with {body}",
            period(offset)
        );
        body.get("CustomLineItemVersions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|version| member_str(version, "Name", case))
            .collect()
    }

    /// The pro forma cost of the billing period `offset` months on, as the group's cost
    /// report prices it.
    async fn proforma_at(&self, case: &str, group: &str, offset: i64) -> f64 {
        let (status, body) = self
            .send(
                "/get-billing-group-cost-report",
                &json!({
                    "Arn": group,
                    "BillingPeriodRange": {
                        "InclusiveStartBillingPeriod": period(offset),
                        "ExclusiveEndBillingPeriod": period(offset + 1),
                    },
                    "GroupBy": ["BILLING_PERIOD"],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the cost report for {} to answer HTTP 200, got {status} with \
             {body}",
            period(offset)
        );
        let rows = body
            .get("BillingGroupCostReportResults")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            rows.len(),
            1,
            "case {case:?}: expected one row for {}, got {rows:?}",
            period(offset)
        );
        let row = &rows[0];
        let named = period_as_reported(&period(offset));
        assert_eq!(
            row.pointer("/Attributes/0/Value").and_then(Value::as_str),
            Some(named.as_str()),
            "case {case:?}: expected the row of {named}, got {row}"
        );
        row.get("ProformaCost")
            .and_then(Value::as_str)
            .and_then(|amount| amount.parse::<f64>().ok())
            .unwrap_or_else(|| panic!("case {case:?}: expected a decimal ProformaCost, got {row}"))
    }
}

/// A string member a response is required to carry.
fn member_str(body: &Value, member: &str, case: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} member, got {body}"))
        .to_string()
}

/// How the periods the item applies in come to have the gap the row is about.
enum Applied {
    /// Created from the PREVIOUS billing period on, then a bounded delete takes the current
    /// period out: the item applies in the previous period and from the next one on, and in
    /// nothing at the current one.
    CarvedByDelete,
    /// Created from the previous billing period on, then the stored stretches are seeded to
    /// the month offsets given — a gap no bounded delete of the modifiable window could
    /// have carved out of a created item.
    Seeded(&'static [(i64, Option<i64>)]),
    /// Created with no range at all: ONE stretch, from the current billing period on, so the
    /// item applies in no earlier period and has no gap.
    FromTheCurrentPeriodOn,
}

/// What the update under test must answer, and what every read must then report.
enum Outcome {
    /// The update is served: the periods that must report the restated item, the periods
    /// that must still report the item as it was created, and the periods that must report
    /// no version of it at all.
    Served {
        restated: &'static [i64],
        kept: &'static [i64],
        absent: &'static [i64],
    },
    /// The update names no billing period the item applies in, so it is refused and nothing
    /// of the item changes: every period here must report what it did before the call.
    Refused {
        kept: &'static [i64],
        absent: &'static [i64],
    },
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// The `ChargeDetails` the item is created with, which fix its charge kind.
    charge: Value,
    applied: Applied,
    /// The `BillingPeriodRange` the update names.
    update_range: Value,
    outcome: Outcome,
}

/// THE RULE: an update's range is bounded to EVERY stretch of billing periods the item
/// applies in, so a period between two stretches — one a bounded delete took every
/// generation of the item out of — goes on reporting no version of the item, and a range
/// naming only such periods is refused with nothing written.
#[tokio::test]
async fn an_update_puts_the_item_back_in_no_billing_period_a_bounded_delete_took_it_out_of() {
    let rows: Vec<Row> = vec![
        Row {
            case: "the range names the carved period alone",
            charge: flat_charge(),
            applied: Applied::CarvedByDelete,
            update_range: range(0, Some(1)),
            outcome: Outcome::Refused {
                kept: &[-1, 1, 2],
                absent: &[-2, 0],
            },
        },
        Row {
            case: "the range names the carved period alone, months spelled one-digit",
            charge: flat_charge(),
            applied: Applied::CarvedByDelete,
            update_range: one_digit_range(0, Some(1)),
            outcome: Outcome::Refused {
                kept: &[-1, 1],
                absent: &[0],
            },
        },
        Row {
            case: "a percentage item, the range names the carved period alone",
            charge: percentage_charge(),
            applied: Applied::CarvedByDelete,
            update_range: range(0, Some(1)),
            outcome: Outcome::Refused {
                kept: &[-1, 1],
                absent: &[0],
            },
        },
        Row {
            case: "the range starts in the carved period and runs on open-ended",
            charge: flat_charge(),
            applied: Applied::CarvedByDelete,
            update_range: range(0, None),
            outcome: Outcome::Served {
                restated: &[1, 2, 9],
                kept: &[-1],
                absent: &[-2, 0],
            },
        },
        Row {
            case: "the range spans the carved period and the stretches on both sides",
            charge: flat_charge(),
            applied: Applied::CarvedByDelete,
            update_range: range(-1, None),
            outcome: Outcome::Served {
                restated: &[-1, 1, 5],
                kept: &[],
                absent: &[-2, 0],
            },
        },
        Row {
            case: "a percentage item, the range spans the carved period and both stretches",
            charge: percentage_charge(),
            applied: Applied::CarvedByDelete,
            update_range: range(-1, None),
            outcome: Outcome::Served {
                restated: &[-1, 1],
                kept: &[],
                absent: &[0],
            },
        },
        Row {
            case: "the range starts in the carved period and ends two periods on",
            charge: flat_charge(),
            applied: Applied::CarvedByDelete,
            update_range: range(0, Some(2)),
            outcome: Outcome::Served {
                restated: &[1],
                kept: &[-1],
                // The range's exclusive end bounds the restated item above, the narrowing
                // `tests/all/bounded_update_narrows_resource_associations.rs` owns.
                absent: &[0, 2, 3],
            },
        },
        Row {
            case: "the range is bounded inside the stretch before the carved period",
            charge: flat_charge(),
            applied: Applied::CarvedByDelete,
            update_range: range(-1, Some(0)),
            outcome: Outcome::Served {
                restated: &[-1],
                kept: &[],
                absent: &[0, 1, 2],
            },
        },
        Row {
            case: "an older item carved at the previous period, the range names it alone",
            charge: flat_charge(),
            applied: Applied::Seeded(&[(-2, Some(-1)), (0, None)]),
            update_range: range(-1, Some(0)),
            outcome: Outcome::Refused {
                kept: &[-2, 0, 1],
                absent: &[-3, -1],
            },
        },
        Row {
            case: "an older item carved at the previous period, the range runs on from it",
            charge: flat_charge(),
            applied: Applied::Seeded(&[(-2, Some(-1)), (0, None)]),
            update_range: range(-1, None),
            outcome: Outcome::Served {
                restated: &[0, 1, 4],
                kept: &[-2],
                absent: &[-3, -1],
            },
        },
        Row {
            case: "an item carved twice, the range spans both gaps open-ended",
            charge: flat_charge(),
            applied: Applied::Seeded(&[(-2, Some(-1)), (0, Some(1)), (2, None)]),
            update_range: range(-1, None),
            outcome: Outcome::Served {
                restated: &[0, 2, 3],
                kept: &[-2],
                absent: &[-1, 1],
            },
        },
        Row {
            case: "an item carved twice, the range ends inside the second gap",
            charge: flat_charge(),
            applied: Applied::Seeded(&[(-2, Some(-1)), (0, Some(1)), (2, None)]),
            update_range: range(-1, Some(2)),
            outcome: Outcome::Served {
                restated: &[0],
                kept: &[-2],
                absent: &[-1, 1, 2, 3],
            },
        },
        Row {
            case: "an item with no gap, the range ends at the first period it applies in",
            charge: flat_charge(),
            applied: Applied::FromTheCurrentPeriodOn,
            update_range: range(-1, Some(0)),
            outcome: Outcome::Refused {
                kept: &[0, 1],
                absent: &[-2, -1],
            },
        },
        Row {
            case: "an item with no gap, the range reaches back before it and runs on",
            charge: flat_charge(),
            applied: Applied::FromTheCurrentPeriodOn,
            update_range: range(-1, None),
            outcome: Outcome::Served {
                restated: &[0, 1],
                kept: &[],
                absent: &[-1],
            },
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let group = emulator.billing_group(case).await;
        let create_range = match row.applied {
            // The earliest period a create may reach back to, so the item has a stretch
            // BEFORE the one a bounded delete then takes out.
            Applied::CarvedByDelete | Applied::Seeded(_) => Some(range(-1, None)),
            Applied::FromTheCurrentPeriodOn => None,
        };
        let item = emulator
            .custom_line_item(case, &group, &row.charge, create_range)
            .await;
        match row.applied {
            Applied::CarvedByDelete => emulator.carve(case, &item, 0, 1).await,
            Applied::Seeded(stretches) => emulator.seed_stretches(case, &item, stretches),
            Applied::FromTheCurrentPeriodOn => {}
        }

        let (status, body) = emulator.update(&item, &row.update_range).await;

        let (restated, kept, absent) = match row.outcome {
            Outcome::Served {
                restated,
                kept,
                absent,
            } => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200, got {status} with {body}"
                );
                (restated, kept, absent)
            }
            Outcome::Refused { kept, absent } => {
                assert_refused(case, status, &body);
                (&[] as &[i64], kept, absent)
            }
        };

        for offset in restated {
            let reported = emulator.name_in(case, &item, *offset).await;
            assert_eq!(
                reported.as_deref(),
                Some(UPDATED_NAME),
                "case {case:?}: expected {} to report the restated item, got {reported:?}",
                period(*offset)
            );
        }
        for offset in kept {
            let reported = emulator.name_in(case, &item, *offset).await;
            assert_eq!(
                reported.as_deref(),
                Some(CREATED_NAME),
                "case {case:?}: expected {} to keep the version the item had there, got \
                 {reported:?}",
                period(*offset)
            );
        }
        for offset in absent {
            let reported = emulator.name_in(case, &item, *offset).await;
            assert_eq!(
                reported, None,
                "case {case:?}: expected no version of the item for {}, got {reported:?}",
                period(*offset)
            );
        }
        // The version history answers about the same periods the item listing does: a
        // period the listing reports no item for holds no generation of it either, and one
        // it reports an item for holds exactly the generation it reported.
        for (offsets, expected) in [(restated, Some(UPDATED_NAME)), (kept, Some(CREATED_NAME))] {
            for offset in offsets {
                let names = emulator.version_names_in(case, &item, *offset).await;
                assert_eq!(
                    names.iter().map(String::as_str).collect::<Vec<&str>>(),
                    expected.map(|name| vec![name]).unwrap_or_default(),
                    "case {case:?}: expected the generation of {} to be reported once, got \
                     {names:?}",
                    period(*offset)
                );
            }
        }
        for offset in absent {
            let names = emulator.version_names_in(case, &item, *offset).await;
            assert!(
                names.is_empty(),
                "case {case:?}: expected no generation applied in {}, got {names:?}",
                period(*offset)
            );
        }
    }
}

/// THE RULE as a BILL reads it: the bill of a billing period a bounded delete took the item
/// out of carries none of its charge, whether a later update naming that period was refused
/// or a later update reaching across it was served — and the bills of the periods the item
/// does apply in carry the charge of the generation in effect there.
#[tokio::test]
async fn no_bill_of_a_carved_billing_period_prices_the_item_after_an_update_reaches_across_it() {
    let case = "a flat item created from the previous period and carved at the current one";
    let emulator = Emulator::new();
    let group = emulator.billing_group(case).await;
    let item = emulator
        .custom_line_item(case, &group, &flat_charge(), Some(range(-1, None)))
        .await;
    emulator.carve(case, &item, 0, 1).await;

    // An update naming only the carved period is refused, so no bill changes at all.
    let (status, body) = emulator.update(&item, &range(0, Some(1))).await;
    assert_refused(case, status, &body);
    for (offset, expected) in [(0, 0.0), (1, FLAT_CHARGE_VALUE)] {
        let priced = emulator.proforma_at(case, &group, offset).await;
        assert!(
            (priced - expected).abs() < TOLERANCE,
            "case {case:?}: expected the {} bill to be {expected} after the refused update, got \
             {priced}",
            period(offset)
        );
    }

    // An update reaching ACROSS the carved period is served, restating the item in the
    // periods it applies in and in none of the periods it does not.
    let (status, body) = emulator
        .send(
            "/update-custom-line-item",
            &json!({
                "Arn": item,
                "Name": UPDATED_NAME,
                "ChargeDetails": { "Flat": { "ChargeValue": RESTATED_CHARGE_VALUE } },
                "BillingPeriodRange": range(-1, None),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update across the carved period to answer HTTP 200, got \
         {status} with {body}"
    );
    for (offset, expected) in [(0, 0.0), (1, RESTATED_CHARGE_VALUE)] {
        let priced = emulator.proforma_at(case, &group, offset).await;
        assert!(
            (priced - expected).abs() < TOLERANCE,
            "case {case:?}: expected the {} bill to be {expected} after the served update, got \
             {priced}",
            period(offset)
        );
    }
}

/// Assert the refusal a range naming no billing period the item applies in earns: the
/// modelled 400 `ValidationException`, the `ValidationExceptionReason` the model enumerates
/// for a range that covers nothing to act on, a message that states the refusal and the
/// member at fault.
fn assert_refused(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        body.get("__type").and_then(Value::as_str),
        Some("ValidationException"),
        "case {case:?}: expected the modelled ValidationException, got {body}"
    );
    assert_eq!(
        body.get("Reason").and_then(Value::as_str),
        Some("ILLEGAL_BILLING_PERIOD_RANGE"),
        "case {case:?}: expected the Reason ILLEGAL_BILLING_PERIOD_RANGE, got {body}"
    );
    let message = body
        .get("Message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(
        message.contains("names no billing period the custom line item"),
        "case {case:?}: expected the message to state the refused range, got {message:?}"
    );
    let named = body
        .get("Fields")
        .and_then(Value::as_array)
        .is_some_and(|fields| {
            fields
                .iter()
                .filter_map(|entry| entry.get("Name").and_then(Value::as_str))
                .any(|name| name == "BillingPeriodRange")
        });
    assert!(
        named,
        "case {case:?}: expected Fields to name BillingPeriodRange, got {body}"
    );
}
