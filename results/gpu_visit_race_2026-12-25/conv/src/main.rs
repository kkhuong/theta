use naga::back::hlsl;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let src = std::fs::read_to_string(&a[1]).unwrap();
    let module = naga::front::wgsl::parse_str(&src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&src)));
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&module).unwrap();
    let mut map = std::collections::BTreeMap::new();
    for (_, g) in module.global_variables.iter() {
        if let Some(b) = g.binding { map.insert(b, hlsl::BindTarget { space: 0, register: b.binding, ..Default::default() }); }
    }
    let opt = hlsl::Options { shader_model: hlsl::ShaderModel::V6_6, binding_map: map, fake_missing_bindings: true, special_constants_binding: Some(hlsl::BindTarget { space: 9, register: 0, ..Default::default() }), // (the number of groups, as wgpu binds it; without it naga writes the group's own number)
        zero_initialize_workgroup_memory: false, restrict_indexing: false, force_loop_bounding: true, ..Default::default() };
    let ep = module.entry_points[0].name.clone();
    let mut out = String::new();
    let p = hlsl::PipelineOptions { entry_point: Some((naga::ShaderStage::Compute, ep)) };
    let r = hlsl::Writer::new(&mut out, &opt, &p).write(&module, &info, None).unwrap();
    std::fs::write(&a[2], out).unwrap();
    println!("{}", r.entry_point_names[0].as_ref().unwrap());
}
