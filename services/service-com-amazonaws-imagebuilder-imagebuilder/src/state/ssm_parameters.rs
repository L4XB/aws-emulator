// SPDX-License-Identifier: CC0-1.0

//! The Systems Manager parameters this service resolves before it writes anything: which
//! values REFERENCE one, what the Parameter Store answers about it, and how a request naming
//! a parameter this service cannot use is refused.
//!
//! Two members of this API name a parameter of the Amazon Web Services Systems Manager
//! Parameter Store, and both are resolved at control-plane call time:
//!
//! * `Distribution.ssmParameterConfigurations[].parameterName` is "the name of the Parameter
//!   in the target Region or account. The image distribution creates the Parameter if it
//!   doesn't already exist. Otherwise, it updates the parameter"
//!   (`smithy_query(query="shape",shape="SsmParameterConfiguration")`) — so a parameter that
//!   is NOT there yet is one the distribution would mint, and a parameter that IS there has
//!   to be one this output could write: of the `String` type an image identifier is written
//!   as, under the data type the output declares
//!   ([`SsmParameterConfiguration::dataType`](https://docs.aws.amazon.com/imagebuilder/latest/APIReference/API_SsmParameterConfiguration.html),
//!   "the type of value the parameter contains"), which is the image data type when the
//!   request declares none. An existing parameter that is neither is a value of the member it
//!   arrived in that this service cannot accept, refused with nothing stored
//!   ([`RefusedSsmParameterOutput`]);
//! * `parentImage` may name "an Amazon Web Services Systems Manager (SSM) Parameter Store
//!   Parameter, prefixed by `ssm:`, followed by the parameter name or ARN", which Image
//!   Builder RESOLVES to the base image a recipe builds from — read where every identifier
//!   form of that member is read ([`super::parent_image_resolved`]).
//!
//! Systems Manager is reached the way any emulated service reaches another: the ONE
//! in-process client this tree builds that hop with
//! ([`service_common::ssm_client::ssm_client`]), over the operation callback, so this crate
//! names no other service crate and no request leaves the process. The question is put to the
//! endpoint of the Region the parameter would live in — the Parameter Store holds its
//! parameters per Region, and no Region's endpoint serves another's. Nothing is cached: a
//! parameter put a moment ago resolves at once, and one that was deleted stops resolving at
//! once.
//!
//! ## What grounds a refusal
//!
//! What Systems Manager ANSWERED, and nothing else. The three outcomes are different claims
//! ([`SsmParameterLookup`]):
//!
//! * it reported the parameter, so what that parameter is, is established and the members
//!   above are read against it;
//! * it reported that no parameter exists under the name (`ParameterNotFound`) — a fact about
//!   the value the request carried, which an output parameter is allowed and a base image
//!   reference is not;
//! * nothing answered the lookup at all — this emulator was assembled with no Systems Manager
//!   to ask, or the Region is no Region label to address one in — so nothing about the
//!   parameter is established and the call proceeds rather than refusing a value no answer
//!   placed.

use crate::ops::types::{Distribution, SsmParameterConfiguration};

/// The prefix a value carries in front of a Systems Manager parameter it names, as
/// `parentImage`'s own documentation writes it: "prefixed by `ssm:`, followed by the parameter
/// name or ARN".
const SSM_PARAMETER_REFERENCE_PREFIX: &str = "ssm:";

/// The resource-type token a refusal names a Parameter Store parameter by — the resource
/// Systems Manager reports a reference it holds nothing under under.
pub const SSM_PARAMETER_RESOURCE_TYPE: &str = "SsmParameter";

/// The member an image distribution's Parameter Store outputs arrive in, as the API addresses
/// it.
const SSM_PARAMETER_CONFIGURATIONS_MEMBER: &str = "ssmParameterConfigurations";

/// The member one such output names its parameter in, as the API addresses it.
const PARAMETER_NAME_MEMBER: &str = "parameterName";

/// The member one such output declares the kind of value it writes in, as the API addresses
/// it.
const DATA_TYPE_MEMBER: &str = "dataType";

/// The Systems Manager parameter TYPE an image distribution writes its output into: one image
/// identifier is one value, which is the `String` type's own ("a single value", as against
/// `StringList`'s comma-separated list and `SecureString`'s sealed value).
const PARAMETER_TYPE_STRING: &str = "String";

/// The `SsmParameterDataType` an image distribution writes under when the request declares
/// none: the data type an Amazon Machine Image identifier is held as
/// (`smithy_query(query="shape",shape="SsmParameterDataType")`, whose other value is plain
/// `text`), which the member's own documentation recommends for exactly that reason — "we
/// recommend the `aws:ec2:image` data type".
pub const IMAGE_SSM_PARAMETER_DATA_TYPE: &str = "aws:ec2:image";

/// The parameter `value` names, or `None` when it names no Systems Manager parameter: the
/// documented prefix with a name after it.
///
/// The ONE reading of that prefix in this crate, so every member that admits the form — the
/// base image a recipe builds from, and the reference an image build hands Amazon EC2 — agrees
/// on which values carry it and on what the parameter is called.
#[must_use]
pub fn ssm_parameter_reference(value: &str) -> Option<&str> {
    value
        .strip_prefix(SSM_PARAMETER_REFERENCE_PREFIX)
        .filter(|parameter| !parameter.is_empty())
}

/// Why a call naming a parameter the Parameter Store holds nothing under is refused: the
/// missing-resource report every unresolvable reference of this service earns, naming the kind
/// of resource the request needed ([`SSM_PARAMETER_RESOURCE_TYPE`]) and the parameter it named.
#[must_use]
pub fn missing_ssm_parameter_message(parameter: &str) -> String {
    super::missing_resource_message(SSM_PARAMETER_RESOURCE_TYPE, parameter)
}

/// What Systems Manager answered about one parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SsmParameterLookup {
    /// The Parameter Store reported the parameter.
    Held(HeldSsmParameter),
    /// Systems Manager answered that it holds no parameter under that name.
    Absent,
    /// Nothing established whether the parameter exists: no Systems Manager answered the
    /// lookup, or the Region is no Region label whose endpoint could be asked.
    Unestablished,
}

/// What the Parameter Store reported one parameter to be — the three facts the members this
/// module resolves are read against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldSsmParameter {
    /// A `ParameterType` value: `String`, `StringList` or `SecureString`.
    pub parameter_type: String,
    /// A `ParameterDataType` value, such as `text` or `aws:ec2:image`.
    pub data_type: String,
    /// The value the parameter holds, as the Parameter Store reported it.
    pub value: String,
}

/// What Systems Manager answers about the parameter `parameter`, asked at the endpoint of
/// `region`.
pub async fn ssm_parameter(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    parameter: &str,
) -> SsmParameterLookup {
    // `region` is CALLER-SUPPLIED text that ends up in an endpoint URL's authority, so it is
    // read as a Region label (`service_common::arn::region_label`, this tree's one reading of
    // that grammar) instead of being interpolated as given: a value carrying a host or path
    // delimiter would name an authority the caller chose rather than the peer this emulator
    // asks. No label, so no endpoint to ask at: the answer an unreachable Systems Manager
    // gives, which grounds no refusal.
    let Some(label) = ::service_common::arn::region_label(region) else {
        return SsmParameterLookup::Unestablished;
    };
    let answer = ::service_common::ssm_client::ssm_client(ctx.callback(), label)
        .get_parameter()
        .name(parameter)
        .send()
        .await;
    let error = match answer {
        // "Get information about a single parameter by specifying the parameter name": an
        // answer carrying the parameter is the parameter existing, and one carrying none
        // establishes nothing about it.
        Ok(output) => {
            return output
                .parameter()
                .map_or(SsmParameterLookup::Unestablished, |held| {
                    SsmParameterLookup::Held(HeldSsmParameter {
                        parameter_type: held
                            .r#type()
                            .map(|parameter_type| parameter_type.as_str().to_string())
                            .unwrap_or_default(),
                        data_type: held.data_type().unwrap_or_default().to_string(),
                        value: held.value().unwrap_or_default().to_string(),
                    })
                })
        }
        Err(error) => error,
    };
    // Systems Manager itself says it holds no parameter under that name: a fact about the
    // value the request carried.
    if error.as_service_error().is_some_and(
        ::aws_sdk_ssm::operation::get_parameter::GetParameterError::is_parameter_not_found,
    ) {
        return SsmParameterLookup::Absent;
    }
    // At `warn`: a deployment where this hop fails is one where this resolution does not run
    // at all, which is worth seeing, and it IS why a parameter was not resolved. The caller's
    // own value is rendered in its escaped `Debug` form, so a name carrying a newline cannot
    // forge a log line.
    ::tracing::warn!(
        parameter = ?parameter,
        error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
        "an SSM parameter could not be resolved against the emulator's Systems Manager"
    );
    SsmParameterLookup::Unestablished
}

/// One `ssmParameterConfigurations` output this service cannot accept: where it sits in the
/// request, the parameter it named, and which requirement that parameter broke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedSsmParameterOutput {
    /// The zero-based position of the distribution entry the output sits on, which is how the
    /// API addresses an element of a list.
    pub entry: usize,
    /// The zero-based position of the output on that entry's `ssmParameterConfigurations`.
    pub output: usize,
    /// The parameter the output named, as the request spelled it.
    pub parameter: String,
    /// The requirement the parameter already in the Parameter Store broke.
    pub why: RefusedSsmParameterRequirement,
}

/// Which requirement an output's existing parameter broke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefusedSsmParameterRequirement {
    /// The parameter exists under another `ParameterType`, so one image identifier is not what
    /// it holds.
    OfAnotherType,
    /// The parameter exists under another data type than the one the output writes under.
    /// Carries the data type IN FORCE for the output — the one the request declared, else the
    /// image data type.
    OfAnotherDataType(String),
}

impl RefusedSsmParameterOutput {
    /// The sentence this service refuses the output in.
    ///
    /// Stated in the ONE sentence every refused parameter value of this service is stated in
    /// (`service_common::validation_message::parameter_value_mismatch`): the path of the member
    /// whose value was refused — the output's own member, at the positions the entry and the
    /// output sit at — and then the requirement that value had to satisfy, which names the
    /// parameter the request pointed at.
    #[must_use]
    pub fn message(&self) -> String {
        let output = format!(
            "{}[{}].{SSM_PARAMETER_CONFIGURATIONS_MEMBER}[{}]",
            super::DISTRIBUTIONS_MEMBER,
            self.entry,
            self.output
        );
        let parameter = &self.parameter;
        let (member, requirement) = match &self.why {
            RefusedSsmParameterRequirement::OfAnotherType => (
                format!("{output}.{PARAMETER_NAME_MEMBER}"),
                format!("Parameter '{parameter}' exists but is not of type {PARAMETER_TYPE_STRING}."),
            ),
            RefusedSsmParameterRequirement::OfAnotherDataType(data_type) => (
                format!("{output}.{DATA_TYPE_MEMBER}"),
                format!(
                    "Parameter '{parameter}' exists but is not of specified data-type \
                     {data_type}."
                ),
            ),
        };
        ::service_common::validation_message::parameter_value_mismatch(&member, &requirement)
    }
}

/// How many Parameter Store reads ONE call spends resolving the outputs it carries.
///
/// Neither `distributions` nor one entry's `ssmParameterConfigurations` carries a maximum of its
/// own (`smithy_query(query="shape",shape="DistributionList,SsmParameterConfigurationList")`), so
/// the number of outputs a request can name is the request's to choose — and the work one call
/// spends on cross-service reads is held to a constant whatever it chooses, the way every other
/// reference this service resolves is bounded before it is resolved. One parameter is read once
/// however many outputs name it, and a parameter past the bound is not read at all: nothing about
/// it is established, so nothing is refused for it — the reading a lookup nothing answered gets.
const MAX_RESOLVED_SSM_PARAMETERS: usize = 64;

/// Which Parameter Store output of `distributions` this service cannot accept, or `None` when
/// every output names a parameter this distribution could write.
///
/// The entries are read in the order the request wrote them, and the outputs of one entry in
/// the order it wrote them, so the refusal names the FIRST output a request would fail on. A
/// create and an update read their lists through this one reading, so one wording rule and one
/// refusal class are applied on every path — and both read it BEFORE anything is written, so a
/// refused request leaves the store exactly as it was.
pub async fn refused_ssm_parameter_outputs(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    distributions: &[Distribution],
) -> Option<RefusedSsmParameterOutput> {
    // What each parameter this call has already asked about turned out to be, keyed by the
    // Region it was asked for in: one read per parameter per Region, and the bound on how many
    // reads one call makes ([`MAX_RESOLVED_SSM_PARAMETERS`]).
    let mut answered: ::std::collections::BTreeMap<(&str, &str), SsmParameterLookup> =
        ::std::collections::BTreeMap::new();
    for (entry, distribution) in distributions.iter().enumerate() {
        let outputs = distribution
            .ssm_parameter_configurations
            .as_deref()
            .unwrap_or_default();
        for (output, configuration) in outputs.iter().enumerate() {
            // The parameter lives "in the target Region or account", so it is asked for at the
            // endpoint of the Region this entry distributes to rather than the one the request
            // was signed for.
            let region = distribution.region.as_str();
            let key = (region, configuration.parameter_name.as_str());
            let held = match answered.get(&key) {
                Some(held) => held.clone(),
                None if answered.len() >= MAX_RESOLVED_SSM_PARAMETERS => {
                    SsmParameterLookup::Unestablished
                }
                None => {
                    let held = ssm_parameter(ctx, region, key.1).await;
                    answered.insert(key, held.clone());
                    held
                }
            };
            if let Some(why) = broken_requirement(&held, configuration) {
                return Some(RefusedSsmParameterOutput {
                    entry,
                    output,
                    parameter: configuration.parameter_name.clone(),
                    why,
                });
            }
        }
    }
    None
}

/// Which requirement the parameter `configuration` names already breaks, given what the lookup
/// of that parameter established — or `None` when it breaks none, including when there is no
/// such parameter, which "the image distribution creates … if it doesn't already exist", and
/// when nothing established what the parameter is.
fn broken_requirement(
    held: &SsmParameterLookup,
    configuration: &SsmParameterConfiguration,
) -> Option<RefusedSsmParameterRequirement> {
    // "Specify the account that will own the Parameter in a given Region": an output that
    // names ANOTHER account's parameter names one this emulator's own account cannot read, so
    // nothing about it is established and nothing is refused.
    if configuration
        .ami_account_id
        .as_deref()
        .is_some_and(|account| account != ::engine::EMULATOR_ACCOUNT_ID)
    {
        return None;
    }
    let SsmParameterLookup::Held(held) = held else {
        return None;
    };
    if held.parameter_type != PARAMETER_TYPE_STRING {
        return Some(RefusedSsmParameterRequirement::OfAnotherType);
    }
    // "The type of value the parameter contains": the data type in force is the one the
    // request declared, else the image data type an output identifier is held as.
    let data_type = configuration
        .data_type
        .as_deref()
        .filter(|declared| !declared.is_empty())
        .unwrap_or(IMAGE_SSM_PARAMETER_DATA_TYPE);
    (held.data_type != data_type)
        .then(|| RefusedSsmParameterRequirement::OfAnotherDataType(data_type.to_string()))
}

#[cfg(test)]
mod tests {
    //! The reading of a parameter reference and the sentences a parameter this service cannot
    //! use is refused in. The wire behaviour — that the distribution and recipe creates answer
    //! them against the emulator's own Systems Manager — is asserted through the router in
    //! `tests/all/ssm_parameter_resolution.rs`.

    use super::*;

    /// RULE: a value names a Systems Manager parameter exactly when it carries the documented
    /// `ssm:` prefix with a name after it, and the parameter it names is everything after that
    /// prefix.
    #[test]
    fn the_prefix_is_what_names_a_parameter_and_the_rest_is_its_name() {
        // (case, the value, the parameter it names)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a parameter path",
                "ssm:/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64",
                Some("/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64"),
            ),
            (
                "a parameter named without a leading slash",
                "ssm:golden-ami",
                Some("golden-ami"),
            ),
            (
                "a parameter ARN, which the member admits too",
                "ssm:arn:aws:ssm:us-west-2:000000000000:parameter/golden-ami",
                Some("arn:aws:ssm:us-west-2:000000000000:parameter/golden-ami"),
            ),
            ("the prefix with no parameter after it", "ssm:", None),
            ("an AMI id, which names no parameter", "ami-0123456789abcdef0", None),
            ("a value carrying the prefix elsewhere", "/ssm:/golden-ami", None),
            ("an empty value", "", None),
        ];
        for (case, value, expected) in rows {
            let actual = ssm_parameter_reference(value);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?} for {value:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the refusal of an output whose parameter already exists names that output's own
    /// member at the positions the entry and the output sit at, and states what the parameter
    /// in the Parameter Store is instead — the type for a parameter one identifier is not held
    /// as, the data type in force for a parameter held under another one.
    #[test]
    fn a_refused_output_names_its_own_member_and_the_parameter() {
        // (case, the refusal, the sentence it is stated in)
        let rows: &[(&str, RefusedSsmParameterOutput, &str)] = &[
            (
                "the first output of the first entry, held under another type",
                RefusedSsmParameterOutput {
                    entry: 0,
                    output: 0,
                    parameter: "/golden/ami".to_string(),
                    why: RefusedSsmParameterRequirement::OfAnotherType,
                },
                "The value supplied for parameter \
                 'distributions[0].ssmParameterConfigurations[0].parameterName' is not valid. \
                 Parameter '/golden/ami' exists but is not of type String.",
            ),
            (
                "a later output of a later entry, held under another type",
                RefusedSsmParameterOutput {
                    entry: 2,
                    output: 3,
                    parameter: "golden-ami".to_string(),
                    why: RefusedSsmParameterRequirement::OfAnotherType,
                },
                "The value supplied for parameter \
                 'distributions[2].ssmParameterConfigurations[3].parameterName' is not valid. \
                 Parameter 'golden-ami' exists but is not of type String.",
            ),
            (
                "an output writing the image data type over a text parameter",
                RefusedSsmParameterOutput {
                    entry: 0,
                    output: 0,
                    parameter: "/golden/ami".to_string(),
                    why: RefusedSsmParameterRequirement::OfAnotherDataType(
                        IMAGE_SSM_PARAMETER_DATA_TYPE.to_string(),
                    ),
                },
                "The value supplied for parameter \
                 'distributions[0].ssmParameterConfigurations[0].dataType' is not valid. \
                 Parameter '/golden/ami' exists but is not of specified data-type \
                 aws:ec2:image.",
            ),
            (
                "an output declaring the text data type over an image parameter",
                RefusedSsmParameterOutput {
                    entry: 1,
                    output: 0,
                    parameter: "/golden/ami".to_string(),
                    why: RefusedSsmParameterRequirement::OfAnotherDataType("text".to_string()),
                },
                "The value supplied for parameter \
                 'distributions[1].ssmParameterConfigurations[0].dataType' is not valid. \
                 Parameter '/golden/ami' exists but is not of specified data-type text.",
            ),
        ];
        for (case, refused, expected) in rows {
            let stated = refused.message();
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: an output's parameter breaks a requirement only when the Parameter Store HOLDS it
    /// and what it holds is not what the output would write — of the `String` type, under the
    /// data type the request declared or, when it declared none, the image data type. A
    /// parameter nothing holds, one nothing established, and one of another account are all
    /// read as breaking nothing.
    #[test]
    fn only_a_held_parameter_the_output_could_not_write_breaks_a_requirement() {
        /// The parameter the Parameter Store reported, as `(type, data type)`.
        fn held(parameter_type: &str, data_type: &str) -> SsmParameterLookup {
            SsmParameterLookup::Held(HeldSsmParameter {
                parameter_type: parameter_type.to_string(),
                data_type: data_type.to_string(),
                value: "ami-0123456789abcdef0".to_string(),
            })
        }
        /// One output naming `/golden/ami`, with the data type and owning account of the row.
        fn output(data_type: Option<&str>, account: Option<&str>) -> SsmParameterConfiguration {
            SsmParameterConfiguration {
                parameter_name: "/golden/ami".to_string(),
                data_type: data_type.map(str::to_string),
                ami_account_id: account.map(str::to_string),
            }
        }

        // (case, what the lookup established, the output, the requirement it breaks)
        let rows: Vec<(
            &str,
            SsmParameterLookup,
            SsmParameterConfiguration,
            Option<RefusedSsmParameterRequirement>,
        )> = vec![
            (
                "a parameter nothing holds",
                SsmParameterLookup::Absent,
                output(None, None),
                None,
            ),
            (
                "a parameter nothing established",
                SsmParameterLookup::Unestablished,
                output(None, None),
                None,
            ),
            (
                "an image parameter written with no data type declared",
                held("String", IMAGE_SSM_PARAMETER_DATA_TYPE),
                output(None, None),
                None,
            ),
            (
                "an image parameter written as an image parameter",
                held("String", IMAGE_SSM_PARAMETER_DATA_TYPE),
                output(Some(IMAGE_SSM_PARAMETER_DATA_TYPE), None),
                None,
            ),
            (
                "a text parameter written as a text parameter",
                held("String", "text"),
                output(Some("text"), None),
                None,
            ),
            (
                "a text parameter written with no data type declared",
                held("String", "text"),
                output(None, None),
                Some(RefusedSsmParameterRequirement::OfAnotherDataType(
                    IMAGE_SSM_PARAMETER_DATA_TYPE.to_string(),
                )),
            ),
            (
                "an image parameter written as a text parameter",
                held("String", IMAGE_SSM_PARAMETER_DATA_TYPE),
                output(Some("text"), None),
                Some(RefusedSsmParameterRequirement::OfAnotherDataType(
                    "text".to_string(),
                )),
            ),
            (
                "a string-list parameter",
                held("StringList", "text"),
                output(None, None),
                Some(RefusedSsmParameterRequirement::OfAnotherType),
            ),
            (
                "a sealed parameter, which holds no plain identifier either",
                held("SecureString", "text"),
                output(Some("text"), None),
                Some(RefusedSsmParameterRequirement::OfAnotherType),
            ),
            (
                "an output naming this account's own parameter",
                held("StringList", "text"),
                output(None, Some(::engine::EMULATOR_ACCOUNT_ID)),
                Some(RefusedSsmParameterRequirement::OfAnotherType),
            ),
            (
                "an output naming another account's parameter, which this account cannot read",
                held("StringList", "text"),
                output(None, Some("123456789012")),
                None,
            ),
        ];
        for (case, lookup, configuration, expected) in rows {
            let actual = broken_requirement(&lookup, &configuration);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a parameter the Parameter Store holds nothing under is reported as the required
    /// resource it is, naming the Parameter Store's own resource kind and the parameter the
    /// request named.
    #[test]
    fn a_parameter_nothing_holds_is_reported_as_a_missing_resource() {
        // (case, the parameter, the sentence it is reported in)
        let rows: &[(&str, &str)] = &[
            ("a parameter path", "/golden/ami"),
            ("a parameter named without a leading slash", "golden-ami"),
        ];
        for (case, parameter) in rows {
            let stated = missing_ssm_parameter_message(parameter);
            let expected = format!(
                "The following required resource 'SsmParameter' cannot be found: '{parameter}'."
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
