import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh::morph_vertex,
    mesh_functions,
    skinning,
    view_transformations::position_world_to_clip,
};

// Gear and camouflage share Bevy's forward vertex layout and skinning.
// Only meshes tagged by the local rig use the native first-person depth row.
@vertex
fn vertex(input: Vertex) -> VertexOutput {
    let decoded = decompress_vertex(input, input.instance_index);
    @if(MORPH_TARGETS)
    let local = morph_vertex(decoded, input.instance_index);
    @else
    let local = decoded;

    @if(SKINNED)
    let world = skinning::skin_model(local.joint_indices, local.joint_weights, input.instance_index);
    @else
    let world = mesh_functions::get_world_from_local(input.instance_index);

    var out: VertexOutput;
    out.world_position = mesh_functions::mesh_position_local_to_world(world, vec4<f32>(local.position, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);
    if mesh_functions::get_tag(input.instance_index) == 1u {
        let scale = bitcast<f32>(u32(constants::WEAPON_DEPTH_SCALE));
        let bias = bitcast<f32>(u32(constants::WEAPON_DEPTH_BIAS));
        out.position.z = scale * out.position.w + bias;
    }

    @if(VERTEX_NORMALS && SKINNED)
    out.world_normal = skinning::skin_normals(world, local.normal);
    @if(VERTEX_NORMALS && !SKINNED)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(local.normal, input.instance_index);
    @if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world, local.tangent, input.instance_index);
    @if(VERTEX_UVS_A)
    out.uv = local.uv;
    @if(VERTEX_UVS_B)
    out.uv_b = local.uv_b;
    @if(VERTEX_COLORS)
    out.color = local.color;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = input.instance_index;
    @if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        input.instance_index, mesh_functions::get_world_from_local(input.instance_index)[3]);
    return out;
}
