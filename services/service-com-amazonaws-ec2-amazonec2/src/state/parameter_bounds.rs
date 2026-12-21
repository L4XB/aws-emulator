// SPDX-License-Identifier: CC0-1.0

//! The published parameter bounds this service has to enforce by hand, and the sentences
//! EC2 refuses a request that violates one with.
//!
//! EC2 models no error shapes and puts no `@range` on most of the members it publishes a
//! valid range for, so both the bound and its refusal live in the handlers. A refusal is
//! part of the contract a caller programs against — a client that reads the limit out of
//! the message, or branches on the code, has to see what the real service says — so the
//! sentence a handler answers is EC2's own for that violation CLASS, carrying the bound
//! that operation publishes, never a description of the limit composed here.
//!
//! One definition per class, so two operations cannot word the same refusal differently.

use super::*;

/// The smallest page an operation that publishes no larger minimum will serve: one item.
/// A page of NONE is not a page, so zero and below is refused whatever else an operation
/// publishes.
pub const SMALLEST_PAGE_SIZE: i32 = 1;

/// The name EC2 reports a `Filters` entry that names no filter at all by.
///
/// An entry carrying values but no `Name` is still an entry the operation cannot use, and
/// the refusal has to say WHICH entry: EC2 names the absent one rather than quoting an
/// empty name, so an operator can see what the request actually sent.
pub const UNNAMED_FILTER: &str = "null";

/// The filter a `Filters` entry NAMES, as the refusals of this service quote it: the name the
/// request gave, or [`UNNAMED_FILTER`] when the request carried no `Name` for the entry at all.
///
/// An entry that gives a filter's values and no name — the request a caller sends by forgetting
/// the name — names NO filter, and EC2 quotes the absent name rather than leaving the quotes
/// empty. The ONE reading of that member, so no two reads of this crate can quote an unnamed
/// entry differently, and the name answered is always one the refusal can state. A `Name` the
/// request DID carry is quoted as it stands, whatever it holds.
pub fn named_filter(name: Option<&str>) -> &str {
    name.unwrap_or(UNNAMED_FILTER)
}

/// How EC2 refuses a page size below the smallest one an operation publishes: HTTP 400
/// `InvalidParameterValue`, in the sentence [`max_results_below_bound_message`] words —
/// the value the request sent, in spaced parentheses, and the minimum that operation's
/// `MaxResults` publishes.
///
/// The one constructor every hand-enforced page-size floor of this crate answers through,
/// so the code and the wording of that refusal cannot drift between operations. Both
/// variable parts come from the request and from the operation's own published minimum, so
/// an operation whose minimum differs is refused with its own bound rather than with a
/// number copied from another.
pub fn max_results_below_published_minimum<E>(
    value: i32,
    minimum: i32,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(max_results_below_bound_message(
        &value.to_string(),
        &minimum.to_string(),
    ))
}

/// How EC2 states a parameter the request left out: `The request must include the <Member>
/// parameter. Add the required parameter and retry the request.`
///
/// One of the two sentences EC2's `MissingParameter` carries — the one the input validation of
/// the surfaces added to EC2 after it words, naming the member as the MODEL declares it, the
/// rest being fixed text, so nothing of one run's request is written into the template. Answered
/// both by a handler that resolves an absent member itself ([`missing_required_parameter`]) and
/// by the refusal override for the `@required` members the boundary resolves
/// ([`absent_required_member_message`]), so the two cannot word it differently.
pub fn missing_required_parameter_message(member: &str) -> String {
    format!(
        "The request must include the {member} parameter. Add the required parameter and retry \
         the request."
    )
}

/// How EC2 refuses a value a member's INTEGER type cannot read: `Invalid integer value
/// <value>`.
///
/// Fixed text — `Invalid integer value ` — and one variable part, the value the REQUEST wrote
/// under that member, bounded the way every echoed caller-chosen value of this crate is
/// ([`echoed_resource_id`]). The sentence names neither the member nor the form it expected: a
/// value that is no integer at all is refused for what it IS, and EC2 answers it under
/// [`INVALID_PARAMETER_VALUE`] — the code a client branches on for a parameter it must fix —
/// rather than under the code the framework's reader gives a body it could not read.
///
/// The ONE definition of that sentence, answered by the one screen this service reads an
/// integer parameter through ([`crate::service::integer_parameters`]), so every operation that
/// declares an integer member refuses an unreadable value identically.
pub fn invalid_integer_value_message(value: &str) -> String {
    format!("Invalid integer value {}", echoed_resource_id(value))
}

/// The INTEGER LITERAL form a value has to be inside for a member the model declares as an
/// integer: an optional sign and decimal digits.
///
/// The framework describes a refused value STRUCTURALLY — the rule it failed, out of a closed
/// vocabulary this crate cannot extend
/// (`aws_smithy_schema_server::constraints::ViolationKind`) — and leaves the words to the
/// service, so a value outside this form is reported as the form it failed and read back under
/// this same key where the refusal is worded
/// ([`crate::service::parameter_refusals`]). Written as the pattern that form is, so a reader
/// of either side sees what was asked of the value.
pub const INTEGER_LITERAL_FORM: &str = "^-?[0-9]+$";

/// Whether `value` is inside [`INTEGER_LITERAL_FORM`] as the ec2Query reader reads one: the
/// text, with surrounding whitespace ignored the way that reader ignores it, parses as an
/// integer the member's declared width can hold.
///
/// `bits` is the width the model declares for the member — 8, 16, 32 or 64 — so the screen
/// answers for the value AND the type that carries it: a value no integer type could read and
/// one too large for the member's own type are the same mistake to a caller, which is a value
/// that member cannot be given.
pub fn is_integer_literal_of_width(value: &str, bits: u32) -> bool {
    let Ok(read) = value.trim().parse::<i64>() else {
        return false;
    };
    match bits {
        8 => i8::try_from(read).is_ok(),
        16 => i16::try_from(read).is_ok(),
        32 => i32::try_from(read).is_ok(),
        _ => true,
    }
}

/// How EC2 refuses a member's value outside the inclusive range that member publishes:
/// HTTP 400 `InvalidParameterValue`, "Value (`<value>`) for parameter `<member>` is
/// invalid. Valid values are from `<min>` to `<max>`."
///
/// The ONE definition of that sentence, so two operations holding different members to their
/// own published bounds cannot word one refusal differently. Every variable part comes from
/// the request and from the member's own published bounds, so nothing of one run is written
/// into the template.
pub fn value_outside_published_range<E>(
    value: i64,
    (min, max): (i64, i64),
    member: &str,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(format!(
        "Value ({value}) for parameter {member} is invalid. Valid values are from {min} to \
         {max}."
    ))
}

/// `value` if the inclusive published bounds `(min, max)` admit it, or the refusal
/// [`value_outside_published_range`] words for one they do not.
///
/// The one reading of a bounded integer this service has to hold by hand, taken over `i64` so
/// a member published in any narrower integer can be widened into it and answered with its own
/// bounds.
pub fn require_within_published_range<E>(
    value: i64,
    bounds: (i64, i64),
    member: &str,
) -> Result<i64, crate::scaffolded::Scaffolded<E>> {
    let (min, max) = bounds;
    if (min..=max).contains(&value) {
        return Ok(value);
    }
    Err(value_outside_published_range(value, bounds, member))
}

/// How EC2's CORE parameter validator states a parameter the request left out: `The request
/// must contain the parameter <parameter>`.
///
/// The other of the two sentences EC2's `MissingParameter` carries, and the one the surfaces of
/// the original EC2 and VPC objects answer. It names the parameter as the ec2Query WIRE spells
/// it — lowerCamel, the spelling `aws_smithy_schema_server::constraints::path` reports a member
/// under — where [`missing_required_parameter_message`] names the modelled member; the rest is
/// fixed text, so nothing of one run's request is written into the template. The sentence every
/// handler of this crate that resolves an absent parameter itself answers, so the two sides of
/// dispatch cannot word one refusal differently.
pub fn missing_wire_parameter_message(parameter: &str) -> String {
    format!("The request must contain the parameter {parameter}")
}

/// How EC2's request-PARAMETER layer states a value the member that carried it cannot take:
/// `Value (<value>) for parameter <parameter> is invalid`.
///
/// The sentence ENDS there. It states the value the request sent and the member that carried
/// it, and nothing of the rule the value failed — which is what separates it from the same
/// layer's reading of an id that resolves to nothing, whose sentence closes with a period and
/// is built from this one ([`unresolvable_parameter_value`]), and from the clauses that go on
/// to state the rule after it. Both variable parts come from the request, with the echo bounded
/// the way every caller-chosen value this crate quotes back is ([`echoed_resource_id`]), so
/// nothing of one run is written into the template.
///
/// The ONE place that sentence is built, so no two members refused by that layer can word the
/// class differently.
pub fn invalid_value_for_parameter_message(parameter: &str, value: &str) -> String {
    format!(
        "Value ({value}) for parameter {parameter} is invalid",
        value = echoed_resource_id(value),
    )
}

/// Refuse a value the member that carried it cannot take: HTTP 400
/// [`INVALID_PARAMETER_VALUE`] with the sentence [`invalid_value_for_parameter_message`] words.
pub fn invalid_value_for_parameter<E>(
    parameter: &str,
    value: &str,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(invalid_value_for_parameter_message(parameter, value))
}

/// How EC2 states that two members of one request may not be used together: `The parameter
/// '<parameter>' may not be used in combination with '<other>'.`
///
/// Fixed text around the two members, each quoted as the ec2Query WIRE spells it — the
/// spelling the request carried them under — so the caller can map the complaint back to what
/// it sent. Nothing of one run's values is written into it: the members are named, never their
/// contents.
///
/// `parameter` is the member the refusal is ABOUT and `other` the one it may not accompany, in
/// the order EC2's recorded refusal names them.
pub fn parameters_not_combinable_message(parameter: &str, other: &str) -> String {
    format!("The parameter '{parameter}' may not be used in combination with '{other}'.")
}

/// How EC2 states that a member may be used ONLY beside another: `The parameter '<parameter>'
/// may only be used in combination with '<other>'.`
///
/// The dependent half of [`parameters_not_combinable_message`] — the same fixed text around the
/// same two quoted WIRE member names, differing in the one word that says whether the pair must
/// not or must accompany each other. A member whose value only means something as part of
/// asking another resource for something is refused this way, and nothing of one run's values is
/// written into it.
pub fn parameters_only_combinable_message(parameter: &str, other: &str) -> String {
    format!("The parameter '{parameter}' may only be used in combination with '{other}'.")
}

/// How the surfaces that validate their own input by LISTING what the request left out state a
/// parameter it did not carry: `Missing required parameter in request: <Member>.`
///
/// The third sentence EC2's `MissingParameter` carries, naming the member as the MODEL declares
/// it and closing with a full stop; the rest is fixed text, so nothing of one run's request is
/// written into the template. Which sentence an operation answers is a fact of the API SURFACE
/// it belongs to, recorded by its callers ([`MISSING_REQUIRED_PARAMETER_IN_REQUEST_INPUT_SHAPES`])
/// exactly as the other two are, and both sides of dispatch answer it from here — the boundary
/// for a member it resolves as absent ([`absent_required_member_message`]) and the handler for
/// one that arrives EMPTY, which is the same mistake.
pub fn missing_required_parameter_in_request_message(member: &str) -> String {
    format!("Missing required parameter in request: {member}.")
}

/// The input shapes whose operation states an absent `@required` member as
/// [`missing_required_parameter_in_request_message`] words it.
///
/// Keyed to the INPUT SHAPE because that is the one key that names the members of ONE operation,
/// so EVERY `@required` member of an operation named here is refused in that operation's own
/// sentence rather than only the member some recording happened to leave out — the same keying
/// [`CORE_PARAMETER_VALIDATOR_INPUT_SHAPES`] uses. An operation not named here keeps its own
/// surface's sentence: the route-table EXPORT, which takes the same required member as the
/// search below, is recorded answering the core validator's sentence instead, so the wording
/// belongs to the operation rather than to the member or to the Transit Gateway surface.
pub const MISSING_REQUIRED_PARAMETER_IN_REQUEST_INPUT_SHAPES: &[&str] =
    &["SearchTransitGatewayRoutesRequest"];

/// How EC2 refuses a request that carried no filter at all for an operation whose `Filters` is
/// `@required`: `Filters cannot be null or empty`.
///
/// Fixed text with no variable part, and about the member rather than about the request's shape:
/// an operation that SELECTS what it reports with filters can report nothing until it is given
/// one, so a filter list that is absent and one that arrives empty are the same mistake and EC2
/// states both this way. Named here so the boundary refusal and the handler's own check on an
/// empty list answer one sentence.
pub const FILTERS_CANNOT_BE_NULL_OR_EMPTY: &str = "Filters cannot be null or empty";

/// The path the boundary's constraint walk reports an absent `Filters` member under: the
/// member's own name in lowerCamel, which is how `aws_smithy_schema_server::constraints::path`
/// spells a member. Named here so the one place that reads a violation path and the one that
/// words the refusal cannot drift apart.
pub const FILTERS_MEMBER_PATH: &str = "filters";

/// The input shapes whose operation EC2 refuses an absent `@required` member on through its CORE
/// parameter validator, which words the refusal [`missing_wire_parameter_message`].
///
/// EC2 answers `MissingParameter` in two sentences, and WHICH of them an operation answers is a
/// fact of the API SURFACE that operation belongs to, recorded by its callers — exactly as the
/// two sentences for a page size outside a published range are
/// ([`RECORDED_PAGE_SIZE_WORDINGS`]). The surfaces of the original EC2 and VPC objects — the
/// network-interface attachment, the subnet, the security-group reference — are refused by the
/// core parameter validator and answer its sentence; the surfaces added later (IPAM, Client VPN,
/// the Transit Gateway attachments, Capacity Manager) are refused by their own input validation
/// and answer [`missing_required_parameter_message`], which is therefore the default.
///
/// Keyed to the INPUT SHAPE because that is the one key that names the members of ONE operation,
/// so EVERY `@required` member of an operation named here is refused in that operation's own
/// sentence rather than only the member some recording happened to leave out.
pub const CORE_PARAMETER_VALIDATOR_INPUT_SHAPES: &[&str] = &[
    "AttachNetworkInterfaceRequest",
    "DetachNetworkInterfaceRequest",
    "CreateSubnetRequest",
    "DeleteSubnetRequest",
    "DescribeSecurityGroupReferencesRequest",
    // The SECURITY GROUP create is one of those original objects too, and its own handler
    // already answers the core validator's sentence for either of its required members when
    // the request carries the member EMPTY ([`crate::ops::create_security_group`]), so the
    // boundary that resolves the member as ABSENT has to answer the same sentence — one code
    // and one wording whichever side of dispatch found the absence. Read from the recorded
    // failure of an `AWS::EC2::SecurityGroup` declared without a description, whose
    // CloudFormation event quotes this service answering `The request must contain the
    // parameter GroupDescription` (in the behavioral corpus `simparity-behavioral-aws-v1`,
    // check `cloudformation__ec2.cfn-ec2-securitygroup-schema-structure-defers-to-ec2-api-\
    // and-warns`).
    "CreateSecurityGroupRequest",
    // The KEY PAIR import is another of those original objects, and its own handler already
    // answers the core validator's sentence for either of its required members when the
    // request carries the member EMPTY ([`crate::state::validate_key_pair_name`] and
    // [`crate::ops::import_key_pair`]), so the boundary that resolves a member as ABSENT has
    // to answer the same sentence — one code and one wording whichever side of dispatch found
    // the absence.
    "ImportKeyPairRequest",
];

/// The parameter EC2 names the security groups a reference report is asked about by.
///
/// `DescribeSecurityGroupReferencesRequest$GroupId` targets the LIST shape `GroupIds`
/// (`smithy_query(query="operation",operation="DescribeSecurityGroupReferences")`), the member
/// itself keeping the singular name the ec2Query wire indexes its entries under. EC2's refusal
/// names the LIST the service reads the ids into, so the parameter is that shape's name in the
/// lowerCamel the core validator spells a parameter in.
pub const SECURITY_GROUP_IDS_PARAMETER: &str = "groupIds";

/// The parameters EC2 names the description and the name of a security group create by: the
/// names the ec2Query wire carries `CreateSecurityGroupRequest`'s two required members under.
///
/// Named here so the boundary refusal of an ABSENT member and the handler's own refusal of one
/// that arrives EMPTY answer one spelling ([`crate::ops::create_security_group`]).
pub const SECURITY_GROUP_DESCRIPTION_PARAMETER: &str = "GroupDescription";
/// See [`SECURITY_GROUP_DESCRIPTION_PARAMETER`].
pub const SECURITY_GROUP_NAME_PARAMETER: &str = "GroupName";

/// The parameter EC2 names ONE security group by, as the ec2Query wire spells a single-id
/// member — the lowerCamel spelling the core validator reports a member under, where the two
/// above keep the capitalised spelling their own recorded refusal carries.
///
/// Named here so every operation that resolves an absent `GroupId` itself — the group's
/// attribute writers ([`crate::ops::modify_security_group_attribute`],
/// [`crate::ops::reset_security_group_attribute`]) — words that refusal the same way.
pub const SECURITY_GROUP_ID_PARAMETER: &str = "groupId";

/// The parameter EC2 names the ATTRIBUTE an action reads, writes or resets by, as the
/// ec2Query wire spells it — the same name [`unknown_attribute_parameter_value`] quotes the
/// value under, so a request that named no attribute at all and one that named an attribute
/// the action cannot act on both complain about the same parameter.
pub const ATTRIBUTE_PARAMETER: &str = "attribute";

/// The parameter EC2's core validator names for a required member whose own name is not the name
/// it reads the value under: `(input shape, member path, parameter)`.
///
/// One entry per member whose target shape, rather than the member, is what the refusal names
/// ([`SECURITY_GROUP_IDS_PARAMETER`]). A member not named here is reported by the path the
/// constraint walk gives, which is already the wire's own spelling.
pub const RECORDED_WIRE_PARAMETER_SPELLINGS: &[(&str, &str, &str)] = &[
    (
        "DescribeSecurityGroupReferencesRequest",
        "groupId",
        SECURITY_GROUP_IDS_PARAMETER,
    ),
    // The security group create's two required members are read under the names the ec2Query
    // wire carries them: `CreateSecurityGroupRequest$Description` has the `@xmlName`
    // `GroupDescription` (`smithy_query(query="operation",operation="CreateSecurityGroup")`),
    // and `$GroupName` declares none, so the wire carries the member's own name. Those are the
    // parameters EC2's validator names — the description's being the spelling the recorded
    // CloudFormation failure of a group declared without it quotes — and the same two this
    // operation's handler names for a member that arrives empty.
    (
        "CreateSecurityGroupRequest",
        "description",
        SECURITY_GROUP_DESCRIPTION_PARAMETER,
    ),
    (
        "CreateSecurityGroupRequest",
        "groupName",
        SECURITY_GROUP_NAME_PARAMETER,
    ),
    // The key pair import reads both of its required members under the names the ec2Query wire
    // carries them: `ImportKeyPairRequest$KeyName` and `$PublicKeyMaterial` each declare that
    // `ec2QueryName` (`smithy_query(query="operation",operation="ImportKeyPair")`), which is
    // the spelling EC2's validator names, and the same two this operation's handler names for a
    // member that arrives empty.
    ("ImportKeyPairRequest", "keyName", KEY_PAIR_NAME_WIRE_PARAMETER),
    (
        "ImportKeyPairRequest",
        "publicKeyMaterial",
        PUBLIC_KEY_MATERIAL_PARAMETER,
    ),
];

/// The parameter EC2's core validator names a key pair's NAME by where it refuses the import
/// for leaving it out: the `ec2QueryName` the model declares on `ImportKeyPairRequest$KeyName`,
/// which is the member's own name rather than the lowerCamel the constraint walk reports a path
/// in.
///
/// Named here so the boundary refusal of an ABSENT name and the handler's own refusal of one
/// that arrives EMPTY answer one spelling ([`crate::state::validate_key_pair_name`]).
pub const KEY_PAIR_NAME_WIRE_PARAMETER: &str = "KeyName";

/// The parameter EC2's core validator names the imported PUBLIC KEY by, from the same
/// `ec2QueryName` on `ImportKeyPairRequest$PublicKeyMaterial` — see
/// [`KEY_PAIR_NAME_WIRE_PARAMETER`].
pub const PUBLIC_KEY_MATERIAL_PARAMETER: &str = "PublicKeyMaterial";

/// The parameter EC2's core validator names the member at `path` of `input_shape` by: the path
/// the constraint walk reports, unless that member's recorded spelling differs
/// ([`RECORDED_WIRE_PARAMETER_SPELLINGS`]).
pub fn wire_parameter_name(input_shape: Option<&str>, path: &str) -> String {
    RECORDED_WIRE_PARAMETER_SPELLINGS
        .iter()
        .find(|(shape, member, _)| Some(*shape) == input_shape && *member == path)
        .map_or_else(
            || path.to_string(),
            |(_, _, parameter)| (*parameter).to_string(),
        )
}

/// The wire parameter GROUP EC2 names a member under where the whole refusal is that name:
/// `(input shape, member path, parameter group)`.
///
/// EC2's query validator refuses some absent members by stating the parameter group it reads
/// the value under and NOTHING else — no sentence around it — which is the third of the three
/// answers [`absent_required_member_message`] gives. The group is not a spelling of the
/// member: `ModifyReservedInstancesRequest$TargetConfigurations` is read under the
/// `TargetReservedInstancesConfigurationSet` group, where the model declares the member's
/// `xmlName` as the list's ITEM type
/// (`smithy_query(query="operation",operation="ModifyReservedInstances")`), so the group a
/// member belongs to is recorded here rather than derived.
///
/// Keyed on `(input shape, member path)` — the one key that names a member of ONE operation —
/// because both the group's name and the fact that this surface states it alone are facts of
/// that operation recorded by its callers, exactly as the page-size wordings are
/// ([`RECORDED_PAGE_SIZE_WORDINGS`]). A member not named here keeps the sentence its surface
/// words, so nothing is answered with a group name this service has not recorded.
pub const RECORDED_PARAMETER_GROUP_ONLY_REFUSALS: &[(&str, &str, &str)] = &[(
    "ModifyReservedInstancesRequest",
    "targetConfigurations",
    "TargetReservedInstancesConfigurationSet",
)];

/// The parameter group EC2 answers as the WHOLE message for the absent member at `path` of
/// `input_shape`, or `None` when that member's refusal is a sentence
/// ([`RECORDED_PARAMETER_GROUP_ONLY_REFUSALS`]).
pub fn parameter_group_only_refusal(input_shape: Option<&str>, path: &str) -> Option<&'static str> {
    RECORDED_PARAMETER_GROUP_ONLY_REFUSALS
        .iter()
        .find(|(shape, member, _)| Some(*shape) == input_shape && *member == path)
        .map(|(_, _, parameter)| *parameter)
}

/// The sentence EC2 refuses a request that left out the `@required` member at `path` of
/// `input_shape` with, under the one code it answers that refusal with
/// ([`MISSING_PARAMETER`]).
///
/// Five answers, read off the member and the surface rather than off the request:
///
/// * a required FILTER LIST is [`FILTERS_CANNOT_BE_NULL_OR_EMPTY`], the sentence EC2 states
///   that member's own non-empty rule in, whichever operation carries it;
/// * a member whose refusal EC2 states as the WIRE PARAMETER GROUP ALONE
///   ([`RECORDED_PARAMETER_GROUP_ONLY_REFUSALS`]) is that group's name and nothing else, with
///   no sentence around it;
/// * an operation of a surface the core parameter validator refuses
///   ([`CORE_PARAMETER_VALIDATOR_INPUT_SHAPES`]) answers
///   [`missing_wire_parameter_message`], naming the parameter as the wire spells it;
/// * an operation whose surface LISTS what the request left out
///   ([`MISSING_REQUIRED_PARAMETER_IN_REQUEST_INPUT_SHAPES`]) answers
///   [`missing_required_parameter_in_request_message`];
/// * every other operation answers [`missing_required_parameter_message`], naming the member as
///   the model declares it.
///
/// `input_shape` is the input being read; `None` — a refusal given before any input shape was
/// read — takes the default, never another request's surface.
pub fn absent_required_member_message(input_shape: Option<&str>, path: &str) -> String {
    if path == FILTERS_MEMBER_PATH {
        return FILTERS_CANNOT_BE_NULL_OR_EMPTY.to_string();
    }
    if let Some(parameter) = parameter_group_only_refusal(input_shape, path) {
        return parameter.to_string();
    }
    if input_shape.is_some_and(|shape| CORE_PARAMETER_VALIDATOR_INPUT_SHAPES.contains(&shape)) {
        return missing_wire_parameter_message(&wire_parameter_name(input_shape, path));
    }
    if input_shape
        .is_some_and(|shape| MISSING_REQUIRED_PARAMETER_IN_REQUEST_INPUT_SHAPES.contains(&shape))
    {
        return missing_required_parameter_in_request_message(&declared_member_name(path));
    }
    missing_required_parameter_message(&declared_member_name(path))
}

/// The SENTENCE one API surface of EC2 words a page size outside its published range with.
///
/// One refusal class, several wordings: the surfaces of the original EC2 and VPC objects state
/// the value, the parameter and the bound, where the surfaces added later state the limit or the
/// whole published range. Each variant interpolates only the value the REQUEST sent and the
/// bound the member's own `@range` publishes, so an operation whose range differs is refused
/// with its own numbers; the variants that state the whole range carry it, because the
/// constraint walk reports only the bound that was missed.
#[derive(Debug, Clone, Copy)]
pub enum PageSizeWording {
    /// `Value ( <value> ) for parameter <parameter> is invalid. Expecting a value smaller
    /// <clause> <bound>.` — the sentence EC2's core parameter validator words, which names the
    /// member the way that surface spells it and either admits the bound or excludes it.
    ValueForParameter {
        /// How this surface spells the member: `maxResults` on the wire, or `MaxResults` as the
        /// model declares it.
        parameter: &'static str,
        /// `than` where the sentence excludes the bound, `than or equal to` where it admits it.
        clause: &'static str,
    },
    /// `The requested max results (<value>) is larger than limit (<bound>).` — the sentence
    /// that states the limit the request overshot rather than the member that carried it.
    AgainstLimit,
    /// `MaxResults must be between <minimum> and <maximum>` — the sentence that states the whole
    /// published range, whichever end the value fell outside.
    WithinRange {
        /// The `(minimum, maximum)` of the member's own `@range`
        /// (`smithy_query(query="operation", …)` reports it on `MaxResults`).
        published: (i32, i32),
    },
    /// `The MaxResults parameter cannot be larger than <bound>.` — the sentence that names
    /// the member and states the bound as a limit the parameter may not pass, rather than
    /// stating the value the request sent.
    ParameterAgainstBound,
    /// `The number of requested max results must be between <minimum> and <maximum>.` — the
    /// same rule stated of the COUNT of results, which is how the IPAM surface words it.
    CountWithinRange {
        /// The `(minimum, maximum)` this sentence states, as AWS states them for that surface.
        published: (i32, i32),
    },
    /// `MaxResults must be greater than <bound>.` — the sentence that names the member and the
    /// one bound that was missed.
    ComparedWithBound,
    /// `Value (<value>) for parameter <parameter> is invalid. ` — the PARAMETER layer's own
    /// clause, which names the member and the value and states no reason after the separating
    /// space, exactly as that layer refuses a filter name
    /// ([`invalid_filter_parameter_value`]).
    ParameterLayer {
        /// The member as that layer names it.
        parameter: &'static str,
    },
    /// `Value ( <value> ) for parameter <parameter> is invalid. Expecting a value from (
    /// <minimum> ) to  ( <maximum> ).` — the sentence that states the WHOLE permitted
    /// interval, whichever end the value fell outside, rather than only the bound it missed.
    ///
    /// The spacing is AWS's own: one space inside each group, and TWO before the group
    /// carrying the maximum.
    WithinInterval {
        /// How this surface spells the member.
        parameter: &'static str,
        /// The `(minimum, maximum)` of the member's own `@range`, which the sentence states
        /// in full where the constraint walk reports only the bound that was missed.
        published: (i32, i32),
    },
    /// `Invalid value for parameter <parameter>, value: <value>, valid min value: <bound>` —
    /// the sentence that names the parameter, the value the request sent and the smallest page
    /// it may ask for, and ends without a stop. Recorded for the FLOOR alone
    /// ([`PageSizeWording::recorded_below_smallest_only`]).
    AgainstValidBound {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `The <parameter> isn't valid.` — the sentence that names the member and nothing of the
    /// request at all, this surface's whole answer for a page size it will not serve. Recorded
    /// for the FLOOR alone ([`PageSizeWording::recorded_below_smallest_only`]).
    ParameterNotValid {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `Expected to be provided a positive <parameter> parameter.` — the sentence that states
    /// the rule the page size broke rather than the value or the bound. Recorded for the FLOOR
    /// alone ([`PageSizeWording::recorded_below_smallest_only`]).
    PositiveParameter {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `The specified <parameter> value isn't valid. The value must be <bound> or greater.` —
    /// the sentence that names the member and the smallest page the operation serves, and
    /// nothing of the request. Recorded for the FLOOR alone
    /// ([`PageSizeWording::recorded_below_smallest_only`]).
    SpecifiedValueAgainstBound {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `Value ( <value> ) for parameter <parameter> is invalid. Expecting a value greater than
    /// <bound - 1>` — the core validator's sentence with the bound EXCLUDED by naming its
    /// neighbour (the largest page size the operation refuses) and no stop at the end.
    /// Recorded for the FLOOR alone ([`PageSizeWording::recorded_below_smallest_only`]).
    ValueForParameterPastBound {
        /// How this surface spells the member.
        parameter: &'static str,
    },
}

impl PageSizeWording {
    /// Whether this sentence is one recorded for the FLOOR of a published range alone — the
    /// words a surface refuses a page size BELOW the smallest page it serves with, which say
    /// nothing about a page size above its ceiling.
    ///
    /// A surface recorded on one bound only keeps, on the other, the code and the sentence
    /// every paged operation whose own wording is not recorded answers
    /// ([`DEFAULT_PAGE_SIZE_WORDING`]) rather than a ceiling sentence this service has not
    /// recorded: "must be 1 or greater" is no answer for a page size of 2000.
    fn recorded_below_smallest_only(self) -> bool {
        matches!(
            self,
            Self::AgainstValidBound { .. }
                | Self::ParameterNotValid { .. }
                | Self::PositiveParameter { .. }
                | Self::SpecifiedValueAgainstBound { .. }
                | Self::ValueForParameterPastBound { .. }
        )
    }

    /// This surface's sentence for `value`, refused against `bound` — the bound the constraint
    /// walk reports — on the `outside` end of the published range.
    pub fn message(self, value: &str, bound: &str, outside: PageSizeBound) -> String {
        if outside == PageSizeBound::Largest && self.recorded_below_smallest_only() {
            return Self::ValueForParameter {
                parameter: DEFAULT_PAGE_SIZE_WORDING.0,
                clause: DEFAULT_PAGE_SIZE_WORDING.1,
            }
            .message(value, bound, outside);
        }
        match self {
            Self::ValueForParameter { parameter, clause } => {
                page_size_message(parameter, clause, value, bound, outside)
            }
            Self::AgainstLimit => format!(
                "The requested max results ({value}) is {relation} than limit ({bound}).",
                relation = outside.relation(),
            ),
            Self::WithinRange {
                published: (minimum, maximum),
            } => format!("MaxResults must be between {minimum} and {maximum}"),
            Self::ParameterAgainstBound => format!(
                "The MaxResults parameter cannot be {relation} than {bound}.",
                relation = outside.relation(),
            ),
            Self::CountWithinRange {
                published: (minimum, maximum),
            } => format!(
                "The number of requested max results must be between {minimum} and {maximum}."
            ),
            Self::ComparedWithBound => format!(
                "MaxResults must be {comparison} than {bound}.",
                comparison = outside.comparison(),
            ),
            Self::ParameterLayer { parameter } => {
                format!("Value ({value}) for parameter {parameter} is invalid. ")
            }
            Self::WithinInterval {
                parameter,
                published: (minimum, maximum),
            } => format!(
                "Value ( {value} ) for parameter {parameter} is invalid. \
                 Expecting a value from ( {minimum} ) to  ( {maximum} )."
            ),
            Self::AgainstValidBound { parameter } => format!(
                "Invalid value for parameter {parameter}, value: {value}, valid min value: \
                 {bound}"
            ),
            Self::ParameterNotValid { parameter } => format!("The {parameter} isn't valid."),
            Self::PositiveParameter { parameter } => {
                format!("Expected to be provided a positive {parameter} parameter.")
            }
            Self::SpecifiedValueAgainstBound { parameter } => format!(
                "The specified {parameter} value isn't valid. The value must be {bound} or \
                 greater."
            ),
            Self::ValueForParameterPastBound { parameter } => format!(
                "Value ( {value} ) for parameter {parameter} is invalid. Expecting a value \
                 greater than {refused}",
                refused = largest_refused_page_size(bound),
            ),
        }
    }
}

/// The largest page size a surface whose floor sentence EXCLUDES its bound names in that
/// sentence: the value just below `bound`, the smallest page the operation serves
/// ([`PageSizeWording::ValueForParameterPastBound`]).
///
/// Derived from the bound the constraint walk reports — the member's own `@range` minimum — so
/// an operation publishing another floor states its own neighbour rather than a copied number.
/// A bound that is no integer is stated as the walk reported it, which cannot happen for a
/// `@range` the model declares.
fn largest_refused_page_size(bound: &str) -> String {
    bound.trim().parse::<i64>().map_or_else(
        |_| bound.to_string(),
        |smallest_served| smallest_served.saturating_sub(1).to_string(),
    )
}

/// How EC2's own refusal of a page size OUTSIDE the range ONE operation publishes reads, for
/// the operations whose refusal its callers recorded.
///
/// One refusal class, several recorded answers. `DescribeSubnets` names the member as the model
/// declares it and admits the bound itself ("smaller than or equal to 1000"), while
/// `DescribeSecurityGroups` names it in lowerCamel and excludes it ("smaller than 1000"), the
/// surfaces added later state the limit or the whole published range instead, and the code
/// differs per operation and per BOUND: the paged describes whose refusal was recorded
/// elsewhere answer EC2's own [`INVALID_MAX_RESULTS`]. WHICH an operation answers is a fact of
/// that operation recorded by its caller and not of the bound, exactly as the two sentences for
/// a page size below the minimum differ ([`max_results_below_bound_message`]) — so it is keyed
/// to the INPUT SHAPE being read, the one key that names a member of one operation.
#[derive(Debug, Clone, Copy)]
pub struct RecordedPageSizeRefusal {
    /// The input shape whose request this reads the refusal for, as the model names it.
    pub input_shape: &'static str,
    /// The code EC2 answers a page size BELOW the smallest page this operation serves with.
    pub below_smallest_code: &'static str,
    /// The code EC2 answers a page size ABOVE the largest page it serves with.
    pub above_largest_code: &'static str,
    /// The sentence this operation's surface words that refusal with, on both bounds of its
    /// published range — unless it is one recorded for the FLOOR alone
    /// ([`PageSizeWording::recorded_below_smallest_only`]), where a page size above the ceiling
    /// keeps the sentence every paged operation whose own wording is not recorded answers.
    pub wording: PageSizeWording,
}

/// The recorded refusals themselves, one per operation.
///
/// An operation NOT named here keeps the code and the sentence every other paged operation
/// answers: [`INVALID_MAX_RESULTS`] with [`DEFAULT_PAGE_SIZE_WORDING`] for a page size it will
/// not page with, either side of its published range.
pub const RECORDED_PAGE_SIZE_WORDINGS: &[RecordedPageSizeRefusal] = &[
    RecordedPageSizeRefusal {
        input_shape: "DescribeSecurityGroupsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "maxResults",
            clause: "than",
        },
    },
    RecordedPageSizeRefusal {
        input_shape: "DescribeSubnetsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "MaxResults",
            clause: "than or equal to",
        },
    },
    RecordedPageSizeRefusal {
        input_shape: "DescribeVpcsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "MaxResults",
            clause: "than or equal to",
        },
    },
    // `DescribeNetworkInterfaces` publishes `DescribeNetworkInterfacesMaxResults`, `@range`
    // 5..1000 (`smithy_query(query="operation",operation="DescribeNetworkInterfaces")`), and
    // its recorded refusals name the member as the MODEL declares it and admit the bound
    // itself, on EITHER side of that range, under the code EC2 answers for a parameter
    // carrying a value it cannot use — the same pair the VPC describe beside it was recorded
    // with, rather than this service's own page-size code on the floor.
    RecordedPageSizeRefusal {
        input_shape: "DescribeNetworkInterfacesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "MaxResults",
            clause: "than or equal to",
        },
    },
    // The route table describe is recorded answering the code EC2 gives for a parameter value
    // it cannot use rather than its own page-size code, in the sentence that names the member as
    // the model declares it (`DescribeRouteTablesMaxResults`, `@range` 5..100, so the bound it
    // states is its own) — the same pair the VPC describe beside it answers.
    RecordedPageSizeRefusal {
        input_shape: "DescribeRouteTablesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "MaxResults",
            clause: "than or equal to",
        },
    },
    // The security group RULE describe is recorded answering that same code over the sentence
    // every paged operation whose own wording is not recorded answers
    // ([`DEFAULT_PAGE_SIZE_WORDING`], which spells the member in lowerCamel): the code is this
    // operation's own fact, the wording is the service's default.
    RecordedPageSizeRefusal {
        input_shape: "DescribeSecurityGroupRulesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            clause: DEFAULT_PAGE_SIZE_WORDING.1,
        },
    },
    // `DescribeTransitGatewayRouteTables` publishes a maximum of 1000 (`MaxResults`
    // `@range` 5..1000) and is refused by the PARAMETER layer, which states no reason after
    // the separating space and names the member as the model declares it; a page size past
    // the ceiling carries the code EC2 uses for a parameter value it cannot use.
    RecordedPageSizeRefusal {
        input_shape: "DescribeTransitGatewayRouteTablesRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ParameterLayer {
            parameter: "MaxResults",
        },
    },
    // The managed prefix list describe states the limit the request overshot.
    RecordedPageSizeRefusal {
        input_shape: "DescribeManagedPrefixListsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::AgainstLimit,
    },
    // The BYOIP CIDR describe states the bound its `MaxResults` may not pass
    // (`DescribeByoipCidrsMaxResults`, `@range` 1..100), naming the member as the model
    // declares it and the value not at all, under EC2's own [`INVALID_MAX_RESULTS`].
    RecordedPageSizeRefusal {
        input_shape: "DescribeByoipCidrsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ParameterAgainstBound,
    },
    // The Reachability Analyzer describes state the whole range their `MaxResults`
    // publishes (`NetworkInsightsMaxResults`, `@range` 1..100).
    RecordedPageSizeRefusal {
        input_shape: "DescribeNetworkInsightsPathsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::WithinRange {
            published: NETWORK_INSIGHTS_PAGE_SIZE_RANGE,
        },
    },
    // The IPAM discovery reads state the same rule of the COUNT of results, with the bounds
    // AWS states in that sentence.
    RecordedPageSizeRefusal {
        input_shape: "GetIpamDiscoveredAccountsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::CountWithinRange {
            published: IPAM_DISCOVERY_STATED_PAGE_SIZE_RANGE,
        },
    },
    // The per-pool IPAM allocation read states that same rule of the COUNT of results, with
    // the bounds its own `MaxResults` publishes.
    RecordedPageSizeRefusal {
        input_shape: "GetIpamPoolAllocationsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::CountWithinRange {
            published: IPAM_POOL_ALLOCATION_PAGE_SIZE_RANGE,
        },
    },
    // `GetVpnConnectionDeviceTypes` names the member and the one bound that was missed
    // (`GVCDMaxResults`, `@range` 200..1000).
    RecordedPageSizeRefusal {
        input_shape: "GetVpnConnectionDeviceTypesRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ComparedWithBound,
    },
    // `GetManagedPrefixListAssociations` publishes 5..255
    // (`GetManagedPrefixListAssociationsMaxResults`), and a page size below that floor is
    // recorded carrying the code EC2 answers for a parameter value it cannot use rather than
    // its own page-size code: EC2 is not uniform here, so this operation's floor refusal is
    // keyed to it instead of taking the default. Its sentence is the one every paged operation
    // whose own wording is not recorded answers ([`DEFAULT_PAGE_SIZE_WORDING`]).
    RecordedPageSizeRefusal {
        input_shape: "GetManagedPrefixListAssociationsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ValueForParameter {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            clause: DEFAULT_PAGE_SIZE_WORDING.1,
        },
    },
    // The reads OF THE INSTANCE-TYPE CATALOG state the whole permitted interval, whichever end
    // the value fell outside, each with the bounds its OWN member publishes: `DITOMaxResults`
    // carries `@range` 5..1000 and `DITMaxResults` 5..100
    // (`smithy_query(query="operation",operation="DescribeInstanceTypeOfferings")` and
    // `…="DescribeInstanceTypes"`), so neither states the other's numbers.
    RecordedPageSizeRefusal {
        input_shape: "DescribeInstanceTypeOfferingsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::WithinInterval {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            published: INSTANCE_TYPE_OFFERINGS_PAGE_SIZE_RANGE,
        },
    },
    RecordedPageSizeRefusal {
        input_shape: "DescribeInstanceTypesRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::WithinInterval {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            published: INSTANCE_TYPES_PAGE_SIZE_RANGE,
        },
    },
    // The declarative-policies report read names the parameter, the value and the smallest page
    // it serves, under EC2's own page-size code
    // (`smithy_query(query="operation",operation="DescribeDeclarativePoliciesReports")` reports
    // `DeclarativePoliciesMaxResults`, `@range` 1..1000, so the bound it states is its own).
    RecordedPageSizeRefusal {
        input_shape: "DescribeDeclarativePoliciesReportsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::AgainstValidBound {
            parameter: "MaxResults",
        },
    },
    // The Capacity Manager data-export read states the member and nothing else, under the code
    // EC2 answers for a parameter value it cannot use.
    RecordedPageSizeRefusal {
        input_shape: "DescribeCapacityManagerDataExportsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ParameterNotValid {
            parameter: "MaxResults",
        },
    },
    // The root-volume replacement read states the RULE a page size below its floor broke — a
    // page size has to be positive — rather than the value or the bound.
    RecordedPageSizeRefusal {
        input_shape: "DescribeReplaceRootVolumeTasksRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::PositiveParameter {
            parameter: "MaxResults",
        },
    },
    // The VPC endpoint association read is refused by the core parameter validator, whose
    // sentence EXCLUDES the bound by naming the largest page size it refuses (`MaxResults2`,
    // `@range` 1..100, so the sentence states 0).
    RecordedPageSizeRefusal {
        input_shape: "DescribeVpcEndpointAssociationsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ValueForParameterPastBound {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // The three AMI-usage surfaces state the member in the lowerCamel the wire spells it and the
    // smallest page they serve. The image-findings read is the one of the three recorded
    // carrying EC2's `InvalidParameter` — the code for a parameter the service cannot use — where
    // the two report reads carry its parameter-VALUE code, so each keeps the code its caller
    // recorded.
    RecordedPageSizeRefusal {
        input_shape: "GetImageFindingsRequest",
        below_smallest_code: INVALID_PARAMETER,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::SpecifiedValueAgainstBound {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // `DescribeImageUsageReportEntriesMaxResults` and `DescribeImageUsageReportsMaxResults`
    // publish a minimum and NO maximum
    // (`smithy_query(query="operation",operation="DescribeImageUsageReports")`), so these two
    // surfaces can only ever be refused on the floor.
    RecordedPageSizeRefusal {
        input_shape: "DescribeImageUsageReportEntriesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::SpecifiedValueAgainstBound {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    RecordedPageSizeRefusal {
        input_shape: "DescribeImageUsageReportsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::SpecifiedValueAgainstBound {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // The volume-modification report's `MaxResults` is a plain `Integer` with no `@range`
    // (`smithy_query(query="operation",operation="DescribeVolumesModifications")`), so the floor
    // the service behind it pages with is enforced by the operation
    // ([`ENFORCED_PAGE_SIZE_MINIMUMS`]) and the refusal is the core parameter validator's own
    // sentence, naming the member as the model declares it and EXCLUDING the bound it states.
    RecordedPageSizeRefusal {
        input_shape: "DescribeVolumesModificationsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "MaxResults",
            clause: "than",
        },
    },
];

/// The `(minimum, maximum)` page size the read of WHERE INSTANCE TYPES ARE OFFERED publishes:
/// the `@range` of `DITOMaxResults`, the shape its `MaxResults` targets
/// (`smithy_query(query="operation",operation="DescribeInstanceTypeOfferings")`).
///
/// Named beside the wording that STATES it, because that sentence carries the whole interval
/// while the constraint walk reports only the bound a value missed — so the bound enforced and
/// the bounds stated cannot drift apart.
pub const INSTANCE_TYPE_OFFERINGS_PAGE_SIZE_RANGE: (i32, i32) = (5, 1000);

/// The `(minimum, maximum)` page size the read of THE INSTANCE TYPES THEMSELVES publishes: the
/// `@range` of `DITMaxResults`
/// (`smithy_query(query="operation",operation="DescribeInstanceTypes")`), which is a smaller
/// window than [`INSTANCE_TYPE_OFFERINGS_PAGE_SIZE_RANGE`] — hence one constant per member.
pub const INSTANCE_TYPES_PAGE_SIZE_RANGE: (i32, i32) = (5, 100);

/// The `(minimum, maximum)` page size the Reachability Analyzer describes publish: the
/// `@range` of `NetworkInsightsMaxResults`, the shape their `MaxResults` targets
/// (`smithy_query(query="operation",operation="DescribeNetworkInsightsPaths")`).
///
/// Named here because the sentence those operations word states the whole range while the
/// constraint walk reports only the bound a value missed, and read by the handlers that cap
/// their own page size, so the bound enforced and the bound stated cannot drift apart.
pub const NETWORK_INSIGHTS_PAGE_SIZE_RANGE: (i32, i32) = (1, 100);

/// The `(minimum, maximum)` the IPAM discovery reads STATE in their page-size sentence.
///
/// AWS words that sentence with these bounds, which are not the ones the member's own `@range`
/// publishes (`IpamMaxResults`, 1..1000): the range a request is held to is the model's, and
/// this pair is only what the sentence says. Kept beside the wording it belongs to so the two
/// cannot drift apart.
pub const IPAM_DISCOVERY_STATED_PAGE_SIZE_RANGE: (i32, i32) = (100, 1000);

/// The `(minimum, maximum)` page size the per-pool read of an IPAM pool's allocations
/// publishes: the `@range` of `GetIpamPoolAllocationsMaxResults`, the shape its `MaxResults`
/// targets (`smithy_query(query="operation",operation="GetIpamPoolAllocations")`), which is
/// also the range AWS states in that read's own page-size sentence. Kept beside the wording it
/// belongs to so the two cannot drift apart.
pub const IPAM_POOL_ALLOCATION_PAGE_SIZE_RANGE: (i32, i32) = (1000, 100_000);

/// The page-size FLOOR the service behind an operation enforces ABOVE the minimum its
/// `MaxResults` member's own `@range` publishes, keyed to the INPUT SHAPE — the one key that
/// names a member of ONE operation, exactly as the page-size codes and sentences are keyed
/// ([`RECORDED_PAGE_SIZE_WORDINGS`]).
///
/// A member's `@range` is the ENVELOPE a request has to stay inside, which the boundary walk
/// already enforces; the operation behind it may page with no page smaller than its own floor,
/// and a request asking for a smaller one is REFUSED rather than served a page the operation
/// does not serve. Keyed per operation because EC2 is not uniform here: an operation not named
/// carries only its member's published minimum.
///
/// The IPAM resource-discovery read of the accounts a discovery monitors is recorded refusing a
/// page size below 100 while its member's `IpamMaxResults` publishes a minimum of 1
/// (`smithy_query(query="operation",operation="GetIpamDiscoveredAccounts")`), stating the floor
/// and the ceiling its own sentence carries ([`IPAM_DISCOVERY_STATED_PAGE_SIZE_RANGE`]), so the
/// bound enforced is the one that sentence states.
///
/// The volume-modification report is the other end of the same rule: its `MaxResults` is a plain
/// `Integer` carrying no `@range` at all, so the member's type publishes no floor and the one the
/// read pages with is enforced here ([`VOLUME_MODIFICATION_REPORT_PAGE_SIZE_FLOOR`]).
pub const ENFORCED_PAGE_SIZE_MINIMUMS: &[(&str, i32)] = &[
    (
        "GetIpamDiscoveredAccountsRequest",
        IPAM_DISCOVERY_STATED_PAGE_SIZE_RANGE.0,
    ),
    (
        "DescribeVolumesModificationsRequest",
        VOLUME_MODIFICATION_REPORT_PAGE_SIZE_FLOOR,
    ),
];

/// The smallest page the volume-modification report pages with.
///
/// Its `MaxResults` is a plain `Integer` with no `@range` at all
/// (`smithy_query(query="operation",operation="DescribeVolumesModifications")`), so the member's
/// type says nothing about the floor and the service behind it enforces one at runtime: a page
/// size below five is refused rather than served a page the report does not serve. Five is the
/// floor the SIBLING reads of this API publish in the model itself — `DITOMaxResults` and
/// `TransitGatewayMaxResults` both carry `@range` 5..1000 — which is the value recorded for this
/// read too.
pub const VOLUME_MODIFICATION_REPORT_PAGE_SIZE_FLOOR: i32 = 5;

/// The floor the operation reading `input_shape` enforces on its page size
/// ([`ENFORCED_PAGE_SIZE_MINIMUMS`]), or `None` when it publishes none above its member's own
/// `@range`.
pub fn enforced_page_size_minimum(input_shape: &str) -> Option<i32> {
    ENFORCED_PAGE_SIZE_MINIMUMS
        .iter()
        .find(|(shape, _)| *shape == input_shape)
        .map(|(_, minimum)| *minimum)
}

/// Hold a request's `MaxResults` to the floor the operation reading `input_shape` enforces,
/// refusing a smaller page with that operation's own recorded page-size code and sentence
/// ([`recorded_page_size_code`], [`page_size_outside_range_message`]).
///
/// `Ok(())` for a request naming no page size — one that asks for no page size is not asking
/// for a page the operation will not serve — and for every operation that publishes no floor
/// above its member's `@range`. Judged from the REQUEST alone, so a handler answers it before
/// it reads any state: the value is outside what the operation pages with whatever the store
/// holds.
pub fn require_page_size_at_enforced_minimum<E>(
    input_shape: &str,
    max_results: Option<i32>,
) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    let (Some(max_results), Some(minimum)) = (max_results, enforced_page_size_minimum(input_shape))
    else {
        return Ok(());
    };
    if max_results >= minimum {
        return Ok(());
    }
    Err(crate::scaffolded::Scaffolded::service_error(
        recorded_page_size_code(Some(input_shape), PageSizeBound::Smallest)
            .unwrap_or(INVALID_MAX_RESULTS),
        400,
        page_size_outside_range_message(
            Some(input_shape),
            &max_results.to_string(),
            &minimum.to_string(),
            PageSizeBound::Smallest,
        ),
    ))
}

/// The `(parameter spelling, comparison clause)` a paged operation whose own wording is not
/// recorded answers: the member in the lowerCamel the rest of this service's `maxResults`
/// sentences name it in ([`max_results_below_bound_message`]), and the bound admitted — the
/// value a request may still ask for, which is what a `@range` bound means.
pub const DEFAULT_PAGE_SIZE_WORDING: (&str, &str) = ("maxResults", "than or equal to");

/// Which bound of the page-size range an operation publishes a value fell outside.
///
/// EC2 words both in one sentence and varies one word between them, so the two are one value
/// here rather than two sentences that could drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageSizeBound {
    /// Below the smallest page the operation serves: the sentence asks for a value GREATER
    /// than the bound.
    Smallest,
    /// Above the largest page it serves: the sentence asks for a value SMALLER than it.
    Largest,
}

impl PageSizeBound {
    /// The word EC2's sentence compares the value with.
    fn comparison(self) -> &'static str {
        match self {
            Self::Smallest => "greater",
            Self::Largest => "smaller",
        }
    }

    /// The word the sentences that state the BOUND rather than the value put the value in
    /// relation to it with: [`PageSizeWording::AgainstLimit`], which states the limit the
    /// request overshot, and [`PageSizeWording::ParameterAgainstBound`], which states the
    /// bound the parameter may not pass.
    fn relation(self) -> &'static str {
        match self {
            Self::Smallest => "smaller",
            Self::Largest => "larger",
        }
    }
}

/// Whether EC2's own refusal of a page size outside `input_shape`'s published range is
/// recorded, and the code it answers it with on the side of the range the value fell
/// `outside` — `None` for every operation that answers the code and the sentence every other
/// paged operation does.
pub fn recorded_page_size_code(
    input_shape: Option<&str>,
    outside: PageSizeBound,
) -> Option<&'static str> {
    let recorded = recorded_page_size_refusal(input_shape)?;
    Some(match outside {
        PageSizeBound::Smallest => recorded.below_smallest_code,
        PageSizeBound::Largest => recorded.above_largest_code,
    })
}

/// EC2's recorded refusal for `input_shape`, or `None` when that operation's own refusal was
/// not recorded. `None` for the input shape too — a refusal given before any input shape was
/// read — so such a refusal takes the default rather than another request's wording.
fn recorded_page_size_refusal(input_shape: Option<&str>) -> Option<&'static RecordedPageSizeRefusal> {
    RECORDED_PAGE_SIZE_WORDINGS
        .iter()
        .find(|recorded| Some(recorded.input_shape) == input_shape)
}

/// The sentence EC2 words a page size outside `input_shape`'s published range with: that
/// operation's own recorded wording, or the one every paged operation whose wording is not
/// recorded answers ([`DEFAULT_PAGE_SIZE_WORDING`]).
pub fn page_size_wording(input_shape: Option<&str>) -> PageSizeWording {
    recorded_page_size_refusal(input_shape).map_or(
        PageSizeWording::ValueForParameter {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            clause: DEFAULT_PAGE_SIZE_WORDING.1,
        },
        |recorded| recorded.wording,
    )
}

/// How EC2 states a page size outside the range an operation publishes: the value the request
/// sent, in spaced parentheses, the parameter that carried it and the bound it has to stay
/// inside — "Value ( `<value>` ) for parameter `<parameter>` is invalid. Expecting a value
/// smaller than or equal to `<bound>`."
///
/// `input_shape` is the input being read, which chooses the wording
/// ([`RECORDED_PAGE_SIZE_WORDINGS`]); `None` — a refusal given before any input shape was
/// read — takes the default. Every variable part comes from the request and the model: the
/// value as the caller sent it (already elided by the constraint walk, so echoing it cannot
/// amplify a request into an arbitrarily long response) and the bound off the member's own
/// `@range`, so an operation whose published range differs is refused with its own bound
/// rather than a copied number.
pub fn page_size_outside_range_message(
    input_shape: Option<&str>,
    value: &str,
    bound: &str,
    outside: PageSizeBound,
) -> String {
    page_size_wording(input_shape).message(value, bound, outside)
}

/// The ONE template every page-size sentence of this service is built from, so no two of them
/// can drift apart: only the parameter's spelling, the comparison clause and which bound was
/// missed vary.
pub fn page_size_message(
    parameter: &str,
    clause: &str,
    value: &str,
    bound: &str,
    outside: PageSizeBound,
) -> String {
    format!(
        "Value ( {value} ) for parameter {parameter} is invalid. Expecting a value {comparison} \
         {clause} {bound}.",
        comparison = outside.comparison(),
    )
}

/// The input shapes whose operation refuses a value outside a member's published `@range` with
/// EC2's own [`INVALID_REQUEST`] rather than with the framework's model-constraint code.
///
/// EC2 answers no error SHAPES, so the code a refused `@range` carries is a fact of the
/// operation recorded by its callers, exactly as the page-size codes are
/// ([`RECORDED_PAGE_SIZE_WORDINGS`]): the snapshot-lock surface — whose `LockDuration` and
/// `CoolOffPeriod` are the periods a lock is asked for — is recorded answering `InvalidRequest`
/// for a period outside the range the model publishes, under AWS's own validation clause for
/// the value. Keyed to the INPUT SHAPE, the one key that names the members of ONE operation, so
/// every ranged member of an operation named here is refused in that operation's own code; an
/// operation not named here keeps the framework's own refusal whole.
pub const RANGE_REFUSED_AS_INVALID_REQUEST_INPUT_SHAPES: &[&str] = &["LockSnapshotRequest"];

/// Whether the operation reading `input_shape` refuses a value outside a member's published
/// `@range` with EC2's own [`INVALID_REQUEST`]
/// ([`RANGE_REFUSED_AS_INVALID_REQUEST_INPUT_SHAPES`]).
///
/// `None` — a refusal given before any input shape was read — is `false`, so such a refusal
/// keeps the framework's own answer rather than taking another request's.
pub fn range_refused_as_invalid_request(input_shape: Option<&str>) -> bool {
    input_shape.is_some_and(|shape| RANGE_REFUSED_AS_INVALID_REQUEST_INPUT_SHAPES.contains(&shape))
}

/// How EC2 refuses a page size outside the range an operation publishes: the two bounds of
/// that range and nothing of the request.
///
/// FIXED text apart from the bounds — the sentence states the whole rule rather than the
/// value at fault, so a caller reads the range it has to stay inside off any one refusal.
pub fn max_results_outside_published_range<E>(
    minimum: i32,
    maximum: i32,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(format!(
        "Maximum results allowed are between {minimum} and {maximum}"
    ))
}

/// How EC2 refuses an instance count outside the range the action publishes: the absolute
/// range, stated as the rule, with nothing of the request in it.
///
/// What the account or a Capacity Reservation can currently SATISFY is a different refusal:
/// this one is about the parameter's own published range, so it is answered before any
/// capacity is looked at.
///
/// The wording of the validators recorded answering it: the allocation of capacity out of a
/// Capacity Reservation and the resize of one. The CREATE of a Capacity Reservation words the
/// same rule its own way ([`instance_count_value_is_invalid`]) — EC2's per-operation
/// validators do not agree about how they state a count outside its range — so which sentence
/// an operation answers is a fact of that operation, recorded by its caller.
pub fn instance_count_outside_published_range<E>(
    range: &::std::ops::RangeInclusive<i32>,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(format!(
        "The instance count isn't valid. Enter a value between {} and {} instances, \
         and try again",
        range.start(),
        range.end(),
    ))
}

/// How EC2 refuses an instance count outside the range the action publishes on the validator
/// that states the VALUE: the count the REQUEST sent, then the member it sent it for and the
/// two bounds that member admits — `<value> is an invalid value for <Member>. <Member> must be
/// between <lowest> and <highest>.`
///
/// FIXED text apart from those three: the count comes from the request and the bounds from the
/// range the operation publishes, so an operation whose range differs states its own rather
/// than a number written down here. `member` is the member as the MODEL spells it, which is
/// how the sentence names it, so no operation answering this sentence can word the member a
/// second way. The wording recorded for the CREATE of a Capacity Reservation, where the
/// allocation operations beside it answer the range-only sentence
/// ([`instance_count_outside_published_range`]).
pub fn instance_count_value_is_invalid<E>(
    member: &str,
    value: i32,
    range: &::std::ops::RangeInclusive<i32>,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(format!(
        "{value} is an invalid value for {member}. {member} must be between {lowest} and \
         {highest}.",
        lowest = range.start(),
        highest = range.end(),
    ))
}

/// How EC2 refuses a request whose `MaxCount` is below its `MinCount`: one fixed sentence,
/// naming neither count.
///
/// The rule is about the two members' ORDER, not about either value, so the sentence names
/// no value — a caller that sent the pair already knows both.
pub fn maximum_instance_count_below_minimum<E>() -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value("Maximum instance count must not be smaller than minimum instance count")
}

/// How EC2 refuses a parameter whose value has to DIFFER from another parameter's: HTTP 400
/// `InvalidParameterValue`, naming the value the request sent, the parameter it sent it for
/// and the parameter whose value it may not repeat.
///
/// FIXED text apart from those three. Both names are the names the REQUEST uses for those
/// members, so an operation whose pair is spelled another way is refused with its own names
/// rather than with a pair written down here, and one definition serves every operation that
/// publishes such a pair — two of them cannot word this refusal differently. The rule is
/// about the request's own members, so a handler answers it before resolving either value
/// against the store. The value is echoed through [`echoed_resource_id`], so naming it cannot
/// amplify a request into an arbitrarily long response.
pub fn parameter_must_differ_from<E>(
    parameter: &str,
    value: &str,
    other_parameter: &str,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(format!(
        "Invalid value {value} for {parameter}. The value of {parameter} needs to be \
         different to {other_parameter}",
        value = echoed_resource_id(value),
    ))
}

/// How EC2 refuses an `attribute` parameter naming a value the action cannot act on: the
/// value the request sent and the fixed sentence that says the service knows no such
/// attribute.
///
/// It does NOT enumerate the attributes the action does accept: a caller reads those from
/// the API reference, and an enumeration composed here would be this service's own
/// description of the rule rather than EC2's answer. One definition for every operation
/// that narrows an `*AttributeName` enum to the subset it serves. The value is echoed
/// through [`echoed_resource_id`], so naming it cannot amplify a request into an
/// arbitrarily long response.
pub fn unknown_attribute_parameter_value<E>(attribute: &str) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(unknown_attribute_parameter_value_message(attribute))
}

/// The sentence [`unknown_attribute_parameter_value`] carries, on its own: `Value (<value>)
/// for parameter attribute is invalid. Unknown attribute.`
///
/// Named separately for the catalogs whose boundary refusal this service words itself
/// ([`crate::service::parameter_refusals`]): the wording belongs to the cause rather than to
/// the side of dispatch that found it, so the handler and the boundary read it from here.
pub fn unknown_attribute_parameter_value_message(attribute: &str) -> String {
    format!(
        "Value ({}) for parameter {ATTRIBUTE_PARAMETER} is invalid. Unknown attribute.",
        echoed_resource_id(attribute)
    )
}

/// How EC2 refuses an `attribute` parameter naming a value the action cannot act on, where the
/// answer names no value at all: the fixed sentence, end to end.
///
/// The OTHER of the two sentences EC2 carries for this cause, and the one the operations that
/// WRITE an attribute answer: `ModifySnapshotAttribute` and `ResetSnapshotAttribute` were
/// recorded answering exactly this for `productCodes` — "only volume creation permissions can
/// be modified" — where the describe beside them quotes the value it was given
/// ([`unknown_attribute_parameter_value`]). Which of the two an operation answers is a fact of
/// that operation, recorded by its caller; both carry the same `InvalidParameterValue` code.
///
/// Nothing of the request reaches the message, so there is nothing to echo or to bound.
pub fn unrecognized_attribute<E>() -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value("Unrecognized attribute.")
}

/// How EC2 refuses an `attribute` parameter naming a value the action cannot act on where the
/// surface answers no attribute-specific refusal at all: HTTP 400 [`INVALID_REQUEST`] with the
/// fixed sentence `The request received was invalid.`
///
/// The THIRD of the sentences EC2 carries for this cause, and the one the AMI attribute surface
/// answers: the read and the reset of an image attribute were both recorded refusing a value
/// outside their catalog with the service's generic invalid-request code rather than with the
/// per-parameter one the instance, volume and snapshot surfaces answer
/// ([`unknown_attribute_parameter_value`] and [`unrecognized_attribute`]). Which of the three an
/// operation answers is a fact of that operation's surface, recorded by its caller.
///
/// Nothing of the request reaches the message, so there is nothing to echo or to bound.
pub fn attribute_request_is_invalid<E>() -> crate::scaffolded::Scaffolded<E> {
    invalid_request("The request received was invalid.")
}

/// How EC2 refuses a request that names more than one attribute type at once: the fixed
/// prefix and the attributes the REQUEST named, in the order the request's own members are
/// declared.
///
/// A request carrying two attributes is refused for naming two of them, whichever two they
/// are, so the names are taken from the request rather than from a pair written down here.
pub fn fields_for_multiple_attribute_types<E>(
    attributes: &[&str],
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_combination(format!(
        "Fields for multiple attribute types specified: {}",
        attributes.join(", ")
    ))
}

/// EC2's sentence for a request that names no attribute to modify at all.
///
/// Fixed text end to end: the request states no modification, so there is no value and no
/// member to name back. Public so a suite can assert the sentence this refusal carries without
/// writing it out a second time.
pub const NO_ATTRIBUTES_SPECIFIED: &str = "No attributes specified.";

/// How EC2 refuses a request whose attributes are named by the MEMBERS it carries and which
/// carries none of them: HTTP 400 [`INVALID_PARAMETER_COMBINATION`] with the fixed sentence
/// [`NO_ATTRIBUTES_SPECIFIED`].
///
/// The counterpart of [`fields_for_multiple_attribute_types`], which refuses a request naming
/// TWO of those members: what is wrong is the combination of parameters the request carries,
/// not one parameter it left out, so EC2 answers the combination class rather than
/// [`MISSING_PARAMETER`] — the attribute members are each optional, and the request named the
/// resource without saying anything to change about it.
///
/// The ONE definition of that refusal for the modify-attribute surfaces of this service, so no
/// two of them can word the same violation differently; nothing of the request reaches the
/// message, so there is nothing to echo or to bound.
pub fn no_attributes_specified<E>() -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_combination(NO_ATTRIBUTES_SPECIFIED)
}

/// How EC2 refuses a rule number outside the numbers a NUMBERED rule set admits: `Value
/// (<number>) for parameter ruleNumber is invalid. Rulenumber must be in range
/// <first>..<last>`.
///
/// Fixed text apart from two variable parts — the number the REQUEST wrote under the member,
/// and the bounds the rule set publishes — so an operation whose range differs is refused with
/// its own bounds rather than with a range copied from another. The member is named as EC2
/// names it in a message, `ruleNumber`.
///
/// The ONE definition of that sentence for the rule sets of this service whose range refusal
/// EC2 words that way: a network ACL's entries ([`NETWORK_ACL_ENTRY_RULE_NUMBERS`], whose
/// create, replace and delete all answer through it), so no two of them can word the same
/// violation differently. A Traffic Mirror filter's rules are recorded wording their own
/// range refusal instead ([`traffic_mirror_filter_rule_number_out_of_range`]), the wording
/// belonging to the rule set rather than to the violation class.
pub fn rule_number_out_of_range_message(number: i32, first: i32, last: i32) -> String {
    format!(
        "Value ({number}) for parameter ruleNumber is invalid. Rulenumber must be in range \
         {first}..{last}"
    )
}
