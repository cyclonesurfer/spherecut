// The caps' entry point (M3 plan 18.3, 10.1, D66, D76), appended to the
// projection's module after rig.wgsl, whose group 2 vars it reads; from
// M3.20 unit (a), the cap step's functions too. It declares no
// module-scope var: naga's global arena takes declarations in source
// order, and the caps' bindings stay in rig.wgsl before group 3's.

// An equirect frame's slot with its media's caps: fs_project's picture,
// the caps drawn over it in rig space (unit (a)).
@fragment
fn fs_project_caps(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let r = ray_at(frag.xy);
    let d = r.d;
    // Central differences of the direction over the pixel: no derivative
    // builtins, so nothing depends on 2×2 quads, and the CPU reference
    // computes the same.
    let gx = uv_grad(d, dir_at(frag.xy + vec2<f32>(0.5, 0.0)) - dir_at(frag.xy - vec2<f32>(0.5, 0.0)));
    let gy = uv_grad(d, dir_at(frag.xy + vec2<f32>(0.0, 0.5)) - dir_at(frag.xy - vec2<f32>(0.0, 0.5)));
    let suv = uv_of(d);
    let uv = suv * src.uv_scale + src.uv_offset;
    let g = mat2x2<f32>(gx * src.uv_scale, gy * src.uv_scale);
    let cuv = uv * src.chroma_scale + src.chroma_offset;
    let gc = mat2x2<f32>(g[0] * src.chroma_scale, g[1] * src.chroma_scale);
    let y = sample_plane(plane0, uv, g, src.size0, src.levels.x);
    let c1 = sample_plane(plane1, cuv, gc, src.size1, src.levels.y);
    let c2 = sample_plane(plane2, cuv, gc, src.size1, src.levels.y);
    // The target is f16: what is written is rounded to the nearest half
    // here, so that the store is exact on any driver.
    if DEBUG_MODE == 3u {
        let ly = lod(g, src.size0);
        let lc = lod(gc, src.size1);
        return round_f16(vec4<f32>(
            clamp(ly, 0.0, src.levels.x - 1.0),
            clamp(lc, 0.0, src.levels.y - 1.0),
            ly,
            1.0,
        ));
    }
    let s = vec4<f32>(y.r, c1.r, select(c2.r, c1.g, src.kind == 0u), 1.0);
    let rgb = clamp(vec3<f32>(dot(src.m0, s), dot(src.m1, s), dot(src.m2, s)), vec3<f32>(0.0), vec3<f32>(1.0));
    let lin = select(srgb_eotf(rgb), rgb, src.transfer == 1u);
    // A fisheye past θ = π would show the sphere twice.
    let inside = r.theta <= PI + 1e-4 && all(suv >= src.cover.xy) && all(suv <= src.cover.zw);
    let pic = round_f16(vec4<f32>(select(vec3<f32>(0.0), lin * dim_at(frag.xy), inside), 1.0));
    // pack never writes a mode 3, so this draws fs_project's picture while
    // its interface holds group 2's bindings 1 and 2.
    let caps_read = caps.pole[0].cap.x + textureSampleLevel(cap, samp, vec2<f32>(0.5), 0, 0.0).a;
    return select(pic, vec4<f32>(vec3<f32>(caps_read), 1.0), caps.pole[0].mode.x == 3u);
}
