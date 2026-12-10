// SPDX-License-Identifier: CC0-1.0

//! The business username of a WhatsApp business phone number: what a username has to
//! look like to be adopted, which number holds one, the status that username reports,
//! and the usernames Meta reserves for a business portfolio.
//!
//! One module rather than three handlers' worth of rules, because the three username
//! operations share them: the suggestion the list offers is a username the update can
//! adopt, and the status the update reports is the one the phone-number read reports.

use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use super::{ComAmazonawsSocialmessagingSocialmessagingState, INVALID_PARAMETERS_MESSAGE};
use crate::ops::types::InvalidParametersException;

/// The `MetaWhatsAppUsernameStatus` a username carries while Meta holds it for the phone
/// number but WhatsApp users cannot see it yet: the status member documents it as
/// "reserved, when the username is held for the phone number but not yet visible".
pub const USERNAME_STATUS_RESERVED: &str = "reserved";

/// The other value that member documents: "approved, when WhatsApp users can see the
/// username". Both fit `MetaWhatsAppUsernameStatus`'s `len 1..50`.
pub const USERNAME_STATUS_APPROVED: &str = "approved";

/// How long an adopted username stays [`USERNAME_STATUS_RESERVED`] before the approval it
/// is waiting on falls due.
///
/// Emulator-chosen: Meta publishes no approval time, and the span exists so a caller
/// reading the number straight after adopting a username still sees the status the
/// adoption reported. Nothing sleeps for it — the due instant is stored and the status is
/// read off the clock ([`UsernameRecord::status_at`]), exactly as a submitted message
/// template's review is.
pub const USERNAME_APPROVAL_SPAN: Duration = Duration::from_secs(3);

/// The `transferAction` that leaves a username where it is: "With `none`, the default, the
/// request fails."
pub const TRANSFER_ACTION_NONE: &str = "none";

/// The `transferAction` that moves it: "With `force_transfer`, the username moves from the
/// other phone number to this one." The two values the member documents, both inside
/// `MetaWhatsAppUsernameTransferAction`'s `len 1..50`.
pub const TRANSFER_ACTION_FORCE_TRANSFER: &str = "force_transfer";

/// What a request asks be done when another phone number already uses the username.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferAction {
    /// [`TRANSFER_ACTION_NONE`], and what a request that names no action asks for.
    Refuse,
    /// [`TRANSFER_ACTION_FORCE_TRANSFER`].
    Force,
}

/// The transfer action a request names, or a refusal of a value that names none.
///
/// The member documents its two values, so a third names no action to take; the decision
/// is made from the REQUEST alone, so the update asks here before it resolves anything.
pub fn transfer_action(value: Option<&str>) -> Result<TransferAction, InvalidParametersException> {
    match value {
        None | Some(TRANSFER_ACTION_NONE) => Ok(TransferAction::Refuse),
        Some(TRANSFER_ACTION_FORCE_TRANSFER) => Ok(TransferAction::Force),
        Some(_) => Err(invalid_parameters()),
    }
}

/// The username a phone number adopted, as the update stored it.
#[derive(Debug, Clone)]
pub struct UsernameRecord {
    /// The username exactly as the request submitted it, which is what the read reports.
    pub value: String,
    /// When the number adopted it.
    pub adopted_at: SystemTime,
    /// When Meta's approval of it falls due, [`USERNAME_APPROVAL_SPAN`] after the
    /// adoption.
    pub approval_due_at: SystemTime,
}

impl UsernameRecord {
    /// A username adopted at `now`, with the approval it waits on falling due
    /// [`USERNAME_APPROVAL_SPAN`] later.
    pub fn adopted(value: String, now: SystemTime) -> Self {
        Self {
            value,
            adopted_at: now,
            approval_due_at: now + USERNAME_APPROVAL_SPAN,
        }
    }

    /// This username's status at `now`: [`USERNAME_STATUS_RESERVED`] until the approval it
    /// is waiting on falls due, [`USERNAME_STATUS_APPROVED`] from that instant on.
    ///
    /// Read off the clock rather than written by a timer: the move was owed at
    /// [`Self::approval_due_at`] whether or not anybody called, so every reader sees the
    /// same status at the same instant and no read changes what a later one sees.
    pub fn status_at(&self, now: SystemTime) -> &'static str {
        if now < self.approval_due_at {
            USERNAME_STATUS_RESERVED
        } else {
            USERNAME_STATUS_APPROVED
        }
    }

    /// The key this username is compared under: "Usernames are compared without regard to
    /// case."
    pub fn key(&self) -> String {
        username_key(&self.value)
    }
}

/// The key a username is compared under, so one username is never held by two numbers in
/// two casings: the member documents the comparison as case-insensitive.
pub fn username_key(username: &str) -> String {
    username.to_ascii_lowercase()
}

/// The length `MetaWhatsAppUsername` allows (`len 3..35`), which the doc states as well:
/// "A username is 3 to 35 characters long".
const MIN_USERNAME_LENGTH: usize = 3;
/// See [`MIN_USERNAME_LENGTH`].
const MAX_USERNAME_LENGTH: usize = 35;

/// The prefix a username cannot start with: "can't start with `www`".
const RESERVED_PREFIX: &str = "www";

/// The domain suffixes a username cannot end with.
///
/// The member's doc gives the rule and one example — "can't end with a domain suffix such
/// as `.com`" — so these are the generic suffixes that example stands for, written here
/// because the model carries no list of them.
const DOMAIN_SUFFIXES: [&str; 6] = ["com", "net", "org", "info", "biz", "co"];

/// Refuse a username that cannot be adopted.
///
/// The decision is made from the REQUEST alone, so the update asks here BEFORE it resolves
/// the number the request names: a caller whose username cannot be adopted learns nothing
/// from the answer about what the account holds, and the store is left as it was found.
pub fn require_adoptable_username(username: &str) -> Result<(), InvalidParametersException> {
    if is_adoptable_username(username) {
        return Ok(());
    }
    Err(invalid_parameters())
}

/// Whether `username` is one a phone number can adopt.
///
/// The member's doc states the rules a username has to satisfy beyond the modelled length
/// and alphabet, and they hold wherever a username is judged: the update refuses a request
/// that breaks one, and a suggestion that would break one is not offered, since a
/// suggestion is a username the update can adopt.
///
/// The modelled length and alphabet are checked here too. The framework refuses an INPUT
/// that breaks them before the handler runs, but a username derived from stored state
/// ([`username_suggestions`]) passes through no such check.
pub fn is_adoptable_username(username: &str) -> bool {
    // "Usernames are compared without regard to case", so each rule is read off the
    // folded value and a username in capitals is judged exactly as its lowercase form.
    let folded = username.to_ascii_lowercase();
    let length = folded.chars().count();
    if !(MIN_USERNAME_LENGTH..=MAX_USERNAME_LENGTH).contains(&length) {
        return false;
    }
    // "can contain only ... letters, digits (0-9), periods (.), and underscores (_)" —
    // `MetaWhatsAppUsername`'s own `^[a-zA-Z0-9._]+$`, folded.
    let in_alphabet = |character: char| {
        character.is_ascii_lowercase() || character.is_ascii_digit() || matches!(character, '.' | '_')
    };
    if !folded.chars().all(in_alphabet) {
        return false;
    }
    // "It must contain at least one letter, can't start or end with a period or contain
    // two consecutive periods, can't start with www, and can't end with a domain suffix".
    if !folded.chars().any(|character| character.is_ascii_lowercase()) {
        return false;
    }
    if folded.starts_with('.') || folded.ends_with('.') || folded.contains("..") {
        return false;
    }
    if folded.starts_with(RESERVED_PREFIX) {
        return false;
    }
    !DOMAIN_SUFFIXES
        .iter()
        .any(|suffix| folded.ends_with(&format!(".{suffix}")))
}

/// The usernames Meta reserves for the business portfolio whose business name is
/// `business_name`.
///
/// The real service reports what Meta holds for the portfolio. This emulator has no Meta,
/// so it derives the reservations from the portfolio's own business name — the one name
/// this service holds for it — the way [`super::derive_phone_number`] derives a number
/// from the id Meta was given: the words of the name joined the three ways a username can
/// join them (by period, by underscore, and run together). Every later call for the same
/// portfolio therefore offers the same usernames, two portfolios named differently get
/// different ones, and each one offered is a username the update can adopt
/// ([`is_adoptable_username`]) — a name that yields none is reported as the empty list the
/// output member documents.
pub fn username_suggestions(business_name: &str) -> Vec<String> {
    let words: Vec<String> = business_name
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut suggestions: Vec<String> = Vec::new();
    for candidate in [words.join("."), words.join("_"), words.concat()] {
        if is_adoptable_username(&candidate) && !suggestions.contains(&candidate) {
            suggestions.push(candidate);
        }
    }
    suggestions
}

/// The refusal a username or transfer action that cannot be accepted is answered with:
/// the service's constant parameter refusal, so nothing of the request — no username, no
/// number — reaches the message.
fn invalid_parameters() -> InvalidParametersException {
    InvalidParametersException {
        message: Some(INVALID_PARAMETERS_MESSAGE.to_string()),
    }
}

impl ComAmazonawsSocialmessagingSocialmessagingState {
    /// The phone number holding `username`, compared without regard to case, or `None`
    /// when no number in this store holds it.
    ///
    /// "Usernames are unique across WhatsApp", so the search is over every registered
    /// number rather than one account's.
    pub fn phone_number_holding_username(&self, username: &str) -> Option<String> {
        let key = username_key(username);
        self.phone_numbers
            .values()
            .find(|number| {
                number
                    .username
                    .as_ref()
                    .is_some_and(|held| held.key() == key)
            })
            .map(|number| number.phone_number_id.clone())
    }

    /// Every username this store holds, as the keys they are compared under.
    pub fn usernames_in_use(&self) -> HashSet<String> {
        self.phone_numbers
            .values()
            .filter_map(|number| number.username.as_ref())
            .map(UsernameRecord::key)
            .collect()
    }

    /// The business portfolio a registered number belongs to.
    ///
    /// A WhatsApp business phone number belongs to one business portfolio, and the linked
    /// WhatsApp Business Account is the business grouping this service models, so that
    /// account is the portfolio a username can be transferred inside.
    fn business_portfolio(&self, phone_number_id: &str) -> Option<String> {
        self.phone_numbers
            .get(phone_number_id)
            .map(|number| number.linked_account_id.clone())
    }

    /// Adopt `username` for the number stored under `phone_number_id`, and report the
    /// status the adoption leaves it in.
    ///
    /// "A phone number can have only one username", so the adoption replaces whatever that
    /// number held, freeing it for another business. A username ANOTHER number holds moves
    /// only when that number is in the same business portfolio and the request asked for
    /// the transfer; otherwise it stays where it is and the request is refused, since
    /// usernames are unique across WhatsApp.
    ///
    /// Adopting the username a number already holds leaves it as it is: the approval it is
    /// already waiting on is not re-timed, so repeating the call does not hold a username
    /// in [`USERNAME_STATUS_RESERVED`] forever.
    pub fn adopt_username(
        &mut self,
        phone_number_id: &str,
        username: &str,
        action: TransferAction,
        now: SystemTime,
    ) -> Result<&'static str, InvalidParametersException> {
        if let Some(holder) = self.phone_number_holding_username(username) {
            if holder == phone_number_id {
                return Ok(self
                    .phone_numbers
                    .get(phone_number_id)
                    .and_then(|number| number.username.as_ref())
                    .map_or(USERNAME_STATUS_RESERVED, |held| held.status_at(now)));
            }
            let portfolio = self.business_portfolio(phone_number_id);
            let same_portfolio =
                portfolio.is_some() && portfolio == self.business_portfolio(&holder);
            if !(same_portfolio && action == TransferAction::Force) {
                return Err(invalid_parameters());
            }
            if let Some(previous) = self.phone_numbers.get_mut(&holder) {
                previous.username = None;
            }
        }
        let record = UsernameRecord::adopted(username.to_string(), now);
        let status = record.status_at(now);
        if let Some(number) = self.phone_numbers.get_mut(phone_number_id) {
            number.username = Some(record);
        }
        Ok(status)
    }

    /// Give up the username the number stored under `phone_number_id` holds, so another
    /// business can claim it. A number holding none is left as it is.
    pub fn release_username(&mut self, phone_number_id: &str) {
        if let Some(number) = self.phone_numbers.get_mut(phone_number_id) {
            number.username = None;
        }
    }

    /// The usernames reserved for the business portfolio of the number stored under
    /// `phone_number_id`, less the ones a phone number already holds: a username in use is
    /// not one Meta is holding for the portfolio, and the list offers only usernames the
    /// update can adopt.
    pub fn username_suggestions_for(&self, phone_number_id: &str) -> Vec<String> {
        let Some(business_name) = self
            .phone_numbers
            .get(phone_number_id)
            .and_then(|number| self.linked_accounts.get(&number.linked_account_id))
            .map(|account| account.waba_name.as_str())
        else {
            return Vec::new();
        };
        let in_use = self.usernames_in_use();
        username_suggestions(business_name)
            .into_iter()
            .filter(|suggestion| !in_use.contains(&username_key(suggestion)))
            .collect()
    }
}

#[cfg(test)]
mod tests;
