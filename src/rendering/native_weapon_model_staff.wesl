import package::rendering::native_world::{normal_slope, slope_normal, sample_material, layered_color};
import package::rendering::native_model::NativeModelScene;
import package::rendering::native_scripted_model::{NativeScriptedVaryings, NativeModelScriptedScene,
    NativeModelScriptInputs, NativeModelParallaxConstants, native_scripted_parallax_basis,
    native_scripted_three_layer_uvs, native_scripted_reflection_finish};
fn native_staff_fragment(input: NativeScriptedVaryings, scene: NativeModelScene,
    view: NativeModelScriptedScene, scripts: NativeModelScriptInputs,
    material: NativeModelParallaxConstants, emission_on: f32,
    normal_map: texture_2d<f32>, normal_sampler: sampler,
    layer1_map: texture_2d<f32>, layer1_sampler: sampler,
    layer2_map: texture_2d<f32>, layer2_sampler: sampler,
    layer3_on: texture_2d<f32>, layer3_on_sampler: sampler,
    layer3_off: texture_2d<f32>, layer3_off_sampler: sampler,
    probe: texture_cube<f32>, probe_sampler: sampler) -> vec4<f32> {
    let basis = native_scripted_parallax_basis(input);
    let c = material.source;
    let uv = native_scripted_three_layer_uvs(input.uv, basis.ray, material, view.game_time.w);
    let charged = scripts.vectors[1].y >= c[10].w;
    var layer3: vec4<f32>;
    if charged {
        layer3 = sample_material(scene.world.texture_mip_scale, layer3_on, layer3_on_sampler, uv.layer3);
    } else {
        layer3 = sample_material(scene.world.texture_mip_scale, layer3_off, layer3_off_sampler, uv.layer3);
    }
    let layer2 = sample_material(scene.world.texture_mip_scale, layer2_map, layer2_sampler, uv.layer2);
    let layer1 = sample_material(scene.world.texture_mip_scale, layer1_map, layer1_sampler, uv.layer1);
    let composed = layered_color(layer1, layer2, layer3, c[4].zw);
    let amount = select(c[9].z, emission_on, charged);
    let gamma_emission = amount * (composed * input.color.rgb);
    let normal_sample = sample_material(scene.world.texture_mip_scale, normal_map, normal_sampler, input.uv * c[10].xy);
    let slope = normal_slope(normal_sample.rg) * c[10].z;
    let normal = slope_normal(slope, basis.normal, input.tangent_sign.xyz, basis.bitangent);
    return native_scripted_reflection_finish(input, scene, normal, gamma_emission * gamma_emission,
        c[9].y, c[9].w, probe, probe_sampler);
}
