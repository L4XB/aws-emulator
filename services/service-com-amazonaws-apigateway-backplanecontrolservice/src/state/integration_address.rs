// SPDX-License-Identifier: CC0-1.0

//! WHICH identifier of a `.../methods/{httpMethod}/integration[/responses/{statusCode}]`
//! address a refusal names when the address resolves to nothing.
//!
//! A refusal names the record the CALL ITSELF has to find already standing, not every link
//! of the URI above it. A call that reaches for an integration — the integration's own read
//! or patch, and every call on one of its integration responses — has to find the
//! INTEGRATION, so no integration standing at the addressed method is reported as the
//! integration ([`NO_SUCH_INTEGRATION`]) whichever way it is absent: the verb names no
//! method of the resource, the method was removed with the integration it carried, or the
//! method stands with an empty slot. Only the calls that write that slot THEMSELVES —
//! `PutIntegration`, which attaches an integration to a method, and `DeleteIntegration`,
//! which clears it — have to find the METHOD, so they are the ones that report it
//! ([`NO_SUCH_METHOD`]), beside the calls whose own target IS the method.
//!
//! The resource half above all of them is resolved first and reported as the resource, and
//! the `statusCode` half below the integration is reported as the status code once the
//! integration stands.
//!
//! Shared by every call addressed at an integration or at one of its integration responses,
//! so each one resolves the chain the same way and states the same sentence for the same
//! unresolvable record.

use super::*;

impl ResourceEntry {
    /// The method a `.../methods/{httpMethod}` address names on this resource, or the
    /// sentence that address is refused with.
    ///
    /// A method's verb is an IDENTIFIER resolved exactly as the request spelled it
    /// ([`crate::ops::put_method::method_key`]), so a verb outside the catalog — or one of
    /// them in another letter case — names no method here.
    pub fn method(&self, http_method: &str) -> Result<&MethodEntry, String> {
        self.methods
            .get(&crate::ops::put_method::method_key(http_method))
            .ok_or_else(|| NO_SUCH_METHOD.to_string())
    }

    /// The same lookup as [`Self::method`], for a call that WRITES on the method it
    /// addresses — its integration, or one of that integration's responses.
    pub fn method_mut(&mut self, http_method: &str) -> Result<&mut MethodEntry, String> {
        self.methods
            .get_mut(&crate::ops::put_method::method_key(http_method))
            .ok_or_else(|| NO_SUCH_METHOD.to_string())
    }

    /// The method a call that has to find an INTEGRATION standing on it addresses, or the
    /// sentence that call is refused with.
    ///
    /// The same lookup as [`Self::method`] and a different refusal: such a call reaches for
    /// the integration, so a verb that names no method of this resource leaves the
    /// integration it reached for absent exactly as an empty slot does, and both are
    /// reported as the integration ([`MethodEntry::integration`]) rather than as the method
    /// above it.
    pub fn method_for_an_integration(&self, http_method: &str) -> Result<&MethodEntry, String> {
        self.methods
            .get(&crate::ops::put_method::method_key(http_method))
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }

    /// The same lookup as [`Self::method_for_an_integration`], for a call that WRITES
    /// through the integration it has to find — a patch of it, one of its responses.
    pub fn method_for_an_integration_mut(
        &mut self,
        http_method: &str,
    ) -> Result<&mut MethodEntry, String> {
        self.methods
            .get_mut(&crate::ops::put_method::method_key(http_method))
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }
}

impl MethodEntry {
    /// The integration this method carries, or the sentence an address below an empty slot
    /// is refused with.
    ///
    /// An integration carries no identifier of its own — it is the ONE record the method
    /// holds — so the slot being empty is what makes it absent, and the sentence is the same
    /// one [`ResourceEntry::method_for_an_integration`] states for a verb that names no
    /// method at all: either way the call found no integration standing where it reached.
    pub fn integration(&self) -> Result<&GetIntegrationOutput, String> {
        self.integration
            .as_ref()
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }

    /// The same lookup as [`Self::integration`], for a call that WRITES through the
    /// integration — one of its integration responses.
    pub fn integration_mut(&mut self) -> Result<&mut GetIntegrationOutput, String> {
        self.integration
            .as_mut()
            .ok_or_else(|| NO_SUCH_INTEGRATION.to_string())
    }
}
