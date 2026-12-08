// SPDX-License-Identifier: CC0-1.0

//! What the account's COMMITMENT preference does to a commitment-purchase
//! recommendation.
//!
//! `preferredCommitment` states the term and the upfront payment structure the
//! account wants commitment-based opportunities prioritized under, so a
//! recommendation whose action is BUYING a commitment is the opportunity on
//! those terms: it recommends the preferred term and payment option, and the
//! commitment it quotes — and therefore what it costs, what it saves and how
//! the row summarises itself — is what a commitment on those terms takes off the
//! usage it covers. A member the account never set carries the default the
//! service applies for it (`ThreeYears`, `AllUpfront`), which the model
//! documents as the highest-savings choice, so an account that expressed no
//! preference is served the most favourable commitment.
//!
//! A recommendation about a resource's own configuration buys no commitment, so
//! the preference leaves it alone: it is the commitment-based opportunities the
//! preference is about.

use super::*;

/// The hours of a month an hourly commitment is charged over: an 8_760-hour year
/// spread evenly across twelve months, the rate AWS quotes an hourly commitment
/// against a monthly figure at.
const HOURS_PER_MONTH: f64 = 8_760.0 / 12.0;

/// How much of the commitment-eligible On-Demand cost a commitment takes off,
/// per term and payment option.
///
/// The model documents the ORDER these rates stand in — `ThreeYears` is the
/// "highest savings" term and `AllUpfront` the "highest savings" payment
/// structure (`PreferredCommitment$term`, `PreferredCommitment$paymentOption`) —
/// so the schedule rises with the length of the commitment and with the share
/// paid upfront, and the longest, fully prepaid commitment earns the largest
/// discount of all. The magnitudes are this emulator's own: it observes no
/// usage, and a real rate is per instance family and region.
///
/// A term or payment option outside the model's enums cannot reach the store
/// (`UpdatePreferences` refuses it), so an unrecognised value is served under
/// the default the service applies for that member.
fn commitment_discount_rate(term: &str, payment_option: &str) -> f64 {
    let term_rates: &[(&str, f64)] = match payment_option {
        PAYMENT_OPTION_NO_UPFRONT => &[(TERM_ONE_YEAR, 0.20), (TERM_THREE_YEARS, 0.30)],
        PAYMENT_OPTION_PARTIAL_UPFRONT => &[(TERM_ONE_YEAR, 0.21), (TERM_THREE_YEARS, 0.32)],
        // `AllUpfront`, and so the default the service applies.
        _ => &[
            (TERM_ONE_YEAR, 0.22),
            (TERM_THREE_YEARS, THREE_YEAR_ALL_UPFRONT_RATE),
        ],
    };
    let rate_of = |wanted: &str| {
        term_rates
            .iter()
            .find(|(name, _)| *name == wanted)
            .map(|(_, rate)| *rate)
    };
    // The default the service applies for the member is resolved WITHIN the
    // payment option's own rates, so no term is served a discount larger than
    // that payment option earns.
    rate_of(term)
        .or_else(|| rate_of(DEFAULT_COMMITMENT_TERM))
        .unwrap_or(THREE_YEAR_ALL_UPFRONT_RATE)
}

/// The largest discount the schedule offers: the longest term, fully prepaid —
/// a third of the eligible usage's On-Demand cost.
const THREE_YEAR_ALL_UPFRONT_RATE: f64 = 1.0 / 3.0;

/// `Term` values, from the model's enum of the same name
/// (`shared_types::TERM_VALUES`).
const TERM_ONE_YEAR: &str = "OneYear";
const TERM_THREE_YEARS: &str = "ThreeYears";

/// `PaymentOption` values, from the model's enum of the same name
/// (`shared_types::PAYMENT_OPTION_VALUES`); `AllUpfront` is
/// [`DEFAULT_COMMITMENT_PAYMENT_OPTION`].
const PAYMENT_OPTION_PARTIAL_UPFRONT: &str = "PartialUpfront";
const PAYMENT_OPTION_NO_UPFRONT: &str = "NoUpfront";

/// An hourly commitment as `hourlyCommitment` carries it: the monthly commitment
/// spread over the hours of a month, as an amount of currency.
fn hourly_commitment(monthly_commitment: f64) -> String {
    format!("{:.2}", monthly_commitment / HOURS_PER_MONTH)
}

impl ResourceConfig {
    /// This configuration with the commitment it describes replaced by one on
    /// `term` and `payment_option` committing `committed` an hour; a
    /// configuration that describes no commitment is unchanged, because there is
    /// no commitment in it for a commitment preference to govern.
    fn on_commitment_terms(&self, term: &str, payment_option: &str, committed: &str) -> Self {
        match self {
            Self::ComputeSavingsPlans { .. } => Self::ComputeSavingsPlans {
                term: term.to_string(),
                payment_option: payment_option.to_string(),
                hourly_commitment: committed.to_string(),
            },
            other => other.clone(),
        }
    }
}

impl StoredRecommendation {
    /// Whether this recommendation's action is BUYING a commitment: its
    /// recommended configuration is paid for by a commitment that configuration
    /// does not have today ([`Pricing::purchased_commitment`]), which is the
    /// opportunity `preferredCommitment` prioritizes. A recommendation that
    /// changes a resource buys none.
    fn buys_a_commitment(&self) -> bool {
        self.recommended_pricing.commitment_covers_usage()
    }
}

/// `recommendation` as the preferred commitment has it.
///
/// A commitment-purchase recommendation is re-priced onto the preferred term and
/// payment option: the commitment takes [`commitment_discount_rate`] off the
/// eligible usage, so the recommended configuration costs — and commits — what a
/// commitment on those terms costs, the saving is what it takes off, and the
/// row's own summary and both halves' configurations name those terms. Every
/// other recommendation is handed back as the catalog holds it.
///
/// Applied where every recommendation reader is served its rows, so the
/// commitment one reader presents cannot be the preferred one and another's the
/// catalog's seed.
pub fn under_preferred_commitment(
    recommendation: StoredRecommendation,
    preferred: Option<&PreferredCommitment>,
) -> StoredRecommendation {
    let mut row = recommendation;
    if !row.buys_a_commitment() {
        return row;
    }

    let term = preferred
        .and_then(|preferred| preferred.term.as_deref())
        .unwrap_or(DEFAULT_COMMITMENT_TERM);
    let payment_option = preferred
        .and_then(|preferred| preferred.payment_option.as_deref())
        .unwrap_or(DEFAULT_COMMITMENT_PAYMENT_OPTION);

    let eligible = row.recommended_pricing.cost_before_discounts;
    let discount = round_cents(eligible * commitment_discount_rate(term, payment_option));
    row.recommended_pricing.commitment_purchase_discount = discount;

    // The configuration the recommendation proposes commits what is left of the
    // eligible usage once the commitment's discount is off it, so the hourly
    // commitment it quotes and the monthly commitment the same answer's cost
    // calculation reports are one figure.
    let committed = hourly_commitment(row.recommended_pricing.monthly_commitment());
    row.recommended_resource_config =
        row.recommended_resource_config
            .on_commitment_terms(term, payment_option, &committed);
    // The configuration the resource has TODAY is the same commitment-based
    // opportunity seen before it is taken — usage running On-Demand, committing
    // nothing — so it names the terms under consideration. A configuration that
    // already commits to a plan is a plan the account HOLDS rather than one this
    // preference is about, so its terms are left as they are.
    if !row.current_pricing.commitment_covers_usage() {
        let committed_today = hourly_commitment(row.current_pricing.monthly_commitment());
        row.current_resource_config =
            row.current_resource_config
                .on_commitment_terms(term, payment_option, &committed_today);
    }
    row.recommended_resource_summary = format!("{term}, {payment_option}, {committed} USD/hour");
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::shared_types::{PAYMENT_OPTION_VALUES, TERM_VALUES};

    /// Every term and payment option this module names is a value of the
    /// model's own enum, so the schedule cannot be keyed on a name the wire
    /// never carries.
    #[test]
    fn every_named_commitment_value_is_in_the_model() {
        for term in [
            TERM_ONE_YEAR,
            TERM_THREE_YEARS,
            DEFAULT_COMMITMENT_TERM,
        ] {
            assert!(
                TERM_VALUES.contains(&term),
                "case {term:?}: expected a value of the model's Term enum, among {TERM_VALUES:?}"
            );
        }
        for payment_option in [
            PAYMENT_OPTION_NO_UPFRONT,
            PAYMENT_OPTION_PARTIAL_UPFRONT,
            DEFAULT_COMMITMENT_PAYMENT_OPTION,
        ] {
            assert!(
                PAYMENT_OPTION_VALUES.contains(&payment_option),
                "case {payment_option:?}: expected a value of the model's PaymentOption enum, \
                 among {PAYMENT_OPTION_VALUES:?}"
            );
        }
    }

    /// Every (term, payment option) the model's enums allow, ordered from the
    /// least to the most favourable: a longer commitment and a larger upfront
    /// share each earn a larger discount, so the schedule is monotone and the
    /// default the service applies is its maximum.
    #[test]
    fn the_schedule_rises_with_the_term_and_the_upfront_share() {
        // (term, payment option), least favourable first.
        let ordered = [
            (TERM_ONE_YEAR, PAYMENT_OPTION_NO_UPFRONT),
            (TERM_ONE_YEAR, PAYMENT_OPTION_PARTIAL_UPFRONT),
            (TERM_ONE_YEAR, DEFAULT_COMMITMENT_PAYMENT_OPTION),
            (TERM_THREE_YEARS, PAYMENT_OPTION_NO_UPFRONT),
            (TERM_THREE_YEARS, PAYMENT_OPTION_PARTIAL_UPFRONT),
            (TERM_THREE_YEARS, DEFAULT_COMMITMENT_PAYMENT_OPTION),
        ];

        let mut previous = 0.0;
        for (term, payment_option) in ordered {
            let rate = commitment_discount_rate(term, payment_option);
            let case = format!("{term}/{payment_option}");
            assert!(
                rate > previous,
                "case {case:?}: expected a rate above the {previous} of the less favourable \
                 commitment before it, got {rate}"
            );
            assert!(
                rate < 1.0,
                "case {case:?}: expected a commitment to cost something, got a rate of {rate}"
            );
            previous = rate;
        }
        assert!(
            (commitment_discount_rate(DEFAULT_COMMITMENT_TERM, DEFAULT_COMMITMENT_PAYMENT_OPTION)
                - previous)
                .abs()
                < f64::EPSILON,
            "expected the defaults the service applies to be the schedule's maximum {previous}, \
             got {}",
            commitment_discount_rate(DEFAULT_COMMITMENT_TERM, DEFAULT_COMMITMENT_PAYMENT_OPTION)
        );
    }

    /// A term or payment option outside the model's enums cannot reach the
    /// store, and where one is asked for anyway it is served under the default
    /// the service applies FOR THAT MEMBER — resolved inside the other member's
    /// own rates, so no commitment earns a discount its payment option does
    /// not.
    #[test]
    fn an_unrecognised_member_falls_back_inside_the_schedule() {
        // (term, payment option, the rate it is served under)
        let cases = [
            ("TwoYears", PAYMENT_OPTION_NO_UPFRONT, (TERM_THREE_YEARS, PAYMENT_OPTION_NO_UPFRONT)),
            (
                "TwoYears",
                PAYMENT_OPTION_PARTIAL_UPFRONT,
                (TERM_THREE_YEARS, PAYMENT_OPTION_PARTIAL_UPFRONT),
            ),
            (
                TERM_ONE_YEAR,
                "SomeUpfront",
                (TERM_ONE_YEAR, DEFAULT_COMMITMENT_PAYMENT_OPTION),
            ),
        ];

        for (term, payment_option, (default_term, default_payment_option)) in cases {
            let actual = commitment_discount_rate(term, payment_option);
            let expected = commitment_discount_rate(default_term, default_payment_option);
            let case = format!("{term}/{payment_option}");
            assert!(
                (actual - expected).abs() < f64::EPSILON,
                "case {case:?}: expected the rate of {default_term}/{default_payment_option} \
                 ({expected}), got {actual}"
            );
        }
    }
}
