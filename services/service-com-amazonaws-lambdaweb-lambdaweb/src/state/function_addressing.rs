// SPDX-License-Identifier: CC0-1.0

//! How a request ADDRESSES one stored web function.
//!
//! A web function is a REGIONAL resource — the create mints its ARN in the Region the
//! call was signed for ([`super::function_arn`]) — so the Region it belongs to is part
//! of the resource's identity: the store keys every record by [`FunctionKey`], and two
//! Regions' functions are different resources even under one name.
//!
//! Every operation that addresses ONE function therefore resolves it among the
//! functions of the Region THAT call was signed for
//! ([`ComAmazonawsLambdawebLambdawebState::addressed_function`] and its writing
//! siblings): the Regions' views partition the store between them for the readers,
//! the writers and the deletes alike, exactly as the listing and the account's usage
//! count report them.

use super::{ComAmazonawsLambdawebLambdawebState, WebFunction, ARN_NAMESPACE};

/// The resource TYPE a web function's ARN names:
/// `arn:aws:lambda:<region>:<account>:web-function/<functionName>`.
pub const FUNCTION_RESOURCE_TYPE: &str = "web-function";

/// Which stored web function a call addresses: the Region the function belongs to and
/// its `functionName`.
///
/// Both halves are the resource's identity, so the store is keyed by this rather than
/// by the name alone. Ordered Region first and name second, which is why one Region's
/// records are a contiguous run of the map in `functionName` order — the order a
/// listing of that Region walks and mints its cursor from.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FunctionKey {
    /// The Region the function belongs to: "the Region where you created the web
    /// function", which is the Region the create was signed for and the Region its
    /// stored ARN names.
    pub region: String,
    /// The function's own name — its identity within that Region.
    pub name: String,
}

impl FunctionKey {
    /// The key of the function `name` in `region`.
    #[must_use]
    pub fn new(region: &str, name: &str) -> Self {
        Self {
            region: region.to_string(),
            name: name.to_string(),
        }
    }
}

/// The key of the web function a call signed for `signed_for` addresses by
/// `identifier`, or `None` when `identifier` names no function of that Region at all.
///
/// A member that addresses a stored function takes either form — "You can specify
/// either of the following: The function name, for example my-function. The function
/// ARN." (source: `smithy_query(query="doc", shape="GetWebFunctionRequest",
/// member="functionName")`) — and the Region a call is signed for is the Region it acts
/// in, so a bare name names that Region's function of that name.
///
/// An ARN states the Region, the account and the service of the resource it names, so
/// those fields are part of the identity it addresses: an ARN naming another Region,
/// another account or another service names nothing this Region's endpoint holds, and
/// the caller reports the function as absent. The same reading of an ARN's Region and
/// account the revision-key leg already applies to a key named by ARN.
#[must_use]
pub fn addressed_function_key(signed_for: &str, identifier: &str) -> Option<FunctionKey> {
    if !super::is_arn_form(identifier) {
        return Some(FunctionKey::new(signed_for, identifier));
    }
    let arn = ::service_common::arn::parse_of(identifier, ARN_NAMESPACE)?;
    // An empty field names no Region and no account, which leaves the Region the call
    // was signed for and the account it was signed by; a field that names one has to
    // name THIS one.
    if !arn.region.is_empty() && arn.region != signed_for {
        return None;
    }
    if !arn.account.is_empty() && arn.account != ::engine::EMULATOR_ACCOUNT_ID {
        return None;
    }
    let name = ::service_common::arn::resource_id_of_type(identifier, FUNCTION_RESOURCE_TYPE)?;
    Some(FunctionKey::new(signed_for, name))
}

impl ComAmazonawsLambdawebLambdawebState {
    /// The stored web function a call signed for `signed_for` addresses by
    /// `identifier`, or `None` when that Region holds none
    /// ([`addressed_function_key`]).
    ///
    /// The ONE resolution every reporting operation that acts on a single function
    /// takes, so no two of them disagree about which record — or whether any — a
    /// request reaches.
    pub fn addressed_function(&self, signed_for: &str, identifier: &str) -> Option<&WebFunction> {
        self.functions.get(&addressed_function_key(signed_for, identifier)?)
    }
}
