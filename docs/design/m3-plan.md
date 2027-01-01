# Spherecut M3 (Raw ingest and stitching): the implementation plan

*2026-11-01, before M3's code, at main fde9540 (0c0296b's code plus odin's A2 report). Written from
PLAN.md M3, docs/PROMPT.md (Stitching, Inputs, Testing and the performance targets),
docs/formats/insta360.md, gopro.md and dji.md, docs/SAMPLES.md (takes 14 to 17, drafted
2026-11-01 and committed with this plan), DECISIONS.md D1 to D59, the code as M2 and A2 left it,
and the M3 map (`understand.md` and its six reports, which read all 14 of Pat's X5 files at firmware
v1.1.22). Three drafts (risk first, value first, verification first) were scored by three judges.
This plan starts from the verification draft and takes in what the judges named from the other
two, with every error they found fixed. Where the judges disagreed, the choice and its evidence
are given where the choice is made; Appendix B lists them. Tags: **[F]** checked on the code or
the bytes, **[G]** a guess or proposal, **[C]** computed for this plan from Pat's V3 and V6
numbers (section 3.4). Section 0 holds the amendments, items 1 to 24. Items 1 and 2, the fresh
review and the check of its fixes, are folded into the sections below; items 3 on override the
sections they name, which keep their old text, marked [amendment N] where a reader would trip,
except the places each item says it changed in place; an amendment wins where the two differ.
File:line citations in sections 1 to 24 are at fde9540 (read them with `git show fde9540:<path>`,
or find the symbol); an amendment's are at its own date.*

## 0. Amendments (read first)

1. **The fresh review (2026-11-01)** raised 58 findings in five areas, and a skeptic upheld every
   one (one blocker, 26 major, 31 minor). The sections below are corrected to match, so they need
   no reading against this list; Appendix C gives each finding and where its fix went. The
   largest changes:
   - **The lock (9), the blocker.** All or none on top of per-stream upload and eviction froze
     the view whenever one lens lagged. The group now runs the cache and the upload from a base
     time both lenses hold, catches up together, keeps a floor of four live slots, reads track
     timing through the backend whatever the decoder, counts mixed pairs by content as well as by
     tag, and is tested for liveness. A short lens ends the pair instead of refusing the lock.
   - **What the seam can settle (6.2, 8.4 to 8.6).** Some conventions are exact twins under a
     common quarter turn, and free depth per sector absorbs a relative tilt. The fit reports what
     its information matrix determines and judges only that: clips 8 and 10 settle the binding,
     the V6 reading, the gross class (the turn axis, the roll offset and the Euler class up to
     twins) and the relative roll; the fine class waits for take 14, which now has a
     second heading and the tripod's height for a ground model.
   - **The error budget (3.2, 3.4).** The V6 readings move a seam pixel 12 to 33 px a lens, mostly
     along the seam, so clips 8 and 10 can rank them; V3 against V6 matters on both lenses; a late
     lens under a turn is a rigid rotation, not "rest".
   - **Controls that can fail (4.2, 8.5, 10.5).** Rung 1 gains a common-mode control against the
     ideal, its feather and margin controls move to views where they bite, its band check compares
     against the lenses alone, and the fit's recovery suite expects the redirect verdicts too.
   - **The lens and synth (6.1, 6.3, 7.1).** The inverse iterates to its residual, the mask stops
     at the frame's edges, synth composes the extrinsics with its own code, and the V6 readings are
     a generic space with no vendor names (4.1 rule 7).
   - **The LRV (15)** opens as a two-member lock group over its one stream, each half cropped by a
     `Columns` view, and follows D25 on path B.
   - **Render (10).** `StillRenderer`'s `render_from`, `render_blurred` and `render_yuv` take `SourceFrames` (one frame or a pair), and `render`, `render_imported` and `render_copied` stay one-frame wrappers; the gains live beside the tune
     in core; the rig uniform gets its own group-0 bind group and the caps sit in group 2.
   - **huginn never blocks a slice.** M3.1 merges on odin's numbers, K4 covers huginn's 8K30
     export, and huginn's rows read "pending huginn" until they come.
   - **The exposure analysis and Estimate distance** stand aside while the viewer plays, as D56 has
     the export do, and the analysis is costed as the full decode it is.
   - **M3 can close as "done pending samples"** without takes 14 and 15 (M3.12), and the old
     question 4 is gone.
2. **A check of those fixes (2026-11-01).** Five checkers, one per review area, and a critic of
   the whole plan's consistency re-read the fixed plan against the code; skeptics kept 50 of the
   55 issues they raised (five were duplicates or refuted), and those are fixed in place too. The
   largest: wherever depth is free per sector, the tilt is undetermined by rule, since σ measures
   noise and a wall's depth lands on the tilt (8.4); `MediaBackend::track_timing` has no default
   body, so no wrapper backend refuses every lock unseen (9); the seek, catch-up and fallback
   cases of the lock's group base are spelt out (9); the V6 readings are named only by 6.1's
   fields everywhere; take 14's note gives the tripod height and that nothing stood nearer than
   10 m (24, SAMPLES.md).
3. **What M3.0 settled (2026-11-01).** These override the sections they name, which are not
   rewritten.
   - **Order (22.1 to 22.3).** M3.0's unit (c) merged with the rest of M3.0 rather than as its
     own first PR, since M3.1 to M3.3 start after M3.0 anyway.
   - **P-TRK's tables (4.3, 9).** Pass on every field of all 7 masters: the container gives the
     lenses no offset, so R1 and R2 are not taken and `stss` stays in the lock's comparison.
     P-TRK's pixel half (`samples_lens_offset_is_zero`, M3.6) can still give the lock an offset.
     `TrackTiming` gains `first_shown`, the decode index of the first sample the edit list
     shows, and the lock's "`stts` and `stss` over the common prefix" lines the lenses up by it,
     both mismatches numbered from 0 there. `count` includes the frames an edit list hides, so
     `LensShort {frames}` comes from each decoder's `VideoStreamInfo::frame_count`, not from
     `count`. A fragmented MP4 (`moov/mvex` or a top-level `moof`) is `Mp4Error::Fragmented`,
     which M3.8's `FfmpegBackend::track_timing` answers as `Ok(None)` (the lock refused with
     `"timing"`).
   - **synth's types (7.1, 7.2, 5.5).** `print(cal: &CalibTruth, planted: &Planted) -> String`:
     the generation is the calibration's, whose terms are held once for both blocks
     (`StoredDist::V3 {k, p}` or `V6 {d}`), so a V3 and V6 mix can't be built. `print` writes
     tokens at the X5's precision (`docs/formats/insta360.md`, "Pat's X5 samples": ξ and t to 6
     decimals; focal, centre and angles to 3; the distortion terms to 8), and the cross parse
     gives each number back within half a unit in its last place. `compose(&CalibTruth,
     &Planted, front_track, sides: [u32; 2]) -> RigTruth` takes the two tracks' sides, as
     `Rig::build` does.
   - **The Euler labels (6.2).** synth's `TruthEuler` indexes `signs` by angle (yaw, pitch,
     roll), not by place in `order`, and adds `roll_offset` to the stored roll before the
     roll's sign; M3.3 writes sphere's `EulerConv` to the same reading. Still M3.3's to fix in
     its first commit: whether `TzSign::Negated` flips all of t_1 or only its z, and which value
     is the placeholder's identity with the −90° roll offset.
   - **The app until M3.11 (13.2).** An agent's project of a camera's raw file stays open in the
     raw view; its export is refused by probing the file (two or more lenses: "Stitched export
     arrives with M3.11"), whatever the viewer has opened. `crates/app/tests/agents.rs` writes
     its camera file as Matroska, so it moves to `mux_video_streams`' MP4 output once M3.1 has
     it, before M3.8's lock reads its timing.
4. **What M3.1, M3.2 and M3.3 settled (2026-11-01).** These override the sections they name, which
   are not rewritten.
   - **odin's K verdicts (4.3, 12; 22.1's M3.1 and M3.11b rows).** K1 is Redirect 2: beside the
     encode, the slower lens's median is 33.3 fps serial and 32.0 a thread a lens on Vulkan Video
     download and 18.5 and 14.2 on VA-API download, so M3.11b opens. Until it lands, section 12
     decodes a pair on Vulkan Video download where doctor says it decodes HEVC, else VA-API
     download, both decoders on one thread (D52's update). Alone, Vulkan Video's pair runs 78 to 79
     fps a lens, the pixel rate of one lens at 155, so the engine the encoder shares looks like the
     limit: M3.11b first measures path B's decode beside the encode, since its done-when (under 25
     ms a pair) may be out of reach on odin's engine. K3 passes on every path. K2's export half on
     odin (Vulkan Video download 47.3 fps serial and 45.4 a thread a lens, VA-API download 26.5 and
     29.2) and K4's row there (a redirect) are warnings for huginn, not its verdicts.
   - **K1's rule and the bench's readings (4.3).** K1's rule, which K2 and K4 share, needs the
     encode beside at 29.5 fps or more over the decode's timed window for a pass only; a miss counts
     whatever the encode took, alone included. Redirect 1's "wherever doctor says it decodes HEVC"
     is read from doctor inside the bench: a Vulkan Video path with no rows leaves the K undecided
     unless doctor says it can't decode the format or the device refused the clip, and a path that
     decoded and then goes missing fails the run. K3's "twice the one-lens run, plus 10 %" is 2.2 ×
     lens 0's growth, on clip 9 without the encode, with every channel kept full (10 frames alive a
     pair, 5 for lens 0 alone). K2's engine half is the mean over the lenses until the engine counts
     decodes per stream (M3.8 could add one to `StreamStatus`); `SPHERECUT_ZERO_COPY=1` is measured
     only where Auto picks VA-API.
   - **The perf pairs (3.1, 7.2).** The 59.94 pair is P only by its spec on every x265 (no temporal
     layers asked), so it lacks the X5's halved catch-up decode. 7.2's "checked on its output's NAL
     types" reads "recorded per x265 version": x265 3.5 (the cloud's) and 4.1 (odin's) alike give
     TSA_N only to reordered B-frames. The masters code 10 slices a picture at 8K and 5 at 5.7K and
     4K, WPP off, IDR_W_RADL without RADL pictures (an IDR every 60 frames at 8K30, 50 at 8K25, 120
     at 5.7K60 and 4K120), and TSA_N on every other picture at 5.7K60 and at 4K120. x265 3.5 refuses
     several slices without WPP and writes IDR_W_RADL only before RADL pictures, which need
     B-frames, so the pairs keep one slice, WPP on and IDR_N_LP: `perf_pairs`' doc says so, and
     hw-test's rows give each lens's NAL types, which perf.md sets beside the masters' (nothing
     reads the slices). A pair's stamp holds its spec, `synth::code::FORMAT`,
     `synth::media::NOISE_FORMAT` and the x265 version that the info SEI of a frame hw-test codes
     names. Lens k's noise seed is s + 2k. The pairs stand in for the X5 on hardware decode only: as
     hard on the engines, 1.8 to 3.1 times easier in software.
   - **The corner codes (7.1, 4.2).** `render_lens_coded` paints them only once `code::check_clear`
     holds the truth's circle clear of their blocks, so 7.1's "synth asserts … for every truth it
     renders" means every coded render; `render_lens` paints none. At 768² the X5-like truth's
     r(106°) is 393 to 399 px under C and the bound about 97 px, not 100. Grid's back-hemisphere
     frame code is not built; M3.4's scene (4.2) needs it or `synth::code`.
   - **The reader (5.1, 5.5; 22.1's M3.2 and M3.5 rows).** Limits: 256 index slots (`MAX_SLOTS`, one
     per id a slot's byte can name), not 64; 64 lens profiles of each kind in field 145
     (`MAX_PROFILES`); and `verify_companion(master, lrv, max)`, which fails with `CompanionError
     {side, error}` and whose `max` media sets to `MAX_EXPOSURE` (64 MiB, probe's limit for record
     4): a record over it, or empty in both files, pairs by name only, unread. The errors gain
     `IndexFooter` (the footer at EOF − 78 isn't an index's: no index, or damage), so
     `FooterMismatch` always names a record's slot; `TooSmall {Tail}` (a trailer too small for its
     index's footer and tail, or for the index too); `Io` naming the part it was reading; and
     `BadToken` worded apart for a packed word of another generation and of none. A wrong magic is
     `Ok(None)`, as for a plain MP4: `InsvFault::BadMagic`'s clear error is probe's `bad_trailer`
     warning on a file whose last box is `inst` without the magic. 5.5, M3.2's done-when and M3.5's
     `TruncatedTrailer` to `VarintOverflow` read so.
   - **Metadata (5.1).** No field holds a frame period; the period, length and frame count come from
     the tracks. Field 44 is the file's own `video_size` (3840² on an 8K master, 1664 × 832 on an
     LRV); field 25 is an f32 widened to an f64, compared by bits; field 93 = floor(n·1000·den/num)
     on a master and its LRV alike, with n a master track's frames + 1 and num/den the master's
     rate. `FrameSpan` holds field 98's items 1, 3, 4 and 5 (item 5 is n on a master, the LRV's own
     count on an LRV); item 2 is not kept.
   - **Probe, doctor and the hash (5.4, 11.1).** `Calibrations::hash`, which `CalibSnapshot.hash`
     follows, is core's `fnv1a64` over the working V1, V2, V3 and V6 strings in that order, each
     followed by a NUL, an absent one the NUL alone, as `{:016x}`; the originals don't count.
     `companion` is `{path, verified, why}`; `lenses` is `{tracks}` until M3.5 adds its `binding`,
     `evidence` and `screen_side` and the `geometry` block; doctor `--file` decodes on `frame
     --decoder auto`'s path (D39), not the viewer's (D34); matching them needs a Vulkan Video mode
     with a software fallback in `agent::still`. `RecordRef.slot` is where a record's index slot is
     in the file.
   - **synth's writer (7.2).** `TrailerLayout.index` is the index's start. `Records::x5_lrv(master,
     frames)` is the LRV "with the master's trailer" for M3.5's `write_insv`, which calls
     `append_trailer(mp4, out, records, fault)` after `Mp4Writer`; `Records::plant_original` makes
     the original string differ from the working one. `append_trailer` copies the whole MP4, so
     M3.10's multi-GB perf clips need an in-place form that plants the same faults.
   - **The lens model (3.1, 6.1, 6.3).** `limit_theta` on Pat's V3 and V6 is 120.000°, not 120.1°:
     the projection's own fold at acos(−1/ξ), where dr/dθ changes sign whatever the polynomial while
     its slope is positive. `unproject_within(px, limit)` takes a limit found once, since a lens
     whose fold the slope test can't rule out (every `KbLens`, ξ ≤ 1 with a negative term, and Pat's
     below ξ ≈ 1.96 on V3 or 1.98 on V6, which 8.7's ξ delta can reach) would otherwise scan on
     every call. A pass whose radial target lies past r(limit) takes the bracket's top rather than
     failing, so `None` means a residual not under 1e-12 after 20 passes, which a pixel past the
     limit always leaves.
   - **The rig (6.2, 3.2, 7.1).** Amendment 3's two points: `TzSign::Negated` negates all of t_1
     (Negated at q is AsStored at −q), and the placeholder `EulerConv` is axes (y, x, z), order yaw,
     pitch, roll, signs +, roll offset −90° (11.1's JSON). Under `Extrinsics::Fitted` the turn axis
     and tz sign aren't read. 3.2 gains an unknown: synth and sphere read the stored centre from
     pixel corners; counted from pixel centres, as OpenCV does, the slot's centre moves 0.5·s/src
     along each axis (0.36 px at 3840²), which M3.6's fit can test [amendment 7: it can't; row
     U15]. 7.1's `TruthModel::Kb` is
     `{base: KbBase, fx, fy, cx, cy, k: [f64; 5], p: [f64; 2], pe: [f64; 2], s: [f64; 4]}`, the
     terms after the base.
   - **Tests and budgets (4.2, 6.3, 19.6, 22.1's M3.3 row).** Rung 0's points must reach within 1°
     of each model's cap (the image circle or `limit_theta` − 1°, whichever is less), the pixels
     drawn per point within 5 % of the slot's share. The twins property runs a twentieth of
     `PROPTEST_CASES`, the edge scan a fortieth. The 30 s of 19.6 and 22.1's M3.3 row, for `rig.rs`,
     `unified.rs` and synth's `lens_against_sphere.rs` at 100k cases, is wall time on an idle 4-core
     box, in a debug build with sphere and synth at opt-level 3, not in release.
   - **What M3.4 and M3.7 add (4.2, 8.5, 10.3, 10.5).** Rung 1's "wrong V6 reading" control, 10.5's
     `dfish_seam_registration` and 8.5's hard neighbours need V6 terms, but `x5_like()` is V3 only:
     M3.4 builds an X5-like V6 calibration from Pat's V6 focal lengths and `PATS_V6_D` on
     `x5_like`'s centres and angles and reruns the cut-on-four-sides check for all 21 readings.
     Grid's 1.0 lines clip under 4.2's exposure control, so rung 1's step check drops samples that
     clip on either lens, or runs on `SeamLines` alone. 10.3's WGSL needs θ_frame and
     `band_texels_per_radian` per lens, the h shrink, the margin's LOD clamped at 0 and h ≤ 0 as a
     step (½ on the edge); its KB branch takes θ as atan2(|v.xy|, v.z), with no image on the back
     axis, nor from θ_d = 180° on a stereographic base. A rig mixing Mei and KB lenses renders on
     the CPU only; whether `Rig::build` or `validate` refuses one is open.
   - **Question 2 answered (24, 8.6, 8.8, 19.4; 22.1's M3.6 and M3.12 rows).** Pat said "Yes, for
     checks only" to both parts: (a) a Studio stitched export of take 14 (clip 12), compared against
     our stitch when the fit leaves a question open; (b) record 2's 1280 × 640 thumbnail, to check
     which way is up and forward. Neither is vendor code; neither is fitted to. 8.6's thumbnail
     check and M3.6's `samples_thumbnail_orientation` no longer wait on an answer, and M3.12
     compares clip 12, once Pat exports it, where the fit leaves a question open. Question 2 and
     22.1's M3.6 and M3.12 rows say so in place; 8.6, 8.8 and 19.4 are not rewritten.
5. **What M3.4 settled (2026-11-10).** These override the sections they name, which are not
   rewritten. D65, and D63's note of that date, hold the detail and the measurements.
   - **The weights where no feather weighs (6.2, 10.3, 11.2; 22.1's M3.6 row).** 6.2's feathered
     weights are both 0 wherever the seam's plane lies further past 90° on both lenses than h (the
     X5's baseline puts it 0.46° past at q = 0.5 m⁻¹ and 3.1° at 3.34) or one lens's mask ends short
     of the other's band, and normalised they left such covered directions black (3304 pixels of a
     512 × 256 equirect on Pat's V3 at 768² under a feather of 0 at q = 0.5 m⁻¹). `Rig::weights`
     now gives such a direction whole to the covering lens with the smaller θ on its own
     parallax-corrected ray, ½ each at equal θ, and is (0, 0) only where no mask covers; wherever a
     feather weighs, nothing changed. Where `feather_at` shrinks one lens's h and the θ meet inside
     the wider band, the switch falls on that band's end, not where the θ meet, and that is kept.
     So 10.3's "black where both are 0" is black only where no lens covers, and M3.7's WGSL copies
     the rule as built, comparing θ (cos θ_b will do), not θ − h, held to sphere's mirror-pair test
     of the tie. 11.2's bound h ≤ min(θ_max, θ_frame) − 90° now keeps only the blend smooth, needs
     no floor tied to q, and is negative for θ_max from 85° to 90°, which 11.2 allows: M3.9 floors
     it at 0 or starts θ_max at 90°. D63's note holds the rule until D64, which M3.5 starts, takes
     it over; D65 holds M3.4's half and M3.6 adds the fit's, as 22.1's M3.6 row says in place.
   - **What M3.7's shader matches (10.3 to 10.5, 13.2, 14; 22.1's M3.7 row).**
     `reference::render_rig` and `RigDebug`'s modes 4 to 7. Beyond 10.3: the mask's θ test is made
     in angle, or the cosine form guarded (bound ≥ 0), since from λ = 7.25 on Pat's V3 lens 0 at
     768² the bound is negative while the frame term still passes the axis, and the unguarded
     cosine covers up to 108 of 401 directions that the angle refuses (the mask test needs a case
     between λ = 7.26 and 7.57); λ is luma's footprint LOD (amendment 4 clamps it at 0 in the
     margin); a lens with no image for one of a pixel's five rays doesn't cover it; under `level0`
     a lens's taps are level 0's while its mask and weight stay at its footprint's LOD; the gains
     go on by calibration block in linear light, and the blend comes before f16. Modes 6 (the
     weights as (w0, 0, w1)) and 7 (|g0 lin0 − g1 lin1| × 8 where both cover, unclamped, so it
     passes 1: 1.20 on `reference_rig`'s 45° seam view of `SeamLines` at q = 0, which an 8-bit
     view clips) are the nearest f16 with no dim and no OETF; 4 and 5 are blocks 0 and 1, not
     tracks, and end as the stitch does, with the gain. `dfish_lod_heatmap` needs a rig's LOD map,
     which the reference lacks and M3.7 builds. The margin grows with λ, so an equirect coarser
     than about 2.5° a pixel has a gap at the seam that no lens covers (2.7 % of the X5-like rig's
     picture at 128 px wide, 26 % at 64, none from 160): M3.10's overview and small `look` tiles
     render at 160 px or more and scale down, or cap the margin. 22.1's M3.7 row names the weights
     rule, the θ test in angle and the strip output (below) in place.
   - **The prepared pair (8.4, 8.9, 10.4, 19.6).** `reference::LensPair::new(lenses)` holds a
     pair's two track pictures with their f64 mip chains and nothing of a rig; `render_rig_of` and
     `seam::strips_of` take it and a rig per call and give, bit for bit, what `render_rig` and
     `strips` give, and `seam::strip_coverage(rig, spec)` gives `Strip::valid` with nothing
     sampled. A pair costs 11 to 17 ms to make at 768² and about 0.5 s and 470 MB at 3840². Of a
     pair made, Tier 1's strips take 33 to 36 ms at 768² and 45 ms at 3840², Tier 2's 245 ms at
     3840², and `bin_shifts` with `signature` 32 ms (Tier 1) and 280 to 340 ms (Tier 2). So one
     candidate on one frame costs about 70 ms at 768² and 0.55 to 0.6 s at Tier 2 on 3840², on four
     free cores: 19.6's 15 s for the recovery holds at most about 200, while stage F as 8.4 writes
     it (V3 and 21 readings on ten frames) is 220 a class at every step, about 2 minutes a pass at
     Tier 2 against 8.9's "minutes". M3.6 therefore makes one pair per pair of frames, unwraps
     once per frame and class and moves between candidates and steps on predicted fields (below),
     or states the budget it needs; it decides against the machine's memory whether 8.4's ten
     frames are held at once (4.7 GB at 3840²), and minds that each call already deals its rows to
     `row_threads()` threads (at most 16). The calls refuse a rig whose blocks share a track,
     before any chain is built. The reference has no pair form of `render_blurred`: M3.5's `frame
     <insv>` and 10.4's no-GPU path make one `LensPair` per pair of frames and average
     `render_rig_of` over the views as `render_blurred` averages, never `render_rig` once per view
     or tile [amendment 8: M3.5's renders one view; the average waits for a caller with several].
     19.6's M3.6 line gives the cost in place.
   - **The prediction (8.3, 8.4, 8.6).** `predict_bins` and `predict_through`
     (`tests/common/predict.rs`) and `apart_deg` (private to `tests/instrument.rs`) are test code:
     they solve through synth's `lens::seen`, and synth is only a dev-dependency of render. M3.6's
     fit needs a candidate's field without images (stage J, the ranking by along fields, a gross
     field's size, the steps above), so it lifts `predict_through` (a rig, a spec and what each
     block's picture shows) into `render::seam` and feeds it from sphere alone; `Rig::unproject` is
     at q = 0, so a near candidate's field needs its depth. The tests keep `predict_bins` on synth's
     `seen` as the independent prediction (4.1 rule 2).
   - **A bin's three states (8.2 to 8.4, 8.6).** A `BinShift` is invalid (its shift NaN, never 0),
     valid without information, or valid with it (`BinShift::informed`). It has no information
     where its normalised patch's texture, each eigenvalue of its normal matrix per sample, is under
     `NOISE_FLOOR` (3) times its mismatch 1 − NCC (per direction: a horizon in a noisy sky informs
     across itself only), or where the patch less three samples at each edge doesn't clear the
     floor by itself (a sky bin beside texture). Such a bin keeps its shift, NCC, `contrast` and log
     gains and counts in `valid_bins`, `median_ncc` and `log_gain`, but is fitted to by nothing and
     places no neighbour. So 8.3's "a textureless bin is marked invalid, never zero" holds of the
     shift, not of `valid`, and 8.4 to 8.6's bins (8.6's usable take: 12 of 18 at each side) are
     bins with information (`Signature.informed_bins`). The floor is 2.6 times the most that noise
     alone reached; it and every other floor but 8.2's 0.95 and 0.01 and the log gain's 16
     samples, which nothing measured, were set on synthetic strips, and none has met footage.
   - **Reading bins and terms (8.2, 8.4, 8.6).** A sample under 0.01 stays in the shift and leaves
     the log ratio only, and a channel's log gain needs 16 samples. `BinShift` is in degrees at
     either tier, nothing converting Tier 2's to source pixels; it carries lens 0's strip onto lens
     1's (blocks, not tracks), across positive towards the front lens and along towards +φ, and
     `log_gain` is ln(lens 1 / lens 0). `info` is a 2 × 2 matrix, across and along, in degrees⁻² of
     the normalised patch, without its contrast or the noise's scale (at a fiftieth of the contrast,
     the same information and fifty times the error), and in those units a bin's own mismatch is 2
     (1 − `ncc`): M3.6 weights a bin by its information over its mismatch, not by 8.4's one common
     factor, and gates it on its own `ncc`, at a value no one has set or measured (a track showing
     another scene leaves 59 bins valid at NCC near 0; true models' medians are 0.988 to 0.990). A
     bin part sky and part texture (texture over a fifth of its columns) has 0.85 to 1.7 times a
     textured bin's information and measures up to three times worse, and neither floor takes it.
     `Signature` gains `term_se_deg` and `informed_bins`. A term is NaN only short of rank: in units
     of one bin's noise its standard error is 0.12 to 0.17 over the ring, 1.6 at most over two
     opposite sides of 12 bins and 47 for a0 over one 90° arc, so the decisiveness rule and 8.4's
     at-rest test read `term_se_deg` or the fit's covariance, never a bin count (half a ring's own
     scatter reaches the at-rest 0.02° at 2 % noise). `term_se_deg` is the bins' noise as the fit's
     leftovers show it: a bias the bins share (a texture that aliases) isn't in it, and it takes
     each bin's information at its word, which a part-sky bin or one of fainter texture than the
     rest has too much of. A shift past the ±3° search comes back valid at an alias. 8.2's
     per-sector q is M3.6's, not `signature`'s.
   - **Beside a depth step, and in the dark (8.2, 8.3).** A bin beside a step in the field reads
     across it through the smoothing, 0.16 px at a 0.9° step and up to 0.36 px at 1.5° (Tier 1),
     so 8.3's 0.05 px doesn't hold in the two bins either side of one (clip 8's wall). A bin keeps
     its own match against a neighbour's shift only where its search had an NCC at every shift; one
     that can't tell starts from the neighbour's, and three Lucas–Kanade steps cross about 3 strip
     px, so beside a step of 0.6° to 0.8° with its search cut short it arrives within 0.09 px and
     is discarded as unsettled (a bin is invalid when its last step moves it over 0.1 strip px, or
     when steps from a handed shift end 0.05 under its best NCC). The shift has no dark floor but a
     patch contrast of 0.2 %, while footage's dark samples are noise. M3.6 measures each on clips 8
     to 10, and allows more steps or adds a dark floor where they cost it bins.
   - **No NCC collapse (4.2, 8.2, 8.4, 8.6, 10.5).** No gross control brings the median NCC under
     0.5 on rung 1's scenes: with the turn left out the bins lock a checker period away at 0.97 (on
     `Grid`, which the seam checks don't measure, the half turn maps the graticule onto itself:
     0.998 in a probe), and equidistant lenses on Mei's pictures and KB read as equisolid give 0.97.
     NCC < 0.5 only implies gross; its control is a track showing another scene (0.085), and the
     gross controls are told by their predicted size (`apart_deg`: 90°, 5.1°, 18.2°), a
     misregistration of 11.5 to 16.2 px and failing the ideal. 10.5's `dfish_rect_seam_*` control
     (the turn left out, NCC < 0.5) can't fail on these scenes, so M3.7 holds it by its predicted
     size (90°), its misregistration (16.2 px) and its failing the ideal, not by the NCC, and keeps
     an NCC < 0.5 control only as a track showing another scene. M3.6's stage G and 8.6's gross rule
     don't read a high NCC on a texture that repeats inside the search as the right class.
   - **Parallax along the seam (3.3, 8.2, 8.4, 8.6, 10.5).** Depth also moves a seam point along
     the seam, by the centres' offset in the seam's plane times q, a first harmonic on c1/d1;
     "never along" holds only for centres on the lens axis. `x5_like` (Pat's V3 t_x, −4.46 mm) has
     4.30 mm: d1 at −0.134 of a0 at every depth; Pat's V6 has 0.64 mm, so at 1.5 m V3 and V6
     differ by about 0.14° along (0.164° against 0.024°). The signature can't tell this d1 from the
     centres' difference; only a candidate's predicted field can. So on clips 8 and 10, ranking V3,
     V6 and the readings by their along fields (8.2, Q5 of 8.6) predicts each candidate's along
     parallax from its own centres, and 8.4's sector q, then not linear in the across shifts alone,
     feeds the along prediction through the rig, or V3's parallax lands on the freed relative
     centre. On `x5_like`, 10.5's `dfish_stitch_distance` control (q = 0) lands on d1 as well (about
     0.16° beside its 1.20°), so M3.7 names both terms, as the matrix's depth rows do.
   - **3.4's table on the images (3.4, 8.2).** Rows with a figure at 768² hold within 15 % or 0.2 px
     (the slice's tolerance; a figure under 0.2 px is held signed to 0.05 px of one worked for it,
     `Budget::hold_small`), but for three. V3 against V6 gives an a0 of 0.03° to 0.04° a lens
     (−0.145 px measured for −0.137 worked on lens 0 at 768², about 0.7 px at 3840²), not 0.15°,
     which is fx alone. The binding reversed in Tier 1's rig is 13.9 px across (about 3.7°) and 9.1
     px along, since the swapped centres add 0.26° across per pixel of their difference (5.1 px on
     `x5_like`), so 8.2's "inside the ±3° search" fails: 28 of 72 bins lie past it, and on Pat's V6
     a1/b1 reaches 3.25° where the roll turns about T_1's axis. Both lenses' Euler yaws read wrong
     give 1.1° (4.19 px) on `x5_like`, a case the table lacks: its 0.3° to 0.6° is one lens's, which
     the images hold at 2.29 px. The 10 m row and 3.4's other two V6 readings, {D6D5 with
     extension, D9 Interleaved} and {D5D6, D7 ByAxis}, which the pair isn't rendered under, stay
     predictions.
   - **Rung 1 as built (4.2, 8.3, 8.8; amendment 4; 22.1's M3.4 row).** Five scenes (`SeamLines`
     and `Grid` near and far through `x5_like`, far `SeamLines` through `kb_like`). The seam checks
     and the matrix read `SeamLines`' three pairs alone (`Grid`'s strips are never measured); the
     exposure step runs on far `SeamLines` alone; no check reads a frame number, so rung 1 needed
     no frame code, against amendment 4's "needs it". Until `Grid`'s back-hemisphere code is built,
     8.8's "the round trip's frame codes read wrong if mirrored" rests on det +1 alone: the first
     slice whose pictures pass frame 0 (M3.5's 8-frame rung-3 file) builds it, or 8.8 drops the
     clause. "No channel 0.1 off the CPU reference" is rung 2's; the ideal is sampled 8² a pixel,
     as `Grid`'s floors move by up to 2.7 dB with it. 4.2's band control, lens 1 turned 0.13° about
     +Y, lowers the band's PSNR by 0.6 to 0.8 dB but leaves the stitch only 0.2 to 0.4 dB under the
     better lens, failing no 1 dB rule; it is held to lower the PSNR and to fail the
     misregistration (0.35 px). The band's control is lens 1 yawed 0.5° (4.0 to 5.5 dB under on the
     side seams, 2.0 to 2.5 dB on `SeamLines`' poles), and rolled 0.5° on `Grid`'s poles (6.2 to 8.5
     dB), where the yaw turns the graticule about its own pole. The band rule is relative, seeing
     an error one lens has and none both share (the near pairs at q = 0 pass it 8.3 to 8.9 dB
     worse), so M3.7's `dfish_rect_seam_*` doesn't lean on it for a shared error. 3 dB over the
     common-mode control holds on `Grid` (4.32 dB), seeing a slip from about 0.5°, and on
     `SeamLines` (2.92 dB) sees none and is recorded. 8.3's step 3 takes the images' largest term
     as right where it is another named term predicted within 0.03° of the prediction's largest,
     the ratio rule holding the pair; 10.5's `dfish_seam_registration` attributes by the same rule.
     The matrix holds the tracks swapped over the 44 bins whose whole patch the search holds, and
     attributes the three gross controls by their predicted size, not a term. With these, 22.1's
     M3.4 row is met.
   - **Units and the strip (4.2, 8.2, 8.3, 10.4, 10.5, 13.4).** 8.3's 0.05 px and the 0.1 px of 4.2
     and 10.5 are strip pixels, 3.81 a degree both ways; by 3.4's source scales (6.0 along) the
     matrix's largest row, 0.048 strip px, is 0.066 px. `StripSpec::TIER1` is 1372 × 61 and `TIER2`
     2880 × 128, a pixel's centre looking along `StripSpec::dir`. 13.4's 1440 × 128 is neither and
     has two scales: Measure seam (M3.13) takes a tier's size, or a spec gains a second scale. No
     view draws the strips' grid, and a strip is no crop of an equirect, so M3.7 adds an output
     whose pixels look along `StripSpec::dir`, with `valid` from `strip_coverage`, for 10.4's GPU
     strips. It holds what a `Strip` holds, each lens's linear light at unit gain with no dim and
     no OETF, in an f16 target (the CPU strips aren't rounded), since `bin_shifts` reads its 0.95,
     its 0.01 and its log gains in that domain. Modes 4 and 5 carry the gain, the dim, f16 and the
     OETF, so 10.4's "the instrument's strips have the GPU's shape", 10.5's
     `dfish_seam_registration` and Measure seam (13.4's "DEBUG 4 and 5") hold of the new output,
     and Measure seam's photometric step reads the log gains at unit gain, less the frame's gains.
   - **The weighted metrics (8.1).** `diff_stats_weighted`'s last parameter is `threshold`, in
     `diff_stats`' unit scale, and reads the weights as a mask. Each refuses an empty mask (a
     `Mismatch`, not ∞ dB), so a caller skips a view the band misses. `ssim_weighted` counts a
     window by its centre's weight, so a mask is eroded by 5 px where its edge must not count.
     `band_weights` is 1 only where a lens of the rig it is given covers, so a check takes the true
     rig's mask.
   - **`x5_like_v6` (7.1; amendment 4).** It cuts its circle on all four sides under 19 of the 21
     readings: under {(d6, d5), with or without its extension; prism at d9 by axis} track 0's circle
     ends 1.19 px and 0.25 px inside its bottom edge (reaching it only at 106.54° and 106.11°), a
     sliver of black about 6° past the 100° mask, and synth's test holds the two by name
     (`V6_UNCUT`). Rung 1's V6 pair is rendered under {D5D6 with extension, D9 by axis}.
   - **Time (19.6; 22.1's M3.5 row).** M3.4 takes about 13.6 s of its 15 s on four free cores in the
     debug build: the instrument binary 10.4 to 10.6 s of an 11 s share, `reference_rig` 1.7 s of
     2.0, `seam` 1.3 of 1.5. The instrument binary costs about 41 CPU-seconds (40.5 s on one core)
     and has no share left, nor has `seam` for another test of its size, so M3.6's recovery and
     M3.7's rung 2 run in binaries of their own and render their own pairs. A 768² pair rendered
     afresh through synth costs about 0.5 s in the debug build (0.6 s with three equirects), about
     half of it the lens's inverse, and its 512 × 256 equirect 54 ms once the pair is made ready.
     Rung 1's camera, pairs, far rig (q = 0, unit gains, the 512 × 256 equirect), `Scene`, `Masks`,
     ideals, attribution (`Plant`, `Lands`, `attribute_to`) and `apart_deg` are private to
     `tests/instrument.rs`, and `RenderCache::shared()` is one process's. M3.5's rung 3, whose
     render must equal rung 1's within its 3 s, runs through camera and `Still::open_pair`, which
     render's `tests/common` doesn't reach: M3.5 puts the fixtures where rung 3 and rung 2 both
     reach (a library such as synth or testkit, or render's `tests/common` if rung 3 lives in
     render's tests), and M3.7 reuses them. This supersedes D65's "M3.7 lifts them into
     `tests/common`", ARCHITECTURE's round-trip paragraph and `tests/instrument.rs`'s module doc,
     which M3.5 corrects when it moves the fixtures. 19.6's M3.4, M3.5 and M3.7 lines say so in
     place.
   - **Open, with who settles each (8.2, 8.4, 8.6, 10.3, 11.2).** M3.6's 8.5 suite (camera-like
     noise, libx265 at CRF 23) is the first coded noise the floors meet, which were set on white
     noise: it prints `informed_bins` and each term's `term_se_deg` there before relying on them.
     Clips 8 to 10, in M3.6, are where the floors, the interior's three samples and the three steps
     first meet footage (true texture under the floor and noise over it are both possible), where
     the per-bin NCC gate and a part-sky bin's weight are set, and where `fit-matrix` shows whether
     a scene that doesn't repeat inside the search makes a gross control collapse the NCC before
     stage G leans on it. The log gain's 16 samples are unmeasured: M3.6 or M3.15 measures them or
     adds a test. The feather's bound below θ_max = 90° is M3.9's; whether the shader refuses a
     `RigLens::side` that differs from its picture (the reference's "frame term defeated" control
     relies on its not refusing) and the coarse outputs' gap are M3.7's and M3.10's; whether the
     uncut readings' sliver reaches the strips is for the first slice that renders a truth under one
     (M3.6's `fit-matrix`, over all 21) to measure, or to change the truth so all 21 cut.
6. **What M3.8 settled (2026-11-11).** These override the sections they name, which are not
   rewritten. D67 and the new D77, with D25's, D31's, D34's and D40's notes of that date, hold the
   detail; where a line of D67 or D77 says otherwise, this item holds, and the bullets name those
   lines. odin's verification run at 04d15be (PR #34) is given in each line that waited for it.
   - **P-LOCK's scoring (4.3, 19.4).** 4.3 counted the frames due as wall seconds × the rate, held a
     locked pair's drops, which the engine counts once a pair, against the unlocked run's summed
     over both lenses, and counted as drops the frames a display slower than the clip passes over.
     PR #29's verdicts (4K120 Redirect at 49.74 % presented, 5.7K60 Redirect at 97.99 %, 8K30 Pass
     at 99.92 %, 8K25 Pass) were scored by those rules. As built, a real-time present owes a new
     frame when its clock ran into a later frame since the present before, short of the clip's end,
     and a loop's first present after its seek back owes the play's first frame: a present owes at
     most one, and none while the clock stands (the end, a loop's seek, landing and preroll). The
     share presented is the new frames (new pairs, locked) put up after the first second over the
     presents that owed one; a frame a present late still counts, and late presents are a row of
     their own. Frames passed over between two shown while the clock runs are `Counter::Skipped` up
     to the presents' cadence, ceil(median present interval / frame duration − 0.001) − 1 (1 for
     119.88 fps at 60 Hz, 0 at or below the present rate), and `Counter::Dropped` beyond it, for
     every player; both count once a pair locked and once a stream unlocked, so the share dropped a
     lens divides the unlocked count by its streams, and skips are recorded beside, not judged. At
     8K30, 5.7K60 and 4K120: Pass needs 0 unpaired, the lock held, no stall (a frame standing 5 s
     while its clock runs, in either pass), ≥ 99 % presented and drops a lens at most 1 point over
     the unlocked run's; Redirect (8 slots) when only those two numbers fall short; Kill when a pair
     shows apart, the lock comes undone or is refused, a pass stalls, or no present owed a frame. At
     8K25 on path B: Pass with 0 unpaired and the pacing rule, less its end clause, over the
     real-time pass up to its first loop; Kill when a pair shows apart, the lock comes undone or is
     refused, a pass stalls, the pass has no frame rate, or the pair trails by 5 s of frames or
     more; Redirect when the rule fails otherwise; off path B, no verdict. `bench_playback_x5_raw`
     fails on a stall or a Kill only; a Redirect is a note.
     `p_lock_scores_the_presents_that_owe_a_frame_and_drops_a_lens` holds the arithmetic: synthetic
     4K120 at 60 Hz and a 5.7K60 master looping every 3.17 s pass. Its controls fail: a pair held
     back at 1 present in 20 (4K120) or 40 (5.7K60) is Redirect on both clauses, under 99 %
     presented and over the drops bound, since the present after passes the held frame over; a pair
     standing still for each loop's last 4 frames is Redirect on the presented share alone; 1 drop
     in 40 (1.5 points a lens over the baseline, which the summed count let pass) is Redirect on the
     drops alone; a pass standing still while its clock runs is Kill. D67's line that its held-back
     controls fail "by the presented share alone" is stale. A hand estimate from PR #29's counts at
     9ab8091, not a verdict (nor is D67's "Pass, pending odin's rerun" for it): at 4K120 about 1133
     new pairs over at most 1140 owing presents, its 1124 and 1123 frames passed over a lens being
     the cadence's skips; 5.7K60's 24 missing presents fit, by the counts, the 4 standing presents
     of each of its 6 loop restarts, which owe nothing (not observed: `SPHERECUT_PLAYBACK_TIMELINE`
     writes the per-present rows that would show it). The cadence has a limit near whole multiples:
     60.000 fps at 59.94 Hz sits on the rounding line, and 120.000 fps at 59.94 Hz gets 2, so a real
     drop there can count as skipped (D67's "Revisit if"). The verdicts under these rules, odin at
     04d15be (PR #34), path B, 6 slots locked against 4 unlocked: every mode Pass, 0 unpaired (2920,
     1922, 2258 and 28280 unlocked) and 0 resyncs; 4K120 presented 100.09 % (100.35 % unlocked), 0
     dropped, its passed-over frames skipped (99.29 % against 98.94 %); 5.7K60 100.00 %; 8K25 by the
     pacing rule (`Paced {pairs: 70, handed_out: 70, trailed: 0}`), presented 99.78 %, 1 frame
     dropped in 20 s; 8K30 100.00 %. 21's risk 4 is closed on P-LOCK for odin; huginn's VA-API rows
     (4.3) are still to come.
   - **P-LOCK's baseline and memory (4.3, 9).** Each X5 mode plays unlocked and then locked as the
     app plays it (D25's path B where the device can be shared, else copied), both passes each, so
     where the device can be shared the baseline is path B, not the copy path. The locked run takes
     6 slots and the unlocked its default 4, which the verdict line gives; with them a locked loop
     restart prerolls 2 frames a lens against 1, a likely part of any gap at the restarts (the
     diagnosis's reading, not measured). A note beside every run's rows, locked or not, gives
     `MemAvailable` as each pass began (PR #29's odin had MemFree 0 and 35 GB available beside
     Firefox at 9 GB). 9's path B pool row is a lower bound, the distinct images of the frames shown
     (94.92 MiB a lens at 4K120 in PR #29), not the decoder's pool against 9's 707 MB.
   - **Catch-up when every member trails (9).** 9's `until`, "never past the newest frame that every
     other member holds", left a pair that trails the clock together a frame further behind every
     three ticks of `catchup.rs`, for good. As built, a member more than 2 frames behind the clock
     raises the group's `until`: while the other is within 2 frames of the clock, to the clock's
     time or the other member's newest frame in the cache, whichever is earlier; when every member
     trails by more than 2 frames, to the clock's time. Each member whose newest frame is before
     `until` catches up to it; it never goes down, and a seek or a step clears it. `catchup.rs`
     holds a pair trailing by a third of a frame a tick to at most 3 frames behind, as unlocked
     streams are; its control (`LockTest::old_until`) trails by 8 and more. The cost, the slide: at
     8K, where a catch-up decodes every frame it passes over, a pair below real time lands each
     catch-up about lag × cost / period behind where the clock was, so its freezes grow by the
     slowest lens's cost over the frame period at each one (3× for 9 ms frames on a 3 ms clock:
     freezes of about 8 to 19 frames, then 25 to 49, in the pacing test), as an unlocked lens's do,
     and 9's "behind the clock by its lag" doesn't hold. Whether to cap the all-trailing `until`
     (the clock less a window, or a fixed step) is Pat's call, on odin's 8K25 path-B row at 04d15be,
     the one X5 mode on odin that drops frames unlocked (path B decodes 78 to 79 frames a second a
     lens unthrottled, but its decode p95 of 35 to 49 ms straddles the 40 ms frame; unlocked it
     dropped 0 and 19 in `bench_playback_x5_raw` at 9ab8091 and 04d15be, and 2 to 40 in
     `bench_x5_8k30_zero_copy_vs_copy`): locked, it dropped 1 frame in 20 s (second 15, `pair_wait`
     90 ms at most) and presented 99.78 %, so no slide showed there, and the evidence recommends no
     cap. None is built until Pat answers [amendment 7: Pat, 2026-11-11: no cap for now]. A mode
     that shows a slide (M3.10's stitched `gui_smoke`,
     a slower part) goes to that decision; a cap is a playback change, and `Case::longest_freeze`
     then tightens back.
   - **A member that fails, seeks and the end (9).** 9's Fallback refused with `"open"` only while
     the group was pending and otherwise ended the pair at the failed member's last frame, so a
     locked member that failed before its first frame left the clock and the audio running over a
     blank view. The rule turns on whether the member has handed out a frame of the open. Before it
     (its open fails, or `DecodeFailed` after any fallback), the group is refused with
     `LockRefused {field: "open"}`, pending or locked; the group's `until` and the cache's group are
     let go under the same status lock, and the other lens plays on alone, unlocked. After it,
     pending or locked, the pair ends at the member's last frame through the end `check_end` reads
     (`DecodeFailed`, then `Ended` when the clock gets there), and a frame decoded past that end (a
     seek past damage) puts back what was there. A seek or a step at or past that end counts the
     failed member as landed on its last frame, so the pair lands there with the clock on it, as at
     a short lens. Landings that differ: a keyframe seek, or an exact seek whose landings both lie
     at or after its time, sends both lenses exactly to the later; a step, or an exact seek whose
     earlier landing lies before its time, to the earlier (a lens that ran out). The re-seek isn't
     counted in `Counter::Seeks`, and a locked pair's clock is set from the earliest landing. A
     worker idle after its end or a failure now takes a seek or a step the cache answers as a place
     to go on from, the end of its landing's run (its decoder sought there after a failure); one
     whose run reaches the last frame stays ended and says `StreamEnded` once. Before, play from the
     end froze at the end of the cached run, on one stream as on a pair (D34's note);
     `Player::old_idle_rule(true)` is the control. Open, reported and neither tested nor fixed: a
     locked member that fails a seek or a step before its end has no landing, so the pair from
     before the seek can stay up with the clock at the new time until play moves on. Playback fixes
     it, with a test and its control, before M3.10's or M3.11's checks rely on a landing after such
     a failure.
   - **The counters (9, 13.5; amendment 4's K2 line).** `pair_wait` is not "how far the pair shown
     trails the clock": at each present while the clock runs and the pair is locked, it is how far
     the clock's time that present is for (its latency ahead, without the A/V offset) is past the
     end of the pair on screen, member 0's frame's time plus its duration; 0 while the pair's
     interval holds it, never negative, nothing recorded paused or unlocked. PR #29's p50 of 15.11
     ms at 5.7K60 under the old definition was the phase of 59.94 fps against 60 Hz presents, not a
     wait. `unpaired_presents` is as 9 says, by time tags over every stream. `pair_resyncs` counts
     the backstop's seeks, never a waiter whose request has stopped; the perf counter is copied from
     the cache every 250 ms, so a check at a run's end reads `FrameCache::stats().resyncs`, which
     counts since the player's cache was made, so a check after a reopen takes the difference from
     the open. `PlayerSnapshot.lock` (`LockSnapshot`) gives `status` and `until`, and its `base` is
     always `None` (D67's snapshot line, which says it gives the group base, is stale): the group
     base is `CacheStats.base`. Skips and drops are above; `FramesShown` counts once a lens, so a
     locked pair's share dropped is `dropped` over `shown` / 2 + `dropped`, as the overlay and
     `gui_smoke` count it. The smoke document gains `frames.skipped`, `frames.unpaired`,
     `frames.pair_resyncs` and `lock {status, field}`. `StreamStatus.decoded` now counts each
     stream's decodes, as amendment 4's K2 note asked; K2's engine half still takes the mean over
     the lenses, and M3.17 may judge it a lens at a time.
   - **The open, the offset, slots and switches (9; 4.3's R1 and its pixel paragraph; item 3 above;
     22.3).** The open checks `"timing"` first, then time base, start, rate and size (rate and size
     from the opened decoders' `VideoStreamInfo`, not the tables), `stts` and `stss`; the names are
     `playback::lock::field`. Any container but an unfragmented MP4 or MOV answers `track_timing`
     with `Ok(None)` and is refused on `"timing"` (Matroska among them). `LockSpec.offset` is only
     the difference the tracks' first pts must have, else `"start"`; nothing else reads it, since
     each lens's clip time starts at its own first frame, so R1's "removed before the lock compares
     times" and "kept in the X5's `Known` entry" don't hold, and the raw view passes
     `LockSpec::default()`. An offset in the pictures at equal times can't be given: if M3.6's
     `samples_lens_offset_is_zero` finds k ≠ 0, the lock needs a per-lens origin shift, which waits
     for a design note. So item 3's "can still give the lock an offset" and 4.3's "otherwise the
     lock gains an offset, as R1" don't hold: such an offset goes into that origin shift, not
     `LockSpec.offset`, and M3.6's brief says so. A locked pair takes `MAX_SLOTS` (6) whatever
     `gpu_slots` says, from the lock until the next open or a close, an unlock included.
     `SLOT_FLOOR` is 2 live slots a member, checked when a slot dies, whatever open its frame was
     for, and again as the lenses lock: a ring whose slots died earlier is refused with `"slots"`
     there, and no `LensShort` is said. Dead slots stay dead for the player's life, and the app
     keeps one `Player`, so once fewer than 4 live slots are left every later locked open in the
     session is refused with `"slots"` at once; M3.10's notice says so, or M3.10 makes a fresh
     `Player` after such a refusal. The 8-slot redirect isn't built. Per-lens fallback is as 9 says,
     said once. Doc-hidden hooks for controls: `Player::fail_slot_allocations(n)` and
     `LockSpec.test` (`LockTest`: `no_group_base`, `old_base_in_seeks`, `no_later_landing`,
     `no_resync`, `no_floor`, `no_end_on_failure`, `old_until`, `no_failed_landing`, and
     `publish_delay`, which makes the upload thread wait before it publishes each frame of a locked
     pair). `pick_pair` returns `Option<[SlotView; 2]>`, from slots Ready or Shown at a time no
     later than the clock's, preferring of a member's two slots at one time the Shown, then the
     higher seq, then the lower slot. `PerStream` lives in
     `crates/playback/tests/common/per_stream.rs`, not `engine.rs`. `Lens::cost_at_open(open, cost)`
     there sets the frame cost of a file stream's nth decoder by the order of the opens; two members
     over one stream open on their own threads, so which member is slowed is a race, and a fallback
     reopen counts too. It doesn't yet give 22.3's per-member control, and no test uses it: M3.14
     keys the cost by player stream (for example, a cost per `VideoRequest` the worker tags) before
     it plants 15's slow member. `LockSpec` has no `columns` yet.
   - **The pacing rule and the Tier 1 gates (9's Tests).** `a_locked_pair_paces_to_its_slowest_lens`
     plays four cases: three on 9's 90-frame clip at a frame every 3 ms with a 64-frame cache (lens
     1 at 7.5 to 9 ms; both lenses at 4.5 and 9 ms; the first with the budget halved past the
     middle), and a fourth on a 60-frame clip at 6 ms with a 24-frame cache and lens 1 at 4.5 ms,
     within the clock. After 30 frames: the new pairs past the slowest lens's newest frame are at
     least 80 % of the frames it hands out, pooled over the four cases on 20 hand-outs or more
     (fewer is `Unjudged`, a failure; the fourth case gives most of them); the time presented trails
     that lens's newest frame, as the present before saw it and never past the clock's frame then,
     by at most 2 frames; play reaches the end; no freeze runs longer than max(ceil(slowest cost ×
     (lag + 1) / period), budget / 4) + 4 frames plus the frames its decoder waited for a CPU
     (schedstat); presents late (a pair not up within 4 ms plus the engine threads' CPU wait, at
     most 75 ms) number at most 1, or a quarter of the hand-outs; and `pair_resyncs` is 0 but in the
     halved case, which in practice never resyncs, so only `base.rs`'s budget cut to a quarter holds
     the backstop. Its controls fail: the group base and `until` off, a run a frame short of 20,
     every third pair passed over, freezes that double, catch-ups of five times the lag, and each
     slot published 4 ms late. The mixed test's locked plays must also follow their clock (it starts
     within 0.5 s; paused, the pair reaches the clock's frame with progress every 0.5 s), with two
     held-back controls. `gui_smoke`'s X5 raw view fails unless the pair locked with 0 unpaired and
     0 resyncs, its drops counted as pairs.
   - **The zero-copy pair check (9, 19.4).** odin's wrong frames (PR #29, #30 and #32) are not the
     lock's or path B's, and the zero-copy diagnosis's path B hypothesis is refuted.
     `zero_copy_pair_matches_copy` judges every slot of a copied and a kept pass, each twice,
     against a software decode of each lens (FFmpeg's own Vulkan decode of clip 9 equals software,
     PR #31), not against the copy, since copied frames were wrong too. In PR #32's three runs it
     found 141 wrong frames on every path (path B kept 118, path A kept 16, copied 7: 3.3 % of kept
     frames, 0.17 % of copied), all in a slot's R8 luma plane, never its Rg8 chroma, at x mod 8 in
     4..7 and y mod 4 in 2..3 of aligned 8×4 cells: 134 a 4×2 block, 3 the cell's right 4×4, 1 the
     whole cell and 3 two 4×2 blocks in distant cells, all on the signature; the cache right, on
     clip 9 alone; the unlocked, one-lens, read-while-quiet and pool-watched variants failed alike.
     Under `RADV_DEBUG=nodcc` two runs were clean, with a plain run failing 45 between them (PR
     #33): RADV's DCC, or something only `nodcc` changes, is necessary, and a RADV/GFX11 driver
     fault or erratum (RX 7600, Mesa 26.2.5) is the likeliest, neither write side nor read side
     known. D77's workaround makes a slot's R8 and Rg8 planes without `RENDER_ATTACHMENT` (Vulkan
     `TRANSFER_SRC`, `TRANSFER_DST` and `SAMPLED`), on a Mesa rule recalled, not read: RADV gives
     DCC only to images that can be colour attachments. Their mips come from a compute pass,
     `shaders/mips8.wgsl`, byte for byte the render passes' at every level. The check stays strict,
     byte for byte on every slot, path and variant, with no tolerance, retry, skip or list of frames
     let off; a kept pass with any frame refused or downloaded fails, and only one with no frame on
     the GPU skips; its report labels each wrong line on or off the GFX11 R8 signature. Stale, where
     they describe the check: D67's Tier 1 line ("the slot hashes"), its Tier 2h line ("hashed
     against the same decoder's copy", "or has one refused, skips") and D77's "against the copy
     path". Settled when three plain runs in a row pass and a `RADV_DEBUG=img` run shows no DCC on
     the slots' R8 3840² 6-level and RG8 1920² 5-level surfaces. Settled on odin at 04d15be (PR #34)
     by the plain runs, the `img` half met only vacuously (below): five runs (three plain, one under
     `RADV_DEBUG=img`, one in hw-test), 0 wrong frames on
     every path and variant, against 141 in PR #32's three runs and 45 in PR #33's plain one. RADV
     printed no DCC block for any image of the `img` run, so the print can't tell D77's slots from
     earlier ones (theirs carry flags 0x22410301, whose bit 22 is RADEON_SURF_DISABLE_DCC as recalled
     from Mesa's `ac_surface.h`, not read); the clean runs are the evidence. Both of D77's changes
     landed together, so which of them ended the fault isn't known. With D77 holding, zero copy
     stays D25's default on RADV/GFX11. If the check fails again, D77's "Revisit if" applies (the
     analysis's next runs: `RADV_DEBUG=nobinning`, the
     wrong bytes against the slot's previous occupant, a reproducer without the decoder under sync
     validation). D77 keeps two fallbacks it didn't build: `radv_disable_dcc_mips` or
     `RADV_DEBUG=nodcc` set at start-up, and a slot image of our own with
     `VK_EXT_image_compression_control` set to disabled (odin's vulkaninfo lists the extension).
     Without a fix that holds, zero copy shows wrong luma blocks in about 3.3 % of kept frames on
     RADV/GFX11, against 0.17 % copied, and whether it stays the default there is Pat's call. A
     slice may merge with that run red only under a written waiver in its PR and DECISIONS.md, linked
     to an issue with an owner and expiring at the next milestone, on all of: every wrong line on
     the signature; the signature reproduced without M3.8 (the pre-slice commit with the test
     backported, or that reproducer, not built); three clean full runs under `RADV_DEBUG=nodcc` or
     `radv_disable_dcc_mips` (PR #33 has two); and everything else green (the perf pair, the
     one-stream checks, path A's and path B's kept rates alike). The run stays red, named as a known
     external fault. Never waived: a chroma error, damage off the cells or in rows, a second read
     that differs, a wrong cache lookup, a resync, an unpaired or twice-shown frame, any failure on
     the perf pair, any failure in a run under `nodcc` or `radv_disable_dcc_mips`, a path B kept
     rate clearly above path A's, a changed signature, or a higher copy-pass rate. Filing D77's
     drafted Mesa report is Pat's call.
   - **A slot's 8-bit planes for later slices (10.1 to 10.4, 10.6, 13.2, 15, 18.1, 18.2; 22.1's M3.7
     row).** Nothing renders into a slot's R8 or Rg8 plane. The planes have no `RENDER_ATTACHMENT`,
     so wgpu is expected to refuse a render pass into one (checked by usage flags, not by a render
     pass). Level 0 is written only by copies (`write_texture` or the belt, path A's texture copy in
     `upload_imported`, path B's buffer copy in `upload_from_buffer`), and levels 1 on by
     `Uploader::record_mips`, which every path that fills level 0 calls. Every `GpuFrame` is made
     so, `StillRenderer`'s too. M3.7's stitch pass and its strips, M3.10's viewer and overview and
     M3.11's export only sample slots; a new writer of slot planes (M3.14's `Columns` and
     `Columns::buffer_planes`, M3.11b's `PlaneSource::Buffer` and `Imported`, any test that fills a
     slot on the GPU) keeps to copies or compute. Targets of their own may still be rendered to.
     Deep planes (R16F, Rg16F: P010 and other 10-bit sources) keep `RENDER_ATTACHMENT` and so DCC,
     and whether 10-bit content shows the fault is untested (PR #32's frames were all 8-bit), one of
     D77's revisit triggers. The MAX 2's 10-bit mode (gopro.md) and every DJI Osmo 360 pair (HEVC
     Main10 in every mode, dji.md) decode as P010, so M3.18's lock tests on a MAX 2 10-bit sample
     and M3.19's DJI pairs are the first 10-bit runs on these slots: where they play a pair zero
     copy on RADV/GFX11 they judge its slots by the pair check's rules, and the signature there is
     D77's revisit trigger. Each `Uploader` holds one mip scratch buffer a plane index, remade on a
     shape change: about 5.3 MB for a 3840² luma plane (its level 1 3.9 MB) and 2.6 MB for its
     chroma, every row padded to 256 bytes (D77's 4.9 MB and 3.7 MB are the unpadded sizes). M3.7's
     RADV goldens and `zero_copy_pair_frame_matches_the_copy` and M3.14's
     `zero_copy_lrv_matches_copy` run on these slots, and the two checks copy the pair check's rules
     (a software truth, strict, the signature's label). 10.6's 0.20 and 0.74 ms, and the expected
     cost behind P-SHADE's gate, were measured on slots RADV could compress: M3.7 takes its baseline
     from `bench_upload_5k7`'s project rows at 04d15be or later, and uncompressed sampling that
     costs real-time play is one of D77's revisit triggers. The compute mips' cost on the RX 7600 is
     read against the render-pass mips odin measured from 43abcda to 0663e05, before D77 (0.62 to
     0.63 ms for a 5.7K NV12 frame's mips; 1.00 to 1.01 ms for its ingest and mips by
     `write_texture` and 1.01 to 1.03 by the belt; 0.88 to 0.89 ms a frame for a 3840² pair's ingest
     and mips; D31's 1.01 ms for the mips alone was 918d031's one run and didn't recur); on lavapipe
     the compute pass was no slower (D77). The goldens on the RX 7600, the compute mips' cost, the
     project rows and the real-time rows on these slots, odin at 04d15be (PR #34): the goldens and
     yuv on the RX 7600 pass; the compute mips take 0.70 ms for a 5.7K NV12 frame, its ingest and
     mips 1.10 ms by `write_texture` and 1.11 by the belt, and a 3840² NV12 pair's ingest and mips
     0.95 ms a frame, 0.06 to 0.10 ms more than the render passes (P010's rows, which D77 didn't
     touch, came out about 4 % faster in the same run); the project rows, M3.7's baseline, 0.22 ms
     and 0.77 ms for 5.7K NV12 to 1920×1080 and 3840×2160 rectilinear, within the 0.19 to 0.22 and
     0.73 to 0.81 odin measured from 43abcda to 0663e05 on slots RADV could compress (10.6's 0.20
     and 0.74 among them); the real-time rows pass. `goldens_on_host_llvmpipe` hasn't run on odin
     since D77.
   - **Path A's acquire and path B's hand-over (4.3's K2; m1-5b.md).** The path A mismatch K2 cites
     (one in about a dozen runs on odin [amendment 7: two in 22, both in full-suite runs]; "19 of
     2764800 values differ", D77) is probably the slot fault above. About 30 runs of
     `zero_copy_matches_copy_path` on odin with D77 in would tell [amendment 7: not alone, since no
     run alone has failed]
     whether it is (optional; one has run with D77 in, passing in hw-test at 04d15be, which at about one
     failure in a dozen can't tell). K2's path A rule stays as 4.3 writes it, on huginn,
     whose Radeon 8060S is RDNA 3.5 under the same Mesa 26.2.5 RADV, so huginn's
     `zero_copy_matches_copy_path` run, and any pair check M3.17's huginn prompt runs, also test
     D77's slots on a second GFX11-class part, which D77 lists as untested. Each DMA-BUF import is
     now acquired from `VK_QUEUE_FAMILY_FOREIGN_EXT` into wgpu's family, `GENERAL` to `GENERAL` (the
     layout wgpu tracks), on the devices `vkshare` opens, which enable `VK_EXT_queue_family_foreign`
     where listed; a device wgpu opened itself (`Gpu::headless`, `for_window`, which path A alone
     uses) acquires from `VK_QUEUE_FAMILY_EXTERNAL`, since asking for the extension there needs a
     hook in `gpu.rs` [amendment 7: every device but path B's now opens through
     `vkshare::open_plain`, path B's still through `open_shared`, and each acquires from the foreign
     family where the driver lists it]. No validation layer has run the barrier (VUID 01197 wants
     `UNDEFINED` or the
     current layout); one path A run on odin under the Khronos layer settles it. Path B refuses a
     frame `VkPicture::with_locked` can't lock (it now returns `bool`), enables
     `VK_KHR_video_maintenance1` only with its feature chained, hands FFmpeg the device's real
     feature chain (`VkDeviceHandles::device_features`, checked against wgpu's, else empty), and
     names the Copier's real source stage and access in its barrier. When another submit takes the
     Copier's staged wait, the upload's order rests on RADV honouring wgpu-hal's chained semaphores,
     recalled, not read. M3.11b's path A and path B decodes on the export's device inherit all of
     this.
   - **The lock's budget and the slices to come (19.6; 22.1's M3.7, M3.10, M3.11, M3.14, M3.18 and
     M3.21 rows; 23).** The lock's 32 tests in `crates/playback/tests/lock` take 5.3 to 5.9 s alone
     and 6.7 to 7.4 s beside four busy loops (5.5 s alone after D77's compute mips; none measured
     under load since), against 19.6's 10 s, and `pick_pair`'s property 0.57 s at 100 000 cases;
     D77's mip test adds 3.3 to 4.5 s to render's `tests/upload.rs`. M3.10 gives `LockRefused` (by
     its field) and `LensShort` the notices the app now passes over, and its stitched `gui_smoke`
     run takes the raw view's pair gates and counts drops as pairs. It waited for P-LOCK's verdict
     under these rules and D77 on odin, both now in (every mode Pass, D77 holding), and still waits
     for Pat's answer on the cap above [amendment 7: answered, no cap; it no longer waits] (odin's
     8K25 path-B row showed no slide); a Kill in huginn's
     VA-API rows would still mean 4.3's design note on the upload
     schedule first. M3.11's export ends where the player ends a pair: at the earlier of the lenses'
     ends (each lens's last frame's time plus its duration, the container's duration until decoding
     reaches it), `VideoStreamInfo::frame_count`'s difference serving only `LensShort`, which is
     said only when both counts are known; the player also ends a pair at the last frame of a lens
     that can't decode on, which the export must match or refuse by name; its lag test can't reach
     `PerStream`, and `SyntheticBackend` can't hold one lens back. M3.14 adds `LockSpec.columns` and
     is the first to open two members over one stream, which no test does yet. M3.18's `.360` tracks
     lock only if their MP4 tables pass the open's checks; no GoPro file has been tried (there are
     no samples), and any lock run it makes is scored as above. 19.4's M3.8 row, 19.6's lock line,
     22.1's M3.7, M3.10, M3.14 and M3.21 rows and section 23's D67 row say so in place, and section
     23 gains D77's row.

7. **What the review-fix slice settled (2026-11-12).** These override the sections they name, which
   are not rewritten. The project review of 2026-11-11 (F001 to F143), the slice's dated notes in
   DECISIONS (on D1, D15, D25, D31, D34, D37, D47, D52 and D63 among others) and the new D78 hold
   the detail; where one of them says otherwise, this item holds. Results of odin's run at 0b3ab9b
   are in: the full hw-test (`hw-reports/odin-0b3ab9b4d0.md`) and two GUI reruns
   (`hw-reports/odin-0b3ab9b-behind-2.md`, `hw-reports/odin-0b3ab9b-125.md`). Tier 1 passed, and so
   did Tier 2 but for one skip (no clip 12) and `gui_decode_behind`'s run 1. That run, VA-API copied
   on the noisy 5.7K 10-bit clip, presented 74 to 78 % of the UI frames at a UI p99 of
   92.7 to 122.3 ms in all three samples. Run 0 passed and the control failed as it must. A short
   slice traces the stall on odin and fixes it before huginn's run, beside M3.5 (PROGRESS's Known
   issues; the working default until Pat answers). Compat at 0b3ab9b passed (Tier 1 on 8.1.3; on
   9.0.2, run by hand, every test of the FFmpeg read-back below passed, and its 21 failures are
   PROGRESS's Known issues on FFmpeg 9.0.2).
   - **Path A's mismatch (4.3's K2; amendment 6's path A bullet).** `zero_copy_matches_copy_path`
     has run 22 times on odin up to 04d15be, not about a dozen, and mismatched twice, not once: at
     0d491ae (`hw-reports/odin-0d491ae.md:141-142`) and 0663e05
     (`hw-reports/odin-0663e057fe.md:160-161`: 19 of 2,764,800 values, by 0.0863 at most), both on
     `VID_20261022_165613_00_007.insv` frame 26, view 0, at the first render after the import, in 2
     of its 3 full hw-test runs; its 19 runs alone or in short `--only` lists all passed. Both came
     before D77, whose slot fault stays the probable cause. Since a run alone has never failed,
     amendment 6's 30 runs alone (odin's soak at 0b3ab9b: 30 of 30 passed,
     `hw-reports/odin-0b3ab9b-zc/`, and that run's full hw-test, the first full-suite run since D77,
     passed it too, `hw-reports/odin-0b3ab9b4d0.md:133`) can't clear path A by themselves: the
     full-suite runs count beside them, and any mismatch goes into perf.md and a dated D77 note with
     the stage the test now names (the take, the slot, against D77's signature, or the render). K2's
     path A rule stays as 4.3 writes it, on huginn; whether path A's default there needs more
     (huginn's full hw-test clean, several runs, no path A mismatch on odin since D77) is Pat's
     call.
   - **Path A's acquire on every device (amendment 6's path A bullet; m1-5b.md).** Every Vulkan
     device Spherecut opens but path B's shared one (`Gpu::headless`, `for_window` and the export's
     among them) is now made through `vkshare::open_plain` (wgpu's own checks, then wgpu-hal with
     `VK_EXT_queue_family_foreign` added where the driver lists it); path B's (`headless_shared`,
     `for_window_shared`) is still `vkshare::open_shared`'s, which already enabled the extension. So
     an import is acquired from `VK_QUEUE_FAMILY_FOREIGN_EXT` on every device whose driver lists
     the extension, and from `VK_QUEUE_FAMILY_EXTERNAL` only where it doesn't (D25's and D31's
     notes). Amendment 6's "a device wgpu opened itself ... acquires from
     `VK_QUEUE_FAMILY_EXTERNAL`" and its hook in `gpu.rs` no longer hold; no validation layer has
     run the barrier yet. The Copier's failures are told apart (`copy_err`: a timeout or a lost
     device is `Device`, no memory `OutOfMemory`, the rest `Import`), only a slot's own lack of
     memory kills it (`fallback_for`, D34's note), and a copy not seen done is never pooled.
     M3.11b's decodes on the export's device inherit all of this.
   - **Exports read by FFmpeg (12; 19.4's M3.11 row).** Before it is kept, every export is read back
     by FFmpeg's own demuxer as well as by our parser: `export::check` gains `ffmpeg_sphere`,
     `ffmpeg_ambix` (ambiX audio only) and `ffmpeg_log` (FFmpeg's complaints about `sv3d`, `st3d` or
     `SA3D`), each failing closed. `sv3d` is read in `mov_read_sv3d`'s order and versions (D15's
     note), and `SA3D` must be what FFmpeg 6.1's reader takes: version 0, no head-locked stereo,
     first-order ambiX and the identity channel map (D52's note). M3.11's pair exports go through
     the same checks. They pass on FFmpeg 6.1 in the cloud's check; Tier 1 on 8.1.3 (compat) and on
     9.0.2 (by hand) passed them at 0b3ab9b, and odin's VA-API exports (`export_360_8k_vaapi`, which
     now also records its frames a second and bitrate) passed them on FFmpeg 8.1.3 at 0b3ab9b, the
     8K export at 10.16 fps and 35.30 Mb/s through av1_vaapi
     (`hw-reports/odin-0b3ab9b4d0.md:104-105` and `:252-253`). Whether `ffmpeg_log` should only warn
     is Pat's question.
   - **The binding's tilt (3.2's U2, 3.4's binding row, 8.2; F024).** 3.2 and 3.4 bound the reversed
     binding's tilt at 2.3° and 8.2 at 2.4°, "inside the ±3° search"; amendment 5 measured a1/b1 of
     3.25° on Pat's V6 and about 3.7° in Tier 1's rig, with 28 of 72 bins past the search. M3.6
     sizes any window from those figures with a margin, or tells the binding by its predicted field
     (stage G), never by bins inside the search alone.
   - **U13 to U16 (3.2, 6.2; amendment 4's rig bullet; F134 to F136, and F142's readout point, the
     one part of it upheld).** 3.2's table gains four rows in place. U13: reading D, field 27's
     window offset (0, 0 on the X5) taken literally, puts every stored centre 23.1 to 23.4 px at
     3840² (about 32.5 canvas px) from A, B and C on both lenses alike, about 1.2° of apparent
     relative tilt; D is in neither sphere's nor synth's canvas maps (insta360.md 4.4 gives the
     evidence against it). M3.6 settles it: the image circle's centre, fitted to the black corner
     arcs in frame 0 of clip 8 or 10 for both lenses, against A to D's principal points (D's sits
     23 px from the rest). A map D in sphere and synth, and field 27's offset in `Calibration` and
     in 11.1's `CalibSnapshot` (whose `window` holds the window's size, not its offset), wait on
     that result. U14: V3's tangential pair order, p1 p2 in synth and sphere alike and never varied;
     swapped, it moves a pixel at 90° by 6.35 px on lens 0 and 10.2 px on lens 1 (3840², C), mostly
     across the seam but 2.12 and 3.40 px along it, above the 0.3 px by which 8.6 decides V3 or V6.
     As D63's note says, if take 14 scores V3 within a few pixels of V6, M3.12 scores both orders,
     through a two-value V3 pair order like V6's. U15: amendment 4's pixel-corner reading of the
     stored centre, which "M3.6's fit can test" wrongly: half a canvas pixel on both centres (0.36
     px at 3840²) is a relative tilt of about 0.019° about each axis, under stage J's 0.05°, so the
     fit can't see it; it is accepted below the floor, unless U13's circle check reaches a third of
     a pixel. U16: which way the X5 reads out its rolling shutter, which no document says; synth
     reads down track rows (`RigTruth.readout_s`, `exposed_at`), and only `fit-matrix`'s late-lens
     truth depends on it.
   - **7.2's strings (7.2; F141).** "Printed under the planted convention from the format notes'
     numbers (§4.2) scaled to the lens size" is wrong: `synth::insv::print` writes the stored canvas
     numbers, byte-identical to Pat's whatever is planted, as the X5 writes the same strings in
     every master, LRV and mode (3.1); only `synth::lens::compose` scales a block to a track. M3.5's
     `write_insv` prints through `print` unchanged.
   - **What schema 2 writes before the fit settles it (6.2, 11.1; 22.2; F021, U13).** M3.9 builds
     schema 2 beside M3.6, not after it, and schema 2 writes `Geometry`'s `tz: TzSign`, which M3.6
     replaces by a translation convention (F021), and `CalibSnapshot`, which may need field 27's
     offset (U13). M3.9 settles both types with M3.6 before schema 2's shape is fixed, and whichever
     of the two merges second carries the change, so that no merged schema 2 needs a migration for
     it.
   - **M3.4's done-when (4.2; 22.1's M3.4 row; 21's risk 2; F003).** It was met as amendment 5 sets
     out, after measuring and without an outside sign-off: `SeamLines`' common-mode margin (2.92 dB)
     is recorded, not gated; the band control is a 0.5° yaw, not 4.2's 0.13° turn; 0.05 px holds in
     strip pixels. The common-mode check, the only one that sees a slip common to both lenses,
     resolves about 0.5° on `Grid` with 0.04 dB to spare (2.962 dB against the 3 dB rule) and
     nothing on `SeamLines`, against 4.2's 1-D figure of about 6 dB for 0.5°. M3.21's review
     re-judges the thresholds amendment 5 relaxed.
   - **The 4K30 figures (19.5; 21's risk 5; F097).** 19.5's "32.5 fps from 5.7K equirect" is
     6993987's; H.264 at High ran at 33.96 fps at 0663e05 and 33.92 at 5316176 (perf.md's M2 export
     runs), still decode-bound. Risk 5's odin decode figures (22 to 31 fps a lens on VA-API
     download, 58 to 61 on Vulkan Video) predate K1: beside the encode, the 8K30 pair's slower lens
     decodes at 33.2 to 33.3 fps serial and 32.0 a thread a lens on Vulkan Video download, 18.5 and
     14.2 on VA-API download and 13.6 and 13.7 to 13.8 in software (perf.md's K1 table and its
     eleventh run, which amendment 4 quotes).
   - **The project format (11; 21; 24; F006).** JSON (D47) is the working choice, not yet Pat's.
     Schema 2, its migration and the three ops build on it, and another format would reach
     `folder.rs`'s lock and history files, the undo budget and the CLI's documented errors, not only
     `core::project::file`. Risk 15 records it; M3.9 checks D47's Open card before it starts and
     asks Pat if it is still open.
   - **The agents' list budget (14; F007).** `tools/list` is 12,245 of its 12,288 bytes, A1's five
     tools 7,109 of 7,168 and `render`'s entry 947 of its 950 in `tools::BUDGETS`, at d39014b and
     unchanged at 0b3ab9b. Every slice that changes a tool's description or schema (M3.7's and
     M3.13's `look`, M3.9's `project` and `edit`, M3.11's `render`) states its bytes against these
     budgets, and asks Pat before it grows one (the 12 KiB is Pat's number, a2-plan).
   - **Track A's standing checks (22.1's M3.21 row; F015).** PLAN asks every milestone review to
     recheck the supported MCP revisions (`PLAN.md:380-386`) and the window's actions that aren't
     edits against `docs/agents.md` (`PLAN.md:584-587`); M2's review recorded neither. M3.21's
     review runs both, with M3's Stitch pane, seam drag and Measure seam among the actions.
   - **Clip 12 and take 16 (19.5; 24's question 2; 22.1's M3.17 row).** SAMPLES.md asks Pat for a
     second Studio export under clip 12: take 16 as stitched equirect at 5760×2880 and 29.97 fps,
     the file PLAN's M1 real-time row plays, since the playback bench judges only files at or under
     5.7K30 and take 14's export alone can't close that row. It is played, never compared or fitted
     to. Question 2's agreement covered take 14's export; whether Pat makes this one is asked with
     this slice. If it comes, M3.17 runs M1's row on it beside take 16's raw rows. Which decoder the
     row names (VA-API, or the app's default path per D42) is Pat's call (F005); M3.17 records both.
   - **The all-trailing `until` (9; amendment 6's catch-up and budget bullets; 22.1's M3.10 row).**
     Pat answered on 2026-11-11: no cap for now. The group's `until` stays uncapped when every
     member trails, as amendment 6 describes, and M3.10 no longer waits on the answer. A mode that
     shows the slide (M3.10's stitched `gui_smoke`, a slower part) goes back to Pat with its
     numbers; a cap is a playback change, and `Case::longest_freeze` then tightens back.
   - **The check and CI (4.1 rule 6; 19.6; D1; D37; D78).** `cargo xtask check` now also runs
     rustdoc on every crate under `-D warnings` and the MSRV build (Rust 1.95, D1), each with
     must_fail controls, beside clippy's and cargo-deny's network-ban controls and new doc tests
     (every environment variable documented, DECISIONS' index whole, every crate in ARCHITECTURE's
     map); at 0b3ab9b it took 694 s warm on the cloud's 4 cores. 19.6's "M3 adds at most about 135
     s" counts M3's suites, not these gates. `.github/workflows/check.yml` runs the check and the
     compat builds on GitHub's runner, by hand only until Pat turns on its push trigger (D78); 4.1
     rule 6, run by the building agent, stays the gate, and nothing waits on a CI run.
   - **Changed in place.** The header's paragraph on section 0 and line citations (F106, F082);
     amendment 4's U15 sentence; amendment 6's path A count, its 30 runs, its acquire sentence and
     its two waits on the cap; 3.2's U2 and U5 and new rows U13 to U16; 3.4's binding row; 4.3's K2
     count; 5.1's slot limit (amendment 4); 6.1's pass count (D63) and 6.1's and 6.3's continuous
     weights (amendment 5); 6.2's `tz` field and seam width (F021, F025); 7.2's strings; 8.2's
     tilt; 8.6's Q4 sentence and tz row (F017, F021); 11.1's `CalibSnapshot` (U13); section 14's
     list budget; 19.5's 4K30 cell; 19.6's "in release" (amendment 4); risks 1, 2 and 5 and a new
     risk 15; 22.1's M3.0 row and 22.2's and 22.3's day-one lines (amendment 3); 22.1's M3.4, M3.6,
     M3.9, M3.10 and M3.21 rows, and the slice name of each row that receives a finding below;
     section 23's D78 row; 24's question 3 (0.902°).
   - **Handed on by the review-fix slice.** Each receiving row in 22.1 names its findings; the
     review's text and the receiving slices' briefs hold the detail.
     - F038 (M3.5 and M3.9): make `Unified::limit_theta` total when its scan has no steps (ξ ≤ −1
       with a negative radial term underflows `steps - 1`) and have `Rig::build` refuse
       ξ + `xi_delta` ≤ −1 as `NotPositive`, tested at ξ = −1 and −2 on Pat's terms with a ξ just
       above as the control; M3.9's `validate` (11.2) refuses the same sum for each lens and
       proposes a range for `xi_delta` beside the tune's others.
     - F137 (M3.5): with its copy-or-move decision, hold Pat's four strings in one place (a testkit
       constant such as `testkit::pats`), build the truths and calibrations by parsing them, give
       each of the ten files that copy them a drift test, and move the boundary code into one
       dev-only crate that depends on synth and sphere, so that rung 3 needs no fourth copy.
     - F141 (M3.5): `write_insv` prints Pat's strings through `synth::insv::print` unchanged, as
       the 7.2 bullet above says.
     - F017 (M3.6): with tz held `AsStored`, rank map A against C on clip 8 by whether the sector
       q's are physical and fit the stated 1.5 m and 3 to 5 m depths (A against C moves q by about
       1.21 m⁻¹); `fit-clip8.md` gives q under both and flags the scale as suspect if, under C, the
       farthest sector's q is above about 1 m⁻¹ or any q is below 0; no tie-break from the
       thumbnail unless Pat agrees to that use (amendment 4 covers up and forward only); risk 1's
       "clip 8 can't tell the scale" holds only without a depth prior; take 14 confirms.
     - F019 (M3.6): give condition 1 a parallax allowance per clip, from the residual one q per 15°
       sector leaves at each clip's stated depths, and add a `fit-matrix` truth with a 1.5 m wall
       and 3 to 5 m clutter, with a must_fail case where the wrong class passes.
     - F020 (M3.6): cost `fit-matrix` from stage G's and F's measured times (24 or more fits; 8.5's
       15 minutes is below its parts), share stage G across truths of one geometry, and name the
       subset 4.1 rule 6 runs.
     - F021 (M3.6, with M3.9): replace `TzSign` by a translation convention {as stored, camera
       centre −Rᵀt}, keep the negated t only as a must_fail control, and add a truth with V3's tx
       of −4.46 mm; schema 2 takes the new type (the schema 2 bullet above).
     - F026 (M3.6): own 8.8's "the text on clip 8's wall must read left to right" as a done-when on
       clip 8's still, with a synthetic truth mirrored on both lenses that a handedness check, not
       the seam, catches.
     - F029 (M3.6): `fit-clip10.md` lists clip 10's stretches at rest after a turn, or says there
       are none.
     - F041 (M3.6, with M3.9): U13's circle check first; only if it points at D, add a map D to
       sphere and synth (swept by `rig_build_agrees_with_synth_compose`), rank it with A to C on
       clips 8 to 10, and carry field 27's offset through camera's `to_calibration` into
       `Calibration`, and into `CalibSnapshot` from M3.9 on; otherwise insta360.md 4.4 records why
       D is left out.
     - F060 (M3.6): `cargo xtask props` runs the property tests of the touched crates and their
       reverse dependencies at 100,000 cases, and 4.1 rule 6 reads so.
     - F067 (M3.6): `bench_render_lens_x5_like_pair` calls `require_hw_run`, and sphere's twins and
       edge-scan properties (`tests/rig.rs`'s `run_cases`) and render's `tests/seam.rs` proptest
       block keep proptest's failure files.
     - F138 (M3.6): a sphere test parses Pat's V1, V3 and V6 and holds V3's and V6's r(100°) to V1's
       radius within about 0.1 %, and V3 to V6 within 1.1 px over 60° to 100°, with controls.
     - F139 (M3.6): no pixel inside the circle at θ_max − 0.1° that synth's inverse refuses, for any
       model, with a refusing-ring control.
     - F143 (M3.6): `round_trip` counts refusals apart, so its "another reading's inverse" and "no
       Newton" controls fail for the reason they name.
     - F025 (M3.7 and M3.10): the band where both lenses weigh is 2(h − δ), δ = atan(q·b/2) (4.0° of
       a 10° band at q = 3.34): M3.7 blends on the parallax-corrected seam or widens h by δ, in
       `Rig::weights` and the reference as in `fs_rig`, with a width test at q = 3.34; M3.10's pane
       shows the width M3.7's weights give at the current q.
     - F039 (M3.7): first step: a NaN pixel counts as an infinite difference in `diff_stats`,
       `diff_stats_weighted`, goldens.rs's `max_diff` and emulation check, and the frame and look
       folds.
     - F055 (M3.7): the check and hw-test refuse `SPHERECUT_UPDATE_GOLDENS` and
       `SPHERECUT_BLESS_PROJECT`, under one `testkit::bless` rule that reads unset, empty and "0" as
       off; `core/tests/project_file.rs` is also F063's (M3.9), and the slice that merges second
       takes the other's change.
     - F066 (M3.7): `every_pipeline_builds` and the naga loop take the blur pipeline, and a
       same-layout check holds `SumUniform`.
     - F120 (M3.7): `Importer::import` takes a borrowed frame-holder guard kept until the work is
       done, with a compile_fail doctest.
     - F031 (M3.9): resolve a linked project file's own folder physically (media paths stay lexical,
       D47), tested with a `../` target in a linked folder.
     - F032 (M3.9): `ProjectFolder::create`'s identity comes from the published file after
       `persist_new`'s copy fallback, with its control.
     - F033 (M3.9): fsync the folder after each atomic publish, best effort, in D16.
     - F034 (M3.9): `file::load` opens non-blocking, refuses non-regular files and maps bad UTF-8 to
       `not_project`, as `ProjectFolder::load` does.
     - F036 (M3.9): a symlink at the history file's name is refused as `FolderError::Link`.
     - F049 (M3.9): every tool result carries `warnings: []` when it has none.
     - F051 (M3.9): one rule for file-derived text in MCP errors (kept out, or sanitised in
       `tools.rs`), media named by id, and `docs/agents.md` and PLAN's ticked A1 criterion saying
       the same.
     - F063 (M3.9): freeze the schema-1 fixture: `core/tests/project_file.rs` no longer rewrites it
       under `SPHERECUT_BLESS_PROJECT` or invites it.
     - F044 (M3.10): with two streams on three slots each preroll waits the full 2 s: the need comes
       from the slots free for each stream.
     - F045 (M3.10): `Player::close` stops audio-decode and the output.
     - F047 (M3.10): a file whose streams all failed never plays: no running clock, no export
       standing aside, no repaint at full rate.
     - F068 (M3.10): `crates/playback/tests/engine.rs:608`'s sleep becomes an `until()` on the
       decoded frame.
     - F046 (M3.11): the export job drops its device before sending its result, `wait` joins only a
       finished thread, and `Pace::pass` uses `try_lock`.
     - F052 (M3.11): a fail-closed colour check (primaries, transfer, matrix, range, chroma
       location) on every export against what its encoder asked for, run on odin's VA-API exports
       in M3.11's own odin run.
     - F053 (M3.11): an agent's render reports the path the kernel opened, or refuses `..`.
     - F086 (M3.11): from perf.md's copy-path drop tables, attribute the drops once F094 records
       memory, check the export's Vulkan Video download for the copy path's slump, and own D42's
       "allocate the buffers ahead, off the decode thread" revisit; whether the drops get a gate is
       Pat's question.
     - F094 (M3.11): hw-test records MemAvailable, Cached, the THP settings and the vmstat deltas in
       its report and beside each playback pass.
     - F095 (M3.11): a recorded `bench_export_4k30_vaapi` row decoding the single stream on Vulkan
       Video download, and K1's rule for single-stream exports if it wins, with D52 and D39's
       "`auto` never picks Vulkan Video" updated.
     - F028 (M3.12): say whether Q2a's ratios (8.6, take 15) are on coded Y' or linear, and add the
       relative fallback (the lens whose mean drops most over 0 to 2 s against 3 to 10 s).
     - F096 (M3.14): time the seek target from the seek to the first presented frame through the
       `Player`, on path B.
     - F056 (M3.17): `testkit::not_run_here` for Tier 1 tests that return early on a machine with a
       render node, and a "returned early here" section in hw-test's report.
     - F065 (M3.17): the same helper for the `clear_refs` skips in testkit's `memory.rs` and media's
       `mp4.rs`.
     - F125, its wrong-output line (M3.21; from this slice's own reading, not the review's text):
       doctor's "VA-API can't decode X, and Vulkan Video gives no error ... the viewer and exports
       would show its wrong pictures" (`doctor.rs:1710-1716`) holds only under a forced Vulkan
       decoder since D34; VA-API's own wrong-output line stays as it is.
     - Answered here, with a duty for a later slice: F003 and F015 (M3.21's review), F090 (M3.17,
       clip 12, with F005's wording Pat's), F006 (M3.9, risk 15) and F007 (M3.7, M3.9, M3.11
       and M3.13, the list budget), as the bullets above say.
   - **FFmpeg 9 (found at this slice's compat, not a review finding).** The 9.0.2 prefix the checks
     build against has no Vulkan or libsvtav1; rebuild it with 8.1.3's flags so Tier 1 can run on
     9.0, then settle the two FFmpeg 9 differences in PROGRESS's Known issues (the MP4 muxer's
     edit-list movie timescale; Matroska audio before 0 after a seek). Whichever slice next touches
     media's muxing or audio seeks takes it, and M3.21's review checks it was done.
8. **What M3.5 settled (2026-11-12).** These override the sections they name, which are not
   rewritten. D64 (drafted in M3.5), the slice's dated notes in DECISIONS (on D28, D30, D35, D63 and
   D65) and PROGRESS's M3.5 note hold the detail; where one of them says otherwise, this item holds.
   The slice was built in four units on the types they share, reviewed afresh (R1 to R19, and FFmpeg
   9's audio seek) and fixed in a round of four more units; compat at its tip passed on 8.1.3 and
   found one more FFmpeg 9.0.2 failure, in synth's writers (PROGRESS, Known issues). Where the
   orchestrator settled a unit's question for Pat within the plan, the item says "decision (i)" to
   "(vii)"; Pat may overrule any of them.
   - **The calibration and the table (5.2, 5.3).** 5.2's `to_calibration(&Calib) -> Calibration`
     can't fill sphere's `Calibration`, which holds the source side, field 27's window and both
     generations. As built: `camera::insta360::to_calibration(v3: Option<&Calib>, v6:
     Option<&Calib>, window: Option<&Window>) -> Result<Calibration, CameraError>`, with a new
     `CameraError::NotCalibration`; with no window dst = src, and an empty window (dst 0) is refused
     in field 27 ("its window is empty"), so M3.9's `validate` needs no rule of its own for it.
     `stitching(&Metadata) -> Result<Option<Stitching>, CameraError>` is the one entry probe and the
     stitch share: field 136 must be 3 or 4 and name a generation the file holds, else
     `NotCalibration` in field 136, and a file with no V3 or V6 string is `Ok(None)`. A trailer
     without field 136 is refused rather than read at its newest generation, since no X5 file lacks
     it (decision (iv)); a corrupt string of the generation not in use refuses too. `known::lookup`
     is total: `Known.model` is "X5" for every lookup, the X5 row's turn axis is Y, and an unlisted
     firmware or model gets the row as provisional, with evidence that says why and never quotes the
     file. `Known::refusal()` words a `stitchable: false` row for frame's `not_equirect` and doctor
     `--file`'s `missing` line alike, and 5.3's notice "geometry assumed from the X5" reaches a user
     as probe's `geometry.notice`, frame's `stitch.geometry.notice` and the frame warning
     `geometry_assumed` (D64).
   - **Probe and doctor (5.4).** An LRV carries `geometry` (it holds the master's strings), its
     `lenses` null. `lenses.binding`, `evidence` and `geometry` are null without a calibration a
     stitch reads. `screen_side` is the FFmpeg stream index of `tracks[screen_side_track]`, null
     until M3.12, which confirms that this is the meaning it wants (decision (v)). A calibration
     that parses but that `stitching` refuses gets a `bad_trailer` warning, "the Insta360 trailer's
     calibration can't be stitched: …". doctor `--file`'s geometry word is probe's
     `geometry.status`, else `lookup` on the model and firmware; `stitchable` also needs `stitching`
     to accept the calibration and the table's row to be stitchable, and `missing` says "a
     calibration a stitch can read: …" for V1/V2-only trailers and oblong windows. media now depends
     on sphere (for the binding and status in probe), as camera does; ARCHITECTURE records
     both, and no third-party crate was added (20).
   - **The synthetic file (7.2; 22.1's M3.5 row).** 22.1's "N-track `Mp4Writer`" and 7.2's
     "`Mp4Writer` takes N video streams": as built, `write_insv` codes each lens alone with
     `Mp4Writer` and muxes the two tracks with a silent AAC stream through media's
     `encode::mux_video_streams_with_audio(srcs: &[(&Path, Time)], audio, dst)`. Each delay is whole
     ticks of its source's time base, and a negative one is refused. That mux writes the least
     common multiple of its tracks' timescales as the movie timescale on every FFmpeg (240000 at
     29.97), so every edit is exact. The two lens tracks and the LRV are coded side by side
     (`std::thread::scope`, a one-thread encoder each), so the bytes don't depend on threads, and
     errors still come in the order track 0, track 1, the mux, the LRV. 7.2's sketch as built:
     `InsvSpec` gains `name`, `keyint: Option<u32>` and `ss: u32`; `InsvFiles { master, lrv, layout
     }`; `LrvSpec { side, quality }`; `InsvSpec::planes`, `rung3()` and `small()` (both without an
     LRV, named `VID_20250101_120000_00_001.insv` and `_002`); `print(cal, planted)` has no
     generation argument, the generation being the calibration's own. The faults: `StartPtsDiffer`
     delays lens 1 by exactly one frame (1001 ticks of 1/30000 s) through the mux's delay, not with
     a late-starting source, because FFmpeg 6.1's MP4 demuxer shortens the last packet of a track
     that starts with an empty edit (PROGRESS's Known issues), and an offset of one frame
     compensates it exactly. `StssDiffer`: lens 1's keyint is min(g, frames) − 1, where g is lens
     0's GOP (2 when g = 1), so its second IDR comes a frame before lens 0's, or on its last frame
     when the file is no longer than lens 0's GOP. `RateDiffer` at a whole rate also moves track 0
     to 1/(1200n). `write_insv` keeps FFmpeg's `ftyp` and handler names, not the X5's (major brand
     avc1, INS.HVC, INS.AAC), since nothing reads them; revisit if a reader needs them (decision
     (i)). The LRV stays unfaulted, with FFmpeg's own movie timescale and without its LRV-only
     `inst` fields (9, 26, 36, 44 and 135), until a consumer needs them (decision (ii)), and a
     lossless LRV is H.264 High 4:4:4 Predictive (qp 0) where the camera's is High, which is fine
     for tests (decision (iii)). Tier 1 holds the X5's default GOP in a 61-frame file at 29.97 (the
     master's key frames at 1 and 61, the LRV's at 1, 31 and 61), 0.34 to 0.38 s of `insv_file.rs`'s
     2 s.
   - **Pat's numbers (F137; amendment 7's F137 bullet).** `testkit::pats` holds Pat's four strings
     byte for byte, and the dev-only crate `spherecut-boundary` (`crates/boundary`) holds
     `pats(generation)` parsed from them, with the boundary and `sphere_rig` (render's
     `tests/common/rig.rs` re-exports them). synth's library keeps its copies under a drift test,
     and sphere's `tests/rig.rs` and `tests/unified.rs` theirs under
     `pats_copies_match_testkit_pats`; camera's and cli's tests keep no lens number of Pat's. What
     they still write out is the X5's format (the canvas 10752 × 5376, lens type 113, the packed
     words 0x471, 0x20400, 0x30400 and 0x60400, and field 27's window, 5376² cut to 5312²), each in
     an exact assertion or a planted fault, and Tier 2c checks the window against the files. Two
     samples nothing depends on stay in docs: −0.198 (camera's `Token::new` and `strings.rs`'s
     grammar test) and 8075.73 (sphere's `rig.rs`). `testkit::pats`'s doc lists all of this.
   - **Rung 1's fixtures (amendment 5's rung 1 bullet; D65).** Amendment 5's move is done as
     written: `synth::rung` is the only copy of rung 1's camera (`cal`, `planted`, `truth`), far
     tune, `track` and `pair` (with `track_through` and `pair_through`), shots, `equirect` and
     `whole_view(k)`. render's `tests/instrument.rs` and agent's `tests/rung3.rs` take them from it,
     and M3.7's rung 2 can. `Scene`, `Masks`, the ideals and the attribution (`Plant`, `Lands`,
     `attribute_to`) and `apart_deg` stay private to `tests/instrument.rs`. The slice's first cut
     kept a copy in `synth::rung` held by render's `tests/rung_copy.rs` to literals of its own; that
     test is gone.
   - **The ladder's frame codes (4.2, 7.1, 8.8; amendment 7's F026).** Grid's back-hemisphere frame
     code is not built, so three clauses are dropped: 4.2's "a frame code on both hemispheres",
     7.1's "`Grid` gains a back-hemisphere frame code" and 8.8's "the round trip's frame codes read
     wrong if mirrored". Handedness on synthetic footage is amendment 7's F026 (M3.6's truth
     mirrored on both lenses, which a handedness check, not the seam, catches). Rung 3's corner
     codes left its render equal to rung 1's byte for byte.
   - **The pair on the CPU (amendment 5's reference bullet; 6.2, 10.4, 11.1).** Amendment 5's
     average of `render_rig_of` over several views for `frame <insv>` is not built:
     `StillPair::render` keeps the CPU arm's one-view rule and refuses several views as internal,
     and the average waits for a caller that passes several. `Still::open_pair` decodes in software
     only: a GPU, VA-API, Vulkan Video or zero copy is refused as internal until M3.7. Track 0 is in
     front until question 3 settles (6.2, 11.1). `StillPair::seek` seeks each track exactly to the
     time, each in its own clip time, and the pair is `damaged` if the two frames' times in the file
     differ; with `SeekMode::Keyframe`, track 0 lands on its keyframe and track 1 is decoded exactly
     to the time track 0 shows, and docs/agents.md's look section says so when M3.7 lets look reach
     a pair. Every can't-stitch refusal is `not_equirect`, an unreadable trailer included (probe's
     `bad_trailer` stays a probe warning), with the reason in the message ("isn't a camera's pair of
     lenses", "no calibration", "can't be stitched" or "build no rig"); a file that can't be opened
     fails with media's `not_found` or `io_error`. `still::pair_stitching` calls `may_block` before
     it opens the file, and a pair's damage warns as any file's does (`still::damage_warnings`).
   - **frame on a camera's pair (12, 14's frame row).** 14's row says frame stitches by default.
     Until M3.7 a run without `--reference` is refused as `not_equirect`, with hints for
     `--reference`, M3.7 and `--equirect`, and M3.7 replaces the refusal with the GPU stitch. The
     refusal no longer says "stitching arrives in M3"; look, compare and the project tools keep
     those words through `still::INSTA360_UNSTITCHED`, which M3.7 rewords. Under `--reference` a
     pair decodes in software: `--decoder vaapi` or `vulkan` is a usage error (exit 2) naming
     `--decoder`, refused before `Still::open_pair`, and `auto` decodes in software. `--projection
     equirect` works on any file the run renders, drawn at `--size`, which isn't held to 2:1 (a 2:1
     default without `--size` is a later slice's choice), with `view.fov` 360; `--fov` and
     `--morph`/`--morph-to` are usage errors with it, and `--morph-to equirect` is one on any
     projection. `--lens N` indexes probe's `lenses.tracks`, never calibration blocks (when the
     trailer can't be read, the first two video streams), draws flat on the GPU or with
     `reference::render_flat` under `--reference`, needs no calibration and leaves `stitch` null.
     `--geometry`'s keys are binding, canvas (a, b or c), turn, tz, upright and generation, applied
     over `pair_stitching`'s entry with status `user`; `EulerConv`, `V6Reading` and fitted values
     have no keys and stay M3.6's. `--stitch-distance` takes 0.3 m or more, or inf, and is 2 m by
     default (`Tune::default`). `--seam weights` has red and blue summing to 1 wherever a lens
     covers (an equirect coarser than about 2.5° a pixel leaves a gap at the seam, amendment 5);
     `--seam difference` is unclamped and the PNG clips it at 1. frame carries probe's `bad_trailer`
     warnings on runs that render and runs that fail. D64 is drafted (M3.5) and takes the weights
     rule over from D63's note of 2026-11-10; M3.6 adds the fit's half, and M3.12 makes it final.
   - **FFmpeg 9 (amendment 7's FFmpeg 9 bullet).** M3.5 took both halves of the duty. The muxer's:
     `tests/mux.rs` compares edit lists by duration in seconds, so FFmpeg 9's movie timescale (the
     tracks' least common multiple, where 6.1 and 8.1.3 write 1000) no longer matters; its controls
     are an edit list rescaled to 2,880,000, which compares equal while a strict == fails, and an
     edit one track tick longer, which fails with "edit:". M3.5's audio mux writes the least common
     multiple itself on every FFmpeg. The audio seek's, in the fix round: 9.0's MP4 demuxer reports
     AAC's 1024 priming samples as the stream's `initial_padding`, which 6.1's and 8.1's keep
     internal, so on 9.0 `encode::remux_to_matroska` copies them and the Matroska muxer writes them
     as the track's CodecDelay. 8.1's and 9.0's Matroska demuxers (libavformat 62 and 63) set the
     skip from a CodecDelay at open only, and a seek clears it, while 6.1's and 7.1's (60 and 61)
     drop nothing; so a seek to before the stream's first sample decoded the priming again, and
     `FfmpegAudio` handed it out. `FfmpegAudio` now keeps where its open found the stream's first
     sample and never starts a run before it, so a seek's chunk is the open's, with silence before
     the first sample (media::audio's Timing, D35); `remux_to_matroska_at` takes a `Priming`
     (`AsSource`, which every existing caller passes and whose files are unchanged, or
     `Samples(n)`). synth's `a_seek_gives_a_sequential_decodes_samples` holds it at 48 and 44.1 kHz
     on the MP4, on "-mkv" (no CodecDelay) and on "-mkv-delay" (1024 samples', its start pinned to 0
     on libavformat 62 and later and to the priming block on 6.1), with both Matroska copies through
     the open-time drop: "-mkv" always through media's fault-injection
     `AudioFault::frames_dropped_at_open`, and "-mkv-delay" through the same emulation where the
     demuxer drops nothing (6.1, 7.1) or through the demuxer's own drop (8.1, 9.0). Its controls
     (`AudioFault::keeps_samples_before_first`, the fix turned off) must fail with the priming
     handed out, on both copies and every FFmpeg. `scripts/build-ffmpeg.sh` now builds FFmpeg 9,
     which has no `--enable-libshaderc`, and the orchestrator had rebuilt the 9.0.2 install with
     that fix on 2026-11-12, before the fix round committed it (`n9.0.2-full`: VA-API, Vulkan,
     libdrm, libx264, libx265, libdav1d, libsvtav1, Opus and Vorbis on Vulkan-Headers 1.4.354,
     without `glslc`, so its spirv_compiler is off). Both halves wait on that compat run, the only
     place the demuxers' own drop runs, and M3.21's review checks it. Still open: on 7.1 the
     CodecDelay copy's start isn't pinned, and whether 9.0's Matroska muxer trims the AAC track's
     end with a DiscardPadding is unchecked.
   - **The M3.5 row's budget (19.6, 22.1's M3.5 row; decision (vi)).** 19.6's 3 s for rung 3 and
     `frame --reference` isn't met on the 4-core cloud box: 3.42 to 3.61 s at the fix round's unit
     (b) and 3.60 to 3.67 s run by run at 7f444b6, with `rung3.rs` 2.05 to 2.09 s (CPU-bound, about
     7.3 CPU-s) and `frame_insv.rs` 1.51 to 1.62 s (about 1 s of it writing `small()`), after
     `write_insv`'s tracks were coded side by side. No clean fixture was shrunk and no check cut,
     but rung3's three fault files (`faulty()`'s `StartPtsDiffer`, `NoCalibration` and
     `WrongTokenCount`) have been 8 frames long since M3.5 (c), not `small()`'s 30. They test the
     same faults: they still reach frame 5, where `StartPtsDiffer`'s lens 1 is at pts 6006 and lens
     0 at 5005, and the refusals don't depend on length. At the time it saved about 0.25 s (the
     suite ran 2.4 s with all three at 30 frames and 2.13 to 2.17 s at 8). Decision (vi) raises the
     row to the measured time plus 20 %, rounded up to a tenth of a second, and names unit (b)'s
     row, whose 3.61 s gives 4.4 s. Unit (c) then added to `frame_insv.rs` (its warnings test and
     the split clear-error checks), so the row is raised on the tip's figures instead: the highest
     run at 7f444b6, 3.67 s, gives 4.404, so 4.5 s (the sum of each suite's highest time, 3.71 s,
     taken from different runs, gives 4.5 s too). M3's budgets then sum to 134.5 s, from 133 s,
     inside its 135 s. The shares that fit are rung3 2.5 s and frame_insv 2.0 s; the suites' printed
     `BUDGET_S` (2.0 and 1.0 s) move with the next change to their code. Tier 2c's clip 8 frame
     stays at 1 s (decision (vii)): its three renders take 14.9 s and 1.31 GB at peak, and one 4.8
     s, since a render at 1 s decodes both 3840² tracks in software from the keyframe on top of
     making the pair (amendment 5: about 0.5 s and 470 MB at 3840²).
   - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 8); amendment 5's
     average over views; 4.2's frame code on both hemispheres; 5.2's `to_calibration`; 7.1's
     back-hemisphere frame code; 7.2's N video streams; 8.8's mirrored frame codes; 14's frame row
     (stitching by default); 19.6's M3.5 line (4.5 s); and 22.1's M3.5 row (its writer and its
     time). Each is marked [amendment 8].
9. **What M3.9 settled (2026-11-13).** These override the sections they name, which are not
   rewritten. D68 (drafted in M3.9), the slice's dated notes in DECISIONS (on D16, D47, D48 and D57)
   and PROGRESS's M3.9 note hold the detail; where one of them says otherwise, this item holds. The
   slice was built in four units on the types they share (the check passed at 80bfe47), reviewed
   afresh (R1 to R9, and the nits N1 to N13) and fixed in a round of four more units. Before launch
   the orchestrator settled 18 choices for Pat within the plan, each on its recommendation; Pat may
   overrule any of them.
   - **The orchestrator's 18 choices (11, 14, 19.6, 21's risk 15, 22.1's M3.9 row).** (1) The
     feather's bound is floored at 0, and a coverage rule refuses the directions no lens covers
     (below). (2) `Gains` is tagged by `"mode"`, as section 16's agent literal has it. (3)
     `validate` holds `front_track` to 0 or 1, and enforces an `xi_delta` range derived from the
     radius scale's band, with ξ + `xi_delta` above −1 (below). (4) The types, (c) and (d) were
     built in `wt-m3-file` on `m3/schema2`, made at f216316, and (a) and (b) on branches and
     worktrees of their own. (5) D47's Open card was checked and is still Pat's; the slice is built
     on JSON, the working choice, and another answer reworks schema 2 with the rest. (6) The
     geometry's `tz` stays `TzSign` (F021), and the snapshot carries field 27's offset as
     `window_offset` (U13); whichever of M3.6 and M3.9 merges second carries M3.6's change into
     schema 2, as schema 3 if it changes the file. (7) The stitch fixture plants rung 3's Direct
     binding before its `set_stitch` (below). (8) `camera_source` sits beside an unchanged
     `project_media` (below). (9) Unit (a) fixed the file layer (F031 to F034, F036), with F031's
     CLI test in (d). (10) F051: text from files is kept out of MCP errors, media are named by id,
     and `tools.rs` filters every message as a backstop, so PLAN's ticked A1 criterion stands, with
     one sentence added that names a project's media by id (amendment 7's F051). (11) M3.6's and
     M3.7's briefs predate amendment 7 and are refreshed before either launches: M3.6's carries
     schema 2's `tz` form, `window_offset` and `the_placeholder_writes_the_plans_json`, and M3.7's
     F055's move of `schema2.spherecut`'s blessing onto `testkit::bless`. (12) No tool's
     description or schema was to grow; one shrank (below). (13) The 3 s was split among the units
     and measured, an overrun going to Pat, never to a cut check (below). (14) No generic KB
     fallback (below). (15) The branches were made at main as it stood at launch. (16) The launch's
     own checks. (17) 11.4's "newer evidence" is read as other evidence (below). (18) The tune's
     frame under stored extrinsics stays as `sphere::rig` composes it: M3.6 decides, and moving it
     is schema 3 with a migration (D68).
   - **Shape and serde (11.1).** sphere's `Geometry` and every type it holds, `LensCalib`,
     `CalibTerms`, `Tune` and `LensTune` derive serde in sphere (snake_case, unknown fields
     refused), and core reads them as they are. `Source`, `Sampling` and `CapMode` are tagged by
     `"kind"` and `Gains` by `"mode"`; calibration terms and extrinsics are externally tagged
     (`{"v6": {"d": […]}}`, `{"stored": {…}}`); `Equirect {}`, `Off {}` and `Keyframes {}` are
     struct variants, so a stray key beside the tag is refused. A prism term's field is `first`, not
     `at`. `CalibSnapshot` has `window_offset: [u32; 2]` ([0, 0] on the X5), stored and unread until
     M3.6. `RawStrings::hash` is FNV-1a 64 over each of V1, V2, V3 and V6 followed by a NUL, an
     absent string a NUL alone; `gains_basis` hashes lens 0's then lens 1's `ypr_deg`, then
     `q_per_m`, as little-endian f64 bytes; a gain pair is by calibration block, and Auto's
     `log_ratio` is ln(L1/L0). `Media.caps` is boxed in memory, the JSON unchanged. **Every key is
     required:** each optional field of a source, and a V6 reading's prism and tangential pair, is a
     key whose value may be null (`Option::deserialize`), so a missing one is refused, not read as
     none; `set_stitch`'s optional keys, an edit's and not the file's, stay optional as 11.3 has
     them, and an agent's `set_caps` writes both `nadir` and `zenith`. A schema 2 media without
     `source` or `caps`, or with either null, is refused by its id and path (the review's N1 and
     N13: 11.1's `#[serde(default)]` on both serves schema 1 alone), and a file marked schema 1
     whose media hold either key is refused as edited (N3).
   - **Where errors are placed (11.2).** `Source` is internally tagged, so serde reads a whole
     source before its fields, and an error inside one (its tune, camera, calibration, geometry or
     gains) is placed at the source's closing brace, not on the bad key's line; keys outside a
     source keep their own lines. 11.2's "line and column errors" hold that way, and the
     misspelt-key test checks that the message names the key and gives a position.
   - **`validate` (11.2; 6.1's `theta_frame`).** In this order, each refusal naming media N's field
     path, `out_of_range` for a bound and `invalid` otherwise, and the first refusal the one given:
     a dual-fisheye source's tracks differ, and `tracks[0]` is the media's video stream (R6: create
     and the camera form held it, a whole source in `set_source` didn't); `front_track` 0 or 1
     (`out_of_range`); the geometry's generation has its set in the snapshot; the snapshot's hash is
     its raw strings'; `canvas[1]` and `window[0]` above 0 (`invalid`, "a side of 0 makes no rig");
     each principal point of the set the geometry reads within the span of its square that the
     canvas map shows (`CanvasMap::slot_span`: 0 to src, or the window under map B; R2), naming
     `source.calibration.v6[b].cx` or `.cy`; the tune's ranges as 11.2 gives them; `xi_delta` within
     ±0.15 and ξ + `xi_delta` above −1 for each lens, ξ from the snapshot's set of the geometry's
     generation (F038); the feather 0° to 15° and q 0 to 3.34 m⁻¹; fixed gains 0.25 to 4, or an Auto
     track with at least one sample (`invalid`), a finite rate above 0 and finite ratios; the caps,
     on every media, with their ring and rotation finite; then one `Rig::build` at the calibration's
     square, whose `PastLimit` is θ_max's `out_of_range` and whose other refusals are `invalid`; the
     feather against θ_frame; and the coverage rule. An EAC pair's tracks differ (`invalid`). A call
     that builds the rig takes 0.034 to 0.037 ms in a debug build. `frame_theta` gives 0 for a lens
     whose principal point lies outside [0, side]² (R2): its axis is out of frame, no cap about it
     lies in the slot, and the feather's bound and the coverage rule then refuse it.
     `DualFisheye::check(&self, media)` runs `validate`'s rules for one source in that order, with
     no I/O (R7); the bounds table's 181 dual-fisheye rows, of its 184, hold it to `validate`.
   - **The feather's floor and the coverage rule (11.2; amendment 5's feather).** h ≤ max(0,
     min(θ_max, θ_frame) − 90°) for each lens; where that would be negative only a feather of 0
     validates, and θ_max's 85° to 110° stands. Lens b holds every direction within a_b =
     min(θ_max_b, θ_frame_b) − asin(min(1, q·|c_b|)) of its axis (lens_from_rig_b⁻¹ · ẑ), and
     `validate` refuses a tune unless a_0 + a_1 ≥ 360° − γ, γ the angle between the axes: the
     directions neither holds are two caps of 180° − a_b about the axes' opposites. The rule is
     sufficient, not necessary: it refuses about one radius-scale step of 0.0025 (0.2° to 0.4° of
     summed cap) that renders whole where θ_frame binds, and agrees within 0.05° where θ_max binds.
     LOD's margin is left out (open, below).
   - **`xi_delta`'s range (11.2; F038's handed-on entry).** ±0.15, `out_of_range`. On X5-shaped sets
     under maps A and C, −0.1428 to −0.1451 moves θ_frame as far down as a radius scale of 1.1 does,
     and +0.0975 to +0.1241 drives it to the model's limit as 0.9 does; the range rounds both
     outward. Handed-on's row "ξ = 0 with −0.5 accepted" is now refused by the range, as −1.5 is, so
     the sum rule binds only where ξ lies within 0.15 of −1 (its test rows sit on a snapshot of
     their own near ξ = −0.9). The limit is 117.7° at +0.15, so it never binds inside θ_max's range
     on X5-shaped sets. Since load validates, the range can widen later without refusing a saved
     file.
   - **The ops (11.3).** `set_stitch` is `invalid` with neither a tune nor gains, with a profile and
     no tune, or on a source that isn't a dual fisheye (an EAC pair included, N5); a tune replaces
     the profile (none clears it), and gains alone keep the tune and the profile. `set_source` and
     `set_caps` replace whole values, and each inverse holds the old one. The reference project's
     camera media is **12**, not 11 (11.3, 22.1): target 10's key holds 11. The stitch property
     (11.5's property at 100k) draws inside `validate`'s rules (yaw, pitch and roll ±0.5°, radius ±1
     %, `xi_delta` ±0.05, θ_max 95° to 105°, a feather of at most 3°, q up to 3.34), saves at every
     new state, and runs proptest's 256 cases in Tier 1 and 100,000 before a merge.
   - **Who builds a source (11.5; 14's `project create` row).**
     `media::project::camera_source(source, report) -> Result<Option<DualFisheye>, String>`, beside
     an unchanged `project_media`: 11.5's "`project_media` builds `DualFisheye`" is read as
     `project_media` and then `camera_source`, whose source the caller sets. The geometry is
     `camera::insta360::stitching`'s, the table's row with the generation field 136 names (11.5's
     "the `Known` geometry" read so: `known::lookup`'s row alone reads V6, which `Rig::build`
     refuses on a trailer that holds only V3); the tune `Tune::default()`, the gains off, the front
     track 0. It ends with `DualFisheye::check` on the source as the media it becomes (R7): a camera
     file whose source `validate` refuses at the default tune (a θ_frame under the 95° the 5°
     feather needs; a lens's ξ at −1 or below) is kept **an equirect with `not_equirect` and
     `no_calibration`**, as one without a calibration a stitch reads is, the warning carrying
     `validate`'s words. `trailer_source` is the same source unchecked, which a whole source in an
     agent's `set_source` is compared with. Agents' `project create` and `add_media` call
     `camera_source` now; the window's making job (`reframe.rs:614`) calls it in M3.10. 14's generic
     KB equidistant 200° fallback isn't built (choice 14): `DualFisheye` holds unified (Mei) sets
     only, and a KB source would be a schema change with its own design.
   - **The fixture (11.5).** `synth::project::stitch_fixture` is `project_media` and `camera_source`
     of rung 3's file, then a `set_source` that changes only the binding (Direct, as
     `InsvSpec::rung3` plants it, where the X5 row says Reversed) and its status (User), keeping the
     table's evidence, and then 11.5's one `set_stitch` (q 1/1.5 m⁻¹, lens B yawed 0.3°, a 3°
     feather, Fixed 0.9 on lens B, or the Auto twin's track). The test builds the reference rig as
     `boundary::sphere_rig` of rung 1's camera and the planted calibration, with the fixture's tune,
     front track 0 and sides of 768, never from the project, and the project's rig equals it
     exactly; dropping the tune moves lens B 1.718 px on the seam at 768².
   - **Superseded (11.4).** `superseded` is some when the stored geometry is provisional and the
     table's entry is settled, or provisional on evidence that differs: the table keeps no date or
     revision, so "newer" is read as "other" (choice 17). A settled, fitted or user geometry is
     never superseded. The words name a provisional entry "a different guess", never "a newer guess"
     (N4), since an older build reading a project made under a later table finds its own guess
     different too; a settled entry is "a settled one". 11.4's app notice ("it has since been
     measured") fits only a settled entry, so M3.10 words the provisional case otherwise.
   - **11.4 without the window, and `not_yet` until M3.11 (11.4; 12; 14's render row).** `spherecut
     render` and `frame --project` warn `provisional_geometry`, with the table's evidence, when the
     table has superseded the stored geometry; agents' summary gives `superseded`; and `check`
     advises `provisional_geometry` whenever the stored geometry is provisional. Until M3.11 every
     project renderer outside the window refuses a project whose clip's media is a dual-fisheye or
     EAC-pair source with `not_yet`: agents' `look`, `compare`, `check` and `render` (in
     `sequence::load`), and `render` and `frame --project` (exit 1), after `file::media_status` and
     any `provisional_geometry` warning and before the offline check, with advice for the pair's
     kind (R9). So **no tool shows `check`'s advice before M3.11**: it first shows when M3.11 lifts
     `not_yet`, where M3.11's tests should look for it, and the window's notice is M3.10's. Any
     project whose camera file's media is equirect still renders lens 0 outside the window until
     then: a schema 1 `.insv` project, and a schema 2 one that `project create` or `add_media` kept
     equirect with `no_calibration`, R7's fallback for a source `validate` refuses at the default
     tune among them (PROGRESS, Known issues).
   - **The same-bytes rule (11.4; 22.1's M3.9 row).** A project keeps its stored geometry under a
     newer table entry. `an_old_project_renders_the_same_bytes` renders a project made under an
     older guess to 30db18fc6d97db10 before and while a fake newer entry of the other binding
     supersedes it, and that entry's own render, cd729b1bb8ceafe8, is the control.
   - **Agents (11.3; 14).** `set_source` takes `{"kind": "equirect"}`; the camera form, which the
     server makes whole from the media's file beneath the roots (the binding as given, status user)
     and checks with `DualFisheye::check`, refusing it `bad_edit` with a `next` to keep the media
     equirect where the file's source fails at the default tune; or a whole `dual_fisheye` source,
     copied from the project file by a client that can read it, which must hold the file's
     calibration, lens tracks, and camera model and firmware (`calibration_mismatch` at the part;
     R5, R6). The front track, geometry, tune, gains and profile stay the client's to change. A
     whole source needs the media's file present beneath the roots (`media_missing` or
     `media_changed` come first). An agent never makes a calibration (D57). The summary gives each
     media's source without the camera's serial or the raw strings, an `eac_pair` as its kind alone.
     Every tool result carries `warnings` (F049): the four project tools' in one test, the others in
     their own suites. Errors name media by id (F051). New: the code `calibration_mismatch`, and the
     warnings `no_calibration` (one whole field, N8) and `not_flushed`.
   - **The file layer (11; amendment 7's F031 to F036 bullets).** A project file's own folder is the
     one the kernel finds it in, for the window, the CLI and agents alike: `fs::real_file` in core,
     and an agent's `Roots::project_folder`, which reads the `openat2` descriptor's path from
     `/proc/self/fd` beneath the root's real path, names the folder by the root as given and the
     real path below it, and knows a removed folder by its link count (R1). Media paths aren't all
     lexical any more, overriding amendment 7's F031 bullet: on save each is named as near the
     project's real folder as its folders' real paths let it be (`fs::name_near`, and for the media
     an agent adds `Roots::named_near` beneath the root; R8), so a clip named through a linked
     ancestor is stored as `clip.mp4`, and one in a folder linked within the project's keeps the
     link's name; the clip's own name is never followed, and paths are read back lexically from the
     folder. An agent's save writes a loaded project's paths as loaded. A folder flush that fails
     after the rename is a save (R3): the publish is `PublishError::NotFlushed`, and
     `ProjectFolder::save` and `create` keep the file's identity (its metadata taken before the
     rename or link), write the history and return `Saved::flush_error`, which the window shows as a
     warning and agents as `not_flushed`; the public `persist_*` keep their signatures.
   - **The hint row (14's row for frame's hint, `equirect_doubt` and look's; M3.9's half).**
     `project create`'s half is in (`no_calibration`: "no calibration: shown as its lenses"), but
     `equirect_doubt`, through look, compare and a project's media, still says "stitching arrives in
     M3" of a camera file without a calibration a stitch reads, and names it by its path. That
     wording moves to whichever of M3.7 and M3.10 rewords look's.
   - **The list budget (14; amendment 7's F007).** `project`'s `create.media` reads "A video.",
     since it takes a camera's file too, so `tools/list` is 12,235 of its 12,288 bytes, `project`
     986 of its 1,000 and A1's five tools 7,109 of 7,168, with `render`'s entry unchanged. No tool's
     description or schema changed in the fix round.
   - **The M3.9 row's budget (19.6; Pat's decision of 2026-11-13).** Pat raised 19.6's M3.9 row
     ("schema, edits and agents") from 3 s to 5 s, on the slice's new tests as measured before the
     fix round: 4.7 to 4.9 s one thread at a time at 80bfe47 (4.60 to 4.81 s at c370cd0, 3.93 s on
     four threads). M3's budgets then sum to 136.5 s, so M3 adds at most about 137 s to `cargo xtask
     check`, not 135 s. After the fix round the 58 tests take 5.45 to 5.75 s one thread at a time
     and 4.59 s on four threads (the round's 18 new tests added about 0.7 to 1.0 s, most of it the
     agent's linked-folder and R7 tests), so the row is over its 5 s again and goes back to Pat; no
     fixture was shrunk and no check cut. The largest shares: agent `tests/project.rs` 1.57 to 1.75
     s, cli `tests/render.rs` 1.32 to 1.40 s, the stitch property at 256 cases with its corners 1.11
     to 1.17 s, and synth `tests/project.rs` 1.06 to 1.13 s. The 100k stitch property, the gate
     before a merge, takes about 425 to 440 s (its file 428.57 s at d478083). *Pat, 2026-11-13
     17:54Z:* the row rises from 5 s to 6 s, on the fix round's 5.45 to 5.75 s, so the slice is
     within it. M3's budgets then sum to 137.5 s, and M3 adds at most about 138 s to `cargo xtask
     check`.
   - **Open.** The coverage rule leaves LOD's margin out: at LOD 0 a tune it passes by less than the
     margin (0.12° to 0.13° at a side of 3840) can leave a ring about as wide; whether `validate`
     adds LOD 0's margin at the media's track side, or 10.3's mask stops taking it off where both
     lenses end, is M3.7's and Pat's. Whether own calibrations that fit ξ (8.7) need `xi_delta`
     wider. The tune's frame (choice 18). From the review's refuted findings, handed on: a cap
     patch's path is neither made relative on save nor read beneath the roots (M3.20); `Gains::at`
     at extreme Auto ratios (M3.11); `camera_source` and the table's `stitchable: false` rows
     (M3.10, M3.11).
   - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 9); 14's
     list-budget paragraph (12,235 bytes); 19.6's M3.9 line (5 s, then 6 s) and its total (about
     137 s, then about 138 s);
     22.1's M3.9 row (media 12, and `not_yet` until M3.11); and 23's D57 entry (media 12). Each but
     the header's count is marked [amendment 9].
10. **What M3.7 settled (2026-11-14).** These override the sections they name, which are not
    rewritten. D66 (drafted in M3.7), the slice's dated notes in DECISIONS (on D22, D25, D28, D31,
    D32, D47, D63, D64, D65 and D79) and PROGRESS's M3.7 note hold the detail; where one of them
    says otherwise, this item holds. The slice was built on the types its units share, in four units
    (the check passed at f73ace6), reviewed afresh (R1 to R4, and the nits N1 to N12; X1 and X2
    refuted) and fixed in a round of units: (a) the code, (b) the docs, (e) odin's two failures at
    1a7a64e, and (d) the note. Before launch the orchestrator settled 14 choices within the plan,
    each on its recommendation; Pat may overrule any of them.
    - **The orchestrator's 14 choices (4.1, 10, 14, 19.6, 22.1's M3.7 row).** (1) One target dir,
      `target-stall` renamed `target-m3-gpu`, for the types, (a), (b) and (d), and one of its own
      for (c). (2) The units launched on 19.6's 7 s split, to ask Pat only if (d)'s measured table
      overran, which it did (below). (3) F025 by its fix (i): each lens's band centred on the seam
      as that lens sees it (below), not h widened by δ. (4) The LOD margin measured and left to Pat
      (below). (5) A pair's hardware decoders: the usage error on `--decoder vaapi` or `vulkan` is
      lifted with and without `--reference`, and a missing decoder is `hw_unavailable` (exit 3). (6)
      `not_yet` kept until M3.11, its advice reworded to drop `--reference`. (7) The words for an
      Insta360 file follow 14's hint row, with its departures named (below); compare on a pair file
      is given to no slice, `check`'s `no_sphere` has an Insta360 arm of its own, and the window's
      own "stitching arrives in M3" stays for M3.10. (8) Unit (a) could bless `instrument.json`
      through its own gate if F025 moved it; it didn't. (9) F039, F055, F066 and F120 landed in the
      types, each its own commit. (10) render's `still::LensFrame` and synth's `rung::LensFrame`
      both kept, path-qualified where a file uses both. (11) Rung 2 is a module of the goldens
      binary (`tests/dfish/rung2.rs`), reading amendment 5's "binaries of their own" as "not the
      instrument's binary" and 19.6's "the goldens binary + ≤ 7 s" as letting it in, so it shares
      the dfish rows' 768² pairs. (12) One unit (d). (13) The launch at main after the VA-API stall
      slice (acd9d6f). (14) Nothing else built on the box while M3.7 ran. Carried and settled: rung
      1's fixtures moved, not copied, from `instrument.rs` into render's `tests/common`; the
      zero-copy pair tests' truth is a software decode, strict, with the pair check's signature
      label.
    - **The review's four (amendment 7's F039, F055, F066 and F120 bullets).** As amendment 7 has
      them, in the types: a NaN is an infinite difference in `diff_stats`, `diff_stats_weighted`
      (through `sample_diff`), goldens.rs's `max_diff` and emulation check, render.rs's encode test
      and the frame and look folds; `pipelines.rs` builds the blur and holds `SumUniform`;
      `Importer::import` borrows its frame, with a compile_fail doctest; `testkit::bless` reads
      unset, empty and "0" as off, the check and hw-test refuse both bless variables, and
      `instrument.rs` reads its blessing through it alone (N7). Beyond amendment 7: `cargo xtask
      compat --test` refuses to start while either variable is on, and its Tier 1 step runs with the
      blessing variables removed (R2).
    - **F025's bands (6.2, 10.3, 11.2; amendment 5's weights paragraph; amendment 7's F025
      bullet).** Each lens's band is centred at c_b = 90° + δ_b, δ_b = atan(q p_b·a_b) with p_b the
      lens's centre in metres (0.46° at q = 0.5 m⁻¹, 3.06° at 3.34), with a half width h_b = min(h,
      max(room_b, 0.5°)), where room_b is min(θ_max, θ_frame) less the margin's angle less c_b.
      Where no feather weighs, a direction goes whole to the covering lens nearer its band's centre
      by θ_b − c_b, half each at a tie, in place of amendment 5's smaller θ. On the X5-like rig at
      3.34 m⁻¹ and h = 5° the band where both weigh widens from 3.8929° to 10.0522° on average,
      against 2(h − δ). `Rig::weights`, `feather_at`, `render_rig` and `fs_rig` share the rule.
      Amendment 5's ring paragraph describes the ring as it stood: with the stored X5-like axes only
      a sliver is left, from the axes' 0.57° tilt (27 pixels at 192 × 96, q 0.5, feather 0). 11.2's
      feather bound, min(θ_max, θ_frame) − 90°, has no δ term; `validate` is unchanged, and
      `feather_at` shrinks h where the band would pass the mask. M3.10's pane shows each lens's band
      as built. `instrument.json` didn't move.
    - **The rig, its uniform and the shader (10.1 to 10.4; amendment 5's "What M3.7's shader
      matches").** `RigUniform` is 416 bytes, the tracks inside it as padding the shader never
      reads, where 10.2 sketched 336. The mask is tested in angle against θ_max. `rig::pack` refuses
      a Mei lens beside a Kannala-Brandt one, a gain that isn't finite and at least 0, and a binding
      other than tracks 0 and 1 once each, and never a lens side unlike its slot's (the frame term
      reads the side, the uv the slot); `SourceRef::check` refuses a rig packed for other slot sizes
      than those bound (`Invalid`, N1 and N3). `reference::rig_lod_map` is debug mode 3 for a pair.
      The strip pass goes through `ViewUniform::strip` (out kind 2, the half band in `k.x`) and a
      public `Projector::record_strip`, and the GPU's strips are rounded to f16 once (N2). Debug
      modes 4 to 7 exist for a pair alone (`DebugMode::ALL` keeps its 4, and `RIG` lists 8), and
      modes 6 and 7 are linear (N4). `PairSource`'s frames are `[&dyn VideoPlanes; 2]`. `fs_rig`
      copies `render_rig` as built, with its departures named in D66. `Run::render_pair` refuses
      gains other than its pair's. Mode 7 is split in the tests: an f16-step check on a flat pair,
      and `SeamLines`' mode 7 under the CPU rule. The ties' control draws a rig turned apart (f 150,
      the lenses turned 5° towards +X, lens 1's cx 319, a 4° feather), since the mirror pair has no
      pixel between the two switches, and `pack_keeps_a_side_unlike_its_slot` runs at 768², since at
      192² the margin's angle is wider than the circle's overhang. Submodule tests of the goldens
      binary are named by their full paths in any command (`dfish_seam::dfish_seam_rows`), since
      with `--exact` a bare name runs nothing. The types' first commit (485b381) fails xtask's docs
      test until 813a86e names `bench_stitch_pass`; the merge kept both, so a bisect that lands on
      485b381 or fa5061c fails xtask's docs test for that reason alone.
    - **The dfish rows and rung 2 (4.2, 10.5, D32; 22.1's M3.7 row).** Each dfish row's pictures,
      its controls' among them, are held to its blessing by `pictures_fnv64` on the driver build
      that blessed it, from the same source, and by the row's thresholds alone on any other (N6); a
      stored pair row keeps only the picture of its own source's rig, and no manifest records a rig
      hash (N8). `dfish_feather` is held against the pair at unit gains (it is 0.97 to 1.81 LSB from
      the ideal on its own); 10.5's "h = 0 ≥ 8 LSB between two bins" is held as at least 4 LSB
      between neighbours on all four views and at least 8 two bins apart on −X, +Y and −Y (+X's 6.28
      is recorded), and the h = 0 stripe is held to the CPU's h = 0 stitch by the CPU rule, with a
      dark ring on the seam as its control. `dfish_seam_registration` reads V6 at 384² (as rendered
      at most 0.1 px off; its unmeasured bins, 5 and 20 of 72, recorded, not held; holding every bin
      needs V6 at 768², about 0.25 s more). `dfish_layout_invariance` holds NV12 and I420 identical
      and P010 by the CPU rule. `lens_1_at` applies lens 1's gain in linear light to the pair's own
      picture. `dfish_hifreq_tinyplanet` is 128² and holds its whole picture to the CPU reference (a
      floor of 53.04 dB), with level 0 as its control (N5). The poles' twin is the rig turned 180°
      about +Y with its blocks swapped; their control is unit (e)'s (below). The SSIM clause of 4.2
      ("≥ blessed − 0.005") holds `dfish_lens_only_*` and `dfish_equirect_identity` beside D32's
      PSNR rule. `dfish_kb_rig`'s manifest records its KB lenses (`geometry.kb_truth`). Rung 2 holds
      mode 7 over 8 (times 8 the reference rule can't hold it: 33.46 dB on −X); a pixel whose f32
      mask test ties within 1/256 texel isn't held, in modes 4, 5 and 7 and in `rung2_on_radv`, with
      a second control (lens 1 alone, yawed 0.5°) to show the exemption hides no turned lens. On
      hardware, `rung2_on_radv` holds each picture to rung 1 by the reference rule at the floors
      lavapipe blessed, and to lavapipe's picture by D32's other-driver rule. The weights' floors
      (mode 6), 97.74 to 108.25 dB, hold only where a GPU's f32 θ rounds to the same f16 as rung 1's
      in almost every band sample, and D32 already says a driver's own atan2 and asin may miss
      lavapipe's floors near the rim; so if a GPU misses them, D32's "revisit if" covers rung 2 too
      (a hardware floor calibrated per driver, or the weights held by the other-driver rule against
      lavapipe alone). odin met them (PR #40): 100.58 to 103.13 dB on the four views and the 45°
      seam, against floors of 97.74 to 99.23 dB, and 110.48 dB on the equirect, against 108.25. The
      stored PNGs take 361 kB against about 300 kB guessed (about 267 kB at level 9).
    - **odin's two failures, fixed in the tests (10.5's pole rows, D32's other-driver rule; unit
      (e)).** The poles' control is the twin with each block keeping the track it read in the
      camera, as a stitch that bound each block to the slot of its own index would draw it: it fails
      by geometry on any driver (65,411 and 65,311 of 65,536 pixels past 2/255 on lavapipe, up to
      255 LSB; held over 100). 10.5's implicit-LOD control is measured, not held: a fisheye's uv has
      no wrap for a quad's derivatives to cross, and on RADV it put no pixel past 2/255. The
      implicit twin against the analytic camera stays as the reach control. Rung 2's seam
      difference, held in the lenses' linear light, takes D32's other-driver rule with its two LSB
      thresholds scaled by what a driver's steps in each lens's display values come to there: each
      block's largest gain times the sRGB EOTF's slope at 1 (2.4/1.055), summed, and one f16 step
      more, so 18.32 and 36.52 LSB at unit gains (22.87 and 41.07 with each display value's 8-bit
      rounding, left out); the count, the PSNR and the SSIM are D32's, so the rule errs strict in
      three places and is wider than its arithmetic in none. Its GPU control is lens 1's centre
      moved 2 px, which fails on every driver the rule admits by construction (checked on lavapipe
      before any GPU); the 1 px move is the Tier 1 premise's control. Open: the PSNR and SSIM floors
      aren't derived by that arithmetic (a PSNR scaled the same way would be 34.84 dB, and odin's
      SSIM of 0.99555 was 0.00055 above 0.995); `rung2.json`'s new control keys come at its next
      blessing; a per-pixel bound (the EOTF's slope at each pixel's value) is a refinement not
      built. The rule catches 1 px everywhere and ½ px on the seam's stripes, and a 5 or 10 % gain
      error on lens 1 only through the PSNR and the SSIM.
    - **frame and look (10.4, 14's frame, look and hint rows, 22.1's row (d)).** `Still::open_pair`
      takes the caller's `Options`: path B's shared FFmpeg device, and two held imports under zero
      copy. frame decodes a pair by two `copy_out`s under `--zero-copy --decoder vulkan`, two
      imports under `--zero-copy`, and the bytes otherwise; look decodes by the bytes alone,
      overriding 22.1's row (d) and 10.4's callers, which had both import. frame runs `check_pair`
      before it opens the GPU, so a pair it can't stitch is `not_equirect` with `--lens`'s hint on a
      host without a GPU too, and `open_pair` and `check_pair` share `pair_parts`. look renders a
      stitched equirect tile narrower than 160 px at the smallest whole multiple of its width that
      is 160 px or more (a 128 px tile at 256 px) and shrinks it by area (amendment 5's first
      choice); a camera's or a face's tile renders at its own size; capping the margin isn't built.
      `look.json` is unchanged. look counts an uncalibrated pair's tiles as times × 2 lenses, at
      most 12, before the stills open, and its refusal names the argument (N10). The GFX11 R8
      signature is copied into cli's tests, not lifted into testkit; the slot checks read slots
      through `StillPair::renderer`, and `tier2_frame`'s verdict on a pair comes before its slot
      controls (N11). `streams_left_out`'s wording is kept. Rung 3 decodes its lenses in software
      whatever the host has. `rung3.rs`'s `BUDGET_S` is 2.3 s and `frame_insv.rs`'s 1.9 s, within
      amendment 8's 2.5 s and 2.0 s shares. Departing from 14's hint row ("a camera file with a
      calibration is not doubted"): `project create` takes a pair it makes a source of without a
      doubt, but `check`'s `spherical_metadata` rule flags a readable pair in `INSTA360_PAIR`'s
      words (frame and look stitch it, project create makes a project of it, render renders it from
      M3.11), and a file of which no source is made is doubted in `INSTA360_NO_CALIBRATION`'s
      words; compare, which has no pair path, says nothing of a pair file and compares it as coded,
      lens 0 alone [amendment 13]. frame's `--stream` hint for a pair (N9) is Pat's.
    - **The LOD margin (11.2's coverage rule, 10.3's mask; amendment 9's Open).** Where a tune
      passes the coverage rule by less than the two lenses' margins, the directions no lens covers
      form a crescent over 65° to 100° of the seam, as wide at its widest as m0 + m1 less the rule's
      slack. On the X5-like rig at a side of 3840 (margins 0.1063° and 0.1053° at θ_max about
      90.3°), LOD 0's widest crescent is 0.206° (2.2 px of a 3840 × 1920 equirect) at a slack of 0,
      0.159° (1.7 px) at half a margin, 0.1125° (1.2 px) at one, and none at m0 + m1; at an export's
      own LOD, about 1.5 at the seam, 6, 6 and 4 px. Adding LOD 0's margin at the media's track side
      to `validate` closes it at LOD 0 but not at an export's LOD; the other choice, 10.3's mask not
      taking the margin off where both lenses end, would change the mask every row blesses. Which,
      if either, is Pat's. Amendment 9's 0.12° to 0.13° is LOD 0's margin at θ_max about 100°
      (0.131° and 0.130°); at 95°, 100° and 105° it is 0.115°, 0.131° and 0.160°.
    - **P-SHADE and odin (4.3, 19.4, 22.1's M3.7 row).** On odin's RX 7600 under RADV (PR #40, at
      1a7a64e), P-SHADE passed: the stitch took 0.49 ms at 1080p against 0.8 ms, and 1.88 to 1.90 ms
      at 4K against 2.0 ms (medians of three in two runs, against amendment 6's `fs_project`
      baseline of 0.22 and 0.77 ms; the same runs' projection on the stitch's views read 0.20 to
      0.21 and 0.76 to 0.77 ms), so neither redirect is needed.
      `zero_copy_pair_frame_matches_the_copy` and `shared_vulkan_pair_frame_matches_the_copy` passed
      at 0 LSB on both views, with no slot mismatch and no GFX11 R8 signature.
      `goldens_on_host_llvmpipe` passed. Two checks failed, the poles' implicit-LOD control in
      `goldens_on_gpu_match_reference` and the seam difference's count in `rung2_on_radv`, and unit
      (e) changed both (above); every other RADV row met its checks. odin's rerun at aef3e69 (PR
      #41) passed `goldens_on_gpu_match_reference`, `goldens_on_host_llvmpipe` and `rung2_on_radv`
      twice, every line the same: the poles' camera-track control 65303 to 65410 pixels at 255 LSB
      on RADV and llvmpipe, RADV's implicit-LOD pictures 0 pixels apart (measured only), and the
      seam difference's control (lens 1's centre moved 2 px) 5344 pixels past 18.32 LSB, where the
      held picture is 51.55 dB and 5.87 LSB.
    - **The M3.7 row's budget (19.6; Pat's card).** The slice's new Tier 1 adds about 10.0 s on the
      cloud's four cores by each test's own cost, or its binary's growth where the test shares one
      (the goldens binary's dfish modules about 7.8 s, `rig_shader.rs` about 0.8 s, look's `.insv`
      tests about 0.56 s, `frame_insv.rs`'s GPU tests about 0.31 s, `tier2_frame.rs`'s about 0.23 s,
      rung 3's GPU test about 0.17 s and `upload.rs`'s about 0.16 s), and about 10.5 s with its five
      harness tests in the goldens binary (about 0.5 s); the binary takes 18.27 to 19.69 s, from
      10.38 to 11.23 s without M3.7's tests. Pat's card recommends raising the row from 7 s to 10 s
      and isn't answered, so the row stays at 7 s with the overrun named, and M3's budgets still sum
      to 137.5 s, about 138 s added to `cargo xtask check` (amendment 9); at the measured 10.5 s
      they would sum to about 141 s. No fixture was shrunk and no check cut; a cut that would fit,
      such as rung 2's own renders of rung 1's pairs, is Pat's to choose.
    - **Handed on.** To M3.6: when the table refuses a camera model, `pair_reads` and
      `equirect_doubt` shouldn't call its pair stitchable; give that refusal words of its own (not
      `INSTA360_NO_CALIBRATION`'s "no calibration") and a test through a project and `check` with a
      refusing table entry; its brief, written on 2026-11-11 against M3.5's plan, is read again
      against the new main. To M3.10: the pane shows each lens's band as F025 built it. To M3.18:
      `fs_eac`. To M3.20: `fs_project`'s caps and the media's caps groups. From unit (b): a `Seam`
      constructor that takes strips, and `num()`'s NaN and infinities.
    - **Open.** The LOD margin; frame's `--stream` hint (N9); the 19.6 card; the seam difference's
      PSNR and SSIM floors and `rung2.json`'s new keys (unit (e)); the PNGs' 61 kB over the guess.
    - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 10); 19.6's M3.7
      line (the overrun, the row kept at 7 s); and 22.1's M3.7 row (a pointer, and look by the
      bytes). Each but the header's count is marked [amendment 10].
11. **What M3.6 settled (2026-11-29).** These override the sections they name, which are not
    rewritten. D64 and D65, whose fit halves M3.6 completed, the slice's dated notes in DECISIONS
    (on D22, D28, D33, D47, D48, D64, D65 and D68), `docs/research/m3/fit-clip8.md`, `fit-clip9.md`
    and `fit-clip10.md`, and PROGRESS's M3.6 note hold the detail; where one of them says otherwise,
    this item holds. The slice was built on the types its units share, in four units (the check
    passed at 8737519), reviewed afresh at 2657325 (R1 to R47 stood, 3 major, 20 minor and 24 nits,
    and eight findings were refuted), fixed in a round of five groups (engine, tests, surface,
    reruns and docs), and polished in a round of its own (P1 to P3 and its review's four findings,
    two of them fixed in code).
    The orchestrator settled five points within the plan (below); Pat may overrule any of them.
    - **The orchestrator's five settlements (4.3, 8.5, 8.6, 8.8, 8.9, 19.4's 2c row; 2026-11-29).**
      (1) `samples_lens_offset_is_zero` passes where no k ≠ 0 beats k = 0 by 5 σ over two or more
      windows, and records "not decided at 5 σ"; its control is a planted late lens (the Tier 2c
      gates, below). (2) `samples_thumbnail_orientation` holds the twist about the vertical within
      1° and prints the tilt without judging it, and reads no record 3. (3) The X5 row's evidence is
      a sentence for people, with no counts (P1; the row, below). (4) U6: while Q5 is open on
      footage, the entry keeps the V6 reading the classes were judged under (RadialOnly on clip 8)
      until take 14. (5) The dev profile is the slice's: rig-fit, the Tier 2c gates and `cargo xtask
      fit-matrix --dev` run in it (below).
    - **Stage F on the best group (8.4: "for each surviving class and for V3 and each V6
      reading").** One full stage F runs, on the best group, always fitted from its own rig (it
      leads, or it gets a Jacobian of its own) and under the reading stage J tells; the other groups
      and the alternatives are linear solves on predicted fields of the same strips. A pass runs
      again when a V6 reading, generation or translation reading ranks first, isn't the one the pass
      ran under, and beats the pass's own by condition 2's margin, at most three such switches and
      one change of leader. A pass that ends on a class failing condition 1 is followed once by a
      search over classes and readings together, whose report is kept only where it beats the
      earlier one by condition 2's margin, or passes condition 1 and fits better. What lies past the
      strips' search counts against a candidate: a row that can't be read is a residual as long as
      the search in stage F's cost, and a stage J answer read on under half the informed bins has no
      residual. Stage G scores 4608 candidates (2304 after 8.4's filter) by one band NCC over 10,080
      directions times the covered share, about 2 s plus 0.4 s a frame in the dev profile, far under
      8.4's "about a minute in release". Why: a full stage F for each class and each of the 21
      readings is a different design, and a rig-fit run on ten frames already takes 117 to 181 s on
      clips 8 and 10 (the fit itself 79 to 104 s).
    - **σ (8.4's noise floor).** As written: the larger of the sets' spread and the standard error,
      never under 0.05 px at 3840² (`Stats::sigma_px`). The standard error is the median, over the
      bins, of the standard error of each bin's weighted mean residual, each row's variance taken
      along the directions its weight informs (px(e)²/λ1, plus px(e⊥)²/λ2 for a row informed both
      ways), the scatter taking one degree of freedom from a bin of lines and two otherwise (R2). σ
      is taken from stage J's judged fit, or for Q6 from the class head's held fit. Before R2 the
      bins' standard error took the along-seam variance a line can't inform and set σ at 107.7 px on
      clip 8's gate run, against a spread of 0.03 to 0.29 px, so condition 2 could never pass on
      footage. σ is now 0.318 px and 0.155 px on clip 8's first run (the spread, then se_px for Q6)
      and 1.996 px and 2.289 px on clip 10's (the spread in both).
    - **Stage J's tolerance (8.4).** As written, with no departure: each determined direction is
      held within max(0.05°, 3σ) of its own (R5). Candidates are first bound within 10° of each
      other, and survivors under 0.05° apart are merged into groups. The report records
      `tolerances_deg` (NaN where undetermined) and `tolerance_deg`, the loosest: 0.375° on clip 10
      from the placeholder and 0.590° on the gate's run. A hidden `one_tolerance` knob keeps the old
      single tolerance, for the control only.
    - **The allowance (condition 1, F019).** In each 15° sector it is half the greatest distance
      between any two of the sector's shifts, under the clutter at its nearest and at its farthest
      stated depth, and the allowance is the median of that over the bins more than 30° from the
      nadir, at 19 px a degree. On clip 8, at its stated 1.5 m and 3 to 5 m, it is 0.1203° (2.29
      px); on synth's X5-like rig at those depths 0.1230° (2.34 px); in the open 0.18°; and 0 where
      no depths are stated (clips 9 and 10). It is a bound, not a simulated fit of 8.4's "residual
      one q per sector leaves". 8.5's F019 must_fail holds "no class over 0.1° in roll": at the
      clip's allowance the roll neighbour (0.06°) also meets condition 1, and conditions 2 and 3
      separate it.
    - **Condition 3 and the ground's height (8.4).** Condition 3 needs two sets at least: where no
      bin has a second frame the noise isn't measured (se and covariance NaN, σ at its floor), so a
      one-frame or one-set clip settles nothing the rule judges. Where no tripod height is given,
      stage F frees the ground's height, and so does every fit that judges a candidate (R24): the
      held fits that rank the classes, stage J (from stage F's height for the best group), every
      answer's fit and the search's. With a height given it is held everywhere and freed only as the
      check. Only an open take with no height given reads this, and 8.6's usable take asks for the
      height, so no departure is left.
    - **Fitted (8.4; 8.6's Q6 redirect).** When no class predicts the rotation, the entry is read
      under the group stage F fitted (`Judge::fitted_under`): its simplest member with the fitted
      extrinsics, and under the up-and-down rule the quarter turn that holds the nadir below the
      fitted rig, not classes[0]'s binding and turn (R1). Q6 settles only where stage J names the
      class Q6 ranks first and no reading is told from the one the classes were judged under.
    - **Q5 and U6 (8.6).** "d5 to d12 not measurable", with `RadialOnly`, applies only where every
      V6 reading's predicted field lies within 0.05 px of the best's, the fields taken at stage J's
      rotation (turned into each reading's rig's axes), scale, q and height, under stage J's unwrap,
      read along the seam where Q5 reads, NaN counting as differing (`ReadingRow.apart_px`). Where
      the residuals don't tell the readings apart but the fields differ, Q5 is open and the entry is
      provisional under the reading the classes were judged under, which it keeps until take 14
      (settlement 4). On clips 8 and 10 the fields lie 1.4 to 29.8 px and 4.6 to 30.9 px apart, so
      Q5 is open and the row's RADIAL_ONLY is the reading judged under. Before R3 the code took
      condition 2's margin on the measured residuals, which in the review's probe settled RadialOnly
      where it ranked 5.8σ worse.
    - **P-GAIN (4.3, 16).** The gain is the ln of track 1's lens over track 0's, whatever binding
      leads (R4). Its first numbers, for R, G and B: −0.0120, −0.0365 and −0.0602 on clip 8 (track
      1's lens 1 % to 6 % darker in the band, bluest most, well outside the sets' spread), and
      +0.0121, −0.0029 and −0.0000 on clip 10, all within 1.2 %.
    - **The member, the binding and the upright (8.6's Q6, Q2b and up-and-down rows).** Three
      departures, each from a failure on clips 8 and 10 and each with a test that failed before its
      change. (a) `pick` takes the base's own member wherever the base is among the members the
      entry may take (those both scenes' classes hold, or the class's own where they share none),
      otherwise the simplest: without it the gate's entry wandered among members the fit can't tell
      apart, and no row was its own run's entry; the gate's hold shows the row is a stable member,
      not the only one. (b) `Ruling::rebound`: where Q2b keeps a binding other than the named
      class's, the member comes from the kept binding's best class, since otherwise the entry is a
      geometry no class chose (on clips 8 and 10 it fell in the class clip 10 ranks last of eight).
      (c) Where no quarter turn passes, or several do, the entry writes the turn the fit carried,
      the one that holds the base's nadir below the member's rig, recorded as open; where the
      horizon rule passes one turn and record 2 disagrees, the horizon's turn is written, recorded
      as open. Twins hold the camera a quarter or half turn round, and a literal 0 laid clip 8's
      first entry on its side.
    - **The tz rule (8.6's tz row; amendment 7's F021).** It is keyed on Q4, not on the takes being
      stand-ins: AsStored until Q4 is settled (`Rules.scale_settled`); once it is, AsStored "to be
      fitted" where the sectors' median q lies outside 0.4 to 1.0 m⁻¹ under the first-ranked
      reading, the ranked reading where that is decisive, and AsStored otherwise.
    - **The rules' words (8.6; 22.3's `verdict`).** The entry's `ruling` is the rules' full text,
      with the counts: Q6 names "the n of its N members the second scene's class holds too" where n
      is under N, the tz text names the first-ranked reading, and Q5 names the residual floor's
      branch only where the Floor question is asked and open. The entry's evidence is a sentence for
      people (the row, below). A failed gross rule returns the base geometry, unstitchable, under
      settled rules too. On the takes a redirect that is its row's last word says what the row took:
      "V3 or V6 is V6, the one the file marks in use" (8.6's redirect, the file in place of field
      136) and "the translation is read as stored, its two readings not told apart" (the tz row, in
      range and not decisive), so a settled entry's evidence names no question open; on stand-in
      clips V3 or V6 stays open, as take 14's question, and holds the entry back. The questions come
      in `QuestionId::ALL`'s order, which is 8.6's table's but for Q5 before Q6.
    - **The Tier 2c gates (4.3, 8.8, 19.4's 2c row; settlements 1 and 2).** (a)
      `samples_lens_offset_is_zero` fails where some k ≠ 0 beats k = 0 by 5 σ, naming its k and
      margin, and where fewer than two windows qualify, since with no standard error the clip wasn't
      measured; otherwise it prints "not decided at 5 σ" with each k's margin and passes, and
      P-TRK's pixel half stays open. Its controls run first: a synthetic pair with lens 1 planted a
      frame late, found at k = −1 by 48 σ, and that pair's first window alone, refused. The rows
      read a frame on (`LensOffset::late`) are an identity of the sweep, printed only, and no
      control. On clip 9 the margins at the four k ≠ 0, over its four windows, lie 1.9 to 2.8 σ
      above 0, and on clip 10, over its six, −1.5 to 1.8 σ about it. 4.3's "k = 0 by 5σ" and 19.4's
      row read so. Why: static misregistration biases the sweep (its lowest rms is at k = −s/ω), so
      on footage no k is told from 0 at 5 σ. (b) `samples_thumbnail_orientation` holds record 2's
      registration with our stitch to a tilt about a horizontal axis: the twist about the vertical
      within 1° (−0.880° on clip 8), the tilt (14.478° about (−0.899, 0, −0.437)) printed and not
      judged. Its controls are a quarter turn about the vertical (+89.12°) and the lenses' pictures
      swapped (+179.22°). Why: the thumbnail is the camera's stitch, levelled by gravity (the
      accelerometer reads a 14.13° tip), and ours isn't. An upright a quarter turn wrong about the
      front lens's horizontal axis reads as a tilt, so the gate doesn't hold the upright.
    - **The thumbnail's clip (8.6's up-and-down row; 8.8's "at frame 0").** The check runs on clip
      8, not on clip 10's frame 0: the thumbnail isn't frame 0's picture (clip 10's lies 62.43° from
      its frame 0; clip 8's matches frames 400 and 800 at NCC 0.956, against 0.805 at frame 0), and
      the check holds only where the camera stands still. The horizon rule abstains indoors (61.8°
      to 88.5° of tilt under every turn), so `upright` is open until take 14.
    - **U13 (3.2's row; 11.1's `CalibSnapshot`; amendment 7's F041).** Clip 8 carries it: both
      lenses read as A, B and C under the floor written before the run, 6 se within the points' 23.1
      px on the nearer axis (se 1.11 px and 3.08 px), each with 2.2 px to spare. On clip 10 track 0
      reads as A to C (se 0.28 px) and track 1 (4.02 px) isn't told. D is left out and map D isn't
      built; `window_offset` stays stored and unread, with no schema change; insta360.md 4.4 records
      why. U15 stays accepted: the circle sits 10 to 21 px from every stored centre. The floor was
      changed once after the first run (to 32.7 px) and restored at review.
    - **F021 and schema 3 (6.2, 11.1, 11.2, 22.2; amendment 9's choices 6 and 18).**
      `TranslationConv { AsStored, CameraCentre }` replaces the sign, and the project file is schema
      3 (its fixture `schema3.spherecut`, blessed through `testkit::bless`), reading schemas 1 to 3;
      `schema2.spherecut` is frozen as M3.9 left it. A schema 2 "negated" under stored extrinsics is
      refused as invalid, naming the media and telling the user to set "as_stored" and check the
      seam, or make the source again; under fitted extrinsics it loads as "as_stored" with the
      translation as written, since a fitted translation is the fit's own (R16). "camera_centre" in
      a schema 2 file is refused as edited, and "negated" in a schema 3 file is malformed. The
      negated t is kept only as a must_fail control. The tune's frame under stored extrinsics stays
      as `sphere::rig` composes it (choice 18): on the row E_b lies 0.48° and 0.91° from the
      identity, so nothing moves it and no schema 4 is needed.
    - **F017 (8.6's Q4 sentence; risk 1).** Clip 8 doesn't rank A against C: from the placeholder
      all three maps are flagged (`suspect_scale`), and from the row none is, leaning A or B. Q4
      stays C until take 14; the thumbnail breaks no tie.
    - **The dev profile (8.5, 8.9, 19.4; settlement 5).** rig-fit, the Tier 2c gates and fit-matrix
      ran in the dev profile (render, testkit and camera at opt-level 2, sphere and synth at 3), and
      no stage needed release. `cargo xtask fit-matrix` keeps release as its default, as 8.5 writes
      it, and the push rule's runs pass `--dev`; 8.9's `--release` is the dev profile.
    - **The X5's row (5.3, 8.6; settlement 3).** Binding Reversed, canvas C, the stored angles
      composed as yaw about Z, pitch about Y and roll about X negated with a −90° roll offset, turn
      Y, tz AsStored, upright Zero (open), V6 RADIAL_ONLY; Provisional and stitchable, the gross
      rule having passed on both clips. Its evidence is the verdict's sentence for people, built
      from the status, the scenes (as `rig-fit`'s kinds name them, and as stand-ins where they are;
      two reports in the open are one take at two headings), each rule's clause (what it settled on
      or found, in the plan's words where it has them, in `QuestionId::ALL`'s order) and the
      questions left open, ending in the note's path, with no count, none of the code's spellings
      and no "base". On clips 8 and 10 it is "On stand-in clips, a wall and a turn: the lenses
      stitch; the lens order is indistinguishable at the seam; the V6 reading, the lens angles, V3
      or V6, the translation and up and down are open. Provisional until takes 14 and 15.
      docs/research/m3/fit-clip8.md" (255 characters). Unit (d)'s run from the placeholder and the
      gate's run from the row print the same sentence; the row holds it as printed, and the gate
      compares it word for word. It stays provisional until takes 14 and 15 (M3.12).
    - **Report and entry (22.3).** `FitReport` and `Entry` are version 3, and a version 2 report is
      refused. `Entry` is (version, geometry, stitchable, ruling, fired); the report keeps its 16
      keys, NaN written as null. `rig-fit` prints the ruling on its `entry:` line, and the notes
      quote it.
    - **`superseded()` (11.4; amendment 9's choice 17).** It still compares a provisional entry's
      evidence, and with no count in it a different evidence means a different reading of the rules
      (a rule that fired otherwise, other scenes or another note), not another count. The other way
      round it is blind: a change that moves a convention while every rule fires as before leaves
      the evidence, and the projects made under the row, as they are. Whether it should also compare
      the conventions and the status is open, a hazard for M3.12.
    - **rig-fit (8.9).** Beyond 8.9's list it takes `--second`, `--known-row`, `--note <docs path>`,
      `--tripod-height`, `--turns`, `--wall`, `--clutter`, `--frames` as a comma list, and the
      hidden `--given`; it is a binary of its own behind cli's `fit` feature, not an agent tool.
      `--known-row` requires `--note`, which is checked for its shape only, and is refused for a
      file with no model or with a model the table doesn't list. frame's `--geometry file=` takes a
      geometry whole, as `rig-fit --json` writes it, in the table entry's place, with the other keys
      over it and the file's own evidence; the Euler and V6 spaces and fitted values, which
      amendment 8 left to M3.6, have no key of their own, since choosing among them is the fit's.
    - **fit-matrix and the push rule (8.5; 4.1 rule 6, changed in place; amendment 7's F020 and
      F060).** The whole `cargo xtask fit-matrix --dev` runs 28 rows (six geometries, each at R = ∞
      in two headings and at 1.5 m, and the planted truths) in 1124 s on 4 cores (1150 to 1246 s
      before the fix round), about 19 to 21 minutes, not 8.5's 15. Stage G's plan is shared between
      the fits of one calibration. The second heading is a half turn about +Y, not 8.5's 90°.
      `--only push` (geometry 1's three rows, f019-wall-clutter, binding-common and f026-mirrored)
      takes 130 to 145 s. `cargo xtask props` runs the property tests of the crates a diff touches
      and of the crates that link them at 100,000 cases (1974.9 s over all 20 targets when
      Cargo.lock is touched). The polish round changed `render::seam::fit::verdict` twice (01999c2
      and 36dcdca) after the slice's last whole `fit-matrix --dev` (at 0510bea), and ran `--only
      push` after each (6 of 6 rows hold, 142 s and 145 s): the matrix compares entries with their
      evidence blanked, and neither change moved an outcome or a status, so no row can move; the
      whole run is the orchestrator's.
    - **Clip 9 (22.1).** It is recorded as refused: at every 15th frame 2 of 127 frames are at rest
      (1035 and 1605), and the fit needs 5 (`TooFewAtRest`). fit-clip9.md carries the scans and the
      offset gate, with no fit report.
    - **The review's findings (amendment 7's M3.6 bullets).** F017, F019, F021 and F041 as above.
      F020: the matrix's cost is measured (above) and its push subset named. F026: the matrix's
      `f026-mirrored` row plants a camera mirrored on both lenses, which a handedness check catches
      (0.061 against 0.233 rms on Grid) and the seam doesn't; the check on clip 8's still can't be
      read, since no text is on its wall (fit-clip8.md), so nothing on footage tests handedness yet.
      F029: fit-clip10.md lists clip 10's stretches at rest after each turn, the longest scanned
      again at every frame (442 to 500, 1.97 s). F060: `cargo xtask props`, and rule 6 reads so.
      F067: `bench_render_lens_x5_like_pair` calls `require_hw_run`, and sphere's twins and
      edge-scan properties and render's `tests/seam.rs` keep proptest's failure files. F138:
      `pats_v3_and_v6_hold_v1s_radius` holds Pat's V3 and V6 at 100° within −0.080 % to +0.029 % of
      V1's radius, and V3 to V6 within 1.1 px over 60° to 100° in the 3840² track under map C (0.69
      to 0.85 px), the bound read in track pixels, not canvas pixels (lens 1 is 1.189 canvas px
      apart along x). F139: no model refuses a pixel inside its circle at θ_max − 0.1° (none of
      1,017,052 over 35 models at 192²; control, a half-degree ring refused on V3), and rung 0's
      `RUNG0_DRAWN` is 4 standard deviations of the draw's own scatter (1.6 to 1.7 % on the X5-like
      lenses), where a flat 5 % passed an inverse refusing 88° to 90°. F143: `round_trip` counts
      refusals apart from misses (`RoundTrip::missed`).
    - **A camera the table refuses (amendment 10's hand-on).** `still::pair_reads` is false for a
      camera whose row says `stitchable: false`, and check, look and `equirect_doubt` give the
      table's reason in words of their own, "an Insta360 camera's pair of lenses (dual fisheye) that
      isn't stitched (<the table's words>): shown as its lenses" (look's warning `not_stitchable`),
      never `INSTA360_NO_CALIBRATION`'s; look's too-many-tiles refusal says so too (R15). No
      camera's row refuses, so the tests' file names a row of no camera (`known::REFUSED_FIELD_2`),
      which `a_refused_camera_isnt_called_stitchable` runs through project create and check. What
      project create makes of such a file is as it was, a dual-fisheye source with no warning, since
      `camera_source` reads no refusal: amendment 9's handed-on `stitchable: false` rows, M3.10's
      and M3.11's.
    - **19.6 (the M3.6 row, changed in place, and the M3.7 row).** The fit's recovery row is kept as
      written, 15 s, with the overruns named: `fit_recovery` 81.1 s (81.0 to 91.5 s); render's `fit`
      binary 11.81 to 12.24 s for 44 tests against its printed 3 s; cli's `rig_fit` 2.82 to 3.22 s
      against 3 s; `rig_fit_e2e` 25.69 to 28.5 s, under its own 45 s, and tier2_fit's two Tier 1
      tests 0.000 s and 0.001 s, under 0.5 s each, with no row; `frame_insv` 1.83 to 2.17 s against
      1.9 s. The slice's four new binaries come to about 121 to 125 s by those ranges
      (`fit_recovery` at 81.1 s), and to 129.45 s in the check at 8737519 (`fit_recovery` 81.04 s,
      `rig_fit_e2e` 33.58 s, `fit` 11.78 s and `rig_fit` 3.05 s, the review's sum, which Pat's
      card's "about 130 s" rounds), near M3's whole 137.5 s. No check was cut and no fixture shrunk.
      Pat's card of 2026-11-29 on the row is open; the orchestrator recommends running
      `fit_recovery` and `rig_fit_e2e` before merges and in `fit-matrix`, not in every check, and
      every test's gating stays as built until Pat answers. For M3.7's row Pat chose on 2026-11-28
      to keep 7 s and look at it again when M3 is done, so M3's budgets still sum to 137.5 s.
    - **Open.** The row's wait for takes 14 and 15 (M3.12): the fine class (the tilts), Q4's A
      against C, the V6 reading (Q5), the binding (Q2b kept Reversed where the seam can't tell), tz
      (AsStored before Q4) and the upright (open at Zero); on these stand-in clips every judged
      question passes condition 1 and fails condition 2, and nothing but the gross rule is decisive.
      `superseded()` and the conventions (above). P-TRK's pixel half, with no offset written
      anywhere: an offset found later waits for a design note on a per-lens origin shift, never
      `LockSpec.offset`. F026 on footage. Whether the thumbnail gate should bound the tilt (near the
      accelerometer's 14.1° tip). The sentence's 255 characters against an aim of about 200, which
      only dropping the open list would meet. `QuestionId::ALL`'s order (Q5 before Q6), which a
      reorder would change in every report and in the row's words, with the gate and the placeholder
      run to be made again. Q2a's redirect ("Pat redoes take 15"), a last word that doesn't hold a
      settled entry back, since the screen side lives in the table's row, not the `Geometry`. From
      the units and the fix round: the two meanings of "late" (synth's `late_frames` and
      offset.rs's), with `LensOffset::late` a third; R9's code half in cli's `fit.rs`; R6's strong
      form (`FitTest::no_margin`); R7's test module in judge.rs; past-the-search's fault on one
      noise draw; F021's older tz control; the circle gate's control, which needs a lens the decode
      can't tell; whether `--note` checks that its note exists; R18's planted signature under its
      own geometry; a horizon in rig_fit_e2e's scene; and the probes' regression test (P4, left out
      at 0.227 s in the fit binary).
    - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 11); 4.1's rule
      6 (`cargo xtask props`, and the whole `fit-matrix --dev` after a slice's last change there,
      `--only push` before each push after); 4.3's pixel half of P-TRK and 19.4's 2c row (the
      offset gate as settled, and the thumbnail's twist); 8.5's matrix (its time in the dev profile,
      and the half turn); 8.8's thumbnail (the twist held, the tilt printed); 19.6's M3.6 and M3.7
      lines; and 22.1's M3.6 row (a pointer). Each but the header's count is marked [amendment 11].
12. **What M3.10 settled (2026-11-30).** These override the sections they name, which are not
    rewritten. D70 (drafted in M3.10), the slice's dated notes in DECISIONS (on D40, D54, D55 and
    D67) and PROGRESS's M3.10 note hold the detail; where one of them says otherwise, this item
    holds. The slice was built on the types its units share, in four units ((a) the open flow and
    the source's edits, (b) the viewer, the overview and the lock's notices, (c) the Stitch pane,
    the bench and the twins, (d) integration; the check passed at bf47c02 and again at 7685b6d),
    reviewed afresh at 7685b6d (47 standing findings, which four merges made R1 to R42: 1 major, 21
    minor and 20 nits, none refuted outright) and fixed in a round of four groups (the app, the
    pane, playback and the runs, and the docs) ending at a695b04; the push rule's runs come after
    it, before the merge.
    - **What a camera's file opens as (13.1, 13.5, 5.3; D54; 22.1's row (a)).** The making job asks
      `source::make`, through media's `camera_source` on the job, what a camera's file is: one whose
      calibration reads and whose source `validate` takes gets an untitled project whose media is
      that dual fisheye (the table's geometry with the generation the file names, `Tune::default()`,
      gains off, front track 0), and opens locked and stitched. Departing from 22.1's row, which
      shows "a `Known` entry with `stitchable: false`" as lenses with a notice and says nothing of a
      project: a file without a calibration, one whose source is refused, one of a camera the table
      doesn't stitch, a two-lens file that names no camera, and a camera's file whose first lens
      can't be opened (R5: the making ends there, where it waited for that lens for good) get no
      project, each shown as its lenses with a notice that says why. The first three have a notice
      of their own (`NoCalibration`, `NoCalibration` carrying `validate`'s words, `Unstitchable` in
      the table's words) and `Lenses`; the file that names no camera has `Lenses` alone
      (`LENSES_NO_CAMERA`); and a first lens that can't be opened has the failed open's notice and
      the lock's refusal (`"open"`), with no `Lenses`, since a refused lock's `LockRefused` says
      itself that the file is shown as its lenses (R6). Why: a project of lenses gives the window
      nothing to reframe (D70's Considered). An agent's project of a camera the table
      doesn't stitch, which `project create` still makes a dual fisheye (amendment 11), is kept and
      shown so. A project's camera source opens in its own order: the probe's lenses and the
      source's tracks are compared as sets, and `stitched()` asks for the order, so a source naming
      `[1, 0]` is stitched with each block on its own lens (R2).
    - **The one-click edits and 11.4 (11.4, 13.3, 13.5, 18.2; amendment 9).** Stitch it reads the
      camera's source again on a job. Treat as equirect is an Edit menu item for any media whose
      source isn't equirect, and makes a camera's pair one picture and no more: the one-stream file
      whose tag names another projection (docs/PROMPT.md's "tag a file as equirect") isn't served,
      which is M3.19's by Pat's choice of 2026-11-28. 11.4's "on load and on add" is on a project's
      open, at each change of its revision and when the probe answers, since the window adds no
      media. Its words follow amendment 9: where the table's entry is settled, 11.4's sentence and
      "Lens geometry measured"; where it is provisional, "the built-in table of cameras holds a
      different guess (…). Use it?" and "Lens geometry replaced by the table's". The notice's button
      is "Use it", and 13.3's **Use measured geometry** is that or **Use the table's geometry**.
      13.5's "once per media" is a notice raised while its reason holds and, once dismissed, kept
      dismissed while its file is open, through its lapsing and holding again.
    - **The viewer (13.2).** `DrawKey` is as 13.2 writes it, both lenses by track, a stream of its
      own repeating its slot and frame (`DrawKey::one`). `Doc.rig` isn't rebuilt by the source's
      revision, which a preview doesn't move: `Doc::sync_rig` builds it again exactly when the
      source (its gains among it), the tune in use (the pane's preview standing in for the stored
      one), the lenses' sides or rung 5's default-tune switch change, and `rig_rev` counts the
      builds. `stitched()` sits beside `raw_view()`: a locked pair, a calibration the table
      stitches, a rig built, the pair open in the source's order, and Raw lenses off. Each pass
      packs the rig once for the slots it shows (`pass_picture`), and the viewer and the overview
      draw that one uniform; a pass without both lenses at one clip time paints the placeholder (R1,
      whose control takes the guard out). The packer's refusal lets the doc's rig go and raises the
      Rig and `Lenses` notices, as the builder's does (R6). Raw lenses' circles are each lens's own
      angles, 90° and θ_max through its model, not where `Rig::texel`'s parallax-corrected ray puts
      90°, about 0.46° further out at the default q. The overlay's per-lens decode is a locked
      pair's alone, by the player's stream ("track 0 …"), any other open's streams given together
      (R39). `ViewerResources::new` builds the six rig pipelines (both filters, under debug off, the
      weights and the seam difference) with the window, about 205 ms on lavapipe where it took about
      24 ms, and never on a pass. The export window's "Stitched export arrives with M3.11" is shown
      by the open's streams (more than one column), so a pair shown stitched gets it too, with Start
      off. 13.2's cites into the app predate M3.8 and M3.9; the code is found by name (`picture_ui`,
      `raw_view`, `overview`).
    - **The overview (13.2; amendment 5's 160 px; D55).** Two changes of means. The band and the
      axes are painted by egui's painter from the rig (`overview::rig_marks`, made again only when
      `rig_rev` changes), where 13.2 drew debug 6 at low alpha into the thumbnail; and amendment 5's
      160 px is met by the thumbnail's own size, never under `STITCHED_MIN_PX` (160) physical
      pixels, drawn 1:1 with a narrower pane clipping it, where the amendment rendered at 160 px or
      more and scaled down. Why: the weights' mode is a second draw a pass, where the painter's mesh
      draws the rig's own band; and on `insv_small()`'s rig a 128 × 64 thumbnail leaves 378 px
      (4.61 %) uncovered, and 160 × 80 none. A file shown as its lenses has no thumbnail.
    - **The Stitch pane (13.3; amendment 10's M3.10 hand-on).** It is 13.3 without its Exposure
      (M3.15) and Profile (M3.16) lines and without Measure seam and Estimate distance (M3.13).
      **Lens A** and **Lens B** are calibration blocks 0 and 1, the track in each heading ("Lens A,
      track 1" under the X5 row's Reversed), never front and back until take 15 says which (M3.12).
      Advanced holds eight conventions where 13.3 lists seven, the turn axis added, each a switch of
      its type's own values and one `set_source` with status `user` and evidence naming the switch:
      the binding (Swap lenses' edit), the canvas map, the stored angles' Euler class as six
      switches (its axes, its order, the three signs and the roll offset, since `EulerConv` has 1152
      values), the turn axis, the translation, the upright, the generation, and the V6 reading under
      V6 alone (all 21 of `V6Reading::all()`). A fitted canvas map or fitted extrinsics are a
      read-only line that wraps at the pane's visible width (R7), and under fitted extrinsics the
      turn axis and the translation are disabled. `xi_delta` has no control, and every edit sends it
      as stored. A lens's seven numbers and the seam's width and distance (a slider linear in q from
      0 to 3.34 m⁻¹, and metres with ∞) preview on a clone only while held (`Form::settle`), a
      refused value keeping the last preview with `validate`'s words (R13), and are one `set_stitch`
      on release; a change held when the tab goes behind another is kept as one step (R33).
      Amendment 10's "each lens's band as F025 built it" is shown as its least and greatest width
      round the seam (`band_range`, arithmetic on the rig's fields: "Band about lens A: 9.43° to
      10.57°"), since a tilt between the axes widens the band on one side of the seam and narrows it
      on the other: at lens B yawed 8° with a 4° seam the weights' band runs from 0 to 11.45°, where
      the one figure first shown read 4.00° (R3). `band_range` copies `feather_at`'s room term from
      sphere, which a sphere method would replace.
    - **The lock's notices (13.5, 9; amendment 6; D67).** The app now gives the player's
      `LockRefused` (a warning) and `LensShort` (a note), which it passed over. `LockRefused` has
      words of its own for each field: the slot floor's `"slots"` answered by the notice, with the
      GPU memory notice's advice, and no fresh `Player`; a failed member's `"open"` its own;
      "timing" naming each case the player refuses on it, a fragmented MP4 and tables that couldn't
      be read among them (R32). `LensShort` names the track until the doc has a rig, then the
      block's letter with its track ("Lens A, track 1"), reworded at once after Swap lenses (R31),
      where section 9 says "lens B has N fewer frames"; it is said only while the pair is locked
      (R30), and "once" is one banner drawn (R27). Each event is judged by the first fresh snapshot
      of the open it came under (`judge_lock_events`), and one from a file since closed is dropped.
      What is left of the late event: two pairs opened one after the other that refuse on one field,
      or are short by the same lens and count, can't be told apart, since an event carries no open's
      identity (D36); closing it needs the player to stamp its events with the open. A locked pair's
      play span ends at the pair's end, its shorter lens's, where it was stream 0's.
    - **The smoke run and `gui_smoke`'s stitched gate (13.5's Tier 2h; 19.4's row; 22.1's gates;
      R4).** `--smoke-raw-lenses` and `--smoke-yaw DEG` are hidden and only with `--smoke`; the
      document gains `stitched`, `streams[].decode_ms`, `asked.raw_lenses`, `asked.yaw` and the
      settled part's `ui.work`. `gui_smoke` plays clip 8 stitched at `--smoke-yaw 90` (the default
      view looks down a lens, the seam 90° to either side), and both X5 runs keep the raw view's
      pair gates (locked, 0 unpaired, 0 resyncs, drops counted as pairs). "UI p99 within refresh" is
      read as D53 reads the same words: after the first second each pass's own work at a p99 under
      one refresh period, and the interval's p99 left at every clip's 1.5 periods, with `stitched`
      true and at least 99 % of the expected UI frames presented. Why: under vsync the interval is
      the period itself, and no 60 Hz UI p99 in the hw-reports is at or under one period (207 rows
      over 41 reports, the lowest 17.0 ms), so the letter would fail every run on record. Pat may
      read the words by their letter instead (D70's revisit). The stitched run's screenshot carries
      the overlay and any notices (R36).
    - **The stitched bench and its twins (19.4's row, 7.2; 22.1's row (d)).** Built in (c), not (d).
      The perf pairs' `.insv` twins are each pair's bytes copied with synth's X5-like trailer
      appended (193,262 B more at 2880² and 230,535 B at 3840² on the short pairs), not files synth
      writes. 19.4's "0 dropped at ≥ 1.2× unthrottled" is read as two passes on a view turned 90°
      onto the seam (which blends 1807 of 20,736 px at 192 × 108 on synth's small file):
      unthrottled, every new locked pair stitched into the view with one stitch in flight at most,
      the GPU finishing 1.2 × 29.97 (35.964) stitches or more in each full second; in real time, no
      frame dropped after the first second, and every full second run. Both lenses decode on the
      run's hardware path throughout both passes (R9), and the stitches the GPU finished are
      counted, not the pairs put up (R10); skips, late presents, the share presented and decode
      drops are recorded and not judged. 8K30 and 5.7K60 are recorded. Its Tier 1 twin,
      `the_bench_harness_plays_a_stitched_pair`, holds its first pair within 1 LSB of
      `StillRenderer`'s (control, the lenses swapped: 62,158 samples past 1 LSB, up to 151), and
      needs two pairs drawn in its 1 s real-time pass (11 under a parallel run, 30 alone).
    - **Rung 5 and its hardware twin (11.5; 13.5's tests; 22.1's gates).** Rung 5 is held on 11.5's
      fixture with the first key's view turned 90° in yaw onto the seam, since the default view sees
      one lens and blends no pixel: the viewer's 693 × 338 rect, 7,561 of whose pixels blend, is the
      test's own `StillRenderer` reference of synth's truth within 1 LSB (0 past it); its
      `Tune::default()` control misses (64,520 past 1 LSB, up to 111) and fails D32's other-driver
      rule too (26.95 dB, SSIM 0.89072). The viewer's test on the small file holds only the lens the
      default view sees (R12). Rung 7's rung 5, which the ladder names without a test, is
      `rung5_on_the_hardware_adapter` (Tier 2h): the same window on the hardware adapter, held
      within 1 LSB of that adapter's own still and to lavapipe's by D32's other-driver rule, its
      control failing both; it waits for odin.
    - **`never_blocks` (13.5).** A camera file opened, and the pane held and Swap lenses taken with
      a pair locked, with no step past 250 ms and no camera read on the marked UI thread (control:
      the trailer read there panics); the slowest step was 157.1 ms at bf47c02. Its M3.14, M3.15 and
      M3.16 parts are theirs.
    - **19.6's kittests row (the M3.10 line, changed in place).** "app kittests ≤ 10 s (M3.10,
      M3.13)": at a35f384 `tests/stitch.rs` (18 tests, 1 ignored) took 15.39 to 16.24 s and
      `tests/stitch_pane.rs` (6 tests) 10.62 to 11.04 s by their own clocks, 26.4 to 26.9 s
      together, against the row's 10 s and the 7.0 s of it their `BUDGET_S` print (5.5 s and 1.5 s).
      At 7685b6d they took 20.3 to 20.7 s, and the fix round's windows and steps (R1, R2, R5, R7,
      R13 to R16, R27, R31, R33) added about 6 s. `tests/source.rs`, which opens no window, took
      1.46 to 1.48 s against its own 2.0 s, beside the row. The heaviest windows are
      `the_panes_edits_reach_the_picture` (9.85 to 10.30 s), `the_pane_fits_a_960_by_600_window`
      (8.27 to 8.69 s) and `a_lens_number_edits_only_its_lens_in_one_undo_step` (7.95 to 8.47 s),
      and every window's start builds the six rig pipelines, about 180 ms of it. The row stays at
      10 s on paper, with the overrun named and measured, and is looked at again when M3 is done, as
      Pat chose for M3.7's 7 s row on 2026-11-28; M3's budgets still sum to 137.5 s, and M3.13's
      share of the row is gone. No check was cut and no fixture shrunk.
    - **Handed on.** To M3.11: the export's refusal by streams and its "Stitched export arrives with
      M3.11" wherever the open has more than one column (a camera's pair made one picture by Treat
      as equirect among them), which the stitched export replaces; what a render makes of a camera
      the table doesn't stitch; and the landing playback lacks after a locked member fails a seek or
      a step before its end (amendment 6), on which no M3.10 check relies. To M3.12: the lenses'
      front and back names. To M3.13: Alt-drag, Measure seam and Estimate distance, with no share of
      the kittests row left. To M3.14: the fallback notice's proxy words and `never_blocks`'s LRV
      part. To M3.15 and M3.16: the pane's Exposure and Profile lines. To M3.17: `gui_smoke`
      stitched again, with an Auto analysis pending. To M3.18: a camera's EAC pair, shown as its
      lenses in words of its own (`LENSES_EAC_PAIR`) until the window stitches one. To M3.19: the
      one-stream "Treat as equirect". To playback: stamping the lock's events with their open (D67's
      late event). To sphere: a method for `feather_at`'s room term, which `band_range` copies. In
      the app: building the rig pipelines lazily, or at a pair's first lock.
    - **Open.** The stitched gate's reading, for Pat (above); odin's stitched `gui_smoke` run with
      its seam screenshots, the bench's gated and recorded rows and `rung5_on_the_hardware_adapter`;
      the kittests row, at M3's end; D67's late event; `ViewerResources::new`'s 205 ms; the
      overlay's per-lens decode named by the player's stream, so that under a `[1, 0]` source "track
      0" is the file's track 1; View ▸ Raw lenses offered for a refused pair, where it changes
      nothing seen; a refused rig's Rig notice left up after Treat as equirect, and a refused Stitch
      it's `NoCalibration` until the file is forgotten; `xi_delta`'s missing control; a layout saved
      with the Stitch tab, which an older build opens on the default layout; and the lock suite's
      flakes and the smoke run's R20 flake (PROGRESS's Known issues).
    - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 12); 19.6's
      M3.10 line (the overrun, the row kept at 10 s); and 22.1's M3.10 row (a pointer). Each but the
      header's count is marked [amendment 12].
13. **What M3.11 settled (2026-12-01).** These override the sections they name, which are not
    rewritten. D69 (drafted in M3.11), the slice's dated notes in DECISIONS (of 2026-11-30 on D52,
    D56, D57, D58, D64, D68 and D70; of 2026-12-01 on D50, D60, D69 and D78) and PROGRESS's M3.11
    note hold the detail; where one of them says otherwise, this item holds. The slice was built on
    the types its units share, in four units ((a) the export's pair, (b) every project renderer
    takes the pair, (c) parity, controls and benches, (d) integration; the check passed at fc048d4
    and again at 2b841a9), reviewed afresh at 2b841a9 (38 standing reports, which merged into R1 to
    R32: 3 major, 19 minor and 10 nits, with 12 more refuted) and fixed in a round of six groups on
    two lanes (the refusal, the export, the Tier 2 rows, the view, the heavy set and the docs)
    ending at d0349b7, whose docs a review checked (fixed at 517c030); a post round followed
    (6f2403b, d1822c1, 4b922ad and 8795dfc), with the orchestrator's settlements below, and a
    review of it was answered at 529bff7 and the commit of this sentence. The push rule's runs, now
    `cargo xtask check --merge`, and odin's rows come after it, before the merge.
    - **The decode (12's Decode; 4.3; amendment 4's K verdicts; D52, D69).** Two decoders on K1's
      path, as 12 writes it, the path chosen for each export by doctor's checks of lens 0's format
      (`pair_decode`): under Auto, Vulkan Video download where doctor's Vulkan check of the format
      works, else VA-API download where its VA-API check works and the render node exists, else
      software with the reason (`hw_unsupported` where a device's check fails, `hw_unavailable`
      otherwise); both lenses take the one mode, `Decoder::Vulkan` forces Vulkan Video, and
      `DecodeReport.path` names lens 0's. One stream's Auto keeps D39's VA-API while
      `SINGLE_STREAM_FOLLOWS_K1` is false, which F095's row is to decide. The window passes its
      startup doctor's decode checks to each export, and the export runs them itself while the
      doctor is pending. A lens that can't decode on, or whose decoding ends before its container
      says, fails the export naming the lens and both times, never matched by holding its last frame
      (the brief's Q3 and Q4; the early end is reached through the stage harness, R14). The export
      ends at the pair's end, its shorter lens's (`pair_end`), with the viewer's `lens_short` words
      byte for byte, and a locked member that fails a seek short of its end lands the pair on its
      last frame (amendment 12's hand-on, built though no M3.11 check relies on it).
    - **One refusal, in one set of words, on every surface (12's Render; 14; 22.1's row (b);
      amendment 9; D69).** Departing from 12 and 22.1's row (b), which have the zip catch a pair
      whose times differ and say "`not_yet` gone": `spherecut_export::source` holds every refusal of
      a camera's project, and the window, the CLI and agents give it in its words, agents naming the
      media by id (F051). An equirect source of a camera's pair is refused by what the file is
      (`not_equirect`, where it rendered lens 0 as an equirect until M3.11, amendment 9); a camera
      the table refuses is refused in the table's words (`not_equirect`); and a GoPro EAC pair, or
      an equirect source on a file probe takes for one, is `not_yet` until M3.18, since removing the
      code would render an EAC project's first track as an equirect. R1, the review's first major:
      the lock's timing refusal, which the export alone held, so that `look`, `compare` and `frame
      --project` stitched a pair the export refused and `check` passed it, is
      `Refusal::LensesDontLock { field }` (`pair_refusal`), over the seven fields playback's
      `LockGroup::differs` compares, read once both lenses' decoders open and before any seek or
      render, on agents' `look`, `compare`, `check` and `render`, the CLI's `frame` and `render`,
      and the export. Its code is `not_equirect` in agents and the CLI (agents' `next`: the file's
      raw view) and `cannot_export` from the export library (no new code); the window reads the
      lock's refusal from its snapshot on the same seven fields, never `open` or `slots`. The words
      no longer say "nothing stitches them". Why: a picture one surface renders and another refuses,
      or one refusal in different words on different surfaces, is what parity forbids, and M3.13's
      agent recipe builds on it. The arms are held against playback's `lock::differs` (doc-hidden),
      which export reaches as a dev-dependency only (R13).
    - **Rung 4 and the moving twin's turning rig (12's Tests; 11.5; 22.1's row (c); D52).** 12 holds
      rung 4 on 11.5's fixture against `render_still` of a rig the test builds. Its reference is
      `render_yuv` of `SourceFrames::Pair` with that rig, since `render_still` takes one frame, at
      the presets' smallest sizes `validate` takes (flat 1:1 at 1080, the first key turned 90° in
      yaw onto the side seam, and 360 at 3840 × 1920), 8 frames at High, the fixture in libx264 and
      libx265 each, as 12 writes. The fixture's seam lines don't move and its frame codes sit
      outside the image circle, so a frame-late control can't miss there: a moving twin of the
      fixture carries lens 1 late and both late, in each output's default codec (flat libx264, 360
      libx265). Built first with noise, the twin's 360 cell measured SSIM 0.97846, under PLAN's
      0.98, and was left out. The twin now turns its rig, a grid with no noise (1,846,221 B where it
      was 7,089,101 B), its 360 cell runs in Tier 1, and its floors were blessed again from three
      runs by D52's rule: (43.5, 0.9929) flat from 46.80 dB and 0.99598, (44.5, 0.9932) 360 from
      47.62 dB and 0.99625. Every cell keeps its floor by 3.03 to 3.45 dB and 0.00303 to 0.00309,
      and every control misses by 16.55 dB or more, but gains off on the Auto twin (5.56 dB under)
      and R11's held cell, whose held pair's time differs from the output frame's, with its gains
      read at the output frame's time (4.66 dB under its (42.5, 0.9925)). End to end, each surface's
      file is the library's byte for byte in luma, and only the tune-dropped control is repeated
      there; 12's other controls are the library's.
    - **The lag test (12's Render; D56).** The app's
      `the_export_yields_while_a_locked_pairs_lens_lags` steps the window with 150 ms gaps, since
      `stand_aside` holds every stage while the viewer plays until `AT_MOST` past the UI's last
      pass, and plays a 20 s file of the small spec, so that the viewer plays through every pass of
      both exports (unit (d)'s review: on the 3 s file the control's viewer stopped after 14 of its
      20 passes). 12's "two at 8" isn't reached in play, since a locked pair runs on 6 slots, and is
      held by a unit test alone.
    - **F095's skip (19.4; 22.1's row; D69).** F095's row, the 4K30 gate's project decoded on Vulkan
      Video, is recorded beside `bench_export_4k30_vaapi`'s gate, its path asserted from the warm-up
      on. Departing from the design's row, which fails where it can't run: where doctor finds no
      Vulkan Video decode of HEVC Main, the clip's format (`hevc8-5k7-30fps-noisy-20s`), the row
      reads "not measured" and the test reads skipped with `TIER2-SKIP`, after its gate passed and
      its four rows were recorded. Why: a machine without that decode can't make a recorded row, and
      a failure there would read as the gate's.
    - **What Pat sees, and the window's 2 s exports (22.1's row; Q8).** Clip 8 exported stitched,
      flat at yaw 90 and 360, from the window, the CLI and agents, under M3.6's provisional row: on
      the cloud box 2 s of each, from `spherecut render --range 0..2`, agents' `render` over
      `spherecut mcp` and the window's smoke run. Departing from 22.1's row, the window's exports
      are 2 s anywhere (the smoke run's `EXPORT_SPAN`); the CLI's and agents' whole clip comes from
      odin (H7). The three flat files are one file byte for byte.
    - **The 360 codec by surface (14; D51).** Departing from 12's one export: the window's
      `set_output` makes the codec follow the output's kind (360 in HEVC, libx265), agents'
      `set_output` keeps the project's codec (H.264), and the CLI's `--preset` keeps it by D51's
      rule (a flag overrides one setting). Clip 8's 360 files from the CLI and agents are H.264 and
      the window's HEVC, 43.17 dB apart (the least luma PSNR). Unchanged, and settled so after the
      review (below); M3.21's review looks at it again.
    - **compare, unchanged (14; amendment 10).** `compare` has no pair path and is given none: a
      camera's pair file is compared as coded, its first video stream, lens 0 alone, with no
      warning, so two pair files whose first lenses match compare as alike. Amendment 10's sentence
      that compare flags a pair, and PROGRESS's Known issue that it refuses one, were false, and
      both are corrected. A project of the file, as `against_project`, renders stitched.
    - **F052, F053, F094, Q6 and the one new variable.** F052: the export's read-back gains a
      fail-closed `color` check, after `rate`, that the file reports the colour its encoder asked
      for (range, matrix, primaries, transfer and chroma location, each field's control failing
      alone), so a render's checks number 14. F053: a render names the folder the kernel opened (the
      fd's own path below the root), which refuses nothing that works today. F094: one memory reader
      (`testkit::memory`), hw-test's "## Memory", and a memory note beside every playback pass and
      export run. Q6: `validate` refuses an Auto gains ratio past ±2·ln(f64::MAX) (about ±1419.565),
      past which a block's gain isn't finite; pack's f32 cast leaves a window between about 177.45
      and that bound where a gain reaches the shader as infinite, though the picture saturates from
      |L| ≈ 20 on lavapipe. The insv bench runs each export in a child process of its own, as K3's
      bound was measured (R7), told its run by `SPHERECUT_INSV_EXPORT_RUN`, the slice's one new
      variable where the brief expected none.
    - **The heavy tests, and the push rule (4.1 rule 6, changed in place; D60).** On 2026-12-01 at
      00:19Z Pat answered M3.6's card of 2026-11-29, "Run the heavy ones before merges": M3.6's
      `fit_recovery` and `rig_fit_e2e` run before every push to main and in `cargo xtask
      fit-matrix`, not in every check. `HEAVY` in `xtask/src/heavy.rs` lists them, a line per test
      binary; `cargo xtask check` leaves the set out and says so; `cargo xtask check --merge` runs
      everything the check runs, then each line as its own `cargo test -p <package> --test
      <target>`, failing unless every test the line holds passed; `cargo xtask heavy` runs the set
      alone; and plain `cargo test`, `compat --test` and hw-test's Tier 1 still run all of Tier 1.
      4.1 rule 6's "a full `cargo xtask check`" is `cargo xtask check --merge` before every push to
      main, with compat against FFmpeg 8.1.3 and 9.0.2, `cargo xtask props` and, for a slice that
      touches `render::seam`, `sphere::rig` or `synth::lens`, `cargo xtask fit-matrix --dev` beside
      it as before. The heavy step builds each line in its package's own feature set: about 1.33 GB
      more in the target directory and about 67 s more after a change to core, on top of the set's
      run time (about 294 s here).
    - **M3.11's Tier 1, and Pat's choice of 01:34Z (19.6's M3.11 line, changed in place).** "export
      parity and controls ≤ 15 s (M3.11)": at 2b841a9 M3.11's suites took about 167 s more than the
      base's, rung 4's export comparisons most of it: export's `stitched` (75.6 to 79.6 s then;
      107.93 s printed, 111.2 to 115.2 s real in the bless runs, after the twin's 360 cell and R11's
      held cell joined it, against its own 5.5 s) and the rung 4 end-to-end tests of the window
      (20.4 s alone), the CLI (25.9 s) and agents (23.9 s), against unit (d)'s 2.0 s and 1.0 s
      shares. On M3.11's card Pat chose at 01:34Z on 2026-12-01, "Run the heavy ones before merges":
      `stitched` and the three end-to-end tests are in the heavy set, which runs about 152 s of
      M3.11's tests (`stitched` 95.9 s, and the three 17.7, 15.4 and 22.6 s off their binaries). The
      everyday check keeps about 120 s of M3.11's growth against the row's 15 s: export's lib +9.2 s
      (20.17 s), `tier2_export`'s Tier 1 +29.5 s (28.9 to 29.5 s, its preview judge's test 25 to 27
      s), `teardown` 2.5 s (against its own 3.0 s), synth's `project` +6.8 s, agent's `render` +5.2
      s, cli's `render` +19.2 s, app's `stitch` +33.4 s, `agents` +2.5 s, `never_blocks` +2.2 s,
      `never_blocks_refused` 3.8 s and `smoke` +6.2 s, three of them read under load and none in a
      check since the fix round; the post round's `never_blocks_camera` adds about 1.7 s, and
      `teardown`'s 3.0 s stays in the everyday check and is counted here (settled, below). The row
      stays at 15 s on paper, with the overrun named and measured, and is looked at again when M3 is
      done, as M3.7's and M3.10's rows are; M3's budgets still sum to 137.5 s on paper. No check was
      cut and no fixture shrunk.
    - **19.6's M3.6 line (changed in place).** `fit_recovery` (107.8 s alone, 91.3 s quieter) and
      `rig_fit_e2e` (34.9 s, 24.7 s) run in `check --merge`. The fit's suites left in every check
      are render's `fit` (11.81 to 12.24 s against its own 3 s), cli's `rig_fit` (2.82 to 3.22 s)
      and `tier2_fit`'s two Tier 1 tests (0.0 s), 14.6 to 15.5 s, and M3.6's `--geometry file=`
      test in cli's `frame_insv`, about 0.1 to 0.2 s (the binary takes 2.00 to 2.13 s with it and
      1.89 to 1.91 s without; its 1.9 s budget is M3.5's and M3.7's, amendment 10): about 14.7 to
      15.7 s in all, the row's 15 s, as Pat's card said ("The everyday check grows by about 15 s").
    - **R2, and Free's cap (M2 plan 6.6; D50).** M3.11's props run found core's `view_props`
      `sticky_spin_moves_nothing_far` failing on M2.2's spline, at main's b401edf too:
      `rotation_hermite` took the short-way log of the correction R, so a 0.01° drag of a key that
      leaves at 6.36 of its 6.83 rad/s cap, 72° off the chord, flipped R's axis at 180° and turned
      the view by 179.997°. R's log is taken on SU(2) now (the drag moves 0.0120°), and 199,671 of
      200,000 random segments evaluate bit for bit as before. Open: should Free cap the ends' turn
      off the chord, so that the correction stays small? Not built.
    - **Handed on.** To M3.11b, which K1's Redirect 2 opened (amendment 4): the pair's decode onto
      the export's own device through path B or A, measured first beside the encode, with H2's 8K30
      row and its stage times, and K3's levers in order; and huginn's K4 and K2 rows, "pending
      huginn". To M3.12: takes 14 and 15, which settle the X5 row clip 8 was exported under, and the
      lenses' front and back names. To M3.13: the agent recipe, on the parity this slice holds. To
      M3.15: whether Auto keeps to Fixed's (0.25, 4.0), and Q6's f32 window. To M3.17: `gui_smoke`
      stitched again and the full hw-test, and in its hardware pass a Tier 2h row for the teardown
      of the hardware decode and encode devices (VA-API, Vulkan Video download), which the teardown
      test's software exports don't reach. To M3.18: the EAC pair's `not_yet`. To M3.21's review:
      Free's cap and the 360 codec by surface. To odin: H1 to H8, by the command in PROGRESS's M3.11
      note, and on their rows unit (a)'s post-odin round, launched by the orchestrator before the
      merge (K1's rule for one stream if F095's row wins, K3's levers, a VA-API colour claim).
    - **The post round.** The app's rung 5 copy of D32's other-driver rule counted a channel exactly
      4 LSB off as past 4 (a threshold of 4.0/255, which (v + 4)/255 − v/255 passes in f64 for 67 of
      the 252 values that can move up by 4); it counts at 4.5/255 now, as the export's does, with a
      window-less test of each of its four arms alone (d1822c1; the SSIM arm's case, every pixel 1
      LSB off by turns, SSIM 0.99240 at 48.13 dB, came with the post round's review, 529bff7).
      `never_blocks.rs`'s camera file test, the nearest its 250 ms bound of the binary's four (2 of
      10 quiet whole runs failed it, at 278.9 and 253.9 ms, where alone it takes 85.5 to 112.0 ms),
      is `never_blocks_camera.rs`, a binary of its own (6f2403b), as the refused pair's is: over 10
      runs each the three left peak at 150.4 to 196.8 ms and the camera test at 86.7 to 120.8 ms,
      with the bound at 250 ms. README's child variables, perf.md's K3 paragraph, cli-json's smoke
      span and this plan's header were the docs' last nits (4b922ad).
    - **Settled after the review (the orchestrator, 2026-12-01; they stand for Pat to overrule).**
      Export's dev-dependency on playback for R13's oracle (`lock::differs`) stays, a test-only
      edge. Agents' `check` and `render` keep opening both lenses' decoders to read the lock's
      refusal: measured once on `InsvSpec::small()`'s project in the dev profile, the read takes
      medians of 24.4 and 26.5 ms of a warm `check`'s 34.7 and 41.1 ms (the first call 117 ms), and
      caching waits until an agent's loop shows the cost. The CLI's lock tests keep their own
      X5-like master. The teardown test gets no resident-memory reading now, and the hardware
      devices' teardown goes to M3.17 (above). The heavy step keeps building each line in its
      package's own feature set (about 1.33 GB and 67 s). CI's check job stays `cargo xtask check`
      until Pat turns its push trigger on (D78), when it should run `cargo xtask check --merge`.
      compat's Tier 1 keeps the heavy set. The 360 codec by surface stays (agents keep the project's
      codec by D51's rule, the window follows the kind). F095's row stays a skip with `TIER2-SKIP`
      where doctor finds no Vulkan Video decode of HEVC Main. The insv rows keep every number from
      the child runs, and `SPHERECUT_INSV_EXPORT_RUN` stays a documented test-only child variable.
      `teardown`'s 3.0 s stays in the everyday check and is counted in M3.11's overrun (above).
    - **Open.** Free's cap (above), for M3.21's review; compare of a pair file, which no slice is
      given; the lag test's 20 s file (4.3 s alone, 12.6 to 13.4 s in its suite); the window
      viewer's 6 frames over 32 s during clip 8's exports on lavapipe; the lock suite's flakes; and
      `never_blocks.rs`'s margin, its three tests' slowest step 196.8 ms at worst over 10 quiet runs
      against the 250 ms bound, which a busier box or GitHub's runner can use up (PROGRESS's Known
      issues).
    - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 13); amendment
      10's sentence on compare and a pair; 4.1's rule 6 (`cargo xtask check --merge`); 19.6's M3.6
      and M3.11 lines; and 22.1's M3.11 row (a pointer). Each but the header's count is marked
      [amendment 13].
14. **What M3.13 settled (2026-12-02).** These override the sections they name, which are not
    rewritten. D70's dated notes (of 2026-12-01, and four of 2026-12-02), D56's and D65's (of
    2026-12-01 by D70, and of 2026-12-02) and PROGRESS's M3.13 note hold the detail; where one of
    them says otherwise, this item holds. The slice was built on `m3/tune`, stacked on M3.11 at
    56ee6f1, on the types its units share, in four units ((a) the reading, the turn and the
    distance, (b) the window, (c) agents, (d) integration; `cargo xtask check --merge` passed at
    b35243c and again at 2b9c23b), reviewed afresh at 2b9c23b (36 findings, which merged into T1 to
    T30: 5 major, 13 minor and 12 nits, with 3 more refuted) and fixed in a round of six groups on
    two lanes (the distance, the jobs and the drag; the sphere, the reading and the agents), merged
    at 76bd770, and the docs. It merges after M3.11, once its own gates (`cargo xtask check
    --merge`, compat, props and, since it touches `render::seam`, `fit-matrix --dev`) and odin's H1
    to H3 have run.
    - **Estimate distance's reach, and its refusals (13.4; D70).** 13.4 has Estimate distance run
      "the per-sector q fit" and end in one `set_stitch`. As built at 2b9c23b, `sector_q` made one
      unwrap at the rig's q and measured each sector against the far field: from a rig q above about
      1.72 m⁻¹ it measured no sector (T1), and from a scene far from the rig's q it answered a q
      between the two, with every sector counted (T6: 0.5 m from q 0 gave 1.4632 m⁻¹). Departing
      from one pass: it linearises about the q it unwraps at (`Scene::SectorsAbout(q0)`,
      `sector_q`'s alone; stage F's `Scene::Sectors` is unchanged), unwraps again at its own answer
      up to `MAX_ROUNDS` (4) more times, asking `stopped` before each frame, and takes an answer
      only within `SETTLE` (0.02 m⁻¹) of the q it unwrapped at and with its bins' median residual
      within 8.6's 1.5 px floor at 3840²; otherwise it refuses, with `PastReach` (new) or
      `TooFewSectors`, both naming the reach, `REACH_PER_M` 1.0 m⁻¹ as measured on the near fixtures
      (1.84 m⁻¹ on a texture without a period). Why: settling alone takes an alias (0.36 m from q
      0.5 settles at 2.2111 with 26 px left), and a refusal is better than a wrong q. Its test is a
      grid of 30 cells (scenes at q 0, 0.667, 1.0, 2.0, 2.778 and 3.34 against rig q 0, 0.5, 1.0,
      2.0 and 3.0): 19 answer within 0.05 m⁻¹ and 11 refuse, none wrong, where one pass, its
      control, answers 6 wrongly. The brief's 54 cells took 22.9 s, so the 30 are kept, each cut row
      and column having given what a kept one gives on that run. The bias the review asked about is
      the near fixtures' 1° checker, whose aliases `bin_shifts`' tie rule takes toward the rig's q,
      and T1's whole cause the coarse search's ±3° reach; `Q_STEP` and the unwrap's sampling are not
      causes. The rig is held whole, so the seam must be otherwise lined up within about that floor
      (on the 1.5 m fixture a roll of lens B of 0.05° answered and 0.06° refused, a yaw or pitch of
      0.5° answered and 1° refused), and `PastReach`'s words name a turn of lens B beside the reach.
      Each sector stays within `Q_BOUNDS`' −1 to 3, so it never sets q above 3.0:
      `Distance::at_bound` says so, and the pane's line reads "the fit's nearest: the scene may be
      nearer" (T7). The median stays over all finite sectors, negative ones included, a median below
      0 setting q to 0 with "clamped from". `MIN_SECTORS` stays 8 (the orchestrator). Unit (d)'s "on
      clip 8 it may well set about 2.8 m⁻¹" was false (T5): 2.790 m⁻¹ was M3.6's research fit, and
      on clip 8 Estimate distance answers 0.506 m⁻¹ at 1 s from 9 of 24 sectors and refuses at 6, 8,
      16.116, 24 and 26 s with 7.
    - **The seam number over informed bins, and the term rule (13.4; amendment 5; D65).** 13.4's
      example line counts every valid bin. The px rms is over the informed bins alone, as amendment
      5 gives a bin its three states, and the line says "on N of M bins" when fewer are informed
      than valid (T2); the render tests' `Seam::of_strips` follows, being the same quantity (five
      gross-control manifest keys move at the next bless, none blessed now). On clip 8 at 4.97 s the
      line went from 49.8 px over 34 bins to 36.8 px over the 14 informed. A term is named, in the
      line and as `dominant`, only when it stands clear of twice its standard error (`CLEAR_SE`, set
      from clip 8's eight readings: noise-only terms reach 1.85 SE), with "no term stands clear of
      the noise" or "roll, scale or distance and tilt within the noise" otherwise. Why: sky, flat
      ground and noise match somewhere by chance, and at 0.97 s clip 8's line named "roll -22.92°,
      scale or distance -279.13°, tilt 324.88°", every term within its noise. On the window's
      synthetic seams the lines are unchanged.
    - **Measure seam waits for a pause (13.4; 16; D70).** 13.4 says Measure seam "decodes nothing,
      so it never waits", and 16 that it "never waits". Departing: its button is disabled while the
      viewer plays, "Pause to measure the seam" its hover text and AccessKit description (T17),
      since it reads the two frames on screen and its reading went as soon as they moved, with
      nothing said. Estimate distance stays pressable while the viewer plays, and waits. A reading
      dropped because play started mid-measure is still dropped without words (open). Its strips are
      a tier's, as amendment 5 gives (`seam::tier_for`: Tier 2 where both lenses reach 8 px a degree
      across the seam, else Tier 1), never 13.4's 1440×128 target, and the strip pass takes
      `DebugMode::Lens0` and `Lens1` only to pick the block whose strip it draws, in linear light at
      unit gain (T28).
    - **The typed error, and H2 recorded, not gated (13.4; 19.4; D70).** `fine_tune::estimate`
      returns `Result<Distance, EstimateError>` (`Fit(DistanceError)`, `Cancelled`, `Read(String)`).
      H2, `estimate_distance_times_clip_8`, records its wall, decode and fit seconds, the frames
      decoded and q, or the fit's refusal, against 13.4's "5 to 10 s in software at 8K30 on odin
      [C]", and fails only where the fit never ran (no frame decoded, `NoFrames`, a decode or seek
      error, Cancel, `Stopped`, `Render`, a q that isn't a number). Why: on clip 8 the fit refuses
      at the clip's middle, so a test that unwrapped the answer failed on the footage, not the
      timing (T4). On the cloud box, in the debug build, H2 passed so: 28.53 s, 20.11 s decoding 187
      frames and 8.42 s fitting.
    - **The estimate's key, its words and its step (13.4; D70).** Its answer is taken only while the
      generation, the media, the rig's revision, the source as stored and the tune being changed are
      as at the press, since the rig's revision moves after the poll in the same pass (T12); a
      dropped answer says "The stitch changed while it ran: press it again". The line is marked
      "(undone)" while its step is undone, each pass following the step through the history (T21).
      Both disabled buttons say "Needs the pair stitched in the viewer" (T19).
    - **The seam drag and the view (13.4; D70).** 13.4's Alt-drag, with a rule beside it: the press
      on the seam keeps a change of the view under way at once ("Reframe") and stops a projection
      switch, and while the drag is up the view holds still (`AppState::view_held`: the view keys R,
      +, =, −, 1, 2 and 3, the wheel and a pinch do nothing), since each move is solved under the
      view the press saw (T3); a drag let go where it was pressed records nothing (T20). The window
      writes q's unit as "/m", since egui's fonts have no "⁻" for core's "m⁻¹" (`stitch::drawable`);
      core's words are as they were.
    - **The second Pace, M3.13's reading of 13.4 (13.4; 16; D56).** 13.4 has Estimate distance stand
      aside on "the pace the UI sets at each pass", the words 16 uses for the exposure analysis. It
      stands aside on a `Pace` of its own, `AppState::estimate_pace`, which the UI passes each pass
      beside the export's, with the viewer's wish to play and neither held nor led, so that the
      export's counts and tests stay the export's. It stands aside before each track's decoder opens
      and before each frame; its fit, after the decode, doesn't, and Cancel ends it before its next
      frame, decoded or fitted, or once the fit's solve in hand returns, not "at once" (T22). The
      cites are stale: 13.4's and 16's `export/src/pace.rs:131` now falls in `Pace::aside`, and
      `Pace::stand_aside` is at pace.rs:140; `app.rs:402-404` is the player's start at c6eff16 and
      its opens at 2b9c23b (the opens are at app.rs:423-436 at 825a3de), and the passes are at
      `crates/app/src/app.rs:547-552` at 825a3de (524-529 at 2b9c23b), the export's, then Estimate
      distance's. 13.4's kittest, `estimate_distance_stands_aside_while_playing`
      (`crates/app/tests/estimate_pace.rs`), plays, then presses, then plays 20 steps (M3.13's
      reading of "presses it, plays 20 steps"), so it holds the stand-aside before track 0's decoder
      opens; `estimate_stands_aside_once_play_starts_mid_decode` (`crates/app/tests/fine_tune.rs`)
      starts play while the worker decodes, with no window, and holds the one before each frame
      (T11). The one before track 1's decoder opens is held by no test.
    - **19.4 (a row added).** H1: `gui_smoke`'s "X5 seam drag" run on clip 8 (`--smoke-yaw 90
      --smoke-seam-drag 0.2`), its press once SETTLE has played, judged by `judge_stitched` and
      `judge_seam_drag`: one undo step, "Drag lens B at the seam", lens B turned within 0.01° of
      0.2°; 2h, odin. H2: `estimate_distance_times_clip_8` at clip 8's middle, recorded as above;
      2h, odin, and 2c where the samples are. H3: Pat's eye: whether the desktop takes Alt+drag for
      its own windows, and whether the reading's words fit clip 8.
    - **19.6 (the new binaries, and two lines changed in place).** No line gives M3.13 a share
      (amendment 12 took its kittests share), so every figure is growth of M3's 137.5 s. Each prints
      its time against a budget of its own; at 825a3de, alone: render's `tests/fine_tune.rs` 12.66
      to 12.95 s against 5.0 s (16 tests; its grid 11.4 to 11.9 s and its reach test 8.8 to 9.2 s,
      side by side; 4.08 to 4.16 s with the 9 it had at 2b9c23b); the app's `tests/fine_tune.rs`
      6.96 s against 7.5 s (6.73 to 7.38 s over the round: the budget is reached, none of its rule's
      20 % left); `estimate_pace.rs` 11.15 s against 17.5 s (11.15 to 15.3 s since unit (d));
      `never_blocks_seam.rs` 6.31 s against 7.1 s; `smoke_seam_drag.rs` 2.57 s against 4.1 s;
      `tier2_fine_tune.rs`'s Tier 1 test 0.28 s. With what M3.13 grew (`stitch_pane.rs`, 19 tests,
      32.09 s against 13.81 s in the base's check; agents' `look`, 10.79 s against 7.2 to 7.3 s;
      `smoke.rs`, `recipes.rs`, synth's `project.rs`), its growth is about 64 to 67 s, where unit
      (d) reckoned about 53 s at 2b9c23b. The kittests line, by M3.10's count, is about 73 to 74 s;
      by M3.11's, 122.6 to 125.7 s at 2b9c23b. M3.3's "≤ 30 s" (rig.rs, unified.rs and synth's
      lens_against_sphere.rs at 100,000 cases) takes 33.4 to 34.3 s quiet at 01f354f, and took 34.5
      s in unit (d)'s props run before the round. Both lines stay on paper with the overrun named,
      looked at again when M3 is done; no check was cut and no fixture shrunk.
    - **22.1's M3.13 row.** Its samples cell is clip 8, for H1 and H2; its kittest is as above; its
      "Cancel ends it at once" reads as the second Pace above.
    - **The fit matrix on this box.** The whole matrix took 1470 s and 1447 s at unit (a), against
      1124 s before, and `--only push` 166, 171 and 162 s, against 130 to 145 s, every row, check
      and control unchanged.
    - **Handed on.** To M3.15: the exposure analysis's stand-aside test starts play while the worker
      already decodes, once early and once past track 0, with no window, as T11's test does, since a
      job pressed while the viewer already plays reaches only its first stand-aside, and is named a
      timing test, run again alone before a failure counts; a job whose answer is an edit keys it on
      the stored source and the tune being changed beside the rig's revision (T12); a pane line tied
      to an undo step follows the step through the history (T21);
      `analysis_stands_aside_while_playing`, its `never_blocks` part and D72's heading. To M3.16:
      its `never_blocks` case (the slow profile directory) in a binary of its own, as
      `never_blocks_seam`, `never_blocks_camera` and `never_blocks_refused` are, since a fourth
      window test in one binary pushed M3.10's undo step past its bound in 8 of 13 quiet runs; and
      to M3.14 its `never_blocks` part the same way. To M3.12: the lenses' front and back names. To
      M3.17: `gui_smoke` stitched with an Auto analysis pending. To M3.21's review: the window's
      actions against `docs/agents.md`. To odin: H1 to H3 by the command in PROGRESS's M3.13 note,
      after M3.11's H1 to H8, and Measure seam's and Estimate distance's GPU cost at 8K, Measure
      seam's taken paused.
    - **Open.** `MIN_SECTORS` against clip 8 (7 of 24 at five of six times, its sectors from −0.34
      to 1.91 m⁻¹), or a leave-out of the nadir and tripod, for the slice that takes Estimate
      distance onto footage (Pat's question). Which tests join the heavy set: render's `fine_tune`
      (12.7 to 12.9 s; the full 54-cell grid about 23 s in a binary of its own), `estimate_pace`
      (11.2 to 15.3 s), the app's `fine_tune` (at its 7.5 s) and `stitch_pane` (32 s) (Pat's
      question). The kittests line and M3.3's 30 s (above). The fit matrix's times on this box
      (above). H3, Pat's eye. Estimate distance's cost at 8K: 7.4 to 7.9 s an unwrap of clip 8 here,
      up to five a press, beside about 20 to 25 s of decoding, against 13.4's 5 to 10 s, and whether
      the rounds should reuse the decoded frames at a lower tier. A rule that answers a small
      uniform turn of lens B, which would rest on the bins' spread alone; `PastReach`'s words for a
      press that measures 0 sectors from far off, now `TooFewSectors`' "0 of 24". `CLEAR_SE` on one
      take, and a coverage test for a0, a1 and b1, which clip 8's line names from two arcs; a figure
      clear of a tiny SE that rounds to zero; `largest_term` following `dominant`. core's "m⁻¹" in
      `validate`'s words, which the window maps, and the Distance slider, which shows no value or
      unit. Whether the seam drag's refinement (`turned`) moves into sphere as a `Rig` method. The
      agents' doctor tool's `stitchable` field, with 6 bytes of `tools/list` left. A Measure seam
      reading dropped mid-measure without words.
    - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 14); 13.4's
      Alt-drag, Measure seam's strip target, its reading and its wait, Estimate distance's answer,
      its stale cites, its Cancel and its kittest's steps; 16's stale cites and Measure seam's wait
      (16's Cancel is the exposure analysis's, M3.15's); 19.4's table (a row); 19.6's M3.3 and
      kittests lines; and 22.1's M3.13 row (its Cancel and its samples cell). Each but the header's
      count is marked [amendment 14].
15. **What M3.16 settled (2026-12-02).** These override the sections they name, which are not
    rewritten. D73 and its dated notes of 2026-12-02 (on D15, D22, D28, D45, D57, D62 and D70) and
    PROGRESS's M3.16 note hold the detail; where one of them says otherwise, this item holds. The
    slice was built on `m3/profiles`, stacked on M3.13 at 685ffa0, on the types its units share
    (bebf9cb, fixed at 074d069), in four units ((a) the store, (b) the window, (c) agents, (d)
    integration; `cargo xtask check --merge` passed at 04ec8e9 and again at cb0ec6e), reviewed
    afresh at cb0ec6e (26 standing findings, P1 to P26: 2 major, 9 minor and 15 nits, with 6 more
    refuted) and fixed in a round of four groups on two lanes (the CLI and the window; the store and
    the agents), merged at c928dde, and the docs. It merges after M3.13, as M3.13 after M3.11, once
    its own gates have run (`cargo xtask check --merge`, compat, and `cargo xtask props --base
    685ffa0`, every crate's targets since Cargo.lock changed); it owes no odin row, since a profile
    is file I/O and core edits, apart from the GPU, the decoder and the picture, and what Pat's
    files differ in, the serial and the calibration hash, the synthetic tests vary. The slice is
    about 9,400 lines (36 files at c928dde over 685ffa0), against 22.3's "about 3,000".
    - **Section 17 as built (17; D73).** `core::dirs` has three functions where 17 names two: `home`
      beside `config_home` and `data_home`, for install-skill's two links under `HOME` and its
      words, each over a pure `*_from` form that takes the environment as a getter, since edition
      2024's `set_var` is unsafe and core forbids unsafe; a relative or empty value counts as unset,
      as the XDG rule has it, and `Places::from_env` is on them with its tests as they were.
      `core::fs::open_regular(path, max)` opens a regular file of at most `max` bytes without
      waiting on what the path names (`InvalidInput` for anything else, `FileTooLarge` past `max`),
      in core because camera has no rustix. A camera's folder is `<make>-<model>-<serial>`, each
      part escaped one to one (`%` and two hex digits for `%`, `-`, `/`, a control byte and a
      leading `.`), at most 255 bytes, so the X5's is `Insta360-Insta360 X5-<serial>`, the vendor
      named twice; a camera with a part missing has no folder (`NoFolder`), and the window says why.
      The file is `spherecut.stitch-profile` schema 1 (a `u64`, as the project file's): `format`,
      `schema`, `name`, `camera`, `calibration_hash`, `geometry`, `tune` and `saved`, every key
      present and none unknown, `geometry` null where there is none, the name the file's stem (else
      `NameDiffers`) and 1 to 100 bytes with no `/`, control character or leading `.`, the hash 16
      lowercase hex digits, `saved` whole Unix seconds, the whole at most 1 MiB (`MAX_BYTES`, in
      camera); a newer schema is `Newer`, never damage, and one below 1 or not whole `NotAProfile`.
      `save` checks with `parse` that what it would write reads back before anything is made.
      Folders are made with the default mode, as the plan sets none. The default is a file named
      `default` holding the name and a newline, written atomically. eframe's storage stays unused.
      The app depends on camera normally and render on it as a dev-dependency; no third-party crate
      is new.
    - **Applying is one edit, never 17's two (17; D73).** 17 has a profile applied as "a
      `set_stitch` (and a `set_source` if it has a geometry)". As built `camera::profile::edits`
      gives one `set_stitch` with the tune and no gains for a tune-only profile, and one
      `set_source` carrying the geometry, the tune and the reference for a profile with a geometry:
      the two edits' end state in one step. Why: core's `validate` runs after each edit of a call
      (`crates/core/src/project/edit.rs:398`), so the `set_stitch` checked under the old geometry
      could refuse a tune the new one allows; unit (a)'s control shows the two-edit form refused at
      index 0 by the feather bound. The reference is `ProfileRef { name, hash }`, the hash FNV-1a of
      the bytes as read, and a hand edit of the tune clears it. Another camera's profile is refused
      by the part that differs (make, model or serial; the firmware is kept and never compared), and
      one saved for another calibration hash applies with a warning naming both. The window and
      agents apply through the same `edits`.
    - **`default_of`'s two cases (17; D73).** 17's "which a new project applies with a notice and an
      undo" left the default's failures unsaid. `default_of` gives `Ok(None)` when the camera has no
      folder or no mark: no default, and the new project no notice. A mark that names a stitch
      profile whose file is gone is `Io` with `NotFound` (where the design first had none; the
      orchestrator settled it so), a damaged or another camera's profile its own error, a mark with
      no name or over 101 bytes `BadName`, one that isn't a regular file `NotAFile`, one that can't
      be read `Io`; the window shows each of these, and a default `edits` or core refuses, as the
      warning "This camera's stitch profile wasn't applied", with nothing applied and the doc clean.
      Why: no mark is the usual case and says nothing, while a mark that can't be honoured is a
      fault the user should see; the docs had left the mark's own errors out (P23).
    - **"Apply…" for "Apply ▾", and "Save profile as…" (13.3).** 13.3's "Apply ▾" is drawn "Apply…":
      egui's bundled fonts have no ▾ (epaint keeps its emoji fonts behind `monochrome_emoji_fonts`),
      and kittest panics on a missing glyph, so every window test panicked at 9782880 and 8a28e9c,
      which a bisect should skip. 13.3's "Save as…" is "Save profile as…", its window "Save stitch
      profile" with a "Save profile" button and a "Profile name" field, apart from the File menu's
      "Save as…" (the design's question 25). A taken name asks "A profile of that name exists.
      Replace it?". Whether to bundle a font with ▾ is open (Pat's question).
    - **What Use for this camera marks, through undo (17; D70, D73).** 17 says only that it "marks
      the serial's default". As built it marks the profile the session last saved or applied for the
      media, an applied one only while the project still names it (`Current { name, applied }`),
      else the media's own profile once a listing has found it unchanged; with neither it is
      disabled, "Save or apply a profile first", and for a loaded project whose profile no listing
      has found yet, "Open Apply… to find this project's stitch profile among the camera's". A
      successful mark raises an Info notice, "This camera's default stitch profile is now <name>"; a
      save raises none and marks nothing. Why: before the round, marking after an undone apply named
      the undone profile while the line named another (P5); a listing started by itself for a loaded
      project (P12's other answer) is Pat's question.
    - **The default notice's Undo while its step is the top one (17; D73).** 17's "with a notice and
      an undo": the new project's default is its first step, counted clean (`Doc::mark_clean`), so a
      clip opened and closed untouched asks nothing, and its notice's Undo is offered only while
      that step is the top one of the history: a later step takes the button away and leaves the
      notice up, an undo back to the step brings it back, the user's dismissal is kept throughout
      (`Notices::set_action`), and a press that can't act leaves the notice up; Edit ▸ Undo takes
      the default back once the later steps are undone. A default saved for another calibration
      opens under the Warning naming both hashes, with the same Undo, not the Info notice (D73's
      words said Info, P24). Why: an Undo pressed with a later step on top undid nothing and still
      took the notice down (P6). Whether the notice should say so, or go, once its Undo goes is
      Pat's question.
    - **Where each profile call runs (17, 13.5, 5.1; D62, D73).** 17's "the app runs them only as
      jobs (13.5)": list, save and mark run on the profile jobs, each guarded by generation and
      media and kept for the join at exit, with `Reframe::profile_pending` repainting the idle
      window; a new project's default is read on the job that makes the project
      (`crates/app/src/reframe.rs:1037-1039` at c928dde, `profile::default_for`), so the project
      arrives with its default and records it as its first step (the docs had every store call on a
      profile job, P9); the pure calls (`edits`, `check_name`, `of_source`, `folder_name`) run on
      the UI thread. 5.1's list of callers (the player's open job, the making job, the profile jobs)
      holds as written. The window's root is `$XDG_CONFIG_HOME/spherecut/stitch`, else
      `~/.config/spherecut/stitch`, none under `--smoke`, set by `run::configure`, which the smoke
      tests' app goes through too (P4). 13.5's slow profile directory is `Controls.profile_hold`, in
      `never_blocks_profile.rs`, a binary of its own by amendment 14's hand-on.
    - **The store's order, dot-files and links (17; D73).** 17 gives no order: `list` gives the
      camera's `<name>.json` files in the names' byte order, by the stem, so "Indoor" comes before
      "Indoor 2" (sorting by file name let ".json" take part, P3), a damaged one listed with its
      error and never applied, and leaves out every name that begins with a dot, which no profile
      may have (an editor's lock link, core's temporary file; P16); `load` refuses such a file by
      its name. 17 writes through `TempFile::persist_replace` (D16); unlike an output D16 writes, a
      profile or `default` mark that is a symbolic link is replaced by the save, never written
      through, its target left as it was and a dangling link's target never made, and a link to what
      isn't a regular file refuses the save (`Io` with `InvalidInput` for `/dev/null` or a pipe,
      `IsADirectory` for a folder), leaving the link and no temporary file; a read follows a link,
      and a camera's folder is inside the root by name only, a linked folder followed. Why: the
      store is Spherecut's own folder, so a save lands in it; the link test holds each case, and
      replacing every link alike (P15's other answer) is open.
    - **The agents' roots, and D45's default read root (17; D45, D73).** 17: "Agents reach profiles
      only beneath a read root (D45)". The code meets it, and the roots are wider than the words
      suggest: the write root is read too, and with no `--read-root` the server's working directory
      is D45's default read root, so a server started in the home folder, or given a root at or
      above the config folder, reaches the stitch store. No code guard was added; docs/agents.md and
      D45's note say when the store is reached and how to keep it out (start `spherecut mcp` in a
      project's folder, neither in the config folder nor above it, with a write root that doesn't
      hold it either). `project create` applies no default, since it would read the store whether or
      not a root holds it, by a serial the summary never gives; an agent applies a profile by its
      path. Whether D45 should refuse the config home beneath a root is open (P2; Pat's question).
    - **`apply_profile`'s refusals and the geometry rule (14; D73).** 14's edit row has
      `apply_profile {media, path}` read a profile beneath a read root and record `set_stitch`. As
      built: the form is read strictly; the media is checked before any file opens; the file opens
      beneath the roots, its size is checked against `MAX_BYTES` and its bytes are read through the
      descriptor the roots opened, the reference over those bytes; it records the one edit above, in
      one undo step, "Apply profile" alone. Refusals: at `edits[i]`, `bad_argument` for a form that
      doesn't read as `{op, media, path}` or a geometry profile beside another edit of its media but
      `set_caps`; at `edits[i].path`, `bad_profile` (last in `codes::ALL`, in camera's words, in dry
      runs too), `io_error`, or a roots code (`outside_roots`, `not_found`, a profile the agent may
      not read among them, `not_a_file`, `not_a_folder`, `bad_argument` for an empty or overlong
      path); another camera's profile `bad_edit`, naming the part; `validate`'s refusal
      "apply_profile refused, ...". Another calibration applies with an `other_calibration` warning
      naming both hashes. Why the geometry rule: such a profile replaces the media's whole source,
      so an edit of the source beside it would depend on the order; `set_caps` sits on the media,
      not in its source, so it may stand beside it in either order (P21). Two tune-only
      `apply_profile` ops of one media in one call both apply, in order, the second winning; nothing
      refuses or tests that by name (open). `tools/list` and every tool's bytes are unchanged; the
      project reference's edits part is 6,504 of 40,000 characters (6,099 at 685ffa0).
    - **The stale cites.** 17's "`cli/src/skill.rs:18-25`" spans `Places` and the head of
      `from_env`'s doc at fde9540; the code that worked the data folder out by hand is
      `Places::from_env`, at 27 to 36 at 685ffa0 with its doc at 25 and 26, and at 27 to 33 at
      c928dde, on `core::dirs`. 17's "`run.rs:26, 166`": eframe's storage keys, with their doc line,
      are at `crates/app/src/run.rs:26-28` and `cc.storage` at 167 at c928dde (25 to 27 and 166 at
      685ffa0). 5.1's and 11.5's "`reframe.rs:576`", the making job, is
      `crates/app/src/reframe.rs:1037` at c928dde (996 at 685ffa0). Unit (d)'s "validate runs after
      each edit, edit.rs:398" names `crates/core/src/project/edit.rs:398` (`work.validate()`), not
      the agent's `ops/edit.rs` (P26).
    - **19.6.** "Exposure and profiles ≤ 3 s each" gives profiles 3 s, which the types commit shared
      as unit (a) 1.0 s (camera's `tests/profile.rs` 0.7, render's test 4 0.15, cli's
      `tests/skill.rs` 0.1, core's four tests 0.05), (b) 1.3 s, (c) 0.5 s and (d) 0.2 s. Measured at
      c928dde, each binary alone on the 4-core box: camera's `tests/profile.rs` (18 tests) 0.09 to
      0.13 s; render's test 4 0.12 to 0.14 s; cli's `tests/skill.rs` 0.14 to 0.16 s (over its 0.1 s:
      it starts the binary six times); core's four 0.08 to 0.10 s, nearly all of it the first
      panic's backtrace under `RUST_BACKTRACE=1`; the app's lib `profile::` tests (14) 0.30 to 0.38
      s; the app's `tests/profile.rs` 2.37 to 2.95 s; `never_blocks_profile.rs` 3.25 to 3.52 s
      against a `BUDGET_S` of its own, 4.6 s, its slowest step 57.3 ms of 250; agents' six
      `apply_profile` tests 0.32 to 0.40 s serially (on four threads, with the shared `cam.insv`
      fixture's write taken out, 0.50 to 0.87 s before the round, P11); cli's `tests/profile.rs`
      1.70 to 1.96 s. The row comes to about 8.4 to 9.8 s, unit (b), whose two windows on the
      synthetic pair are most of its 5.9 to 6.9 s, and (d)'s four renders through the binaries the
      cost. It stays at 3 s on paper with the overrun named, looked at again when M3 is done, with
      the kittests row; no check was cut and no fixture shrunk. Beside it, M3.9's "schema, edits and
      agents" row, 6 s, was set on serial runs, where agent `tests/project.rs` took 1.57 to 1.75 s;
      that file alone now takes 9.65 to 11.44 s serially (10.3 s at 685ffa0) and 4.8 to 5.3 s on
      four threads, so that row has been over since before M3.16.
    - **22.1's M3.16 row.** It depends on M3.10 alone, but was built on M3.13's tip, so it merges
      after M3.13. Its "section 17's tests" are at the store's level (camera's and render's tests),
      through the binaries (cli's `tests/profile.rs`) and in the window (the app's
      `tests/profile.rs`, a second clip of the camera opening with its default); `skill.rs` on
      `core::dirs` kept its tests and its words. What Pat sees, "saves the tune for Pat's X5; new
      clips open with it", was checked on clips 8 and 9 through the agent's command, not yet in a
      window.
    - **Handed on.** To M3.17: its hw-test runs the window with the Profile line in it, and Pat's
      first look at the line on clips 8 and 9 is the note's seven steps. To M3.15: its share of the
      exposure row should count about 1.3 s for each kittest window and a binary's start for its
      `never_blocks` case, since M3.16's two windows took about 5.9 to 6.9 s against its 1.3 s. To
      M3.21's review, beside the window's actions against `docs/agents.md` (amendment 14): the
      window and an agent on one project (whether the window's lock refuses an agent's edit of a
      project it has open, and what the Profile line shows after an agent's `apply_profile`), and
      two app instances on one store (a mark racing a default's read, two windows saving one name;
      each write is atomic, and three threads saving while lists ran for 2 s showed no partial
      file). To M4's merge: README's status paragraph, which M4 rewrites from an older base; in the
      agents' reference, `set_stabilize` before `apply_profile`, one more op in
      `the_stitch_examples_name_the_reference_camera` and five ops changing a source in
      `docs/agents.md`.
    - **Open.** The profiles row and the M3.9 row (above; Pat's question). D45 and the config home
      (Pat's question). "Apply…" against "Apply ▾" (Pat's question). `save` accepts a tune outside
      the app's ranges (a feather of 40°), which the window refuses when it is applied ("Apply
      profile: not done", with core's reason; P8's test holds the words): whether `save` should
      check the ranges. Two tune-only `apply_profile` ops of one media in one call. P12's listing
      started by itself, and P6's notice once its Undo goes (Pat's questions). The CPU adapter's
      warning draws its second line under its Copy and Dismiss buttons, older than the slice. A
      geometry profile through the window is held by a lib test on the menu's own path, not a window
      test; the window test's older "broken chosen" step waits a count of five frames; the pipe case
      of the link refusal is untested. core's project read cap
      (`crates/core/src/project/file.rs:301`) has no test like P13's. Whether other edits that sit
      on the media should stand beside a geometry profile as `set_caps` does (core has no other
      now). A mark that is a folder or a pipe is `NotAFile`, whose words end "so not a stitch
      profile". `RUST_BACKTRACE=1`, as this box's shell exports it, adds about 75 ms to each binary
      whose test panics, which rows measured in such a shell carry.
    - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 15); 13.3's
      Profile line; 13.5's slow profile directory; 14's agent `edit` row; 17's stale cites, its
      jobs, its applying, its default's undo and its agents' roots; 19.6's M3.9 and profiles lines;
      22.1's M3.16 row; and 23's D73 row. Each but the header's count is marked [amendment 15].
16. **What M3.15 settled (2026-12-03).** These override the sections they name, which are not
    rewritten. D72 and its dated notes of 2026-12-03 (on D56, D58, D65, D68, D69, D70 and D73) and
    PROGRESS's M3.15 note hold the detail; where one of them says otherwise, this item holds. The
    slice was built on `m3/exposure`, stacked on M3.16 at f6718e7 (which had merged main's eb96edb,
    M4's `free_is_continuous` fix), on the types its units share (297c313, fixed at 9b3c589), in
    four units ((a) the estimator and the driver, (b) the window, (c) agents, (d) integration;
    `cargo xtask check --merge` passed at f837216), reviewed afresh at 9b82b0a (31 standing
    findings, E1 to E31: 1 major, 12 minor and 18 nits, with 7 more refuted, R1 to R7) and fixed in
    a round of five groups on two lanes (the estimator, the driver and Tier 2c; the window and the
    agents), merged at 62be3fe, and the docs. It merges after M3.16, as M3.16 after M3.13, once its
    own gates have run (`cargo xtask check --merge`, compat, and `cargo xtask props --base f6718e7`,
    render's again since the round changed `render::seam::gain`); it owes no odin row (22.1's HW
    column reads "none"), and what it leaves for odin is handed on below. Code cites here are at
    62be3fe, where the builders' were at f837216 (E29). The slice is about 17,000 lines (58 files at
    62be3fe over f6718e7, 17,006 added and 267 removed), against 22.3's "about 3,000".
    - **Section 16 as built (16; D72).** The estimator is `render::seam::gain`; the analysis, one
      driver for the window's job and the agent's, is `export::analysis` (`analyse`, `walk`,
      `targets`, `still_holds`, `track_is_stale`); record 4's shutter is media's `exposure_record`;
      the window's part is `app::exposure` and the agent's `agent::ops::exposure`. 16's numbers
      hold, read so: a sample past 0.95 in any channel of either lens is left out whole and a
      channel under 0.01 on either lens leaves out that channel's ratio only; the steepest fifth
      goes by the larger of the two lenses' |∇ ln Y| (E7); under 200 samples `hold` holds the last
      measured; the split is exp(±L/2) by `Gains::at` alone; τ is 1.2 s (a = 0.8119363461506349 at 4
      Hz), run forward then backward inside each segment, a constant passed bit for bit. A segment
      restarts at a shutter step past `STEP_LN` 0.05 in |Δ ln s|, a constant 16 doesn't name, at the
      first sample whose frame reaches it; clips 9 and 10 restart six times each, where unit (d)'s
      seven counted sample 0 (E13). The basis compares the tune's lens angles and stitch distance,
      16's "rotations and q"; `still_holds` leaves the feather, each lens's centre, radius scale, ξ
      delta and θ_max, the camera and the profile reference uncompared (E8). No stored shape changed
      and no schema was bumped (D68).
    - **The strip grid (16; D72).** 16's "about 64 × 512 samples per lens" is `StripSpec::TIER1`,
      1372 × 61 over the stitch's ±8° band, the fit's own strips, pixel (i, j) of one lens against
      (i, j) of the other with no shift searched (E16). Why: the estimator and the fit read one
      grid, and the GPU's strips and the CPU reference's agree on it within 0.002
      (`the_estimators_ratio_agrees_on_gpu_and_cpu_strips`).
    - **4 Hz is every n-th frame (16; D68, D72).** 16's "at 4 Hz" is every n-th frame, n = round(fps
      / 4) from the stream's rational rate (`gain::every_n`), stored as `Sampling::Every { n }` with
      `rate_hz` exactly fps / n: 3.996 to 4.281 Hz at the X5's rates (29.97, 25, 59.94 and 119.88
      fps), 3.75 Hz at 30 fps (E27). Why: each target is then a frame, which Rules A and B read as
      it is, and the track keeps a sampling the schema already has; a `Sampling` variant for 4 Hz
      would be a schema change (D68).
    - **The LRV's halves and its clip time (15, 16; D71, D72).** The window's job reads a verified
      LRV in the master's place (`prefer_lrv`; agents and Tier 2c read the master), split on the CPU
      into its halves, each half placed by the camera file's lens stream it shows among the source's
      `tracks` (`lrv_places`, E2): a source with `tracks` [1, 0] measures each half through its own
      lens's calibration, and the LRV is passed over, with words, where the tracks aren't the file's
      lens streams. The LRV's clip time is taken as its master's, its samples placed at the master's
      clip times, and the track stored as `Analysed::Lrv` with the LRV's fingerprint. Why: the
      viewer, the export and agents read a track at the master's clip time (16's "the same numbers
      at each frame").
    - **Rules A and B, and the skip asked for again (16; D69, D72).** 16 has the decoder skip the
      non-reference TSA_N frames at 59.94 and 119.88 and take "the decoded frame nearest each 4 Hz
      instant". As built the driver reads each target frame itself: frame by frame at 30 fps or less
      (Rule A), and above it catching up to each target past what nothing refers to (Rule B:
      `AVDISCARD_NONREF` until half a frame before the target, lifted at the first packet at or
      after the time caught up to). The skip is asked for again after each target's catch-up, on
      each packet before that time plus `rearm_span`, the fewest frames from one target to the next
      (`crates/export/src/analysis.rs:1203`), so no target's own packet is skipped
      (`VideoRequest::rearm_skip`, an `Option<RearmSkip>`, `crates/media/src/backend.rs:100` and
      148, which export and playback leave `None`), and only where the opened decoder's
      `has_b_frames` and the stream's `video_delay` are both 0: the X5's masters read so far (006
      and 007) give (0, 0), and their LRVs (2, 2), read under Rule A. Why (E31): a lift point must
      still decode each B-frame whose pts reaches the target, so a re-arm on each packet is unsafe
      in a stream that reorders (a non-reference B target sent after a later P would be skipped and
      lost), and one frame thread is slower than Rule A. Before the fix the skip was asked for again
      only at the next catch-up, so n packets after each target's went in whole on n frame threads
      (n − 1 for the threads' delay, and the one the reader decodes ahead of the frame it hands
      out), 5 on the cloud box's 4 cores. The slice's own bound, frames decoded under 60 % of the
      frames up to the last target on 006 and 007 (`p_gain_on_pats_takes`, with Rule A forced as its
      control, `AnalysisFault::rule_a_always`), read 70.7 % and 60.2 % at 9b82b0a; asked for again,
      55.8 % (202 of 362) and 50.8 % (580 of 1142) at 5 frame threads and 56.9 % and 51.1 % at 9,
      and at 16, which FFmpeg picks on a box of 15 or more logical CPUs, 64.1 % on 006, over the
      bound, since its gap of 15 frames is shorter than the threads' reach, and 51.7 % on 007. Rule
      B's ratios equalled Rule A's sample by sample in the runs measured.
    - **Standing aside (16, 13.5; D56, D72).** 16's "before it opens its decoders and before each
      frame" is kept under Rule A and read as before each target under Rule B: the analysis stands
      aside before the master's probe, before each open and before each decoder call, that is before
      each frame under Rule A, and under Rule B before each target's catch-up and each frame it then
      reads, so what finishes after play starts is one frame or one target's catch-up, and the
      cancel flag (also each decoder's interrupt and the stand-asides' stop) ends a decoding worker
      within it. Why: a target's catch-up is one decoder call, and the stand-aside sits between
      decoder calls. The pane's "Waiting while the viewer plays" reads the viewer's state
      (`want_play`), not the pace's, and the analysis's count shows the stand-aside (E19); a
      standing-aside flag in export's `Progress` or `Pace` is open.
    - **The bound, Auto's clamp and Match now's refusal (11.2, 13.3, 16; D68, D72).** 11.2's "an
      Auto track with a positive rate and finite ratios" now also keeps each ratio within ±ln 16
      (`LOG_RATIO_MAX`; in f32 `LOG_RATIO_MAX_F32`, `0x4031_7217`, the largest f32 not above ln 16),
      so each block's gain, exp(±L/2), reaches Fixed's 0.25 to 4 exactly and no further; an Auto
      with no samples is still refused. This closes Q6: no stored track's gain reaches the shader as
      infinite. The analysis clamps a track to the bound; Match now's answer past it records nothing
      and the pane shows `validate`'s words (E17;
      `a_match_past_ln_16_records_nothing_and_shows_validates_words`, its control at ln 16 − 0.01).
      Why: Match now stores a Fixed pair, which core holds to Fixed's 0.25 to 4 as it holds any
      (D68), while an Auto track is many samples, which a clamp at one keeps.
    - **Clip 9, recorded, not gated, and σ (19.4, 16, 4.1 rule 3; D72).** 19.4's rule sets a floor
      at p95 + 3σ; σ is read as the window spread, the sample sd of the windows' p95s
      (`Spread::sigma`, `se.max(sd)`, which is always sd), not the standard error of their mean
      (E14). On clip 9 at 61f08cc, over 63 disjoint 1 s windows, the step's p95 is 10.135 LSB with
      the gains off (sd 6.409), 9.281 after the master's track (sd 6.061, se 0.764) and 9.256 after
      the LRV's; the floor would be 27.46397546170691 LSB with sd, or 11.57 with se, both above the
      gains-Off p95, so neither fails with the match off and the floor holds nothing there. It
      prints as "Recorded, not gated" (E5), with the paired drop beside it: a mean 0.853 LSB (sd
      1.036, se 0.131), 13 of 63 windows rising, by up to 1.449. Clip 10's floor would be
      52.43251810259086, over its 25.416. Which σ take 17's rule reads is Pat's question.
    - **The window's LRV, kept by the rule (15, 16; D71, D72).** The LRV's track passes ln 1.005 of
      its master's on clips 9 (0.0341) and 10 (0.0118), and is within it on 004 to 008. The rule
      settled in the fix round kept the window's preference for a verified LRV if, on 009 and 010,
      the step's p95 after the LRV's track is at most 0.25 LSB above the master's track's and under
      the gains-Off p95; it is one-sided, an LRV track better by any margin kept, which 33f5730's
      Tier 1 case, 0.75 LSB under, holds. Measured at 61f08cc: on 009 9.281 LSB after the master's
      track and 9.256 after the LRV's (−0.025; 25 of 63 windows above the master's, by up to 1.031,
      in 11 to 12 s), on 010 20.543 and 20.475 (−0.068), against 10.135 and 25.416 with the gains
      off. Both keep it, so the window reads the LRV and stores its track, from which an agent's
      track of the same take, read from the master, differs by up to 0.0341.
    - **P-GAIN's default and the keyframes track (16; D72).** P-GAIN gives Auto over the seven takes
      measured (004 to 010); take 17 has no file. Keyframes alone come within ln 1.005 of the 4 Hz
      track on no take (0.0122 to 0.2348 apart), so that track is built, measured on each take and
      offered to no one, as 16 has it.
    - **The window's key, reruns and new projects (13.3, 13.5, 16, 17; amendments 14 and 15; D70,
      D72, D73).** Amendment 14's T12 key, "the stored source and the tune being changed beside the
      rig's revision", is read for the analysis and Match now as the basis, the tracks, front track,
      calibration, geometry and gains as at the press, compared by `still_holds`, without `rig_rev`,
      which a gains-only or feather edit moves, and held while a number of the pane's is being
      changed; a key that no longer holds gives "The stitch changed while it ran: press it again"
      and no edit. 16's quiet rerun follows a tune edit of the session: opening a saved project arms
      none, even with a step on top that left the track stale, and Analyse reruns the track there
      (E3; `exposure::loaded`, from `poll_loading`; `a_saved_project_opened_again_arms_no_rerun`,
      with two must_fail controls). A new camera project starts its analysis as it opens
      (`AppState::exposure_on_open`, set by `run::configure` outside `--smoke`), since P-GAIN gives
      Auto and an Auto with no samples can't be stored; keyed on the source as the profile default's
      step left it, its "Exposure match" lands as a step of its own, and the project is dirty once
      it lands. Amendment 15's "counted clean (`Doc::mark_clean`), so a clip opened and closed
      untouched asks nothing" no longer covers a camera project whose match has landed. Why: the key
      lets an answer land over keyframe or view edits, so a `mark_clean` after it would lose them
      (R2, R6); `smoke.rs` holds the dirty project with a control, and whether it should ask is
      Pat's question.
    - **Agents (14, 16; D58, D72).** As 16 has it, an agent's `set_stitch` with gains `{"mode":
      "auto"}` saves "Set stitch" and answers with a job, `exposure_match`, the D58 table's second
      kind, on render's queue and worker, ending in one "Exposure match" edit; `edit` decodes
      nothing (`an_auto_set_stitch_answers_with_a_job_and_decodes_nothing`), `dry_run` checks the
      edit, not the job queue, and starts nothing (E20), and `spherecut call` refuses it. Where it
      departs: `stale_basis` is a new code; an analysis that measures nothing is `bad_edit`
      ("set_stitch refused, unmeasured: …"), and an analysis's refusal (`AnalysisError::Refused`)
      reaches the agent as `not_equirect` for now (`crates/agent/src/ops/exposure.rs:256`, E21),
      `rearm_span`'s overflow, unreachable in practice, among them. A job stale before it starts
      fails `stale_basis` at once, having decoded nothing, its `next` by what changed (E6;
      `a_job_stale_before_it_starts_fails_at_once`); one that goes stale while it runs measures to
      its end, then fails `stale_basis`. A cancel while another call holds the project's lock ends
      the job within one `LOCK_TRY`, 100 ms, of `LOCK_WAIT`'s 2 s (`lock_unless_stopped`,
      `crates/agent/src/ops/exposure.rs:38` and 169): 3.1 to 101.3 ms over 8 runs, where at 9b82b0a
      it took 2.000 s and ended `project_locked` (E23). `job_lost`'s words are built at run time
      (`crates/agent/src/jobs.rs:542`) and count against no listed bytes. Why the codes: export's
      `AnalysisError::Refused` carries words, not a kind, so a typed refusal waits on export (E21).
      Bytes: `tools/list` 12,287 of 12,288, `job` 646 of 650.
    - **The strips by caller (16, 4.1 rule 2; D72).** 16 leaves the strips' device unsaid. The
      window's analysis takes them on a GPU, its own `Gpu::beside` (lavapipe in the window's tests),
      and the agent's on its one headless device (`SPHERECUT_ADAPTER`'s choice, else the adapter
      Auto picks), each falling back to the CPU (`StripsOn::Cpu`) only where no device opens; the
      estimator's own tests, export's `tests/analysis.rs` and `tests/analysis_pace.rs`, and Tier 2c
      take the CPU reference's strips (4.1 rule 2). Why: on the CPU clip 9's strips took about
      197.757 and 194.908 s beyond the decode in the round's two runs (174.623 and 280.787 s in the
      first runs), where the design estimated about 136 s [est] (E26).
      `the_estimators_ratio_agrees_on_gpu_and_cpu_strips` holds GPU and CPU within 0.002 on
      lavapipe; it can't run on RADV as written, since the goldens' `gpu()` asserts a CPU device
      (R4).
    - **5.1's and 13.5's callers (5.1, 13.5; D62, D72).** The lists of the jobs that call camera's
      readers gain the window's exposure analysis, which reads record 4 (`exposure_record`) and
      verifies the LRV (`verify_companion`) after `may_block`; agents call them on the exposure
      job's worker.
    - **19.6.** "Exposure and profiles ≤ 3 s each" gives exposure 3 s, which the types commit shared
      as unit (a) 1.0 s, (b) 1.3 s, (c) 0.5 s and (d) 0.2 s. Measured on the cloud box (4 cores, the
      dev profile, lavapipe), each binary alone, by the fix round's groups at their tips and by the
      merge at 62be3fe: export's `tests/analysis.rs` (11 tests) 17.59 to 18.25 s against its printed
      `BUDGET_S` of 16.1 s; `tests/analysis_pace.rs` 28.89 to 29.97 s against its 32.7 s; the
      goldens binary 20.87 s, against 16.71 to 17.23 s at the types commit; render's `seam::gain`
      tests 2.1 to 2.9 s; the app's `tests/exposure.rs` 38.0 to 42.9 s against its 37.3 s;
      `exposure_pace.rs` 27.10 to 28.59 s against its 32.5 s; `never_blocks_exposure.rs` 4.86 to
      5.01 s against its 6.0 s; the agent's `tests/exposure.rs` (16 tests) 25.28 s one test at a
      time and 12.55 to 13.03 s on four threads, against its 15.6 s; export's
      `tests/tier2_exposure.rs`, its Tier 1 tests, 1.251 s; the parity cell, in the heavy set, 7.55
      s. The seven new binaries come to about 143 to 151 s (the agent's run serially), and with what
      the slice grew in older binaries to about 157 to 167 s: (a) about 59 to 62 s, (b) 71 to 78 s,
      (c) 25 s and (d) 1.3 s. The row stays at 3 s on paper with the overrun named, looked at again
      when M3 is done with the kittests row; no check was cut and no fixture shrunk, and the two
      printed budgets now past are left for the plan's owner, since raising one loosens it. Which
      binaries join the heavy set is Pat's question; the candidates, each alone at cargo's default
      of four test threads on this box, are export's `tests/analysis.rs` (17.59 to 18.25 s) and
      `tests/analysis_pace.rs` (28.89 to 29.97 s), the app's `tests/exposure.rs` (real 38.0 to 42.9
      s) and `exposure_pace.rs` (27.10 to 28.59 s), and the agent's `tests/exposure.rs` (11.36 to
      13.03 s, and 25.28 s one test at a time). `cargo xtask check --merge` at f837216
      took 28m44.9s, 2362 passed and 84 ignored, against about 25 min at f4e9122 (2302 and 81);
      f4e9122 isn't the slice's base, and M4's eb96edb, which came in at f6718e7, brings one ignored
      test and at least one passing one, so the slice's own are at most 59 tests and 2 ignored
      (`#[ignore]` attributes 82 at f4e9122, 83 at f6718e7, 85 at 9b82b0a; E28). The fix round's
      growth (about 4.5 s in export's `tests/analysis.rs`, 5 to 10 s in the app's
      `tests/exposure.rs`, and the agent's binary from 16.1 to 25.3 s one test at a time) came after
      that run, and no check has measured it.
    - **22.1's M3.15 row.** It depends on M3.10 and M3.11, but was built on M3.16's tip, so it
      merges after M3.16. Its done-when, as held: the estimator's properties at 100,000 cases
      (render's lib, 760.9 s in unit (d)'s `props --base f6718e7`, before the round's E7 change);
      the ramp against its truth through the same filter, missed through a causal one
      (`the_ramp_matches_its_truth_through_the_same_filter_and_misses_through_a_causal_one`);
      `dfish_exposure_match`, with its swapped-split control; export parity with Auto,
      `rung4_auto_twin_matches_its_zero_phase_track` in export's `tests/stitched.rs` (the heavy
      set), 47.31 dB against a floor of 43.5 dB, the causal filter's track 38.70 dB; the stale-basis
      tests (the app's `a_stale_track_is_used_until_a_quiet_second_reruns_it`, the agent's
      `a_tune_changed_meanwhile_fails_stale_basis` and
      `a_job_stale_before_it_starts_fails_at_once`); `analysis_stands_aside_while_playing` in the
      app's `exposure_pace.rs`, beside export's `analysis_pace.rs`; the agent's
      `an_auto_analysis_ends_in_one_exposure_match_step`; `exposure_step_after_match` recorded on
      clip 9 (above; take 17 has no file); P-GAIN's default, Auto, from `p_gain_on_pats_takes` at
      61f08cc over the seven takes measured, each take's ratio by track (ln of track 1's lens over
      track 0's) and moves for R, G and B, which M3.15's slice note gives as a table, as 4.3 and
      the row's What Pat sees ask: 004 −0.0426, −0.0706, −0.0799 and 0.0062, 0.0069, 0.0080; 005
      −0.0473, −0.0856, −0.1078 and 0.0060, 0.0056, 0.0074; 006 −0.0283, −0.0498, −0.0921 and
      0.0103, 0.0128, 0.0187; 007 −0.0297, −0.0541, −0.0844 and 0.0030, 0.0023, 0.0035; 008
      −0.0120, −0.0383, −0.0669 and 0.0058, 0.0058, 0.0083; 009 +0.0186, +0.0164, +0.0100 and
      0.0246, 0.0303, 0.0347; 010 +0.0206, +0.0053, +0.0071 and 0.1576, 0.2094, 0.1652 (every
      take past ln 1.01 in a ratio, every take but 007 past ln 1.005 in its moves). Rule B's bound
      on 006 and 007, the slice's own, holds at 5 and 9 frame threads, not at 16 (above). What Pat
      sees, "no colour step at the seam, in preview and export", was checked on clip 9 through
      `spherecut frame --project`'s stills (the gains off, the master's track and the LRV's) and on
      the synthetic twins in the window, not yet in a window on Pat's footage.
    - **Handed on.** To M3.17: take 17's gate by 16's rule (`UnderTwo` where p95 + 3σ ≤ 2 LSB, else
      `Floor(p95 + 3σ)`), with σ as Pat chooses and a control that can fail, since on clips 9 and 10
      the floor lies above the gains-Off p95; the keyframes-only track, offered to no one until each
      take, take 17 among them, is within ln 1.005 of its 4 Hz track (none is now); odin's decode of
      clip 9 for the analysis (about 33 s on Vulkan Video [C], unmeasured), the GPU strips' cost at
      8K on RADV, and the agreement test made to run there; Rule B's share on a box where FFmpeg
      picks 16 frame threads; and Pat's first look at the Exposure line on clip 9, the note's six
      steps. To M3.21's review: the window and an agent on one project, beyond step (3.8)'s
      agreement within 0.002. To M4's merge: `tools/list` at 12,287 of 12,288 bytes, one byte left,
      counted against M4's growth. Beyond M3: a skip that knows the stride, which Rule B at 16 frame
      threads would need.
    - **Open.** The exposure row (above; Pat's question for the heavy set). σ for take 17's rule
      (Pat's question). A new camera project dirty once its match lands (Pat's question). Rule B at
      16 frame threads: whether its bound counts as held at the cloud box's 5, waits for a skip that
      knows the stride, or waits for odin's decode; `p_gain_on_pats_takes` doesn't print the thread
      count beside the share. The two printed budgets past (export's `tests/analysis.rs` 16.1 s, the
      app's `tests/exposure.rs` 37.3 s): derived again or left. The planted LRV test's blue bound,
      ln 1.015 for the brief's ln 1.01, since the 4:2:0 coding carries the planted red excess into
      blue by +0.0102 on the 192² halves, waits on sign-off. Waiting's code form, a standing-aside
      flag in export's `Progress` or `Pace` (E19). A typed refusal kind for the analysis (E21);
      docs/agents.md's `not_equirect` row doesn't name `rearm_span`'s overflow. An agent's job that
      goes stale while it runs measures to its end. Clip 9's sample 47 is a segment of one sample
      (restarts at 47 and 48), its ratio (0.187, 0.213, 0.246) on the master's track against about
      −0.035 on either side, in the windows where the step is largest; whether it is real or a
      shutter step caught mid-interval is unmeasured. In the first runs clip 9's analysis took
      330.929 and 447.121 s, the strips 106 s apart, unexplained. `scripts/build-ffmpeg.sh`
      configures FFmpeg without `--enable-libvpx`, so `cargo xtask compat --test` against those
      builds would stop at media's `vp8_layers` tests, whose libvpx lookup is an `expect`
      (`crates/media/src/seek.rs:2991`); plain compat builds and links. The CPU adapter's warning
      draws its second line under its Copy and Dismiss buttons at 960 points, and `cargo doc
      --document-private-items` fails in four places, both older than the slice.
    - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 16); 5.1's
      callers of camera's readers; 11.2's Auto track; 13.5's callers; 16's strip grid; 19.4's M3.15
      row; 19.6's exposure line; and 22.1's M3.15 row. Each but the header's count is marked
      [amendment 16].
17. **What M3.14 settled (2026-12-04).** These override the sections they name, which are not
    rewritten. D71 and D80 and their dated notes of 2026-12-04 (on D25, D31, D40, D67, D69, D72 and
    D77) and PROGRESS's M3.14 note hold the detail; where one of them says otherwise, this item
    holds. The slice was built on `m3/lrv`, stacked on M3.15 at eb8f8cb (M3.15's tip), on the types
    its units share (fb37849), in four units ((a) the crop, the group and the maps, (b) the window,
    (c) the rows off the window, (d) integration; `cargo xtask check --merge` passed at 48bf48f),
    reviewed afresh at f5a2a5e (33 standing findings once merged, L1 to L33: 0 major, 13 minor and
    20 nits, the nits unverified, with 11 more refuted, and three settlements, S1 to S3) and fixed
    in a round of four groups on two lanes (the rows and the engine, merged at f0567a5; the switch
    and the notices, merged at 3e4857b), and the docs. It merges after M3.15, as M3.15 after M3.16,
    once its own gates have run (`cargo xtask check --merge`, compat, and `cargo xtask props --base
    eb8f8cb`, again since the round changed `media::lrv` and render's upload property) and odin has
    run its four rows (22.1's HW column reads "odin"; handed on below). Code cites here are at
    3e4857b. The slice is about 13,500 lines (44 files at 3e4857b over eb8f8cb, 13,497 added and 313
    removed; 11,239 and 204 at f5a2a5e, before the round), against 22.3's "about 3,000".
    - **Section 15 as built (15; D71).** 15's design holds and is built where it said: media's
      `media::lrv` (the frame-count rule `lrv_frames`, ⌈n / r⌉ in whole numbers; the frame map ⌊i /
      r⌋ and its inverse; the time map `lrv_frame_at` in exact rationals, the offset as the LRV's
      lateness; `master_frames`; the half rule `columns_of`), render's `upload::Columns`, a checked
      view of a frame's columns, with `buffer_planes`, playback's `LockSpec.columns` beside media's
      `VideoRequest.place`, and the app's `proxy` module. The LRV opens as a lock group of two
      members over its one stream, each member keeping its half through `Columns` in a slot of its
      own, shown all or none by `pick_pair`; time goes by pts on the master's grid;
      `Settings.proxies` is `Off` or `WhenPresent`, turned by View ▸ "Proxies (LRV)" and File ▸
      Settings' "Play the LRV when present", each reopening at the same time with nothing in Edit's
      history (W2, `the_proxy_toggle_reopens_at_the_same_time_and_edits_nothing`); the overlay's
      first line says "proxy"; export, the CLI and agents read the master, which the project holds
      (W4, `an_export_with_proxies_on_decodes_the_master`: the window's export under the proxy
      equals the master's byte for byte in luma over 30 frames). Question 3's default is
      `WhenPresent`, Pat's answer of 2026-12-04; the smoke run and the tests' settings take `Off`. 22.3's
      one clause on the types ("M3.14 adds `LockSpec.columns`") also took `VideoRequest.place`,
      `media::lrv`, `Columns` and the `proxy` module's shell (fb37849).
    - **The lookup on the Info pane's probe job (5.1, 11.1, 13.5, 15, Appendixes B and C; D71).**
      The five passages that have the player's `OpenJob` or open job find and verify the LRV (15 at
      4704-4706, 5.1 at 3345-3349, 11.1 at 4443-4445, 13.5 at 4658-4661 and Appendix B at 5225) read
      the Info pane's probe job: `proxy::look` (`crates/app/src/proxy.rs:443`) runs on it
      (`crates/app/src/panes.rs:269`), between media's probe and its text, finding the LRV's name by
      `companions`, verifying record 4 by `verify_companion` after `may_block`, and fitting the LRV
      by the timing tables; its answer is a `Found` (None, Missing, NameOnly, Unfit, Verified, or
      Lone for an LRV opened by itself). The lists of the jobs that call camera's readers (5.1 at
      3347-3349, 13.5 at 4659-4660, SCOPE-11 at 5292) gain the probe job, which already called one
      at eb8f8cb (media's probe reads the trailer), and a toggle's reopen reads nothing. Why: the
      probe job already runs off the UI thread and already reads the trailer; in the player's open
      the trailer would be read again at each open and each toggle, and record 4's read would enter
      playback, which needs nothing of it but `LockSpec.columns`. Held by
      `look_finds_missing_name_only_unfit_and_verified` (every arm a fixture reaches, each with
      controls for the verified check and the fit) and `never_blocks_proxy.rs` (an `.insv` beside
      its LRV, the proxy toggled off and on, the backend gated and the harness thread marked; its
      controls, camera's `read_trailer` and `proxy::look` called on the marked thread, each panic).
    - **Only a verified LRV plays (5.4, 15; D71).** 15 has `verify_companion` check record 4 and
      leaves the other answers unsaid. As built only `Found::Verified` plays, as M3.15's `lrv_of`
      requires of the LRV it analyses; the others give way to the master with words: an LRV paired
      by name only, "{name} isn't verified as its copy: {why}; the master plays"; one that can't
      play in its master's place, "{name} can't play in its place: {why}; the master plays", the
      reason `fit`'s ("its picture is {w} × {h}, not two halves side by side", "its half, {h}, is
      odd", "its master has no frames" (L18), "its rate, … fps, isn't the master's … fps over 1, 2
      or 4", "it holds {frames} frames, where the master's … at r … make …"), the master's frames
      the fewer of its two lenses' (`media::lrv::master_frames`, L4, as M3.15's `read_master` takes
      them); a missing one, "No proxy for this file", only when proxies are turned on (the toggle,
      the Settings row or Restore defaults, L15); and an LRV that verifies and fits but fails to
      open, "{name} couldn't be opened: {why}; the master plays", the master opened again at the
      time it was at and no switch made again for the file, the reason in the player's words
      (`proxy::failure_reason`: the member's error first, then an OpenFailed or DecodeFailed notice,
      then the lock's words, never a field's name; L2;
      `an_lrv_that_cant_be_decoded_gives_way_to_the_master`, on an LRV whose mdat is overwritten).
      Why: an LRV paired by name only could be another take's, and the analysis already refuses one.
    - **The switch after the lock, never for a refused one (9, 13.2, 13.5, 15; D71).** 15 gives the
      proxy's open (`open_locked(lrv, [0, 0], LockSpec { columns })`, 4710-4711) without saying
      when. As built `proxy::tick` switches once the master's pair has opened and its lenses have
      locked, both lenses' infos are in and the making isn't still waiting for its first lens, which
      can be before the project exists (on W1's fixture it is); a pending lock waits, and a refused
      lock never switches (`proxy::barred`), the master staying shown as its lenses with the lock's
      notice and the export window's refusal (L1;
      `a_master_whose_lenses_dont_lock_stays_its_lenses`, its control `insv_lrv`'s master, which
      plays its LRV). The test-only `Controls::make_from_the_proxy` skips the lock's wait and the
      making's, never a refusal. Why: the LRV's group, whose members share one stream, always locks,
      and would hide a pair that doesn't (13.2, 13.5).
    - **One half rule (15; D71; S1).** Each member's columns come from one path,
      `media::lrv::columns_of(model, firmware, tracks, file, side)`, pure, which `proxy::halves`
      calls at every switch, the first and a reopen alike, with the probe's camera looked up in
      camera's table and the tracks in the order the master's pair opened in; `columns_for` is
      `columns_of` on a project's camera source (the Tier 2 rows), and export's agreement test
      (`lrv_places_agrees_with_medias_columns`) reaches the table through it. 15's `[(832, 832), (0,
      832)]` holds for the X5 row's `lrv_half_track` `[1, 0]` over tracks `[0, 1]`. A project of the
      file under another source (Treat as equirect, an EAC pair, a camera source naming other
      tracks) plays its LRV cut for the file's own lens order, shown raw, as its lenses were; code
      reading holds that, no window test. Why (S1): at f5a2a5e the first switch took its columns
      through `media::lrv::columns` on the probe's camera and a reopen through `columns_for`, and
      only W1's control (b) caught the half rule swapped; through one path the same fault fails
      media's row test, export's agreement test and W1 at its step 1.
    - **D25's paths, path B's two copies (15; D25, D31, D77).** 15's paths hold with no exception,
      and where it says "the Copier copies the member's whole picture as today" each member's Copier
      copies its own whole picture, so an LRV frame costs two decodes and two whole-picture copies,
      each serving one half; `shared_vulkan.rs`'s packed case fills both halves from one copy, the
      test's shortcut, not the player's (L11). `upload_from_buffer`'s end check is wgpu's rule
      through `buffer_plane_fits` (`crates/render/src/upload.rs:479`, the function at 1100): the
      right half's chroma ends 128 B inside its 2,236,416 B buffer. `Columns` refuses width 0, a
      view past the picture, and an odd first column or width under 4:2:0 and 4:2:2 (15 names
      4:2:0); it reaches a slot only by copies, and `upload_imported` refuses it (D77 kept). A
      member with columns under VA-API's opt-in import is downloaded
      (`a_vaapi_member_with_columns_is_downloaded`); a bad columns spec fails each frame of its
      member with `UploadFailed`. 15's tests take I422 too (L23): the upload test runs NV12, I420,
      P010, I422 and Gbrp, and the property a 4:2:2 layout among its four. No Tier 1 playback test
      reaches `copy_out`'s columns branch, `upload_on_device`'s download for a member with columns,
      or import's guard (Open).
    - **The time map on the master's grid, at offset zero (4.3's P-TRK, 15; D71; duty 118).** At
      master clip time t the window seeks the player exactly to t less the LRV's lateness
      (`proxy::to_player`), and media's exact seek shows the frame with the greatest pts at or
      before it; every reading (frame numbers, marks, In and Out, steps, the bar's end) comes back
      on the master's grid through `AppState::clock_info`, `proxy::master_frame_at` and
      `proxy::frame_time`, at 59.94 and 119.88 too (W3,
      `the_proxys_steps_marks_and_media_are_the_masters`, at 59.94, its oracle the master clock).
      `media::lrv::lrv_frame_at` is the same rule on the LRV's nominal grid (j / rate from 0, as the
      X5's are), which W3 and `lrv_matches_master` hold the shown frame to; a file with gaps or a
      late first pts is outside it. The offset is 0 on every pair, by pixels: in
      `lrv_matches_master`'s sweep offset 0 is best by 0.1724 on 004, 0.1805 on 005, 0.1644 on 006,
      0.0136 on 007, 0.0029 on 008, 0.3253 on 009 and 0.1727 on 010, which closes P-TRK's LRV clause
      (3220-3222) and 15's "plus P-TRK's LRV offset if any" (4746). The offset's sign is written in
      six places (`to_player`, `to_proxy`'s seek, `clock_info`, `master_frame_at`, `frame_time`,
      `lrv_frame_at`; L10), and the play span (`AppState::sync_span`) and the scrub bar's cache
      shading (`transport::scrub_row`) are right only at offset zero (L19), so duty 118's change of
      the offset must map both and move all six.
    - **The fallback's offer (9, 15; D71).** With proxies off, any decoder's fallback to software,
      for a master whose LRV the lookup verified, says "{reason}; playback may be slow; its LRV,
      {name}, plays in real time" (L17) with a "Play the LRV" button, which sets proxies to
      `WhenPresent`. It is offered only where a press would switch (`proxy::offer`): not under
      proxies on, nor for a barred lock, nor once a proxy for the file is in force or has failed
      (L3, `a_failed_lrv_is_offered_no_more`); and since the player tells a lens's fallback at its
      open, before it settles the lock, `proxy::tick` takes back an offer made while the lock was
      pending once the lock refuses, saying the notice again with no offer and no button (L1). A
      banner lays its buttons out right to left and wraps its words left of them, with margins of 6
      points across and 4 down (`a_banners_words_are_clear_of_its_buttons`; tests/stitch.rs's viewer
      keeps its 200-point floor at 213 points).
    - **The seam's tools under a proxy (13.4, 15; D70, D71).** Measure seam is off under a proxy,
      its reason "Turn proxies off to measure the seam", since it reads the frames the viewer draws,
      at the LRV's 832 a lens. Estimate distance stays, since it decodes the master's own tracks,
      and its worker takes the doc's rig at the master pair's sides (`proxy::master_rig`, from the
      sides read before the switch), not the viewer's at the LRV halves' (192 against 384 on the
      fixture before unit (b)'s fix); W3 holds it with a control that hands over the viewer's rig.
      The seam drag stays on the viewer's rig.
    - **D80, an LRV opened alone (3.1, 11.1, 15, Appendix B; D80; S2).** New scope: the plan's LRV
      lines (3012-3014, 1031, 4443-4445, 5225, 2897 and 4748-4749) give no rule for an LRV opened by
      itself. As built it is known by its name alone, shown flat with both halves side by side, and
      no project is made of it; a Lenses notice headed "A camera's LRV: its two lenses side by side"
      (L16) says "an LRV: a recording's low-resolution copy, its two lenses side by side", with an
      "Open the master" button when its master is beside it and verified, which opens the master as
      File ▸ Open does, off the UI thread; otherwise no button, and the words add "its master isn't
      beside it, or isn't verified as the file it was made from". W5,
      `an_lrv_opened_alone_is_flat_and_offers_its_master`, holds it with a control each way. S2 kept
      the button; the narrower form, flat with the notice and no button, is Pat's to choose, and D80
      lists the change.
    - **The slow-member backend (9, 15; amendment 6).** 15's `SyntheticBackend` with the slow lens
      set per decoder (4758-4760) is `PerStream`, its cost, jitter and hold keyed by
      `VideoRequest.place`, the player stream a decoder serves
      (`per_stream_slows_the_place_asked_for`); `cost_at_open` is gone. In
      `a_packed_proxy_never_shows_its_halves_apart` both members are jittered, member 1 1.7 to 3
      times slower, where 15 says 2.5 to 3 (its words said so from L25); 0 presents apart, and its
      lock-off control, the lock refused by a one-frame offset and each member picked on its own,
      above 0, with the members' columns held whatever the group's status.
    - **Rung 6's reading (4.2's rung 6, 15; D71).** "Rung 2, downscaled" is read as the still
      renderer's picture of the master's own lenses at the same view and output size, the renderer's
      mips doing the downscale, against the window's picture under the proxy
      (`rung6_the_viewers_proxy_is_the_master_downscaled`, W1): 37.926 dB and 0.97411 in luma in
      three runs on lavapipe at 693 × 286, its floor 35.0 dB and 0.971, the lenses swapped 11.73 dB
      and 0.665, and a reopen's halves held against the first switch's (its control (b)).
    - **`lrv_matches_master` and its gate (4.1 rule 3, 15, 19.4; S3).** Unit (d)'s record at cda25c1
      on Pat's seven pairs (`docs/research/m3/lrv.md`, 278b2e7), each pair's LRV halves and its
      master stitched the same way at the LRV's size at 20 moments matched by time, gave medians
      0.8568 (008) to 0.9110 (007) and σ 0.0030 to 0.0244; the fix round set the gate in a commit of
      its own (a02aa61), the lowest median less 3 × the largest σ, 0.856764 − 3 × 0.024405 =
      0.7835504, rounded up to `GATE = Some(0.7836)`, which every pair clears by 0.073164 to
      0.127379, and clip 9's controls, its halves swapped (0.336481) and its LRV one frame late
      (0.539269), sit 0.447119 and 0.244331 under. The controls are judged at the gate in force
      (`controls_gate`), a gated run that measures no control fails, as it now does on an empty
      samples folder (L5), `would_be_gate` refuses NaN, and the synthetic twin is held at
      `TWIN_FLOOR` 0.99 (0.998088; its halves swapped 0.519843; L6). The gate would catch a
      one-frame slip on five pairs (their shifted medians 0.5393 to 0.7458) and on neither 007 nor
      008 (0.8518 to 0.8974), where the sweep is printed and never asserted. 15's "its 30-frame GOPs
      [F]" (4767) reads "its GOPs (30 frames, 25 on 005)"; VERIFY-13 (5281), the review's record,
      and amendment 4's LRV lines (149-154) stand as written. The run took 740.62 s alone in the
      cloud; the round didn't run it again.
    - **The rows on hardware (15, 19.4, 19.5; F096; D32, D42).** `bench_playback_x5_stitched`'s clip
      8 LRV arm gates its drops on `Auto`'s hardware kind (path B on odin, VA-API's copy on huginn),
      and `on_default_path` fails a Vulkan run that copied its frames, kept none on the GPU or had
      one refused, in the drop bench and the seek bench both (L8); clip 8's take is named when
      absent (L7). F096's seek bench is new, `bench_seek_lrv_stitched`, timed from `player.seek` to
      the first present of both halves through the `Player` on path B, its seek half run by
      `seeks_on` (L9), a row in 19.5's table pending odin; any hardware run off Vulkan Video fails
      it, so it fails on huginn's VA-API. `zero_copy_lrv_matches_copy`'s truth is a software decode,
      strict, its wrong lines labelled on odin's GFX11 R8 signature or off it (the pair check's,
      amendment 6), on every locked way the pair check plays (`lrv_variants`), where 15 (4772-4775)
      says byte for byte through path B and the download. `lrv_packed_vs_pair` is in
      `dfish_view_rows`, its one-slot-with-rects control at 101.5 LSB against 4.
    - **The sound under a proxy (15; D71).** The LRV's own AAC plays under the proxy and the
      master's after the switch back; 15 says nothing of it. On clip 8 both are AAC 48 kHz stereo
      from 0, the LRV's ending 21 ms earlier; 006's LRV has 145 audio frames against its master's
      146, and 007's 228 against 226. A Known issue.
    - **The samples' path (2, 4.4).** On the cloud box of 2026-12-04 Pat's X5 files are at
      `/home/user/spherecut-samples/insta360-x5/`, where section 2's samples line and 4.4's cloud
      command (2984-2986, 3325-3326) give `/home/claude/…`, the box's path when the plan was
      written; `tier2_tracks.rs`'s doc names both (7b488ed).
    - **15's code cites at 3e4857b.** Its cites are fde9540's, as the header says; at 3e4857b
      `upload_from_buffer`'s end check is `crates/render/src/upload.rs:479`, calling
      `buffer_plane_fits` at 1100 (15's "upload.rs:355"); in `crates/playback/src/upload.rs` the
      pass is at 318 (15's 279-295), `upload` 531 (465-557), `upload_on_device` 685 (588-599's
      fallback) and `copy_out` 795 (633-661); in `crates/playback/src/worker.rs` `OpenJob` is at 112
      (5.1's 105), `on_device` 376 (276-306) and `member_on_device` 411; `Player::open_locked` is
      `crates/playback/src/player.rs:878`; `shared_vulkan_matches_copy_path` is
      `crates/playback/tests/tier2_playback.rs:4409` (15's 1915); and `Settings` is
      `crates/app/src/settings.rs:87`, its doc at 82-84 and `Proxies` at 66-80 (15's 69-87, design
      7.5's item 7, which unit (d)'s shorthand left out).
    - **19.6.** "LRV ≤ 5 s", which the types commit shared as unit (a) 1.5 s, (b) 2.5 s, (c) 0.8 s
      and (d) 0.2 s. Measured on the cloud box (4 cores, the dev profile, lavapipe), each binary
      alone, by unit (d) at 48bf48f, by the fix round's groups at their tips and by the merge at
      3e4857b. Unit (d) totalled the row in one session, each grown binary run whole with the
      slice's new tests skipped and with only them: about 37.7 s ((a) 2.39 s: the lock suite +1.65,
      render's `tests/upload.rs` +0.45, `shared_vulkan` +0.19, media +0.07, playback's lib +0.03;
      (b) 30.93 s: `tests/proxy.rs` 23.98, `never_blocks_proxy` 6.83, the app's lib +0.12; (c) 4.35
      s: `tier2_playback` +2.92, `tier2_lrv` 1.28, the goldens' row +0.15; (d) 0), and about 39.6 s
      test by test; its first 43.0 s, which took the base's times from another day's check log, is
      withdrawn. No one-session total was taken after the fix round; its binaries: the lock suite
      (38 tests) 8.37 s against 8.01 s before L25's change to its words, and its 10.0 s; render's
      `tests/upload.rs`, with L23's I422 cases, 9.40 to 9.83 s against 8.96 to 9.85 s at f5a2a5e,
      the two taken in turn in one session (9.15 s at the merge, 9.55 to 10.29 s in unit (d)'s runs;
      one run of 20.23 s beside the other lane's window tests); the app's `tests/proxy.rs` (8 tests)
      24.93 to 25.69 s with nothing else running, 26.24 to 27.33 s in three runs the same hour and
      25.97 s at the merge, against its printed `BUDGET_S` of 31, its time in each run W4's (25.690
      s in one), L1's legs about 1.6 s of it; `never_blocks_proxy` 6.397 to 6.551 s and 6.737 s at
      the merge, against its 7.9 s (8.1 before the round); `tier2_lrv`'s Tier 1 1.16 to 1.37 s
      against its 1.7 s; `tier2_playback` 11.56 s at d277a6e and 11.99 s at the merge, its LRV
      halves the seek 2.92 s, the packed proxy 2.63 s and the truth 1.83 s. The row stays at 5 s on
      paper with the overrun named, looked at again when M3 is done, beside amendments 12 to 16's;
      M3's sum on paper is unchanged, no check was cut and no fixture shrunk. Whether W4 joins the
      heavy set is Pat's question. `cargo xtask check --merge` at 48bf48f took 34m56.9s, 2417 passed
      and 87 ignored, against 29m46s at eb8f8cb (2377 and 84): 311 s more, the three new binaries
      34.3 s of it (`proxy` 25.84 s, `never_blocks_proxy` 7.25 s, `tier2_lrv` 1.20 s) and about 6.5
      s their build, the heavy set 426 s against 355 s (41 s of it `rig_fit_e2e`'s line rebuilding
      nine crates), and most of the rest in binaries the slice didn't touch, read as the box's
      speed. `cargo xtask props --base eb8f8cb` at 48bf48f: 17 targets at 100,000 cases, 0 failed,
      1688.4 s. The fix round's growth came after both runs, and neither has measured it.
    - **22.1's M3.14 row.** It depends on M3.10, but was built on M3.15's tip, so it merges after
      M3.15. Its done-when, as held: rung 6 through the app's viewer with its control (above);
      `lrv_packed_vs_pair` with its control; the frame-map and `Columns` properties at 100,000 cases
      (props at 48bf48f; media's three new properties 12.59 s alone, the `Columns` property about
      1.2 s of render's lib); `a_columns_upload_is_its_cut_outs_byte_for_byte` and
      `shared_vulkan.rs`'s packed case byte for byte, each with its control;
      `a_packed_proxy_never_shows_its_halves_apart` at 0 apart and its lock-off control above 0, the
      packed and mismatched tests 20 times each with 0 failures (41.7 s and 41.2 s);
      `never_blocks_proxy.rs` with its two controls (above); W4, an export with proxies on reads the
      master; `lrv_matches_master` recorded per pair with both controls, then gated at 0.7836 in a
      reviewed change of its own (above); and on odin, pending, `zero_copy_lrv_matches_copy`, the
      stitched LRV seek p95 < 150 ms, clip 8's LRV at 0 dropped, and `lrv_packed_vs_pair` on RADV.
      What Pat sees, "8K clips scrub on the LRV; a proxy toggle", was shown in a kittest window on
      clip 8 with software decode (the overlay read, by AccessKit, 67.6 decoded fps, 1.13 times what
      it needs, on the LRV, against 14.9 to 15.8 fps, 0.25 to 0.26 times, on the master; after a
      toggle the LRV showed in 0.451 to 0.456 s and the master in 3.400 to 3.974 s, timed from the
      step after the click, and from the click itself the first toggle off took 4.196 s and a toggle
      on, with the View menu's opening, 0.926 s), not yet in a window on Pat's desktop.
    - **Handed on.** To odin, with M3.11's run: four rows, `zero_copy_lrv_matches_copy`, clip 8's
      LRV in `bench_playback_x5_stitched`, `bench_seek_lrv_stitched` and `lrv_packed_vs_pair` on
      RADV (D32's other-driver rule), the drop and seek benches on path B with their frames counted
      on the GPU (FramesImported plus VulkanCopies, none refused). To any gated `lrv_matches_master`
      run (Tier 2c, where the samples are): clip 9's take, its controls', or it fails. To huginn:
      VA-API's download for a member with columns and import's guard at run time, and the drop bench
      judged on VA-API's copy (perf.md's row says so; huginn's pending list doesn't yet name it). To
      the slice that changes the LRV's offset (duty 118): `AppState::sync_span` and
      `transport::scrub_row` mapped and the sign moved in all six places. To M3.21's review: unit
      (b)'s window actions (View ▸ "Proxies (LRV)", the Settings row, "Play the LRV", "Open the
      master") for docs/agents.md's table; none is an edit, and none has an agent counterpart (D71).
    - **Open.** The LRV row (above; W4 joined the heavy set by Pat's choice of 2026-12-04, and
      question 3's default is `WhenPresent` by Pat's answer that day; D80's form stands at its
      working default by Pat's choice of 2026-12-10). The start-wait flake, "a play's clock never started in
      500ms" at the packed test's seed 56 alone and the mismatched test's seed 5 beside busy loops,
      traced for about 90 minutes and not found; its next tries, in order: the held-by diagnostics
      in the lock tests' failure messages, the group base and the playhead logged beside each upload
      pass's wanted list under load, the last pass's time in the snapshot, and the keyframe seek's
      playhead between the hold's end and the presenter's give. Steps issued while a step or seek is
      in flight "never landed" under load (packed seeds 1381, 588 and 1149), since the player sums
      the deltas from the first step's start and the runner's `Mixed::lands` returns at the first
      present of the wanted pts: a ruling on how steps compose in flight, then a fix to one side,
      test first by those seeds. The never_blocks binaries' first-pass failures under low CPU,
      untraced. A project saved before M3.14 whose media is an LRV opens as an equirect project of
      its packed halves. 007's LRV runs two master frames past its master (147 × 4 = 588 against
      586), clamped by the doc's trim and not when the file plays with no doc. An LRV with no audio
      beside a master with sound would raise "This file has no audio" under the proxy, and `fit`
      doesn't refuse it; no camera writes one, and refusing it in `fit`, rewording the notice for a
      proxy or leaving it are the choices. export's `read_master` takes the fewer of the lenses'
      frames itself, not through `master_frames`; export's agreement test reads synth's X5 model and
      firmware, not known.rs's row, whose fields are private; synth's `LrvSpec` has no frame count
      of its own and no lens-0-short fault, so no window row holds L4's Verified side. S1's LRV
      under another source is held by code reading only. No Tier 1 playback test reaches
      `copy_out`'s columns branch, `upload_on_device`'s download for a member with columns or
      import's guard. `bench_playback_x5_stitched`'s twin arm has no path B check, and a gated
      `lrv_matches_master` run missing some pairs but holding clip 9 passes. The banners' 4-point
      margins and the offer's shorter words, for Pat to look at; every window test on lavapipe now
      shows the CPU adapter's banner on two rows, which a future layout floor at 960 × 600 should
      count. A rule for how many runs, on a box checked quiet, set a printed budget
      (`tests/proxy.rs` ran 24.7 to 27.3 s in the round's runs alone, about 10 %). The goldens'
      driver drift: 34 render and 5 cli golden entries were blessed on Mesa 25.2.8-0ubuntu0.24.04.4
      and the box runs .5, so their same-driver holds don't run here; re-blessing them in a commit
      of their own or recording the strict holds off until then is the choice.
      `docs/research/m3/lrv.md:29-31` names `media::lrv::columns`, true, where `columns_of` is the
      one path. An unknown proxies word in the settings file drops every stored setting, as for
      every setting (H9).
    - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 17); 2's samples
      line and 4.4's cloud command (the path); 4.2's rung 6 (its reading and floor); 4.3's P-TRK LRV
      clause (offset 0); 5.1's callers of camera's readers; 11.1's "No proxy field"; 13.5's callers;
      15's finder, its offset clause and its GOPs; 19.4's M3.14 row (the gate); 19.6's LRV line;
      22.1's M3.14 row; Appendix B's proxy row; and Appendix C's SCOPE-11. Each but the header's
      count is marked [amendment 17].
18. **What the tiering slice settled (2026-12-11; D84).** These override 19.6 and the places
    below, which are not rewritten. D82 (Pat's choice of 2026-12-10, "Tier 1 is tiered by cost")
    and D84 hold the detail; where either says otherwise, this item holds.
    - **One total instead of 19.6's rows (19.6, 4.1 rule 5; D84).** `cargo xtask check` holds its
      Tier 1 run to the everyday total, `TOTAL_S` in `xtask/src/cost.rs`, 700 s: libtest's
      `finished in` times of every test binary, summed, at most that, the sum and the five slowest
      binaries printed each run. 19.6's per-suite rows, its "M3 adds at most about 135 s" and every
      amendment's note on a row (4, 5, 8, 9, 10, 11, 12, 13, 14, 15, 16 and 17) stand as history,
      no longer as limits; a suite's own printed `BUDGET_S` still holds that suite where it prints
      one. Rule 5's "each new suite has a wall-time budget (section 19.6)" reads: each new suite
      prints its time, and the slice keeps Tier 1 within the total. Pat's choice of 2026-11-28 to
      look at M3.7's row again when M3 is done is answered by D82.
    - **The heavy set takes the slow tests (19.6; D60, D84).** Every Tier 1 test that took 10 s or
      more on the 4-core cloud box at 8891d3e is a `Why::Cost` line of the heavy set (`xtask/src/
      heavy.rs`), run before every push to main by `cargo xtask check --merge`: 70 of the 73 such
      tests, by name or in seven binaries taken whole. Three stay in the everyday run, where a line
      can't name them (a lib test and two inside modules; D84 names them). No test was deleted and
      no fixture shrunk.
    - **What a slice does now (4.1 rule 5, the slice notes).** A slice whose tests push the sum
      over the total moves its slowest suite to the heavy set in the same slice and adds it to
      D84's notes; a slice note gives the everyday sum at its tip beside the total. The
      props run's 100,000 cases (19.6's sphere row) have no limit: `cargo xtask props` is the
      merge's, not the everyday check's.
    - **Measured.** Tier 1 without the old heavy set summed 1,086 to 1,320 s in three runs on
      the cloud box (166 binaries; `parity` alone 107 to 172 s); with D84's lines out, 543 s and
      556 s in two runs at the slice's tip.
    - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 18).
19. **What the playback liveness slice settled (2026-12-11; D85).** These override amendment 17's
    Open and the places below, which are not rewritten. D85 holds the detail; where it says
    otherwise, this item holds.
    - **Steps and seeks in flight (9, the lock tests' mixed run).** A step or seek asked for while
      another is on its way goes on from where that one lands (`Player::step`'s doc, unchanged).
      The packed seeds 1381, 588 and 1149 that "never landed" were the runner's: `Mixed::lands`
      took a frame up before the request landed for its landing. A request lands now only once
      the player has stopped seeking, and the player's test of a step made during a keyframe seek
      pins the rule.
    - **The start-wait flake (9, the preroll).** Two engine bugs, each with a test that failed
      first: a seek that decoded kept the `resume` an earlier request the cache answered had set,
      so the worker went on from an old run's end (`worker.rs`); and a frame the uploader missed in
      a view and uploaded again kept its second Ready slot, which a full ring's preroll needed
      (`upload.rs`'s `to_free` frees it). The mixed run gains a play pressed while a seek is on its
      way (one action in seven), the case both needed; 1,600 seeds on 4 players failed 2 of 4 runs
      before and 0 of 6 after.
    - **never_blocks' first-pass failures (13.5, the app's tests).** Not the app: under 12 busy
      loops on 4 CPUs lavapipe's rasterizer threads waited 94 to 196 ms to run in a step. Each timed
      window step is now its wall time less the longest any thread waited to run meanwhile, under
      the same 250 ms (D34's rule for playback's `never_blocks`, over every thread); all eight
      binaries pass beside 12 busy loops, and a planted 300 ms stall still fails.
    - **Still open from amendment 17's Open.** Everything but the three entries above. The lock
      suite's three older flakes stay as PROGRESS records them (the pacing test, the shrinking
      budget's resync, the pacing rule's frozen run): 4 failures in this slice's 120 suite runs,
      none of them a start wait.
    - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 19).
20. **What the follow-ups to odin's rows settled (2026-12-11; D86).** These override amendment
    12's rung 5 twin, amendment 13's H7, the H8 of PROGRESS's M3.11 note, 4.2's rung 7 row and
    the places below, which are not rewritten. D86 holds the detail; where it says otherwise, this
    item holds.
    - **Rung 7's rungs 4 and 5 against lavapipe (4.2's rung 7 row; amendment 12's "Rung 5 and its
      hardware twin"; H8; D32, D86).** `rung4_on_the_hardware_adapter` and
      `rung5_on_the_hardware_adapter` hold the hardware adapter's still to lavapipe's by D86's
      rule across driver families, `spherecut_render::compare::AcrossDrivers`, in place of D32's
      other-driver rule: PSNR at least 48 dB, SSIM at least 0.995, at most 0.1 % of the pixels
      with a channel past 4 LSB (counted at whole steps) and no channel past 12 LSB. Rung 5's
      view still holds within 1 LSB of its own adapter's still as before. Each test's control on
      the adapter, lens B turned 0.05° (rung 4 in yaw, rung 5 in pitch), must fail the rule
      beside the tune-dropped control, and the app's Tier 1 rung 5 test takes the same turned
      control on lavapipe (50.93 dB, 0.94 % past 4 LSB, the largest 12: it fails). Rung 2 on
      RADV, the goldens and the stored pictures keep D32's rule. On odin both hardware tests
      missed D32's rule by texture filtering in the seam's overlap (18 and 102 pixels past
      4 LSB), where rung 4's and rung 5's checkerboard edges cross it, and keep D86's bounds by
      at least 2.8 times on the share (rung 5; rung 4 by 65); odin owes the rerun under D86.
    - **H7 by pictures (amendment 13's "What Pat sees"; D59, D86).** H7 no longer holds the CLI's
      and agents' files of one project to be one file byte for byte. They are compared with
      agents' `compare` at 24 frames spread over the clip, given as `times` (frame
      ⌊(2i + 1)·n/48⌋ of n, `"Nf"`), and again at any a partial answer leaves out: the CLI's file
      `against_file` the agents' at least 40 dB at every time, equal bytes passing outright, and
      each file `against_project` above 40 dB at every time; SSIM recorded in both, not held
      (odin's two 360 files at 03916c5 read 41.63 dB of luma PSNR at worst, frame 961, with no
      SSIM measured; against the project clip 8 reads an SSIM of 0.96957 at frame 1). The
      export's rate cap (crf 18, `maxrate` 1.5 times the preset's bitrate, `bufsize` twice that;
      item 2's 24) stays.
      Why: libx264 under that cap with frame threads chooses rates by its threads' timing, so a
      360 file wherever the cap binds isn't the same file twice (odin: 60 to 118 of 150 frames
      between runs; the CLI's and agents' 385 of 966 frames at 49.2 dB on average), while decode
      and render repeat exactly. Amendment 13's "The three flat files are one file byte for byte"
      holds only while the cap doesn't bind, as it didn't for clip 8's flat files.
    - **What agents are told (D59's note of this date).** Against its project a render reads above
      40 dB at every time and an SSIM near 0.98, a little under it just after a keyframe on fine
      texture: clip 8's 360 at High read 41.26 dB and 0.96957 at frame 1 on lavapipe. Under about
      30 dB is the wrong frames. docs/agents.md and the skill's step 7 say so.
    - **Measured.** On lavapipe, the render crate's unit test holds D86's bounds to the pixel
      (20 of 20,000 past 4 LSB keep the rule and 21 fail, so it tells over from at), and fails on
      each arm alone; the export's arm test, on the small turning camera file's still, keeps
      1,166 of 1,166,400 pixels past 4 LSB with one at 12, fails one more pixel, a pixel at 13,
      every pixel 4 LSB up and every pixel 1 LSB by turns each on one arm, and fails lens B
      turned 1° or 0.05° in yaw. A lens turned 0.05° fails the rule on every axis of rung 4's
      still, rung 5's view and the arm test's still, and 0.02° in yaw or roll on rung 4's and
      rung 5's; 0.02° in pitch and every 0.01° keep it (D86's table). The app's rung 5 test
      takes 3.3 to 4.9 s with its new control, so it stays in the everyday run. The hardware
      tests are Tier 2 and wait for odin.
    - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 20).
21. **What M3.20 settled (2026-12-21; D76).** These override 18.3, 10.2, 10.4, 10.5, 13.5,
    19.2, 19.4, 22.1's M3.20 row and the places below, which are not rewritten. D76 holds the
    detail; where it says otherwise, this item holds. The slice was cut as amendment 9's
    hand-on and the design's departures (its 7.3) say.
    - **The texture (18.3, 10.2).** One `texture_2d_array`, layer 0 the nadir and 1 the
      zenith, `Rgba16Float`, premultiplied linear, its mips built on the CPU as box means
      rounded to f16, drawn at most 2048 a side, two patches of different sides drawn at the
      larger. 18.3's "RGBA8 sRGB" is the file's, not the texture's. Group 2 holds a 128-byte
      `CapsUniform` and the array; no fifth group (D66's Revisit answered no).
    - **The edge and the fill (18.3).** The edge lies inside α_cap: 1 inside α_cap − e, 0 from
      α_cap out, so a patch is never read past its inscribed disc. "A coarse LOD" is a fixed
      footprint, `FILL_FOOTPRINT_DEG` 2°, of the stitched picture (or the equirect) at the
      ring; `pack` clamps α_cap + ring to [0°, 180°]; a pole with no cap is "cap 0".
    - **Where the caps show (18.3, 10.4).** In the projection's debug mode 0 only (not Raw
      lenses or the Stitch pane's views); `fs_rig_strip` draws none. `StillRenderer::set_caps`
      draws them on every still, the CPU reference likewise. An equirect's caps by
      `fs_project_caps` with `SourceKind::EquirectCaps`; `fs_eac`'s are M3.18's, on the same
      functions.
    - **A missing or changed patch, by surface (18.3).** The window draws the pole uncapped
      under `CapPatch`; the export refuses before any frame on its own thread; agents refuse
      (`media_missing`, `media_changed`, the new code `bad_patch`); the CLI by its media rule:
      `media_offline` for a missing patch, the `media_changed` warning for a changed one,
      drawn as it is, `invalid_input` for one that won't load. No CLI code is added. An
      equirect's overview with caps is re-projected at identity; an uncapped one stays flat.
    - **The goldens (10.5, 19.2).** The rows `nadir_fill`, `nadir_patch` (with a turned case
      at `rotation_deg` 90 holding the sign) and `zenith_fill` are a row list of their own in
      `tests/goldens/caps/`, no stored PNG (10.5's PNG budget unchanged), every picture held
      by `pictures_fnv64`, reaching odin through `DFISH` (`every_row_list_runs_on_odin`).
      19.2's "on RADV under D32's other-driver rule" is NEW `caps::caps_on_radv`.
    - **Parity (22.1).** "Parity with a patch is an export" is held by two cells: a 360 cell in
      export's `parity` (heavy whole since D84) and a pair cell in rung 4's `stitched` (heavy
      since amendment 13).
    - **19.4's table gains M3.20's row.** Test: `caps::caps_on_radv`; P-SHADE's two caps-on
      cases. Gate: D32's other-driver rule (PSNR ≥ 48 dB, SSIM ≥ 0.995, at most 4 pixels past
      4 LSB, none past 8) with the mirrored control failing it; P-SHADE ≤ 0.8 and 2.0 ms with
      the step compiled in, the caps-on cases recorded. Tier and where: 2h, odin. Slice: M3.20.
      Pending odin.
    - **13.5's never_blocks sentence** gains "and the caps' PNG job, and a capped export from
      the window" (`tests/never_blocks_caps.rs`, a binary of its own, its export phase at
      1080 × 1080 looking down rather than a 3840 equirect: at 3840 the window's steps came
      within 11 ms of the 250 ms bound while either export ran).
    - **Amendment 9's hand-on settled.** A cap patch's path is made relative on save, resolved
      on load and refused by `validate` unless absolute and lexical, as a media's; an agent's
      `set_caps` reads it beneath the roots and the server fills its fingerprint.
    - **Handed on.** A window control for caps (no slice; 13.3 has no Caps row) and the lazy
      rig pipelines go to M3.21's review. M3.17's depends-on list doesn't name M3.20; the caps'
      rows ride in M3.17's pass if it runs after this merge.
    - **Measured** (lavapipe, 4 cores). The caps' rows 2.9 s alone (the module 3.34 to 3.52 s)
      against their 2 s share, and the capped 360 cell 17.8 s against its 1 s, in the heavy
      set; nothing cut. The end to end test 4.0 to 4.4 s alone; N1 5.61 to 5.83 s. On Pat's
      clip 8 a 35° fill and a 35° logo patch were drawn through `spherecut call` and `frame
      --project`; the camera's helmet reaches past 35°, so a cap hides its middle.
    - **Changed in place.** The header's paragraph on section 0 (the items run 1 to 21).
22. **What M3.19 settled without samples (2027-01-01; D75).** These override 18.2's last
    sentences and 22.1's M3.19 row, which are not rewritten.
    - **The one-stream tag.** Amendment 7's hand-on. A file shown flat for its tag has no
      project to edit, so "Treat as equirect" makes one (`Source::Equirect`, untitled) rather
      than a `set_source` step; the window then reads one picture by the project's source, not
      by its tag. The NotEquirect notice carries the button.
    - **DJI's export.** `detect` gives a file with DJI's metadata and one picture, `.LRF`
      apart, the layout its tag or 2:1 shape says, where it gave `Unknown`. The test's file is
      made here; take 12 of the DJI set still settles dji.md's Q6.
    - **Left.** The raw `.OSV` pair, all of it, for samples.
23. **What M3.17 settled before its hardware runs (2027-01-01).** These override 13.5's last
    Tier 2h sentence and 22.1's M3.17 row, which are not rewritten.
    - **The pending analysis.** No stale track is made: `--smoke-exposure` asks for the analysis
      (Auto) in the pass the run begins to play in, as the Stitch pane's button would. Beside the
      stitched run's gates and its dropped count, the analysis must have been pending from the
      run's start to its end, with at most one frame a lens decoded by then; a run that analysed
      nothing would otherwise pass.
    - **The teardown row.** `tier2_teardown` reads threads, devices and files around exports that
      decode on VA-API and Vulkan Video, encoded in libx264: on AMD no VA-API encoder opens (D81),
      so its teardown stays a known issue until a machine may run one.
    - **F056, F065.** A Tier 1 test that returns early says so through `testkit::not_run_here`,
      and hw-test lists it; it is not made to fail.
24. **What M3.21 settled (2027-01-01).** These answer what the slices handed to the closing review,
    and override the places they name, which are not rewritten.
    - **M3.12 gets a step.** Before it changes the X5's row, it lists the stitch profiles saved
      over the provisional one (a tune whose profile predates it), and its note tells Pat to save
      them again: the file doesn't say which geometry a tune was made over (D73).
    - **Kept as built.** Amendment 5's relaxed thresholds (D60); D32's and D86's bounds; the 360
      codec by surface, until Pat's first upload says more (D51, amendment 13); the rig's pipelines
      at the window's start, the capped equirect's beside them (D70); Free's uncapped correction
      (D50, amendment 13).
    - **Overridden.** Amendment 7's "VA-API's own wrong-output line stays": doctor says of each
      decoder's wrong pictures where they would show (D18). 5.4's serial number in `probe`'s
      summary: PLAN's A1 leaves it out unless it is asked for.
    - **The Caps control** comes after M3, in the Inspector (D76); 13.3's Stitch pane gets none.
    - **FFmpeg 9.** Both differences amendment 7 names are settled in the code with a test each
      (M3.5). `compat --test` no longer stops at the first failing suite, and Tier 1 runs on the
      9.0.2 prefix before M3 closes (PROGRESS's Known issues has what it showed).
    - **M3 closes as "done pending samples":** the X5's geometry waits for takes 14 and 15
      (M3.12), GoPro's pair and raw DJI for files of theirs (M3.18, M3.19).
25. **What M3.17's run on odin settled (2027-01-01).** It overrides the places it names.
    - **The full hw-test ran at ae6b5b2e:** 88 passed, 3 failed, 12 skipped of 103. 19.5's table has
      the targets it met. Two of the failures are the rows of takes 18 and 19, unwritten until the
      takes come (M4); the third was `tier2_teardown`'s own control, which is next.
    - **The teardown row's control (amendment 23).** It took a held hardware decoder's `/dev/dri`
      files for the sign that it is held. Vulkan Video holds none that the process didn't have
      (six files of other kinds), so the control compares all of the process's open files with a
      held software job's, and the `/dev/dri` ones are printed. Nothing had leaked. It passed
      there at 81fa541b.
    - **The anisotropic filter's control (M3.21's row)** is the isotropic picture drawn twice, and
      not lavapipe's two filters, which newer builds of it tell apart.
    - **Left for samples:** take 16's 5.7K30 rows, and M1's row on its Studio export (clip 12).
      huginn's rows gate nothing (D82).

## 1. Summary

M3 makes Pat's Insta360 X5 files usable without Insta360 Studio, then the GoPro MAX's EAC pair,
DJI's Osmo 360 (raw, or a written finding with its stitched export), and nadir and zenith caps.

What Pat does in the GUI:

1. Opens `VID_…_00_NNN.insv`. The app reads the trailer, builds the lens pair from the camera's
   own calibration, plays both lens tracks frame-locked, and stitches them in the projection
   pass. The raw lenses stay one toggle away (View ▸ Raw lenses).
2. Reframes, keys and exports exactly as in M2. The export reads the master, never the proxy.
3. Opens the Stitch pane when a seam shows. It shows the lens geometry with its status
   (provisional, measured, fitted or Pat's own) and where that came from. Pat tunes each lens (yaw,
   pitch, roll, centre, radius, field of view), the seam width and the stitch distance in metres,
   drags across the seam with Alt held to align it, and presses **Measure seam** to get a number
   (the misregistration in pixels and which term dominates) instead of judging by eye.
4. Saves the tune as a profile for this camera's serial; later clips from the camera open with it.
5. Plays the camera's `.lrv` as a proxy when 8K is too heavy, and gets lenses whose exposure and
   white balance match, in the preview and the export alike.

Headless, `spherecut probe` names the camera, its lenses and calibration, `spherecut frame
file.insv` renders a stitched still with no project, and `spherecut render` exports a project that
holds raw media. Agents get the same through `probe`, `project`, `edit` (`set_source`,
`set_stitch`, `set_caps`), `look` (`mode: "seam"`, with the seam's numbers) and `check`.

How the plan is built:

- **Geometry is data until it is measured.** Seven things about how the X5's calibration maps to
  its video are not known (3.2): which track is which calibration block, the focal scale from
  canvas to video, the Euler composition, the sign of the lens offset, V3 or V6, what V6's last
  eight terms mean, and which lens faces the screen side. Each is a field of `sphere::rig::Geometry`
  with a status and its evidence, folded by the CPU into one uniform, so settling one changes a
  table entry, never the shader, the goldens or the schema.
- **One instrument measures every seam.** The seam signature (section 8) splits the
  misregistration across the overlap into terms tied to parameters. Tier 1 proves that each
  planted error lands on its own term before any real footage is used. The same code scores the
  conventions on Pat's takes, under rules written before they arrive, and gives Pat and agents a
  number in the app and in `look`.
- **One round trip, grown rung by rung** (4.2). Each slice that adds a path (the GPU, the file, the
  export, the app, the proxy) adds a rung that must pass the rung below's checks on the same scene,
  rig and thresholds. Every check has a control that must fail.
- **Risks first, then pictures early.** The first slices measure what could invalidate a design:
  the tracks' timing tables (M3.0) and pair decode in the export (M3.1, on odin; huginn's numbers
  join whenever its answer comes). Stitched stills of Pat's clip 8 come with M3.6, under the
  geometry it fits on clips 8 to 10. Clip 8 plays stitched at M3.10 and exports at M3.11, the
  end-to-end point, with a note to Pat; neither is shown to Pat before M3.6's geometry is in.
  Takes 14 and 15 settle the geometry whenever they arrive (M3.12). Nothing else waits for them:
  without them M3 closes as "done pending samples".

## 2. What M3 builds on

- **sphere**: D33's axes (+X right, +Y up, −Z forward; `world = q · view`), `Ypr`, `grab`
  (`solve_free`); Kannala–Brandt fisheyes with a Newton inverse (`fisheye.rs:15-40`; a lens looks
  down its own −Z with +y up); EAC faces (`cube.rs:1-99`).
- **render**: `fs_project` (`project.wgsl:174-209`; it reads the source at 183-190,
  194-198, 203-205 and 207) and
  `fs_flat`, chosen by `Pass` (`project.rs:216-223, 515-519`); explicit layouts of three groups
  (view, source, sampler; `project.rs:527`); `LinearTarget` owns the view uniform and its group
  (303-386); four sampler bind groups (452); `draw` (651-685); `StillRenderer`'s one `slot`
  (`still.rs:179, 326-330, 465`); the CPU reference (`reference.rs:59, 203-216, 278-296,
  322-364`); whole-image `compare`; D32's 24 goldens. D31's stereo crop keeps the top-left part
  only, and nothing takes an origin: `Placement::shown` (`color.rs:96-101`) sizes it for the copy
  path (`Uploader::upload_placed`, `upload.rs:168-235`, rows read from each plane's first byte), for
  path B (`upload::shown_regions`, `upload.rs:639-652`, whose regions the Copier copies with no image
  offset, `vkshare.rs:795-809`) and for the CPU reference (`reference.rs:231-234`).
- **media**: one `AVFormatContext` per decoder with the other streams discarded, so two opens read
  nothing twice (`decode.rs:470-495`); `stts`, `ctts` and `elst` (`mp4.rs:960-1330`); Insta360
  detection (`detect.rs:182-200`); a one-track `Mp4Writer` (`encode.rs:544-569`); VA-API and
  Vulkan decode; zero-copy paths A (DMA-BUF) and B (shared device, the default where the device
  can be shared, D25). media depends on core only today.
- **playback**: a worker per stream (`player.rs:713`); per-stream `pick` (1344-1360) and its
  show-as-it-arrives branch (1092-1101); catch-up per worker (`worker.rs:716-743`); `check_end` on
  stream 0 (1477-1483); `DEFAULT_SLOTS = 4`, `MAX_SLOTS = 6` (`slots.rs:55-56`).
- **core**: `Media` with one `stream` and `deny_unknown_fields` (`project/mod.rs:128-170`);
  `SCHEMA = 1` (`file.rs:40`); `from_json` checks the schema on a `Value`, then parses the text
  again so errors carry a line and column (158-176); 21 `OPS` with an example each
  (`edit.rs:257`); server-side `add_media`
  (`agent/src/ops/edit.rs:271-285`); `Gesture` (`history.rs:222-245`); `TempFile`.
- **export**: one decoder with `HwOutput::Download`, VA-API first (D52; `pipeline.rs:129-160,
  398-420`), one held frame (63-66), one source (1042), `placement` (758-798); D56's own device,
  paused while the viewer plays.
- **app, agent, cli, synth, xtask**: `Pane`/`SIDE` (`app.rs:37-60`), `number()`
  (`inspector.rs:103-163`), `DrawKey` (`viewer.rs:35-40`), the raw view (`app.rs:645-656`); D57's
  and D58's tools; `agent::still`; Insta360 name grouping (`ops/clips.rs:232-260`); synth's scenes
  as functions of direction, `render_view_ideal` (`synth/src/lib.rs:300`); media's
  `encode::mux_video_streams` (`encode.rs:1311`); `SyntheticBackend`,
  `ManualClock`; Tier 2 gates that skip, never pass; one-track perf clips. synth and sphere build
  at opt-level 3 in dev, render and testkit at 2, the rest at 0 (`Cargo.toml:97-114`).
- **Hardware so far.** odin, per lens at the X5's 8K30: Vulkan Video copied 78 fps, path B 81,
  VA-API copied 20 to 43 over
  three runs, unstable (perf.md, slice 5b and the seventh run). The projection pass from 5.7K equirect: 0.20 ms at 1080p,
  0.74 ms at 4K (`hw-reports/odin-0d491ae.md:504-506`). The 4K30 export from 5.7K equirect: 32.5
  fps in H.264 and 44.4 in HEVC, held up by VA-API decode at 22 to 30 ms a frame
  (`hw-reports/odin-6993987-m25.md:145-156`). huginn, VA-API copied, both tracks of a sample:
  2×2880² at 59.94 at 1.61× to 1.95× real time, 2×3840² at 29.97 at 1.10× to 2.40× (perf.md at
  4cd8a0f, unstable; `hw-reports/huginn-tier2-samples.log`). huginn has no Vulkan Video HEVC, and
  no engine or export run on lens pairs.
- **Samples**: the 14 X5 files (7 masters, 7 LRVs, 2.5 GB) are on odin and in the cloud at
  `/home/claude/spherecut-samples/insta360-x5/` [amendment 17: on the cloud box of 2026-12-04, `/home/user/spherecut-samples/insta360-x5/`], so tests that need only the samples and the CPU
  run where the agents work.

## 3. The X5 file: what is known, what is not

### 3.1 Known [F]

- **Tracks.** Two square HEVC tracks, 3840² at 8K, 2880² at 5.7K, 1920² at 4K120, 8-bit full range,
  BT.709, chroma left, no B-frames, closed GOPs with an IDR every 60 frames at 8K30, 50 at 8K25 and
  120 at 5.7K60 and 4K120, where every other frame is a non-reference TSA_N. Equal frame counts; the rate is constant within 42 ppm.
- **Trailer.** A version 3 `inst` box (so `mp4.rs:348`'s "before X5 firmware 1.7" is wrong). The
  index is record 0 at EOF−388 with 31 slots, each matching its record's 6-byte footer; records sit
  on 128 KiB boundaries. Present: 1 (protobuf metadata), 2 (a 1280×640 NV12 thumbnail, absent from
  the 4K120 file), 3 (IMU, 20 B a sample), 4 (exposure, `{u64 µs, f64 s}` a frame), 9, 10, 11, 22,
  28, 29. Absent: 5, 6, 7, 12. Records 22 and 28 differ in every take (correcting
  insta360.md:55-56).
- **Calibration is per unit.** V1, V2, V3 and V6 are byte-identical in every master, LRV and mode.
  Field 27 = 5376, 5376, 5312, 5312. Field 136 = 4 marks V6 as the one in use. V3 is Mei with
  ξ = 2 plus k1 k2 k3 p1 p2; V6's d0–d4 are radial and agree with V3 within 1.1 px over θ = 60° to
  100°. V6 moves lens 0's cx by +11.9 canvas px and its pitch from +0.211° to −0.271°, and lens 1's
  tx from −4.46 mm to +0.64 mm. tz is −31.5 mm. The model folds at θ = 120.1°; V1's radius is the
  image height at 100°, which matches field 145's 200° field.
- **Halves and order.** The LRV's left half is track 1 and its right half track 0 (correlation
  0.985 to 0.995, against 0.41 to 0.50); record 22 uses the same order; lens 0's block is the
  canvas's left. Upright video stores a roll of about 90°.
- **No per-lens exposure or white balance** anywhere decoded: record 4 is global (no ISO, no gain),
  record 12 is absent, record 28 is a global tone curve.
- **LRV.** One H.264 1664×832 track; each half is its master track scaled by 1.000 (shift
  ≤ 0.5 px); every record but the metadata is byte-identical to the master's. 25 fps for a 25 fps
  master, else 29.97; the master's frame count at 25 and 29.97, half at 59.94, ⌈¼⌉ at 119.88.

### 3.2 What is not known, what it costs, what settles it

| # | Unknown | Cost if wrong [C] | Settled by | Meanwhile, and why |
|---|---|---|---|---|
| U1 | Q2a: which track is the screen-side lens | the default view faces the wrong way; the pane's front and back names swap | take 15's luma rule (8.6) | track 0's axis at yaw 0, lenses named A and B |
| U2 | Q2b: which calibration block goes with which track (the binding) | a relative tilt of up to 2.3° [amendment 5: 3.25° on Pat's V6, about 3.7° in Tier 1's rig] across the seam (44 px at 3840²; at most 1.1°, 20 px, when the roll turns about the lens axis), plus 0.4° to 0.6° along it from the swapped centres (13 to 19 px) [C] | the joint stage-G search (8.4) on clips 8 and 10, then take 14 | `Reversed` (block 0 reads track 1): block 0 is the canvas's left, the LRV's left half is track 1, record 22 agrees [F] |
| U3 | Q4: the focal scale from canvas to video (A or B: side/5312; C: side/5376), and any per-unit scale | 1.2 %: 2.18° across the seam, 41 px at 3840² | take 14's scale fit | C: the format reader's seam test leaned C but does not count; GyroView uses C, orbis A [rep] |
| U4 | Q6: the Euler composition, its quarter-turn roll offset, the axis of the 180° turn | 0.3° to 0.6° per lens (6 to 11 px), across the seam, or a lens upside down; a wrong twin turns the whole picture a quarter or half turn about the forward axis, which the seam cannot see and the up-and-down rule catches (6.2) | stage G and J (8.4): the gross class and the relative roll on clips 8 and 10, the tilt (the fine class) on take 14; among twins, the up-and-down rule (8.6) | the class stage G picks on clips 8 and 10 (M3.6); a placeholder before |
| U5 | the sign of tz [amendment 7: a translation convention, M3.6; F021] | 2.4° across at 1.5 m; nothing at infinity | clip 8, once Q4 is settled (8.6) | `AsStored`: lens 1 sits behind lens 0 on lens 0's axis, the physical layout |
| U6 | Q5: what V6's d5 to d12 mean | 12 to 33 px per lens at 3840², mostly along the seam, with the stored centres held; the readings lie 20 to 36 px apart (8.2) [C] | clips 8 and 10 on the along-seam terms (M3.6), then take 14 | `RadialOnly` (d0–d4) until M3.6, then the reading clips 8 and 10 rank best |
| U7 | V3 or V6 | lens 0: 11 to 17 px from its intrinsics (cx +11.9 canvas px) plus 0.48° of pitch; lens 1: 8 to 13 px plus 0.29° of pitch [C] | take 14, centres held at the stored values | V6: field 136 = 4 [F] |
| U8 | whether the tracks' timing tables are equal (first pts, `elst`, `stts`, `stss`, `ctts`) | the lock design is wrong | P-TRK (M3.0) | none needed |
| U9 | pair decode throughput in the export and on huginn | the 4K30 export or huginn's 5.7K30 target missed | P-DEC (M3.1) | odin's playback numbers |
| U10 | what the lock costs in slots and drops | a torn seam, or drops | P-LOCK (M3.8) | the raw view |
| U11 | the exposure and white-balance mismatch between the lenses | flicker, or a step at the seam | P-GAIN (M3.6, M3.15) | matching off |
| U12 | the stitch shader's cost | the UI misses refresh | P-SHADE (M3.7) | none needed |
| U13 | reading D: field 27's window offset (fields 5 and 6; 0, 0 on the X5) taken literally, focal f · s/dst and centre (c_local − offset) · s/dst [amendment 7] | every stored centre 23.1 to 23.4 px at 3840² (about 32.5 canvas px) from A, B and C, alike on both lenses: about 1.2° of apparent relative tilt [C] | M3.6: the image circle's centre, fitted to the black corner arcs in frame 0 of clip 8 or 10 for both lenses, against A, B, C and D's principal points (D's sits 23 px from the others at 3840²) | A, B and C; D is in neither sphere's nor synth's canvas maps. Under D the stored centres would sit +24 to +57 canvas px from the 5312 window's centre, against −8 to +25 from the 5376 square's, and GyroView, the one source that names fields 5 and 6, uses C (insta360.md 4.4). A map D, and the offset in `Calibration` and in `CalibSnapshot` (whose `window` holds the size, not the offset), wait on M3.6's result |
| U14 | V3's tangential pair order, p1 p2 against p2 p1 [amendment 7] | under C at 3840², at 90°: 6.35 px on lens 0 and 10.2 px on lens 1, mostly across the seam, where stage J's free rotation takes it up, but 2.12 and 3.40 px along it, above the 0.3 px by which 8.6 decides V3 or V6 [C] | take 14 (M3.12): if V3 scores within a few pixels of V6, the comparison scores both orders, through a two-value V3 pair order like V6's (D63's note) | p1 p2, as Gyroflow's `insta360.rs` and video-types' `BrownV3` (one author) and OpenCV's omnidir model read it; `Canonical::v3` fixes it, and only V6 has a pair order |
| U15 | whether the stored cx and cy count from pixel corners (as read) or from pixel centres (as OpenCV counts) [amendment 7] | 0.5 canvas px per axis (0.36 px at 3840², 0.07 px at 768²), alike on both lenses: about 0.019° of relative tilt about each axis, under stage J's 0.05° [C] | not by the seam fit, which reads it as tilt (amendment 4's "M3.6's fit can test" doesn't hold); U13's circle check only if it reaches a third of a pixel | corners, accepted below the fit's floor |
| U16 | which way the X5 reads out its rolling shutter [amendment 7] | only `fit-matrix`'s late-lens truth reads it | no document says | synth reads out down the track's rows (`RigTruth.readout_s`, `exposed_at`) |

Tier 1 proves that each enum value is implemented as documented and differs from the others.
Only Pat's footage says which value is true; no synthetic test is evidence for a convention.

### 3.3 What a scene can settle

The X5's lenses sit back to back on one axis, 31.5 mm apart, with 0.6 mm sideways. The epipolar
curves are great circles through the axis, so parallax moves a seam point **across** the seam
(along θ) only, by b·q_scene: 1.80° at 1 m, 1.20° at 1.5 m, 0.18° at 10 m. A focal-scale error
(U3) also moves points across the seam uniformly, and a relative tilt or a yaw/pitch composition
error (U4) moves them across in a cos φ pattern. On a near scene, both are confounded with depth: a free q per 15° sector absorbs 93 % of a 0.3° tilt
and leaves 0.015°, 0.3 px at 3840² [C]. A relative roll, the difference of the two centres, the
binding's swapped centres (U2) and most of what V6's d5 to d12 do (U6) move points **along** the
seam, which parallax never does. The binding's rotation part is a tilt, across; a lens late under a
turn is a rigid relative rotation, across or along as the turn's axis lies (3.4). So:

- **Clip 8** (a wall at about 1.5 m, something at 3 to 5 m) can rank the binding (through its
  centres), the V6 reading and the gross class (the turn axis, the roll offset and the Euler class
  to within about 2°, up to 6.2's twins), and measure the relative roll and the other along-seam
  terms. It cannot separate focal scale or a tilt from parallax, so the fine Euler class (the tilt)
  waits for take 14. That is why the format reader's seam test on it "does not count".
- **Clip 10** (tripod, the camera turned by hand) puts different scenes and depths behind the
  seams, so a class that wins on clip 8 must also win there, on its frames at rest after a turn (the
  cross-scene condition of 8.4; on moving frames, a lens late by part of a frame is a rigid
  relative rotation).
- **Take 14** (everything beyond 10 m but the ground under the tripod, which 8.4 models as a plane
  at Pat's tripod height) fixes q, so the across-seam terms measure scale and tilt directly; its
  second heading (question 1) is the second scene for the fine class, and its noise floor sets the real-footage gates.
- **The seam cannot see a rotation common to both lenses**, so up and forward come from outside
  checks (8.8), and which lens faces forward is a choice (question 3). For the same reason it
  cannot tell twins apart: Euler conventions, turn axes and roll offsets that predict the same
  relative rotation differ by a common quarter turn about the forward axis (6.2), and the
  up-and-down rule (8.6) picks among them.

### 3.4 The error budget [C]

From Pat's V3 lens 0 (ξ = 2, fx 4284.62 canvas px, k1 0.186, k2 2.050, k3 −3.244) at θ = 90°:
r(90°) = 2408 canvas px, 1720 px at 3840²; dr/dθ = 26.6 canvas px per degree. So **across** the
seam: 19.0 px/° at 3840², 14.3 at 2880², 3.81 at 768², 4.1 at the LRV's 832. **Along** the seam,
a degree of azimuth is r(90°)·π/180: 30.0 px/° at 3840², 6.0 at 768². The attribution test
(8.3) holds this arithmetic to the images.

| Planted difference | Term (8.2) | Size | At 3840² | At 768² (Tier 1) |
|---|---|---|---|---|
| Q4: C against A (5376/5312, 1.2 %) | a0 | 1.09° per lens, 2.18° across | 41 px | 8.3 px |
| V3 against V6, lens 0 (cx +11.9 canvas px, pitch −0.48°, fx −0.17 %) | a1/b1, c1/d1, a0 | 11 to 17 px from the intrinsics, plus 0.48°; a0 0.15° | 11 to 17 px plus 9 px | 2.2 to 3.4 px plus 1.8 px |
| V3 against V6, lens 1 (centre, focal and distortion; pitch −0.29°) | a1/b1, c1/d1 | 8 to 13 px from the intrinsics, plus 0.29° | 8 to 13 px plus 5.5 px | 1.6 to 2.6 px plus 1.1 px |
| V6 reading: {D6D5 with extension, D9 Interleaved}, {D5D6 with extension, D9 ByAxis} or {D5D6, D7 ByAxis} (6.1) against `RadialOnly`, centres held | c1/d1 mostly, a1/b1 | 12 to 33 px per lens; the readings 20 to 36 px apart | 12 to 33 px, 12 to 32 px of it along | 2.4 to 6.6 px |
| Binding reversed, or the tracks swapped (Pat's V6 angles and centres) | a1/b1 (a tilt of twice the lenses' angle difference along the turn axis), c1/d1 (the swapped centres) | tilt up to 2.3° [amendment 5: 3.25° on Pat's V6, about 3.7° in Tier 1's rig], at most 1.1° with the roll about the lens axis; 0.4° to 0.6° along | up to 44 px across; 13 to 19 px along | up to 9 px across in Tier 1's rig (none where its convention makes the swap a common rotation), plus its centres' difference along |
| Relative roll 0.5° | c0 | 0.5° | 15 px | 3.0 px |
| Relative tilt 0.5° (about an axis in the seam plane) | a1/b1 | 0.5° | 9.5 px | 1.9 px |
| cx + 2 px on lens 1 (at 768²) | a1/b1 and c1/d1 | 0.52° across, 0.33° along | n/a | 2 px |
| Stitch distance ∞ against 1.5 m (b = 31.5 mm) | a0 | 1.20° | 23 px | 4.6 px |
| The same at 10 m (take 14's nearest) | a0 | 0.18° | 3.4 px | n/a |
| tz sign flipped, scene at 1.5 m | a0 | ±1.2°, so 2.4° apart | 46 px | 9.2 px |
| Euler class wrong, with yaw and pitch ≈ 0.3° | a1/b1 phase | about 0.3° to 0.6° | 6 to 11 px | 1.2 to 2.3 px |
| Lens 1 one frame late, turning 10°/s | a1/b1 under a pan or tilt (a turn about an axis in the seam plane), c0 under a turn about the lens axis: a rigid relative rotation ωΔt | 0.33° | 6.3 px across, 10 px along | 1.3 px, 2.0 px |

So Q4, the binding and the V6 reading are very visible on a far scene, and the reading and the
binding's centres are visible along the seam on a near one. The Euler class is visible at the 6 px
level. Its tilt part lies across the seam, where a near scene's depth hides it (3.3). In 77 % of the pairs of kept candidates 0.05° to 2.5° apart, part of the difference is a relative roll along the seam (median 0.45°, 14 px), which clips 8 and 10 can measure [C]. The tilt needs take 14 and a
real-footage floor near 1 px at 3840², which take 14 measures.

## 4. How M3 is verified

### 4.1 The rules

Each slice's reviewer checks these before reading the code.

1. **Every check has a control that must fail**, run on every run. D32's rule ("a control that
   stops failing fails the test", `goldens.rs:30-31`) becomes `testkit::control::must_fail(name,
   result)`, used by every M3 suite, not only the goldens.
2. **Independent instruments.** synth's lens model (pixel → direction) shares no code with
   sphere's (direction → pixel), which the WGSL mirrors. Nor do the extrinsics: synth composes each
   lens's model in slot pixels, `to_rig` and centre from its own `Planted` (its own enums for the
   binding, canvas map, Euler convention and roll offset, turn axis, upright, tz sign and V6
   reading) with its own code, written from 6.2's text, and converts to sphere's types only at a
   test's boundary (7.1). The CPU reference measures the shader.
   The seam estimator samples through the CPU reference, never through the WGSL under test.
   synth prints the calibration strings with its own printer; camera parses them.
3. **Floors before gates.** A Tier 2 number on Pat's footage is reported with the instrument's
   noise floor on the same take. A row is *recorded* until its question is settled, then *gated*
   from the floor with at least a 3σ margin; the switch is a reviewed change.
4. **Failing first.** Every bug fix comes with a test that the slice note shows failing on main.
5. **Cheap Tier 1.** Each new suite has a wall-time budget (section 19.6) and prints its time;
   the slice note records how much `cargo xtask check` grew. Synthetic media live in temporary
   directories, at most 50 MB at once.
6. **The push rule**: `cargo xtask check --merge` [amendment 13], compat builds against FFmpeg 8.1.3
   and 9.0.2, and the property tests through `cargo xtask props`, at `PROPTEST_CASES=100000`, over
   the crates the diff touches and the crates that link them [amendment 11]. From M3.6 on, a slice
   that touches `render::seam`, `sphere::rig` or `synth::lens` also runs the whole `cargo xtask
   fit-matrix --dev` (8.5; about 20 minutes on 4 cores) after its last change there, and `cargo
   xtask fit-matrix --dev --only push` (about 2.5 minutes) before each push after [amendment 11].
7. **Provenance.** The review lists every outside source the diff used. Nothing may come from the
   Insta360 Media SDK or Studio, telemetry-parser's `rig.rs` (its Insta360 and its DJI one),
   `rig_body_masks.rs`, `rig_mask_coefficients.rs`, `rig_mask_data.rs` or its V2 θ_max table,
   video-types' statements of vendor internals (its `RadtanDistortPro` name and reading of V6,
   Insta360's 98° mask and its 6° blend ending at 93°, DJI's 0.038 blend; video-types 0.1.2
   `src/geometry.rs:1267, 1451-1452, 1622-1630`), rgryta/insta360-stitch, insv-stitch,
   insta360-rs or insta360-autostitcher (understand-research.md §6), or DJI's stitcher constants
   (`seam_overlap_ratio`, the lens-protector curve, mask polygons, the default `far_11` slot;
   dji.md §3.2 and §11.2).
8. **The slice note** lists each new control and each measured number with its floor and machine.

### 4.2 The round-trip ladder

One scene, one rig and one set of thresholds, climbed rung by rung. Each rung is compared with the
rung below and with the analytic ideal (`synth::render_view_ideal`).

| Rung | Path | First in | Compared with | Rule |
|---|---|---|---|---|
| 0 | synth inverse ∘ sphere forward, on points | M3.3 | identity | ≤ 1e-6 px, ≤ 1e-7 rad |
| 1 | synth lens images → CPU reference `render_rig` | M3.4 | the ideal, masked | the thresholds below |
| 2 | the same planes → GPU `StillRenderer` (lavapipe) | M3.7 | rung 1 | D32's reference rule (blessed − 3 dB, never below 36 dB; no channel 0.1 off) |
| 3 | lossless synthetic `.insv` → probe → camera → `Still::open_pair` → CPU reference, then GPU | M3.5, M3.7 | rungs 1 and 2 | identical bytes: the decode is lossless, so the planes hash equal |
| 4 | 11.5's fixture (that file with a tune that isn't the default) → export (libx264, libx265, high; flat on a side seam, and 360) → decode | M3.11 | `render_still` of the test's own `Rig` (11.5) | M2's floors (40 dB luma, SSIM 0.98); the tune dropped must miss |
| 5 | 11.5's fixture → the app's viewer (kittest, lavapipe) → readback | M3.10 | rung 2, with the test's own `Rig` | ≤ 1 LSB; the viewer's `Rig` built with `Tune::default()` must miss |
| 6 | a synthetic packed `.lrv` → the app's viewer with proxies on (the slot ring and `pick_pair`; kittest, lavapipe) → readback | M3.14 | rung 2, downscaled [amendment 17: the still renderer's picture of the master's own lenses at the same view and size] | its blessed floor [amendment 17: 35.0 dB and 0.971] |
| 7 | rungs 2, 4 and 5 on RADV, VA-API and zero copy | M3.7, M3.10, M3.11, M3.17 (odin) | the same rungs on lavapipe and software | D32's other-driver rule; M2's Tier 2 floors |
| 8 | Pat's footage | M3.6, M3.12 | the seam signature and its floor | section 8.6 |

**The scene** is `Grid` plus a new `SeamLines` (tilted great circles across both seams, a 1°
checker within ±15° of the seam, a luminance ramp for exposure), with `HighFrequency` for the LOD
rows, a frame code on both hemispheres [amendment 8: not built; F026 instead], and a radius that is
finite (R) or ∞. **The rig** is X5-like at 768² per lens over 200°: V3 Mei with ξ = 2 and the format
notes' Brown coefficients, rolls of 90.5° and 89.3°, yaw and pitch of a few tenths of a degree per
lens, principal points 2 to 3 px off centre, tz = −32 mm. A second rig uses equidistant lenses with
KB distortion (PROMPT's model, and the no-calibration fallback), which proves the source path is not
Mei-only.
**Outputs**: a 512×256 equirect and 90° rectilinear views at 256² on each seam and each pole. The
rung-3 file is the same rig at 2×768², 8 frames, libx265 `lossless=1`.

**Thresholds** (understand-tests.md §2), masked and weighted by cos(latitude): more than 12° from
the seam, PSNR ≥ the blessed value − 1 dB and SSIM ≥ blessed − 0.005 against the ideal, and PSNR at least 3 dB above the
common-mode control's (D32's form: a slip common to both lenses passes every seam check, 3.3, so
only this comparison can see it, even one present at the first bless; a 0.5° turn costs about
6 dB on lines across it in a 1-D model [C]); each lens
alone over its own coverage, the same; in the band, on the 256² seam views where both weights are non-zero, PSNR
against the ideal at most 1 dB below the better of the two lenses alone (DEBUG 4, 5) over the same
pixels (a penalty against the pixels outside the band measures the scene, not the blend: with no
seam at all, a 1° checker at the equirect's 0.70°/px scores about 16 dB below thin grid lines [C];
one against the weighted mean of the two lenses' own errors can never exceed 0 dB, since a weighted
mean's squared error is never above the mean of the squared errors), no channel more than 0.1 off the CPU reference, a misregistration between
the two lenses' strips of at most 0.1 px rms; with lens 1 at +0.5 EV and +5 % red, a step across
the seam under 1 LSB once matched.

**Controls**, each failing on every run: lens 1 yawed 0.5°; lens 1 turned 0.13° about +Y (0.5 px
across the side seams: the band check's control, about 3.6 dB in a 1-D model [C]); f × 1.012 (C
read as A, which proves Q4 measurable); cx + 2 px; equidistant applied to Mei data; the wrong V6
reading; the tracks swapped (no NCC collapse: a tilt of twice the lenses' angle difference along
the turn axis plus their centres' difference along the seam, 3.4); the turn left out; q = 0
against R = 1.5 m; lens 1 a frame late while the rig pans at 10°/s about +Y (a rigid 0.33° turn
about +Y, so it lands on a1); gains off; both lenses turned 0.5° about +Y, the common-mode control,
which passes every seam check (misregistration ≤ 0.1 px, every term under 0.03°) and must fail
the comparison with the ideal. The geometric ones are also attributed to their term (8.3). Feather
0 and mask margin 0 are not rung-1 controls: on matched lenses a hard switch makes no step, and
with h = 5° a lens's weight is 0 beyond 95°, which mip bleed reaches only at λ ≥ 4 [C]. They are
the controls of `dfish_feather` and `dfish_mask_margin` (10.5), on views where they can fail.

### 4.3 Prototypes, with their rules written now

Each prototype is a slice or a unit of one, merges with tests like any slice, and leaves code that
later slices use. Its report records the numbers and which branch fired.

| Prototype | Slice | Measures | Pass | Redirect | Kill |
|---|---|---|---|---|---|
| P-TRK | M3.0, M3.6 | the timing tables of all 14 files; the LRV's start; the lens offset from the pixels | lock by clip time | a per-track offset; an exact seek after differing keyframe landings | redesign the pairing before M3.8 |
| P-DEC | M3.1 | the export's pair decode per path and machine, and its RSS | section 12 as written | Vulkan Video download, then a GPU-resident export decode (M3.11b) | the target goes to Pat |
| P-GEO | M3.6, M3.12 | the fit of section 8 on clips 8 to 10, then takes 14 and 15 | the X5 entry settled | an own calibration (8.7) | M3.12 stops for a design note; real-seam gates wait |
| P-LOCK | M3.8 | unpaired presents and drops, locked against unlocked | the lock as designed | 8 slots for a pair | a design note on the upload schedule before M3.10 |
| P-GAIN | M3.6, M3.15 | the gain between the lenses in the band, per take | matching off by default | Auto by default | none |
| P-SHADE | M3.7 | the projection pass's GPU time on odin | as designed | an analytic Jacobian for LOD, then a cheaper mask | none |

**P-TRK.** `media::mp4::track_timing(file, track) -> TrackTiming {timescale, count, first_pts,
edit, stts, ctts_hash, stss}` (`stts` as its runs and `stss` as sample numbers, a few entries on the
X5, so section 9 can compare them over the common prefix), with a new `stss` reader; the lock
reads it through `MediaBackend::track_timing` (9); the Tier 2c test
`samples_x5_tracks_equal` runs it on the 7 masters and 7 LRVs. *Pass:* both tracks of every
master agree on every field, and section 9 pairs by clip time. *R1, a constant offset* in the
first pts or `elst`: the offset is passed as `LockSpec.offset` (9), checked at open, removed before the lock compares
times, and kept in the X5's `Known` entry. *R2, the `stss` tables differ:* a pair's keyframe seek
is followed by an exact seek to the later landing, and the seek gate is re-measured. *Kill, the
`stts` tables differ over the common prefix* (frames that don't line up by time): M3.8 waits for
a design note on nearest-pts pairing. Counts that differ only at the end don't kill: the pair
ends at the shorter lens (9). *LRV:* passes if
its clip time 0 is within one master frame of the master's; otherwise the offset goes into the
proxy's time map (15) [amendment 17: offset 0 on every pair, by pixels]. *Pixels (M3.6):* `samples_lens_offset_is_zero`: on clips 9 and 10, the
seam rms with lens 1 shifted by k ∈ [−2, 2] frames is lowest at k = 0 by 5σ, where the margin is the mean, over disjoint 1 s windows of the same clip in which lens 0 turns by
more than 0.1° a frame (measured as in 8.4), of each window's seam rms at the shifted k less its rms
at k = 0, and σ is that mean's standard error: a window's own difference cancels what lies behind
the seam, and at rest a whole-frame shift changes nothing; otherwise the lock gains an offset,
as R1 [amendment 11: the test passes where no k ≠ 0 beats k = 0 by 5σ over two or more windows,
recording "not decided at 5 σ", as on clips 9 and 10, and fails where one does or where fewer
than two windows qualify; an offset found later waits for a design note on a per-lens origin
shift, never the lock's offset]. A whole-frame sweep cannot see a sub-frame offset, so the test
also regresses the per-frame a1, b1 and c0 on lens 0's own turn between frames (8.4): the slope is
the offset in frames, recorded with its standard error.

**P-DEC.** Two-track perf clips (2×3840² at 29.97, 2×2880² at 29.97 and 59.94; MP4, coded like
the X5, 7.2) and `bench_export_pair_decode`: two `HwOutput::Download` decoders as the
export runs them, serial and one thread per lens, on VA-API, Vulkan Video and software, over the
8K30, 8K25, 5.7K60 and 4K120 samples and the synthetic clips, with the RSS high-water mark.
Playback's pair decode is already measured on odin (section 2).
- *K1, odin's export:* pass if the best download setup decodes the 8K30 pair at ≥ 36 fps a lens
  (30 × 1.2). *K1's rule,* which K2 and K4 share: the gated rows (8K30 from clip 9, the longest,
  for K1 and K4; the synthetic 2×2880² at 29.97 for K2) decode 600 frames a lens, timed from both
  lenses' first frame (opening is reported apart), beside a VA-API H.264 encode of a fixed
  3840×2160 frame at 30 fps through `EncoderSetup::vaapi` (`crates/export/src/encoder.rs:137`),
  since the export's encoder shares the video engine (D56). The slower lens's median over three
  runs is the verdict, and a run under 30 fps fails it. The other modes are recorded once, alone.
  The setup is already measured without the encode: two download decoders on a thread each is
  `bench_samples_realtime_decode`'s `decode_rate` (`crates/media/tests/tier2_samples.rs:366-400`).
  On odin its VA-API 8K30 pair has come out at 0.73 to 1.04× real time in every run but the slow
  allocator's 0.43×, and Vulkan Video's at 1.92 to 2.05× [F] (`docs/perf.md:298, 352, 398, 470,
  544, 612-614, 680-681`): 22 to 31 fps a lens against 58 to 61 [C]. So VA-API download is
  expected to fail K1 and Redirect 1 to fire, and M3.1 drafts D52's update either way.
  *Redirect 1:* pairs decode with Vulkan Video download wherever doctor says it decodes HEVC (an
  update to D52), and VA-API download stays the path where it doesn't (K4). *Redirect 2:* M3.11b
  decodes onto the export's own device through path B (Vulkan) or A (VA-API), never through RAM.
- *K2, huginn's 5.7K30:* pass if VA-API copied decodes the 2×2880² pair at 29.97 at ≥ 36 fps a
  lens, by K1's rule in the export's pair decode and unthrottled in the engine; the samples log's
  1.95× at 59.94 suggests a wide margin [G]. The engine half needs a new row:
  `bench_playback_x5_raw` plays samples only (`require_x5_modes`,
  `crates/playback/tests/tier2_playback.rs:1380-1395`), so M3.1 gives it the two-track perf clips,
  both tracks opened as a sample's are. Path A (`SPHERECUT_ZERO_COPY=1`) is measured beside the
  copy in the same paste. If its numbers beat the copy's and `zero_copy_matches_copy_path` passes
  on huginn (path A had one unexplained mismatch in about a dozen runs on odin [amendment 7: two in
  22, both in full-suite runs],
  `PLAN.md:161-162`), D25's revisit rule applies as Pat wrote it: path A becomes the default where
  Vulkan Video can't decode. The note of the slice that records the answer tells Pat. If path A is the faster but the match fails there, it stays opt-in and Pat gets a decision card with both results, since D25's rule names only the numbers. If the export
  half fails, huginn's export takes K4's redirect.
- *K3, memory:* `bench_export_pair_decode` holds frames as section 12's export will: per lens the
  decoder's current and next frame, `DECODED_AHEAD` = 2 in a bounded channel and one at a consumer,
  so 5 a lens and 10 a pair, 221 MB at 8K [C]. Each run's peak RSS growth is measured as the test
  helper `peak_rss_growth_kib` does (VmHWM reset through `/proc/self/clear_refs`,
  `crates/media/src/mp4.rs:1897-1910`, moved to testkit), in a child process of its own as
  `crates/export/tests/files.rs:137` spawns the test binary, so one run's freed heap can't hide the
  next one's growth. *Baseline:* the same run with lens 0 alone. *Pass:* at 8K30 on each path, the
  pair grows at most twice the one-lens run, plus 10 % [G]; the growth is recorded beside the 221
  MB the frames account for, so the decoders' own share shows. *Redirect,* in this order: the
  software fallback's frame threads per decoder (each holds a 22 MB frame at 8K); the download
  pool's size; `DECODED_AHEAD` 2 → 1 for pairs (44 MB at 8K [C]); then M3.11b, which holds no
  frame in RAM.
- *K4, huginn's 8K30 export:* pass if two VA-API download decoders, a thread each, decode the 8K30
  pair at ≥ 36 fps a lens by K1's rule. huginn had no Vulkan Video HEVC at its last run
  (`docs/perf.md:241-244`; if doctor finds it now, Redirect 1 applies there as on odin), and its
  VA-API 8K30 pair has measured 1.10× to 2.40× real time, 33 to 72 fps a lens [C], unstable, before
  d8a9054 [F] (`docs/perf.md:252`, `hw-reports/huginn-tier2-samples.log:12`). *Redirect:* if K4 or
  K2's export half fails, M3.11b gains huginn's row: the export decodes through path A onto its own
  device there, measured in huginn's next paste. If that misses too, the target goes to Pat as a
  decision card (section 12).
- *huginn's prompt* (M3.1 (c)) is one paste. It runs the full hw-test that `hw-run-6.md` already
  asks of huginn (H1, H2 and M2's 4K30 row, all still pending, `PROGRESS.md:2252-2263`), which now
  holds `bench_export_pair_decode`, `bench_playback_x5_raw` with the perf clips (on VA-API copied,
  then again with `SPHERECUT_ZERO_COPY=1` for path A) and `zero_copy_matches_copy_path`. It says
  first how long the perf clips take to make: odin made M2's three in 3838 to 3875 s [F]
  (`docs/perf.md:457, 533`), and the three two-track clips have as many pixels again [C], so expect
  about two hours of clips at odin's pace before any bench [G]. M3.1 merges on odin's K1 and K3;
  K2 and K4 go into perf.md whenever huginn answers, and M3.17 takes them up if it hasn't.

**P-LOCK** is the lock group itself (section 9), with `unpaired_presents`, `pair_wait` and
`pair_resyncs`. *Pass:* in Tier 1, 0 unpaired by tag and by content in the mixed test, and the
pacing rule met in every case of `a_locked_pair_paces_to_its_slowest_lens`; on odin,
`bench_playback_x5_raw` locked at 8K30, 5.7K60 and 4K120 makes 0 unpaired, presents ≥ 99 % of
frames, and drops at most 1 percentage point more than the unlocked raw view. At 8K25, where
paths A and B decode-drop 19 to 29 frames in real time unlocked (perf.md), the locked run on path
B makes 0 unpaired, meets the pacing rule, and records the pairs presented and `pair_wait` during
the drops. huginn's VA-API rows join when its prompt
comes back. *Redirect:* `MAX_SLOTS` 6 → 8 for a locked pair (236 MB of
VRAM at 8K). *Kill:* M3.10 waits for a design note on the upload schedule.

**P-GAIN.** The fit's report gives, per take and channel, the median log ratio between the lenses
in the band and how much it moves. Matching is off by default if the ratio stays under 1 % and
moves under 0.5 % on every take, take 17 included; Auto otherwise, and M3.15's note gives Pat
each take's numbers and the default that follows. **P-SHADE.** The
projection pass's GPU time on odin's RADV (overlay timestamps), stitched against equirect.
*Pass:* ≤ 0.8 ms at 1080p and ≤ 2.0 ms at 4K. *Redirect:* an analytic Jacobian for the LOD, which
saves 8 of the 10 lens projections, then a cheaper mask.

### 4.4 Tiers

- **Tier 1**: the cloud box (lavapipe, software codecs, 4 cores, a tight disk), no samples.
- **Tier 2c**: tests that need Pat's samples and the CPU only, marked `#[ignore = "tier2: …"]`, so
  that agents can run them in the cloud while they implement; on odin hw-test runs them with the
  rest. They gate on a new `testkit::tier2::require_samples_cpu()` (M3.0), which needs only
  `SPHERECUT_SAMPLES` and skips when the folder is missing; `testkit::samples::role` resolves
  through it. The old gates can't serve: `require_samples_dir()` and `require_sample()` call
  `require_hw_run()` first, which skips unless hw-test has set `SPHERECUT_TIER2`
  (`testkit/src/lib.rs:69-80, 108-109`) [F], so they stay for Tier 2h. The cloud command, with
  `SPHERECUT_TIER2` unset, is
  `SPHERECUT_SAMPLES=/home/claude/spherecut-samples/insta360-x5 cargo test -p <crate> --test <file> -- --ignored <name>` [amendment 17: `SPHERECUT_SAMPLES=/home/user/spherecut-samples/insta360-x5` on the cloud box of 2026-12-04].
- **Tier 2h**: RADV, VA-API, zero copy, real time and the GUI, on odin by Remote Control and on
  huginn by a prompt Pat pastes. Nothing blocks on huginn: a slice merges on odin's numbers,
  huginn's rows read "pending huginn" until its answer comes, and they go into perf.md, with any
  rule they fire (K2, K4), whenever it does.
- **The role map.** `testkit::samples::role("tripod_seam")` and the like read a checked-in
  `samples-roles.toml` (file name to role: `tripod_seam = 008` for clip 8, `open_field` for take 14 once its file arrives (the camera numbers its own files, so clip 1 is 004), …), since
  nothing parses NOTES.txt.

## 5. The camera crate (`spherecut-camera`, new)

### 5.1 Reader

`crates/camera`, `#![forbid(unsafe_code)]`, depends on core (paths, `TempFile`), sphere (the types
it converts into, from M3.5) and thiserror; no FFmpeg. Its inputs are `impl Read + Seek`, so
agents' `openat2` roots (D45) and the app's jobs open the file themselves; D24 confines FFmpeg's
opens, not ours. **No read on the UI thread.** The app's clippy.toml bans blocking calls in app
code only (`crates/app/clippy.toml:59-62`) and leaves other crates' code to the runtime guard (its
header) [F]. So every camera entry point that reads (`read_trailer`, `read_record`,
`verify_companion`, and `profile`'s list, load and save, 17) calls `core::blocking::may_block`
first, as media's reads do (`blocking.rs:84`); `companions` reads nothing. The app calls the
readers only from the player's `OpenJob` (`worker.rs:105`, which the proxy toggle's reopen goes
through), the making job (`reframe.rs:576`) and the profile jobs (13.5) [amendment 16: and the window's exposure analysis; agents call them on the exposure job's worker] [amendment 17: and the Info pane's probe job, the LRV's lookup; the toggle's reopen reads nothing]. A camera test runs each
reader on a thread marked as the UI thread and expects a panic. media depends on camera (probe and `media::project`); camera never depends on
media, so there is no cycle. `Cargo.toml` gains a `spherecut-camera` row at opt-level 2, so its
100k-case properties stay inside their budget.

```rust
pub mod insta360 {
    pub fn read_trailer<R: Read + Seek>(r: &mut R, len: u64) -> Result<Option<Trailer>, CameraError>;
    pub struct Trailer { pub version: u32, pub payload_start: u64, pub records: Vec<RecordRef> } // id, format, offset, size
    pub fn read_record<R: Read + Seek>(r: &mut R, t: &Trailer, id: u8, max: usize) -> Result<Option<Vec<u8>>, CameraError>;
    pub fn parse_metadata(bytes: &[u8]) -> Result<Metadata, CameraError>;      // camera::pb::Walker, hand-written
    pub fn parse_exposure(bytes: &[u8]) -> Result<Vec<Exposure>, CameraError>; // record 4: {t_us, seconds}
    pub fn thumbnail(bytes: &[u8]) -> Result<Nv12Image, CameraError>;          // record 2: 40-byte header, 1280×640 NV12
    pub mod calib { pub fn parse(gen: Generation, s: &str) -> Result<Calib, CameraError>; pub fn print(c: &Calib) -> String; }
    pub fn companions(path: &Path) -> Companions;     // names only, no I/O: master to LRV and back; moved from agent/src/ops/clips.rs:232-260
    pub fn verify_companion<M: Read + Seek, L: Read + Seek>(master: (&mut M, &Trailer), lrv: (&mut L, &Trailer))
        -> Result<Pairing, CameraError>;            // reads record 4 of both
}
```

`Metadata` holds the serial, model, firmware, first-frame time, frame period, file group, window,
LRV size, fields 79, 80, 131, 136 and 145, the calibration strings and a count of unknown fields.
Record 3 (the IMU) is read for its length and stamps only; M4 parses it. **Fields read**
(insta360.md §3.5 and the format report): 1, 2, 3, 24 to 27, 44, 79, 80, 93, 98, 131 to 136 and
145, and the strings V1 5/17, V2 53/55, V3 54/56 and V6 111/112. **Limits** (D15's style): the
trailer ≤ min(file, 1 GiB), the metadata ≤ 1 MiB, a string ≤ 4 KiB, ≤ 64 index slots
[256: amendment 4]; a record past
the trailer is skipped and counted, never followed; no allocation larger than a checked size; each
error (`Truncated`, `SlotPastEnd`, `FooterMismatch`, `BadVarint`, `TokenCount {generation,
found}`) carries its offset, and no input panics. Records 9, 11, 22, 28 and 29 are listed with
their sizes only.

### 5.2 Calibration strings

`Calib { generation, lenses: [LensTokens; 2], canvas: (u32, u32), word: u32, lens_type: u32 }`,
where `LensTokens` holds named values (xi, fx, fy, cx, cy, ypr, t, coefficients in token order)
in canvas pixels. The grammar is insta360.md §4.1: token counts 6N + 4, 16N + 2, 19N + 2 and 27N +
2 (16, 34, 40 and 56 for two lenses), the leading lens count, the packed word whose top bits give
the generation. Values keep their token strings, so `parse(print(c)) == c` bit for bit and
`print(parse(s)) == s` for every string in Pat's files. V6's 13 terms stay in token order;
geometry reads them (6.1). `camera::insta360::to_calibration(&Calib) -> sphere::rig::Calibration`
[amendment 8: it takes V3, V6 and field 27's window, and can refuse] makes block 1's centre local to
its square (cx − 5376) and is added in M3.5, the first slice that needs both crates; M3.2 does not
wait for sphere's types.

### 5.3 The built-in geometry table

`camera::insta360::known::lookup(model, firmware) -> Known` reads a static table. A `Known` holds
the model ("X5"), `measured_on` (the firmware its evidence covers, `["v1.1.22_build1"]`), a
`sphere::rig::Geometry` with its status and evidence, `lrv_half_track: [1, 0]` (the left half is
track 1 [F]) and `screen_side_track: Option<u8>` (take 15, M3.12). A file whose firmware
`measured_on` doesn't list gets the entry as provisional, with evidence that says so. A model with
no entry gets the X5's conventions, provisional, with the notice "geometry assumed from the X5".
`known` lands in M3.5 beside `to_calibration`, with probe's `lenses.binding` and `geometry`
blocks. Before M3.6 the X5's extrinsics are a placeholder (the identity `EulerConv` with the −90°
roll offset), with the evidence "placeholder until the fit". M3.6 replaces it with what its run on clips 8
to 10 finds, whatever the rules decide (8.6), and keeps it only if those clips fail 8.6's gross
rule; `Known.stitchable` is then false, and the app shows such files as lenses (13.2). Firmware
updates and later bodies need a table row, not code.

### 5.4 Companions, probe, doctor and corrections

- **Companions.** `companions` pairs `VID_…_00_NNN.insv` with `LRV_…_01_NNN.lrv`;
  `verify_companion` says `Verified` when record 4 is byte-identical in both files (true on all 7
  pairs [F]) and `NameOnly`, with a notice, otherwise. agent's clips.rs calls it, and its tests
  pass unchanged.
- **Probe** (`media::probe`, cli, and agent `ops/probe.rs:244-295`) keeps `camera` in its pinned
  shape, since within a version fields are only added (`docs/cli-json.md:49-53`) [F]. The CLI's
  `camera` object (`CameraGuess`, `media/src/detect.rs:40-46`; `cli-json.md:366`) gains `serial`
  beside `vendor`, `model`, `firmware`, `layout` and `evidence`. The agent's summary keeps
  `camera` a name string or null (`ops/probe.rs:292, 365-376`) and gains `camera_detail {vendor,
  model, firmware, serial}`. Both
  gain `lenses {tracks, binding, evidence, screen_side}`, `calibration
  {generations, in_use, canvas, window, hash}` (the snapshot's
  hash, 11.1), `geometry {status, evidence}`, `companion {path,
  verified}`, `exposure_entries` and `records [{id, size}]`, documented in `docs/cli-json.md` and
  pinned by a contract test.
- **Doctor `--file`** says whether the file can be stitched (calibration present), whether both
  lenses decode on the chosen path, and, if not, what is missing: "Insta360 X5 v1.1.22, geometry
  provisional".
- **Corrections in M3.0:** `mp4.rs:348`'s comment; insta360.md (records 22 and 28 differ in every
  take; the LRV is 25 fps for a 25 fps master, not "always 29.97"; the LRV's half order is fact;
  §4.3's `RadtanPro` bullet is marked Studio-derived, as §8 marks telemetry-parser's rig, 4.1
  rule 7).

### 5.5 Tests

**Tier 1 properties** at 100k: the trailer round trip (through synth's writer, 7.2); a trailer cut
at every point is an error, not a panic; arbitrary bytes never panic; varints round-trip; unknown
fields are skipped; strings round-trip; a wrong token count is an error. **Cross-implementation:**
`camera::insta360::calib::parse(synth::insv::print(truth))` gives the truth's numbers back
(synth's printer and camera's parser share nothing). **Bad files:** every trailer `InsvFault` (7.2) is a
clear error naming the record. **Tier 2c:** `samples_insv_trailer_parses` on all 14 files (index,
records 1, 3 and 4, four generations, strings equal across masters and LRVs, field 27, frame
counts as in the format report) and `samples_calib_print_is_identity`. There is no
telemetry-parser oracle: the records' own footers, the index and the byte-identical reprint check
the walk on every file (D62).

## 6. Lens maths (`sphere::fisheye::Unified`, `sphere::rig`)

### 6.1 The unified model and one canonical distortion

```rust
pub struct Unified { pub xi: f64, pub fx: f64, pub fy: f64, pub cx: f64, pub cy: f64, pub dist: Canonical }
pub struct Canonical {      // every reading of V3 and V6 maps onto this form
    pub k: [f64; 5],        // radial r², r⁴, r⁶, r⁸, r¹⁰
    pub p: [f64; 2],        // tangential p1, p2 (Brown)
    pub pe: [f64; 2],       // their r² extensions p1', p2'
    pub s: [f64; 4],        // thin prism: x gets s1 r² + s2 r⁴, y gets s3 r² + s4 r⁴
}
impl Unified {
    pub fn project(&self, p: DVec3) -> Option<DVec2>;   // lens frame → pixel, closed form
    pub fn unproject(&self, px: DVec2) -> Option<DVec3>; // CPU only
    pub fn limit_theta(&self) -> f64;                    // the largest θ at which r(θ) still rises
}
```

```
m = (x, y)/(z + ξ),  r² = |m|²,  R = 1 + k1 r² + k2 r⁴ + k3 r⁶ + k4 r⁸ + k5 r¹⁰
P1 = p1 + p1' r²,  P2 = p2 + p2' r²
xd = mx R + 2 P1 mx my + P2 (r² + 2mx²) + s1 r² + s2 r⁴
yd = my R + 2 P2 mx my + P1 (r² + 2my²) + s3 r² + s4 r⁴
u = fx xd + cx,  v = fy yd + cy
```

| Source | k | p1, p2 | p1', p2' | s1..s4 |
|---|---|---|---|---|
| V3 | k1 k2 k3 0 0 | p1, p2 | 0, 0 | 0 |
| V6 `RadialOnly` | d0..d4 | 0, 0 | 0, 0 | 0 |
| V6, any `V6Reading` (below; 0 where a field is none) | d0..d4 | `tangential`'s pair, in its order | with `extension`, d7 and d8, in the pair's order | `prism`'s four, in its order |
| for example, GyroView's and raw360-formats' k1..k5, p1..p4, s1..s4 | d0..d4 | d5, d6 | d7, d8 [G: p3, p4 read as r² extensions] | d9..d12 |
| for example, orbis's k1..k4, reserved, p1, p2, s1..s4, reserved ×2 | d0..d4 (orbis reserves d4; 0 on Pat's unit [F]) | d5, d6 | 0, 0 | d7..d10 |

**V6's d5 to d12** are read through a small generic space, as 6.2 reads the Euler angles, so no
source's reading is copied or favoured (video-types names one after a vendor-internal class, and
4.1 rule 7 keeps its statements out). d0..d4 are always radial: orbis reserves d4, which is 0 on
Pat's unit [F], so nothing turns on it.

```rust
pub struct V6Reading { pub tangential: Option<Tangential>, pub prism: Option<Prism> } // RadialOnly: both None
pub struct Tangential { pub pair: PairOrder,  // D5D6 (p1 = d5, p2 = d6) | D6D5 (p1 = d6, p2 = d5)
                        pub extension: bool } // p1', p2' from d7 and d8, in the pair's order
pub struct Prism { pub at: PrismAt,           // D7: d7..d10, only without an extension | D9: d9..d12
                   pub order: PrismOrder }    // ByAxis: x 1st, 2nd; y 3rd, 4th | Interleaved: x 1st, 3rd; y 2nd, 4th
```

That is 21 values. GyroView's and raw360-formats' reading is {D5D6 with extension, D9 ByAxis},
orbis's {D5D6, D7 ByAxis}; the space holds every pair order, extension and prism layout, and no
value is named after a source. It is fixed in M3.3's first commit, before M3.9 writes it into
schema 2. Each value has a property test: its own formula, written term by term from its fields,
equals the canonical evaluation, and the two sourced readings, written out as their sources state
them (orbis's where d4 = 0), equal the values named above,
so a slip in a permutation is caught. The shader evaluates only
the canonical form (10.3), so every reading the Stitch pane offers renders on the GPU exactly as
the CPU and the fit see it.

- **Frames.** The lens frame is Mei's and OpenCV's: +x right in the image, +y down, +z along the
  optical axis. sphere's KB lenses look down −Z with +y up (`fisheye.rs:1-11`); F = diag(1, −1, −1)
  maps one to the other, with det +1.
- **Placement.** `Unified` sits beside the KB models, not as a fifth `Model`, because Mei distorts
  the plane point, not θ (`fisheye.rs:9-11`). `LensModel` is `Mei(Unified)` or `Kb(KbLens)`, where
  `KbLens` is an existing base model with k1..k5 (DJI needs k5, dji.md §3.3), a focal, a centre
  and the same tangential terms. Its base applies after the polynomial, r = base(θ_d), as
  `Lens::radius` does (`fisheye.rs:52-60`), and the shader carries the base per lens (10.3), so
  every base renders on the GPU as on the CPU and in the fit.
- **The inverse** repeats one pass until the full forward's residual is under 1e-12 in normalised
  plane units, at most 20 passes: strip the tangential and prism terms at the current estimate,
  then a Newton on m·R(m²) = r_d bracketed on [0, m(`limit_theta`)]. Then comes the closed-form
  lift η = (ξ + √(1 + (1 − ξ²)ρ))/(ρ + 1). Pat's V3 and V6 numbers need 6 or 7 passes anywhere up
  to 119°, and 6.3's scaled draws at most 10 [C] [D63: 12 to 15 measured, bounded at 16; three
  passes leave up to 4.8e-6 rad]. Three passes, Gyroflow's count, leave 1.3e-7 to
  2.1e-6 rad at θ ≤ 100° on Pat's numbers, which 6.3's tolerances refuse [C]. The method follows
  Gyroflow's `insta360.rs` (GPL-3.0-or-later, attributed), whose comment says its old fixed-point
  loop "silently gave up … from ~74° on the X5". It returns `None` past the limit, when the
  bracket fails, or when 20 passes leave the residual above 1e-12.
- **The limit.** For ξ > 1 the projection folds at acos(−1/ξ) (120.0° at ξ = 2); for ξ ≤ 1 the
  denominator z + ξ vanishes at acos(−ξ) (90° at ξ = 0). The polynomial can fold earlier, so
  `limit_theta` scans dr/dθ in 0.05° steps up to that bound. `Rig::build` refuses any θ_max
  beyond it. On Pat's V6 the curve stops rising at 120.1° [F]; θ_max is 100°.
- **The frame.** The X5's square frame cuts its image circle on all four sides; the circle runs to
  104° to 107°, by the canvas map (r = 1976 to 1983 px at 3840², understand-format.md §3) [C]. So
  `rig::theta_frame` finds each lens's θ_frame, the smallest θ at which its circle meets its
  slot's edge: θ along a straight edge has one minimum, near the foot of the perpendicular from the
  centre, which a golden-section search through the inverse finds. Every canvas map scales with the
  side, so it needs no slot size. `Rig::build` keeps it per lens. On Pat's V6 numbers it is 100.5°
  (lens 0) and 100.7° (lens 1) under map C, and 99.1° and 99.2° under A [C]. θ_max may exceed it,
  since 10.3's frame term masks every sample whose footprint leaves its slot; the feather band may
  not (11.2), so the weights stay continuous [amendment 5: a hard switch where no feather weighs;
  the continuity property, `continuous_cases` in sphere's `tests/rig.rs`, draws only `plain()`
  rigs].

### 6.2 The rig, its frames and its geometry

The **rig frame** is Spherecut's world at zero stabilisation (D33). The front lens looks along
−Z. Which track is the front one is the media's `front_track` (11.1), from question 3; when it is
block 1's track, `build` adds a 180° turn about +Y to both lenses, a common rotation the seam
cannot see. For calibration block b:

```
lens_from_rig_b = E_b · F · Q_tune_bᵀ · T_b · S
  S         U · Y: Y is identity, or the 180° turn about +Y that puts the front track's lens at −Z;
            U is the quarter turn about −Z that geometry.upright names (0, ±90° or 180°; the twins below)
  T_b       rig → block b's view frame: identity for block 0; for block 1, a 180° turn about
            geometry.turn (the strings omit it, insta360.md §4.5)
  Q_tune_b  D33's Ypr of the tune in that view frame (tune yaw > 0 turns the lens right, as seen)
  F         diag(1, −1, −1), fixed
  E_b       block b's stored yaw, pitch and roll, composed by geometry.extrinsics
c_0 = 0,  c_1 = rig_from_lens_0 · (sign(tz) · t_1),  o = (c_0 + c_1)/2
p_b = normalize(d − q (c_b − o)),  d_lens_b = lens_from_rig_b · p_b
```

```rust
pub struct Geometry {
    pub binding: Binding,        // Direct: block b reads track b; Reversed: track 1 − b
    pub canvas: CanvasMap,       // A | B | C | Fitted { scale }
    pub extrinsics: Extrinsics,  // Stored(EulerConv) | Fitted { relative: DQuat, translation_m: DVec3 }
    pub turn: TurnAxis,          // Y | X
    pub tz: TzSign,              // AsStored | Negated [amendment 7: a translation convention, F021]
    pub upright: QuarterTurn,    // 0, +90°, −90° or 180° about −Z (U above; set by 8.6's up-and-down rule)
    pub generation: Generation,  // V3 | V6
    pub v6: V6Reading,           // what d5..d12 mean, a generic space of 21 values (6.1)
    pub status: Status,          // Provisional | Settled | Fitted | User
    pub evidence: String,        // a sentence and a docs path
}
pub struct EulerConv {
    pub axes: [Axis; 3],          // the axis each stored angle (yaw, pitch, roll) turns about, a permutation
    pub order: [Angle; 3],        // composition order, first applied first
    pub signs: [Sign; 3],
    pub roll_offset: QuarterTurn, // 0, +90°, −90° or 180°, added to the stored roll
}
```

**The Euler space** is 6 axis assignments × 6 orders × 8 sign patterns × 4 roll offsets = 1152
values. It is generic, so no reader's composition is copied or favoured (telemetry-parser's comes
from Studio, insta360.md:784-795). It has **no direction field** (rig to lens, or lens to rig): the
inverse of R_a(α)R_b(β)R_c(γ) is R_c(−γ)R_b(−β)R_a(−α), the
reversed order with every sign flipped, which the space already holds. With a direction field
every value would appear twice and the distinctness property (6.3) would fail. The quarter-turn
offset matters because upright X5 video stores a roll of about 90° [F] and the readings in
insta360.md §4.5 include "roll less 90°" and "pitch + 90°". **Twins.** The seam sees only the relative rotation, so values of (turn axis, roll offset,
`EulerConv`) that predict the same one are twins: their lens frames differ by one rotation common
to both lenses [C]. When the roll is applied first, a 180° offset is exactly a common 180° turn
about the roll's own axis, and with the roll about z (the lens's optical axis) the ±90° offsets
pair turn axis Y with X, up to a common quarter turn about Z. When the roll is applied second or
last, a 180° offset changes the relative rotation by 0.2° to 1.24° with Pat's V6 angles, and,
with the roll about z, (X, ±90°) lies 0.46° to 0.59° from (Y, 0) [C]. Stage G (8.4) keeps only values that put block 0's
lens within 5° of −Z: each one dropped is either an exact twin of a kept one, turned by a common
rotation that puts lens 0 behind or sideways (640 for each binding), or does not put the lenses back to back (384), but for 128 for each binding: with the roll applied second, about x with turn axis X or about y with turn axis Y, and an offset of 0° or 180°, they put the lenses back to back along X or Y and predict a relative rotation 0.27° from every kept one [C]. A camera that composes that way lands as `Extrinsics::Fitted` (8.4), not on a class. Among the kept values, twins differ only by a common
quarter turn about Z, which `upright` undoes: a quarter turn about −Z (0, +90°, −90° or 180°) that
the up-and-down rule (8.6) sets for whichever member a class reports. The Tier 1 property
`euler_twins_are_quarter_turns` lists the twin groups for sampled stored angles and checks that
their common rotations are exactly these.

**Canvas maps.** For a square track of side s, with src = 5376 per lens, dst = 5312 (field 27) and
c_local = c minus the block's offset (block 1's cx is 8075.73 − 5376):

| Map | Focal | Centre |
|---|---|---|
| A | f · s/dst | c_local · s/src |
| B | f · s/dst | (c_local − (src − dst)/2) · s/dst |
| C | f · s/src | c_local · s/src |
| `Fitted {scale}` | C's, times the scale | C's |

An LRV half uses s = 832, which is exact (each half is its track scaled by 1.000 [F]).

```rust
pub struct Tune { pub lenses: [LensTune; 2], pub feather_deg: f64, pub q_per_m: f64 } // no gains (11.1)
pub struct LensTune { pub ypr_deg: [f64; 3], pub centre_px: [f64; 2] /* canvas px */, pub radius_scale: f64, pub xi_delta: f64 /* 0 unless 8.7's own calibration fits it */, pub theta_max_deg: f64 }
pub struct Rig { pub lenses: [RigLens; 2], pub q: f64, pub feather: f64, pub margin_texels: f64 }
pub struct RigLens { pub track: usize, pub model: LensModel /* in its slot's pixels */, pub lens_from_rig: DQuat,
                     pub centre_m: DVec3, pub theta_max: f64 }
impl Rig {
    pub fn build(cal: &Calibration, geo: &Geometry, tune: &Tune, front_track: u8, sides: [u32; 2]) -> Result<Rig, RigError>;
    pub fn ray(&self, b: usize, d: DVec3) -> DVec3;               // parallax-corrected, in lens b's frame
    pub fn texel(&self, b: usize, d: DVec3) -> Option<DVec2>;
    pub fn weights(&self, d: DVec3, lod: [f64; 2]) -> [f64; 2];
    pub fn unproject(&self, b: usize, px: DVec2) -> Option<DVec3>;
}
```

The tune's centre is in canvas pixels, so one tune serves the master and the LRV; it multiplies the
focal by `radius_scale` and sets θ_max (the pane's FOV is 2·θ_max).
**No gains here.** Under Auto the gains change at every frame (16), and sphere cannot name a core
type (core depends on sphere, `core/Cargo.toml:15`) [F], so the gains and their Auto track are
the media's, in core (11.1). `Rig::build` runs once per source revision; the frame's two linear
RGB gains, from core's `Gains::at`, go to `render::rig::pack` and `reference::render_rig` (10.4)
with the rig. **Stitch distance** is stored
as q = 1/D in m⁻¹ (q = 0 is ∞) and shown in metres: the ray correction is exact
(understand-research.md §3) and the disparity b·q is linear in q. **Weights:** w_b = 1 −
smoothstep(90° − h, 90° + h, θ_b) on the parallax-corrected ray, zero where θ_b > θ_max −
margin(λ_b) or where the sample's footprint leaves its slot (10.3's frame term),
then normalised. margin(λ) is 2^(λ+1) texels in degrees at θ_max, about how far area
mips pull the black corners into the circle; h shrinks (never below 0.5°) when the margin or the frame
(θ_frame, 6.1) leaves
less overlap than h. The default h is 5°: a 10° band, shown as "seam width 10°" [amendment 7: under
parallax both lenses weigh only over 2(h − δ) (4.0° at q = 3.34), δ = atan(q·b/2); M3.7 fixes the
weights and M3.10 shows what they give; F025].

### 6.3 Property tests (100,000 cases)

- **Unified:** `unproject(project(d))` within 1e-7 rad of d, and `project(unproject(px))` within
  1e-6 px of px, in the lens's own pixels (a slot's, or the canvas's), for ξ ∈ [0, 2.5] and θ ≤
  min(100°, `limit_theta` − 1°), where `limit_theta` includes the polynomial's fold. The generator
  draws ξ, then coefficients around Pat's V6 values (the radial ones × 0.8 to 1.2, the rest × −1.5
  to 1.5) scaled to that ξ: a term of degree n in m is multiplied by (m_X5/m_top)^(n − 1), where
  m_top is the plane radius at min(100°, the model's end − 1°) for that ξ and m_X5 the X5's at
  100°. The polynomial then keeps the X5's shape over the drawn range at every ξ, and that range
  reaches at least 88° [C]. Unscaled, Pat's V3 k1 to k3 fold at 38° for ξ = 0 and before 100° for
  every ξ up to about 1.43 [C], and discarding those draws would leave small ξ untested. ξ = 0 gives
  r = tan θ and ξ = 1 gives tan(θ/2) (no distortion); r(θ) rises up to `limit_theta`; `unproject`
  is `None` past it.
- **Canonical:** V3's and each of the 21 `V6Reading` values' own formulas equal the canonical form
  (6.1).
- **Rig** (the small enums exhaustively, `EulerConv` sampled): at q = 0, `unproject(texel(d)) ==
  d`, the turn included; det(`lens_from_rig`) = +1; two different values of any field differ in
  texel for some ray at stored angles of at least 1°, so no two values are silently the same code;
  canvas maps A, B and C invert; flipping the binding swaps the tracks and nothing else;
  distinctness covers all 21 `V6Reading` values, on a calibration whose d5..d12 are all non-zero.
  **Against synth:** at the default tune, `Rig::build` agrees with synth's own composition (4.1
  rule 2, 7.1) on every value of the small enums and on sampled `EulerConv`s: `lens_from_rig` is
  the inverse of synth's `to_rig` within 1e-12, the models within 1e-9 px and the centres within
  1e-12 m.
  The rig properties prove self-consistency; this and 7.1's hand-worked values tie both to 6.2's
  text.
- **Weights** lie in [0, 1], sum to 1 where a lens covers, are continuous [only where a feather
  weighs (amendment 5); `continuous_cases` draws only `plain()` rigs], and are symmetric under a
  lens swap with a mirrored rig. **Distance:** a point at R seen with q = 1/R puts both lenses'
  rays through it within 1e-9 m, the error growing with |q − 1/R|.
- **Mask:** for rigs within validate's bounds (11.2), Pat's V6 numbers under map A among them
  (θ_frame 99.1° on lens 0 [C]), every direction with a non-zero weight has its footprint inside its
  slot by the margin, and `theta_frame` matches a scan of the edges at one sample per texel within
  0.01°. Control: the frame term off finds footprints outside on that rig.
- **Rung 0:** sphere's forward of synth's inverse is the identity on 10k seeded points per truth
  model, at the same tolerances.

## 7. The synthetic camera and its files (`synth::lens`, `synth::insv`)

### 7.1 `synth::lens`

```rust
pub enum TruthModel { Mei { xi: f64, fx: f64, fy: f64, cx: f64, cy: f64, k: [f64; 3], p: [f64; 2] },
                      MeiV6 { xi: f64, fx: f64, fy: f64, cx: f64, cy: f64, d: [f64; 13], reading: TruthV6 },
                      Kb { base: KbBase, f: f64, cx: f64, cy: f64, k: [f64; 5] } }
pub struct LensTruth { pub model: TruthModel, pub to_rig: DQuat, pub centre_m: DVec3,
                       pub theta_max: f64, pub side: u32, pub gain: [f64; 3], pub vignette: [f64; 3] }
pub struct RigTruth { pub lenses: [LensTruth; 2], pub scene_radius_m: Option<f64>, pub motion: Motion }
pub fn render_lens(pattern: Pattern, rig: &RigTruth, lens: usize, frame: u32, ss: u32) -> RgbImage;
pub fn lens_planes(img: &RgbImage, coding: Coding /* X5: full range, BT.709, chroma left */) -> Yuv420;
// synth::code (M3.1, for the perf clips): corner_code(img, lens, frame), read_corner_code(planes)
```

**Per pixel**, supersampled: synth's own inverse (a damped 2-D Newton on the full forward with a
numeric Jacobian, bisection as fallback; deliberately not sphere's bracketed radial Newton), the
closed-form lift, `to_rig`; for a finite scene the ray from `centre_m` meets the sphere of radius
R; then `color(pattern, d, frame)`, the gain in linear light, the sRGB OETF. Past `theta_max` or
with no lift: black, as on the camera. The X5-like truth's `theta_max` is 106°, where the X5's
image circle ends (understand-format.md §3), so its square frame cuts the circle on all four sides
as the camera's does: r(106°) = 395 px against a half side of 384 at 768² [C], while the rig's
θ_max stays 100°. `dfish_mask_margin` sets the truth's `theta_max` to the rig's, so the black ring
sits where the mask must hold it off. **Frame codes.** The circle leaves the square's corners
free, so a block of side b = s/12 in each corner (32 px at 384², 64 px at 768², 320 px at 3840²)
holds 16 bits of frame number, the lens index and a checksum, read back from decoded or uploaded
planes: pairing is checked at the pixel. synth asserts
b ≤ s/2 − |centre offset| − (r(`theta_max`) + 2)/√2 for every truth it renders, so no block
reaches content: for the X5-like truth with centres up to 3 px off, the bound is 47.8 px at 384²
and 100 px at 768² [C]. A 64-px block at 384² would reach θ ≈ 94°, inside the feather and the
strips [C]. `Grid` gains a back-hemisphere frame code [amendment 8: not built].
**Extrinsics, independently** (4.1 rule 2). `synth::lens::compose(&CalibTruth, &Planted,
front_track) -> RigTruth` builds each lens's model in its slot's pixels under the planted canvas
map, its `to_rig` and its `centre_m` from the stored triples, the roll offset, the binding, T_b, S,
U and c_1 with the tz sign. It is written from 6.2's text with glam's axis-angle quaternions, never
through `sphere::rig`; `Planted` and `TruthV6` (6.1's space) are synth's own types. Its unit tests
check values worked out by hand, with the arithmetic in their comments: 8 `EulerConv` values, the
placeholder (identity with the −90° roll offset) among them; block 1's V6 centre and focal (cx
8075.73, so c_local 2699.73; fx 4284.40) under A, B and C, where at 3840² A and C give cx 1928.38
and B 1928.48, A and B give f 3097.16 and C 3060.29, and at 768² cx is 385.68 under A and C and
385.70 under B [C]; and c_1 for Pat's V6 t_1 = (0.637, 0.001, −31.525) mm under both tz signs.
6.3 compares `Rig::build` with it.
**Cost:** 768² × 2 lenses at ss = 2 (2 × 2 samples a pixel, as `render_view_ideal`'s n × n,
`synth/src/lib.rs:336-339`) is 4.7 M samples, 3.6 M inside the circles, about 2 s on 4 threads [G].
Each test binary keeps a cache of renders keyed by (rig truth, scene, frame): a static scene is
rendered once, and its frames differ only by their frame codes and the noise added after
rendering. For the fit's checks (8.5), `RigTruth` also takes a ground plane at a height below the
rig, a time offset per lens in frames and a rolling-shutter readout time (each row rendered at its
own time).

### 7.2 `synth::insv`, the LRV and the perf clips

```rust
pub struct InsvSpec { pub rig: RigTruth, pub pattern: Pattern, pub frames: u32, pub rate: FrameRate,
                      pub quality: Quality /* Lossless | CameraLike { crf } */,
                      pub calib: Planted /* synth's own enums (7.1): binding, canvas map, Euler, turn, upright, tz, V6 */,
                      pub records: Records, pub fault: Option<InsvFault>, pub lrv: Option<LrvSpec> }
pub enum InsvFault { TruncatedTrailer, IndexSlotPastEnd, BadMagic, WrongTokenCount, VarintOverflow,
                     LensOneFrameShort, StartPtsDiffer, StssDiffer, RateDiffer, NoCalibration }
pub fn write_insv(spec: &InsvSpec, dir: &Path) -> Result<InsvFiles, SynthError>; // master, LRV?
pub fn print(cal: &CalibTruth, planted: &Planted, generation: Generation) -> String; // from numbers (M3.2);
                                                                                  // RigTruth through `compose` (7.1, M3.3)
```

**The container** has two square `hvc1` tracks with the X5's coding (full range, BT.709, chroma
left, the mode's GOP as 3.1 gives it, no B-frames; insta360.md:33-37), one silent AAC track, `ftyp wide mdat moov`, then
`inst` of size E + 8 and the trailer; `Mp4Writer` takes N video streams (`encode.rs:544-569`)
[amendment 8: each lens is coded alone, then the tracks are muxed with the AAC], and
`Quality::Lossless` is libx265 `lossless=1`, which every FFmpeg we build against has. **The
trailer** comes from synth's own writer, not camera's (insta360.md §3): 6-byte footers on 128 KiB
boundaries, the 31-slot index at EOF−388, the 72-byte tail and magic, record 1 as hand-written
varints, records 3 and 4, and optionally record 2 (a 1280×640 NV12 equirect rendered by synth, for
8.8's check). A reader bug that a shared writer mirrored would go unseen. **The strings** are
printed under the planted convention from the format notes' numbers (§4.2) scaled to the lens size
[amendment 7: printed as stored, byte-identical whatever is planted; only `compose` scales a block
to a track]; the serial is `SYNTH00001`, never Pat's. **The LRV** is one H.264 1664×832 track, track
1 on the left [F], with the X5's frame-count rule and the master's trailer. **Sizes:** the rung-3
file is 2×768², 8 frames, lossless; rungs 4 and 5 (the export and the viewer) use that
file with 11.5's tune; the other app and agent tests use 2×384², 30 frames, against their own
blessed values. **Perf clips** (M3.1) for hw-test: 2×3840² at 29.97
and 2×2880² at 29.97 and 59.94, from `perf_clips::ensure`'s two-track specs. Each lens is coded on
its own, threaded x265 with its corner codes and its own noise seed, and the two go into one MP4:
`mux_video_streams` gains an MP4 output that keeps each track's time base (its Matroska output
rounds to the millisecond, `encode.rs:1305-1311`), so `track_timing` reads the clips and the lock
opens them. The same writer makes section 9's 2×64² test files, with a length and a GOP per track.
The coding follows the X5's in each mode, from `ffprobe` and the NAL types of the 7 masters [F]:
closed GOPs, no B-frames, one-pass ABR, noise on, and hw-test's "too easy" flag checked per track.
3840² at 29.97 has an IDR every 60 frames and P frames only, at 65 Mbps a track (the masters: 61
to 68). 2880² at 59.94 has an IDR every 120 frames and every other frame a non-reference picture,
as the X5's TSA_N, at 80 Mbps (79). 2880² at 29.97, which no sample has until take 16, has an IDR
every 60 frames and P only, at 80 Mbps [G]. Today's perf clips are open GOPs of 30 with 3 B-frames
(`synth/src/media.rs:875-902`), which halve an exact seek's decode against the camera's. Whether
the x265 we link can mark every other P frame non-reference is checked on its output's NAL types
[G]; if it can't, the 59.94 clip is P only and its rows say so. From M3.10 `perf_clips::ensure`
also appends synth's trailer (M3.2's writer, an X5-like rig's strings, `SYNTH00001`) to the
2×2880² and 2×3840² clips, so the stitched benches and `bench_export_4k30_from_insv` open them as
`.insv` files through the camera path; their picture is noise, which costs the stitch the same as
a lens image.

## 8. Measuring the seam (`render::compare`, `render::seam`)

One implementation in render, which already builds at opt-level 2 in dev, serves the round trip,
the goldens, the fit, Tier 2, the app's Measure seam and agents' `look seam`.

### 8.1 Masked metrics

```rust
pub struct Weights<'a> { pub width: usize, pub height: usize, pub w: &'a [f64] }
pub fn psnr_weighted<A: Sample, B: Sample>(a: View<A>, b: View<B>, w: &Weights) -> Result<f64, Mismatch>;
pub fn ssim_weighted<A: Sample, B: Sample>(a: View<A>, b: View<B>, w: &Weights) -> Result<f64, Mismatch>;
pub fn diff_stats_weighted<A: Sample, B: Sample>(a: View<A>, b: View<B>, w: &Weights, lsb: f64) -> Result<DiffStats, Mismatch>;
pub fn equirect_coslat(width: usize, height: usize) -> Vec<f64>;
```

The weighted SSIM averages the SSIM map over window centres with their weights. Masks come from
`render::seam::band_weights(rig, view, size, inner_deg, outer_deg)` and `lens_coverage(rig, b,
view, size)`, per output pixel in f64. **Self-tests:** all-ones weights reproduce `psnr` and `ssim`
exactly; an error planted at weight 0 changes nothing, and at weight 1 lowers the PSNR by the
computed amount.

### 8.2 The seam signature

**Strips.** In the rig frame the seam is the plane z = 0. A strip pixel (φ, ε) is the direction
d = (cos ε cos φ, cos ε sin φ, −sin ε): φ runs around the seam (0 right, 90° the zenith, 270° the
nadir), ε is the angle off the seam towards the front lens. `strips(rig, [planes; 2], spec)` renders
the band |ε| ≤ 8° twice, each lens alone with its parallax-corrected ray, through the CPU
reference's trilinear footprint. The band stays inside the X5's ±10° overlap with room for the
mask margin. Pixel scale: in Tier 1 the source's own scale at the seam (3.81 px/° across at 768²);
in Tier 2, 8 px/°, with shifts reported in source pixels.

**Shifts per bin.** `bin_shifts(&strips, spec) -> Vec<BinShift>` works in 72 bins of 5° in φ. Each
bin finds a coarse shift by NCC over ±3° (enough for the 2.2° focal control), refines it with
three Lucas–Kanade steps on patches normalised for gain and bias, and keeps the 2×2 normal matrix
as the shift's information, so texture along a single line (a horizon, a fence) gives
information across the line and none along it, rather than a false shift (the aperture problem).
Samples above 0.95 or below 0.01 are left out, and a per-channel median log ratio is kept for the
photometric part.

```rust
pub struct BinShift { pub phi_deg: f64, pub across_deg: f64, pub along_deg: f64,
                      pub info: [[f64; 2]; 2], pub ncc: f64, pub log_gain: [f64; 3], pub valid: bool }
```

**The signature.** `signature(&bins) -> Signature` is a least-squares fit weighted by each bin's
information: across(φ) = **a0** + a1 cos φ + b1 sin φ + a2 cos 2φ + b2 sin 2φ and along(φ) = **c0**
+ c1 cos φ + d1 sin φ, plus the rms of what is left, the number of valid bins, the median NCC and
the photometric log gains. On near scenes it can add a q per 15° sector, which soaks up depth that
varies with azimuth and, with it, 93 % of a relative tilt (8.4).

| Term | What produces it | What tells the causes apart |
|---|---|---|
| a0 (across, uniform) | focal scale (Q4); uniform-depth parallax (q, and with it the tz sign); distortion modelled wrong in θ (radially symmetric, so uniform across at θ ≈ 90°) | parallax ∝ q, scale is the same at every depth: take 14 (q ≈ 0) isolates scale; with the scale fixed, clip 8's q and its sign give tz (8.6) |
| a1, b1 (across, first harmonic) | relative tilt; centre offsets; the Euler class; V3 against V6; V6's tangential and prism terms (Q5); the binding reversed or the tracks swapped (a tilt of twice the lenses' angle difference along the turn axis, 3.4); a lens late under a pan or tilt | c1/d1: a centre offset moves points along as well as across, 90° out of phase, a tilt only across (3.3); the rest by scoring whole candidates with the stored centres held. Equal offsets of both centres are a pure tilt, so only the centres' difference can be told from one (8.4); a lens late scales with the frame's turn rate (4.3) |
| a2, b2 (across, second harmonic) | fx ≠ fy | the residual between candidate readings |
| c0 (along, uniform) | relative roll; a lens late under a turn about the lens axis | a lens late scales with the frame's turn rate (4.3); a roll does not |
| c1, d1 (along, first harmonic) | the centres' difference; the binding's swapped centres; Q5's tangential and prism terms (most of their 12 to 33 px, 3.4) | their predicted fields per candidate |
| rest rms | depth varying with azimuth; the non-rigid part of rolling shutter | the per-sector q; rolling shutter scales with the turn rate, so stage F uses frames at rest (8.4) |
| median NCC < 0.5 | the turn wrong or left out; a gross Euler error. The tracks swapped do not collapse it: they are a common turn plus a tilt of up to 2.4° [amendment 5: 3.25° on Pat's V6, about 3.7° in Tier 1's rig, 28 of 72 bins past the search], inside the ±3° search (a1/b1 row) | gross failure: NCC collapses |
| log gains | exposure and white balance | geometry is invariant to gain, since patches are normalised |

Brown's p1 and p2 at radius r give a first-harmonic field (3r²(p1 sin φ + p2 cos φ) across, r²(p1
cos φ − p2 sin φ) along), and V6's p′ and s terms do too [C]. So Q5 lands on the first harmonic, as a
centre offset would: within a band of ±8° the r² scaling barely changes. But 8.4 judges every
reading with the stored centres held, and then the readings stay far apart: against `RadialOnly`,
the `V6Reading` values {D6D5 with extension, D9 Interleaved}, {D5D6 with extension, D9 ByAxis} and {D5D6, D7 ByAxis} (6.1) move a seam pixel by up to 15.5, 33.0 and 20.1 px on lens 0 and 11.9,
20.5 and 17.5 px on lens 1 at 3840², 12 to 32 px of it along the seam, and they differ from each
other by 20 to 36 px [C]. Parallax never moves points along the
seam, so clips 8 and 10 can already rank them (8.6). "Not measurable" is kept for readings whose
predicted fields differ by less than the floor.

### 8.3 The attribution matrix and the instrument's own tests

`seam_signature_attributes_planted_errors` (Tier 1). Each geometric and photometric control of
4.2 is planted. Most need no new images: the error goes into the model used to unwrap one rendered
pair; depth, motion and gains need re-rendered pairs. For each control: (1) **predict** the shift
field point by point in f64, each seam sample through the truth's inverse and the model's forward,
with no images; (2) **measure**: the image-based estimator must match the prediction within 0.05 px
rms; (3) **attribute**: the dominant term must be the one step 1 predicts, and every other term must
stay under max(0.03°, 15 % of it), except the pairs the geometry couples (a centre offset, and with
it the tracks swapped, lands on a1/b1 and c1/d1 together, with the predicted ratio). The predicted
term is not always the obvious one: lens 1 a frame late while the rig pans at 10°/s about +Y is a
rigid 0.33° turn about +Y and lands on a1; the tracks swapped land on a1/b1 and c1/d1, never on c0
or an NCC collapse (3.4). This one test proves that the
instrument measures what the geometry predicts, that the terms separate where they can, and that
each control is detectable. Its renders come from the binary's cache (7.1), and it is costed with rung 1 in 19.6.

**Self-tests:** a pure shift planted by resampling one strip comes back within 0.02 px; swapping
the strips flips every term's sign; gains on a strip leave the geometric terms under 0.005°; a
textureless bin is marked invalid, never zero. The round trip proves self-consistency only, and
says so wherever it is cited; only rung 8 speaks for the real camera.

### 8.4 The fit (`render::seam::fit`)

**Candidates** are `Geometry` values (6.2). **Stage G, gross,** on 480² luma, through `sphere::rig`
directly with bilinear samples: every binding × turn axis × roll offset × `EulerConv` without the
roll offset (2 × 2 × 4 × 288 = 4608), less those whose lens_from_rig_0 without S (6.2) puts block 0's lens more than 5° from −Z, so the filter is the same under either binding and either `front_track` (2304 remain with Pat's
angles; each one dropped is an exact twin of a kept one or does not put the lenses back to back, except 256 that are back to back with lens 0 sideways and predict relative rotations 0.27° from every kept one,
6.2 [C]), scored by the band NCC over about 20,000 samples per frame,
under V6 `RadialOnly` (480² cannot see V3 against V6). Candidates within 0.8 × the best score
survive. About a minute on 4 cores in release [G]. Binding is searched jointly with the Euler
convention because under some readings swapping the blocks' rolls is a common rotation the seam
cannot see, so deciding it first could lock in the wrong one.

**Stage F, fine,** at full resolution through the CPU reference strips and the signature, for each
surviving class and for V3 and each V6 reading, on frames at rest only: frames in which lens 0
turns by less than 0.02° from one frame to the next, as the signature of lens 0's strip against
itself a frame later measures it (M3 does not read record 3). A lens late by Δt under a turn ω is
a rigid relative rotation ωΔt (3.4), so on moving frames a sub-frame offset or rolling shutter
would bias the rotation. Free parameters: the relative rotation (3), a common focal scale (1), the
relative centre (2; lens 0's centre is held as the gauge: the centres' difference shows along the
seam, and their sum is indistinguishable from a relative tilt, at 0.0375° per canvas px [C]) and q,
bounded by the take. On take 14, q is the ground under the tripod as a plane, q(φ) = max(0, −sin e)/h
for a seam point at elevation e, measured from the level the horizon gives rather than from the rig's own axes (a 5° roll taken as level, which the usable-take rule allows, puts 0.05° on a1, the whole of stage J's tolerance [C]), with h Pat's tripod height (SAMPLES.md take 14,
`samples-roles.toml`) and the far field at q = 0, since a uniform q is the scale's a0; h is also
freed as a check. Left unmodelled, that ground puts 0.4° on a0 and −0.6° (12 px at 3840²) on b1
with 30° to 50° around the nadir left out, and still −0.23° (4.5 px) with 81° left out [C]. On clips 8 and 10, q is
free in [−1, 3] m⁻¹ per 15° sector, with the scale fixed. Every take leaves out the bins within 30° of the nadir (the tripod). Where the nadir lies, for these bins and for the ground model, comes from the up-and-down rule (8.6), run on stage G's best class before stage F: twins differ by a common quarter turn about Z (6.2), so until `upright` is set a member's own rig frame can put φ = 270° a quarter or half turn from the tripod. Levenberg–Marquardt with a Huber loss at 0.5 px, hand-written: a 6×6
solve on take 14 (7×7 with h), and on clips 8 and 10 a 5×5 solve with the 20 sector q that keep bins profiled out (24 less the 4 within 30° of the nadir)
(each is linear in its bins' across shifts, so it is solved in closed form at every step). Stage F
returns its information matrix (JᵀWJ, after the profiling), each parameter's standard error from
it, after dividing JᵀWJ by the weighted residuals' mean square (each bin's normal matrix gives its information only up to the image noise's variance, so without it the standard error is not in degrees), and the spread over 5 disjoint frame sets; σ is the larger (the noise floor below). A direction
of the relative rotation whose σ exceeds the spacing of the competing predictions along it is
reported as undetermined. Wherever q is free per sector (clips 8 and 10, and 8.5's R = 1.5 m case), both tilt directions are undetermined by rule, whatever σ says, and a `Fitted` outcome there keeps the best class's predicted tilt: σ measures noise, not the sector model's bias. A plane wall 1.5 m to one side, whose q varies inside each sector, puts 0.6° on the profiled tilt, while the tilt's σ is 0.006° to 0.07° for 0.05 to 0.5 px of noise a bin [C]. The sector q also absorb 93 % of a
0.3° tilt and leave 0.015° (0.3 px at 3840²), and the tilt's standard error is 12 to 17 times what
it is with q held [C]. **Binding, V3 against V6 and the V6
reading are judged with the stored intrinsics and centres held**, in stage G and J, never on stage
F's residuals: F frees exactly the parameters a binding swap exchanges, so its residuals would
come out nearly equal.

**Stage J, judge,** on a stage-F fit with both centres held at their stored values and only the
rotation free (with the scale and q as above): the stored angles and centres come from one
calibration, and a held lens 0 centre that is wrong by 1.3 canvas px would otherwise use up the
whole 0.05° [C]. Each `EulerConv` in a surviving class predicts a relative rotation from the two
stored triples; those within max(0.05°, 3σ) of stage F's in every direction stage F determines
form one **equivalence class**, and the report names the undetermined directions. Members that
also agree within 0.05° in the undetermined directions render the same; a class whose members differ there
settles only what they share (8.6, Q6). Twins (6.2) are one class, and the class is what is
reported. If none predicts it, the
outcome is `Extrinsics::Fitted` with `Status::Fitted`, so a convention outside the space lands as
a measured rotation, never as a wrong "settled" value.

**The decisiveness rule.** A question is settled when all of these hold:
1. the best class's residual is ≤ 3σ plus the parallax allowance (0.18° on take 14);
2. the runner-up class's residual is ≥ max(2 × best, best + 5σ, best + 0.3 px at 3840²);
3. the same class wins on at least 4 of 5 disjoint frame sets;
4. the same class wins on a second scene where stage F's information matrix determines the
   question: for clip 8, clip 10's frames at rest after a turn, or take 14; for take 14, its second
   heading (question 1), or clip 10 where it determines the question. Frames of one tripod take differ only by sensor and codec
   noise, so condition 3 alone is not independent evidence; condition 4 is.

Otherwise the question stays open, with its numbers, in the slice note and insta360.md. **The
noise floor** σ of each term or parameter is the larger of its standard deviation over the 5
disjoint frame sets and its standard error from stage F's information matrix, and never under
0.05 px at 3840² (0.0026° across, 0.0017° along). The frame sets take 10 frames spread over
different GOPs, keyframes and mid-GOP frames alike (`--frames 0:300:30` spans five 60-frame GOPs),
of a still tripod take (take 14; clip 8 until then), and in Tier 1 of a camera-like synthetic
`.insv` coded with an IDR every 2 frames, so that its 10 frames a geometry (19.6) span five GOPs, a keyframe and a P frame in each; at the 60-frame GOP 7.2 would give it, all 10 would sit in one. Both figures measure noise, not the bias that scene content gives the estimator, so the
report puts each term's spread between clips 8, 10 and 14 beside σ.

**Refinement.** With the convention fixed, the stage-F deltas (rotation, scale, relative centre)
are what the calibration would need. On take 14 they should be within the floor. They are never
applied silently: they become a suggested tune that Pat or an agent may apply, or, on a redirect,
the unit's own calibration (8.7).

### 8.5 Validated before it is trusted

`fit_recovers_planted_geometry` (Tier 1, render) renders, through `synth::lens` at 768² with
camera-like noise and libx265 at CRF 23, the X5-like rig on `SeamLines` under 2 seeded planted
geometries: one at R = ∞ with a ground plane 1.5 m below the rig, one at R = 1.5 m. The candidates
are the planted one, its hard neighbours (the binding swapped, A against C, the other V6 readings,
its twins, and Euler classes that differ only in the small angles, among them one that differs
only in tilt and one that differs in relative roll) and 24 random ones. Each expected verdict below
is a `must_fail` control on the rule, so a rule that always settles, or never does, fails:

- **R = ∞:** the planted class, the binding, the reading and the canvas map win under conditions 1
  to 3 of the decisiveness rule, with the scale within 0.1 %. With the ground model switched off,
  b1 carries the ground's bias (about 0.6°, 12 px at 3840² [C]) and the planted class no longer
  settles.
- **R = 1.5 m, q free per sector:** the gross class, the relative roll, the binding and the reading
  win and the sectors' median q is within 10 % of 1/1.5 m; the tilt-only neighbour stays in the
  planted class's equivalence class (the fine class open), and the roll neighbour is separated.
- **f × 1.012:** Q4 picks the other reading. **Lens 1 yawed 0.5°**, with no candidate predicting
  within 0.3° of the result (the test checks): `Extrinsics::Fitted` with `Status::Fitted` and the
  0.5° in the refinement, never a settled class.

It covers conditions 1 to 3, the `Extrinsics::Fitted` branch and Q4's settled branch, in about
15 s (19.6); condition 4 and the other redirect branches are `fit-matrix`'s. `cargo xtask
fit-matrix` (release, about 15 minutes on 4 cores [G]) [amendment 11: `--dev`, 1124 s, about 19
minutes] runs the 6 seeded geometries over the whole space, each at R = ∞ in two headings (the
scene turned 90° about +Y, as take 14's second heading) [amendment 11: a half turn about +Y] and
at R = 1.5 m, so condition 4 is exercised, and these truths with their expected verdicts: a
relative rotation 0.3° from every prediction gives `Extrinsics::Fitted`; a scale of 1.006 at R = ∞
gives `CanvasMap::Fitted`; d5 to d12 = 0 gives Q5's "not measurable"; a binding swap planted where
it is a common rotation (the blocks equal but for their rolls, the roll about the lens axis) gives
"indistinguishable"; a KB-rendered lens fitted as Mei, with vignetting, leaves no class settled or
takes the residual-floor redirect; lens 1 half a frame late with a 21 ms rolling-shutter readout,
the rig panning at 10°/s between rests, keeps the planted verdict on the frames at rest, and on the
moving frames comes out open or reports the half frame within 0.1 frame (4.3's regression). Its
report goes in the note of any slice that touches the fit, and it is part of the push rule (4.1
rule 6) for any slice that touches `render::seam`, `sphere::rig` or `synth::lens`.

### 8.6 The rules for Pat's takes, fixed before they arrive

Residuals are in px at 3840² (19.0 px/° across, 30.0 along). σ is from 8.4.

| Question | Data | Settled when | Redirect when |
|---|---|---|---|
| Usable take | take 14 | ≥ 12 of the 18 bins within ±45° of each side (φ = 0° and 180°) valid, with bins within 30° of the nadir (the tripod) left out and the ground modelled (8.4); the horizon within 5° of level; after the ground model, no 15° sector's across residual exceeds 0.18° (3.4 px, the parallax of something at 10 m); both headings present (question 1); Pat's note gives the tripod's height and says nothing stood nearer than 10 m | Pat gets a re-take request that says what was missing |
| Gross | take 14; clips 8 and 10 for M3.6's entry | the best stage-G NCC ≥ 0.6 | **kill**: M3.12 stops for a design note on the lens frame, and the real-seam gates wait; every other slice carries on with synthetic rigs and the provisional entry. On clips 8 and 10 (M3.6): the placeholder stays, with `stitchable: false` (5.3), and the design note starts then |
| Q2a, screen side | take 15 | one track's mean luma over 0 to 2 s is under 30 % of its mean over 3 to 10 s, and the other's is at least 80 % | neither or both: Pat redoes take 15 |
| Q2b, binding | clips 8 and 10, then take 14 | the decisiveness rule on the joint stage-G and J search, intrinsics held; on clips 8 and 10 through the swapped centres' along-seam part, since the binding's tilt is undetermined there (3.4) | indistinguishable: keep `Reversed`, with "indistinguishable at the seam" as evidence |
| Q4, scale | take 14, with 8.4's ground model and the far field at q = 0 | stage F's scale is within max(0.25 %, 3σ) of one reading (C = 1; A and B = 5376/5312 = 1.01205) and ≥ 5σ from the other, with the correlation between scale and tilt in stage F's covariance under 0.9 in size and the fitted tripod height within 10 % of Pat's. The 0.25 % covers the parallax left beyond 10 m (0.18°, about 0.10 % [C], which biases the fitted scale high, towards A) | between or beyond: `CanvasMap::Fitted {scale}`, kept in this unit's profile (8.7) |
| Q6, Euler class, turn axis, roll offset | clips 8 and 10 for the gross class and the relative roll; take 14 for the fine class (the tilt) | the decisiveness rule holds for one class, judged in the directions stage F determines (8.4), and every stage-G candidate whose predicted relative rotation lies more than 10° from the best's scores at most half the best NCC (with Pat's V6 angles the kept candidates' predictions, both bindings together, lie within 2.49° of each other or 178.7° or more apart, so a 2° cut would put fine neighbours 2.0° to 2.49° away, 5 to 9 px at 480², under the halving test [C]); nearer ones, twins included (6.2), are stage J's. The fine class settles only where its members agree within 0.05° in every direction, so on clips 8 and 10 only the gross class and the relative roll can | none: `Extrinsics::Fitted`. Several (twins, or members that differ only where the take determines nothing): the simplest member, with `upright` from the up-and-down rule, and the class and its open directions recorded |
| Q5, V6 reading | clips 8 and 10 on the along-seam terms (centres held, the rotation's c0 free), then take 14 | the best `V6Reading` value lowers the median residual against `RadialOnly` by ≥ 0.3 px and wins over the other 20 under the decisiveness rule (other values beat `RadialOnly` too: 2 to 9 of them for each sourced reading on Pat's V6 numbers [C]) | no listed reading fits (the best one's residual is above the residual floor): the best reading, recorded as "no listed reading fits, residual N px", and the residual-floor branch; "d5 to d12 not measurable at the seam on this unit", with `RadialOnly`, only when the readings' predicted fields differ by less than the floor |
| V3 or V6 | take 14, centres held at the stored values | one is lower by ≥ 0.3 px under the decisiveness rule | V6, the one field 136 = 4 marks in use |
| tz sign | clip 8, after Q4 | with the scale fixed, the sign under which the sectors' median q lies in [0.4, 1.0] m⁻¹ [amendment 7: M3.6 replaces the sign by a translation convention {as stored, camera centre −Rᵀt}, keeps the negated t as a must_fail control and restates this rule for the two; F021] (the wall at about 1.5 m is 0.67); the other sign gives q < 0 | neither: the translation is fitted. Before Q4 is settled: `AsStored`, the physical prior |
| Residual floor | take 14 | the best median residual is ≤ 1.5 px (0.08°) | an own calibration that also frees each lens's scale and ξ (8.7) |
| Up and down | take 14, clip 10 frame 0 | exactly one of `upright`'s four quarter turns (6.2) puts the stitched horizon within 5° of the equator with the upper hemisphere's mean luma above the lower's, and that one is stored; and, if Pat agrees (question 2), record 2's thumbnail registers within 1° of identity under it | none or several: `upright` stays 0, recorded as open; a disagreement between the two checks goes into the slice note |

**Before takes 14 and 15 arrive,** M3.6 runs the same rules on clips 8 (the wall), 9 (handheld,
fast turns, for the lens-offset test) and 10 (tripod, slow turns), and records the result as
provisional evidence. The X5 entry takes from that run, where decisive, its binding, its V6
reading and its gross class: the turn axis, the roll offset and the Euler class up to twins and to
the tilt directions clips 8 and 10 cannot determine (8.4). Within the gross class it uses the
simplest member that fits the relative roll, with `upright` from the horizon rule, and records the
fine class as open until take 14. Q4 cannot be settled there and stays C [G] [amendment 7: M3.6
ranks A against C on clip 8 by the sector q's at the stated depths, tz held `AsStored`; F017].

**M3.6 always writes an entry.** Where a rule is not decisive on clips 8 and 10, the entry takes
that row's redirect value, or the best stage-G and F candidate where the redirect needs one,
with evidence such as "best of N, not decisive". 5.3's identity placeholder outlives M3.6 only
when the gross rule fails there.

### 8.7 The redirect: an own calibration

If a rule redirects, the fit's numbers become data: `CanvasMap::Fitted`, `Extrinsics::Fitted`,
and, on the residual-floor branch, a scale and ξ for each lens (`radius_scale` and a ξ delta in the
tune). They live in the camera's profile (17); projects copy them with `Status::Fitted`, and the
evidence names the take and the report. The renderer, the schema and the pane don't change. A
Studio export is never fitted to.

### 8.8 Outside checks

- **Record 2's thumbnail** is the camera's own 1280×640 stitched equirect (insta360.md:58-61,
  [reported] for the X5; M3.2's reader decodes it and checks its layout). A rotation fit between
  our stitch at frame 0 and it says which way the camera calls up and forward, and catches the turn
  axis and gross Euler errors at about 0.2° [G] [amendment 11: it runs at frame 0 of clip 8, which
  stands still, holds the twist about the vertical within 1° and prints the tilt unjudged, since
  the camera levels its stitch by gravity; it doesn't hold up and down]. It is pixels the camera
  wrote into Pat's file, not vendor code, but it is the vendor's stitch, so its use is Pat's call
  (question 2); it checks and is never fitted to, and the horizon-and-sky rule (8.6) settles up
  and down without it.
- **Take 15:** the track whose mean luma falls is the screen-side lens. That settles the physical
  side for the default facing and the pane's names, not the binding, which the fit settles.
- **Handedness:** every lens frame has det +1 by construction, and the round trip's frame codes
  read wrong if mirrored [amendment 8: not built; F026's mirrored truth instead]; on Pat's footage,
  the text on clip 8's wall must read left to right.

### 8.9 The `rig-fit` tool

`cargo run -p spherecut-cli --features fit --bin rig-fit --release -- <insv> --frames 0:300:30
--kind open|wall|turn|cover --json out.json` is a feature-gated developer tool, as timeline-proto
was (D53). It decodes in software through `Still::open_pair`, builds candidates through camera,
calls `render::seam::fit`, and prints the ranking, the classes, σ, the directions stage F leaves undetermined, the rules that fired and the
refinement; each take's report goes in `docs/research/m3/fit-<take>.md` with its command. It runs
in the cloud (Tier 2c) in minutes.

## 9. Frame-locked pairs (`playback`, `media`)

Today the lenses agree by luck: `pick` takes each stream's latest Ready slot on its own, a stream
short of slots shows its frame as it arrives, catch-up is per worker, `check_end` looks at stream
0, and nothing checks that two keyframe landings match (section 2). An all-or-none present on top
of those parts would freeze the view whenever one lens lags (the group base, below). The lock group
keeps three promises: a pair is never mixed; a time both lenses hold always exists, so the view
goes on; and memory stays bounded when one lens is slower than the other:

- **Open.** `Player::open_locked(path, streams: [usize; 2], lock: LockSpec)` sits beside
  `open_streams`. The timing comes through the backend, so tests can plant it: a new trait method,
  `MediaBackend::track_timing(path, stream) -> Result<Option<TrackTiming>, MediaError>`, `Ok(None)`
  for a track with no tables. It has no default body, so the compiler finds every backend that must
  answer it. Every backend that wraps another passes it on (`GatedBackend`, `synth/src/fake.rs:601`;
  the `FaultBackend`s at `engine.rs:1499`, `app/tests/panes.rs:295` and `synth/tests/fallback.rs:100`;
  `SlowSecond`, `Slowed`, `Held` and `LavapipeBackend` in `engine.rs`) [F], and `SyntheticBackend`
  answers from its clip's rate, frames and keyint (`fake.rs:39-46`). A wrapper that answered `None`
  instead would refuse every lock with `"timing"` unseen: the `FaultBackend` test below would fail, and
  `never_blocks` (13.5) would pass with no lock formed. `FfmpegBackend` answers from P-TRK's `media::mp4::track_timing` for an MP4 track and
  `None` for any other container; the test backend of the Tests below answers with planted tables.
  `OpenJob::run` (`worker.rs:105`) reads it for both streams whatever the decoder preference (its
  probe, `worker.rs:227-232`, runs only under Auto, so it can't be the source [F]), and each worker
  adds its decoder's `VideoStreamInfo` once open. The pair locks if they agree on time base, start
  pts (after `LockSpec.offset`), constant rate, size, and `stts` and `stss` over the common prefix
  (`stss` is left out if P-TRK takes R2, where the later-landing seek below covers it). The frame
  count is not compared: a lens with fewer frames ends the pair (below). If they agree, a
  `LockGroup {members, until}` goes into `Shared`; if not, `PlayerEvent::LockRefused {field}`
  (`"timing"` for a track with no tables), and the app shows the raw view with a notice naming it.
  The presenter shows nothing of the pair until the group has formed or been refused.
- **Present.** `pick_pair(views, members, epoch, t) -> Option<[SlotId; 2]>` is a pure function: the
  largest T ≤ t at which every member has a Ready or Shown slot at exactly T, in clip time, with t
  the clock's time. A locked group shows all of its slots or none (if the second `try_show` fails,
  the first is given back) and never shows a frame as it arrives: that branch
  (`player.rs:1092-1101`) stays for unlocked streams, and the slot floor below keeps a locked pair
  from needing it. `PerfStats.unpaired_presents` counts presents at which the player's streams show
  different clip times, over every stream it shows, locked or not, so the lock-off control counts
  on the same terms. It goes into the overlay and the bench JSON beside `pair_wait` (how far the
  pair shown trails the clock) and `pair_resyncs` (below). It compares the slots' time tags, so it
  can't see a slot whose texture and tag disagree (a slot reused before its upload lands, a path-B
  image recycled); the tests read the textures back for that.
- **The group base.** Upload is per stream today: each stream's wanted list starts at its own
  frame at the playhead (`upload.rs:410-420`, `456-461`), every Ready slot not in it is freed
  (`upload.rs:366-375`), and the cache evicts the frame farthest behind the playhead first
  (`cache.rs:37-41`) [F]. So when lens 1 falls behind the clock, lens 0's frame at lens 1's time is
  freed or evicted, no common T newer than the pair on screen exists, and an all-or-none present
  would hold that pair while the clock and the audio run on. The lock moves the cache's playhead
  instead. The cache learns the group at open (`FrameCache::set_group(members)`) and keeps the
  time the presenter gives it, as today (`player.rs:1172-1179`, `cache.rs:684-701`). From that
  time t it derives, under the lock it already takes, the **group base** Tg: the largest T ≤ t at
  which every member holds a frame, worked out again whenever a frame goes in or t moves, so a
  paused pair still reaches the clock's frame. From a seek or a step (each worker's `set_playhead`,
  `worker.rs:503, 541`) until every member has landed or failed, and whenever no common time
  exists, Tg is t, and the pinned landings carry the pair. An older common time would deadlock a
  seek forward from play: a seek inserts its landing, waiting for room, before `land` pins it
  (`worker.rs:514-520`), so a lens holding frames past that time finds its landing past its window
  (`cache.rs:268-284, 395`) and waits, while the other lens lands and then waits with its next
  frame [F]; once both land, a common time can't vanish, since
  each member's frame at Tg is its current frame. The cache's rules (each stream's current frame,
  its window, eviction and back-pressure) and `FrameCache::playhead()`, which the upload thread
  starts each wanted list from (`upload.rs:345`), run from Tg instead of t. So each member's frame
  at Tg is never evicted, the faster lens decodes at most its window past Tg (held back to the
  slower one, with memory as bounded as today), and each member's Ready slots from Tg on stay in
  its wanted list. The upload loop goes by rank across the streams (`upload.rs:382-393`), so both
  frames of a pair go up before either member's next.
- **Catch-up.** One `until` per group, in `LockGroup`, and no member uses its own: today each
  worker retargets at its own instant (`worker.rs:716-743`), so two lenses would skip to different
  frames. A member whose newest frame is more than 2 frames behind the clock raises the group's
  `until` to the clock's time, but never past the newest frame that every other member holds;
  every member whose newest frame is before `until` catches up to it (`backend.rs:336-344`). Since
  `until` is a time the other members hold already, the frame the trailing lens hands out next
  always pairs. A leading lens that also trails the clock decodes every frame until the other
  reaches it: the pair can't run ahead of its slowest lens anyway. **At 8K catch-up skips no
  decoding.** Every frame of the 8K30 and 8K25 masters but the IDRs is a TRAIL_R reference picture,
  with no TRAIL_N (clips 1 and 2, both lenses) [F], so catch-up passes frames over but still decodes
  each one, and saves only their copy and upload. A lens below real time stays below it, and the
  pair runs at its pace, behind the clock by its lag: `pair_wait` and the drop counters show it,
  and the notice of the fallback rule below offers the proxy. At 5.7K60 and 4K120 every other frame
  is a non-reference TSA_N (clips 3 and 4) [F], so there catch-up can halve the decode.
- **Seeks and the end.** Exact seeks land both lenses on the greatest pts ≤ T (D29). If keyframe
  landings differ, the group seeks both exactly to the later one, and the clock takes the group's
  landing, not stream 0's (`player.rs:1261`). A seek or a step clears the group's `until`.
  `check_end` takes the smallest end, so a lens with fewer frames ends the pair. The player says so
  once at open (`PlayerEvent::LensShort {stream, frames}`, from the two counts), and the app shows
  "lens B has N fewer frames". M3.11's export ends at the same frame with the same warning (12).
  Drops count once.
- **The backstop.** The rules above keep a common time ahead of Tg while both workers decode. One
  state they can't rule out is a budget that shrinks mid-play (the recheck, `upload.rs:209-218`)
  and evicts a frame the trailing lens was catching up to. So if every member's worker is waiting
  for room in the cache while no common time after Tg exists, the group seeks both lenses exactly
  to the trailing lens's newest frame, without moving the clock, and counts a `pair_resync`. An
  exact seek of both always gives a common frame, so the view goes on.
- **Slots.** A locked pair asks for `MAX_SLOTS`, 6 (177 MB at 8K), whatever the setting (3 to 6,
  `slots.rs:54-56`), or 8 after P-LOCK's redirect. It needs at least 2 × members live slots, 4 for
  a pair. With 3, the pair on screen holds 2 Shown slots, one lens's next frame takes the third,
  and the other lens's never gets one, since the lock never shows a lens alone: M1's two-stream
  deadlock, which the as-it-arrives branch fixed. Live slots are the setting less the dead ones
  (`slots.rs:184`), and a slot the GPU has no memory for dies (`SlotDropped`,
  `player.rs:149-157`) [F]. When a death takes a locked group below its floor, the group unlocks
  with `LockRefused {field: "slots"}`, the app shows the raw view with a notice naming GPU memory,
  and the as-it-arrives branch applies again; today's rule (no more live slots than streams means
  the GPU is failing) still holds below that. Cache keys stay (stream, clip time). Path B's
  two-lens pool may reach about 707 MB (understand-media.md §3), which the bench records.
- **Fallback.** A hardware failure on one lens moves only that lens to software, in place, through
  media's fallback wrapper (`fallback.rs:1-12`, D14); the other lens stays on hardware. Reopening
  both would gain nothing: every X5 sample decodes bit for bit the same on VA-API, Vulkan Video and
  software, two software 8K decoders together run at 0.42× real time, and the healthy lens would
  pay a software exact seek of 3.7 s median at 8K (perf.md) [F]. The pair then paces to the
  software lens by the rules above, and one notice offers the proxy. A member that can't go on (its
  open fails, or `DecodeFailed` after any fallback, `worker.rs:405-419, 828-846`) refuses the lock
  with field `"open"` if the group hasn't formed, and otherwise ends the pair at its last frame, as a
  short lens does. Today a stream's `end` is set only at `NextFrame::End` (`worker.rs:660-670`), so
  without this rule `check_end` never fires and `pick_pair` holds the last pair while the clock and
  the audio run on. A `PerStream` read error on lens 1 mid-play tests it: the pair ends within
  `WAIT`, and its control, the rule off, neither ends nor shows a new pair within `WAIT`.

**Tests.** Tier 1 (playback, lavapipe) runs on a new test backend, `PerStream`, in
`tests/engine.rs` beside `SlowSecond` (`engine.rs:686`). It holds one `SyntheticBackend` a stream
and opens the one `req.stream` names (`SyntheticBackend` ignores it, `synth/src/fake.rs:136-142`),
each with its own frame count, keyframe interval, start pts and frame cost. The cost is charged
for every frame decoded, handed out or passed over, as at 8K. Its `track_timing` answers each
stream's tables, derived from its clip or planted, so no file and no M3.5 fault is needed. The
clocks are `ManualClock`s, and the frame costs a few milliseconds.

- `pick_pair`'s property at 100k (random slot states, epochs, times and failed `try_show`s: never
  a mixed pair, always the largest common T).
- `a_locked_pair_never_shows_mismatched_frames`, beside `two_streams_play_on_three_slots…`: lens 1
  2.5 to 3× slower than lens 0 with jitter, 64 seeds of random seeks, plays, steps, pauses and
  rates. At every present both presented slots are read back (`read_texture`, as `engine.rs:376`
  does, and the frame index `SyntheticBackend` writes into the first 8 luma bytes,
  `fake.rs:226-232`): the two must hold the same frame, and the frame their tags name, counted
  apart from `unpaired_presents`. After every seek and step both lenses land within `WAIT`. The clip is longer than the cache's 1 s window ahead (`player.rs:217`), and each seed seeks forward at least once while lens 0 leads, to a time past every frame either lens holds and more than 1 s past the pair on screen, where the old pair would still be the latest common time and lens 0's landing would lie past its window from it. **Its
  control**, the same run through `open_streams` with no lock, must count both tag and content
  mismatches above 0.
- `a_locked_pair_paces_to_its_slowest_lens`, on a 90-frame clip whose clock moves a frame every
  3 ms of wall time, so a case takes under a second [C]. Cases: lens 1 at 2.5 to 3× the frame
  period; both lenses slower than the clock (1.5× and 3×); and the first case with the cache budget
  halved mid-play. **The pacing rule**, after the first 30 frames: pairs presented are at least
  80 % of the frames the slowest lens hands out; the presented time trails that lens's newest frame
  by at most 2 frames once the frame has had one present to go up; play reaches the end; the
  content check above holds; and `pair_resyncs` is 0 but in the halved case. **Its control** is the
  lock with the group base and the group `until` switched off (a test-only `LockSpec` flag), which
  freezes and must fail the rule.
- Planted faults through `PerStream`'s tables: start pts apart by more than `LockSpec.offset`,
  rates that differ, no tables, and `stss` that differ (GOPs of 8 and 10) are each refused by name
  (under P-TRK's R2 the last locks instead, and both lenses land on the later keyframe). Lens 1 a
  frame short locks, ends at the shorter lens and gives `LensShort` once. A 2×64² two-track MP4
  from M3.1's writer (7.2) with the GOP fault is refused by name through
  `FfmpegBackend::track_timing`, so the file path is tested too.
- The floor: slots killed to 3, mid-play and mid-seek, through a test hook that fails slot
  allocations as `OutOfMemory`. The pair must end unlocked within `WAIT`, never stuck. **Its
  control**, the lock without the floor, must time out.
- `FaultBackend` (`engine.rs:1494`), forwarding `track_timing` to its `inner` `FfmpegBackend`, on a 2×64² two-track MP4 without the GOP fault, its plan on lens 1 only: the pair locks (no `LockRefused`), lens 0 stays on
  hardware, pairs keep coming under the pacing rule, and the notice comes exactly once.

Tier 2h on odin: `samples_lens_pairs_frame_locked`: 100 exact seeks land both lenses on one
frame, by pts and, on the 2×3840² perf clip, by corner code; real-time play of clip 9 (handheld,
where a mixed pair shows, unlike clip 8's still tripod take) and of the perf clip with 0
unpaired. On the perf clip a region readback of the corner-code blocks reads both presented slots
on every frame, and the codes must equal each other and the tags: the content check on path B and
its pool. `bench_playback_x5_raw` locked (P-LOCK); `zero_copy_pair_matches_copy`.

## 10. Stitching in the projection pass (`render`)

### 10.1 One entry point per source kind

The stitch runs per output pixel in the pass that draws the viewer and the export (PROMPT.md:65);
no intermediate equirect is made except for a 360 export, whose output is one. `fs_project`
(equirect) stays as it is. A new `fs_rig` draws a lens pair, and `fs_eac` follows in M3.18; they
share `ray_at`, `dir_at`, `sample_plane`, `srgb_eotf`, `dim_at` and `round_f16`. The pipeline key
becomes `(Filter, DebugMode, Pass, SourceKind)` (`project.rs:450, 510-532`).

**Why not an override `SOURCE`** in `fs_project`, as the risk and verification drafts had it:
wgpu-core 30.0.1 builds an entry point's resource interface when the shader module is created
(`device/resource.rs:2459`), from naga's analysis before override values exist, and naga counts
every global a function references, under any branch; `check_stage` then refuses a pipeline whose
layout lacks one (`validation.rs:1409`, `BindingError::Missing`) [F]. So with an override every
equirect pipeline would bind lens B's group and the rig. Entry points, as `fs_flat` already is,
keep the equirect pipeline and its layout exactly as today: the 24 goldens stay byte-identical
(the refactor's gate), and a naga test asserts that `fs_project`'s interface holds no rig global.

### 10.2 Bind layout

| Group | `fs_project`, `fs_flat` | `fs_rig` |
|---|---|---|
| 0 | the view uniform | the view uniform; `Rig` at binding 1 (`layouts::view_rig`, the target's `rig_group`) |
| 1 | the slot | lens A's slot (`layouts::source`, unchanged) |
| 2 | the sampler | the sampler; the caps uniform at binding 1 and the cap texture at binding 2 (`layouts::sampler_caps`, the media's caps groups; caps off and 1×1 transparent until M3.20) |
| 3 | none | lens B's slot, in the same layout |

The rig uniform (336 B) belongs to `LinearTarget`, beside `view_uniform` and `view_group`
(`project.rs:303-304`), and `record` writes it as it writes the view uniform. A bind group fits
only a pipeline whose layout at its index matches, and `view_group` is made from `layouts::view`,
binding 0 alone (`layouts.rs:73-78`, `project.rs:353-360`), which every pipeline's group 0 is
(`project.rs:527`) and `draw` binds (677) [F]. So each target also makes `rig_uniform` and a
second group-0 bind group, `rig_group`, from a new `layouts::view_rig` (the view uniform at 0, the
rig at 1), when it is made; `draw` binds `rig_group` for `SourceRef::Rig` and `view_group`
otherwise, so `fs_project`'s layout stays as it is (10.1). Every target carries both, 336 B and one
bind group: the viewer's, the overview's, `StillRenderer`'s, the export's and Measure seam's.
In group 2 the rig would need four bind groups per rig buffer, one per sampler variant
(`project.rs:452`). **The cap texture** belongs to the media, not to a target, so it is not in
group 0, where every target's group would be remade when a cap PNG loads. It goes in group 2
beside the sampler, with the caps uniform (each pole's mode, cap, edge and rotation):
`layouts::sampler_caps` serves `fs_rig`, `fs_eac` and `fs_project_caps` alike. A media with caps
owns its four groups, one per sampler variant, made once when its PNG loads (18.3) and passed
through `SourceRef` from M3.20; `Projector` keeps four defaults (caps off, a 1×1 transparent
texture) for every other source. `fs_project` and `fs_flat` keep `layouts::sampler`. Slots keep the
bind groups they get at upload, so the DMA-BUF and path-B uploads don't change. Group 3 is the last
of wgpu's default four (`gpu.rs:462-465` keeps the defaults); nothing later needs a fifth, since M4's
stabilisation rotation goes in the view uniform and M7's LUT joins group 2. `fs_rig` uses 7 of the
16 sampled textures a stage allows.

### 10.3 The WGSL

```wgsl
struct Lens {
    rot: array<vec4<f32>, 3>, // rows of lens_from_rig; w unused
    centre: vec4<f32>,        // c_b − o in metres; w = cos θ_max
    focal: vec4<f32>,         // fx, fy, cx, cy in the slot's uv (canvas map, rect and tune folded in)
    radial: vec4<f32>,        // k1..k4
    tan: vec4<f32>,           // k5, ξ, p1, p2
    ext: vec4<f32>,           // p1', p2', s1, s2
    prism: vec4<f32>,         // s3, s4, texels per radian at θ_max, KB base (0..3, when model = 1)
    gain: vec4<f32>,          // linear RGB gain
};
struct Rig { lens: array<Lens, 2>, q: f32, feather: f32, margin: f32, model: u32 }; // model: 0 Mei, 1 KB
@group(0) @binding(1) var<uniform> rig: Rig;

fn lens_uv(l: Lens, d: vec3<f32>) -> vec3<f32> {  // uv in its slot, and cos θ
    let p = normalize(d - rig.q * l.centre.xyz);
    let v = vec3<f32>(dot(l.rot[0].xyz, p), dot(l.rot[1].xyz, p), dot(l.rot[2].xyz, p));
    let m = v.xy / (v.z + l.tan.y);               // Mei; ξ > 1 keeps the denominator ≥ ξ − 1
    let r2 = dot(m, m);
    let rad = 1.0 + r2 * (l.radial.x + r2 * (l.radial.y + r2 * (l.radial.z + r2 * (l.radial.w + r2 * l.tan.x))));
    let p1 = l.tan.z + l.ext.x * r2;
    let p2 = l.tan.w + l.ext.y * r2;
    let xd = m.x * rad + 2.0 * p1 * m.x * m.y + p2 * (r2 + 2.0 * m.x * m.x) + r2 * (l.ext.z + l.ext.w * r2);
    let yd = m.y * rad + 2.0 * p2 * m.x * m.y + p1 * (r2 + 2.0 * m.y * m.y) + r2 * (l.prism.x + l.prism.y * r2);
    return vec3<f32>(l.focal.x * xd + l.focal.z, l.focal.y * yd + l.focal.w, v.z);
}
```

`rig.model == 1u` replaces m with base(θ_d(θ))·v.xy/|v.xy| (KB, `rad` = 1), where
θ_d = θ(1 + k1θ² + … + k5θ¹⁰) and the base comes from `prism.w`: 0 equidistant θ_d, 1 equisolid
2 sin(θ_d/2), 2 stereographic 2 tan(θ_d/2), 3 orthographic sin θ_d (masked where θ_d > 90°, where
it folds), as `Lens::radius` does (`fisheye.rs:52-60`). It keeps the same tangential and prism
terms; the branch is on a uniform. `dfish_kb_rig` renders the KB rig under each of the four bases
against the CPU reference, so its control (equidistant read as equisolid) can fail through the
shader. **For each lens b:** the gradient from the four ±½ px
rays that `fs_project` already casts (`project.wgsl:181-182`), projected through the same lens,
gives λ through `lod(g, size0)`, and `sample_plane` samples with that explicit gradient
(`project.wgsl:163`). Fisheye uv has no wrap, so there is no seam spike. The mask is cos θ ≥
cos(θ_max − margin · 2^λ / texels per radian) and a **frame term**: uv in [e, 1 − e]² with e =
margin · 2^λ / the slot's side in texels, so no footprint reaches the slot's edge, where the clamp
would repeat edge texels. On Pat's V6 numbers the frame cuts the circle at 99.1° to 103.1°, by edge
and map [C] (θ_frame, 6.1), inside the reach of the strips (98° plus tilt and parallax), of a wide
feather and of a lens drawn alone. The CPU weights (6.2), `lens_coverage` (8.1) and the strips
(8.2, which mark samples outside invalid, never clamped) apply the same term, and Measure seam
draws its strips through it. `dfish_mask_margin` also draws lens 0 alone with θ_max at 104°,
past its frame edge, with the frame term off
as its control. The feather is w = 1 − smoothstep(π/2 − h, π/2 + h,
acos(cos θ)); a lens with w = 0 isn't sampled. Each lens uses its own slot's matrix and EOTF, then
its gain in linear light. The result is (w0 rgb0 + w1 rgb1)/(w0 + w1), black where both are 0,
then `dim_at` and `round_f16`. WGSL can't index textures, so lens A and lens B are two call sites
of one `sample_plane` that takes the textures as parameters. **`DEBUG_MODE = 1`** (implicit
derivatives, a negative control) needs uniform control flow, and naga 30 does not catch a
`textureSample` under a non-uniform branch through a call, so in that mode both lenses are sampled
outside the branch. New debug modes: 4 and 5 draw lens A or B alone (Measure seam's strips, the
goldens), 6 the weights (red w0, blue w1), 7 the seam difference (|lin0 − lin1| × 8 where both
cover).

### 10.4 `Projector`, `StillRenderer` and the reference

- **`Projector`:** `pub enum SourceRef<'a> { Equirect(&'a GpuFrame), Rig { lenses: [&'a GpuFrame;
  2], rig: &'a RigUniform } }`; `record` and `record_rows` take it (callers: viewer, still, blur);
  `draw` (651-685) binds group 3 for a rig. **`render::rig::pack(&Rig, [SlotGeom; 2],
  gains: [[f64; 3]; 2]) -> RigUniform`** (bytemuck, f32) is the only place the CPU's f64 rig
  becomes the shader's. The gains are the frame's (`Gains::at`, 11.1), since the rig holds none
  (6.2).
- **`StillRenderer`:** `slots: [Option<GpuFrame>; 2]` (179, 465). Its five public entry points,
  `render` (326), `render_blurred` (350), `render_yuv` (374), `render_imported` (395) and
  `render_copied` (417), all call `render_from` (435), which takes one `frame` and one private
  `Source` today (`Bytes`, `Imported` or `Buffer`, 690-697) [F]. `render_from` takes
  `SourceFrames<'a>` in their place: `One(LensFrame<'a>)` or `Pair { lenses: [LensFrame<'a>; 2],
  rig: &'a Rig, gains: [[f64; 3]; 2] }`, where `LensFrame { frame: &'a dyn VideoPlanes, from:
  PlaneSource<'a> }` and `PlaneSource` is that `Source`, made public. So each lens reaches its own
  slot by its own path, both upload before the draw, and `pack` gets both slots' `SlotGeom`.
  `render_blurred` and `render_yuv` take `SourceFrames` where they took `frame`; `render`,
  `render_imported` and `render_copied` stay one-frame wrappers that build `One`, so their callers
  don't change. `opts.flat` (the coded picture) with a `Pair` is `Invalid`; `frame --lens` and
  look's `raw` mode pass `One`. Blur records each view through `record` (`still.rs:539-558`), so
  flat and 360 outputs and blur stitch through `SourceRef::Rig`; the overview uses `record` with
  `ViewParams::equirect(IDENTITY)`.
- **Callers.** `frame`, `look`, `compare` and `sequence` reach the GPU through `agent::still`'s
  `render`, which calls `render_copied` (path B), `render_imported` (DMA-BUF) or `render_blurred`
  (the bytes), never `render` (`agent/src/still.rs:984-1000`) [F]. For a pair it calls
  `render_blurred` with a `Pair` whose lenses come the same way: two `copy_out`s under path B, two
  `import`s under `--zero-copy`, the frames' bytes otherwise; with no GPU, `reference::render_rig`.
  The export calls `render_yuv` (`export/src/pipeline.rs:1040`) with a `Pair` of its held frames,
  and M3.11b with `PlaneSource::Buffer` or `Imported`. **Test** (Tier 1, lavapipe):
  `a_pair_renders_alike_on_every_upload_path` draws one pair with each lens's planes as `Bytes`, as
  a `Buffer` and as `Imported` textures the test makes (`in_buffer` and `on_gpu`,
  `tests/upload.rs:1502, 688`), mixed between the lenses too: byte-identical. Its control, the
  lenses' buffers swapped, differs. On real decoders it is rung 7 on odin:
  `zero_copy_pair_frame_matches_the_copy`, beside `zero_copy_frame_matches_the_copy`
  (`cli/tests/tier2_frame.rs:492`), on the synthetic `.insv` under VA-API and Vulkan.
- **`reference::render_rig(lenses, rig, gains, view, size, opts) -> ImageF64`** mirrors 10.3 in f64: a
  `Source` per lens (`reference.rs:203-216`), a footprint from each lens's projected ±½ px rays
  (generalising `footprint`, 278-296, not `uv_footprint`, 59-69), the blend in `shade` (322-364)
  before rounding, and debug modes 4 to 7, so the instrument's strips have the GPU's shape. The
  naga tests (`tests/pipelines.rs:116-118`) gain `Rig`'s offsets and 10.1's interface check.

### 10.5 Goldens (D32's rules)

Each row's manifest records the calibration hash, the geometry, the gains, R and both lenses'
FNV-64, so a changed calibration reads as a changed source. The existing 24 rows must stay
byte-identical.

| Row | Check | Control (must fail) |
|---|---|---|
| `dfish_equirect_identity` (stored, 512×256) | the reference; the ideal more than 12° from the seam | equidistant applied to Mei: ≥ 6 dB worse |
| `dfish_rect_seam_left`, `_right` (stored, 256²) | the reference; the ideal in the band | the turn left out: median NCC < 0.5 |
| `dfish_zenith`, `dfish_nadir` | a twin rig (lenses swapped, view turned 180°): no pixel more than 2/255 apart | implicit LOD: over 100 bad pixels |
| `dfish_lens_only_0`, `_1` | each lens alone (DEBUG 4, 5) against the ideal over its coverage | cx + 2 px: the ideal's floor missed |
| `dfish_seam_registration` | the signature of the GPU's strips: ≤ 0.1 px rms | roll 0.5°, tilt 0.5°, f × 1.012, cx + 2, the wrong V6 reading: each attributed |
| `dfish_stitch_distance` | R = 1.5 m stitched at q = 1/1.5: ≤ 0.1 px | q = 0: a0 = 1.20° ± 0.05° |
| `dfish_exposure_match` | +0.5 EV, +5 % red, matched: step < 1 LSB | gains off: step ≥ 8 LSB |
| `dfish_feather` | lens 1 at +0.25 EV with gains Off (10.6 LSB at mid-grey [C]), on the 256² seam views over the luminance ramp: the mean of (stitched − ideal), in f64 over the pixels in each 0.45° of angle from the seam, changes by under 1 LSB between neighbouring bins (about 0.7 [C]: 10.6 LSB × 0.15/° at the smoothstep's steepest × 0.45°, a pixel's span at the view's centre). Single pixels can't serve: their 8-bit values step by whole LSBs, and near white the step itself is 18.7 LSB, 1.3 LSB a pixel [C]. The h = 0 control's step falls between two bins | h = 0: a step of at least 8 LSB |
| `dfish_hifreq_tinyplanet` (stored) | the ideal over LOD ≥ 2.5, at least 3 dB above level 0 | level-0 control |
| `dfish_lod_heatmap` | DEBUG 3 against `reference::lod_map` per lens | D32's LOD rule |
| `dfish_mask_margin` | each lens alone (DEBUG 4, 5) on the high-frequency scene, minified to λ ≥ 4 at the ring (λ recorded in the manifest): no dark ring, the mean luma over the outer 2° the mask keeps within 4 LSB of the ideal's. The stitched view cannot show it: with h = 5° a lens's weight is 0 beyond 95°, which mip bleed reaches only at λ ≥ 4 [C] | margin 0: a luma dip > 4 LSB on the ring in those views; frame term off: edge streaks > 4 LSB outside lens 0's coverage |
| `dfish_layout_invariance` | NV12, I420 and P010 within the reference floor of each other | none |
| `dfish_fullrange_left` | the X5's coding (full range, BT.709, chroma left) | tagged limited: ≥ 10 dB off |
| `dfish_kb_rig` | the KB rig through `fs_rig` (`model = 1`) | equidistant read as equisolid |
| `lrv_packed_vs_pair` (M3.14) | the packed LRV as two slots through `Columns` (`StillRenderer`'s pair) against the pair downscaled | one slot with rects: bleed > 4 LSB at the circles' edge |
| `eac_cells`, `eac_face_edges` (M3.18) | section 18.1 | one cell rotated 90°; every face mirrored |
| `nadir_patch`, `nadir_fill`, `zenith_fill` (M3.20) | section 18.3 | cap 0; the patch turned 10° or mirrored |

New stored PNGs add at most about 300 kB.

### 10.6 Cost

Outside the band one lens is sampled (today's cost plus five projections of about 15 FMAs);
inside it, both. The band at ±5° is 8.7 % of the sphere. From odin's 0.20 ms at 1080p and 0.74 ms
at 4K: about 0.5 and 1.5 ms, plus the second lens's mips [G]. Decode stays the bottleneck. P-SHADE
gates it at 0.8 and 2.0 ms.

## 11. The project: schema 2 (`core::project`)

### 11.1 Shape

```rust
pub struct Media { pub id: MediaId, pub path: PathBuf, pub fingerprint: Fingerprint,
                   pub video: MediaVideo,                  // for a camera file: the timing stream, the first lens track
                   #[serde(default)] pub source: Source,   // schema 1 has none: equirect
                   #[serde(default)] pub caps: Caps }      // nadir and zenith (M3.20)
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Source { Equirect {}, DualFisheye(Box<DualFisheye>), EacPair(Box<EacPair>) }
pub struct DualFisheye { pub camera: Camera, pub tracks: [u32; 2], pub front_track: u8,
                         pub calibration: CalibSnapshot, pub geometry: Geometry, pub tune: Tune, pub gains: Gains,
                         pub profile: Option<ProfileRef> }   // {name, hash}
pub struct CalibSnapshot { pub canvas: [u32; 2], pub window: [u32; 2], pub raw: RawStrings, pub hash: String,
                           pub v3: Option<[LensCalib; 2]>, pub v6: Option<[LensCalib; 2]> }
                           // [amendment 7: field 27's offset sits beside `window` if U13 needs it]
pub struct EacPair { pub camera: Camera, pub tracks: [u32; 2], pub layout: EacLayout } // overlap, pre, post, W×H (gopro.md §2.2)
pub enum Gains { Off, Fixed { rgb: [[f64; 3]; 2] },
                 Auto { rate_hz: f64, log_ratio: Vec<[f32; 3]>, basis: String, input: AnalysisInput, estimator: u32 } }
impl Gains { pub fn at(&self, t: Time) -> [[f64; 3]; 2] }  // Off: ones; Fixed: rgb; Auto: the track at t,
                                                          // linear between samples, split as 16 says
pub struct AnalysisInput { pub file: Analysed /* Master | Lrv */, pub fingerprint: Fingerprint /* that file's */,
                           pub frames: Sampling /* Every { n } | Keyframes */ }
pub struct Caps { pub nadir: Option<Cap>, pub zenith: Option<Cap> }
pub struct Cap { pub mode: CapMode /* Fill { ring_deg } | Patch { path, fingerprint } */, pub cap_deg: f64,
                 pub edge_deg: f64, pub rotation_deg: f64 }
```

The JSON uses these names in snake_case, `"kind": "dual_fisheye"`, with the geometry's
extrinsics as `{"stored": {"axes": ["y", "x", "z"], "order": ["yaw", "pitch", "roll"], "signs":
[1, 1, 1], "roll_offset": -90}}` and q as `"q_per_m": 0.5`; `schema2.spherecut` (11.2) is the
worked example. **Hashes.** `CalibSnapshot.hash`, `Gains::Auto.basis` and `ProfileRef.hash` are 16
hex digits, as `Fingerprint.head` is (`project/mod.rs:147-153`), from core's FNV-1a 64
(`project::file::fnv1a64`, `file.rs:296`, `pub(crate)` today and made `pub` for camera, media and
the app): `hash` over the raw strings in generation order, each ended by a NUL byte; `basis` over
the little-endian bytes of both lenses' `ypr_deg` and `q_per_m`, the numbers section 16 says it
covers; `ProfileRef.hash` over the profile file's bytes [G]. testkit's `Fnv64`
(`testkit/src/lib.rs:22-48`) is a test crate's streaming hasher and is not used. **Gains** sit
beside the tune, not in it: `Gains` and `AnalysisInput` are core's types, a profile (17) carries a
tune and never a clip's exposure track, and `Rig::build` needs none (6.2).

**Self-contained.** The project holds the calibration it renders with, raw and parsed, the
geometry with its status, and the exposure track, so export, the CLI and the agents repeat a
render with no trailer reader and no cache, the file still diffs (D47), and D57's rule holds (the
server reads files, the agent never does). The parsed numbers use `sphere::rig` types, so core and
render need no camera (core already depends on sphere, D48). **No proxy field:** the LRV is a
per-viewer convenience that export and agents never use (PROMPT.md:77), found and verified by the player's open
job [amendment 17: the Info pane's probe job] from its name and two trailers, never on the UI thread (section 15). **One schema for M3.** Schema 2 holds every source kind, the gains
with their Auto track and the caps, so M3 has one migration; a later change to this shape bumps
the schema to 3 with its own migration and fixture, so an older build says `NewerSchema` rather
than "unknown field".

### 11.2 Migration and `validate`

`SCHEMA` becomes 2 (`file.rs:40`). Schema 1 media have no `source`, which `#[serde(default)]` reads
as `equirect {}` (what a migration that can't probe must give); the hook at `file.rs:164` accepts
schema 1 and the value check beside `check_times` refuses a schema 2 media without `source`,
naming its path, so a damaged file never defaults silently. This keeps `from_json`'s second parse
from the text, and its line and column errors, which rewriting the `Value` would lose
(`file.rs:175`). `crates/core/tests/data/schema1.spherecut` loads unchanged; a new
`schema2.spherecut` holds a dual-fisheye source. A schema 1 `.insv` project made by an agent opens
as equirect with a notice and a one-click "Stitch it" (`set_source`).

`validate` stays free of I/O: the tracks are distinct; `generation`'s set is present; `hash`
matches the raw strings; the tune's yaw, pitch and roll within ±15°, the centre within ±64 canvas
px, the radius scale 0.9 to 1.1, θ_max 85° to 110° and below the model's limit, the feather 0° to
15° and at most min(θ_max, θ_frame) − 90° for each lens (θ_frame from the snapshot, geometry and
tune through `rig::theta_frame`, 6.1, which needs no slot size; so the band never reaches the
frame, and the pane's seam width
stops there), q 0 to 3.34 m⁻¹ (D ≥ 0.3 m), fixed gains 0.25 to 4, an Auto track with
a positive rate and finite ratios [amendment 16: each ratio within ±ln 16, Fixed's reach]; a cap 5° to 35° with an edge of 0° to 5°.

### 11.3 Edits

`Edit::OPS` (`core/src/project/edit.rs:257`) grows from 21 to 24, each with an inverse (the old
value), a sample in `core/tests/project_edits.rs`'s per-op list (which asserts one per op, line
1095) and a reference example in `agent/src/reference.rs` (D57's test fails without one); history
labels and origins cover all three. The examples need a camera file in the reference project,
which it gains (below).

- **`set_source {media, source}`** replaces the whole source: stitching a migrated `.insv`,
  swapping the binding (status `User`), taking a measured geometry, or tagging a file as equirect
  (PROMPT.md:47). Agents' wire form is `{"kind": "equirect"}` or `{"kind": "camera", "binding":
  …?}`, which the server expands by reading the file beneath the roots, as `add_media` probes its
  path (`agent/src/ops/edit.rs:271-285`); a `set_source` whose calibration differs from the file's is refused
  with `calibration_mismatch`.
- **`set_stitch {media, tune?, gains?, profile?}`** replaces the whole tune, the whole gains (11.1)
  or both, as `set_export` does (at least one; applying a profile sends a tune only, 17); the pane's
  drags are `Gesture`s on a clone (`history.rs:222-245`) that end in one.
- **`set_caps {media, caps}`** sets nadir and zenith (M3.20).

**The reference project gains a camera file.** D57's test,
`every_op_of_the_reference_applies_and_undoes_to_what_was_there` (`agent/tests/project.rs:105-146`),
applies each example to the reference project and needs a change and an exact undo; only
`add_clip`, `remove_clip` and `remove_media` have listed refusals. The project's one media is a
3840×1920 equirect entry for an `a.mp4` that is never written (`reference.rs:204-221`,
`tests/project.rs:52-57`) [F]. On it `set_source` to equirect changes nothing, its camera form
finds no file, and `set_stitch` has no tune. So `reference::project` takes an optional second media
and adds it last in its Set up step, so that it is media 11 and every other id stays; `IDS` names
it. D57's test writes `cam.insv` with `synth::insv` (2×384², 30 frames, 7.2) into its TempDir and
makes the entry by probing it (`media::project::project_media`), so its calibration and hash are
the file's; other tests pass no second media and write no `.insv`. The three
examples name media 11: `set_source` with `{"kind": "camera", "binding": "direct"}` (the server
reads `cam.insv` beneath the roots, and the status becomes `User`), `set_stitch` with lens B yawed
0.5° and Fixed gains, and `set_caps` with a nadir fill. agent's `edit()` (`agent/src/ops/edit.rs:263-285`) expands
the camera form beside `add_media`, and `wired()` (538-550), which has no file access, skips it as
it skips `add_media`; the other two wire with no media 11 behind them.

### 11.4 Provisional geometry over time

On load and on add, each media's geometry is compared with `known::lookup`. If it is provisional and
the table's is settled or has newer evidence, the app says "This clip's lens geometry was a guess
when it was added; it has since been measured (…). Use it?", and its button applies `set_source`
labelled "Lens geometry measured". Headless, `spherecut render` adds a `warnings` entry, agents'
`project` summary shows `geometry.status`, and `check` gains `provisional_geometry` (info). Only an
edit changes a project's geometry, so an old project renders the same bytes until Pat accepts; a
Tier 1 test checks exactly that.

### 11.5 Who builds it, and tests

`media::project::project_media` (`media/src/project.rs:15-40`), which the GUI's making job
(`reframe.rs:576`) and agents call, builds `DualFisheye` with the `Known` geometry, `Tune::default()`
and the default front track when `camera::insta360` finds a calibration, and `Equirect {}`
otherwise; a raw file without a calibration keeps `not_equirect`'s doubt and shows as lenses.
**Tests:** both fixtures; a schema 2 file round-trips and schema 3 is refused; a property at 100k
that random tunes, sources and caps applied and undone through the new ops give back the same
project; `validate` at each bound and just past it; `deny_unknown_fields` still refuses a misspelt
key in `tune`; the missing-`source` refusal. **The export and viewer fixture** (rungs 4 and 5, 4.2)
is `project_media` of the rung-3 file, then one `set_stitch` with a tune that differs from the
default wherever the render can show it: q = 1/1.5 m⁻¹, lens B yawed 0.3°, a 3° feather and Fixed
gains of 0.9 on lens B. Dropping it moves lens B 1 to 5 px at the seam and its mid-grey 6 LSB at
768² [C]. Its Auto twin has the same tune with a hand-written Auto track in place of the Fixed
gains (the log ratio ramping from 0 to 0.2 over the 8 frames). The test builds the reference's
`Rig` from these numbers through `Rig::build`, never from the project, so a reader shared by the
export and the reference can't hide a tune it drops.

## 12. Export, `render` and `frame` from the pair

- **Decode.** A dual-fisheye source opens two `VideoRequest`s (`pipeline.rs:135-160`), one per
  bound track, on the path K1 chose
  (K4 on huginn): VA-API download on one thread per lens, or Vulkan Video
  download, or (M3.11b) path B or A on the export's own device (D56). `Held {n, frames:
  [Arc<VideoFrame>; 2]}` (63-66) with `DECODED_AHEAD` = 2, two pairs in the
  channel (88 MB at 8K). With each decoder's current and next frame (`decode_frames`,
  `pipeline.rs:911-983`) and the pair being rendered, 10 lens frames are alive, 221 MB at 8K [C],
  before FFmpeg's own frames and the download pools; K3 holds the total to its one-lens baseline
  and names the levers. The zip
  asserts equal `time` for each n or fails with `ExportError::LensesApart {n, times}`, checks damage
  and `concealed` per lens, and ends the export at the shorter lens.
- **Render.** `render_yuv` (1042) takes `SourceFrames::Pair`; the `Rig` is built once, and Auto
  gains are read from the stored track at each n. `placement` (758-798) stays for equirect sources;
  the forced `equirect: true` at `cli/src/frame.rs:439-440` and `agent/src/ops/sequence.rs:228-229`
  applies to equirect sources only. Audio comes from `media.path`. The export always reads the
  master. D56's own device stays, and so does its viewer-first pace, counted in pairs for a locked
  source. Today the viewer has its lead with `LEAD_FRAMES` Ready slots of any stream
  (`crates/app/src/export.rs:393-395`), which the fast lens can fill alone while the lagging one,
  sharing the video engine with the export's decoders and encoder, has nothing ahead. For a locked
  pair the lead is `LEAD_FRAMES` clip times after the shown one at which every member has a Ready
  slot (`pairs_ahead`, a pure sibling of section 9's `pick_pair`, added in M3.11), or as many as
  each member's share of the slots holds beside its shown frame and one a draw holds: one at 6
  slots, two at 8. `stand_aside` and `yield_to_viewer` cover both decoders.
- **Tests.** Tier 1 (rung 4): flat (on a side seam) and 360 exports of 11.5's fixture, the rung-3
  file with a tune that isn't the default, against `render_still` of a `Rig` the test builds from
  the same numbers, never read from the project; libx264 and libx265 at the high preset, at M2's
  floors. **Controls** through an `ExportFault` hook must each miss: lens 1 a frame late; both a
  frame late; the tune dropped (the export builds its `Rig` with `Tune::default()`); and, on the
  fixture's Auto twin, gains off under Auto. The app's
  `the_export_yields_while_a_locked_pairs_lens_lags`: `SyntheticBackend` holds lens 1 back while
  lens 0 has two Ready slots ahead (at 6 slots each member's quota is 3, `upload.rs:360`, and its wanted list starts at the shown frame at Tg, `upload.rs:419`, so two is the most it holds ahead), and the export's stages yield (`yielded` > 0); its control
  applies today's per-slot count to the same slots and must fail, since it finds a lead. Tier 2h
  on odin: `stitched_export_matches_preview` (clip 1, VA-API, flat 4K on a side seam and 360) at
  M2's VA-API floors, 47.7 dB in H.264 and 50.1 in HEVC (odin's 50.8 and 53.2 on the synthetic
  grid, less 3 dB; `crates/export/tests/tier2_export.rs:223-244`). Clip 1's own numbers are
  recorded; if they sit under those floors, the floors become clip 1's less 3 dB in a reviewed
  change. Its controls are the two frame-late ones (consecutive frames of clip 1's lens 0 differ
  by 31 to 40 dB even at 960² [F]) and a planted gain fault in place of gains off: the export
  renders with Fixed gains of 1.25 on lens A and 0.8 on lens B, which move mid-grey 14 and 13 LSB,
  about 25 dB, on either lens [C]. Gains off can't serve on real footage: at a 1 % ratio between
  the lenses, P-GAIN's "matching off" case, it moves mid-grey about 0.3 LSB and leaves the export
  near 49 dB in H.264 and 50 to 52 in HEVC, above both floors [C]. `bench_export_4k30_from_insv` at
  ≥ 30 fps, frames over the whole export as M2's gate counts them (`tier2_export.rs:448`), from
  5.7K30 (all 600 frames of the synthetic 2×2880², then take 16's 20 s) and from 8K30 (all 966
  frames of clip 8 [F]; clip 1's 114 would read a 36 fps export with half a second of start-up as
  31 fps [C]), with each stage's time and the RSS high-water mark against D42's huge-page slump.
  On huginn both rows read "pending huginn" until its answer. A miss after K1's ladder (K4's on
  huginn) goes to Pat then, as a decision card with each stage's time and two or three options:
  gate 5.7K30 only and record 8K30; accept an 8K30 export below real time, at its measured rate;
  or open M3.11b if it was closed. The 8K30 row is not narrowed away silently.

## 13. The app

### 13.1 The bug first

An agent-made `.insv` project opened in the GUI is dropped [F]: `poll_loading` opens one stream
(`reframe.rs:723`), the probe finds two lenses, and `open_lenses` calls `reframe.let_go()`, which
sets the doc to `None` (`app.rs:605-617`). M3.0 keeps the doc and shows the raw view inside the
project; the kittest `an_agent_made_insv_project_stays_open` fails on main first. M3.10 stitches it.

### 13.2 The viewer and the overview

`DrawKey` (`viewer.rs:35-40`) becomes `{slots: [usize; 2], frames: [SlotFrame; 2], view, filter,
debug, rig_rev}`, so a tune change redraws, and `app.rs:1204-1233` projects both lenses through
`SourceRef::Rig`. `Doc.rig: Option<(Rig, u64)>` is rebuilt when the source's revision changes
(microseconds). `raw_view()` (`app.rs:645-656`) is false for a locked pair with a calibration; the
raw view stays for refused locks, files without calibration, a `Known` entry with
`stitchable: false` (5.3), and View ▸ Raw lenses, which draws
each lens's 90° and θ_max circles. The overview (`viewer.rs:514-515, 579`) draws the stitched
equirect with the band shaded (DEBUG 6 at low alpha) and both lens axes marked. The overlay gains
`unpaired`, decode ms per lens and the projection time. Until M3.11 the export window says
"Stitched export arrives with M3.11" for a dual-fisheye media.

### 13.3 The Stitch pane

`Pane::Stitch` joins `SIDE` (`app.rs:37-60`); old saved layouts gain it (`app.rs:103-106`).

- **Geometry**, read-only: its status badge and evidence, **Swap lenses** (`set_source` with the
  binding flipped, status `User`), and **Use measured geometry** when 11.4 applies. The conventions
  (binding, canvas map, Euler class, tz, upright, generation, reading) sit behind **Advanced** and
  the CLI's `--geometry`: they are engineering switches that take 14 settles, not choices for the eye.
- **Lens A and lens B** (front and back once take 15 says which): yaw, pitch, roll (°), centre x
  and y (px), radius (%) and FOV (°), each an Inspector `number()`, one undo step on release.
- **Seam:** width (°), distance in metres with ∞ (stored as q, the slider linear in q), the seam
  view (off, weights, difference), **Measure seam** and **Estimate distance**.
- **Exposure:** Off, Fixed (with **Match now**) or Auto, with the measured ratio and **Analyse**
  when the track is stale (16). **Profile:** Apply ▾, Save as…, Use for this camera (17) [amendment 15: "Apply…" and "Save profile as…"].

### 13.4 The seam drag, Measure seam and Estimate distance

**Alt-drag** in the viewer near the seam turns lens B with `sphere::grab::solve_free`, so the point
lens B shows under the cursor stays there; Shift+Alt with a vertical drag changes q; each is a
`Gesture` ending in one `set_stitch` [amendment 14: the view held still while the drag is up, and a
drag let go where it was pressed records nothing]. **Measure seam** is a `Job`: it draws the two
strips at the current frame (DEBUG 4 and 5) into a 1440×128 target [amendment 14: at a tier's size,
`seam::tier_for`, as amendment 5 gives; the strip pass takes `Lens0` and `Lens1` only to pick the
block it draws, in linear light at unit gain], reads them back on a worker through
`wait_for_submitted` (D56, so the UI never waits), runs `render::seam`, and shows, for example,
"0.8 px rms; roll −0.12°, scale +0.03 %, tilt 0.05°; photometric step 0.4 EV", naming the dominant
term with a hint ("roll: drag lens B along the seam") [amendment 14: the px rms over the informed
bins, "on N of M bins" where fewer are informed than valid, and a term named only when it stands
clear of twice its standard error]. **Estimate distance** runs the per-sector q fit over the current
time ±1 s on the master's frames decoded in software off the UI thread, and ends in one `set_stitch`
labelled with its name [amendment 14: or refuses, past its reach or on too few sectors]. It decodes
2 to 4 s of each lens, from the keyframe before t − 1 s, so 5 to 10 s in software at 8K30 on
odin [C]. Like the export (D56, Pat's choice), it stands aside while the viewer plays:
`Pace::stand_aside` (`export/src/pace.rs:131`, the pace the UI sets at each pass, `app.rs:402-404`)
[amendment 14: a `Pace` of its own, `AppState::estimate_pace`; `Pace::stand_aside` at `pace.rs:140`,
the passes at `app.rs:547-552` at 825a3de] runs before it opens its decoders and before each frame,
so it starts nothing while the viewer plays, the frame in flight finishes, and Cancel still ends it
at once [amendment 14: before its next frame, decoded or fitted, or once the fit's solve in hand
returns]. The pane says "Waiting while the viewer plays". Its kittest,
`estimate_distance_stands_aside_while_playing`, presses it, plays 20 steps [amendment 14: plays,
then presses, then plays 20 steps] and finds no frame decoded until play stops. Measure seam draws
from the slots on screen and decodes nothing, so it never waits [amendment 14: its button is
disabled while the viewer plays, "Pause to measure the seam"].

### 13.5 Notices, jobs and tests

Notices: a lock refused and why; no calibration; geometry provisional (once per media, in Info);
geometry measured (11.4); "Stitch it" for a pre-M3 `.insv` project; a proxy missing. Profile I/O,
the exposure analysis, Measure seam and Estimate distance are `Job`s, and the analysis and
Estimate distance stand aside while the viewer plays (13.4, 16). The clippy.toml ban on blocking
calls holds in app code; camera's reads call `may_block` and run only on the player's `OpenJob`
(the proxy toggle's reopen included), the making job and the profile jobs (5.1) [amendment 16: and the window's exposure analysis] [amendment 17: and the Info pane's probe job, the LRV's lookup; the toggle's reopen reads nothing], so the runtime
guard covers them.
**Tests** (kittest, lavapipe): opening the synthetic `.insv` stitches, and the viewer's readback
equals `StillRenderer` within 1 LSB (rung 5); a yaw edit changes only its lens, in one undo step,
and bumps `rig_rev`; Swap lenses and each seam view; the bug test (13.1); `never_blocks` with the
pane open, a slow profile directory (M3.16) [amendment 15: in `never_blocks_profile.rs`, a binary of its own] and a slow exposure job (M3.15), and (M3.14) with an `.insv` beside its LRV
opened and the proxy toggled on and off, the backend gated and the harness thread marked, so a
camera read on the UI thread panics through `may_block` or holds a step past 250 ms (control:
`read_trailer` called on the marked thread panics); `analysis_stands_aside_while_playing`
(M3.15): with an Auto analysis pending, 20 played steps decode no analysis frame, the analysis
then ends in one "Exposure match" step, and Cancel while it waits ends it at once; 13.4's tests in
M3.13. Tier 2h:
`gui_smoke` on clip 8 at 8K30 stitched, ≥ 99 % presented, UI p99 within refresh, with seam
screenshots for Pat's eye-check list; and, from M3.15, the same run with an Auto analysis pending
(clip 8 opened with its track stale) at the same gates, dropping no more frames than the run
without it.

## 14. CLI and agents

| Surface | Change | Slice |
|---|---|---|
| `spherecut probe`, agent `probe` | the camera block (5.4); folder listings group the master with its LRV through `companions` | M3.2 |
| `spherecut doctor --file` | stitchable or not, and why; both lenses on the chosen decode path | M3.2 |
| `spherecut frame <insv>` | stitches by default [amendment 8: from M3.7; until then only with `--reference`] with the file's calibration and the `Known` geometry, through `agent::still::Still::open_pair` (two decoders, an exact seek of both to one time, equal pts asserted), then `render_blurred` with a `Pair` on the run's upload path (10.4); `--reference` for the CPU reference; `--projection equirect`; `--lens 0\|1` for one lens raw; `--seam weights\|difference`; `--geometry binding=…,canvas=…` and `--stitch-distance 2m` for a file without a project | M3.5 (CPU), M3.7 (GPU) |
| frame's hint (`frame.rs:896-904`), check's `no_sphere` (`check.rs:872-881`), `equirect_doubt` (`agent/src/still.rs:181`, through `check_equirect`, 236-316), look's `assume_equirect` (`look.rs:229, 1078`) and its hint (693-696) | a camera file with a calibration is not doubted and points to `project create` and `render`; one without says "no calibration: shown as its lenses" | M3.7, M3.9 |
| agent `look` | an `.insv` with no project stitches (M3.7); `mode: "seam"` tiles both side seams and both poles with lens A, lens B and their difference × 4, and returns the signature in the JSON (misregistration px, terms, NCC, photometric step, the dominant term) | M3.7, M3.13 |
| agent `project create` (`ops/project.rs:160-201`) | builds `dual_fisheye`; warns `no_calibration` and falls back to a generic KB equidistant 200° rig with centred circles, labelled so, only when the trailer has none; the summary (486-505) shows the source kind, camera, geometry status, tune and profile | M3.9 |
| agent `edit` | `set_source` (filled by the server), `set_stitch`, `set_caps`; `apply_profile {media, path}` reads a profile beneath a read root (D45) and records `set_stitch` with the profile as provenance [amendment 15: one `set_stitch` for a tune-only profile, one `set_source` for one with a geometry, beside which only `set_caps` of its media may stand; beneath any root, the write root included; `bad_profile`, `other_calibration`, another camera's `bad_edit`] | M3.9, M3.16, M3.20 |
| `look`, `compare`, `check` with a project, `frame --project`, `render` (CLI and agent) | render the pair; before M3.11 a dual-fisheye project's renders are refused with `not_yet` ("stitched rendering of projects arrives in M3.11"), never stubbed | M3.9, M3.11 |
| `docs/agents.md`, SKILL.md, instructions | a recipe: probe an `.insv`, create, `look` at the seam, nudge with `set_stitch`, render | M3.13 |

Tier 1: probe's JSON contract; `frame` on the synthetic `.insv` (GPU within D32's CPU rule, and
`--reference`); `project create` gives the trailer's hash; `set_source` refused on an altered
calibration; `look seam` on a planted 0.5° roll reports roll 0.5° ± 0.05° and names it;
`provisional_geometry`; the new ops' reference examples; `not_yet` before M3.11 and gone after.

`tools/list` is 12,245 [amendment 9: 12,235 since M3.9] of its 12,288 bytes, A1's five tools 7,109
of 7,168 and `render`'s entry 947 of its 950 in `tools::BUDGETS`, at d39014b and unchanged at
0b3ab9b. Every slice that changes a tool's description or schema (M3.7's and M3.13's `look`, M3.9's
`project` and `edit`, M3.11's `render`) states its bytes against these budgets, and asks Pat before
it grows one (the 12 KiB is Pat's number, a2-plan) [amendment 7].

## 15. LRV proxies

`companions` names the `LRV_…_01_NNN.lrv` that belongs beside the master; the player's `OpenJob`
looks for it, opens both files and has `verify_companion` check record 4, so neither file is read
on the UI thread, the proxy toggle's reopen included (5.1) [amendment 17: the Info pane's probe job looks for it and verifies it, and the toggle's reopen reads nothing]. The
proxy is a packed source over one stream whose two halves must show all or none, as a lens pair's
do. Slots, uploads and `pick` go by stream and time (`slots.rs:93-104`, `playback/src/upload.rs:377-391`,
`player.rs:1344-1360`), and showing two slots of one frame together is the lock's own present
problem. So **the proxy opens as a lock group of two members over the LRV's one stream**:
`open_locked(lrv, [0, 0], LockSpec { columns: Some([(832, 832), (0, 832)]), .. })`, each member's
first column and width. Each member decodes the stream with a decoder of its own (two entries for
one stream are two player streams, which `open_streams` already allows, `player.rs:713`,
`worker.rs:190`) and keeps its half through `Columns` (below). Member b shows track b's lens, so
track 0's member takes x = 832 and track 1's x = 0, from `lrv_half_track = [1, 0]` [F]. Section 9's
`pick_pair`, group seeks, catch-up, end, slots and fallback apply unchanged, and the open checks
agree trivially. The master's calibration and tune apply with s = 832. The cost is the second
decode: at worst half of perf.md's one-decoder rates, 15 to 17× real time on odin's Vulkan Video
and 26 to 30× on huginn's VA-API [C], with the packets (8.0 to 8.7 Mb/s [F]) read twice. Each half
uploads as its own slot, so no mip mixes the lenses (D31's bleed) and the shader can't tell it is a
proxy. D31's crop keeps only the top-left part and nothing takes an origin (section 2), so the crop is a
view: `render::upload::Columns { frame, x0, width }` implements `VideoPlanes` over a frame's columns
x0 to x0 + width. Its size is (width, height). Each plane starts at its first column (x0 shifted by
the plane's subsampling, times its bytes per sample position: 832 bytes into the luma and into
NV12's chroma for the right half, 416 into each I420 chroma plane [C]), with the frame's stride and
its own width; `dmabuf` and `vulkan` are `None`. x0 and width must be even under 4:2:0, which keeps
the chroma siting (left) as it is. `upload_placed` takes a `Columns` with `Placement::FULL` as it
stands (its checks and `write_plane` read rows `stride` apart from the plane's first byte), and so
do `StillRenderer` and the CPU reference, so rung 6, `lrv_packed_vs_pair` and the viewer share one
crop. In playback the upload pass takes each member's columns from the `LockSpec` beside its
placement (`playback/src/upload.rs:279-295`), and `upload` (465-557) wraps the frame in them for
the slot's shape and for each path below. **Paths, as D25 has them.** Proxies take the app's
default path. On odin `Auto` picks Vulkan Video for H.264 on the discrete GPU and the viewer's
device is shared (`decoder.rs:303-309`, `worker.rs:281-296`), so path B: the Copier copies the
member's whole picture as today (`copy_out`, 633-661, with `shown_regions` of `Placement::FULL`,
unchanged), and `upload_from_buffer` fills the slot from `Columns::buffer_planes(&copied.planes)`,
each plane's offset moved to the member's first column. One check changes: `upload_from_buffer`'s
end (`upload.rs:355`), offset + bytes per row × height, becomes wgpu's own rule, offset + bytes per
row × (height − 1) + one row, since the right half's chroma ends 832 bytes past the Copier's buffer
under today's check and 128 bytes inside it under wgpu's [C]. Elsewhere (huginn's VA-API, software,
a device that can't be shared) proxies take the copy path: `upload_placed` of the `Columns`,
directly or after the download fallback (588-599). Path A stays opt-in (D25); with it on, a member
with columns asks VA-API for downloaded frames (`on_device`, `worker.rs:276-306`), since
`upload_imported` copies from the texture's corner. So proxies need no exception to D25. **Time:** at master clip time
t the proxy shows the LRV frame with the greatest pts ≤ t (never by index: at 59.94 and 119.88 the
LRV holds a half and a quarter of the frames), plus P-TRK's LRV offset if any [amendment 17: offset 0 on every pair]. Settings
(`settings.rs:69-87`) gain `proxies: Off | WhenPresent`, a per-viewer toggle that reopens the
player at the same time; the overlay says "proxy"; the default is question 3's (`WhenPresent`, Pat's answer of 2026-12-04). Export and agents
always read the master.

**Tests.** Tier 1: the LRV frame-count rule as a property over rates and lengths;
a property at 100k that `Columns`' planes equal a cut-out copy's, row for row, for NV12, I420 and
P010 at random even x0 and width, an odd one under 4:2:0 refused; on lavapipe, a `Columns` upload
equals the cut-out's byte for byte through `write_texture` and the belt (control: x0 off by 2
differs); `shared_vulkan.rs`'s one test (lavapipe's test-only shared device, D25) gains a packed
case, both halves' slots filled from one Copier copy through `Columns::buffer_planes` equal to the
copy path's byte for byte (control: the planes left unshifted differ);
`a_packed_proxy_never_shows_its_halves_apart`, beside section 9's slow-lens test: a `SyntheticBackend`
clip opened as the proxy's group, member 1's decoder 2.5 to 3× slower with jitter (the slow lens set
per decoder, not per file stream), 64 seeds of random seeks, plays, steps, pauses and rates, 0
unpaired, and its control, the same run with the lock off (each member picked on its own), must
count more than 0; `lrv_packed_vs_pair`; rung 6 at its blessed floor, through the app's viewer
with proxies on (the slot ring and `pick_pair`), with the halves swapped as the control (3.4's swapped-tracks row: a tilt of
twice the lenses' angle difference and the centres' difference along the seam; NCC does not
collapse, 8.2); an export with proxies on decodes the master. Tier 2c: `lrv_matches_master` on every
sample pair (the SSIM against the stitched master downscaled at matched times, over 20 frames a pair spread
across its 30-frame GOPs [F] [amendment 17: its GOPs, 30 frames, 25 on 005], keyframes and mid-GOP frames both; controls: the halves swapped, a one-frame offset on
clip 9). Floors before gates (4.1 rule 3): M3.14 records each pair's median SSIM and its σ, the
standard deviation of the per-frame SSIM; a reviewed change then gates the row at the lowest median
less 3 times the largest σ, and each control must fall below that gate. No SSIM threshold is fixed
before the floor is measured. Tier 2h: stitched LRV seeks under 150 ms at p95
(21 to 22 ms unstitched today [F]); `bench_playback_x5_stitched` on clip 8's LRV at 0 dropped, on the app's default path (path B on
odin, D42); `zero_copy_lrv_matches_copy`, beside `shared_vulkan_matches_copy_path`
(`playback/tests/tier2_playback.rs:1915`): every sample LRV's two halves byte for byte through path
B and through the download.

## 16. Exposure and white-balance matching

The trailer has no per-lens exposure or white balance [F], so the match comes from the overlap.

- **The estimator** (`render::seam::gain`): per frame, sample the band at the stitch's own
  parallax-corrected rays on coarse mips (about 64 × 512 samples per lens [amendment 16: `StripSpec::TIER1`, 1372 × 61, the fit's own strips]); take the per-channel
  median of L = log(L1/L0) in linear light, leaving out samples above 0.95 or below 0.01 and the
  20 % with the highest gradient, holding the last value when fewer than 200 remain; split it
  symmetrically, **g0 = exp(+L/2), g1 = exp(−L/2)**, so both meet at √(L0·L1) and the level stays.
- **One analysis per clip**, a background job, on the LRV when verified (cheap and exactly scaled),
  else on the master, at 4 Hz. **The smoothing** has zero phase: a one-pole filter with time
  constant τ = 1.2 s (a = exp(−1/(4 Hz × τ)) per sample) runs forward, then backward, each pass
  starting from its segment's first sample, so a constant passes through unchanged. A segment
  restarts at each of record 4's exposure steps, the only use M3 makes of record 4.
- **On the master it is a full decode** of both lenses. At 8K30 and 8K25 every frame after an IDR
  is a reference frame (TRAIL_R, on clips 1, 2 and 8) [F], so taking every 6th frame saves no
  decode, and FFmpeg's HEVC decoder has no reduced-size output; only the estimator works at
  reduced size, on coarse mips. At 59.94 and 119.88 every other frame is a non-reference TSA_N
  (clips 3 and 4) [F], which the decoder skips (`AVDISCARD_NONREF`), taking the decoded frame
  nearest each 4 Hz instant. It decodes on the export's path (K1's choice, `HwOutput::Download`)
  where there is hardware, else in software: clip 9 (63.5 s at 8K30) takes about 33 s on odin's
  Vulkan Video (1.93× real time for the pair) and about 151 s in software (0.42×), from
  perf.md's pair rates [C]. On a machine with software decode only, keyframes alone (0.5 Hz at 8K30,
  recorded as `input: keyframes`) are offered if M3.15's P-GAIN report shows that such a track
  stays within 0.5 % of the 4 Hz one on every take.
- **It stands aside while the viewer plays**, as the export does (D56, Pat's choice):
  `Pace::stand_aside` (`export/src/pace.rs:131`, the pace the UI sets at each pass,
  `app.rs:402-404`) [amendment 14: `Pace::stand_aside` at `pace.rs:140`, the passes at
  `app.rs:547-552` at 825a3de] runs before it opens its decoders and before each frame, so it starts
  nothing while the viewer plays, the frame in flight finishes, and Cancel still ends it at once.
  The pane says "Waiting while the viewer plays". Measure seam decodes nothing and never waits
  [amendment 14: it waits for a pause, its button disabled while the viewer plays].
- **Stored in the project** (`gains.auto`: rate, log ratios, `basis`, input, estimator version), so
  the viewer, the export, `frame` and agents read the same numbers at each frame. A causal filter
  in the viewer and a zero-phase one in the export would break "export matches preview"
  (PROMPT.md:61). `basis` hashes the tune's rotations and q, so a `set_stitch` that changes them
  marks the track stale; the app reruns the analysis once the pane has been quiet for 1 s with the viewer stopped and
  applies it as one edit, "Exposure match", using the old track until then. An agent's
  `set_stitch` with `{"mode": "auto"}` and no track applies with the gains as they were and starts the analysis as a D58 job, whose id
  the result gives: `job` reports on it, waits for it or cancels it, and it ends in one edit,
  "Exposure match", that stores the track, or fails `stale_basis` if the tune's basis changed
  meanwhile. `edit` itself never decodes.
- Gains apply in linear light, after each lens's EOTF and before the blend; on SDR footage this is
  approximate in the highlights, where the camera's tone curve bends. The default follows P-GAIN,
  and M3.15's note gives Pat its numbers.

**Tests.** Tier 1 properties at 100k: a constant planted gain recovered within 1 % with noise and
5 % outliers; clipped samples don't bias it; a ramp (lens 1 from 1.0 to 2.0 over 3 s, in a 12 s clip)
matches the truth's log ratio run through the same filter (the test's own forward-backward
one-pole) within the constant case's 1 %, so it measures the estimator, not the filter, which
rounds the ramp's corners by up to 15 % [C]; its control, a causal one-pole, misses by 16 % [C]. `dfish_exposure_match`. Parity: an export with Auto equals the preview (**control:** a
viewer with a causal filter fails it). A stale-basis test; 13.5's `analysis_stands_aside_while_playing`. Tier 2c `exposure_step_after_match`:
the step across the seam before and after, recorded on clip 9 and on take 17, each p95 with its σ over disjoint 1 s windows; a reviewed change then gates take 17 at < 2 LSB at p95 only if its p95 lies at least 3σ under that, and otherwise at its p95 plus 3σ, with the slice note saying which (4.1 rule 3).

## 17. Stitch profiles

`core::dirs` gains `config_home()` and `data_home()` (`$XDG_CONFIG_HOME`, else `~/.config`), and
`cli/src/skill.rs:18-25` [amendment 15: `Places::from_env`, 27 to 36 at 685ffa0], which works the data dir out by hand, moves onto them. `camera::profile`
stores `$XDG_CONFIG_HOME/spherecut/stitch/<vendor>-<model>-<serial>/<name>.json` as `{format:
"spherecut.stitch-profile", schema: 1, name, camera, calibration_hash, geometry?, tune, saved}`
through `TempFile::persist_replace` (D16); its list, load and save call `core::blocking::may_block`
first (5.1), and the app runs them only as jobs (13.5) [amendment 15: list, save and mark on the profile jobs, a new project's default on the job that makes it]; `geometry` is present only for a fitted or user geometry
(8.7). Applying a profile is a `set_stitch` (and a `set_source` if it has a geometry) [amendment 15: one `set_source` alone, never two edits] with `profile
{name, hash}` as provenance, so a later edit of the profile never changes an old project. A profile
for another calibration hash (a factory recalibration) applies with a warning naming both. "Use
for this camera" marks the serial's default, which a new project applies with a notice and an
undo [amendment 15: the notice's Undo offered while that step is the top one]. eframe's storage (`run.rs:26, 166` [amendment 15: 26 to 28 and 167 at c928dde]) is not used: the CLI and agents can't read it. Agents
reach profiles only beneath a read root (D45) [amendment 15: beneath any root that holds them, the write root and D45's default read root, the working directory, included]. **Tests:** save then load is identity; another
serial's profile isn't offered; editing a profile leaves a project unchanged; a project whose
profile was deleted renders the same; a corrupt profile is listed with its error, never applied;
an atomic write under a full-disk fake leaves no file.

## 18. Later in M3

### 18.1 The GoPro MAX's EAC pair (`fs_eac`)

Built on `docs/formats/gopro.md` (2026-10-22, with real MAX pixels measured from max2sphere's test
frames). Two HEVC tracks of 4096×1344 (5.6K) or 2272×736 (3K) on the MAX, 5952×1920 or 5888×1920
on the MAX 2; track 0 holds left, front and right upright, track 1 down, back and up, each turned a
quarter; the side cells hold two registrations overlapping by 2·O (§2.1 to 2.5). `camera::gopro`
reads `PRJT` and `PMOD` from the `moov/udta/GPMF` header blob with a minimal KLV walk of that blob
only (gopro.md derives the layout from `PMOD`, §2.2; its MAX 3K row doesn't fit the table), and
falls back to the (W, H) table with a warning. The `gpmd` track stays M4's. `Source::EacPair` locks
its tracks like the X5's. `fs_eac` picks the face with the largest dot product
(§2.3). gopro.md's frame (right, up and forward along +X, +Y and +Z) is left-handed, so camera
converts its table to D33 by negating z and keeping x and y, a reflection (a rotation, such as
180° about Y, would mirror every face), and a unit test asserts det[r d f] = +1 for every face
afterwards. Sampling is
equi-angular in s and t, reads a centre cell directly and blends a side cell's two registrations
linearly across the 2·O band (§2.5's clamps); LOD is per face from the projected rays, and samples
stay 2^λ texels inside their cell; a CPU reference twin. **Tests:** `synth::eac`'s own writer,
which builds each cell's directions from D33 and the YouTube EAC layout as FFmpeg's `v360` defines
it (the layout gopro.md §2.3 and §2.8 find GoPro's cells match once the overlap is removed), never
from gopro.md's table or camera's conversion of it,
and a two-stream synthetic `.360`; rungs 1 to 4; `eac_cells` and
`eac_face_edges` (a face edge against a roll twin, ≤ 2/255; control: one cell rotated 90°, a step
over 8 LSB); `eac_cells` also carries an asymmetric glyph on FRONT and on UP that must match the
ideal unmirrored, with camera's conversion done as a 180° turn about Y (every face mirrored) as its
control; with samples (Tier 2c), max2sphere (Apache-2.0) built out of tree renders reference
equirects that ours must meet at a blessed floor, and the lock tests run as for the X5. GoPro's
LRV has no known calibration, so it is no proxy in M3. Without samples: "done pending samples".

### 18.2 DJI Osmo 360

dji.md §10 already finds raw feasible without an SDK, so the slice starts there. With samples,
`camera::dji` detects the format by its `djmd` track and `product_name`, reads the first `djmd`
sample with camera's varint walker (no `prost`), and maps the calibration block
(§3.2, with the field numbers of OpenOSV's `proto/dvtm_osmo360.proto`, section 20) to a `Kb` lens
on the equidistant base with k1..k5 and tangential terms
(§3.3, `model = 1`). The conventions are data again (the
Euler composition [U], the 6K window [S], which slot): `camera::dji::known` starts provisional on
`native_refine` (slots 1 and 2, as OpenOSV does; DJI's default `far_11` is a stitcher constant,
4.1 rule 7),
and the same fit settles it on an open-field take. Without samples, dji.md records the M3 state
and the stitched-export path is tested: probe tags DJI's export with its camera and projection,
and `set_source {"kind": "equirect"}` tags it in a project (agents' `edit`, M3.9; the app's
"Treat as equirect", M3.10). No DJI stitcher constants (dji.md §11.2).

### 18.3 Nadir and zenith caps

`Media.caps.{nadir, zenith}`: fill (from the ring) or patch (a PNG through `image`, RGBA8 sRGB,
loaded as a job), cap 5° to 35°, edge 0° to 5°, rotation, anchored to the rig (a world anchor needs
M4's gravity). The step runs after the source, in rig space, before the view, so a patch follows
the tripod and M4's stabilisation turns it with the picture. A patch PNG is seen from inside,
looking at its pole with the head tilted from facing forward: at the nadir, forward (−Z) at the
PNG's top and +X at its right; at the zenith, forward at its bottom and +X at its right (sphere's
`Down` and `Up` faces, `cube.rs:46-49`). With α the angle from the pole and φ measured in the PNG
from its right towards its bottom (atan2(z, x) at the nadir, atan2(−z, x) at the zenith), a patch
inside α < α_cap samples at uv = ½ + ½(α/α_cap)(cos(φ − rot), sin(φ − rot)), so `rotation_deg` > 0
turns it clockwise as seen; premultiplied, with a smoothstep edge. The radial mapping is
nadir-patcher's polar equidistant one; the orientation is ours, since nadir-patcher
flips its logo both ways. Fill samples
the source at (φ, α_cap + ring) at a coarse LOD. For `fs_rig`, `fs_eac` and `fs_project_caps` the patch
and the caps' numbers are in group 2 beside the sampler (`layouts::sampler_caps`, 10.2), in four
bind groups that the media's caps own, made when the PNG
loads; an equirect source with caps uses the twin `fs_project_caps`, so `fs_project`'s layout
and goldens never change. **Tests:** synth plants a dark tripod disc; `nadir_fill` (luma variance
inside the cap under a bound, no edge step over 2 LSB; control: cap 0), `nadir_patch` (the polar
mapping against the CPU reference, and an asymmetric glyph at both poles against synth's own
rendering of it, written from this paragraph's words, in 90° views looking straight down and up;
controls: the patch turned 10°, and the patch mirrored), `zenith_fill`; parity.

## 19. Tests

Each section lists its own tests; this section gathers them by kind.

### 19.1 The Tier 1 round trip

The ladder of 4.2 with its scene, rig, thresholds and controls: rung 0 (M3.3), 1 (M3.4), 3
(M3.5), 2 (M3.7), 5 (M3.10), 4 (M3.11) and 6 (M3.14). The attribution matrix (8.3), the
planted-truth recovery (8.5), and Measure seam's and `look seam`'s attribution tests ride on the
same scene and rig.

### 19.2 Golden rows

The `dfish_*` rows of 10.5 (M3.7), `lrv_packed_vs_pair` (M3.14), `eac_cells` and `eac_face_edges`
(M3.18), and the caps' three rows (M3.20), each with its control, on lavapipe and on RADV under
D32's other-driver rule. The 24 existing rows stay byte-identical.

### 19.3 Property tests (100,000 cases each)

Unified, the canonical readings, rig, canvas maps, weights and distance (6.3); `EulerConv`
distinctness and its twins (`euler_twins_are_quarter_turns`, 6.2); strings and trailer round trips, truncation and arbitrary bytes (5.5); `pick_pair`
(9); random edits and undo with the new ops, and schema 2 save then load (11.5); the gain
estimator (16); the LRV frame map and `Columns` (15).

### 19.4 Tier 2 gates

| Test | Gate | Tier, where | Slice |
|---|---|---|---|
| `samples_x5_tracks_equal` | P-TRK's verdict per field | 2c, cloud | M3.0 |
| `bench_export_pair_decode`; `bench_playback_x5_raw` on the two-track perf clips | K1 and K3 on odin; K2 and K4 on huginn, recorded when its answer comes | 2h, odin and huginn | M3.1 |
| `samples_insv_trailer_parses`, `samples_calib_print_is_identity` | the 14 files as in 5.5 | 2c, cloud | M3.2 |
| `rig_fit_clip8_10_provisional`, `samples_thumbnail_orientation` (if Pat agrees), `samples_lens_offset_is_zero` | recorded with σ (8.4) and the directions stage F leaves undetermined; k = 0 by 5σ, with 4.3's σ [amendment 11: no k ≠ 0 beats k = 0 by 5σ over two or more windows, recorded "not decided at 5 σ"; the thumbnail's twist about the vertical within 1°, its tilt printed] | 2c, cloud | M3.6 |
| goldens on RADV; P-SHADE | D32; ≤ 0.8 and 2.0 ms | 2h, odin | M3.7 |
| `samples_lens_pairs_frame_locked`; `bench_playback_x5_raw` locked; `zero_copy_pair_matches_copy`; `gui_smoke` raw | 0 unpaired by tag, and by corner code on every frame of the perf clip; P-LOCK as amendment 6 scores it (8K25 on path B by the pacing rule less its end clause), with each run's slot count and `MemAvailable` beside its rows; `zero_copy_pair_matches_copy` byte for byte against a software decode on every slot, path and variant, three plain runs in a row, and one `RADV_DEBUG=img` run with no DCC on the slots' 8-bit planes (D77); `gui_smoke`'s X5 raw view locked with 0 unpaired and 0 resyncs, its drops counted as pairs | 2h, odin | M3.8 |
| `project_create_x5` | a schema 2 source with the trailer's hash | 2c, cloud | M3.9 |
| `gui_smoke` stitched; `bench_playback_x5_stitched` | ≥ 99 % presented, UI p99 within refresh; 1080p and 4K on the synthetic 2×2880² `.insv` at 29.97 (7.2): 0 dropped at ≥ 1.2× unthrottled; 8K30 and 5.7K60 recorded | 2h, odin | M3.10 |
| `stitched_export_matches_preview`; `bench_export_4k30_from_insv` | M2's VA-API floors (47.7 / 50.1 dB) with the frame-late and planted-gain controls; ≥ 30 fps over the whole export from 5.7K30 (600 frames) and 8K30 (all of clip 8); huginn's rows pending until it answers | 2h, odin, huginn | M3.11 |
| `rig_fit_take14`, `samples_binding_take15`, `seam_quality_take14`, `seam_quality_clip8` | 8.6's rules; seam rows gated at the floor + 3σ, σ as 8.4 defines it (over GOPs, at least 0.05 px), with the spread between clips 8, 10 and 14 beside it | 2c, cloud | M3.12 |
| `gui_smoke`'s "X5 seam drag" run on clip 8 (H1); `estimate_distance_times_clip_8` (H2); Pat's look at the Alt-drag and the reading (H3) [amendment 14] | H1: one undo step "Drag lens B at the seam", lens B turned within 0.01° of 0.2°, beside the stitched run's gates; H2: wall, decode and fit seconds, frames decoded and q, or the fit's refusal, recorded against 13.4's 5 to 10 s, failing only where the fit never ran; H3: whether the desktop takes Alt+drag for its own windows, and whether the reading's words fit clip 8 | 2h, odin (H2 also 2c, where the samples are); H3 Pat | M3.13 |
| `lrv_matches_master`; stitched LRV seek; `zero_copy_lrv_matches_copy` | SSIM recorded with σ, then gated at the floor − 3σ, with controls [amendment 17: gated at 0.7836 from 2026-12-04]; p95 < 150 ms | 2c; 2h | M3.14 |
| `exposure_step_after_match` | recorded on clip 9 [amendment 16: printed "Recorded, not gated", its floor above the gains-Off p95; σ the window spread]; < 2 LSB at p95 on take 17 | 2c | M3.15 |
| the full hw-test, take 16's 5.7K30 rows | every row passes or is reported with its number and stage; huginn's may read "pending huginn" | 2h, odin, huginn | M3.17 |

### 19.5 The performance targets (PROMPT.md:129-136)

| Target | Where it stands | M3's gate |
|---|---|---|
| The UI at display refresh | `gui_smoke` | `gui_smoke` stitched (M3.10, M3.17) [amendment 25: met on odin, 100 %, p99 17.1 ms] |
| 5.7K30 raw in real time on odin and huginn | odin: 143 fps per lens at 5.7K60 in the raw view (path B); huginn: VA-API pair decode 1.61 to 1.95× at 5.7K60, no engine run | `bench_playback_x5_stitched` on the synthetic 2×2880² and take 16; huginn's K2, when its answer comes [amendment 25: met on odin, 0 dropped, 108 pairs a second unthrottled; take 16 and huginn open] |
| 8K30 in real time, at least on proxies | the LRV decodes at 24 to 35×; odin raw 8K30 path B 81 fps per lens | the stitched LRV at 0 dropped (gated); raw 8K30 recorded [amendment 25: met on odin, the LRVs and raw 8K30 (clip 1) both 0 dropped, 73 pairs a second unthrottled] |
| A seek under ~150 ms on proxies | LRV exact seek p95 21 to 22 ms; raw 8K p95 370 to 380 ms | the stitched LRV pair seek, p95 < 150 ms [amendment 25: met on odin, p95 50.6 ms at worst] |
| A reframed 4K30 export at real time | 33.9 to 34.0 fps from 5.7K equirect (H.264 at High: 33.96 at 0663e05, 33.92 at 5316176; 32.5 at 6993987) [amendment 7], decode-bound; raw 8K has 1.8× the pixels; huginn has never run an export | `bench_export_4k30_from_insv` ≥ 30 fps over the whole export from 5.7K30 (600 frames) and from 8K30 (all of clip 8) on odin, and on huginn when its answer comes, after K1's and K4's ladders; a miss goes to Pat as a decision card with the stage times [amendment 25: not measured from raw files: AMD's VA-API encoders are off (D81), and both benches skip there] |

The stitch shader's cost is P-SHADE's (≤ 0.8 ms at 1080p, ≤ 2.0 ms at 4K on odin).

### 19.6 Budgets for Tier 1

Each new suite prints its time against its budget: camera ≤ 1 s, its 100k run apart (M3.2);
sphere's properties and rung 0 ≤ 30 s in release [amendment 4: in a debug build, sphere and synth at
opt-level 3] [amendment 14: 33.4 to 34.3 s quiet at 01f354f, 34.5 s in M3.13 unit (d)'s props run; the row kept at 30 s and looked at again when M3 is done] (M3.3); metrics, seam self-tests, the
attribution matrix and rung 1 ≤ 15 s (M3.4, measured: about 13.6 s on four free cores in the debug build, the instrument binary 10.4 to 10.6 s of an 11 s share with none to spare: amendment 5); rung 3 and `frame --reference` ≤ 3 s [amendment 8: 4.5 s, measured 3.60 to 3.67 s] (M3.5, its own render of rung 1's pair included: amendment 5); the fit's
recovery ≤ 15 s (M3.6: at about 70 ms for one candidate's strips and signature on one 768² frame, the 15 s holds at most about 200 such evaluations, and stage F as 8.4 writes it takes 220 a class at every step, so M3.6 steps on predicted fields or states its budget, amendment 5; 2 pair renders, 20 encoded frames, stage G on about 40 candidates and stage F on the survivors over 5 frame sets [G]; the 6-geometry and out-of-family runs are `fit-matrix`'s, 8.5) [amendment 11: measured 81.1 s (81.0 to 91.5 s), render's `fit` binary 11.81 to 12.24 s against its own 3 s, and the slice's four new binaries about 121 to 125 s in all, 129.45 s in the check at 8737519; the row kept at 15 s while Pat's card of 2026-11-29 is open] [amendment 13: by Pat's choice of 2026-12-01, `fit_recovery` and `rig_fit_e2e` run before every push to main in `cargo xtask check --merge`, not in every check; the fit's suites left in every check take 14.6 to 15.5 s, about 14.7 to 15.7 s with M3.6's `--geometry file=` test in `frame_insv`, about the row's 15 s, as Pat's card said]; the goldens binary + ≤ 7 s (M3.7, its own renders of rung 1's pairs included: amendment 5) [amendment 10: measured about 10.0 s, about 10.5 s with its harness tests; the row kept at 7 s while Pat's card is open] [amendment 11: Pat chose on 2026-11-28 to keep 7 s and look at it again when M3 is done]; the lock ≤ 10 s (M3.8, measured: its 32 tests 5.3 to 5.9 s alone and 6.7 to 7.4 s beside four busy loops, 5.5 s alone after D77's compute mips, none measured under load since: amendment 6); schema, edits
and agents ≤ 3 s [amendment 9: 5 s, measured 4.7 to 4.9 s; 5.45 to 5.75 s after its fix round, and 6 s from Pat's choice of 2026-11-13] [amendment 15: set on serial runs; agent `tests/project.rs` alone takes 9.65 to 11.44 s serially at c928dde, 10.3 s at 685ffa0] (M3.9); app kittests ≤ 10 s (M3.10, M3.13) [amendment 12: M3.10's two binaries measured 26.4 to 26.9 s at a35f384, 20.3 to 20.7 s at 7685b6d; the row kept at 10 s and looked at again when M3 is done, as for M3.7's] [amendment 14: M3.13's new binaries print budgets of their own, and with the binaries it grew it adds about 64 to 67 s at 825a3de, where unit (d) reckoned about 53 s; the line is about 73 to 74 s by M3.10's count and 122.6 to 125.7 s by M3.11's at 2b9c23b; the row kept at 10 s and looked at again when M3 is done]; export parity and controls ≤ 15 s
(M3.11) [amendment 13: about 167 s more at 2b841a9; by Pat's choice of 2026-12-01, rung 4's export comparisons (`stitched`, about 96 s, and the three end-to-end tests, about 56 s) run before every push to main in `cargo xtask check --merge`, and the everyday check keeps about 120 s of M3.11's growth; the row kept at 15 s and looked at again when M3 is done]; LRV ≤ 5 s [amendment 17: about 37.7 s in one session at 48bf48f, each unit past its share; the row kept at 5 s and looked at again when M3 is done]; exposure and profiles ≤ 3 s each [amendment 15: profiles about 8.4 to 9.8 s at c928dde, two windows and the CLI's renders the cost; the row kept at 3 s and looked at again when M3 is done] [amendment 16: exposure about 157 to 167 s in M3.15's fix round, each unit past its share; the row kept at 3 s and looked at again when M3 is done]; GoPro's synthetic EAC rungs ≤ 10 s (M3.18) and the caps' rows and parity ≤ 3 s (M3.20) [G]. M3 adds at most about 135 s [amendment 9: about 137 s; about 138 s with the M3.9 row at 6 s] to `cargo xtask
check`; each slice note records the growth.

## 20. Dependencies and provenance

- **No new third-party crates.** The protobuf walker, the GPMF header walk and the
  Levenberg–Marquardt solve are hand-written; the fit's threads use `std::thread::scope`; `rig-fit`
  uses `clap` and the caps use `image`, both already in the workspace. `deny.toml` doesn't change
  and gains no git source. libx265 lossless comes from the FFmpeg we link.
- **Inside the workspace** (D22's rows and D28's layout updated in the slice that makes each
  change): `spherecut-camera` (insta360, later gopro and dji, `known`, `profile`) depends on core
  and sphere, and media on it; sphere gains `fisheye::Unified`, `KbLens` and `rig`; render gains
  `rig`, `seam` (signature, fit, gain), `SourceKind` and the weighted compare; media gains
  `track_timing` and `stss`; core gains `project::source` and `dirs`; cli gains the `fit` feature.
- **telemetry-parser is not used in M3** (D62): neither for the X5's trailer nor for DJI's
  calibration, not even as an oracle. PLAN's "via telemetry-parser where it fits" is clarified in
  M3.0, and M4 still decides whether it parses the IMU (DECISIONS.md's Open item, updated to say
  so). **OpenOSV**'s `proto/dvtm_osmo360.proto` (Apache-2.0; its NOTICE is kept if any code is
  ported) gives 18.2's field numbers, never telemetry-parser's DJI protos or `rig.rs`.
  **max2sphere** is built out of tree as a reference renderer for GoPro only.
- **Used with attribution:** Gyroflow (GPL-3.0-or-later) for the inverse's method; the Mei paper and
  OpenCV omnidir for the model; max2sphere (Apache-2.0) and gpmf-parser (Apache-2.0 or MIT) for the
  EAC geometry and the KLV layout; FFmpeg's `v360` for the YouTube EAC layout that synth writes
  (18.1); nadir-patcher (Apache-2.0) for the cap's radial mapping (its orientation is ours, 18.3).
  As facts and ideas, never code: GyroView (MIT) for map C and its V6 reading; raw360-formats (MIT)
  for map B and the same reading; orbis-reframe (GPL-3.0-or-later; its `src/insv/` MIT OR
  Apache-2.0) for map A and its own V6 reading. **Never used:** rule 7 of 4.1.

## 21. Risks, most serious first

| # | Risk | Retired or contained by |
|---|---|---|
| 1 | **The geometry conventions are wrong, or can't be settled.** A 1.2 % focal error is 41 px at the seam at 8K, V3 against V6 8 to 17 px per lens and the V6 reading 12 to 33 px [C]; each looks like a bad stitch, clip 8 can't tell the scale [amendment 7: without a depth prior; F017] or a tilt from parallax, and twins differ by a turn the seam cannot see (6.2). | *Retired by* the attribution matrix and the planted-truth recovery with hard neighbours and with truths whose expected verdicts are open or fitted (M3.4, M3.6, `fit-matrix`), which prove the fit tells them apart where the take determines them and says so where it does not; the provisional call on clips 8 to 10 (M3.6); take 14 for scale and the floor and take 15 for the side (M3.12), under rules fixed in advance. *Contained by* geometry as data (no code waits on an answer), equivalence classes, `Extrinsics::Fitted`, and the redirect to an own calibration (8.7), which needs no new feature. |
| 2 | **The instrument is wrong**: a biased estimator, or synth and sphere sharing a convention bug. | *Retired by* independent code for the lens model, the extrinsics and the strings (4.1 rule 2), the self-tests against pure resampled shifts, prediction against measurement for every control, the cross-scene condition, the outside checks (8.8), and the real-footage floor measured before any gate. The common-mode check resolves about 0.5° of common slip on `Grid`, with 0.04 dB to spare, and none on `SeamLines`; M3.21 re-judges the thresholds amendment 5 relaxed [amendment 7]. |
| 3 | **Takes 14 and 15 come late or can't be used.** | *Contained by* the provisional entry from clips 8 to 10; only M3.12 waits for the takes; the usable-take rule turns a bad take into a precise re-take request. |
| 4 | **The seam tears, or the lock freezes it.** `pick`, upload, catch-up and the end are per stream today [F], and an all-or-none present on top of them would freeze the view whenever a lens lags (9). | *Retired by* P-TRK before the lock, the pure `pick_pair` and its property, the group base and the group `until` (9), the content readback with its lock-off control, the pacing test with its control, the slot floor, P-LOCK on odin with 8K25, and the content-based offset test (k = 0 by 5σ). *Contained by* the `pair_resync` backstop, and the raw view when a lock is refused. |
| 5 | **Decode throughput.** The 4K30 export from 8K30 raw needs about 1.8× today's decode [G]; on odin, beside a VA-API H.264 encode of a 3840×2160 frame at 30 fps, the 8K30 pair's slower lens decodes at 33.2 to 33.3 fps serial and 32.0 a thread a lens on Vulkan Video download, 18.5 and 14.2 on VA-API download and 13.6 and 13.7 to 13.8 in software, and alone Vulkan Video decodes the pair at 78 to 79 fps a lens (perf.md's K1 table and its eleventh run, which amendment 4 quotes; K1 is Redirect 2) [amendment 7]; huginn has VA-API only, at 1.10× to 2.40× real time for that pair (33 to 72 fps a lens), unstable, and has never run an export or the engine on a pair. | *Retired early on odin by* K1 in M3.1 and its ladder (Vulkan Video download, then M3.11b). *On huginn, retired when its answer comes* by K2 (path A by D25's revisit rule) and K4 (M3.11b's path A row); until then its export and 5.7K30 rows read "pending huginn". If a target still misses, Pat gets a decision card with the stage times and options (section 12). |
| 6 | **Memory.** The export holds 10 decoded lens frames at 8K, 221 MB [C] (two pairs in the channel, each decoder's current and next frame, the pair being rendered), before FFmpeg's own frames and the download pools; slots take 177 MB; path B's pool may reach about 707 MB; D42's slump doubles. | *Retired by* K3 against its one-lens baseline, with its levers in order (the software fallback's frame threads, the download pool's size, `DECODED_AHEAD`, then M3.11b), and the RSS rows in M3.1, M3.11 and M3.17. |
| 7 | **Projects made under a provisional geometry outlive it.** | *Retired by* status and evidence in the project, the comparison on load (11.4), the notice and its edit, `check`'s rule, render's warnings, and the test that an old project renders the same bytes until Pat accepts. |
| 8 | **Exposure matching breaks "export matches preview".** | *Retired by* one zero-phase track stored in the project and read by every renderer, the parity test with its causal-filter control, and the stale basis. |
| 9 | **Mip bleed** at the black corners and between the LRV's halves. | *Retired by* the margin that grows with λ, one slot per half, and `dfish_mask_margin`, `dfish_lod_heatmap` and `lrv_packed_vs_pair` with their controls. |
| 10 | **Cross-crate slices overload agent teams.** | Slices of one or two layers each (section 22), interfaces fixed in a slice's first commit, a reviewer per unit, and a fresh review after any slice over about 3,000 lines. |
| 11 | **Tier 1 cost and the cloud disk.** | Per-suite budgets (19.6), printed wall times, temporary synthetic media under 50 MB, the costly fit matrix behind `xtask fit-matrix`. |
| 12 | **Provenance.** | Rule 7 of 4.1 in every review, our own generic Euler space, a Studio export only ever compared against. |
| 13 | **No GoPro or DJI samples.** | The synthetic EAC round trip, "done pending samples", DJI's finding with its stitched-export path; nadir moves first if samples are missing. |
| 14 | **The shader's cost.** | P-SHADE, with the analytic Jacobian as the redirect. |
| 15 | **The project format isn't Pat's yet** [amendment 7]. Schema 2, its migration and the three ops build on JSON, D47's working choice; another format would reach `folder.rs`'s lock and history files, the undo budget and the CLI's documented errors, not only `core::project::file`. | *Contained by* M3.9 checking D47's Open card before it starts, and asking Pat if it is still open; a different answer moves schema 2's file layer, not its model or ops. |

## 22. Slices

### 22.1 The table

Each slice branches from main, ends with the push rule (4.1 rule 6) and merges with `--no-ff` on
its own. **HW**: odin by Remote Control, or huginn by a prompt Pat pastes (nothing waits for
huginn's answer: its rows read "pending huginn" until it comes, and go into perf.md whenever it
does, 4.4). **Samples**: "the 14" are Pat's files in the cloud; take numbers are SAMPLES.md's 14 to
17. Clips 1 to 4 are files 004 to 007 (8K30, 8K25, 5.7K60, 4K120) and clips 8 to 10 are files 008
to 010 (`docs/formats/insta360.md:21-29`) [F]. The units (a, b, c…) are one agent's work each, with
one reviewer each.

| Slice | Delivers (units) | Depends on | Done when | HW | Samples | Pat sees |
|---|---|---|---|---|---|---|
| **M3.0** Facts first | (a) `track_timing`, the `stss` reader, `samples_x5_tracks_equal` (P-TRK and its LRV part); (b) the dropped-project fix (13.1); (c) `testkit::control::must_fail`, `testkit::tier2::require_samples_cpu()` (Tier 2c's gate, needing only `SPHERECUT_SAMPLES`; 4.4) and `samples-roles.toml` (with take 14's tripod height once Pat's note gives it, which 8.4's ground model reads), as M3.0's first PR, merged on day one [amendment 3: merged with the rest of M3.0]; (d) the corrections of 5.4, PLAN's telemetry-parser line (20; clarified, not amended), DECISIONS.md's telemetry-parser Open item updated to "M3: not used (D62); M4 still decides IMU parsing" (SAMPLES.md's takes 14 to 17, with clip 12 conditional on question 2 and take 14's vertical edges, second heading and tripod height, are committed with this plan) | none | (c) merged before M3.1, M3.2 and M3.3 begin; P-TRK's verdict per field in PROGRESS, with the branch taken; the bug test fails on main and passes; `samples_x5_tracks_equal` passes in the cloud by 4.4's command with `SPHERECUT_TIER2` unset, and `require_samples_cpu` skips when `SPHERECUT_SAMPLES` names a missing folder (its control) | none | the 14 | an agent's `.insv` project stays open (raw view) |
| **M3.1** Pair decode | (a) `synth::code` corner codes; `mux_video_streams`' MP4 output, which keeps each track's time base; the two-track MP4 perf clips, 600 frames each as M2's are (`crates/synth/src/media.rs:882`) and coded per mode as 7.2 says; the 2×64² two-track test files with a length and a GOP per track; (b) `bench_export_pair_decode` (serial and per-lens threads, three paths; the gated rows beside a VA-API encode by K1's rule; RSS against a one-lens run, each run in its own child process, 4.3), and rows for the two-track perf clips in `bench_playback_x5_raw` (K2's engine half); (c) huginn's prompt as one paste (4.3) | M3.0 (c) | K1 and K3 verdicts on odin in perf.md with the branch taken; D52's update drafted (K1 expects Vulkan Video download to win on odin); M3.11b opened or closed on K1; each perf clip's per-track bitrate, IDR interval and NAL types in perf.md beside the masters', with the too-easy flag per track; huginn's prompt sent, saying how long the perf clips take to make. It merges on odin's numbers alone: K2 and K4 go into perf.md whenever huginn answers (D25's revisit rule applies to K2, and M3.11b reopens for huginn if K4 or K2's export half fails), and M3.17 takes them up if they haven't come | odin; huginn by prompt, not waited for | 1 to 4 (8K30, 8K25, 5.7K60, 4K120) and 9 (K1's gated row) | huginn's one-paste prompt, with about two hours of making clips before its benches |
| **M3.2** Camera crate | (a) trailer, index, records and limits (5.1); (b) the walker, metadata, strings parse and print (5.2); (c) `companions`, `verify_companion`, probe, doctor `--file`, `cli-json.md` (5.4); (d) synth's own trailer writer and string printer from numbers | M3.0 (c) | 5.5's properties at 100k; the cross parse; every trailer fault a clear error with its offset; both Tier 2c tests on the 14; probe's contract test, which also pins the old shapes (the CLI's `camera` object keeps `layout` and `evidence` beside the new `serial`, and the agent's summary `camera` stays a string beside the new `camera_detail`); each camera reader (`read_trailer`, `read_record`, `verify_companion`) panics on a thread marked as the UI thread (5.1); clips.rs's tests unchanged | none | the 14 | `spherecut probe` names the camera, serial, firmware, lenses and calibration |
| **M3.3** Lens maths | (a) `Unified`, `Canonical`, V3's reading and `V6Reading` (21 values), the inverse, `limit_theta`, `KbLens`; (b) `sphere::rig` (6.2) with `rig::theta_frame` (6.1); (c) `synth::lens`, `synth::lens::compose` with its hand-worked unit tests, `RigTruth`'s ground plane, per-lens time offset and rolling-shutter readout, the per-binary render cache (7.1), and `SeamLines`; rung 0 | M3.0 (c) | 6.3's properties at 100k in ≤ 30 s; rung 0 on every truth model; all 1152 `EulerConv` values and all 21 `V6Reading` values distinct; `euler_twins_are_quarter_turns` (6.2): the twin groups for sampled stored angles, whose common rotations are exactly the quarter turns about Z once stage G's −Z filter is applied; synth's self-tests, `compose`'s hand-worked values among them; `Rig::build` agrees with `compose` (6.3's Against synth) | none | none | nothing |
| **M3.4** The instrument | (a) weighted metrics (8.1); (b) `reference::render_rig` with debug modes 4 to 7; (c) strips, shifts, signature and self-tests (8.2); (d) the attribution matrix (8.3); rung 1 with every control | M3.3 | each control fails and is attributed to the term 8.3's step 1 predicts (prediction within 0.05 px rms, crosstalk under its bound); the common-mode control passes every seam check and fails the comparison with the ideal (4.2); rung 1 within 4.2's thresholds [amendment 7: met as amendment 5 sets out, after measuring: `SeamLines`' common-mode margin recorded, not gated; the band control a 0.5° yaw; 0.05 px in strip pixels]; 3.4's budget matches the images; within 19.6's budget (≤ 15 s) | none | none | nothing |
| **M3.5** The file (review: F038, F137, F141's 7.2; amendment 7) | (a) `write_insv` (N-track `Mp4Writer` [amendment 8: each lens alone, muxed with the AAC], LRV, faults); (b) `to_calibration`, `known` with the placeholder entry, probe's geometry blocks; (c) `Still::open_pair` and `frame <insv>` on the CPU reference; rung 3's CPU half | M3.2, M3.4 | rung 3's planes hash equal and its render equals rung 1's; each trailer `InsvFault` (`TruncatedTrailer` to `VarintOverflow`) a clear error naming the record (5.5); ≤ 3 s [amendment 8: 4.5 s]; `frame` of clip 8 renders in Tier 2c | none | 8 | nothing new (placeholder geometry) |
| **M3.6** The fit, provisional (review: F017, F019 to F021, F026, F029, F041, F060, F067, F138, F139, F143; U13; amendment 7) [amendment 11] | (a) `render::seam::fit` (8.4); (b) `rig-fit`, `xtask fit-matrix` (from then on part of 4.1 rule 6's push rule for any slice that touches `render::seam`, `sphere::rig` or `synth::lens`); (c) `fit_recovers_planted_geometry` (8.5); (d) the run on clips 8 to 10: `known`'s provisional X5 entry, `samples_lens_offset_is_zero`, `samples_thumbnail_orientation` (Pat agreed, 2026-11-01), P-GAIN's first numbers | M3.5 | 8.5's expected verdicts met in Tier 1 and in `fit-matrix`, the redirect and out-of-family truths included; `docs/research/m3/fit-clip{8,9,10}.md` with σ, the ranking, each question settled or open, the directions stage F leaves undetermined, and the fine class open on clips 8 to 10; the image circle's centre on both lenses against readings A to D's principal points (U13) [amendment 7]; the X5 entry written from the run whatever the rules decide (the decisive value, the redirect's, or the best candidate as "best of N, not decisive", 8.6), the placeholder kept, with `stitchable: false`, only if clips 8 and 10 fail the gross rule; k = 0 by 5σ or the offset recorded; D64 and D65's fit half drafted (D65's instrument half is M3.4's: amendment 5) [amendments 8 to 10: D64 was drafted in M3.5, so M3.6 adds the fit's half to it; amendment 9's choices 6 and 11 (M3.6, merging after M3.9, carries its change into schema 2 with `tz`'s form and `window_offset`, as schema 3 if it changes the file, and its brief is refreshed before it launches) and amendment 10's hand-on to M3.6 (the table refusal's own words and its test) also apply to this slice] | none | 8, 9, 10 | **the first stitched stills of clip 8** (`spherecut frame`), with the provisional numbers; if the gross rule fails, a note that says so and what the design note will look at |
| **M3.7** Stitch on the GPU (review: F025, F039, F055, F066, F120; the list budget; amendment 7) [amendment 10] | (a) `fs_rig` and its structs (10.3, as amendment 5 corrects it: the weights where no feather weighs, the mask's θ in angle, an output on the strips' grid); (b) the key, group 3, the rig uniform and each `LinearTarget`'s `rig_group` (`layouts::view_rig`), group 2's `layouts::sampler_caps` with `Projector`'s caps-off groups, `SourceRef`, `pack` with the frame's gains, and `StillRenderer`'s pair through `render_from` on all three upload paths (`SourceFrames`, `LensFrame`, `PlaneSource`) (10.1, 10.2, 10.4); (c) the `dfish_*` goldens, rung 2; (d) `frame` and `look` on the GPU through `agent::still`'s pair path (two `copy_out`s under path B, two imports under `--zero-copy`, the bytes otherwise, then `render_blurred`) [amendment 10: frame alone; look decodes by the bytes], and frame's hints (14); (e) RADV goldens and P-SHADE | M3.4; merges after M3.5 (rung 3's GPU half, `frame` and `look`) | the 24 old goldens byte-identical; each new row and control on lavapipe, three identical runs; the naga interface test; `a_pair_renders_alike_on_every_upload_path` byte-identical on lavapipe, with its swapped-buffers control differing; RADV goldens and P-SHADE's verdict on odin, and `zero_copy_pair_frame_matches_the_copy` under VA-API (DMA-BUF) and Vulkan (path B), against a software decode, strict, with the pair check's signature label; nothing renders into a slot's 8-bit planes (D77; amendment 6) | odin | none | a stitched still in about a second; agents' `look` at an `.insv` (shown to Pat under M3.6's geometry) |
| **M3.8** Frame lock | section 9: (a) `MediaBackend::track_timing` (`FfmpegBackend` from P-TRK's MP4 tables, `None` otherwise), the open checks, `LockRefused` and `LensShort`; (b) `pick_pair`, `unpaired_presents` over every stream, `pair_wait`, `pair_resyncs`; (c) the group base in `FrameCache` (`set_group`, Tg as the members' playhead), the group `until`, group seeks and the end, the resync backstop; (d) slots and their floor of 2 per member, per-lens fallback; the `PerStream` test backend and the readback tests | M3.0 (`track_timing`); M3.1 (`mux_video_streams`' MP4 output, the corner codes, the two-track MP4 perf clips and the 2×64² test files) | `pick_pair`'s property at 100k; `a_locked_pair_never_shows_mismatched_frames` at 0 unpaired by tag and by content, its lock-off control above 0 on both; `a_locked_pair_paces_to_its_slowest_lens` meets the pacing rule in every case and its control fails; each planted fault refused by name, and the one-frame-short lens locked and ended at the shorter lens with one `LensShort`; the slot floor unlocks within `WAIT` and its no-floor control times out; the fallback test keeps lens 0 on hardware with one notice; old two-stream tests pass; on odin 0 unpaired by tag and by corner code, `zero_copy_pair_matches_copy` (9), and P-LOCK's verdict (8K25 on path B included) with the slot count | odin | 1, 2, 3, 4 (P-LOCK's 8K30, 8K25, 5.7K60 and 4K120) and 9 (real-time play), and M3.1's MP4 perf clips | the raw view never shows the lenses at different frames, and a lagging lens slows the pair instead of freezing it; `unpaired` and `pair_wait` in the overlay |
| **M3.9** Schema 2 (review: F031 to F034, F036, F038's ξ bound, F049, F051, F063; F021's and U13's types in schema 2; the list budget; amendment 7) | section 11, once D47's Open card is checked (risk 15): (a) the model, migration and `validate`; (b) the three ops, their inverses, examples and core's per-op samples (`core/tests/project_edits.rs:1095`); the reference project's optional camera media 11 [amendment 9: 12], a synthetic `.insv` the agent test writes and probes; agent `edit()`'s server-side expansion of `set_source`'s camera form and `wired()`'s filter for it (11.3); 11.4's comparison in `check`, `render` and the summary; (c) `project_media`, 11.5's export and viewer fixture, agent `project create`, the `not_yet` refusals [amendment 9: until M3.11, in agents, `render` and `frame --project`] | M3.5 | both fixtures; the edit property at 100k; `validate` at each bound; the missing-`source` refusal; `project_create_x5` (Tier 2c) gives the trailer's hash; D57's example test with 24 ops, the three new ones applied to media 11 [amendment 9: 12] and undone exactly (`set_stitch`'s example setting both a tune and gains), `set_source`'s camera form read from the file (11.3); an old project renders the same bytes under a newer (fake) table entry | none | 8 | agents' projects of `.insv` files record camera, calibration and geometry; agents tag a file as equirect with `set_source` |
| **M3.10** Stitched in the app (review: F025, F044, F045, F047, F068; amendment 7) [amendment 12] | 13.2, 13.3 without profiles, 13.5, 11.4's notice: (a) open flow, `Doc.rig`, `DrawKey`, "Stitch it" and "Treat as equirect" (`set_source`, 18.2), and a `Known` entry with `stitchable: false` shown as lenses with a notice (5.3); (b) viewer, overview, Raw lenses, the lock's notices (`LensShort`, and `LockRefused` by its field, the slot-floor unlock's `"slots"` and a failed member's `"open"` among them, which the app now passes over: amendment 6); (c) the Stitch pane [amendment 10: it shows each lens's band as F025 built it]; (d) kittests and smoke, with the perf clips as `.insv` files (synth's trailer appended, 7.2) | M3.7, M3.8 (with P-LOCK's verdict as amendment 6 scores it, a Kill meaning 4.3's design note on the upload schedule first; Pat's answer on capping the all-trailing `until` [amendment 7: no cap for now, so no longer waited for]; and, if D77 doesn't hold on odin, Pat's call on zero copy's default on RADV/GFX11), M3.9, M3.1 (the 2×2880² perf clip `bench_playback_x5_stitched` gates on, 19.4); what Pat sees waits for M3.6 | rung 5 within 1 LSB on 11.5's fixture, its `Tune::default()` control missing; 13.5's kittests, among them "Treat as equirect" in one undo step and the `stitchable: false` notice; on odin `gui_smoke` on clip 8 at 8K30 ≥ 99 % presented with UI p99 within refresh, its stitched run under the raw view's pair gates (locked, 0 unpaired, 0 resyncs, drops counted as pairs: amendment 6), and `bench_playback_x5_stitched` (19.4); seam screenshots in the note, under M3.6's provisional entry (if M3.6 hasn't merged, the note says "placeholder geometry" and the screenshots wait for it) | odin | 1, 3, 8, and M3.1's 2×2880² perf clip | once M3.6 has merged, **clip 8 plays stitched** under its provisional geometry; per-lens numbers in the Stitch pane |
| **M3.11** Export from the pair (review: F046, F052, F053, F086, F094, F095; the list budget; amendment 7) | section 12: (a) decode, `Held`, the zip and `pairs_ahead` (D56's lead counted in pairs); (b) every project renderer takes the pair, `not_yet` gone; (c) parity, controls and benches; (d) the end-to-end note | M3.7, M3.9, M3.1's K1 verdict; merges after M3.10; its note (d) waits for M3.6 | rung 4 flat (on a side seam) and 360 on 11.5's fixture with its four controls (lens 1 late, both late, the tune dropped, gains off on the Auto twin); an export of an `InsvFault::LensOneFrameShort` file ends at the shorter lens with the viewer's warning ("lens B has N fewer frames"), on the frame the player ends on; the app's `the_export_yields_while_a_locked_pairs_lens_lags` with its per-slot control; on odin `stitched_export_matches_preview` at M2's VA-API floors (47.7 / 50.1 dB) with the frame-late and planted-gain controls, and `bench_export_4k30_from_insv` over the whole export from 5.7K30 (600 frames) and 8K30 (all of clip 8), where a miss goes to Pat as a decision card with stage times; huginn's rows read "pending huginn"; **the note to Pat**, under M3.6's provisional entry: commands, what to look at, the geometry's status, limits | odin; huginn when it answers | 1, 8 | once M3.6 has merged, **clip 8 exported stitched**, flat and 360, from the window, the CLI and agents [amendment 13] |
| **M3.11b** (only if K1 fails, or K4 or K2's export half when huginn answers) | the export decodes onto its own device through path B or A (4.3), each lens's planes reaching `render_yuv`'s `Pair` as `PlaneSource::Buffer` or `Imported` (10.4) | M3.11 | section 12's done-when with the decode stage under 25 ms a pair at 8K30 on odin; where K4 or K2's export half failed, huginn's path A row at ≥ 30 fps, reading "pending huginn" until its paste returns | odin; huginn in that case | 1, 8 | the 8K30 export at real time |
| **M3.12** Geometry settled (review: F028; U14; amendment 7) | `rig-fit` on takes 14 and 15 under 8.6's rules (clip 12, once Pat exports it, compared where the fit leaves a question open, as Pat agreed on 2026-11-01); `known` settled or redirected (8.7); `screen_side_track`; seam rows gated; insta360.md updated | M3.6; takes 14 and 15. Nothing waits for it: until they come, PROGRESS lists it as waiting on them, the X5 entry keeps M3.6's provisional numbers and the `seam_quality_*` rows stay recorded | each row of 8.6 settled by its rule or written up as open with its numbers; `seam_quality_take14` and `_clip8` gated at the floor + 3σ, σ as 8.4 defines it; `samples_binding_take15`; D64 final; a short review of its own, since it may come after M3.21 | none | 14, 15 | the badge reads "measured"; lenses named front and back; one notice on older projects |
| **M3.13** Fine-tune (the list budget, section 14; amendment 7) | 13.4: (a) Alt-drag and the q drag; (b) Measure seam and Estimate distance as jobs; (c) `look mode: "seam"`, the agents' recipe, `docs/agents.md` | M3.10 | the drag is one undo step, keeps its point within 0.5 px and shrinks the signature; Measure seam and `look seam` report a planted 0.5° roll as 0.5° ± 0.05°; Estimate distance finds q within 0.05 m⁻¹ at R = 1.5 m; the recipe replays within budget; `estimate_distance_stands_aside_while_playing`: no frame decoded while the viewer plays, Cancel ends it at once (13.4) [amendment 14: before its next frame, decoded or fitted, or once the fit's solve in hand returns]; odin's `gui_smoke` with a seam drag | odin | none [amendment 14: clip 8, for H1 and H2] | **a seam number with its dominant term and a hint**; drags the seam |
| **M3.14** LRV proxies (review: F096; amendment 7) | section 15: (a) `render::upload::Columns`, `Columns::buffer_planes` and `upload_from_buffer`'s end check at wgpu's own rule; (b) the proxy's lock group: `LockSpec.columns` (M3.8 built `LockSpec` without it, and no test yet opens two members over one stream: amendment 6), the upload pass's per-member columns, VA-API's download for a member with columns, and `a_packed_proxy_never_shows_its_halves_apart`; (c) companions in the app, the time map, the `proxies` setting and toggle, rung 6 through the viewer, `lrv_packed_vs_pair`; (d) the Tier 2 rows (`lrv_matches_master` recorded, `zero_copy_lrv_matches_copy`, the seek and drop benches on path B) | M3.10 | rung 6 through the app's viewer with its control; `lrv_packed_vs_pair`; the frame-map and `Columns` properties at 100k; the `Columns` upload test and `shared_vulkan.rs`'s packed case byte for byte, each with its control; `a_packed_proxy_never_shows_its_halves_apart` at 0 unpaired and its lock-off control above 0; `never_blocks` with an `.insv` beside its LRV and the proxy toggled on and off, backend gated and harness thread marked, with its `read_trailer` control (13.5); an export with proxies on reads the master; `lrv_matches_master`'s median SSIM and σ per pair recorded with both controls, then the row gated at the lowest median less 3σ in a reviewed change; on odin, on path B (D42), `zero_copy_lrv_matches_copy` (against a software decode, strict, with the pair check's signature label: amendment 6), the stitched LRV seek p95 < 150 ms and 0 dropped [amendment 17: held as amendment 17 gives it, `lrv_matches_master` gated at 0.7836, odin's four rows pending] | odin | the 7 LRVs | 8K clips scrub on the LRV; a proxy toggle |
| **M3.15** Exposure match | section 16 | M3.10, M3.11 [amendment 16: built on M3.16's tip, so it merges after M3.16] | the estimator's properties at 100k, the ramp against the truth through the same filter with its causal-filter control (16); `dfish_exposure_match`; export parity with Auto and its causal-filter control; the stale-basis test; `analysis_stands_aside_while_playing` (13.5); an agent's Auto analysis runs as a D58 job that ends in one "Exposure match" edit, never inside `edit`; `exposure_step_after_match` recorded on clip 9 (gated on take 17 if it comes); P-GAIN's default | none | 9 (17 if it comes) | no colour step at the seam, in preview and export; the slice note gives P-GAIN's numbers on each take and the exposure default they set (Off or Auto) |
| **M3.16** Profiles | section 17 and agents' `apply_profile` | M3.10 [amendment 15: built on M3.13's tip, so it merges after M3.13] | section 17's tests; `skill.rs` on `core::dirs` with its tests unchanged | none | none | saves the tune for Pat's X5; new clips open with it |
| **M3.17** X5 hardware pass (review: F056, F065; clip 12 from take 16; amendment 7) | the full hw-test on odin; huginn's prompt; take 16's rows; `gui_smoke` on clip 8 stitched with an Auto analysis pending (13.5), at ≥ 99 % presented and no more frames dropped than the run without it; perf.md; 19.5 filled; Pat's eye-check list; PLAN's X5 ticks | M3.10 to M3.16 except M3.12 | every Tier 2h row on odin passes or is reported with its number and stage; huginn's rows are in perf.md with K2's and K4's rules applied, or read "pending huginn" with the date its prompt went out; neither blocks M3.21. Without take 16 the 5.7K30 row is gated on the synthetic 2×2880² clip alone, and without take 17 the exposure gate stays recorded on clip 9 (question 1) | odin; huginn by prompt | 16 and 17 if they come (optional) | the performance table and an eye-check list |
| **M3.18** GoPro MAX | 18.1 | M3.7, M3.8, M3.9, M3.10, M3.11 (rung 4 is the export; the app shows `.360` files) | synthetic EAC rungs 1 to 4; `eac_*` rows with controls; with samples, max2sphere's floor and the lock tests; else "done pending samples" | odin (goldens) | GoPro set (optional) | `.360` files stitched, given samples |
| **M3.19** DJI Osmo 360 | 18.2 | M3.6, M3.7, M3.9 | with samples, `camera::dji` (OpenOSV's field numbers, `known` starting on `native_refine`), a provisional entry and the fit on an open-field take; without, dji.md's M3 state and the stitched-export test (probe's tag, then `set_source {"kind": "equirect"}` through agent `edit`) | none | DJI set (optional) | DJI raw stitched (in the app once M3.10 is in), or its stitched export tagged ("Treat as equirect", M3.10) |
| **M3.20** Nadir and zenith | 18.3, with each media's four `layouts::sampler_caps` groups made when its PNG loads and passed through `SourceRef` (10.2) | M3.7, M3.9, M3.10, M3.11 (parity with a patch is an export) | `nadir_fill`, `nadir_patch` (its glyph at both poles, with the mirrored control) and `zenith_fill`, with controls; parity with a patch; `set_caps`'s example and inverse | odin (goldens) | none | the tripod hidden by a fill or a logo |
| **M3.21** Docs and review (review: F003, F015, F125's wrong-output line; amendment 7) | D60 to D77 and the updates (23); ARCHITECTURE, PROGRESS, README, `cli-json.md`, agents.md, the format notes; a fresh review in four areas (camera and maths; render and the instrument; playback and export; app and agents) that reads the slice notes as well as the code; the fixes; the thresholds amendment 5 relaxed after measuring, re-judged, and track A's two standing checks, the supported MCP revisions and the window's non-edit actions against `docs/agents.md`, and a check that FFmpeg 9's two Tier 1 differences are settled on a 9.0.2 prefix rebuilt with 8.1.3's flags [amendment 7]; the note to Pat | all but M3.12 | the review's findings fixed or listed as known; PLAN's ticks, with the X5 geometry listed in PLAN and PROGRESS as waiting on takes 14 and 15 if M3.12 hasn't run | none | none | M3 done, or done pending samples (takes 14 and 15 for the X5's geometry; GoPro's and DJI's sets) |

### 22.2 Order

```
day one    M3.0 (c): must_fail and the Tier 2c gate, merged before M3.1 to M3.3 begin
           [amendment 3: merged with the rest of M3.0]
start      M3.0 facts     M3.1 decode     M3.2 camera     M3.3 maths
              │               │               │               │
              ├───────────────┤               │            M3.4 instrument ───────┐
              │               │               └──── M3.5 file (M3.2 + M3.4) ┄┄┄┄┄┄┤
              │               │                     │        │                    │
           M3.8 lock          │                  M3.6 fit  M3.9 schema 2      M3.7 GPU stitch
              │               │                              │                    │
              └───────────────┼──────────── M3.10 app (M3.7 + M3.8 + M3.9 + M3.1) ┘
                              └──────────► M3.11 export (K1; merges after M3.10): end to end
           M3.6 ┄┄► what Pat sees at M3.7, M3.10 and M3.11, and M3.11's note
then       from M3.10: M3.13 fine-tune · M3.14 proxies · M3.16 profiles
           from M3.11: M3.15 exposure · M3.18 GoPro · M3.20 caps
           M3.19 DJI (M3.6 + M3.7 + M3.9)
whenever   M3.12, once takes 14 and 15 are in and M3.6 has merged; nothing waits for it
last       M3.17 hardware pass, M3.21 review (all but M3.12)
```

M3.0's unit (c) merges on day one [amendment 3: merged with the rest of M3.0]; after it the four
starting slices share no code. M3.8 hangs
from both M3.0 (`track_timing`) and M3.1 (the MP4 mux, the corner codes and the perf clips), and
M3.10 also takes M3.1's 2×2880² perf clip. The longest chain to the end-to-end point is M3.3, M3.4,
M3.5, M3.9, M3.10, M3.11. M3.7 runs beside M3.5 and M3.9 and merges after M3.5; M3.8 runs beside
the rest once M3.0 and M3.1 have merged. The dashed lines are orders, not code: M3.7 waits for
M3.5's file, and what Pat sees from M3.7, M3.10 and M3.11 waits for M3.6's provisional geometry,
so the code of those three may merge first, with "placeholder geometry" in its note. At most
three slices are in review at once. M3.20 moves before M3.18 and M3.19 if GoPro or DJI samples
are missing. Without takes 14 and 15, M3.21 closes M3 as "done pending samples", and M3.12 runs
with its own short review when they come.

### 22.3 What each slice fixes first

A slice's first commit fixes the types its units share, with `todo!()` bodies and the tests'
names, so the units can work at once: the code blocks of its sections. For example: M3.0's unit
(c) is its own first PR [amendment 3: merged with the rest of M3.0], so M3.1 to M3.3 start with
`must_fail` and `require_samples_cpu`; M3.3's
`Unified`, `Geometry`, `EulerConv`, `V6Reading`, `Tune` and `Rig::build`, with
`compose`'s signature (M3.3's `Tune` holds no gains, so M3.3 needs nothing from core); synth's `Planted`, which M3.2's `print` (7.2) also takes, in M3.0 (c)'s day-one PR, so M3.2 and M3.3 both start with it; M3.7's
`SourceRef`, `RigUniform` (offsets naga-checked), `layouts::view_rig` and `layouts::sampler_caps`,
`SourceFrames` (`One(LensFrame)` or `Pair { lenses, rig, gains }`) with `LensFrame` and
`PlaneSource`, the new signatures of `render_from`, `render_blurred` and `render_yuv`, and
`pack(&Rig, [SlotGeom; 2], gains)`; M3.8's `LockSpec` (with its test-only switch for the group
base), `pick_pair`, the `MediaBackend::track_timing` signature with no default body, forwarded by every wrapper backend and answered by `SyntheticBackend` from its clip (9),
`PlayerEvent::LensShort` and the `PerStream` test backend, whose frame cost can be set for each
decoder it opens as well as for each file stream, so that M3.14 can slow one of two members over
one stream (M3.14 adds `LockSpec.columns`); M3.9's `Source` JSON with `DualFisheye.gains`, `Gains`
with `Gains::at`, `AnalysisInput`, the 16-hex-digit hashes (from core's `fnv1a64`, which M3.2 makes public, since its probe prints the calibration hash, 5.4), and the
ops' wire forms; M3.6's `FitReport` JSON and 8.6's rules as one `verdict` function, which always
returns an entry (8.6). A reviewer per unit checks against the done-when and rule 7 of 4.1. A slice
whose diff passes about 3,000 lines gets a fresh review before it merges.

## 23. Decisions to record

| D | Choice | Reason | Slice |
|---|---|---|---|
| **D60** | **M3's verification contract**: 4.1's rules; the round-trip ladder; every check with a control that must fail; independent instruments; floors before gates; Tier 2c in the cloud, gated on `SPHERECUT_SAMPLES` alone (`require_samples_cpu`); the slice note in place of a per-PR ledger | Conventions are M3's main risk, and they fail as "a bad seam". Only a measured number with a control and a floor tells a guess from a fact. The slice note carries the same rows without a second document to keep in step | M3.0 |
| **D61** | **Crates**: `camera` parses vendor bytes, with no FFmpeg; media depends on camera, never the reverse; lens maths and the rig in `sphere`; blending, the instrument and the fit in `render`; no `stitch` crate. Mei goes beyond PROMPT.md:79's "equidistant/equisolid plus polynomial". Updates D22, D28 | synth's checks, the reference, the fit and the project share the maths, and sphere already holds every projection. render holds the reference and builds at opt-level 2. A stitch crate would hold nothing of its own. The X5 writes Mei | M3.2, M3.3 |
| **D62** | **Our own trailer reader**: a hand-written varint walker, D15-style limits, `impl Read + Seek` inputs; every reader calls `core::blocking::may_block`, and the app reads only on its jobs; `companions` works on names only. telemetry-parser is not used in M3, not even as an oracle: neither for the X5's trailer nor for DJI's calibration block, whose field numbers come from OpenOSV's `proto/dvtm_osmo360.proto` (Apache-2.0). PLAN's line is clarified, not amended. M4 still decides whether it parses the IMU (DECISIONS.md's Open item, updated). Updates D15 | deny.toml forbids git sources; crates.io's 0.2.x predates the X5; its geometry is Studio-derived, and its DJI `rig.rs` takes the `far_11` default and the 0.038 blend from hooking DJI Studio (dji.md §11.2). The records' footers, the index and the byte-identical reprint check our walk on every file | M3.0, M3.2, M3.19 |
| **D63** | **The lens model**: `Unified` with one 13-term canonical distortion that every V3 and V6 reading maps onto (V6's d5..d12 through a generic `V6Reading` space of 21 values); `KbLens` with k1..k5 on its base, applied after the polynomial and carried per lens to the shader; forward only in WGSL; an inverse on the CPU that repeats strip-and-bracketed-Newton until the residual is under 1e-12, at most 20 passes; `limit_theta` bounds θ_max; `theta_frame` bounds the feather | It is what the camera writes. One canonical form makes the GPU, the CPU and the fit agree under every reading. The fixed-point inverse fails from about 74° on the X5, and three passes leave up to 2.1e-6 rad on Pat's numbers [C]. A reading named after a source would favour it. The X5's frame cuts its circle at about 99° to 103° [C] | M3.3 |
| **D64** | **Geometry is data**: `Geometry`'s fields with status and evidence; a generic Euler space of 1152 values with no direction field; twins (6.2) reported as one class, `upright` a quarter turn about −Z set by the up-and-down rule, and stage G keeping only values that put block 0's lens within 5° of −Z; a generic V6 space of 21 values; synth composes the extrinsics with its own code (4.1 rule 2); `Known` by model and firmware, provisional for unlisted firmware; M3.6 always replaces the placeholder with what clips 8 to 10 show (8.6), and keeps it, with `stitchable: false`, only if they fail the gross rule; projects store theirs, and only an edit changes it | Seven things are unknown and the readings in the wild conflict. Our own spaces keep provenance clean, and two compositions written from 6.2's text check each other. Storing keeps old projects' bytes. A placeholder that outlived the fit could show Pat a lens upside down | M3.5, M3.6, M3.12 |
| **D65** | **The seam signature and the fit**: strips through the CPU reference; NCC then Lucas–Kanade per 5° bin with its information; the harmonic terms; the attribution matrix; stages G, F and J with equivalence classes and the decisiveness rule; stage F on frames at rest with its information matrix, the undetermined directions reported and judged on nothing; take 14's ground model; σ as the larger of the frame-set spread and the information matrix's standard error; 8.5's expected verdicts as `must_fail` controls, and `fit-matrix` in the push rule; 8.6's rules fixed before the takes; the redirect to an own calibration; a Studio export never fitted to. One implementation serves the tests, `rig-fit`, Measure seam and `look seam` | Each term maps to parameters and Tier 1 proves the mapping. The numbers Pat and agents see are the tests' numbers | M3.4, M3.6 |
| **D66** | **Stitching in the projection pass**: an entry point per source kind (`fs_rig`, `fs_eac`, `fs_project_caps`), not an override; the rig uniform in a second group-0 bind group (`layouts::view_rig`: the view uniform at 0, the rig at 1) that each `LinearTarget` owns beside `view_group`; the cap texture and the caps uniform in group 2 beside the sampler (`layouts::sampler_caps`), in four bind groups the media's caps own, with `Projector`'s caps-off defaults; lens B in group 3; `StillRenderer`'s `render_from`, `render_blurred` and `render_yuv` take each lens's frame and upload path (`SourceFrames`), and `render`, `render_imported` and `render_copied` stay one-frame wrappers; per-lens LOD from projected rays; a mask margin that grows with LOD and a frame term that keeps every footprint inside its slot; a θ feather with h = 5°, at most min(θ_max, θ_frame) − 90°; q stored and metres shown; gains in linear light; no intermediate equirect. Updates D31, D32 | PROMPT.md:65. wgpu-core 30.0.1 builds an entry point's interface before overrides exist (10.1), so an override would make every equirect pipeline bind the rig. A bind group fits only pipelines whose layout matches it, and a cap belongs to the media, not to the targets that draw it. The X5's square frame cuts its image circle at 99° to 103° on Pat's numbers [C], inside the reach of the strips and a wide feather. An 8K RGBA16F intermediate is 225 MiB a frame. q is linear in disparity and 0 is ∞ | M3.7, M3.20 |
| **D67** | **Frame-locked pairs**: timing through `MediaBackend::track_timing` (MP4 tables; a track without them refuses the lock); open checks on time base, start, rate, size, and `stts` and `stss` over the common prefix, not the count (the pair ends at the shorter lens with one notice); `pick_pair`, all or none; the group base Tg as the members' cache playhead; one group `until`, raised by a member more than 2 frames behind the clock to the clock or the other member's newest frame, whichever is earlier, and to the clock when every member trails (amendment 6); the `pair_resync` backstop; 6 slots (`MAX_SLOTS`; 8 only on a P-LOCK Redirect, not built) with a floor of 2 live slots per member, below which the group unlocks; per-lens fallback; a member that fails before its first frame refuses the group (`"open"`), after it ends the pair at its last frame (amendment 6); `unpaired_presents` over every stream, `pair_wait` (how far the clock is past the end of the pair on screen, amendment 6), `pair_resyncs`. A group may hold two members over one stream, each with its columns (`LockSpec.columns`: the packed LRV proxy, D71); the open checks then agree trivially. Updates D34, D40 | Today's per-stream pick tears the seam unseen, and an all-or-none present on per-stream upload freezes it when a lens lags; the group base makes a common time always exist. At 8K every frame is a reference frame, so a slow lens can't catch up and the pair must pace to it. Two opens already read nothing twice | M3.8, M3.14 |
| **D68** | **Schema 2**: `Media.source` (equirect, dual fisheye, EAC pair) with `#[serde(default)]`; `caps`; the calibration snapshot, raw and parsed, with its hash; geometry, the tune, and the gains beside it (Auto's track stored; `Gains` and `AnalysisInput` are core's, since sphere cannot name core); every hash as 16 hex digits from core's FNV-1a; `set_stitch` replaces the tune, the gains or both; no proxy field; one schema for all of M3; `set_source`, `set_stitch`, `set_caps`. Updates D47, D48, D57 | Every render reads only the project, so the CLI and agents match the window with no trailer reader and D57 holds. One migration instead of three | M3.9 |
| **D69** | **Export from the pair**: two decoders on K1's path (K4's on huginn); a held pair whose times must match; the end at the shorter lens; memory held to K3's one-lens baseline, with its levers in order; D56's viewer-first pace counted in pairs (`pairs_ahead`); the master only; 5.7K30 and 8K30 both gated over the whole export (8K30 on all of clip 8); M3.11b if K1 fails, or for huginn if K4 or K2's export half does. Updates D52, D56 | Parity with the viewer and PROMPT.md:77's "always export from originals". Decode is the measured bottleneck, so it is measured first. One lens can fill a per-slot lead alone, so the lead counts pairs | M3.1, M3.11 |
| **D70** | **The viewer and the Stitch pane**: stitched by default with Raw lenses one toggle away, and shown as lenses, with a notice, when the `Known` entry has `stitchable: false`; "Stitch it" and "Treat as equirect" as one-click `set_source` edits; the stitched overview with its band; geometry read-only with Swap lenses, the conventions behind Advanced; per-lens numbers, seam width and distance; Alt-drag; Measure seam and Estimate distance as jobs, Estimate distance standing aside while the viewer plays (D56); the dropped-project fix. Updates D40, D54, D55 | Tuning by eye alone is guesswork, and the conventions are for take 14 to settle, not Pat. The same number the tests use, with no wait on the UI thread. PROMPT.md:47 asks to tag a file as equirect | M3.0, M3.10, M3.13 |
| **D71** | **LRV proxies**: paired by name and record 4's bytes; opened as a lock group of two members over the LRV's one stream (`open_locked(lrv, [0, 0], LockSpec { columns })`), each member decoding the stream and keeping its half through `render::upload::Columns`, one slot per half, shown all or none by `pick_pair`; D25's paths as for any file (path B where the device is shared, through `Columns::buffer_planes`; the copy path elsewhere; downloaded under VA-API's opt-in import); time by pts; a per-viewer setting (Off or WhenPresent); not in the project; never for export or agents. Updates D31, D40; builds on D67 | The LRV is its master scaled by exactly 1.000. Separate slots avoid D31's bleed. Slots, uploads and the presenter go by stream and time, so two halves of one frame show together only through the lock; a second 1664×832 decode costs little (at worst 15 to 17× real time on odin) and reuses the lock whole, where a part index would change every (stream, time) match in playback. Path B is D25's default, Pat's choice, and the crop costs it one check. LRV counts differ at 59.94 and 119.88 | M3.14 |
| **D72** | **Exposure and white balance**: the overlap estimator with a symmetric split; Off, Fixed or Auto; Auto as one zero-phase track per clip stored in the project with its basis, the zero phase a forward-backward one-pole with τ = 1.2 s at 4 Hz; record 4 marks restarts; the default from P-GAIN; the analysis (on the master a full decode on the export's download path, non-reference frames skipped) and Estimate distance stand aside while the viewer plays (`Pace::stand_aside` before opening decoders and before each frame; Cancel still works); the automatic rerun waits for play to stop; an agent's Auto runs as a D58 job, never inside `edit`. Updates D56, D58 | The X5 records no per-lens values. One stored track gives every renderer the same numbers. D56 found that a second decoder on the viewer's engine makes it drop frames, and Pat chose that such work pauses while the viewer plays; this extends Pat's choice to the app's other decoders and does not reopen it. Taking every 6th 8K frame saves no decode, since every frame is a reference frame | M3.13, M3.15 |
| **D73** | **Stitch profiles**: XDG config keyed by vendor, model and serial; versioned JSON; applied by copy with provenance; a per-camera default; `core::dirs`; agents beneath a read root [amendment 15: beneath any root that holds the store]. Updates D45 | Calibration is per unit [F]. eframe's storage is invisible to the CLI and agents | M3.16 |
| **D74** | **GoPro MAX EAC**: `fs_eac`; `camera::gopro` reads `PRJT` and `PMOD` from the `udta` GPMF header blob only, with the (W, H) table as fallback; max2sphere out of tree as a reference; the `gpmd` track stays M4's; camera converts gopro.md's left-handed table to D33 by negating z, asserting det[r d f] = +1; `synth::eac` is written from D33 and FFmpeg `v360`'s YouTube EAC layout, never from gopro.md's table | gopro.md derives the layout from `PMOD` (§2.2), and its MAX 3K row doesn't fit the table. A rotation would mirror every face, and a writer built from the same table would not see it | M3.18 |
| **D75** | **DJI Osmo 360**: raw from dji.md §10's finding with a `Kb` lens on the equidistant base, OpenOSV's field numbers, `known` starting on `native_refine` (slots 1 and 2) and provisional conventions, or the written finding and the stitched-export path, tagged as equirect through `set_source` ("Treat as equirect" in the app); no stitcher constants, DJI's default `far_11` among them | PLAN's criterion; dji.md §11.2 | M3.19 |
| **D76** | **Nadir and zenith**: a polar equidistant cap in rig space, fill or patch; the cap's orientation as 18.3 defines it (forward at the nadir PNG's top and at the zenith PNG's bottom, +X right, `rotation_deg` > 0 clockwise as seen), tested with a glyph and a mirrored control; `fs_project_caps` for equirect; `set_caps`; a world anchor waits for M4 | nadir-patcher's radial mapping; its orientation flips both ways, so ours follows sphere's `Down` and `Up` faces; a cap that follows the tripod, turned by M4 with the picture | M3.20 |
| **D77** | **A slot's 8-bit planes aren't render targets**: a slot's R8 and Rg8 planes are made without `RENDER_ATTACHMENT` (Vulkan `TRANSFER_SRC`, `TRANSFER_DST`, `SAMPLED`); level 0 is written only by copies, levels 1 on by a compute pass (`shaders/mips8.wgsl`) and a copy, byte for byte D31's means; deep planes keep `RENDER_ATTACHMENT`; nothing renders into a slot's 8-bit plane; `zero_copy_pair_matches_copy` stays strict against a software decode, waived only as amendment 6 sets out. Updates D25, D31 | odin's wrong luma blocks (PR #32: 3.3 % of the frames kept on the GPU, 0.17 % of those copied, all on the GFX11 R8 signature) went away under `RADV_DEBUG=nodcc` (PR #33), and RADV gives DCC only to images that can be colour attachments (recalled, not read). The guards on odin in amendment 6 settle it | M3.8; M3.7, M3.10, M3.11, M3.14 keep to it |
| **D78** | **An independent check on GitHub's runner**: `.github/workflows/check.yml` runs `cargo xtask check` and the compat builds, by hand only until Pat turns on its push trigger; 4.1 rule 6, run by the building agent, stays the gate | the review's F098 (no CI) | review-fix |
| D9, D15, D22, D25, D28, D31, D32, D34, D40, D45, D47, D48, D52, D54, D55, D56, D57, D58 | Updated in the slice that changes each: the stitched viewer and Raw lenses (D54) and the stitched overview with its band (D55), by D70 in M3.10; Tier 2c, gated on `testkit::tier2::require_samples_cpu` with only `SPHERECUT_SAMPLES` (D9); camera's limits (D15); crate rows (D22); zero copy with pairs (each lens imported or copied out by itself and drawn through `StillRenderer`'s per-lens `PlaneSource`, 10.4) and with the proxy's halves (path B through `Columns::buffer_planes`, no exception), and huginn's path by D25's own revisit rule: K2 makes path A the default where Vulkan Video can't decode if huginn's numbers favour it over the copy and `zero_copy_matches_copy_path` passes there (D25); layout (D28); entry points, group 3, `Columns` (the crop of a packed proxy's half on the copy path and path B) and `upload_from_buffer`'s end check at wgpu's rule (D31); `dfish_*` rows, weighted metrics, `must_fail`, the manifest (D32); the lock (D34); overlay, raw view, proxy setting (D40); profiles under a read root (D45); schema 2 (D47, D48); pair decode (D52); the viewer-first pace counted in pairs for the export and extended to the exposure analysis and Estimate distance (D56); the three ops' examples and the reference project's camera media 11 [amendment 9: 12] (D57); an agent's Auto analysis as a job (D58) | | as listed |

## 24. Questions for Pat

1. **The new X5 takes** (SAMPLES.md 14 to 17, all in-camera, copied untouched with the `.lrv`):

   | Take | Exactly | Settles | Without it |
   |---|---|---|---|
   | 14 | 8K30 on the tripod outdoors, everything at least 10 m away, level: hold 15 s, then turn the camera about 90° on the tripod, level it again and hold 15 s more. Please note the height from the ground to the lenses, and that nothing stood nearer than 10 m. Long horizontal lines (horizon, roof edges) **and** vertical ones (trees, poles, building corners) at both of the camera's sides, where the seams run | the focal scale (Q4), V3 or V6, V6's terms, the Euler class finally, using the second heading as the second scene the fine class needs (8.4) and the height for the ground model, the real-footage noise floor that every seam gate needs | the scale stays C, a guess worth 41 px at the seam if wrong; seam gates stay "recorded"; without the height, take 14 fails the usable-take rule (8.6), and we would ask you for it, or for a re-take |
   | 15 | 8K30, 10 s: cover the screen-side lens with a hand for the first 2 s, then take it away | which track is the screen-side lens (Q2a), so the default view faces the right way and the lenses are named front and back | lenses stay "A" and "B", and the default view may face backwards |
   | 16 | 5.7K at 29.97 (or the nearest 5.7K mode), 20 s, anything | the 5.7K30 real-time target on a real file | gated on the synthetic 2×2880² clip only |
   | 17 | 8K30 handheld, 30 s, from deep shade into sun and back, one lens facing the sun | the exposure gate and the matching default | the gate stays "recorded" on clip 9 |

   Horizontal lines measure the seam's roll and the binding; vertical lines measure the scale,
   which is the error clip 8 can't see. If take 14 fails the usable-take rule (8.6), the request
   for a re-take says what was missing. Could you also copy the four takes to the cloud samples
   folder (about 1.6 GB with their LRVs, from clip 8's 17 MB/s [C]), so the fit runs where the agents
   work? Optional: one 8K30 take after any firmware update (a table row, and whether record 12
   appears); and, if the X5 can lock exposure and white balance, a second take 17 with them
   locked, which tells a per-lens auto (Auto needed) from a fixed sensor difference (Fixed is
   enough). Nothing waits for these takes: without 14 and 15, M3 closes as "done pending
   samples", the X5's geometry stays on the provisional numbers from clips 8 to 10, and the fit
   runs on the takes whenever they come (M3.12).
2. **Vendor pixels, for checks only.** (a) A Studio stitched export of take 14 (clip 12),
   compared against our stitch if the fit leaves a question open, never fitted to. (b) The
   1280×640 thumbnail the camera writes into each file (record 2), used to check which way is up
   and forward. Neither is vendor code; both are the vendor's stitch. Yes or no to each? Without
   them, the fit and the horizon rule stand alone. **Answered:** on 2026-11-01 Pat said "Yes, for
   checks only" to both parts (amendment 4).
3. **Defaults that change what you see** (recommendation first):
   - the lens at the centre of the default view: the one away from the screen, once take 15 says
     which track that is;
   - stitch distance 2 m: from 1 m to ∞ it keeps the parallax at the seam to about 0.90° (0.902° at
     b = 31.5 mm), the best
     single value; ∞ is right only for far scenes;
   - seam width 10° (a feather of ±5°);
   - proxies WhenPresent, since PROMPT.md:77 asks for the `.lrv` "instantly when present"; Off
     plays the master unless you toggle. **Answered:** on 2026-12-04 Pat said "Yes, play it by
     default" (amendment 17's question).
4. **GoPro MAX or MAX 2, and DJI Osmo 360**: which do you own? Clips 1, 3, 6, 8, 9 and 12 of the
   short set when you can.

**For your information, no answer needed:**

- **huginn.** Two prompts will come for you to paste. M3.1's is one paste: the H1, H2 and 4K30
  rows still pending from hw-run-6, the pair-decode benches and path A's check, with about two
  hours of making perf clips first at odin's pace. M3.17's is the full pass. Nothing waits for
  either; huginn's rows read "pending huginn" until they come back.
- **telemetry-parser.** PLAN's "via telemetry-parser where it fits" (PLAN.md:234) and PROMPT.md:52's
  "starting with Gyroflow's telemetry-parser" are read as not fitting in M3. We read the X5's
  trailer and DJI's calibration ourselves (D62), because its geometry is Studio-derived and
  crates.io's 0.2.x predates the X5. Whether M4 uses it to parse the IMU stays open.
- **The exposure analysis and Estimate distance pause while the viewer plays**, as an export does
  since your D56 choice: they start once play stops, the Stitch pane says "Waiting while the viewer
  plays", and Cancel still works. On a clip without its LRV the analysis decodes the whole 8K
  master, about 33 s for clip 9 on odin's Vulkan Video [C].

## Appendix A. Not in M3

Each is listed in PROGRESS as unavailable, not stubbed.

- **Better seams:** optical-flow seam refinement (M9), a stitch distance per azimuth, multi-band
  blending, keyframed stitch distance, a body or selfie-stick mask.
- **Motion:** stabilisation, gyro sync and the IMU's axes (M4; record 3's extent is read, never
  interpreted); rolling-shutter correction (M9); a world-anchored nadir cap (M4).
- **Other Insta360 bodies:** the X4, X3, ONE X2, ONE RS and X6. Their strings parse, but each needs
  a `Known` row from its own samples; two-file `_00_`/`_10_` cameras pair by name, untested.
- **X5 modes without samples:** I-Log and 10-bit, 360 audio, split recordings (they open as
  separate clips; joining is M5's).
- **Generated proxies** for cameras without an LRV (M5); GoPro's LRV as a proxy.
- **Undecoded records:** 9, 11, 22, 28 and 29 are listed with their sizes only.
- **Stereo** dual-lens sources.

## Appendix B. Where the drafts or judges disagreed

| Question | Decided | Why |
|---|---|---|
| An override `SOURCE` or an entry point per source | entry points | wgpu-core 30.0.1 counts every referenced global before overrides exist (10.1) [F] |
| The fit in `camera` or in `render` | `render::seam` | one instrument, at opt-level 2, beside the reference it samples through |
| telemetry-parser as an oracle (asked by two drafts) | not used in M3, not even as an oracle; decided, not asked; M4's IMU choice stays open | 5.5's checks cover the walk; git sources are forbidden; its geometry is Studio-derived; OpenOSV's proto gives DJI's field numbers (20) |
| The proxy in the project | not stored | export and agents never use it, and the player's open job [amendment 17: the Info pane's probe job] finds it from its name and two trailers |
| The exposure track in an XDG cache, or a schema 3 | stored in schema 2 | one migration; the project renders alone everywhere |
| The conventions as Pat's switches | behind Advanced; Pat gets Swap lenses | they are take 14's to settle |
| 48 Euler candidates, or a direction field | 1152 values, no direction field | 48 favours known readings; a direction field duplicates every value (6.2) |
| Errors in one draft each: the binding decided first by NCC; Q5 on the second harmonic; the exposure split's signs; a 7-term rig lens | fixed: a joint search (8.4); the first harmonic (8.2) [C]; g0 = exp(+L/2) (16); 13 terms (10.3) | a swap can be a common rotation; Brown's terms give a first-harmonic field at the seam; the other signs double the mismatch; every V6 reading must render as the fit sees it |
| Seam width 5° or 10° | 10°, Pat confirms | the X5's overlap is ±10° and a 10° band still leaves the mask margin |
| Proxies off or on by default | WhenPresent recommended, Pat confirms | PROMPT.md:77 |
| A 5.7K30-only export gate | 5.7K30 and 8K30 | PROMPT.md:134's 4K30 export target names no source, and most of Pat's takes are 8K30; the row isn't narrowed silently |
| No GPMF at all for GoPro | the `udta` header blob only | gopro.md §2.2's rule and its MAX 3K row |
| A per-PR evidence ledger | the slice note | the same rows in one place |
| 22 slices (judged many) | kept | each has a done-when one reviewer can check; the end-to-end point is still the sixth slice of its chain |
| The pair-decode bench in M3.0 | its own slice, M3.1, on the export's path | playback's pair decode is already measured on odin (section 2) |
| `to_calibration` before sphere's types | M3.5 | M3.2 starts on day one |

## Appendix C. The fresh review's findings and where they were fixed

Five reviewers (code accuracy, geometry and maths, verification, scope and constraints, media and
performance) read this plan against the code on 2026-11-01, and a skeptic checked each finding,
by the code or by computation. All 58 stood. Seven groups then fixed sections 2 to 21 and one
fixed sections 1 and 22 to 24; their scripts are kept with the session's notes, not in the repo.

| Finding | Severity | What changed, and where |
|---|---|---|
| CODE-1 | major | Confirmed on the code (upload_placed, shapes and write_plane read from the top-left, shown_regions is path B only, slots and pick go by stream and time). Section 15 now opens the LRV as a two-member lock group over its one stream, so pick_pair shows both halves all or none. Each half is cropped through a new `render::upload::Columns` view, which upload_placed, StillRenderer and the reference take unchanged and which path B takes through shifted buffer planes. Section 2 now says where the top-left crop lives, 4.2 rung 6 and 10.5's LRV row name the path, and 19.3 lists the new property. D71, D31's update and M3.14's cells are in slice_changes. M3.8 is already upstream of M3.14 through M3.10 (the skeptic's correction), so no new dependency. |
| CODE-2 | major | Section 9's Open bullet takes the timing through a new `MediaBackend::track_timing` (FfmpegBackend from P-TRK's MP4 tables, `None` otherwise, which refuses with field "timing"), read in `OpenJob::run` whatever the decoder preference plus each worker's `VideoStreamInfo`; 9's Tests name the `PerStream` backend that plants per-stream tables, counts, GOPs, start pts and costs; 4.3 P-DEC, P-TRK and 7.2 make the two-track perf clips MP4 so the reader and the lock open them. |
| CODE-3 | minor | 11.3 now gives the reference project an optional camera media 11 (a synthetic 2×384² `.insv` that D57's test writes and probes) named by the `set_source` (camera form), `set_stitch` and `set_caps` examples, has agent `edit()` expand the camera form server-side while `wired()` skips it, and adds the three ops to core's per-op samples; M3.9's row changes through slice_changes. |
| CODE-4 | major | Confirmed on the code (all five entry points call render_from with one frame and one private Source, still.rs:326-435, 690-697; agent::still never calls render, agent/src/still.rs:984-1000); 10.4 now routes every entry point through a render_from that takes SourceFrames with a per-lens LensFrame { frame, from: PlaneSource }, render_blurred and render_yuv take it, a new Callers bullet gives agent::still's pair path on path B, DMA-BUF and bytes and the export's, with a Tier 1 test and its control and a Tier 2h twin; section 14's frame row says how the pair reaches the GPU; M3.7, 22.3, D25 and M3.11b follow as slice changes. |
| CODE-5 | minor | Confirmed (core depends on sphere, core/Cargo.toml:15; Fnv64 is testkit's only, testkit/src/lib.rs:22-48; AnalysisInput undefined); took the review's second option: Gains stays in core as a new DualFisheye.gains field beside the tune, so 6.2's Tune and RigLens lose their gains, 11.1 defines Gains::at and AnalysisInput and makes every schema-2 hash a 16-hex-digit string from core's fnv1a64 made public (also 5.4's calibration hash), 10.4's pack and render_rig take the frame's gains, and 11.3's set_stitch says it replaces the tune, the gains or both; D68 and 22.3 follow as slice changes. |
| CODE-6 | minor | 4.4 now gates Tier 2c on a new `testkit::tier2::require_samples_cpu()` that needs only `SPHERECUT_SAMPLES` (the old gates call `require_hw_run`, testkit/src/lib.rs:69-80, 108-109) and gives the exact cloud command with `SPHERECUT_TIER2` unset; M3.0's row and D60 change through slice_changes. |
| CODE-7 | minor | Confirmed (layouts::view is binding 0 alone, layouts.rs:73-78; draw binds view_group at group 0, project.rs:677); took option (b): 10.2 gives each LinearTarget a second group-0 bind group rig_group from layouts::view_rig and moves the cap texture with a caps uniform into group 2 beside the sampler (layouts::sampler_caps, four groups owned by the media's caps plus Projector's caps-off defaults), so fs_project's layout and goldens stay as they are; 18.3's sentence is corrected to match, and D66 and M3.20 follow as slice changes. |
| CODE-8 | minor | Confirmed and fixed with option (a): 6.1 and 10.3 apply KbLens's base after the polynomial, as Lens::radius does, with the base carried per lens in prism.w (orthographic masked past 90°); dfish_kb_rig renders all four bases so its control fails through the shader, and 18.2 names the equidistant base for DJI. |
| CODE-9 | minor | All five confirmed and corrected: section 2 (fs_project reads the source at 183-190, 194-198, 203-205 and 207; add_media at agent/src/ops/edit.rs:271-285, also in 11.3; mux_video_streams under media::encode, encode.rs:1311), section 14 (equirect_doubt at agent/src/still.rs:181, through check_equirect 236-316) and 5.4 (camera keeps its pinned shape per docs/cli-json.md:49-53: the CLI's CameraGuess object gains serial, the agent's summary keeps its string and gains camera_detail); M3.2's done-when follows as a slice change. |
| MATH-1 | major | When the roll is applied first, a 180° roll offset is exactly a common 180° turn and invisible to the seam; when it is applied second or last it moves the relative rotation by 0.2° to 1.24°, as the plan said. With the roll about z applied first, (Y, 0), (X, ±90°) and (Y, 180°) are exact twins. Fixed in 6.2: a Twins paragraph replaces the old sentence, and `upright` becomes a quarter turn about −Z. Stage G (8.4) now keeps only values that put block 0's lens within 5° of −Z: 2304 of the 4608 remain, and each one dropped is an exact twin or not back to back. Q6's rule (8.6) compares only stage-G candidates more than 2° apart and leaves nearer ones, twins included, to stage J. The up-and-down rule picks one of four quarter turns, and its redirect keeps `upright` at 0 and records it as open. 3.2 U4, 3.3, 8.6's provisional paragraph and risk 1 are updated. A new property, `euler_twins_are_quarter_turns`, is added (slice change to M3.3; D64). |
| MATH-2 | major | With q free per 15° sector, the tilt's standard error is 12 to 17 times what it is with q held, and the sector q absorb 93 % of a 0.3° tilt, leaving 0.015° (0.3 px). Fixed in 8.4: stage F profiles the 24 sector q out (a 5×5 solve), returns its information matrix and reports any rotation direction whose σ exceeds the spacing of the competing predictions as undetermined. Stage J judges only the determined directions, on a fit with both centres held. Clips 8 and 10 now settle only the gross class and the relative roll; the fine class waits for take 14. Updated: 3.2 U4, 3.3, the 3.4 conclusion, 8.2's q note, 8.6's Q6 rows and provisional paragraph, 8.9's print, risk 1. |
| MATH-3 | major | With the stored centres held, the three V6 readings the plan named (now `V6Reading` values, 6.1) move a seam pixel by 12 to 33 px against `RadialOnly`, 12 to 32 px of it along the seam, and lie 20 to 36 px from each other. V3 against V6 is 8 to 13 px on lens 1 as well as 11 to 17 px on lens 0. Fixed: U6 and U7 get their costs in 3.2 and U6 its new settled-by. 3.4 gains two rows (V3 against V6 for lens 1, and the V6 reading). 8.2's Q5 paragraph is rewritten. 8.6's Q5 is now ranked on clips 8 and 10 on the along-seam terms, with a 'no listed reading fits' redirect, and 'not measurable' applies only below the floor. Risk 1 updated. No Brown–Conrady KpS variant is added: it has an r⁴ tangential term, which the canonical form lacks. |
| MATH-4 | minor | Confirmed, though some V6 points need 7 passes, not 6: 6.1's inverse now repeats the strip-and-solve pass until the forward residual is under 1e-12 (at most 20 passes, bracketed on [0, m(limit_theta)], None otherwise), Gyroflow stays only as attribution, 6.3's Unified bullet states its tolerances in the lens's own pixels, and D63 follows in slice_changes. |
| MATH-5 | major | 6.1 adds rig::theta_frame (99.1° to 100.7° on Pat's V6 numbers by lens and map [C]), 10.3 adds a uv-box frame term used by the shader, the CPU weights (6.2), lens_coverage, the strips and Measure seam, 11.2 bounds the feather by min(θ_max, θ_frame) − 90°, 6.3 adds a Mask property, and 7.1's X5-like truth carries content to 106° with a new lens-0-at-104° case and a frame-term-off control in dfish_mask_margin (10.3, 10.5). |
| MATH-6 | major | The binding reversed or the tracks swapped is a tilt (a1/b1) of up to 2.3° (at most 1.1° with the roll about the lens axis), plus 0.4° to 0.6° along the seam from the swapped centres. It is not a c0 roll, and it does not collapse NCC: the tilt is at most 2.4°, inside the ±3° search. A lens late under a turn is a rigid relative rotation ωΔt, on a1/b1 under a pan and on c0 under a turn about the lens axis; it is not on rest. Fixed in 3.2 U2, 3.3, 3.4's binding and lens-late rows, 8.2's table cells, 8.3's 'predicted term' rule, 4.2's controls and 4.3's sub-frame regression. 15's rung-6 sentence, 'c0 and NCC collapse', belongs to the LRV group and is left to the merger (notes). |
| MATH-7 | minor | r/(dr/dθ) = 90.36° at the seam, so 0.18° of residual parallax at 10 m is 0.10 % of scale, not 0.17 %, and it biases the fitted scale high, towards A. Fixed in 8.6's Q4 cell, which also gains a guard: the scale–tilt correlation must be under 0.9 in size, and the fitted tripod height must be within 10 % of Pat's. The 0.25 % threshold stays. |
| MATH-8 | minor | Distortion modelled wrong in θ is radially symmetric, so at θ ≈ 90° it is uniform across the seam and lands on a0, not on a2/b2. Equal offsets of both centres are a pure tilt (0.0375° per canvas px), so holding lens 0's centre is a gauge choice, not 'only the difference shows'. Fixed: in 8.2, distortion in θ moves from a2/b2 to a0, and the a1/b1 cell notes the centre-sum gauge. 8.4's stage F names the gauge, and stage J judges with both centres held at their stored values, since a held centre wrong by 1.3 canvas px would use up the whole 0.05°. |
| MATH-9 | minor | Partly confirmed and fixed in 6.3: the bound is now θ ≤ min(100°, limit_theta − 1°) with the fold included, and the generator scales the drawn coefficients with ξ (a degree-n term by (m_X5/m_top)^(n−1)) instead of discarding draws, so small ξ stays tested and every draw converges [C]. |
| MATH-10 | minor | 7.1 sizes the corner block at b = s/12 (32, 64 and 320 px) and has synth assert b ≤ s/2 − /centre offset/ − (r(θ_max) + 2)/√2, which is 47.8 px at 384² and 100 px at 768² for the X5-like truth [C]. |
| MATH-11 | minor | 16 now states the kernel: a forward-backward one-pole, τ = 1.2 s at 4 Hz, each pass starting from its segment's first sample. The ramp test now compares against the truth run through the same filter, within the constant case's 1 %, with a causal-filter control that misses by 16 %. |
| MATH-12 | minor | 18.1 states the z negation and adds a det[r d f] = +1 unit test, writes synth::eac from D33 and FFmpeg v360's YouTube EAC layout, and adds an eac_cells glyph with a 180°-turn control; 18.3 defines the cap's orientation from sphere's Down and Up faces with a glyph test and a mirrored control (10.5 cells; D74 and D76 in slice_changes). |
| VERIFY-1 | major | Ground 1.5 m below the rig, left unmodelled with 30° to 50° around the nadir excluded, puts +0.4° on a0 and −0.6° (12 px) on b1. With 81° excluded it is still 4.5 px. Fixed in 8.4: take 14 models the ground as a plane, q(φ) = max(0, −sin e)/h, with Pat's tripod height. The far field is held at q = 0, because a uniform q is degenerate with the scale. h is also freed as a check, and only 30° around the nadir is excluded. 8.6's usable-take rule now asks for a sector residual ≤ 0.18° after the ground model, both headings and Pat's height. The Q4 data cell and 3.3 are updated. 7.1 gives `RigTruth` a ground plane, and 8.5's R = ∞ case has the ground switched on and off. Slice changes add the height and the second heading to question 1 and M3.0. |
| VERIFY-2 | major | same root as MATH-2. Same fix: the information matrix, the undetermined directions and stage J on determined directions. Condition 4 now names the second scene by what stage F determines: clip 10 at rest or take 14 for clip 8, and take 14's second heading for take 14. In 8.6, Q2b on clips 8 and 10 now goes through the along-seam part of the swapped centres, and the X5 entry takes only the gross class from clips 8 to 10, with the fine class recorded as open. 19.4's M3.6 cell and 8.9 print the undetermined directions. |
| VERIFY-3 | major | A lens late by part of a frame under a turn is a rigid rotation, so it biases the fit and is invisible to a whole-frame k sweep. Clip 10's 'turned frames' are moving frames. Fixed: stage F uses only frames at rest (lens 0 turning under 0.02° per frame, measured from its own strip). 4.3 adds a per-frame regression of a1, b1 and c0 on lens 0's turn, whose slope is the offset in frames. Condition 4 uses frames at rest after a turn. 8.2's rest-rms cell and its separation note are updated. 7.1's `RigTruth` gains a per-lens offset and a rolling-shutter readout. `fit-matrix` gets a half-frame, 21 ms readout truth with an expected verdict. |
| VERIFY-4 | major | Every planted truth in the validation expected a 'win', so no branch for fitted, not measurable, indistinguishable or out of family was ever exercised. Fixed by rewriting 8.5. Tier 1 runs 2 geometries with expected verdicts as `must_fail` controls: a tilt-only neighbour that must stay open at R = 1.5 m, the ground switched off, f × 1.012, and a 0.5° yaw giving `Extrinsics::Fitted`. `fit-matrix` adds two headings for condition 4, a relative rotation off every prediction, a scale of 1.006, d5 to d12 = 0, a binding swap that is a common rotation, KB rendered and fitted as Mei, and lens late with rolling shutter. 8.6's Q5 redirect is made reachable. 19.6 and risk 1's controls cell are updated, and slice changes to M3.6 and D65. |
| VERIFY-5 | major | 4.1 rule 2 now covers the extrinsics, 7.1 adds synth::lens::compose with its own enums and hand-worked unit tests (8 EulerConv values, block 1 under A, B and C at 3840² and 768², c_1 under both tz signs), 7.2's Planted and RigTruth comments follow, 6.3 adds an Against synth property, and section 21's risk 2 names what rule 2 covers. |
| VERIFY-6 | major | Section 9 defines `unpaired_presents` over every stream the player shows, locked or not; the Tier 1 mixed test reads both presented slots back at every present and counts content mismatches apart from tags, with the lock-off control above 0 on both, and asserts landing within WAIT; liveness is the pacing test; Tier 2h reads the perf clip's corner codes from both slots on every frame through a region readback and plays clip 9 instead of clip 8; P-LOCK and 19.4 say so. |
| VERIFY-7 | major | Outside-minus-inside PSNR measures the scene, not the blend: with no seam at all, a 1° checker scores about 16 dB below the grid at 0.70°/px. This departs from the review's fix: its comparison against the weighted mix of the two lenses' errors can never fail, because a weighted mean's squared error is never above the mean of the squared errors. Fixed in 4.2: the band check compares the stitch with the better single lens alone, over the same pixels of the 256² seam views, within 1 dB. A new control, lens 1 turned 0.13° about +Y (0.5 px), fails it by about 3.6 dB in a 1-D model. |
| VERIFY-8 | major | Feather 0 and margin 0 cannot fail at rung 1: on matched lenses a hard switch makes no step, and with h = 5° a lens's weight is 0 beyond 95°, which mip bleed reaches only at λ ≥ 4. Both were removed from rung 1's controls (4.2). `dfish_feather` (10.5) now uses lens 1 at +0.25 EV with gains off (10.6 LSB): the stitch must change by under 1 LSB per pixel on the 256² views (about 0.6 expected), and its h = 0 control must show a step of at least 8 LSB. `dfish_mask_margin` moves to lens-alone views at λ ≥ 4. This departs from the review's fix in two ways: it drops the 0.3 px misregistration, which has no effect on a flat ramp and would be swamped by checker noise at a 1 LSB per pixel gate. and drops its θ_max = 95° option, which cannot fail because the weights there are under 0.05. |
| VERIFY-9 | major | 768² × 2 at ss = 2 is 4.7 M samples (the n × n loop at synth/src/lib.rs:336-339), not 2.4 M. Rung 1 with about 14 controls cannot fit in 4 s, nor 6 geometries at two depths in 3 s. Fixed: 7.1 restates the cost (about 2 s a pair) and adds a per-binary render cache, and 8.3's 'About 2 s' is replaced. 8.5's Tier 1 recovery drops to 2 geometries (about 15 s), and the 6 geometries move to `fit-matrix` (about 15 minutes [G]), which joins the push rule. 19.6 now reads rung 1 ≤ 15 s and recovery ≤ 15 s, with M3's total about 120 s. Slice changes to M3.4 and M3.6. |
| VERIFY-10 | minor | The plan's 50.8 and 53.2 dB are odin's measurements on the synthetic grid; the floors are 47.7 and 50.1 (`tier2_export.rs:223-244`). Gains off can't fail on real footage, where a 1 % lens ratio leaves the export near 49 to 52 dB, above the floors [C]. On clip 1, gains off is replaced by a planted Fixed 1.25/0.8 fault (about 25 dB [C]) on views that see both lenses (flat on a side seam). Both frame-late controls stay (consecutive frames differ by 31 to 40 dB [F]). Clip 1's numbers are recorded, and a floor under them changes only in a reviewed change. |
| VERIFY-11 | minor | Every rung-1 control is relative between the lenses, so a slip common to both passes every seam check, and a gate on the blessed value inherits any slip present at the first bless. Fixed in 4.2: rung 1 also needs PSNR at least 3 dB above a common-mode control's (both lenses turned 0.5° about +Y), which is D32's form. The common-mode control is in the controls list: it must pass the seam checks and fail the comparison with the ideal. A 1-D model gives about 6 dB; the 3 dB margin in 2-D is [G]. |
| VERIFY-12 | minor | Rungs 4 and 5 ran on a default-tune project whose reference read the same project, so a dropped tune passed both. Option (a) is taken: 11.5 gains a fixture (the rung-3 file with q = 1/1.5, lens B yawed 0.3°, a 3° feather and Fixed gains 0.9, plus an Auto twin), and the test builds the reference `Rig` itself through `Rig::build`. A tune-dropped control is added in the export (rung 4) and in the viewer (rung 5); dropping the tune moves lens B 1 to 5 px and mid-grey 6 LSB [C]. |
| VERIFY-13 | minor | LRV part only. Section 15's `lrv_matches_master` now records each pair's median SSIM and σ (per-frame SSIM over 20 frames spread across the LRV's 30-frame GOPs), and a reviewed change then gates it at the lowest median less 3 times the largest σ, with both controls below the gate. 19.4's cell is corrected and M3.14's done-when is in slice_changes. σ in 8.4, P-TRK's σ and the seam rows are the geometry group's. Confirmed for the σ parts. σ over 10 consecutive frames ignores the correlation within a GOP and the information matrix. Fixed in 8.4: the noise floor is the larger of the spread over 5 disjoint frame sets spread across GOPs (`--frames 0:300:30`) and the information matrix's standard error, and never under 0.05 px. The spread between clips 8, 10 and 14 is reported beside it. In 4.3, P-TRK's σ is taken over disjoint 1 s windows. In 19.4, the M3.6 and M3.12 gate cells use 8.4's σ, with a slice change to M3.12. The SSIM ≥ 0.95 part (`lrv_matches_master`) belongs to the LRV group. |
| SCOPE-1 | major | 4.1 rule 7 now bans video-types' statements of vendor internals, 6.1 replaces the four named V6 readings with a generic 21-value V6Reading space (radial fixed at d0..d4, with GyroView/raw360-formats and orbis as examples), 6.2, 6.3 and 5.4 follow, section 20 credits raw360-formats, GyroView and orbis-reframe as facts only, and 22.3 fixes V6Reading in M3.3's first commit. |
| SCOPE-2 | minor | Fixed as the vfix proposes. M3.21 now depends on "all but M3.12", and its Done when lists the X5 geometry in PLAN and PROGRESS as waiting on takes 14 and 15. M3.12 gets a pending state: PROGRESS lists it as waiting, the X5 entry keeps M3.6's provisional numbers, and the `seam_quality_*` rows stay recorded. M3.12 also gets a short review of its own. M3.17's takes 16 and 17 are optional, with question 1's fallbacks written into its Done when. Section 1's bullet, the 22.2 diagram and text, and question 1 all say M3 closes as "done pending samples" without the takes. |
| SCOPE-3 | minor | Fixed as the vfix proposes, keeping the code dependencies. M3.6 always writes an entry: a new paragraph before 8.7, its Done when, and the `verdict` function in 22.3. A gross rule applies on clips 8 and 10 (8.6's Gross row and redirect cell). If it fails, the placeholder stays with `Known.stitchable: false` [G mechanism], and the app shows such files as lenses with a notice (5.3, 13.2, M3.10 (a), D64, D70). What Pat sees at M3.7, M3.10 and M3.11, and M3.11's note, waits for M3.6: this is in those rows, in 22.2 as a dashed edge with its text, and in section 1. Code that merges first says "placeholder geometry" in its note. |
| SCOPE-4 | major | M3.1's done-when needed huginn's K2, against 4.4's "Nothing blocks on huginn". M3.1 now merges on odin's K1 and K3. huginn's rows read "pending huginn" in 4.3, 4.4, 12, 19.4, 19.5 and risk 5 until its answer lands, and M3.17 takes them up. Slice changes rewrite M3.1's, M3.11's, M3.11b's and M3.17's done-when, and add M3.1 to M3.8's and M3.10's Depends on, since their odin gates read M3.1's perf clips. |
| SCOPE-5 | major | 7.2 and 4.3 P-DEC give M3.1 the two-track MP4 perf clips and the 2x64 test files through a new MP4 output of `mux_video_streams`, 9's planted faults come from `PerStream` instead of M3.5's InsvFaults, and slice_changes make M3.8 depend on M3.0 and M3.1 and correct 22.2's text and diagram. |
| SCOPE-6 | major | on odin Auto already picks Vulkan Video for H.264 and the shared device (decoder.rs:303-309, worker.rs:281-296), so "proxies use the copy path" broke D25. Section 15 now follows D25. Path B fills each half from the Copier's whole-picture copy through `Columns::buffer_planes`, and one end check in upload_from_buffer moves to wgpu's rule (computed: 832 bytes over today). The copy path is used elsewhere, and VA-API's opt-in import downloads. Added: a Tier 1 packed case in shared_vulkan.rs, Tier 2h `zero_copy_lrv_matches_copy`, and the drop bench on path B (D42), all in 15 and 19.4. No exception, so nothing goes to Pat. |
| SCOPE-7 | major | 13.4, 13.5 and 16 now put the exposure analysis and Estimate distance under `Pace::stand_aside` (nothing starts while the viewer plays, the frame in flight finishes, Cancel works) and make the automatic rerun wait for play to stop. Measure seam is noted as unaffected. Two kittests and a gui_smoke run with an Auto analysis pending are added; D72, D70 and the M3.13, M3.15 and M3.17 rows change through slice_changes. |
| SCOPE-8 | minor | Fixed. M3.0 (c) gains `require_samples_cpu` and is M3.0's first PR, merged on day one. M3.1, M3.2 and M3.3 depend on it. M3.8 depends on M3.0 (`track_timing`) and M3.1 (the MP4 mux, corner codes, perf clips and test files), and M3.10 also needs M3.1's 2×2880² clip. M3.7 "merges after M3.5". M3.18 gains M3.10 and M3.11, M3.20 gains M3.11, and M3.19 keeps its dependencies, with Pat sees noting the app. "Treat as equirect" is now owned by M3.9's `set_source` for agents and M3.10's one-click action, following PROMPT.md:47; 18.2, M3.9, M3.10, M3.19, D70 and D75 changed with it. The 22.2 diagram is redrawn to match. |
| SCOPE-9 | minor | Q4 asked Pat to approve what D25's revisit rule already settles, and Q3's exposure bullet and Q6 asked nothing of Pat. K2 now applies D25's rule as Pat wrote it and tells Pat in the slice note. Misses go to a decision card with options (section 12, risk 5, 19.5), and P-GAIN and section 16 point to M3.15's note. The slice changes drop Q4, move Q3's exposure bullet to M3.15's note, and make Q6 an FYI. |
| SCOPE-10 | minor | Partly confirmed and fixed as the skeptic proposed: section 20 limits telemetry-parser's non-use to M3 and names OpenOSV's proto as 18.2's field source; rule 7 adds telemetry-parser's DJI rig.rs, rig_mask_data.rs and the far_11 slot; 18.2 starts known on native_refine; D62, the M3.0 row, Appendix B and a section 24 FYI follow in slice_changes. |
| SCOPE-11 | minor | In 5.1, every camera reader (`read_trailer`, `read_record`, `verify_companion`, and profile list, load and save) now calls `may_block` and runs only from the OpenJob, the making job or the profile jobs [amendment 17: or the Info pane's probe job]; `companions` works on names only and `verify_companion` takes readers. 11.1, 13.5, 15 and 17 each say the same in a clause. `never_blocks` gains the `.insv` with its LRV, the proxy toggle and a control. The finding's detail that verify_companion takes paths was wrong; it took Trailers plus '…'. |
| SCOPE-12 | minor | PLAN.md:595 now says "the network access Pat's rule forbids", fixed in PLAN.md with this plan's commit. |
| MEDIA-1 | blocker | Section 9 gains the group base (the cache derives Tg, the largest common time at or before the presenter's, and runs its current-frame, window, eviction and back-pressure rules and the upload's wanted lists from it), a group `until` that never passes what the other members hold, the measured fact that 8K catch-up skips no decoding, and a `pair_resync` backstop; 9's Tests gain `a_locked_pair_paces_to_its_slowest_lens` (one slow lens, both slow, a halved budget) with a control that freezes; 4.3 P-LOCK adds 8K25 on path B, the pacing rule and huginn's rows; 19.4 and risk 4 in 21 follow. |
| MEDIA-2 | major | Section 9's Slots bullet asks for MAX_SLOTS whatever the setting and sets a floor of 2 x members live slots, below which the group unlocks with `LockRefused {field: "slots"}`, the raw view and a GPU-memory notice, with the as-it-arrives branch back; 9's Tests add the slots-killed-to-3 test (mid-play and mid-seek) with a no-floor control that must time out. |
| MEDIA-3 | major | Confirmed (SlotFrame has no part, `have(i, f.time)` would skip the second half, pick shows one slot per stream). Section 15 picks one design: two player streams over one file stream under section 9's lock, with no part index, so slot keys stay (stream, time). It adds `a_packed_proxy_never_shows_its_halves_apart` with a lock-off control that must tear, and rung 6 (4.2 and 15) now runs through the app's viewer, the slot ring and pick_pair. |
| MEDIA-4 | major | 7.2 now states the perf clips' container (one MP4 through `mux_video_streams`' new MP4 output, time bases kept), their coding per mode as measured on the 7 masters (3840 at 29.97: IDR every 60, P only, 65 Mbps; 2880 at 59.94: IDR every 120 with non-reference alternate frames, 80 Mbps; 2880 at 29.97 a guess), noise and the too-easy flag, and that from M3.10 synth's trailer is appended so the stitched and export benches open them as .insv; 4.3 P-DEC and 19.4's stitched row follow. |
| MEDIA-5 | major | huginn's 8K30 export had no gate and no usable redirect: K2 covers 5.7K30 only, and Redirect 1 (Vulkan Video) doesn't exist there (`docs/perf.md:241-244`). Added K4 (two VA-API download decoders at ≥ 36 fps a lens by K1's rule), whose redirect is an M3.11b path A row on huginn and then a decision card. K2 gains the engine row it lacked, since `bench_playback_x5_raw` plays samples only. huginn's prompt becomes one paste with the pending hw-run-6 rows and the perf clips' making time. Section 12, 19.4, 19.5 and risk 5 carry K4. |
| MEDIA-6 | minor | K1's "41 fps alone, near the line" misreads perf.md: 41 was one of three unstable runs (20 to 43), and the threaded pair, which `decode_rate` already measures, has come out at 22 to 31 fps a lens on odin against Vulkan Video's 58 to 61 [C]. K1 is rewritten from those numbers and expects VA-API to fail and Redirect 1 to fire. Its gated rows follow a fixed rule (600 frames, timed from first frames, beside a VA-API encode, median of three). Section 2's 41 and risk 5 are corrected. |
| MEDIA-7 | minor | Section 9's Fallback bullet keeps the healthy lens on hardware and moves only the failing one through media's wrapper, with the reason corrected (bit-exact decoders, 0.42x for two software decoders, a 3.7 s software exact seek); the FaultBackend test asserts lens 0 stays on hardware, pairs keep coming under the pacing rule, and one notice. |
| MEDIA-8 | minor | Count is no longer a refusing field (9 Open); `stts` and `stss` compare over the common prefix (TrackTiming keeps the tables, 4.3 P-TRK); the pair ends at the shorter lens with one `LensShort` notice and the planted fault asserts it; P-TRK's kill is now `stts` differing over the common prefix; the export half goes to M3.11's done-when through slice_changes. |
| MEDIA-9 | minor | The 88 MB counts only the channel; the export keeps 10 lens frames alive at 8K (221 MB [C]) before FFmpeg's frames, and "≤ 1.5 GB" had no baseline. K3 now holds frames as the export will and measures each run's peak growth in its own child process (VmHWM reset). It passes at twice the one-lens run plus 10 % [G], with its levers in order. This departs from the review's "+221 MB": the one-lens baseline already holds half of those frames, so adding 221 MB would count them twice. |
| MEDIA-10 | minor | Clip 1 has 114 frames, and `bench_export` counts frames from job start (`tier2_export.rs:448`, `job.rs:291-315`), so half a second of start-up reads a 36 fps export as 31 fps [C]. The 8K30 gate now runs on all 966 frames of clip 8, and 5.7K30 on all 600 of the synthetic clip and then take 16's 20 s. Clip 1 stays for parity only. |
| MEDIA-11 | minor | 16 now costs the master path as a full decode (every 8K30 and 8K25 frame is TRAIL_R, checked on clips 1, 2 and 8; clip 9 takes about 33 s on Vulkan Video and 151 s in software). It skips TSA_N at 59.94 and 119.88 with AVDISCARD_NONREF and decodes on the export's download path. Keyframes only are allowed only under a P-GAIN condition, and an agent's Auto runs as a D58 job, never inside `edit`. |
| MEDIA-12 | minor | `lead()` counts Ready slots of any stream (`crates/app/src/export.rs:393-395`), so for a locked pair the fast lens can fill the lead while the lagging one has nothing ahead. D56's viewer-first rule stays but is counted in pairs (`pairs_ahead`, a pure sibling of `pick_pair`): one pair at 6 slots, two at 8. The new app test `the_export_yields_while_a_locked_pairs_lens_lags` has a per-slot control that must fail. |
