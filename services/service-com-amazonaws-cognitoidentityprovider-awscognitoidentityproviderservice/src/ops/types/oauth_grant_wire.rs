// SPDX-License-Identifier: CC0-1.0

//! The OAuth grant types an app client of this service may be configured for, as
//! AWS admits them on the wire.
//!
//! `AllowedOAuthFlows` carries "the OAuth grant types that you want your app
//! client to generate for clients in managed login authentication"
//! (`smithy_query(query="doc",shape="CreateUserPoolClientRequest",member="AllowedOAuthFlows")`),
//! and the published model snapshot in this directory's `smithy-model/` declares
//! three of them while the endpoint ADMITS a fourth, the JWT-bearer assertion
//! grant: a refusal of a value outside the set enumerates the set the endpoint
//! accepts, and that enumeration names `jwt_bearer` beside the three the snapshot
//! declares. Taken from the snapshot alone, a refusal would tell a caller that a
//! grant this endpoint accepts is not a grant at all, and configuring it would be
//! refused as naming a value that does not exist.
//!
//! So the value set is declared from this crate's overlay model
//! (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`),
//! which restates the enumerated type with every value the snapshot declares plus
//! that one, and the two app-client write operations' inputs are generated from
//! the same overlay (`create_user_pool_client_types.rs`,
//! `update_user_pool_client_types.rs`) so the set the framework validates against
//! and the set a refusal states are one set.
#![allow(unused_imports)]

use super::*;

/// The values `OAuthFlowType` accepts on the wire: the snapshot's own three
/// grants, beside the JWT-bearer assertion grant this crate's overlay model
/// declares with them.
pub const O_AUTH_FLOW_TYPE_VALUES: &[&str] = &[
    "client_credentials",
    "code",
    "implicit",
    "jwt_bearer",
];
