// SPDX-License-Identifier: CC0-1.0

//! The resource a `ResourceArn` names, and the tags that resource carries.
//!
//! Part of [`crate::state`] — the records themselves live there, each already holding the
//! `Tags` its create recorded, and this module holds the one question every tag operation
//! asks first: WHICH stored resource does a caller-supplied ARN name? Resolving it here
//! rather than in a handler is what keeps a tag read and a tag write from disagreeing about
//! which resource an ARN addresses, or about how a value that addresses none is refused.
//!
//! # The rule
//!
//! A resource of this service is addressed by the ARN this service minted for it, so an ARN
//! names a resource exactly when some stored record carries that ARN: the resource segment
//! says which kind and which key, and the partition, Region and account say which endpoint
//! and account hold it. A value that is not an ARN of this service's own namespace can name
//! no resource of this API at all, so it is refused as bad INPUT before any lookup; an ARN
//! of this namespace that no stored record carries names a resource the account does not
//! hold, so it is refused as missing.
//!
//! Either refusal is WORDED FOR THE ARN the request gave: these operations address a
//! resource by `ResourceArn` and by nothing else, so the one input a caller can correct is
//! the value the refusal names back, rather than the type-and-id pair an id-addressed reader
//! of the same resource would name.
//!
//! The ARN itself is read by the workspace's one caller-supplied-ARN parse,
//! [`::service_common::arn`], so this service does not decide for itself what an ARN is.
//! What belongs here is only what is its own: which vendor its ARNs carry, which stored
//! resources a tag call can reach, and how each refusal is worded.

use super::*;

/// A stored resource that carries tags, as a `ResourceArn` resolves to it.
///
/// One variant per resource kind this service mints an ARN for, each holding that
/// resource's own store key, so the tags are read off the one stored record rather than off
/// a copy taken while the ARN was being resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaggedResource {
    /// A destination, by its `Name`.
    Destination(String),
    /// A wireless device, by its `Id`.
    WirelessDevice(String),
    /// A wireless gateway, by its `Id`.
    WirelessGateway(String),
    /// A device profile, by its `Id`.
    DeviceProfile(String),
    /// A service profile, by its `Id`.
    ServiceProfile(String),
    /// A multicast group, by its `Id`.
    MulticastGroup(String),
    /// A FUOTA task, by its `Id`.
    FuotaTask(String),
    /// A wireless gateway task definition, by its `Id`.
    WirelessGatewayTaskDefinition(String),
    /// A network analyzer configuration, by its `Name`.
    NetworkAnalyzerConfiguration(String),
}

/// Why a `ResourceArn` a request gave reaches no stored resource, as the refusal the
/// operation that named it answers with.
///
/// The distinction is the client-visible one: a value that can address no resource of this
/// API at all is a bad request, which no later state can make good, while an ARN of this
/// service naming no stored record is a resource the account does not hold — which creating
/// it would make good.
#[derive(Debug)]
pub enum UnreachableTaggedResource {
    /// The value is not an ARN of this service's namespace, so it addresses nothing this
    /// API can reach. `ValidationException`, HTTP 400.
    Invalid(ValidationException),
    /// An ARN of this service that no stored record carries. `ResourceNotFoundException`,
    /// HTTP 404.
    NotFound(ResourceNotFoundException),
}

/// The `ResourceType` a device profile's refusals name, as the resource segment of its ARN
/// spells the kind ([`device_profile_arn`]).
pub const DEVICE_PROFILE_RESOURCE_TYPE: &str = "DeviceProfile";

/// The `ResourceType` a service profile's refusals name, as the resource segment of its ARN
/// spells the kind ([`service_profile_arn`]).
pub const SERVICE_PROFILE_RESOURCE_TYPE: &str = "ServiceProfile";

/// The `ResourceType` a wireless gateway task definition's refusals name, as the resource
/// segment of its ARN spells the kind ([`wireless_gateway_task_definition_arn`]).
pub const WIRELESS_GATEWAY_TASK_DEFINITION_RESOURCE_TYPE: &str = "WirelessGatewayTaskDefinition";

/// Every resource kind of this service a `ResourceArn` can address, spelled as the resource
/// segment of that kind's ARN spells it.
///
/// One list, so a tag operation reaches exactly the kinds this service mints an ARN for —
/// and no caller of it has to restate them.
pub const TAGGABLE_RESOURCE_TYPES: &[&str] = &[
    DESTINATION_RESOURCE_TYPE,
    WIRELESS_DEVICE_RESOURCE_TYPE,
    WIRELESS_GATEWAY_RESOURCE_TYPE,
    DEVICE_PROFILE_RESOURCE_TYPE,
    SERVICE_PROFILE_RESOURCE_TYPE,
    MULTICAST_GROUP_RESOURCE_TYPE,
    FUOTA_TASK_RESOURCE_TYPE,
    WIRELESS_GATEWAY_TASK_DEFINITION_RESOURCE_TYPE,
    NETWORK_ANALYZER_CONFIGURATION_RESOURCE_TYPE,
];

/// The `ValidationException` body for a `ResourceArn` that is not an ARN of a resource this
/// service's API can address: not a well-formed ARN at all, one naming another vendor, or
/// one naming no resource kind this service mints.
///
/// The sentence names the rejected ARN back — [`INVALID_ARN_MESSAGE_PREFIX`] followed by the
/// request's own `ResourceArn` value, verbatim — because `ResourceArn` is the only input an
/// ARN-addressed operation takes, so the refusal has to say WHICH value it would not read.
/// It discloses nothing but what the request itself carried.
#[must_use]
pub fn invalid_resource_arn(resource_arn: &str) -> ValidationException {
    ValidationException {
        message: Some(format!("{INVALID_ARN_MESSAGE_PREFIX}{resource_arn}")),
    }
}

/// The fixed text an ARN-addressed operation refuses a `ResourceArn` it could not read as an
/// ARN of this service with; the one variable part that follows is the rejected value itself.
pub const INVALID_ARN_MESSAGE_PREFIX: &str = "Invalid ARN ";

/// The fixed text an ARN-addressed operation refuses an ARN of this service that reaches no
/// stored resource with; the one variable part that follows is the request's `ResourceArn`.
pub const ARN_NOT_FOUND_MESSAGE_PREFIX: &str =
    "Cannot complete the step because resource is not found, with resource ARN ";

/// The `ResourceNotFoundException` body for an ARN of this service that reaches no stored
/// resource: `resource_arn` as the request gave it, with the kind and key its resource
/// segment spells carried on the optional members.
///
/// The sentence is worded for the ARN — [`ARN_NOT_FOUND_MESSAGE_PREFIX`] followed by that one
/// value — and NOT in the words the kind's own id-addressed reader refuses a missing resource
/// with: an ARN-addressed call supplied no type-and-id pair, so naming one back tells a
/// caller about a value it never sent and cannot correlate with the ARN it did. The same
/// wording serves every kind, which is why it takes no per-kind branch.
#[must_use]
pub fn tagged_resource_not_found(
    resource_arn: &str,
    resource_type: &str,
    resource_id: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!("{ARN_NOT_FOUND_MESSAGE_PREFIX}{resource_arn}")),
        resource_id: Some(resource_id.to_string()),
        resource_type: Some(resource_type.to_string()),
    }
}

/// The most tags one resource of this service can carry at once.
///
/// A resource's tags are both what a tag write may carry and what a tag read reports, and the
/// model bounds that list — `TagList`, length 0..200 — on `TagResource`'s `Tags` and on
/// `ListTagsForResource`'s `Tags` alike, so a resource that held more tags than this could
/// neither be tagged in one call nor have its tags reported.
/// Source: `smithy_query(query="shape", shape="TagList")`.
pub const MAX_TAGS_PER_RESOURCE: usize = 200;

/// The sentence a tag write that would take a resource past [`MAX_TAGS_PER_RESOURCE`] is
/// refused with, as the model words this error class.
/// Source: `smithy_query(query="shape", shape="TooManyTagsException")`.
pub const TOO_MANY_TAGS_MESSAGE: &str =
    "The request was denied because the resource can't have any more tags.";

/// The `TooManyTagsException` body for a tag write a resource has no room for: the fixed
/// sentence of the class, and the resource that would exceed the limit named on
/// `ResourceName` — the request's own `ResourceArn`, the only resource the call addressed.
#[must_use]
pub fn too_many_tags(resource_arn: &str) -> TooManyTagsException {
    TooManyTagsException {
        message: Some(TOO_MANY_TAGS_MESSAGE.to_string()),
        resource_name: Some(resource_arn.to_string()),
    }
}

/// The key prefix AWS keeps for its own, system-generated tags, which a caller therefore
/// cannot write: a tag whose `Key` begins with it belongs to the service's own namespace.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// The sentence a tag write carrying a key in the reserved namespace is refused with. Fixed
/// text for this error class: it names no value the request carried, so no part of it varies.
pub const RESERVED_TAG_KEY_MESSAGE: &str =
    "Tag keys beginning with aws: are reserved for system use";

/// Whether `key` lies in the namespace reserved for the service's own tags.
#[must_use]
pub fn is_reserved_tag_key(key: &str) -> bool {
    key.starts_with(RESERVED_TAG_KEY_PREFIX)
}

/// The `ValidationException` body for a tag write that asks for a key in the reserved
/// namespace: the fixed sentence of the class and nothing else.
#[must_use]
pub fn reserved_tag_key() -> ValidationException {
    ValidationException {
        message: Some(RESERVED_TAG_KEY_MESSAGE.to_string()),
    }
}

/// Why a tag WRITE is refused: the ARN reaches no stored resource, exactly as a tag read is
/// refused; the write asks for a key the caller may not write; or the resource it reaches has
/// no room for the tags asked for.
#[derive(Debug)]
pub enum RefusedTagWrite {
    /// The `ResourceArn` reaches no stored resource of this service.
    Unreachable(UnreachableTaggedResource),
    /// Some requested `Key` lies in the reserved namespace
    /// ([`RESERVED_TAG_KEY_PREFIX`]). `ValidationException`, HTTP 400.
    ReservedKey(ValidationException),
    /// The resource would carry more than [`MAX_TAGS_PER_RESOURCE`] tags.
    /// `TooManyTagsException`, HTTP 400.
    TooManyTags(TooManyTagsException),
}

impl From<UnreachableTaggedResource> for RefusedTagWrite {
    fn from(unreachable: UnreachableTaggedResource) -> Self {
        Self::Unreachable(unreachable)
    }
}

impl ComAmazonawsIotwirelessIotwirelessState {
    /// The stored resource whose tags `resource_arn` names.
    ///
    /// The ARN is read through the workspace's one caller-supplied-ARN parse, narrowed to
    /// this service's own vendor: a value that is not such an ARN, or whose resource segment
    /// names no kind this service mints, addresses nothing this API can reach and is refused
    /// as invalid input. An ARN that does name one is resolved against the store that holds
    /// that kind, and accepted only where the record it finds carries THAT ARN — so an ARN
    /// of another Region, partition or account, which this service never minted for the
    /// record, names no resource of this account either.
    pub fn resolve_tagged_resource(
        &self,
        resource_arn: &str,
    ) -> Result<TaggedResource, UnreachableTaggedResource> {
        let Some(arn) = ::service_common::arn::parse_of(resource_arn, ARN_SERVICE) else {
            return Err(UnreachableTaggedResource::Invalid(invalid_resource_arn(
                resource_arn,
            )));
        };
        let resource_type = arn.resource_type();
        if !TAGGABLE_RESOURCE_TYPES.contains(&resource_type) {
            return Err(UnreachableTaggedResource::Invalid(invalid_resource_arn(
                resource_arn,
            )));
        }
        // The resource's own key: everything the resource segment carries after the kind.
        // An ARN naming a kind but no key at all resolves to nothing, like any other key the
        // store does not hold.
        let key = ::service_common::arn::resource_id_of_type(resource_arn, resource_type)
            .unwrap_or_default();
        // The candidate the kind's own store holds under that key, paired with the ARN that
        // record carries.
        let candidate: Option<(&str, TaggedResource)> = match resource_type {
            DESTINATION_RESOURCE_TYPE => self
                .destinations
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::Destination(key.to_string()))),
            WIRELESS_DEVICE_RESOURCE_TYPE => self
                .wireless_devices
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::WirelessDevice(key.to_string()))),
            WIRELESS_GATEWAY_RESOURCE_TYPE => self
                .wireless_gateways
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::WirelessGateway(key.to_string()))),
            DEVICE_PROFILE_RESOURCE_TYPE => self
                .device_profiles
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::DeviceProfile(key.to_string()))),
            SERVICE_PROFILE_RESOURCE_TYPE => self
                .service_profiles
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::ServiceProfile(key.to_string()))),
            MULTICAST_GROUP_RESOURCE_TYPE => self
                .multicast_groups
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::MulticastGroup(key.to_string()))),
            FUOTA_TASK_RESOURCE_TYPE => self
                .fuota_tasks
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::FuotaTask(key.to_string()))),
            WIRELESS_GATEWAY_TASK_DEFINITION_RESOURCE_TYPE => {
                self.wireless_gateway_task_definitions.get(key).map(|r| {
                    (
                        r.arn.as_str(),
                        TaggedResource::WirelessGatewayTaskDefinition(key.to_string()),
                    )
                })
            }
            NETWORK_ANALYZER_CONFIGURATION_RESOURCE_TYPE => {
                self.network_analyzer_configurations.get(key).map(|r| {
                    (
                        r.arn.as_str(),
                        TaggedResource::NetworkAnalyzerConfiguration(key.to_string()),
                    )
                })
            }
            // Unreachable: a kind outside the list above was refused as invalid input.
            _ => None,
        };
        candidate
            // The whole ARN — not just its kind and key — identifies the resource, so a
            // record is the one addressed only where it carries the ARN the request gave.
            .filter(|(stored, _)| *stored == resource_arn)
            .map(|(_, resolved)| resolved)
            .ok_or_else(|| {
                UnreachableTaggedResource::NotFound(tagged_resource_not_found(
                    resource_arn,
                    resource_type,
                    key,
                ))
            })
    }

    /// The tags stored on `resource`, in the order they were recorded, or `None` for a
    /// resource this store no longer holds — which a caller that resolved `resource` under
    /// the same lock never sees.
    ///
    /// The one place a tag read reaches, so the tags an operation reports are the ones the
    /// resource's own record carries rather than a second copy beside it.
    #[must_use]
    pub fn tags_of(&self, resource: &TaggedResource) -> Option<&[Tag]> {
        match resource {
            TaggedResource::Destination(name) => {
                self.destinations.get(name).map(|r| r.tags.as_slice())
            }
            TaggedResource::WirelessDevice(id) => {
                self.wireless_devices.get(id).map(|r| r.tags.as_slice())
            }
            TaggedResource::WirelessGateway(id) => {
                self.wireless_gateways.get(id).map(|r| r.tags.as_slice())
            }
            TaggedResource::DeviceProfile(id) => {
                self.device_profiles.get(id).map(|r| r.tags.as_slice())
            }
            TaggedResource::ServiceProfile(id) => {
                self.service_profiles.get(id).map(|r| r.tags.as_slice())
            }
            TaggedResource::MulticastGroup(id) => {
                self.multicast_groups.get(id).map(|r| r.tags.as_slice())
            }
            TaggedResource::FuotaTask(id) => self.fuota_tasks.get(id).map(|r| r.tags.as_slice()),
            TaggedResource::WirelessGatewayTaskDefinition(id) => self
                .wireless_gateway_task_definitions
                .get(id)
                .map(|r| r.tags.as_slice()),
            TaggedResource::NetworkAnalyzerConfiguration(name) => self
                .network_analyzer_configurations
                .get(name)
                .map(|r| r.tags.as_slice()),
        }
    }

    /// The tags the resource `resource_arn` names carries, in the order they were recorded,
    /// or the refusal that ARN earns.
    ///
    /// What a tag READ asks: the resolution and the read in one call, under one borrow of the
    /// store, so a resolved resource cannot be absent by the time its tags are read. A tag
    /// WRITE resolves through [`Self::resolve_tagged_resource`] instead, because it needs the
    /// resource itself rather than a borrow of its tags.
    pub fn tags_for_resource_arn(
        &self,
        resource_arn: &str,
    ) -> Result<&[Tag], UnreachableTaggedResource> {
        let resource = self.resolve_tagged_resource(resource_arn)?;
        // The resolution above found the record in this same borrow, so its tags are there.
        Ok(self.tags_of(&resource).unwrap_or_default())
    }

    /// The tags stored on `resource`, to write, or `None` for a resource this store no longer
    /// holds — which a caller that resolved `resource` under the same lock never sees.
    ///
    /// The mutable twin of [`Self::tags_of`]: a tag write reaches the tags the resource's own
    /// record carries, the very list its create recorded and its read reports, rather than a
    /// second copy beside it.
    pub fn tags_mut(&mut self, resource: &TaggedResource) -> Option<&mut Vec<Tag>> {
        match resource {
            TaggedResource::Destination(name) => {
                self.destinations.get_mut(name).map(|r| &mut r.tags)
            }
            TaggedResource::WirelessDevice(id) => {
                self.wireless_devices.get_mut(id).map(|r| &mut r.tags)
            }
            TaggedResource::WirelessGateway(id) => {
                self.wireless_gateways.get_mut(id).map(|r| &mut r.tags)
            }
            TaggedResource::DeviceProfile(id) => {
                self.device_profiles.get_mut(id).map(|r| &mut r.tags)
            }
            TaggedResource::ServiceProfile(id) => {
                self.service_profiles.get_mut(id).map(|r| &mut r.tags)
            }
            TaggedResource::MulticastGroup(id) => {
                self.multicast_groups.get_mut(id).map(|r| &mut r.tags)
            }
            TaggedResource::FuotaTask(id) => self.fuota_tasks.get_mut(id).map(|r| &mut r.tags),
            TaggedResource::WirelessGatewayTaskDefinition(id) => self
                .wireless_gateway_task_definitions
                .get_mut(id)
                .map(|r| &mut r.tags),
            TaggedResource::NetworkAnalyzerConfiguration(name) => self
                .network_analyzer_configurations
                .get_mut(name)
                .map(|r| &mut r.tags),
        }
    }

    /// Add `requested` to the tags the resource `resource_arn` names carries, or the refusal
    /// that write earns.
    ///
    /// What a tag WRITE does: a tag is a key-value pair held under its key, so a requested key
    /// the resource already carries takes the requested value — where it already sits, since
    /// re-valuing a tag neither adds one nor moves it — and a key it does not carry is added,
    /// after the ones already held. A key the same request names twice is one tag, so the
    /// last value given for it is the one recorded. The whole write is planned before any of
    /// it is applied, so a resource with no room for it keeps exactly the tags it had.
    ///
    /// Keys in the namespace the service keeps for its own tags are not a caller's to write,
    /// so a request naming one is refused as bad input — whole, including the keys travelling
    /// beside it, since one request records either all of its tags or none.
    pub fn tag_resource_arn(
        &mut self,
        resource_arn: &str,
        requested: &[Tag],
    ) -> Result<(), RefusedTagWrite> {
        // A reserved key is a property of the request alone, so it is refused before any
        // lookup and before any of the write lands.
        if requested.iter().any(|tag| is_reserved_tag_key(&tag.key)) {
            return Err(RefusedTagWrite::ReservedKey(reserved_tag_key()));
        }
        let resource = self.resolve_tagged_resource(resource_arn)?;
        // The resolution above found the record under this same borrow of the store.
        let Some(held) = self.tags_mut(&resource) else {
            return Ok(());
        };
        let mut merged = held.clone();
        for tag in requested {
            match merged.iter_mut().find(|candidate| candidate.key == tag.key) {
                Some(carried) => carried.value.clone_from(&tag.value),
                None => merged.push(tag.clone()),
            }
        }
        if merged.len() > MAX_TAGS_PER_RESOURCE {
            return Err(RefusedTagWrite::TooManyTags(too_many_tags(resource_arn)));
        }
        *held = merged;
        Ok(())
    }

    /// Remove the tags held under `keys` from the resource `resource_arn` names, or the
    /// refusal that removal earns.
    ///
    /// The other half of a tag WRITE, against the same record the merge writes and the read
    /// reports: a tag is held under its key, so exactly the named keys leave the list and
    /// every other key stays where it sits. A key the resource does not carry is nothing to
    /// remove rather than a failure — removing it leaves the resource with the tag set the
    /// request asked for — so a removal of none, of a key never written, or of a key already
    /// removed is served and changes nothing. A removal can only shorten the list, so the
    /// per-resource bound cannot be the reason one is refused: the only refusals are the ones
    /// an unresolvable `ResourceArn` earns, worded exactly as a read words them.
    pub fn untag_resource_arn(
        &mut self,
        resource_arn: &str,
        keys: &[String],
    ) -> Result<(), UnreachableTaggedResource> {
        let resource = self.resolve_tagged_resource(resource_arn)?;
        // The resolution above found the record under this same borrow of the store.
        let Some(held) = self.tags_mut(&resource) else {
            return Ok(());
        };
        held.retain(|tag| !keys.contains(&tag.key));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the kinds a `ResourceArn` can address are exactly the kinds this service mints
    /// an ARN for, spelled the same way — so the resource segment of every ARN this service
    /// hands out is one [`TAGGABLE_RESOURCE_TYPES`] names.
    ///
    /// Asserted against the minters themselves rather than against a second list of literals,
    /// so a kind whose ARN segment is ever respelled cannot silently stop resolving.
    #[test]
    fn every_minted_arn_names_a_taggable_resource_type() {
        let region = "eu-west-1";
        let key = "Resource1";
        let minted: Vec<(&str, String)> = vec![
            ("destination", destination_arn(region, key)),
            ("wireless device", wireless_device_arn(region, key)),
            ("wireless gateway", wireless_gateway_arn(region, key)),
            ("device profile", device_profile_arn(region, key)),
            ("service profile", service_profile_arn(region, key)),
            ("multicast group", multicast_group_arn(region, key)),
            ("fuota task", fuota_task_arn(region, key)),
            (
                "wireless gateway task definition",
                wireless_gateway_task_definition_arn(region, key),
            ),
            (
                "network analyzer configuration",
                network_analyzer_configuration_arn(region, key),
            ),
        ];
        assert_eq!(
            minted.len(),
            TAGGABLE_RESOURCE_TYPES.len(),
            "every taggable kind must be covered: {TAGGABLE_RESOURCE_TYPES:?}"
        );

        for (case, arn) in minted {
            let parsed = ::service_common::arn::parse_of(&arn, ARN_SERVICE)
                .unwrap_or_else(|| panic!("case {case:?}: {arn} must parse as an ARN of this service"));
            assert!(
                TAGGABLE_RESOURCE_TYPES.contains(&parsed.resource_type()),
                "case {case:?}: expected a kind in {TAGGABLE_RESOURCE_TYPES:?}, got {:?}",
                parsed.resource_type()
            );
            assert_eq!(
                ::service_common::arn::resource_id_of_type(&arn, parsed.resource_type()),
                Some(key),
                "case {case:?}: expected the resource key {key:?} back out of {arn}"
            );
        }
    }

    /// RULE: a value that is no ARN of this service's namespace addresses nothing this API
    /// can reach, so it is refused as invalid input — whatever the store holds.
    ///
    /// The rows span what the rule generalises over: no ARN at all, too few fields, another
    /// vendor, and an ARN of this service naming a kind it mints nothing of.
    #[test]
    fn a_value_that_is_no_resource_arn_of_this_service_is_invalid_input() {
        let store = ComAmazonawsIotwirelessIotwirelessState::default();
        let cases = [
            ("empty", String::new()),
            ("not an arn", "Destination/Dest1".to_string()),
            ("too few fields", "arn:aws:iotwireless:us-east-1".to_string()),
            (
                "another vendor",
                format!("arn:aws:iot:us-east-1:{}:thing/Dest1", ::engine::emulator_account_id()),
            ),
            (
                "a kind this service mints nothing of",
                ::engine::emulator_arn(ARN_SERVICE, "us-east-1", "Thing/Dest1"),
            ),
        ];

        for (case, arn) in cases {
            let expected = format!("{INVALID_ARN_MESSAGE_PREFIX}{arn}");
            match store.resolve_tagged_resource(&arn) {
                Err(UnreachableTaggedResource::Invalid(refusal)) => assert_eq!(
                    refusal.message.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected the refusal to name {arn:?} back as {expected:?}, \
                     got {refusal:?}"
                ),
                other => panic!("case {case:?}: expected invalid input for {arn:?}, got {other:?}"),
            }
        }
    }

    /// RULE: an operation addressed by a `ResourceArn` words its refusals for THAT value, so
    /// an ARN of this service reaching no stored record is a not-found naming the ARN the
    /// request gave — the same sentence whatever kind, Region or key the ARN spells, with the
    /// kind and key its resource segment carries on the optional members.
    ///
    /// The rows span what the rule generalises over: every taggable kind, each in its own
    /// Region and under its own form of key (a name, a hyphenated uuid, an upper-cased one,
    /// a key with punctuation), none of which the wording may depend on.
    #[test]
    fn an_arn_of_this_service_reaching_no_record_is_refused_with_that_arn() {
        let store = ComAmazonawsIotwirelessIotwirelessState::default();
        let cases: Vec<(&str, &str, &str, String)> = vec![
            (
                "destination",
                DESTINATION_RESOURCE_TYPE,
                "Dest-1",
                destination_arn("us-east-1", "Dest-1"),
            ),
            (
                "wireless device",
                WIRELESS_DEVICE_RESOURCE_TYPE,
                "97402c0b-e1fc-4234-bb80-dda3a015a5f8",
                wireless_device_arn("eu-west-1", "97402c0b-e1fc-4234-bb80-dda3a015a5f8"),
            ),
            (
                "wireless gateway",
                WIRELESS_GATEWAY_RESOURCE_TYPE,
                "3F2B1A0C-4D5E-6789-ABCD-EF0123456789",
                wireless_gateway_arn("ap-south-1", "3F2B1A0C-4D5E-6789-ABCD-EF0123456789"),
            ),
            (
                "device profile",
                DEVICE_PROFILE_RESOURCE_TYPE,
                "0d8f1a2b-3c4d-5e6f-7a8b-9c0d1e2f3a4b",
                device_profile_arn("us-west-2", "0d8f1a2b-3c4d-5e6f-7a8b-9c0d1e2f3a4b"),
            ),
            (
                "service profile",
                SERVICE_PROFILE_RESOURCE_TYPE,
                "5e6d7f80-9a1b-4c2d-8e3f-a0b1c2d3e4f5",
                service_profile_arn("sa-east-1", "5e6d7f80-9a1b-4c2d-8e3f-a0b1c2d3e4f5"),
            ),
            (
                "multicast group",
                MULTICAST_GROUP_RESOURCE_TYPE,
                "a1b2c3d4-e5f6-4789-8abc-def012345678",
                multicast_group_arn("eu-central-1", "a1b2c3d4-e5f6-4789-8abc-def012345678"),
            ),
            (
                "fuota task",
                FUOTA_TASK_RESOURCE_TYPE,
                "b2c3d4e5-f607-4890-9abc-def012345678",
                fuota_task_arn("ca-central-1", "b2c3d4e5-f607-4890-9abc-def012345678"),
            ),
            (
                "wireless gateway task definition",
                WIRELESS_GATEWAY_TASK_DEFINITION_RESOURCE_TYPE,
                "c3d4e5f6-0718-4901-8abc-def012345678",
                wireless_gateway_task_definition_arn(
                    "ap-northeast-1",
                    "c3d4e5f6-0718-4901-8abc-def012345678",
                ),
            ),
            (
                "network analyzer configuration",
                NETWORK_ANALYZER_CONFIGURATION_RESOURCE_TYPE,
                "Cfg_1.probe",
                network_analyzer_configuration_arn("us-east-2", "Cfg_1.probe"),
            ),
        ];
        assert_eq!(
            cases.len(),
            TAGGABLE_RESOURCE_TYPES.len(),
            "every taggable kind must be covered: {TAGGABLE_RESOURCE_TYPES:?}"
        );

        for (case, resource_type, key, arn) in cases {
            let expected = format!("{ARN_NOT_FOUND_MESSAGE_PREFIX}{arn}");
            match store.resolve_tagged_resource(&arn) {
                Err(UnreachableTaggedResource::NotFound(refusal)) => {
                    assert_eq!(
                        refusal.message.as_deref(),
                        Some(expected.as_str()),
                        "case {case:?}: expected Message {expected:?}, got {refusal:?}"
                    );
                    assert_eq!(
                        (
                            refusal.resource_type.as_deref(),
                            refusal.resource_id.as_deref()
                        ),
                        (Some(resource_type), Some(key)),
                        "case {case:?}: expected the kind and key the ARN spells, got {refusal:?}"
                    );
                }
                other => panic!("case {case:?}: expected a not-found for {arn:?}, got {other:?}"),
            }
        }
    }
}
