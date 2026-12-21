// SPDX-License-Identifier: CC0-1.0

//! The BUILT-IN slot types Amazon Lex V2 publishes, which are the only slot types a slot may
//! elicit values for without the bot defining one.
//!
//! The modelled `BuiltInOrCustomSlotTypeId`
//! (`smithy_query(query="shape",shape="BuiltInOrCustomSlotTypeId")`) admits two forms —
//! `AMAZON.<name>` and a plain id — so a reference carrying the Amazon prefix
//! ([`super::BUILT_IN_SLOT_TYPE_PREFIX`]) names a slot type Amazon Lex supplies rather than
//! one of the locale's own. The FORM alone does not make it one: the signature has to name a
//! slot type Amazon Lex really publishes, and the catalogue below is that list, as the Amazon
//! Lex V2 documentation of its built-in slot types publishes it. A signature outside it
//! resolves to no slot type at all, exactly as an id naming no custom slot type of the locale
//! does.
//!
//! The catalogue is also what `ListBuiltInSlotTypes` reads back, SCOPED to the language and
//! locale the request names: a built-in slot type is published for a locale or it is not
//! ([`built_in_slot_type_published_in_locale`]), and the listing of a locale holds exactly
//! the signatures published for it.

/// Every signature Amazon Lex V2 publishes a built-in slot type under.
///
/// Source: the Amazon Lex V2 documentation of its built-in slot types — the same catalogue
/// `ListBuiltInSlotTypes` reads back. Sorted by signature, which is the order that listing's
/// own `SlotTypeSignature` sort attribute names.
pub const BUILT_IN_SLOT_TYPE_SIGNATURES: &[&str] = &[
    "AMAZON.AlphaNumeric",
    "AMAZON.City",
    "AMAZON.Confirmation",
    "AMAZON.Country",
    "AMAZON.Date",
    "AMAZON.Duration",
    "AMAZON.EmailAddress",
    "AMAZON.FirstName",
    "AMAZON.FreeFormInput",
    "AMAZON.LastName",
    "AMAZON.Number",
    "AMAZON.Percentage",
    "AMAZON.PhoneNumber",
    "AMAZON.State",
    "AMAZON.StreetName",
    "AMAZON.Time",
    "AMAZON.UKPostalCode",
];

/// The signatures Amazon Lex V2 publishes for ONE language and locale only, each beside
/// that locale.
///
/// A built-in slot type is published for a locale or it is not, and a listing of the
/// built-ins of a locale holds exactly the ones published for it. Every entry of
/// [`BUILT_IN_SLOT_TYPE_SIGNATURES`] is published for every supported locale
/// ([`super::SUPPORTED_LOCALES`]) except the ones named here: the documentation of
/// `AMAZON.UKPostalCode` publishes it for English (GB) alone, which is also the locale its
/// own signature names.
pub const LOCALE_BOUND_BUILT_IN_SLOT_TYPES: &[(&str, &str)] = &[("AMAZON.UKPostalCode", "en_GB")];

/// Does Amazon Lex publish the built-in slot type `signature` for `locale_id`?
///
/// A signature outside [`LOCALE_BOUND_BUILT_IN_SLOT_TYPES`] is published for every locale
/// this service supports, so it is in every locale's listing; one inside it is published
/// for the single locale recorded beside it and is in no other locale's listing.
#[must_use]
pub fn built_in_slot_type_published_in_locale(signature: &str, locale_id: &str) -> bool {
    LOCALE_BOUND_BUILT_IN_SLOT_TYPES
        .iter()
        .find(|(bound, _)| *bound == signature)
        .is_none_or(|(_, locale)| *locale == locale_id)
}

/// Every built-in slot type signature Amazon Lex publishes for `locale_id`, sorted by
/// signature — the order [`BUILT_IN_SLOT_TYPE_SIGNATURES`] already holds, which is the one
/// `ListBuiltInSlotTypes`'s own `SlotTypeSignature` sort attribute names.
#[must_use]
pub fn built_in_slot_types_in_locale(locale_id: &str) -> Vec<&'static str> {
    BUILT_IN_SLOT_TYPE_SIGNATURES
        .iter()
        .copied()
        .filter(|signature| built_in_slot_type_published_in_locale(signature, locale_id))
        .collect()
}

/// Every member of the modelled `BuiltInSlotTypeSortAttribute` enum
/// (`smithy_query(query="shape",shape="BuiltInSlotTypeSortAttribute")`).
pub const BUILT_IN_SLOT_TYPE_SORT_ATTRIBUTES: [&str; 1] = ["SlotTypeSignature"];

/// The number of built-ins one page of a built-in listing holds.
///
/// The modelled `BuiltInsMaxResults` admits the single value 20
/// (`smithy_query(query="shape",shape="BuiltInsMaxResults")`, `@range(min:20,max:20)`), so
/// that is both the page size a request may ask for and the one a request asking for none
/// is served.
pub const BUILT_INS_PAGE_SIZE: usize = 20;

/// Does `slot_type_id` name a built-in slot type this service publishes
/// ([`BUILT_IN_SLOT_TYPE_SIGNATURES`])?
///
/// The comparison is exact: the signatures are published values, so a near miss — another
/// case, another name, a signature Amazon Lex publishes no slot type under — names none.
#[must_use]
pub fn is_published_built_in_slot_type(slot_type_id: &str) -> bool {
    BUILT_IN_SLOT_TYPE_SIGNATURES.contains(&slot_type_id)
}

#[cfg(test)]
mod tests {
    use super::super::{is_built_in_slot_type, SUPPORTED_PARENT_SLOT_TYPE_SIGNATURE};
    use super::*;

    /// RULE: a reference in the Amazon form resolves only when the catalogue publishes a slot
    /// type under that exact signature; the form alone resolves to nothing.
    #[test]
    fn only_a_published_built_in_slot_type_signature_resolves() {
        // (case, the reference, whether Amazon Lex publishes a slot type under it)
        let rows: [(&str, &str, bool); 8] = [
            // Entries of the catalogue the issue's traces do not cite.
            ("a duration", "AMAZON.Duration", true),
            ("a postal code", "AMAZON.UKPostalCode", true),
            ("free-form input", "AMAZON.FreeFormInput", true),
            ("a name no built-in slot type carries", "AMAZON.NotASlotType", false),
            ("the Amazon namespace alone", "AMAZON.", false),
            // A built-in INTENT signature is not a slot type signature.
            ("a built-in intent", "AMAZON.HelpIntent", false),
            ("another case of a published signature", "AMAZON.NUMBER", false),
            ("a custom slot type id", "PizzaSizes", false),
        ];

        for (case, slot_type_id, published) in rows {
            assert_eq!(
                is_published_built_in_slot_type(slot_type_id),
                published,
                "case {case:?}: expected published={published}, got {:?}",
                is_published_built_in_slot_type(slot_type_id)
            );
        }
    }

    /// RULE: every published signature carries the prefix the modelled shape gives a built-in
    /// reference, the catalogue lists each of them once, and the one signature a custom slot
    /// type may extend is one of them.
    #[test]
    fn the_catalogue_holds_each_published_signature_once() {
        let mut seen: Vec<&str> = Vec::new();
        for signature in BUILT_IN_SLOT_TYPE_SIGNATURES {
            assert!(
                is_built_in_slot_type(signature),
                "case {signature:?}: expected the modelled built-in form, got {signature:?}"
            );
            assert!(
                !seen.contains(signature),
                "case {signature:?}: expected one entry per signature, got a second"
            );
            seen.push(signature);
        }
        assert!(
            is_published_built_in_slot_type(SUPPORTED_PARENT_SLOT_TYPE_SIGNATURE),
            "the signature a custom slot type may extend must be a published built-in, got \
             {SUPPORTED_PARENT_SLOT_TYPE_SIGNATURE:?}"
        );
    }

    /// RULE: a locale's built-ins are the catalogue's entries Amazon Lex publishes for that
    /// locale; one published for a single locale is in that locale's listing and in no
    /// other's.
    #[test]
    fn a_locale_holds_the_built_in_slot_types_published_for_it() {
        // (case, the locale, a signature, whether it is published for that locale)
        let rows: [(&str, &str, &str, bool); 7] = [
            ("a postal code in the locale publishing it", "en_GB", "AMAZON.UKPostalCode", true),
            ("a postal code in another English locale", "en_US", "AMAZON.UKPostalCode", false),
            ("a postal code in a non-English locale", "ja_JP", "AMAZON.UKPostalCode", false),
            ("a number in the first supported locale", "ar_AE", "AMAZON.Number", true),
            ("a duration in the last supported locale", "zh_CN", "AMAZON.Duration", true),
            ("free-form input in a Spanish locale", "es_419", "AMAZON.FreeFormInput", true),
            ("a confirmation in a Nordic locale", "nb_NO", "AMAZON.Confirmation", true),
        ];

        for (case, locale_id, signature, published) in rows {
            let listed = built_in_slot_types_in_locale(locale_id);
            assert_eq!(
                listed.contains(&signature),
                published,
                "case {case:?}: expected {signature} published={published} for {locale_id}, got \
                 {listed:?}"
            );
            assert_eq!(
                built_in_slot_type_published_in_locale(signature, locale_id),
                published,
                "case {case:?}: expected published={published}, got {:?}",
                built_in_slot_type_published_in_locale(signature, locale_id)
            );
        }
    }

    /// RULE: every supported locale's listing is the catalogue in signature order, minus
    /// exactly the signatures published for some other locale alone.
    #[test]
    fn every_locale_lists_the_catalogue_in_signature_order() {
        for (locale_id, _) in super::super::SUPPORTED_LOCALES {
            let listed = built_in_slot_types_in_locale(locale_id);
            let mut sorted = listed.clone();
            sorted.sort_unstable();
            assert_eq!(
                listed, sorted,
                "case {locale_id:?}: expected the listing sorted by signature, got {listed:?}"
            );

            let bound_elsewhere = LOCALE_BOUND_BUILT_IN_SLOT_TYPES
                .iter()
                .filter(|(_, locale)| *locale != locale_id)
                .count();
            assert_eq!(
                listed.len(),
                BUILT_IN_SLOT_TYPE_SIGNATURES.len() - bound_elsewhere,
                "case {locale_id:?}: expected the catalogue minus {bound_elsewhere} entries \
                 published for another locale, got {} entries",
                listed.len()
            );
            for signature in &listed {
                assert!(
                    is_published_built_in_slot_type(signature),
                    "case {locale_id:?}: expected every listed signature in the catalogue, got \
                     {signature:?}"
                );
            }
        }
    }
}
