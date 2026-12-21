// SPDX-License-Identifier: CC0-1.0

//! The PAYMENTS plane's processed payments: what `ProcessPayment` generated, and which
//! instrument each payment type may be drawn on.
//!
//! A processed payment is MINTED by `ProcessPayment` — the call names the manager, the session
//! and the instrument the payment is made under, this emulator mints the `processPaymentId` it
//! is identified by ([`mint_process_payment_id`]) and the proof it is answered with is computed
//! from the request and the stored session and instrument ([`super::payment_proof`]). The
//! record is what makes the call `@idempotent`: a replayed `clientToken` is answered with the
//! payment that token already made rather than generating a second proof and charging the rail
//! again, which is what the `@idempotencyToken` member is for.
//!
//! The plane's own pre-condition is the sessions' ([`super::payment_manager_resolved`]): a
//! request naming a manager the account does not hold is denied before anything is read or
//! generated, and the session the payment is made in has to be one the manager owns.
//!
//! WHICH instrument a payment may be drawn on is the payment type's own rule: "For the
//! `CRYPTO_X402` and `MPP` payment types, specify the ID of a payment instrument that you
//! created. For the `AWS_BILLING_X402` payment type, specify the service-managed instrument ID
//! `aws.agentcorepayments.awsbilling.v1`. You don't create this instrument" (source:
//! `smithy_query(query="doc", shape="ProcessPaymentRequest", member="paymentInstrumentId")`),
//! which is what [`instrument_for_payment_type`] decides — the created instrument is resolved
//! against the records this plane holds, and the service-managed one against no record at all,
//! because nothing creates it.
//!
//! The plane has an explicit ceiling: `ProcessPayment` is a growth site and a caller chooses
//! the `clientToken` each insert is recorded with, so it is bounded by
//! [`MAX_PROCESSED_PAYMENTS`] and [`MAX_PROCESS_PAYMENT_IDEMPOTENCY_RECORDS`], each evicting
//! its least recently written record once that maximum is passed.

use std::time::SystemTime;

use crate::ops::types::{PaymentInput, PaymentOutput, ProcessPaymentOutput};

use super::ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState;

/// The most processed payments this emulator retains; the least recently generated one is
/// evicted once the store passes it.
///
/// An EMULATOR ceiling, not an AWS quota: every `ProcessPayment` appends a record, so without
/// one a caller looping on the call would grow the process heap without end.
pub const MAX_PROCESSED_PAYMENTS: usize = 256;

/// The most `ProcessPayment` `clientToken` records this emulator retains.
pub const MAX_PROCESS_PAYMENT_IDEMPOTENCY_RECORDS: usize = 1_000;

/// `PaymentStatus`'s one value, which is the status every processed payment reports: the
/// enum declares `PROOF_GENERATED` alone (source: smithy_query query="shape"
/// shape="PaymentStatus"), and what the call produces IS the proof.
pub const PAYMENT_STATUS_PROOF_GENERATED: &str = "PROOF_GENERATED";

/// `PaymentType` for the crypto x402 rail (source: smithy_query query="shape"
/// shape="PaymentType", values CRYPTO_X402 | MPP | AWS_BILLING_X402).
pub const PAYMENT_TYPE_CRYPTO_X402: &str = "CRYPTO_X402";

/// `PaymentType` for the MPP rail, from the same enum.
pub const PAYMENT_TYPE_MPP: &str = "MPP";

/// `PaymentType` for the Amazon Web Services Billing x402 rail, from the same enum.
pub const PAYMENT_TYPE_AWS_BILLING_X402: &str = "AWS_BILLING_X402";

/// The service-managed instrument id the AWS Billing rail is paid with: the fixed alternative
/// of `PaymentInstrumentId`'s pattern
/// `^(payment-instrument-[0-9a-zA-Z-]{15}|aws\.agentcorepayments\.awsbilling\.v1)$`, which the
/// request member documents as the id to "specify ... for the `AWS_BILLING_X402` payment type.
/// You don't create this instrument; it's available for any payment manager that has an Amazon
/// Web Services Billing payment connector."
pub const AWS_BILLING_PAYMENT_INSTRUMENT_ID: &str = "aws.agentcorepayments.awsbilling.v1";

/// The `PaymentInput` union members (source: `smithy_query(query="shape",
/// shape="PaymentInput")`), each named as the WIRE spells it, so a refusal names what the
/// caller has to send rather than what this crate calls the variant.
pub const PAYMENT_INPUT_CRYPTO_X402: &str = "cryptoX402";
pub const PAYMENT_INPUT_MPP: &str = "mpp";
pub const PAYMENT_INPUT_AWS_BILLING_X402: &str = "awsBillingX402";

/// The `PaymentInput` union member a payment of type `payment_type` is carried in: one rail,
/// one member. `None` for a type the model declares none of, which the request boundary already
/// refuses before any handler runs.
#[must_use]
pub fn payment_input_member(payment_type: &str) -> Option<&'static str> {
    match payment_type {
        PAYMENT_TYPE_CRYPTO_X402 => Some(PAYMENT_INPUT_CRYPTO_X402),
        PAYMENT_TYPE_MPP => Some(PAYMENT_INPUT_MPP),
        PAYMENT_TYPE_AWS_BILLING_X402 => Some(PAYMENT_INPUT_AWS_BILLING_X402),
        _ => None,
    }
}

/// The `PaymentInput` member the request actually CARRIED, in the same spelling, so the two
/// can be compared.
#[must_use]
pub fn payment_input_member_of(input: &PaymentInput) -> &'static str {
    match input {
        PaymentInput::cryptoX402(_) => PAYMENT_INPUT_CRYPTO_X402,
        PaymentInput::Mpp(_) => PAYMENT_INPUT_MPP,
        PaymentInput::awsBillingX402(_) => PAYMENT_INPUT_AWS_BILLING_X402,
    }
}

/// How this plane words the refusal of a request whose `paymentInput` carries another rail's
/// member than the `paymentType` it names: the two state one payment between them, so a
/// request stating two is refused rather than paid on whichever one a reader looked at first.
#[must_use]
pub fn payment_input_mismatch_message(payment_type: &str, member: &str) -> String {
    format!("paymentInput must carry the {member} member for the {payment_type} payment type.")
}

/// How it words the refusal of a request paying the AWS Billing rail with an instrument a
/// create made: that rail is paid with the service-managed instrument alone.
#[must_use]
pub fn billing_instrument_required_message() -> String {
    format!(
        "paymentInstrumentId must be {AWS_BILLING_PAYMENT_INSTRUMENT_ID} for the \
         {PAYMENT_TYPE_AWS_BILLING_X402} payment type."
    )
}

/// How it words the refusal of a request paying another rail with the service-managed
/// instrument: those rails are paid with an instrument the account created.
#[must_use]
pub fn created_instrument_required_message(payment_type: &str) -> String {
    format!(
        "paymentInstrumentId must be the ID of a payment instrument you created for the \
         {payment_type} payment type."
    )
}

/// Which instrument a payment of this type is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaymentInstrumentChoice {
    /// The service-managed AWS Billing instrument, which no create makes and no record of this
    /// plane holds.
    ServiceManaged,
    /// An instrument the account created, resolved against this plane's own records.
    Created,
}

/// Which instrument the payment type `payment_type` admits for the id `payment_instrument_id`,
/// or the sentence refusing the pair.
///
/// The rule is the request member's own documentation (see the module docs): the AWS Billing
/// rail is paid with the service-managed id, and the other rails with an id a create minted.
/// The pair is decided before anything is resolved, because an id of the wrong KIND for the
/// rail names no instrument of that rail whether or not this plane holds one.
pub fn instrument_for_payment_type(
    payment_type: &str,
    payment_instrument_id: &str,
) -> Result<PaymentInstrumentChoice, String> {
    let service_managed = payment_instrument_id == AWS_BILLING_PAYMENT_INSTRUMENT_ID;
    match (payment_type, service_managed) {
        (PAYMENT_TYPE_AWS_BILLING_X402, true) => Ok(PaymentInstrumentChoice::ServiceManaged),
        (PAYMENT_TYPE_AWS_BILLING_X402, false) => Err(billing_instrument_required_message()),
        (_, true) => Err(created_instrument_required_message(payment_type)),
        (_, false) => Ok(PaymentInstrumentChoice::Created),
    }
}

/// One processed payment: what `ProcessPayment` generated, which is what a replay of the token
/// that generated it is answered with.
#[derive(Debug, Clone)]
pub struct ProcessedPaymentRecord {
    /// Minted by [`mint_process_payment_id`]; never client-supplied.
    pub process_payment_id: String,
    /// The manager this payment was made under, as the request spelled it.
    pub payment_manager_arn: String,
    /// The session it was made in.
    pub payment_session_id: String,
    /// The instrument it was drawn on.
    pub payment_instrument_id: String,
    /// The `PaymentType` the request named.
    pub payment_type: String,
    /// The user the request named, when it named one.
    pub user_id: Option<String>,
    /// The proof that was generated, kept as it was answered: a replay of the token reports
    /// the SAME credential, because a second proof would be a second payment.
    pub payment_output: PaymentOutput,
    pub created_at: SystemTime,
    /// When this payment was last changed by a call: its creation instant, since nothing
    /// changes a generated proof.
    pub updated_at: SystemTime,
    /// The value [`ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState::next_seq`] handed
    /// this payment: its eviction order, and what keeps two payments made in the same
    /// millisecond apart.
    pub seq: u64,
}

impl ProcessedPaymentRecord {
    /// This payment as the modelled `ProcessPaymentResponse`, which is what the call that made
    /// it and every replay of its token answer with.
    ///
    /// `status` is the one value `PaymentStatus` declares
    /// ([`PAYMENT_STATUS_PROOF_GENERATED`]): a payment this plane holds a record of is one
    /// whose proof was generated.
    #[must_use]
    pub fn response(&self) -> ProcessPaymentOutput {
        ProcessPaymentOutput {
            process_payment_id: self.process_payment_id.clone(),
            payment_manager_arn: self.payment_manager_arn.clone(),
            payment_session_id: self.payment_session_id.clone(),
            payment_instrument_id: self.payment_instrument_id.clone(),
            payment_type: self.payment_type.clone(),
            status: PAYMENT_STATUS_PROOF_GENERATED.to_string(),
            payment_output: self.payment_output.clone(),
            created_at: crate::state::reported_instant(self.created_at),
            updated_at: crate::state::reported_instant(self.updated_at),
        }
    }

    /// Whether this payment is one the payment manager `payment_manager_arn` owns, on the rule
    /// the plane's other records keep ([`super::PaymentSessionRecord::owned_by`]): the ARN is
    /// compared WHOLE, so an ARN agreeing only on the id addresses a manager somewhere else.
    #[must_use]
    pub fn owned_by(&self, payment_manager_arn: &str) -> bool {
        self.payment_manager_arn == payment_manager_arn
    }
}

/// Mint a `processPaymentId` for a payment generated at `created_at`.
///
/// `ProcessPaymentId` is `^[a-fA-F0-9]{8}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{12}$`
/// with length exactly 36, which is a UUID, so the id is this tree's one rendering of sixteen
/// bytes in that form ([`::service_common::uuid_from_random_bytes`]) and nothing here spells
/// out group boundaries or version bits.
///
/// The sixteen bytes are the payment's instant in epoch milliseconds and the engine-wide
/// sequence, so two payments made inside the same millisecond differ and no id repeats; the
/// instant is the one reported beside it as `createdAt`, so the two cannot disagree.
#[must_use]
pub fn mint_process_payment_id(created_at: SystemTime, seq: u64) -> String {
    let millis = created_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since_epoch| u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX));
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&millis.to_be_bytes());
    bytes[8..].copy_from_slice(&seq.to_be_bytes());
    ::service_common::uuid_from_random_bytes(bytes)
}

impl ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState {
    /// The key a `clientToken` is remembered under: the manager it was used under and the
    /// token itself, the way the plane's other idempotent creates remember theirs
    /// ([`Self::payment_instrument_for_token`]) — so the same token used under two managers
    /// remembers both payments rather than one displacing the other.
    fn process_payment_token_key(payment_manager_arn: &str, client_token: &str) -> (String, String) {
        (
            payment_manager_arn.to_string(),
            client_token.to_string(),
        )
    }

    /// The payment this `ProcessPayment` `clientToken` already made under
    /// `payment_manager_arn`, or `None` when it has made none this store still holds.
    pub fn processed_payment_for_token(
        &self,
        payment_manager_arn: &str,
        client_token: &str,
    ) -> Option<&ProcessedPaymentRecord> {
        self.process_payment_idempotency
            .get(&Self::process_payment_token_key(
                payment_manager_arn,
                client_token,
            ))
            .and_then(|process_payment_id| self.processed_payments.get(process_payment_id))
            .filter(|held| held.owned_by(payment_manager_arn))
    }

    /// Store a generated payment, recording `client_token` as the token that made it, and hold
    /// every bound this plane declares.
    pub fn insert_processed_payment(
        &mut self,
        record: ProcessedPaymentRecord,
        client_token: Option<String>,
    ) {
        if let Some(token) = client_token {
            self.process_payment_idempotency.insert(
                Self::process_payment_token_key(&record.payment_manager_arn, &token),
                record.process_payment_id.clone(),
            );
        }
        self.processed_payments
            .insert(record.process_payment_id.clone(), record);

        while self.processed_payments.len() > MAX_PROCESSED_PAYMENTS {
            // The least recently generated payment gives way first; the ones a live workflow
            // just made are the ones a replayed token can still be answered with.
            let Some(oldest) = self
                .processed_payments
                .values()
                .min_by_key(|held| held.seq)
                .map(|held| held.process_payment_id.clone())
            else {
                break;
            };
            self.processed_payments.remove(&oldest);
            // The tokens that pointed at it go with it: a token whose payment is gone would
            // otherwise let a replay generate a SECOND proof instead of answering with the one
            // it already made.
            self.process_payment_idempotency
                .retain(|_, held| held != &oldest);
        }
        while self.process_payment_idempotency.len() > MAX_PROCESS_PAYMENT_IDEMPOTENCY_RECORDS {
            // A token whose payment is already gone is of no use to a replay, so it gives way
            // before one that can still be answered.
            let Some(oldest) = self
                .process_payment_idempotency
                .iter()
                .min_by_key(|(key, process_payment_id)| {
                    (
                        self.processed_payments
                            .get(*process_payment_id)
                            .map_or(0, |held| held.seq),
                        (*key).clone(),
                    )
                })
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.process_payment_idempotency.remove(&oldest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: which instrument a payment may be drawn on is the payment type's rule — the AWS
    /// Billing rail is paid with the service-managed id and the other rails with an id a create
    /// minted — and a pair the rule does not admit is refused by the sentence naming it.
    #[test]
    fn each_payment_type_admits_its_own_kind_of_instrument() {
        const MINTED: &str = "payment-instrument-0a1b2c3d4e5f6a7";
        // (case, the payment type, the instrument id, what the rule admits)
        let rows: Vec<(&str, &str, &str, Result<PaymentInstrumentChoice, String>)> = vec![
            (
                "the billing rail with the service-managed id",
                PAYMENT_TYPE_AWS_BILLING_X402,
                AWS_BILLING_PAYMENT_INSTRUMENT_ID,
                Ok(PaymentInstrumentChoice::ServiceManaged),
            ),
            (
                "the billing rail with a created instrument",
                PAYMENT_TYPE_AWS_BILLING_X402,
                MINTED,
                Err(billing_instrument_required_message()),
            ),
            (
                "the crypto rail with a created instrument",
                PAYMENT_TYPE_CRYPTO_X402,
                MINTED,
                Ok(PaymentInstrumentChoice::Created),
            ),
            (
                "the crypto rail with the service-managed id",
                PAYMENT_TYPE_CRYPTO_X402,
                AWS_BILLING_PAYMENT_INSTRUMENT_ID,
                Err(created_instrument_required_message(
                    PAYMENT_TYPE_CRYPTO_X402,
                )),
            ),
            (
                "the MPP rail with a created instrument",
                PAYMENT_TYPE_MPP,
                MINTED,
                Ok(PaymentInstrumentChoice::Created),
            ),
            (
                "the MPP rail with the service-managed id",
                PAYMENT_TYPE_MPP,
                AWS_BILLING_PAYMENT_INSTRUMENT_ID,
                Err(created_instrument_required_message(PAYMENT_TYPE_MPP)),
            ),
        ];

        for (case, payment_type, instrument, expected) in rows {
            let decided = instrument_for_payment_type(payment_type, instrument);
            assert_eq!(
                decided, expected,
                "case {case:?}: expected {expected:?}, got {decided:?}"
            );
        }
    }

    /// RULE: a minted `processPaymentId` is of the modelled form and no two payments share one.
    #[test]
    fn a_minted_payment_id_is_of_the_modelled_form_and_unique() {
        let at = SystemTime::UNIX_EPOCH + ::std::time::Duration::from_millis(1_800_000_000_123);
        let mut seen: Vec<String> = Vec::new();
        for (case, at, seq) in [
            ("the first payment of a millisecond", at, 1u64),
            ("the second payment of that millisecond", at, 2),
            (
                "a payment of the next millisecond",
                at + ::std::time::Duration::from_millis(1),
                3,
            ),
        ] {
            let minted = mint_process_payment_id(at, seq);
            let groups: Vec<usize> = minted.split('-').map(str::len).collect();
            assert_eq!(
                groups,
                vec![8, 4, 4, 4, 12],
                "case {case:?}: expected the modelled groups, got {minted:?}"
            );
            assert!(
                minted
                    .chars()
                    .all(|character| character == '-' || character.is_ascii_hexdigit()),
                "case {case:?}: expected hex digits and separators, got {minted:?}"
            );
            assert!(
                !seen.contains(&minted),
                "case {case:?}: expected an id of its own, got {minted:?} again"
            );
            seen.push(minted);
        }
    }
}
