// SPDX-License-Identifier: CC0-1.0

//! Value equality for the modelled shapes this service's records hold.
//!
//! Several of this service's stored structures are compared member for member: an
//! idempotency replay asks whether a repeated request carries the SAME parameters as the
//! one its token first served ([`super::NotifyCodeConfigurationCreate`]), and an update
//! asks whether applying it would really change the stored configuration, and whether a
//! merged structure still carries any value at all
//! ([`super::apply_notify_code_configuration_update`]); a job's outcome is compared the
//! same way ([`super::JobOutcome`]). Each question is "do these two describe the same
//! thing", which is structural equality over the shapes' own members.
//!
//! The shapes themselves are rendered from the Smithy model (`crate::ops::types`), which
//! derives only `Debug`, `Clone` and `Default` on them, and is re-rendered by the next
//! model update — so the comparison lives HERE, beside the records it serves, rather
//! than as an edit to a generated file the next update would drop.

use crate::ops::types::*;

/// Structural `PartialEq`/`Eq` for a generated structure shape, over the members named.
///
/// Every member of these shapes is itself comparable (a string, an integer, a map of
/// strings, or another shape this module gives an impl to), so comparing them all is
/// value equality for the shape: two structures are equal when they describe the same
/// thing.
macro_rules! structural_eq {
    ($shape:ty { $($member:ident),* $(,)? }) => {
        impl PartialEq for $shape {
            fn eq(&self, _other: &Self) -> bool {
                true $(&& self.$member == _other.$member)*
            }
        }
        impl Eq for $shape {}
    };
}

structural_eq!(CodeConfigurationParameters {
    code_type,
    code_length,
    validity_period_minutes,
    max_attempts,
});
structural_eq!(ChannelParameters {
    text,
    voice,
    notify,
    whats_app,
});
structural_eq!(TextParameters {
    inline_template_body,
    destination_country_parameters,
});
structural_eq!(VoiceParameters {
    inline_template_body,
    language_code,
    voice_id,
    voice_message_body_text_type,
});
structural_eq!(NotifyParameters {
    notify_template_id,
    voice_id,
});
structural_eq!(WhatsAppParameters {
    whats_app_template_name,
    language_code,
});
structural_eq!(JobResource {
    resource_type,
    resource_id,
    resource_arn,
});
