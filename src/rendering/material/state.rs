//! T6 pass selection, blending, reversed depth and stencil validation.
use bevy::{prelude::Vec4, render::render_resource::*};

use super::{MaterialDefinition, NativeWorldState, StateDefinition};
use crate::rendering::native_effect::{NativeEffectState, NativeEffectStencil};

impl MaterialDefinition {
    pub(super) fn state_bits_for(
        &self,
        technique: usize,
        alpha_test: &str,
    ) -> Result<NativeWorldState, String> {
        StateDefinition::for_pass(&self.state_bits_entry, &self.state_bits, technique)?
            .world(alpha_test)
    }
}

impl StateDefinition {
    // stateBitsEntry indexes the state table independently of technique order.
    pub(crate) fn for_pass<'a>(
        entries: &[i8],
        states: &'a [Self],
        technique: usize,
    ) -> Result<&'a Self, String> {
        let index = entries
            .get(technique)
            .copied()
            .filter(|index| *index >= 0)
            .ok_or_else(|| format!("Original stateBitsEntry[{technique}] has no state"))?;
        states.get(index as usize).ok_or_else(|| {
            format!("Original stateBitsEntry[{technique}] references missing stateBits[{index}]")
        })
    }

    fn blend(&self) -> Result<Option<BlendState>, String> {
        let factor = |name: &str| match name {
            "zero" => Ok(BlendFactor::Zero),
            "one" => Ok(BlendFactor::One),
            "srccolor" => Ok(BlendFactor::Src),
            "invsrccolor" => Ok(BlendFactor::OneMinusSrc),
            "srcalpha" => Ok(BlendFactor::SrcAlpha),
            "invsrcalpha" => Ok(BlendFactor::OneMinusSrcAlpha),
            "destalpha" => Ok(BlendFactor::DstAlpha),
            "invdestalpha" => Ok(BlendFactor::OneMinusDstAlpha),
            "destcolor" => Ok(BlendFactor::Dst),
            "invdestcolor" => Ok(BlendFactor::OneMinusDst),
            other => Err(format!("Unsupported original blend factor {other}")),
        };
        let component = |operation: &str, source: &str, destination: &str| {
            let operation = match operation {
                "disabled" if source == "one" && destination == "zero" => BlendOperation::Add,
                "add" => BlendOperation::Add,
                "subtract" => BlendOperation::Subtract,
                "revsubtract" => BlendOperation::ReverseSubtract,
                "min" => BlendOperation::Min,
                "max" => BlendOperation::Max,
                other => return Err(format!("Unsupported original blend operation {other}")),
            };
            Ok(BlendComponent {
                src_factor: factor(source)?,
                dst_factor: factor(destination)?,
                operation,
            })
        };
        Ok(
            if self.blend_op_rgb == "disabled" && self.blend_op_alpha == "disabled" {
                None
            } else {
                Some(BlendState {
                    color: component(&self.blend_op_rgb, &self.src_blend_rgb, &self.dst_blend_rgb)?,
                    alpha: component(
                        &self.blend_op_alpha,
                        &self.src_blend_alpha,
                        &self.dst_blend_alpha,
                    )?,
                })
            },
        )
    }

    fn cull_mode(&self) -> Result<Option<Face>, String> {
        Ok(match self.cull_face.as_str() {
            "none" => None,
            "back" => Some(Face::Back),
            "front" => Some(Face::Front),
            other => return Err(format!("Unknown original cullFace {other}")),
        })
    }

    pub(super) fn world(&self, alpha_test: &str) -> Result<NativeWorldState, String> {
        if self.alpha_test != alpha_test {
            return Err(format!(
                "Original alphaTest {} does not match this WESL program's {} test",
                self.alpha_test, alpha_test
            ));
        }
        if self.polymode_line {
            return Err(format!(
                "Add original raster state polymodeLine={}, polygonOffset={} to the native pipeline",
                self.polymode_line, self.polygon_offset
            ));
        }
        let polygon_offset = match self.polygon_offset.as_str() {
            "offset0" => 0,
            "offset1" => 1,
            "offset2" => 2,
            other => return Err(format!("Unsupported original polygonOffset {other}")),
        };
        if self.stencil_front.is_some() || self.stencil_back.is_some() {
            return Err(
                "Add this material's original stencil state to the native pipeline".to_owned(),
            );
        }
        let depth_compare = match self.depth_test.as_str() {
            "always" | "disabled" => CompareFunction::Always,
            "less" => CompareFunction::Greater,
            "equal" => CompareFunction::Equal,
            "less_equal" => CompareFunction::GreaterEqual,
            other => {
                return Err(format!(
                    "Add original depthTest {other} to the native pipeline"
                ));
            }
        };
        let mut color_write = ColorWrites::empty();
        if self.color_write_rgb {
            color_write |= ColorWrites::RED | ColorWrites::GREEN | ColorWrites::BLUE;
        }
        if self.color_write_alpha {
            color_write |= ColorWrites::ALPHA;
        }
        Ok(NativeWorldState {
            blend: self.blend()?,
            alpha_cutoff: match alpha_test {
                "ge128" => 128,
                "gt0" => 1,
                "disabled" => 0,
                other => return Err(format!("Unsupported original alphaTest {other}")),
            },
            depth_compare,
            // Disabling depth bypasses writes even with a nonzero write mask.
            depth_write: self.depth_write && self.depth_test != "disabled",
            polygon_offset,
            cull_mode: self.cull_mode()?,
            front_face: FrontFace::Cw,
            color_write,
        })
    }

    pub(crate) fn effect(&self) -> Result<(NativeEffectState, Vec4), String> {
        if self.blend_op_rgb != "add" || self.blend_op_alpha != "add" {
            return Err(format!(
                "Unsupported FX blend operations {}/{}",
                self.blend_op_rgb, self.blend_op_alpha
            ));
        }
        if self.polygon_offset != "offset0"
            || self.polymode_line
            || self.depth_write
            || !self.color_write_rgb
            || !self.color_write_alpha
        {
            return Err("FX require a filled, unoffset RGBA pass without depth writes".into());
        }
        let depth_compare = match self.depth_test.as_str() {
            "less_equal" => CompareFunction::GreaterEqual,
            "disabled" => CompareFunction::Always,
            other => return Err(format!("Unsupported FX depthTest {other}")),
        };
        let alpha_test = match self.alpha_test.as_str() {
            "disabled" => Vec4::ZERO,
            "gt0" => Vec4::X,
            "ge128" => Vec4::X * 2.,
            other => return Err(format!("Unsupported FX alphaTest {other}")),
        };
        let stencil_face = |value: &serde_json::Value| -> Result<StencilFaceState, String> {
            for field in ["pass", "fail", "zfail"] {
                if value.get(field).and_then(|v| v.as_str()) != Some("keep") {
                    return Err(format!("port original stencil operation {field}"));
                }
            }
            if value.get("func").and_then(|v| v.as_str()) != Some("equal") {
                return Err("port original stencil comparison".into());
            }
            Ok(StencilFaceState {
                compare: CompareFunction::Equal,
                fail_op: StencilOperation::Keep,
                depth_fail_op: StencilOperation::Keep,
                pass_op: StencilOperation::Keep,
            })
        };
        let stencil = match (self.stencil_front.as_ref(), self.stencil_back.as_ref()) {
            (None, None) => None,
            (Some(front), back) => {
                let front = stencil_face(front)?;
                let back = back.map(stencil_face).transpose()?.unwrap_or(front);
                Some(NativeEffectStencil {
                    front,
                    back,
                    read_mask: 0xff,
                    write_mask: 0xff,
                    reference: 0,
                })
            }
            (None, Some(_)) => return Err("original back stencil has no front state".into()),
        };
        Ok((
            NativeEffectState {
                blend: self.blend()?.ok_or("Missing FX blend state")?,
                depth_compare,
                cull_mode: self.cull_mode()?,
                front_face: FrontFace::Cw,
                stencil,
            },
            alpha_test,
        ))
    }
}

#[test]
fn disabled_depth_bypasses_writes_but_always_respects_the_write_mask() {
    let mut state: StateDefinition = serde_json::from_value(serde_json::json!({
        "srcBlendRgb": "one", "dstBlendRgb": "zero", "blendOpRgb": "disabled",
        "srcBlendAlpha": "one", "dstBlendAlpha": "zero", "blendOpAlpha": "disabled",
        "colorWriteRgb": true, "colorWriteAlpha": true, "polymodeLine": false,
        "depthWrite": true, "depthTest": "disabled", "polygonOffset": "offset1",
        "alphaTest": "gt0", "cullFace": "back"
    }))
    .unwrap();
    let disabled = state.world("gt0").unwrap();
    assert_eq!(disabled.depth_compare, CompareFunction::Always);
    assert!(!disabled.depth_write);
    state.depth_test = "always".into();
    assert!(state.world("gt0").unwrap().depth_write);
    state.depth_write = false;
    assert!(!state.world("gt0").unwrap().depth_write);
}
