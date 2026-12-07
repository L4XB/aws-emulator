// SPDX-License-Identifier: CC0-1.0

//! The modelled FORM of the `Checksum` header member, stated once for every operation that
//! carries it.
//!
//! `PutSnapshotBlock` and `CompleteSnapshot` both bind this member to `x-amz-Checksum` and
//! both take it off the request boundary (`skip_validation`), and taking it off the
//! boundary takes its modelled constraint traits off the generated member schema with it,
//! so there is none left at the boundary to read them from. So the traits are restated
//! here, once, and each of those operations writes them into its own constraint walk — the
//! same walk, the same clause and the same ceiling on how much of a rejected value is
//! echoed that every other member it judges gets.
//!
//! One module for the member rather than one per operation: both bind the SAME target
//! shape, so the form and the clause it produces are the same, and a second copy could only
//! drift from the first. Nothing else about the value differs between the two operations —
//! neither of them refuses a value by any constraint beyond this form — so unlike the
//! sibling member in [`super::checksum_algorithm`] there is one schema here and no opt-in.

use std::sync::LazyLock;

use ::aws_smithy_schema::{Schema, ShapeId, ShapeType, TraitMap};
use ::aws_smithy_schema_server::constraints::{LengthTrait, PatternTrait};

/// The modelled `@length` of `com.amazonaws.ebs#Checksum`
/// (`smithy_query(query="shape",shape="com.amazonaws.ebs#Checksum")` reports `@length`
/// 0..64), which every member targeting that shape carries.
pub const CHECKSUM_LENGTH: (i64, i64) = (0, 64);

/// The modelled `@pattern` of `com.amazonaws.ebs#Checksum` (`^[A-Za-z0-9+/=]+$`, from the
/// same shape).
pub const CHECKSUM_PATTERN: &str = "^[A-Za-z0-9+/=]+$";

/// The FORM the model declares for `Checksum`, restated because `skip_validation` takes it
/// off the generated member schemas of both operations that carry the member.
static CHECKSUM_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(PatternTrait::new(CHECKSUM_PATTERN)));
    traits.insert(Box::new(LengthTrait::new(
        Some(CHECKSUM_LENGTH.0),
        Some(CHECKSUM_LENGTH.1),
    )));
    traits
});

/// `Checksum` as a MEMBER schema carrying [`CHECKSUM_TRAITS`], so the check is the
/// framework's walk rather than a handler's own: the violation it reports — its kind, its
/// lower-camelled path (`checksum`) and its ceiling on how much of the rejected value is
/// echoed — is the framework's too, exactly as for the sibling members each operation
/// judges beside this one.
///
/// Written into the operation's own walk rather than validated here on its own, so a
/// request breaking several of an operation's constraints at once is reported in ONE
/// envelope, as the boundary would have reported it.
///
/// The shape id is the TARGET shape's rather than one input shape's member id (the sibling
/// schemas, each used by a single operation, name theirs): two input shapes bind this
/// member, so neither member id would be true of both. Nothing reads it — the path a clause
/// states comes from the member name below — so what it names is the shape whose
/// constraints these are.
pub static CHECKSUM_SCHEMA: LazyLock<Schema> = LazyLock::new(|| {
    Schema::new_member(
        ShapeId::from_static("com.amazonaws.ebs#Checksum", "com.amazonaws.ebs", "Checksum"),
        ShapeType::String,
        "Checksum",
        0,
    )
    .with_traits(&CHECKSUM_TRAITS)
});
