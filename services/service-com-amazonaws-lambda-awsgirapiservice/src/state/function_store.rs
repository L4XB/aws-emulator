// SPDX-License-Identifier: CC0-1.0

//! The REGION a function belongs to: which functions a request can reach, and how a
//! `FunctionName` is resolved against them.
//!
//! # A function is a regional resource
//!
//! A Lambda function lives in ONE Region — the one it was created in, which every ARN it is
//! named by carries (`arn:<partition>:lambda:<region>:<account>:function:<name>`) — and is
//! reachable only through that Region's endpoint. So the Region is part of what identifies a
//! function rather than a label on it, and a request resolves a `FunctionName` only against
//! the functions of the Region it was SENT to: a name no function of that Region was created
//! under names nothing here, even while another Region holds one under the same name.
//!
//! Every record carries the Region it was created in ([`FunctionRecord::region`]), and that
//! is what scopes a lookup: [`ComAmazonawsLambdaAwsgirapiserviceState::function`],
//! [`ComAmazonawsLambdaAwsgirapiserviceState::function_mut`] and
//! [`ComAmazonawsLambdaAwsgirapiserviceState::functions_in`] are the readings of
//! [`ComAmazonawsLambdaAwsgirapiserviceState::functions`] every request-facing resolution
//! goes through — [`crate::state::resolve_function`] for the operations that address one
//! function, and `ListFunctions` for the listing of them — so a function of another Region
//! is absent from all of them at once.
//!
//! An identifier that NAMES a Region is judged before anything is looked up, because the two
//! Regions disagreeing is a fact about the request rather than about what the store holds:
//! [`crate::state::foreign_region_function_message`] states that refusal.
//!
//! The background work this service drives on behalf of a request already resolved — an
//! asynchronous event's delivery attempts, an event source's poller, a durable execution's
//! steps — reaches the record it is driving by name and is not a resolution of a caller's
//! identifier, so it does not pass through here.

use super::*;

impl ComAmazonawsLambdaAwsgirapiserviceState {
    /// The function `name` created in `region`, or `None` when that Region holds no function
    /// under that name — including when ANOTHER Region holds one.
    #[must_use]
    pub fn function(&self, region: &str, name: &str) -> Option<&FunctionRecord> {
        self.functions
            .get(name)
            .filter(|record| record.region == region)
    }

    /// [`Self::function`] for an operation that CHANGES the function it resolves.
    #[must_use]
    pub fn function_mut(&mut self, region: &str, name: &str) -> Option<&mut FunctionRecord> {
        self.functions
            .get_mut(name)
            .filter(|record| record.region == region)
    }

    /// Every function created in `region`, in function-name order — the functions a request
    /// made in that Region can see at all.
    pub fn functions_in<'s>(
        &'s self,
        region: &'s str,
    ) -> impl Iterator<Item = &'s FunctionRecord> + 's {
        self.functions
            .values()
            .filter(move |record| record.region == region)
    }
}
