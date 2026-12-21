// The caps (M3 plan 18.3, 10.1 to 10.3, D66, D76): the cap step's
// functions and fs_project_caps, appended to the projection's module
// after rig.wgsl, whose group 2 vars (caps, cap) and Rays they read. It
// declares no module-scope var: naga's global arena takes declarations
// in source order, and the caps' bindings stay in rig.wgsl before group
// 3's.
//
// The geometry is shared by every entry point that draws caps: fs_rig
// (rig.wgsl), fs_project_caps (below) and M3.18's fs_eac, which binds
// layouts::sampler_caps at group 2 as these do and calls cap_hit, then
// cap_patch for a patch or ring_rays for a fill, then cap_blend, with an
// EAC light of its own for the ring: WGSL has no function pointers, so
// the light at the ring's rays is each entry point's (stitch_light for a
// pair, equirect_light here).
//
// The radial mapping is nadir-patcher's polar equidistant one
// (Apache-2.0; M3 plan 20, and 4.1 rule 7's provenance list); the
// orientation is ours, from sphere's Face::Down and Face::Up
// (crates/sphere/src/cube.rs): at the nadir forward (−Z) at the PNG's
// top and +X at its right, at the zenith forward at its bottom and +X at
// its right, rotation_deg > 0 turning the patch clockwise as seen.
// spherecut_render::reference's CapsRef draws the same in f64.

// Where a direction falls in a pole's cap: the pole (0 the nadir, 1 the
// zenith), σ (−1 at the nadir, +1 at the zenith), α off the pole,
// (cos φ, sin φ) = (d.x, −σ d.z) / ρ ((1, 0) at the pole itself), the
// weight w = 1 − smoothstep(α_cap − e, α_cap, α) (a step of ½ at α_cap
// when e is 0, the edge inside α_cap), and the cap's mode (0 none).
struct CapHit {
    pole: u32,
    sigma: f32,
    alpha: f32,
    phi: vec2<f32>,
    w: f32,
    mode: u32,
};

// α and (cos φ, sin φ) of `d` about the pole whose axis is σ Y.
fn cap_polar(d: vec3<f32>, sigma: f32) -> vec3<f32> {
    let rho = length(d.xz);
    let alpha = atan2(rho, sigma * d.y);
    let phi = select(vec2<f32>(1.0, 0.0), vec2<f32>(d.x, -sigma * d.z) / rho, rho > 0.0);
    return vec3<f32>(alpha, phi);
}

// The cap `d` falls in: the pole by the sign of d.y, its mode read first
// (an all-zeros pole has cos α_cap = 0), then one compare against
// cos α_cap before any atan2. w is 0 where no cap holds d.
fn cap_hit(d: vec3<f32>) -> CapHit {
    let pole = select(1u, 0u, d.y < 0.0);
    let sigma = select(1.0, -1.0, d.y < 0.0);
    let p = caps.pole[pole];
    var hit = CapHit(pole, sigma, 0.0, vec2<f32>(1.0, 0.0), 0.0, 0u);
    if p.mode.x == 0u || sigma * d.y < p.cap.z {
        return hit;
    }
    let a = cap_polar(d, sigma);
    if a.x > p.cap.x {
        return hit;
    }
    hit.alpha = a.x;
    hit.phi = a.yz;
    // rig.wgsl's feathered about α_cap − e/2 with half width e/2: u²(3 −
    // 2u), u = (α_cap − α) / e, and ½ at α_cap when e is 0.
    hit.w = feathered(a.x, p.cap.x - 0.5 * p.cap.y, 0.5 * p.cap.y);
    hit.mode = p.mode.x;
    return hit;
}

// 18.3's uv at α off pole `pole` with (cos φ, sin φ) `phi`:
// ½ + ½ (α / α_cap) (cos(φ − r), sin(φ − r)), the turn's cos r and sin r
// from the uniform.
fn cap_uv(pole: u32, alpha: f32, phi: vec2<f32>) -> vec2<f32> {
    let p = caps.pole[pole];
    let cr = p.turn.x;
    let sr = p.turn.y;
    let turned = vec2<f32>(phi.x * cr + phi.y * sr, phi.y * cr - phi.x * sr);
    return vec2<f32>(0.5) + 0.5 * (alpha / p.cap.x) * turned;
}

// The uv of a ray about the hit's pole.
fn cap_uv_of(hit: CapHit, d: vec3<f32>) -> vec2<f32> {
    let a = cap_polar(d, hit.sigma);
    return cap_uv(hit.pole, a.x, a.yz);
}

// The patch's premultiplied linear RGBA where the pixel's five rays look:
// each through cap_uv, λ the log2 of the uv footprint's longer side in
// texels (project.wgsl's lod), sampled as sample_plane chooses (it takes
// texture_2d alone, so this samples the array itself) in the layer the
// uniform names, the uv clamped on each axis to [h, 1 − h] with h half a
// texel of the coarser of the two trilinear levels, so that no tap
// reaches past the patch's edge; through cap_samp, which clamps U where
// fs_project_caps' source sampler repeats it, so that an anisotropic tap
// past the clamp never wraps to the patch's other side.
fn cap_patch(hit: CapHit, rays: Rays) -> vec4<f32> {
    let p = caps.pole[hit.pole];
    let layer = i32(p.shape.x + 0.5);
    let levels = max(p.shape.y, 1.0);
    let side = p.shape.z;
    let uv = cap_uv(hit.pole, hit.alpha, hit.phi);
    let g = mat2x2<f32>(
        cap_uv_of(hit, rays.right) - cap_uv_of(hit, rays.left),
        cap_uv_of(hit, rays.down) - cap_uv_of(hit, rays.up),
    );
    let lambda = clamp(lod(g, vec2<f32>(side)), 0.0, levels - 1.0);
    let coarser = min(floor(lambda) + 1.0, levels - 1.0);
    let h = 0.5 / f32(max(u32(side + 0.5) >> u32(coarser), 1u));
    let at = clamp(uv, vec2<f32>(h), vec2<f32>(1.0 - h));
    if FILTER == 1u {
        return textureSampleGrad(cap, cap_samp, at, layer, g[0], g[1]);
    }
    return textureSampleLevel(cap, cap_samp, at, layer, lambda);
}

// The ring's five rays a fill at `hit` samples: the direction at
// (φ, α_r), α_r = α_cap + the ring as pack clamped it to [0, π], and one
// each way along φ's and α's unit tangents there, each half the
// footprint off it, in Rays' order (along φ for right and left, along α
// for down and up).
fn ring_rays(hit: CapHit) -> Rays {
    let p = caps.pole[hit.pole];
    let a_r = p.cap.w;
    let axis = vec3<f32>(0.0, hit.sigma, 0.0);
    let e2 = vec3<f32>(0.0, 0.0, -hit.sigma);
    let x = vec3<f32>(1.0, 0.0, 0.0);
    let radial = x * hit.phi.x + e2 * hit.phi.y;
    let ca = cos(a_r);
    let sa = sin(a_r);
    let d = axis * ca + radial * sa;
    let t_alpha = radial * ca - axis * sa;
    let t_phi = e2 * hit.phi.x - x * hit.phi.y;
    let half = 0.5 * p.turn.z;
    let c = cos(half);
    let s = sin(half);
    return Rays(d, d * c + t_phi * s, d * c - t_phi * s, d * c + t_alpha * s, d * c - t_alpha * s);
}

// `pic`, linear light, with the cap blended over it in linear light,
// before the view's dim and f16: a patch's premultiplied texel `over` as
// pic · (1 − w · a) + w · rgb, a fill's ring light `over.rgb` as
// pic · (1 − w) + w · ring.
fn cap_blend(pic: vec3<f32>, hit: CapHit, over: vec4<f32>) -> vec3<f32> {
    if hit.mode == 2u {
        return pic * (1.0 - hit.w * over.a) + hit.w * over.rgb;
    }
    return pic * (1.0 - hit.w) + hit.w * over.rgb;
}

// An equirect frame's linear light at five rays, as fs_project samples a
// pixel (its footprint by central differences of the rays), black where
// the frame's cover leaves the centre out: the ring's light for
// fs_project_caps. An equirect whose cover leaves out the ring gives a
// black fill.
fn equirect_light(rays: Rays) -> vec3<f32> {
    let d = rays.d;
    let gx = uv_grad(d, rays.right - rays.left);
    let gy = uv_grad(d, rays.down - rays.up);
    let suv = uv_of(d);
    let uv = suv * src.uv_scale + src.uv_offset;
    let g = mat2x2<f32>(gx * src.uv_scale, gy * src.uv_scale);
    let cuv = uv * src.chroma_scale + src.chroma_offset;
    let gc = mat2x2<f32>(g[0] * src.chroma_scale, g[1] * src.chroma_scale);
    let y = sample_plane(plane0, uv, g, src.size0, src.levels.x);
    let c1 = sample_plane(plane1, cuv, gc, src.size1, src.levels.y);
    let c2 = sample_plane(plane2, cuv, gc, src.size1, src.levels.y);
    let s = vec4<f32>(y.r, c1.r, select(c2.r, c1.g, src.kind == 0u), 1.0);
    let rgb = clamp(vec3<f32>(dot(src.m0, s), dot(src.m1, s), dot(src.m2, s)), vec3<f32>(0.0), vec3<f32>(1.0));
    let lin = select(srgb_eotf(rgb), rgb, src.transfer == 1u);
    let inside = all(suv >= src.cover.xy) && all(suv <= src.cover.zw);
    return select(vec3<f32>(0.0), lin, inside);
}

// An equirect frame's slot with its media's caps: fs_project's picture,
// to the byte where no cap holds the pixel, and the caps drawn over its
// light in rig space (the view's rotation already in the ray) where one
// does, in the plain picture alone (DEBUG_MODE 0). The cap is drawn
// where the frame's cover leaves the pixel out too, over black; a
// fisheye view past θ = π is black whatever the cap.
@fragment
fn fs_project_caps(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let r = ray_at(frag.xy);
    let d = r.d;
    let rays = Rays(
        d,
        dir_at(frag.xy + vec2<f32>(0.5, 0.0)),
        dir_at(frag.xy - vec2<f32>(0.5, 0.0)),
        dir_at(frag.xy + vec2<f32>(0.0, 0.5)),
        dir_at(frag.xy - vec2<f32>(0.0, 0.5)),
    );
    // Central differences of the direction over the pixel: no derivative
    // builtins, so nothing depends on 2×2 quads, and the CPU reference
    // computes the same.
    let gx = uv_grad(d, rays.right - rays.left);
    let gy = uv_grad(d, rays.down - rays.up);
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
    let shown = r.theta <= PI + 1e-4;
    let covered = all(suv >= src.cover.xy) && all(suv <= src.cover.zw);
    if DEBUG_MODE == 0u {
        let hit = cap_hit(d);
        if hit.w > 0.0 {
            var over = vec4<f32>(0.0);
            if hit.mode == 2u {
                over = cap_patch(hit, rays);
            } else {
                over = vec4<f32>(equirect_light(ring_rays(hit)), 1.0);
            }
            let capped = cap_blend(select(vec3<f32>(0.0), lin, covered), hit, over);
            return round_f16(vec4<f32>(select(vec3<f32>(0.0), capped * dim_at(frag.xy), shown), 1.0));
        }
    }
    // A fisheye past θ = π would show the sphere twice.
    let inside = shown && covered;
    return round_f16(vec4<f32>(select(vec3<f32>(0.0), lin * dim_at(frag.xy), inside), 1.0));
}
