// SPDX-License-Identifier: CC0-1.0

//! The AWS CodePipeline PIPELINE a stack declares: `AWS::CodePipeline::Pipeline`, created in
//! CodePipeline itself through that service's own `CreatePipeline`, changed where it stands
//! through `UpdatePipeline`, read back through `GetPipeline` and removed through
//! `DeletePipeline`. One file of [`super::super`]'s per-type arms, dispatched to by its
//! `Provisioner`, carried beside the CUSTOM ACTION TYPE and WEBHOOK arms of the same owning
//! service.

use super::*;

// ---------------------------------------------------------------------------
// CodePipeline: AWS::CodePipeline::Pipeline
// ---------------------------------------------------------------------------
/// CodePipeline's signing name and `X-Amz-Target` prefix, from its model
/// (`sigv4Name: codepipeline`, service shape `CodePipeline_20150709`).
pub(crate) const CODEPIPELINE_SIGNING_NAME: &str = "codepipeline";
pub(crate) const CODEPIPELINE_TARGET_PREFIX: &str = "CodePipeline_20150709";

/// The error code CodePipeline answers for a declaration it will not run a pipeline from —
/// among them one naming a service role it cannot assume, which is the refusal a stack's own
/// event reports ([`super::Provisioner::handler_error_class`]).
pub(crate) const CODEPIPELINE_INVALID_STRUCTURE: &str = "InvalidStructureException";

/// The error code CodePipeline answers when the account already holds a pipeline under the
/// name the declaration asked for ("The specified pipeline name is already in use"), which is
/// a name this deployment cannot take over.
pub(crate) const PIPELINE_NAME_IN_USE: &str = "PipelineNameInUseException";

/// The error code CodePipeline answers for a pipeline it does not hold.
pub(crate) const PIPELINE_NOT_FOUND: &str = "PipelineNotFoundException";

/// The error code CodePipeline's TAGGING calls answer for a resource it does not hold
/// (`TagResource`, `UntagResource` and `ListTagsForResource` each model
/// `ResourceNotFoundException` rather than the pipeline-specific one above).
pub(crate) const CODEPIPELINE_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// How THIS type's provider words a create CodePipeline refused because the account already
/// holds a pipeline under the name the declaration asked for, under the class that collision
/// belongs to ([`ALREADY_EXISTS`], which is what a client branches on).
///
/// The provider names the PIPELINE it was asked for and states that it is already there — its
/// own account of the collision rather than that service's sentence about its namespace, which
/// names an account the stack never asked about. Recorded behaviour, read from the
/// `ResourceStatusReason` of the failed pipeline of a stack renaming one onto a name another
/// pipeline of the account holds (in the behavioral corpus `simparity-behavioral-aws-v1`,
/// check `cloudformation__codepipeline.deploy-codepipeline-pipeline-rename-to-taken-name-\
/// rejected`, whose reason names the collision as this sentence does and closes
/// `HandlerErrorCode: AlreadyExists`), which is why this type's provider is worded here rather
/// than through the uniform already-exists sentence most of them report
/// ([`already_in_use`]). The fixed text is the provider's; the one variable part is the
/// pipeline name the declaration asked for.
fn pipeline_already_exists(name: &str) -> Refusal {
    Refusal {
        code: ALREADY_EXISTS.to_string(),
        message: format!("Pipeline '{name}' already exists"),
    }
}

/// Create the pipeline an `AWS::CodePipeline::Pipeline` declares.
///
/// This type's CloudFormation properties ARE `CreatePipeline`'s `PipelineDeclaration`,
/// member for member — `RoleArn`/`roleArn`, `ArtifactStore`/`artifactStore`,
/// `Stages`/`stages`, `ActionTypeId`/`actionTypeId` and the rest
/// (`smithy_query query="shape" shape="PipelineDeclaration"`) — differing only in the case
/// of each member's initial letter, so the evaluated property document is carried through
/// with that one transformation ([`camel_cased`]) rather than mapped member by member.
///
/// Three properties are not members of the declaration and are taken out of it: `Tags` is
/// a member of the `CreatePipeline` REQUEST beside the pipeline, and
/// `DisableInboundStageTransitions` and `RestartExecutionOnUpdate` are CloudFormation's
/// own (a held transition is `DisableStageTransition`'s business, and restart-on-update is
/// a deployment instruction) — so the request carries only what the model declares.
///
/// The pipeline carries the tags the declaration asks for plus the ones CloudFormation
/// gives the resource ([`tags_of`]), as the list CodePipeline's own `Tag` shape spells in
/// lower camel case.
///
/// A name that service already holds a pipeline under is a create it REFUSES
/// ([`PIPELINE_NAME_IN_USE`]), and that refusal is this resource's failure
/// ([`pipeline_already_exists`]): the pipeline holding the name belongs to whoever created it,
/// so nothing of it is read, changed or reported as this stack's.
pub(crate) async fn create_pipeline(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let declaration =
        pipeline_declaration(&resource.properties, &resource.physical_resource_id)?;
    let mut request = Map::new();
    request.insert("pipeline".to_string(), Value::Object(declaration));
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert("tags".to_string(), tags_as_list(&tags, LOWER_CASED_TAG));
    }
    match call_json_rpc(
        ctx,
        CODEPIPELINE_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{CODEPIPELINE_TARGET_PREFIX}.CreatePipeline"),
        &Value::Object(request),
    )
    .await
    {
        Ok(answer) => Ok(Created::attributes(pipeline_version(&reported_member(
            &answer, "pipeline",
        )))),
        // CodePipeline already holds a pipeline under the name this declaration asked for, and
        // a pipeline it holds is not this stack's to take over: the create was REFUSED, so the
        // resource fails carrying this provider's own already-exists sentence under the class
        // that collision belongs to ([`pipeline_already_exists`]) — never answered as a
        // resource this deployment created, which would hand the stack a pipeline somebody else
        // owns and take the one it had down behind it.
        Err(refusal) if refusal.code == PIPELINE_NAME_IN_USE => {
            Err(pipeline_already_exists(&resource.physical_resource_id))
        }
        Err(refusal) => Err(refusal),
    }
}

/// Apply a CHANGED declaration to the pipeline a stack already has, through CodePipeline's
/// own `UpdatePipeline`.
///
/// "Updates a specified pipeline with edits or changes to its structure": the call takes the
/// WHOLE `PipelineDeclaration` and no identifier beside it, so the changed declaration is
/// sent exactly as the create's was ([`pipeline_declaration`]) under the name the pipeline
/// already carries — which is this resource's physical id, the one value every CodePipeline
/// operation on a pipeline takes. The pipeline therefore keeps that name, and with it the
/// ARN the stack published for it.
///
/// What this re-publishes is the pipeline's `Version`: "A new pipeline always has a version
/// number of 1. This number is incremented when a pipeline is updated"
/// (`PipelineDeclaration$version`), so the number the update answers with is the version the
/// pipeline now carries and the value `Fn::GetAtt <Pipeline>.Version` has to resolve to from
/// this deployment on — read off that answer by the same reader the create reports it
/// through ([`pipeline_version`]).
///
/// The declaration's `Tags` are no member of this call at all; the tag set the pipeline is
/// to end up carrying is reconciled in [`retag_pipeline`], as it is for every other type
/// whose owning service tags a resource through calls of its own.
pub(crate) async fn update_pipeline(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let declaration = pipeline_declaration(declared, &resource.physical_resource_id)?;
    let mut request = Map::new();
    request.insert("pipeline".to_string(), Value::Object(declaration));
    let answer = call_json_rpc(
        ctx,
        CODEPIPELINE_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{CODEPIPELINE_TARGET_PREFIX}.UpdatePipeline"),
        &Value::Object(request),
    )
    .await?;
    Ok(Created::attributes(pipeline_version(&reported_member(
        &answer, "pipeline",
    ))))
}

/// Bring the tags of the pipeline a resource record names to the ones this deployment gives
/// it, through CodePipeline's own `TagResource` and `UntagResource`.
///
/// `CreatePipeline`'s `tags` member applies to the pipeline that call creates and to no
/// pipeline that already exists, and `UpdatePipeline` carries no tag member at all — so this
/// is the one place the set a pipeline is to end up carrying, the tags CloudFormation gives
/// the resource included ([`tags_of`]), is reconciled. A key outside that set is one this
/// deployment no longer gives the resource and is dropped, and one in it with another value
/// is re-valued; where the two sets already agree nothing is called at all, which is what
/// makes this safe to ask on every deployment.
///
/// Every tagging call of that service addresses the resource by its ARN, which for a
/// pipeline is built around the name it is keyed by — this resource's physical id. A record
/// carrying no identity is a resource whose create never answered one, and a pipeline
/// CodePipeline no longer holds has no tags to reconcile either.
pub(crate) async fn retag_pipeline(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    if resource.physical_resource_id.is_empty() {
        return Ok(());
    }
    let arn = ::emulator_server::emulator_arn(
        crate::state::template::CODEPIPELINE_ARN_NAMESPACE,
        region,
        &resource.physical_resource_id,
    );
    let listed = match call_json_rpc(
        ctx,
        CODEPIPELINE_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{CODEPIPELINE_TARGET_PREFIX}.ListTagsForResource"),
        &serde_json::json!({ "resourceArn": arn }),
    )
    .await
    {
        Ok(answer) => answer,
        Err(refusal) if refusal.code == CODEPIPELINE_RESOURCE_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    let held: Vec<(String, String)> = listed
        .get("tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    Some((
                        tag.get(LOWER_CASED_TAG.0).and_then(scalar_text)?,
                        tag.get(LOWER_CASED_TAG.1).and_then(scalar_text)?,
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let (added, removed) = tag_delta(&held, &tags_of(declared, propagated));
    if !added.is_empty() {
        call_json_rpc(
            ctx,
            CODEPIPELINE_SIGNING_NAME,
            region,
            AWS_JSON_1_1,
            &format!("{CODEPIPELINE_TARGET_PREFIX}.TagResource"),
            &serde_json::json!({
                "resourceArn": arn,
                "tags": tags_as_list(&added, LOWER_CASED_TAG),
            }),
        )
        .await?;
    }
    if !removed.is_empty() {
        call_json_rpc(
            ctx,
            CODEPIPELINE_SIGNING_NAME,
            region,
            AWS_JSON_1_1,
            &format!("{CODEPIPELINE_TARGET_PREFIX}.UntagResource"),
            &serde_json::json!({
                "resourceArn": arn,
                "tagKeys": tag_keys_as_list(&removed),
            }),
        )
        .await?;
    }
    Ok(())
}

/// The `PipelineDeclaration` an evaluated property document describes, as the one member
/// `CreatePipeline` and `UpdatePipeline` each take.
///
/// The ONE reading of that document, so the create and the update cannot build the pipeline
/// differently: the type's properties ARE the declaration's members, differing only in the
/// case of each member's initial letter ([`camel_cased`]), with `name` the one member
/// CloudFormation itself decides — the physical id the resource is keyed by — and the three
/// properties that are no member of the declaration taken out of it (see
/// [`create_pipeline`]).
///
/// Each value is then read as the type CodePipeline models its member as
/// ([`declaration_scalar`]), because a template states every property value as a scalar of
/// the author's choosing while the call takes the one that member's model declares.
fn pipeline_declaration(properties: &Value, name: &str) -> Result<Map<String, Value>, Refusal> {
    let mut declaration = match camel_cased(properties, 0)? {
        Value::Object(object) => object,
        _ => Map::new(),
    };
    // The one member CloudFormation itself decides.
    declaration.insert("name".to_string(), Value::String(name.to_string()));
    // `Tags` is the request's own member, not the declaration's, so it comes out of the
    // document the pipeline is.
    declaration.remove("tags");
    declaration.remove("disableInboundStageTransitions");
    declaration.remove("restartExecutionOnUpdate");
    // `ArtifactStores` is a LIST of `{Region, ArtifactStore}` in a template and
    // `ArtifactStoreMap`, keyed by Region, in the model: the same information either way.
    if let Some(stores) = declaration.remove("artifactStores") {
        let rewritten = match stores.as_array() {
            Some(entries) => {
                let mut by_region = Map::new();
                for entry in entries {
                    let (Some(entry_region), Some(store)) = (
                        entry.get("region").and_then(Value::as_str),
                        entry.get("artifactStore"),
                    ) else {
                        continue;
                    };
                    by_region.insert(entry_region.to_string(), store.clone());
                }
                Value::Object(by_region)
            }
            None => stores,
        };
        declaration.insert("artifactStores".to_string(), rewritten);
    }
    // Every value the declaration states is read as the TYPE CodePipeline models that member
    // as, whichever scalar spelling the template chose for it.
    Ok(
        match modelled_declaration("", &Value::Object(declaration), &declaration_scalar) {
            Value::Object(object) => object,
            _ => Map::new(),
        },
    )
}

/// The `Version` attribute a pipeline publishes, read off the declaration CodePipeline
/// answered with.
///
/// "The version number of the pipeline. A new pipeline always has a version number of 1.
/// This number is incremented when a pipeline is updated" (`PipelineDeclaration$version`),
/// so the version is that service's to allocate and never a number computed here: this is
/// what re-points the stand-in the return-value catalogue gave the resource
/// (`super::super::template::CODEPIPELINE_FIRST_PIPELINE_VERSION`) at the version the
/// pipeline really carries.
///
/// An answer carrying no version leaves the attribute as the catalogue computed it, rather
/// than publishing an empty value for it ([`reported_attributes`]).
pub(super) fn pipeline_version(declaration: &Value) -> BTreeMap<String, String> {
    reported_attributes(declaration, &[(PIPELINE_VERSION_ATTRIBUTE, "version")])
}

/// The `Fn::GetAtt` attribute an `AWS::CodePipeline::Pipeline` publishes its version under,
/// as the type's "Return values" section spells it.
pub(super) const PIPELINE_VERSION_ATTRIBUTE: &str = "Version";

/// What CodePipeline models one member of a `PipelineDeclaration` as, for the walk every
/// provisioning arm in this position shares ([`modelled_declaration`]).
///
/// "All property values in a template are strings": a template may spell a value as a bare
/// JSON scalar where the owning member takes text (`PollForSourceChanges: false`,
/// `Version: 1`, `DefaultValue: 3`) and as quoted text where it takes a number
/// (`RunOrder: "1"`), and CloudFormation hands the owning API the value that member's own
/// type takes. So each member is read as the type the declaration's closure models it as
/// rather than as the JSON type the author happened to write — which the owning service
/// models no member as and would refuse the whole create for.
///
/// The closure of `PipelineDeclaration` (`smithy_query query="closure"
/// operation="CreatePipeline"`) types exactly three members as integers — an action's
/// `runOrder` (`ActionRunOrder`), the `timeoutInMinutes` an action and a rule each carry
/// (`ActionTimeout`, `RuleTimeout`) and the pipeline's own `version` (`PipelineVersion`) —
/// and every other scalar in it as a string or an enum. The pipeline's `version` is no
/// property of the resource type at all (it is the `Fn::GetAtt` attribute the service
/// allocates, [`pipeline_version`]), so it is left exactly as written and the name stays free
/// for `ActionTypeId$version` and `RuleTypeId$version`, which are strings.
///
/// The members named as text are the ones under which EVERY value the closure carries is a
/// string or an enum, so the whole subtree travels as text: an action's `configuration`
/// (`ActionConfigurationMap`, a map of string to string whose keys are the action provider's
/// own), the two type identifiers, the artifact stores, the pipeline's variables and
/// triggers, the artifact and command lists and an action's environment variables. The
/// members that HOLD an integer member — `stages`, `actions` and a stage's conditions — are
/// walked instead, so the integers inside them are read as the numbers they are.
fn declaration_scalar(member: &str) -> ModelledScalar {
    match member {
        "runOrder" | "timeoutInMinutes" => ModelledScalar::Number,
        "actionTypeId" | "artifactStore" | "artifactStores" | "blockers" | "commands"
        | "configuration" | "environmentVariables" | "executionMode" | "inputArtifacts"
        | "name" | "namespace" | "outputArtifacts" | "outputVariables" | "pipelineType"
        | "region" | "result" | "retryMode" | "roleArn" | "ruleTypeId" | "triggers"
        | "variables" => ModelledScalar::TextThroughout,
        _ => ModelledScalar::AsWritten,
    }
}

/// Delete the pipeline a stack created. One CodePipeline no longer has is already in the
/// state the delete asks for.
pub(crate) async fn delete_pipeline(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_json_rpc(
        ctx,
        CODEPIPELINE_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{CODEPIPELINE_TARGET_PREFIX}.DeletePipeline"),
        &serde_json::json!({ "name": physical_resource_id }),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == PIPELINE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The pipeline's declaration as CodePipeline reports it, for drift detection. One it no
/// longer holds (`PipelineNotFoundException`) was deleted.
pub(crate) async fn describe_pipeline(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    match call_json_rpc(
        ctx,
        CODEPIPELINE_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{CODEPIPELINE_TARGET_PREFIX}.GetPipeline"),
        &serde_json::json!({ "name": physical_resource_id }),
    )
    .await
    {
        Ok(answer) => Ok(Some(reported_member(&answer, "pipeline"))),
        Err(refusal) if refusal.code == PIPELINE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pipeline name the declaration is built under, which stands for the physical id the
    /// resource is keyed by.
    const PIPELINE: &str = "flow";

    /// One evaluated property document: `action_members` are merged into the source action and
    /// `pipeline_members` into the properties themselves, so a row states only the part of the
    /// declaration it is about.
    fn properties(action_members: Value, pipeline_members: Value) -> Value {
        let mut action = serde_json::json!({
            "Name": "Fetch",
            "ActionTypeId": {
                "Category": "Source", "Owner": "AWS", "Provider": "S3", "Version": "1"
            },
            "OutputArtifacts": [{"Name": "SourceOut"}]
        });
        for (member, value) in action_members.as_object().cloned().unwrap_or_default() {
            action[member] = value;
        }
        let mut properties = serde_json::json!({
            "RoleArn": "arn:aws:iam::123456789012:role/pipeline",
            "ArtifactStore": {"Type": "S3", "Location": "store"},
            "Stages": [
                {"Name": "Source", "Actions": [action]},
                {"Name": "Deploy", "Actions": [{
                    "Name": "Ship",
                    "ActionTypeId": {
                        "Category": "Deploy", "Owner": "AWS", "Provider": "S3", "Version": "1"
                    },
                    "InputArtifacts": [{"Name": "SourceOut"}],
                    "RunOrder": 1
                }]}
            ]
        });
        for (member, value) in pipeline_members.as_object().cloned().unwrap_or_default() {
            properties[member] = value;
        }
        properties
    }

    /// RULE: a value a pipeline's properties state for a member CodePipeline models as TEXT
    /// travels as the single text that scalar spells, and one stated for a member it models as
    /// an INTEGER travels as the number that text names — whichever JSON scalar type the
    /// template wrote, since every property value in a template is the author's spelling of it
    /// rather than the modelled type.
    ///
    /// The rows differ along what the rule generalises over: the JSON type the template wrote
    /// (boolean, whole number, fractional number, text), the modelled type of the member it
    /// wrote it for (a configuration value, an action type's version, a variable's default, an
    /// artifact store location, an action's run order and timeout), the depth the member sits
    /// at, and a value already of the modelled type, which travels as written.
    #[test]
    fn a_declared_scalar_travels_as_the_type_codepipeline_models_its_member_as() {
        let rows: &[(&str, Value, Value, &str, Value)] = &[
            (
                "a configuration flag written as the JSON boolean false",
                serde_json::json!({"Configuration": {"PollForSourceChanges": false}}),
                Value::Null,
                "/stages/0/actions/0/configuration/PollForSourceChanges",
                serde_json::json!("false"),
            ),
            (
                "a configuration flag written as the JSON boolean true",
                serde_json::json!({"Configuration": {"PollForSourceChanges": true}}),
                Value::Null,
                "/stages/0/actions/0/configuration/PollForSourceChanges",
                serde_json::json!("true"),
            ),
            (
                "a configuration flag already written as text",
                serde_json::json!({"Configuration": {"PollForSourceChanges": "false"}}),
                Value::Null,
                "/stages/0/actions/0/configuration/PollForSourceChanges",
                serde_json::json!("false"),
            ),
            (
                "an action type's version written as a JSON number",
                serde_json::json!({"ActionTypeId": {
                    "Category": "Source", "Owner": "AWS", "Provider": "S3", "Version": 1
                }}),
                Value::Null,
                "/stages/0/actions/0/actionTypeId/version",
                serde_json::json!("1"),
            ),
            (
                "a pipeline variable's default written as a whole number",
                Value::Null,
                serde_json::json!({"Variables": [{"Name": "Retries", "DefaultValue": 3}]}),
                "/variables/0/defaultValue",
                serde_json::json!("3"),
            ),
            (
                "a pipeline variable's default written as a fractional number",
                Value::Null,
                serde_json::json!({"Variables": [{"Name": "Ratio", "DefaultValue": 1.5}]}),
                "/variables/0/defaultValue",
                serde_json::json!("1.5"),
            ),
            (
                "a pipeline variable's default written as a boolean",
                Value::Null,
                serde_json::json!({"Variables": [{"Name": "Quiet", "DefaultValue": false}]}),
                "/variables/0/defaultValue",
                serde_json::json!("false"),
            ),
            (
                "an artifact store location written as a JSON number",
                Value::Null,
                serde_json::json!({"ArtifactStore": {"Type": "S3", "Location": 2026}}),
                "/artifactStore/location",
                serde_json::json!("2026"),
            ),
            (
                "an action's run order quoted as text",
                serde_json::json!({"RunOrder": "2"}),
                Value::Null,
                "/stages/0/actions/0/runOrder",
                serde_json::json!(2),
            ),
            (
                "an action's timeout quoted as text",
                serde_json::json!({"TimeoutInMinutes": "5"}),
                Value::Null,
                "/stages/0/actions/0/timeoutInMinutes",
                serde_json::json!(5),
            ),
            (
                "an action's run order already written as the integer it is modelled as",
                Value::Null,
                Value::Null,
                "/stages/1/actions/0/runOrder",
                serde_json::json!(1),
            ),
            (
                "a member whose value is text throughout, carried as written",
                Value::Null,
                Value::Null,
                "/stages/0/actions/0/outputArtifacts/0/name",
                serde_json::json!("SourceOut"),
            ),
        ];
        for (case, action_members, pipeline_members, member, expected) in rows {
            let declared = properties(action_members.clone(), pipeline_members.clone());
            let built = pipeline_declaration(&declared, PIPELINE)
                .unwrap_or_else(|refusal| panic!("case {case:?}: expected a declaration, got {refusal:?}"));
            let declaration = Value::Object(built);
            let actual = declaration.pointer(member);
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: expected {member} to be {expected}, got {actual:?} in \
                 {declaration}"
            );
        }
    }

    /// The name CloudFormation decides is the one member the declaration does not take from the
    /// properties, and the three properties that are no member of it are taken out.
    #[test]
    fn the_declaration_carries_the_physical_id_and_none_of_cloudformations_own_properties() {
        let declared = properties(
            Value::Null,
            serde_json::json!({
                "Name": "ignored",
                "Tags": [{"Key": "app", "Value": "orders"}],
                "RestartExecutionOnUpdate": true,
                "DisableInboundStageTransitions": [{"StageName": "Deploy", "Reason": "held"}]
            }),
        );
        let built = pipeline_declaration(&declared, PIPELINE).expect("a declaration");
        assert_eq!(
            built.get("name").and_then(Value::as_str),
            Some(PIPELINE),
            "expected the declaration to carry the physical id, got {built:?}"
        );
        for member in ["tags", "restartExecutionOnUpdate", "disableInboundStageTransitions"] {
            assert!(
                built.get(member).is_none(),
                "expected {member:?} to be no member of the declaration, got {built:?}"
            );
        }
    }
}
