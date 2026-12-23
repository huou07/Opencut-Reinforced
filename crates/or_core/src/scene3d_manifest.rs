//! Semantic component manifests for authored 3D scenes.
//!
//! A manifest is data written by the Assistant (or a person) that states which
//! parts a subject must have, how many, how they relate, their approximate size
//! and which materials matter. Validation compares that intent against real
//! scene facts (ids, hierarchy, measured bounds and effective materials) and
//! returns structured errors and warnings. Nothing here is specific to one
//! subject: a car, character or building uses the same schema.

use serde::{Deserialize, Serialize};

pub const COMPONENT_MANIFEST_FORMAT: &str = "or.component-manifest/1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    InvalidJson,
    UnsupportedFormat,
    InvalidField,
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidJson => "the component manifest is not valid JSON",
            Self::UnsupportedFormat => {
                "the component manifest format is not or.component-manifest/1"
            }
            Self::InvalidField => "the component manifest has an invalid or unknown field",
        })
    }
}

impl std::error::Error for ManifestError {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentManifest {
    pub format: String,
    pub subject: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    pub requirements: Vec<ComponentRequirement>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentRequirement {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub matcher: ComponentMatcher,
    #[serde(default = "default_one")]
    pub min_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_count: Option<u32>,
    #[serde(default = "default_true")]
    pub required: bool,
    /// Id of a requirement whose matched object must be the direct parent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Id of a requirement whose matched object must be an ancestor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<BoundsRequirement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<MaterialRequirement>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentMatcher {
    /// Exact id or wildcard pattern (`*` and `?`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Exact role or wildcard pattern.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Object kind (`box`, `model`, `car`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Parametric geometry type (`torus`, `lathe`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_geometry: Option<bool>,
}

impl ComponentMatcher {
    fn is_empty(&self) -> bool {
        self.id.is_none()
            && self.role.is_none()
            && self.kind.is_none()
            && self.geometry_type.is_none()
            && self.has_geometry.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoundsRequirement {
    /// Minimum extent per axis (x, y, z) in world units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_size: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_size: Option<[f32; 3]>,
    /// World-space centre bounds per axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_center: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_center: Option<[f32; 3]>,
    /// Compare this component's bounding diameter to another requirement's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_ratio: Option<[f32; 2]>,
    /// Spread of centres across all matched instances.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<SpanRequirement>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpanRequirement {
    pub axis: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialRequirement {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_material: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metallic: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roughness: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alpha_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub double_sided: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_base_texture: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_normal_texture: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_emissive_texture: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emissive_strength_min: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectMaterialFacts {
    pub has_material: bool,
    pub base_color: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub alpha: f32,
    pub alpha_mode: String,
    pub double_sided: bool,
    pub unlit: bool,
    pub emissive_strength: f32,
    pub has_base_texture: bool,
    pub has_normal_texture: bool,
    pub has_emissive_texture: bool,
}

impl Default for ObjectMaterialFacts {
    fn default() -> Self {
        Self {
            has_material: false,
            base_color: [0.8; 3],
            metallic: 0.0,
            roughness: 0.5,
            alpha: 1.0,
            alpha_mode: "opaque".to_owned(),
            double_sided: false,
            unlit: false,
            emissive_strength: 1.0,
            has_base_texture: false,
            has_normal_texture: false,
            has_emissive_texture: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneObjectFacts {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ancestors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds_min: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds_max: Option<[f32; 3]>,
    pub material: ObjectMaterialFacts,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValidationIssue {
    pub code: String,
    pub severity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_id: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RequirementReport {
    pub id: String,
    pub required: bool,
    pub matched_objects: Vec<String>,
    pub count: u32,
    pub satisfied: bool,
    pub issues: Vec<ValidationIssue>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ManifestReport {
    pub format: String,
    pub subject: String,
    pub ok: bool,
    pub requirements: Vec<RequirementReport>,
    pub errors: Vec<ValidationIssue>,
    pub warnings: Vec<ValidationIssue>,
    pub unmatched_objects: Vec<String>,
}

impl ComponentManifest {
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let manifest: Self = serde_json::from_str(text).map_err(|_| ManifestError::InvalidJson)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_owned())
    }

    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.format != COMPONENT_MANIFEST_FORMAT {
            return Err(ManifestError::UnsupportedFormat);
        }
        if self.subject.trim().is_empty() || self.requirements.is_empty() {
            return Err(ManifestError::InvalidField);
        }
        let mut ids = std::collections::HashSet::new();
        for requirement in &self.requirements {
            if requirement.id.trim().is_empty()
                || requirement.id.len() > 128
                || !ids.insert(requirement.id.as_str())
                || requirement.matcher.is_empty()
                || requirement
                    .max_count
                    .is_some_and(|max| max < requirement.min_count)
                || requirement
                    .description
                    .as_deref()
                    .is_some_and(|text| text.len() > 2048)
            {
                return Err(ManifestError::InvalidField);
            }
        }
        for requirement in &self.requirements {
            for reference in [
                requirement.parent.as_deref(),
                requirement.within.as_deref(),
                requirement
                    .bounds
                    .as_ref()
                    .and_then(|bounds| bounds.relative_to.as_deref()),
            ]
            .into_iter()
            .flatten()
            {
                if !ids.contains(reference) {
                    return Err(ManifestError::InvalidField);
                }
            }
            if let Some(bounds) = &requirement.bounds {
                if bounds.size_ratio.is_some_and(|ratio| {
                    !ratio[0].is_finite()
                        || !ratio[1].is_finite()
                        || ratio[0] < 0.0
                        || ratio[1] < ratio[0]
                }) {
                    return Err(ManifestError::InvalidField);
                }
                if let Some(span) = &bounds.span {
                    if !matches!(span.axis.as_str(), "x" | "y" | "z")
                        || span.min.zip(span.max).is_some_and(|(min, max)| min > max)
                    {
                        return Err(ManifestError::InvalidField);
                    }
                }
                for values in [
                    bounds.min_size,
                    bounds.max_size,
                    bounds.min_center,
                    bounds.max_center,
                ]
                .into_iter()
                .flatten()
                {
                    if values.iter().any(|value| !value.is_finite()) {
                        return Err(ManifestError::InvalidField);
                    }
                }
            }
            if let Some(material) = &requirement.material {
                for range in [material.metallic, material.roughness]
                    .into_iter()
                    .flatten()
                {
                    if range[0] > range[1] {
                        return Err(ManifestError::InvalidField);
                    }
                }
                if material
                    .emissive_strength_min
                    .is_some_and(|value| !value.is_finite())
                {
                    return Err(ManifestError::InvalidField);
                }
            }
        }
        // Reject parent cycles so validation cannot loop.
        for requirement in &self.requirements {
            let mut current = requirement.parent.as_deref();
            let mut steps = 0usize;
            while let Some(parent) = current {
                if parent == requirement.id || steps > self.requirements.len() {
                    return Err(ManifestError::InvalidField);
                }
                current = self
                    .requirements
                    .iter()
                    .find(|candidate| candidate.id == parent)
                    .and_then(|candidate| candidate.parent.as_deref());
                steps += 1;
            }
        }
        Ok(())
    }
}

/// Validate a manifest against measured scene facts.
pub fn validate_component_manifest(
    manifest: &ComponentManifest,
    facts: &[SceneObjectFacts],
) -> Result<ManifestReport, ManifestError> {
    manifest.validate()?;
    let matches: Vec<Vec<&SceneObjectFacts>> = manifest
        .requirements
        .iter()
        .map(|requirement| {
            facts
                .iter()
                .filter(|fact| matcher_matches(&requirement.matcher, fact))
                .collect()
        })
        .collect();
    let mut reports = Vec::with_capacity(manifest.requirements.len());
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    for (index, requirement) in manifest.requirements.iter().enumerate() {
        let mut issues = Vec::new();
        let matched = &matches[index];
        let mut push_issue = |code: &str, object_id: Option<&str>, message: String| {
            let issue = ValidationIssue {
                code: code.to_owned(),
                severity: if requirement.required {
                    "error".to_owned()
                } else {
                    "warning".to_owned()
                },
                requirement: Some(requirement.id.clone()),
                object_id: object_id.map(str::to_owned),
                message,
            };
            if requirement.required {
                errors.push(issue.clone());
            } else {
                warnings.push(issue.clone());
            }
            issues.push(issue);
        };
        let count = matched.len() as u32;
        if count < requirement.min_count {
            push_issue(
                "TOO_FEW",
                None,
                format!(
                    "expected at least {} '{}' component(s), found {count}",
                    requirement.min_count, requirement.id
                ),
            );
        }
        if let Some(max) = requirement.max_count
            && count > max
        {
            push_issue(
                "TOO_MANY",
                None,
                format!(
                    "expected at most {max} '{}' component(s), found {count}",
                    requirement.id
                ),
            );
        }
        for fact in matched {
            if let Some(parent_requirement) = &requirement.parent {
                let parent_index = manifest
                    .requirements
                    .iter()
                    .position(|candidate| &candidate.id == parent_requirement)
                    .expect("manifest validated references");
                let parent_ids: Vec<&str> = matches[parent_index]
                    .iter()
                    .map(|candidate| candidate.id.as_str())
                    .collect();
                let ok = fact
                    .parent
                    .as_deref()
                    .is_some_and(|parent| parent_ids.contains(&parent));
                if !ok {
                    push_issue(
                        "WRONG_PARENT",
                        Some(&fact.id),
                        format!(
                            "'{}' must be a child of a '{}' component",
                            fact.id, parent_requirement
                        ),
                    );
                }
            }
            if let Some(within_requirement) = &requirement.within {
                let parent_index = manifest
                    .requirements
                    .iter()
                    .position(|candidate| &candidate.id == within_requirement)
                    .expect("manifest validated references");
                let allowed: Vec<&str> = matches[parent_index]
                    .iter()
                    .map(|candidate| candidate.id.as_str())
                    .collect();
                let ok = fact
                    .ancestors
                    .iter()
                    .any(|ancestor| allowed.contains(&ancestor.as_str()));
                if !ok {
                    push_issue(
                        "OUTSIDE_HIERARCHY",
                        Some(&fact.id),
                        format!(
                            "'{}' must be inside a '{}' component",
                            fact.id, within_requirement
                        ),
                    );
                }
            }
            if let Some(bounds_requirement) = &requirement.bounds {
                let Some((min, max)) = fact.bounds_min.zip(fact.bounds_max) else {
                    push_issue(
                        "BOUNDS_UNAVAILABLE",
                        Some(&fact.id),
                        format!("no measured bounds for '{}'", fact.id),
                    );
                    continue;
                };
                let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
                let center = [
                    (min[0] + max[0]) * 0.5,
                    (min[1] + max[1]) * 0.5,
                    (min[2] + max[2]) * 0.5,
                ];
                if let Some(min_size) = bounds_requirement.min_size {
                    let axes = ["x", "y", "z"];
                    for i in 0..3 {
                        if size[i] + 1e-4 < min_size[i] {
                            push_issue(
                                "SIZE_BELOW_MIN",
                                Some(&fact.id),
                                format!(
                                    "'{}' {} size {:.3} is below minimum {:.3}",
                                    fact.id, axes[i], size[i], min_size[i]
                                ),
                            );
                        }
                    }
                }
                if let Some(max_size) = bounds_requirement.max_size {
                    let axes = ["x", "y", "z"];
                    for i in 0..3 {
                        if size[i] - 1e-4 > max_size[i] {
                            push_issue(
                                "SIZE_ABOVE_MAX",
                                Some(&fact.id),
                                format!(
                                    "'{}' {} size {:.3} is above maximum {:.3}",
                                    fact.id, axes[i], size[i], max_size[i]
                                ),
                            );
                        }
                    }
                }
                if let Some(min_center) = bounds_requirement.min_center {
                    let axes = ["x", "y", "z"];
                    for i in 0..3 {
                        if center[i] + 1e-4 < min_center[i] {
                            push_issue(
                                "CENTER_TOO_LOW",
                                Some(&fact.id),
                                format!(
                                    "'{}' {} centre {:.3} is below minimum {:.3}",
                                    fact.id, axes[i], center[i], min_center[i]
                                ),
                            );
                        }
                    }
                }
                if let Some(max_center) = bounds_requirement.max_center {
                    let axes = ["x", "y", "z"];
                    for i in 0..3 {
                        if center[i] - 1e-4 > max_center[i] {
                            push_issue(
                                "CENTER_TOO_HIGH",
                                Some(&fact.id),
                                format!(
                                    "'{}' {} centre {:.3} is above maximum {:.3}",
                                    fact.id, axes[i], center[i], max_center[i]
                                ),
                            );
                        }
                    }
                }
                if let (Some(relative_to), Some(ratio)) = (
                    &bounds_requirement.relative_to,
                    bounds_requirement.size_ratio,
                ) {
                    let reference_index = manifest
                        .requirements
                        .iter()
                        .position(|candidate| &candidate.id == relative_to)
                        .expect("manifest validated references");
                    let reference_diameter =
                        matches[reference_index].iter().find_map(|candidate| {
                            candidate
                                .bounds_min
                                .zip(candidate.bounds_max)
                                .map(|(min, max)| {
                                    let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
                                    (size[0] * size[0] + size[1] * size[1] + size[2] * size[2])
                                        .sqrt()
                                })
                        });
                    let Some(reference_diameter) = reference_diameter.filter(|value| *value > 1e-6)
                    else {
                        push_issue(
                            "REFERENCE_UNAVAILABLE",
                            Some(&fact.id),
                            format!(
                                "no measurable reference component '{}' for size ratio",
                                relative_to
                            ),
                        );
                        continue;
                    };
                    let diameter =
                        (size[0] * size[0] + size[1] * size[1] + size[2] * size[2]).sqrt();
                    let actual = diameter / reference_diameter;
                    if actual + 1e-4 < ratio[0] || actual - 1e-4 > ratio[1] {
                        push_issue(
                            "SIZE_RATIO_OUT_OF_RANGE",
                            Some(&fact.id),
                            format!(
                                "'{}' size ratio {:.3} to '{}' is outside {:.3}..{:.3}",
                                fact.id, actual, relative_to, ratio[0], ratio[1]
                            ),
                        );
                    }
                }
                if let Some(span) = &bounds_requirement.span {
                    let axis = match span.axis.as_str() {
                        "x" => 0,
                        "y" => 1,
                        _ => 2,
                    };
                    let centers: Vec<f32> = matched
                        .iter()
                        .filter_map(|candidate| {
                            candidate
                                .bounds_min
                                .zip(candidate.bounds_max)
                                .map(|(min, max)| (min[axis] + max[axis]) * 0.5)
                        })
                        .collect();
                    if centers.len() >= 2 {
                        let min = centers.iter().copied().fold(f32::MAX, f32::min);
                        let max = centers.iter().copied().fold(f32::MIN, f32::max);
                        let spread = max - min;
                        if span.min.is_some_and(|minimum| spread + 1e-4 < minimum)
                            || span.max.is_some_and(|maximum| spread - 1e-4 > maximum)
                        {
                            push_issue(
                                "SPAN_OUT_OF_RANGE",
                                None,
                                format!(
                                    "'{}' {} centre span {:.3} is outside {:?}..{:?}",
                                    requirement.id, span.axis, spread, span.min, span.max
                                ),
                            );
                        }
                    }
                }
            }
            if let Some(material_requirement) = &requirement.material {
                let material = &fact.material;
                if material_requirement.requires_material == Some(true) && !material.has_material {
                    push_issue(
                        "MATERIAL_MISSING",
                        Some(&fact.id),
                        format!("'{}' has no material block", fact.id),
                    );
                }
                if let Some(range) = material_requirement.metallic
                    && (material.metallic < range[0] - 1e-4 || material.metallic > range[1] + 1e-4)
                {
                    push_issue(
                        "METALLIC_OUT_OF_RANGE",
                        Some(&fact.id),
                        format!(
                            "'{}' metallic {:.3} is outside {:.3}..{:.3}",
                            fact.id, material.metallic, range[0], range[1]
                        ),
                    );
                }
                if let Some(range) = material_requirement.roughness
                    && (material.roughness < range[0] - 1e-4
                        || material.roughness > range[1] + 1e-4)
                {
                    push_issue(
                        "ROUGHNESS_OUT_OF_RANGE",
                        Some(&fact.id),
                        format!(
                            "'{}' roughness {:.3} is outside {:.3}..{:.3}",
                            fact.id, material.roughness, range[0], range[1]
                        ),
                    );
                }
                if let Some(mode) = &material_requirement.alpha_mode
                    && material.alpha_mode != mode.to_ascii_lowercase()
                {
                    push_issue(
                        "ALPHA_MODE_MISMATCH",
                        Some(&fact.id),
                        format!(
                            "'{}' alpha mode '{}' is not '{}'",
                            fact.id, material.alpha_mode, mode
                        ),
                    );
                }
                if let Some(double_sided) = material_requirement.double_sided
                    && material.double_sided != double_sided
                {
                    push_issue(
                        "DOUBLE_SIDED_MISMATCH",
                        Some(&fact.id),
                        format!(
                            "'{}' double_sided is {}, expected {double_sided}",
                            fact.id, material.double_sided
                        ),
                    );
                }
                for (required, present, code, label) in [
                    (
                        material_requirement.requires_base_texture,
                        material.has_base_texture,
                        "BASE_TEXTURE_MISMATCH",
                        "base-colour texture",
                    ),
                    (
                        material_requirement.requires_normal_texture,
                        material.has_normal_texture,
                        "NORMAL_TEXTURE_MISMATCH",
                        "normal texture",
                    ),
                    (
                        material_requirement.requires_emissive_texture,
                        material.has_emissive_texture,
                        "EMISSIVE_TEXTURE_MISMATCH",
                        "emissive texture",
                    ),
                ] {
                    if let Some(expected) = required
                        && present != expected
                    {
                        push_issue(
                            code,
                            Some(&fact.id),
                            format!(
                                "'{}' {} presence is {present}, expected {expected}",
                                fact.id, label
                            ),
                        );
                    }
                }
                if let Some(minimum) = material_requirement.emissive_strength_min
                    && material.emissive_strength + 1e-4 < minimum
                {
                    push_issue(
                        "EMISSIVE_TOO_DIM",
                        Some(&fact.id),
                        format!(
                            "'{}' emissive strength {:.3} is below {:.3}",
                            fact.id, material.emissive_strength, minimum
                        ),
                    );
                }
            }
        }
        let satisfied = !issues.iter().any(|issue| issue.severity == "error");
        reports.push(RequirementReport {
            id: requirement.id.clone(),
            required: requirement.required,
            matched_objects: matched.iter().map(|fact| fact.id.clone()).collect(),
            count,
            satisfied,
            issues,
        });
    }
    let matched_ids: std::collections::HashSet<&str> = matches
        .iter()
        .flat_map(|list| list.iter().map(|fact| fact.id.as_str()))
        .collect();
    let unmatched_objects: Vec<String> = facts
        .iter()
        .filter(|fact| !matched_ids.contains(fact.id.as_str()))
        .map(|fact| fact.id.clone())
        .collect();
    Ok(ManifestReport {
        format: manifest.format.clone(),
        subject: manifest.subject.clone(),
        ok: errors.is_empty(),
        requirements: reports,
        errors,
        warnings,
        unmatched_objects,
    })
}

fn default_one() -> u32 {
    1
}
fn default_true() -> bool {
    true
}

fn matcher_matches(matcher: &ComponentMatcher, fact: &SceneObjectFacts) -> bool {
    if let Some(pattern) = &matcher.id
        && !wildcard_match(pattern, &fact.id)
    {
        return false;
    }
    if let Some(pattern) = &matcher.role
        && !fact
            .role
            .as_deref()
            .is_some_and(|role| wildcard_match(pattern, role))
    {
        return false;
    }
    if let Some(kind) = &matcher.kind
        && !fact.kind.eq_ignore_ascii_case(kind)
    {
        return false;
    }
    if let Some(geometry_type) = &matcher.geometry_type
        && !fact
            .geometry_type
            .as_deref()
            .is_some_and(|value| value.eq_ignore_ascii_case(geometry_type))
    {
        return false;
    }
    if let Some(has_geometry) = matcher.has_geometry
        && fact.geometry_type.is_some() != has_geometry
    {
        return false;
    }
    true
}

/// Small glob matcher supporting `*` (any sequence) and `?` (one character).
fn wildcard_match(pattern: &str, value: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let value: Vec<char> = value.chars().collect();
    let (mut p, mut v) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_value = 0usize;
    while v < value.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == value[v]) {
            p += 1;
            v += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            star_value = v;
            p += 1;
        } else if let Some(star_index) = star {
            p = star_index + 1;
            star_value += 1;
            v = star_value;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wheel_facts(id: &str, parent: Option<&str>, x: f32) -> SceneObjectFacts {
        SceneObjectFacts {
            id: id.to_owned(),
            parent: parent.map(str::to_owned),
            ancestors: parent.map(str::to_owned).into_iter().collect(),
            role: Some("wheel".to_owned()),
            kind: "box".to_owned(),
            geometry_type: Some("cylinder".to_owned()),
            bounds_min: Some([x - 0.4, 0.0, -0.4]),
            bounds_max: Some([x + 0.4, 0.8, 0.4]),
            material: ObjectMaterialFacts {
                has_material: true,
                metallic: 0.1,
                roughness: 0.9,
                ..ObjectMaterialFacts::default()
            },
        }
    }

    fn car_manifest() -> ComponentManifest {
        ComponentManifest {
            format: COMPONENT_MANIFEST_FORMAT.to_owned(),
            subject: "car".to_owned(),
            style: None,
            requirements: vec![
                ComponentRequirement {
                    id: "body".to_owned(),
                    description: None,
                    matcher: ComponentMatcher {
                        role: Some("body".to_owned()),
                        ..ComponentMatcher::default()
                    },
                    min_count: 1,
                    max_count: Some(1),
                    required: true,
                    parent: None,
                    within: None,
                    bounds: Some(BoundsRequirement {
                        min_size: Some([2.0, 0.5, 1.0]),
                        max_size: Some([20.0, 5.0, 10.0]),
                        ..BoundsRequirement::default()
                    }),
                    material: Some(MaterialRequirement {
                        requires_material: Some(true),
                        metallic: Some([0.0, 1.0]),
                        roughness: None,
                        alpha_mode: Some("opaque".to_owned()),
                        double_sided: None,
                        requires_base_texture: None,
                        requires_normal_texture: None,
                        requires_emissive_texture: None,
                        emissive_strength_min: None,
                    }),
                },
                ComponentRequirement {
                    id: "wheels".to_owned(),
                    description: Some("four road wheels".to_owned()),
                    matcher: ComponentMatcher {
                        role: Some("wheel".to_owned()),
                        ..ComponentMatcher::default()
                    },
                    min_count: 4,
                    max_count: Some(4),
                    required: true,
                    parent: Some("body".to_owned()),
                    within: None,
                    bounds: Some(BoundsRequirement {
                        relative_to: Some("body".to_owned()),
                        size_ratio: Some([0.05, 0.5]),
                        span: Some(SpanRequirement {
                            axis: "x".to_owned(),
                            min: Some(1.0),
                            max: Some(10.0),
                        }),
                        ..BoundsRequirement::default()
                    }),
                    material: None,
                },
            ],
        }
    }

    #[test]
    fn valid_manifest_passes_and_missing_parts_are_structured_errors() {
        let manifest = car_manifest();
        let body = SceneObjectFacts {
            id: "body".to_owned(),
            parent: None,
            ancestors: Vec::new(),
            role: Some("body".to_owned()),
            kind: "box".to_owned(),
            geometry_type: None,
            bounds_min: Some([-2.0, 0.0, -1.0]),
            bounds_max: Some([2.0, 1.2, 1.0]),
            material: ObjectMaterialFacts {
                has_material: true,
                metallic: 0.4,
                roughness: 0.3,
                alpha_mode: "opaque".to_owned(),
                ..ObjectMaterialFacts::default()
            },
        };
        let wheels: Vec<SceneObjectFacts> = [(-1.0, "w-l"), (1.0, "w-r")]
            .into_iter()
            .flat_map(|(x, label)| {
                [
                    wheel_facts(&format!("{label}-front"), Some("body"), x),
                    wheel_facts(&format!("{label}-rear"), Some("body"), x),
                ]
            })
            .collect();
        let mut facts = vec![body.clone()];
        facts.extend(wheels);
        let report = validate_component_manifest(&manifest, &facts).unwrap();
        assert!(report.ok, "expected valid car: {:?}", report.errors);

        let report_missing = validate_component_manifest(&manifest, &[body]).unwrap();
        assert!(!report_missing.ok);
        let wheels = report_missing
            .requirements
            .iter()
            .find(|requirement| requirement.id == "wheels")
            .unwrap();
        assert_eq!(wheels.count, 0);
        assert!(wheels.issues.iter().any(|issue| issue.code == "TOO_FEW"));
    }

    #[test]
    fn manifest_checks_relationships_and_sizes() {
        let manifest = car_manifest();
        let body = SceneObjectFacts {
            id: "body".to_owned(),
            parent: None,
            ancestors: Vec::new(),
            role: Some("body".to_owned()),
            kind: "box".to_owned(),
            geometry_type: None,
            bounds_min: Some([-3.0, 0.0, -1.0]),
            bounds_max: Some([3.0, 1.2, 1.0]),
            material: ObjectMaterialFacts {
                has_material: true,
                alpha_mode: "opaque".to_owned(),
                ..ObjectMaterialFacts::default()
            },
        };
        // Four wheels with the wrong parent and too wide a span.
        let bad_wheels: Vec<SceneObjectFacts> = (0..4)
            .map(|i| wheel_facts(&format!("w{i}"), None, i as f32 * 10.0))
            .collect();
        let mut facts = vec![body];
        facts.extend(bad_wheels);
        let report = validate_component_manifest(&manifest, &facts).unwrap();
        assert!(!report.ok);
        let codes: Vec<&str> = report
            .errors
            .iter()
            .map(|issue| issue.code.as_str())
            .collect();
        assert!(codes.contains(&"WRONG_PARENT"), "{codes:?}");
        assert!(codes.contains(&"SPAN_OUT_OF_RANGE"), "{codes:?}");
    }

    #[test]
    fn wildcard_matcher_and_easing() {
        assert!(wildcard_match("wheel-*", "wheel-left"));
        assert!(wildcard_match("*-glass", "front-glass"));
        assert!(wildcard_match("a?c", "abc"));
        assert!(!wildcard_match("a?c", "abbc"));
    }
}
