//! The sphere overview (M2 plan section 10.5; amendment 2 item 37): an
//! equirect thumbnail of the frame at the playhead, drawn by the
//! viewer's own projector (no second decode), and over it the view's
//! footprint (the output frame's edge on the sphere), its centre, the
//! centre's path over the trim, each orientation key's centre, the
//! look-at targets, and a 360 output's front. A click turns the view to
//! look there, level: for a flat output as a change of the view
//! (section 10.2), for a 360 output its front. A camera's pair shown
//! stitched (M3 plan 13.2) has the pair stitched as its thumbnail, never
//! under [`STITCHED_MIN_PX`] wide, with the band where both lenses weigh
//! shaded and each lens's axis ringed over it, from the rig
//! ([`rig_marks`]); a file shown as its lenses has no picture.

use glam::{DQuat, DVec2, DVec3};
use spherecut_core::project::{Orientation, Output};
use spherecut_render::ViewParams;
use spherecut_sphere::orient::Ypr;
use spherecut_sphere::rig::Rig;
use spherecut_sphere::{LonLat, equirect};

use crate::app::AppState;
use crate::doc::Doc;
use crate::viewer::OverviewCallback;

/// How many points the centre's path is thinned to.
pub const PATH_POINTS: usize = 600;
/// Points along each side of the footprint.
const EDGE_POINTS: usize = 32;

/// The overview's own state.
#[derive(Debug, Default)]
pub struct Overview {
    /// The thumbnail's rect at the last draw, in points.
    pub rect: Option<egui::Rect>,
    /// [`rig_marks`] of the doc's rig, by its revision: made again only
    /// when the rig changes.
    marks: Option<(u64, RigMarks)>,
}

/// A stitched pair's thumbnail is never narrower than this, in physical
/// pixels (M3 plan amendment 5): an equirect coarser than about 2.5° a
/// pixel has a gap at the seam that no lens covers, and the target is
/// drawn 1:1, with no pass to scale it down. A pane narrower than that
/// clips it.
pub const STITCHED_MIN_PX: u32 = 160;

/// Where direction `d` is on a thumbnail in `rect`.
pub fn to_thumb(rect: egui::Rect, d: DVec3) -> egui::Pos2 {
    let uv = equirect::from_dir(d);
    egui::pos2(
        rect.left() + uv.x as f32 * rect.width(),
        rect.top() + uv.y as f32 * rect.height(),
    )
}

/// The direction at point `p` of a thumbnail in `rect`.
pub fn from_thumb(rect: egui::Rect, p: egui::Pos2) -> DVec3 {
    let u = f64::from((p.x - rect.left()) / rect.width().max(1.0));
    let v = f64::from((p.y - rect.top()) / rect.height().max(1.0));
    equirect::to_dir(DVec2::new(u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)))
}

/// A level view looking along `d`: roll 0 (section 10.5).
pub fn level_at(d: DVec3) -> DQuat {
    let ll = LonLat::from_dir(d);
    Ypr::new(ll.lon, ll.lat, 0.0).to_quat()
}

/// The output frame's edge as seen through `view`, as directions: the
/// frame's four sides in a `size` output, corner to corner, in order.
/// A lens that can't show a point leaves it out.
pub fn footprint(view: &ViewParams, size: (u32, u32)) -> Vec<DVec3> {
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    let n = EDGE_POINTS as f64;
    let side = |a: (f64, f64), b: (f64, f64)| {
        (0..EDGE_POINTS).map(move |i| {
            let f = i as f64 / n;
            (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
        })
    };
    side((0.0, 0.0), (w, 0.0))
        .chain(side((w, 0.0), (w, h)))
        .chain(side((w, h), (0.0, h)))
        .chain(side((0.0, h), (0.0, 0.0)))
        .chain(std::iter::once((0.0, 0.0)))
        .map(|(x, y)| view.dir(size, x, y))
        .filter(|d| d.is_finite())
        .collect()
}

/// The centre's path over the trim, a sample a frame, thinned to
/// [`PATH_POINTS`].
pub fn path(doc: &Doc) -> Vec<DVec3> {
    let r = doc.clip().source;
    let (start, end) = (r.start.to_secs_f64(), r.end.to_secs_f64());
    let frame = doc.rate().frame_duration().to_secs_f64().max(1e-6);
    let frames = (((end - start) / frame).ceil() as usize).max(1);
    let step = frames.div_ceil(PATH_POINTS).max(1);
    let anim = doc.anim();
    let targets = doc.project.targets();
    (0..frames)
        .step_by(step)
        .map(|i| start + i as f64 * frame)
        .chain(std::iter::once((end - frame).max(start)))
        .map(|t| anim.orientation_at(t, targets) * DVec3::NEG_Z)
        .collect()
}

/// The azimuths round block 0's axis at which [`rig_marks`] finds the
/// band's two edges: every 2°.
const BAND_STEPS: usize = 180;

/// What the Sphere pane paints over a stitched pair's thumbnail (M3 plan
/// 13.2), as rig directions, which are the thumbnail's: the equirect is
/// drawn at `ViewParams::equirect(DQuat::IDENTITY)`.
#[derive(Debug, Clone, PartialEq)]
pub struct RigMarks {
    /// The band where both lenses weigh, by azimuth round block 0's axis:
    /// on the great circle from that axis at each, block 1's edge and
    /// then block 0's, with the band the arc between them.
    pub band: Vec<[DVec3; 2]>,
    /// Each lens's axis, by block.
    pub axes: [DVec3; 2],
}

/// The band and the axes of `rig` that the overview paints (M3 plan 13.2;
/// the project review's F025). Lens b weighs a rig direction while its
/// θ on the parallax-corrected ray (`Rig::ray`) is under
/// `band_centre(b) + feather_at(b, 0.0)`, so the band, where
/// `Rig::weights` gives both lenses a weight above 0, lies between the
/// two lenses' edges, each found where its θ crosses that angle. At LOD
/// 0: the thumbnail samples coarser, where `feather_at` can narrow the
/// band it draws, and what is marked is the rig's. An azimuth at which
/// the edges meet or cross, as at a feather of 0, gives the one
/// direction where block 0's edge is, both times.
pub fn rig_marks(rig: &Rig) -> RigMarks {
    let edge = [0, 1].map(|b| rig.band_centre(b) + rig.feather_at(b, 0.0));
    marks_at(rig, edge)
}

/// [`rig_marks`] with each block's edge at `edge[b]` off its axis on
/// the parallax-corrected ray.
fn marks_at(rig: &Rig, edge: [f64; 2]) -> RigMarks {
    let axes = [0, 1].map(|b| rig.lenses[b].lens_from_rig.inverse() * DVec3::Z);
    let rig_from_lens0 = rig.lenses[0].lens_from_rig.inverse();
    let band = (0..BAND_STEPS)
        .map(|i| {
            let phi = std::f64::consts::TAU * i as f64 / BAND_STEPS as f64;
            let (sp, cp) = phi.sin_cos();
            // The great circle from block 0's axis at azimuth φ, α off it.
            let at = |alpha: f64| {
                let (sa, ca) = f64::sin_cos(alpha);
                rig_from_lens0 * DVec3::new(sa * cp, sa * sp, ca)
            };
            // θ_b less its edge along that circle: block 0's rises from its
            // axis, block 1's falls towards block 0's.
            let past =
                |b: usize, alpha: f64| rig.ray(b, at(alpha)).angle_between(DVec3::Z) - edge[b];
            let a0 = crossing(|alpha| past(0, alpha));
            let a1 = crossing(|alpha| -past(1, alpha));
            [at(a1.min(a0)), at(a0)]
        })
        .collect();
    RigMarks { band, axes }
}

/// Where `f`, below 0 at 0 and above it at π, crosses 0, by halving.
fn crossing(f: impl Fn(f64) -> f64) -> f64 {
    let (mut lo, mut hi) = (0.0, std::f64::consts::PI);
    for _ in 0..48 {
        let mid = 0.5 * (lo + hi);
        if f(mid) < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Steps across the band, from one lens's edge to the other's, that the
/// shading's mesh takes at each of [`rig_marks`]'s azimuths.
const BAND_ACROSS: usize = 8;

/// The band's shading on a thumbnail in `rect`: a mesh of `marks.band`'s
/// arcs, each cell drawn where it falls and again a thumbnail's width
/// over where it crosses the seam behind. A cell that still spans more
/// than a quarter of the width straddles a pole, in the thumbnail's top
/// or bottom row, and is left out.
fn band_mesh(rect: egui::Rect, marks: &RigMarks, colour: egui::Color32) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let n = marks.band.len();
    let w = rect.width();
    let across = |[a, z]: [DVec3; 2], j: usize| {
        let f = j as f64 / BAND_ACROSS as f64;
        DQuat::IDENTITY.slerp(DQuat::from_rotation_arc(a, z), f) * a
    };
    for i in 0..n {
        let (here, next) = (marks.band[i], marks.band[(i + 1) % n]);
        for j in 0..BAND_ACROSS {
            let mut quad = [
                across(here, j),
                across(here, j + 1),
                across(next, j + 1),
                across(next, j),
            ]
            .map(|d| to_thumb(rect, d));
            let x0 = quad[0].x;
            for p in &mut quad[1..] {
                if p.x - x0 > w / 2.0 {
                    p.x -= w;
                } else if x0 - p.x > w / 2.0 {
                    p.x += w;
                }
            }
            let (lo, hi) = quad
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(p.x), hi.max(p.x))
                });
            if hi - lo > w / 4.0 {
                continue;
            }
            let mut add = |dx: f32| {
                let base = mesh.vertices.len() as u32;
                for p in quad {
                    mesh.colored_vertex(p + egui::vec2(dx, 0.0), colour);
                }
                mesh.add_triangle(base, base + 1, base + 2);
                mesh.add_triangle(base, base + 2, base + 3);
            };
            add(0.0);
            if lo < rect.left() {
                add(w);
            }
            if hi > rect.right() {
                add(-w);
            }
        }
    }
    mesh
}

/// A stitched pair's band and lens axes over its thumbnail in `rect`
/// (M3 plan 13.2), from the doc's rig through [`rig_marks`], kept by the
/// rig's revision: the band shaded, each axis ringed.
fn rig_marks_ui(s: &mut AppState, painter: &egui::Painter, rect: egui::Rect) {
    let Some((rig, rev)) = s.reframe.doc.as_ref().and_then(|d| d.rig.as_ref()) else {
        return;
    };
    let cache = &mut s.reframe.overview.marks;
    if cache.as_ref().is_none_or(|(r, _)| r != rev) {
        *cache = Some((*rev, rig_marks(rig)));
    }
    let Some((_, marks)) = cache.as_ref() else {
        return;
    };
    let tint = egui::Color32::from_rgba_unmultiplied(60, 160, 255, 90);
    painter.add(egui::Shape::mesh(band_mesh(rect, marks, tint)));
    let colours = [
        egui::Color32::from_rgb(255, 210, 60),
        egui::Color32::from_rgb(80, 220, 255),
    ];
    for (axis, colour) in marks.axes.iter().zip(colours) {
        let p = to_thumb(rect, *axis);
        painter.circle_stroke(p, 4.0, egui::Stroke::new(1.5, colour));
        painter.circle_filled(p, 1.5, colour);
    }
}

/// `points` on the thumbnail as polylines, broken where they cross the
/// seam behind.
fn polylines(rect: egui::Rect, points: impl Iterator<Item = DVec3>) -> Vec<Vec<egui::Pos2>> {
    let mut lines: Vec<Vec<egui::Pos2>> = vec![Vec::new()];
    for d in points {
        let p = to_thumb(rect, d);
        let line = lines.last_mut().map(|l| (l.last().copied(), l));
        match line {
            Some((Some(last), _)) if (p.x - last.x).abs() > rect.width() / 2.0 => {
                lines.push(vec![p]);
            }
            Some((_, l)) => l.push(p),
            None => lines.push(vec![p]),
        }
    }
    lines.retain(|l| l.len() >= 2);
    lines
}

/// The Sphere pane.
pub fn overview_ui(s: &mut AppState, ui: &mut egui::Ui) {
    let avail = ui.available_rect_before_wrap();
    let ppp = ui.ctx().pixels_per_point();
    let stitched = s.stitched();
    let mut w = avail.width().min(avail.height() * 2.0).max(1.0);
    if stitched {
        // `pixel_rect` takes up to three pixels off the width.
        w = w.max((STITCHED_MIN_PX + 3) as f32 / ppp);
    }
    let rect = egui::Rect::from_min_size(avail.min, egui::vec2(w, w / 2.0));
    let rect = crate::viewer::pixel_rect(rect, ppp);
    let response = ui.allocate_rect(rect, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "The sphere"));
    s.reframe.overview.rect = Some(rect);
    let shown = s.overview_frame.clone().filter(|_| !s.raw_view());
    let has_picture = shown.is_some();
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(
        rect,
        OverviewCallback { rect, shown },
    ));
    let painter = ui.painter_at(rect);
    if !has_picture {
        painter.rect_filled(rect, 0.0, egui::Color32::from_gray(20));
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "No picture",
            egui::FontId::proportional(13.0),
            egui::Color32::GRAY,
        );
    } else if stitched {
        rig_marks_ui(s, &painter, rect);
    }
    let t = s.frame_time();
    let Some(doc) = s.reframe.doc.as_ref() else {
        return;
    };
    let out = doc.output();
    let path_color = egui::Color32::from_rgba_unmultiplied(255, 220, 90, 200);
    for line in polylines(rect, path(doc).into_iter()) {
        painter.add(egui::Shape::line(line, egui::Stroke::new(1.5, path_color)));
    }
    let anim = doc.anim();
    let targets = doc.project.targets();
    for k in &anim.orientation.keys {
        let d = anim.orientation_at(k.at.to_secs_f64(), targets) * DVec3::NEG_Z;
        let p = to_thumb(rect, d);
        let fill = if doc.selection.contains(&k.id) {
            ui.visuals().selection.stroke.color
        } else {
            path_color
        };
        painter.circle_filled(p, 3.5, fill);
    }
    let font = egui::FontId::proportional(11.0);
    for tg in targets.iter().filter(|tg| tg.media == doc.clip().media) {
        let a = tg.at(t.to_secs_f64());
        let p = to_thumb(
            rect,
            LonLat {
                lon: a.yaw,
                lat: a.pitch,
            }
            .to_dir(),
        );
        let c = egui::Color32::from_rgb(120, 230, 255);
        let k = 5.0;
        painter.line_segment(
            [p - egui::vec2(k, k), p + egui::vec2(k, k)],
            egui::Stroke::new(1.5, c),
        );
        painter.line_segment(
            [p + egui::vec2(-k, k), p + egui::vec2(k, -k)],
            egui::Stroke::new(1.5, c),
        );
        painter.text(
            p + egui::vec2(7.0, -7.0),
            egui::Align2::LEFT_BOTTOM,
            &tg.name,
            font.clone(),
            c,
        );
    }
    let red = egui::Color32::from_rgb(255, 70, 60);
    match out {
        Output::Flat { .. } => {
            // What the viewer shows: the keys' view, or a look-around.
            let view = ViewParams::new(s.view.q, s.view.lens);
            for line in polylines(rect, footprint(&view, out.size()).into_iter()) {
                painter.add(egui::Shape::line(line, egui::Stroke::new(2.0, red)));
            }
            let c = to_thumb(rect, s.view.q * DVec3::NEG_Z);
            painter.circle_stroke(c, 4.0, egui::Stroke::new(2.0, red));
        }
        Output::Equirect { orientation, .. } => {
            let q = orientation.quat();
            let c = to_thumb(rect, q * DVec3::NEG_Z);
            painter.circle_stroke(c, 6.0, egui::Stroke::new(2.0, red));
            painter.line_segment(
                [c - egui::vec2(9.0, 0.0), c + egui::vec2(9.0, 0.0)],
                egui::Stroke::new(1.5, red),
            );
            painter.line_segment(
                [c - egui::vec2(0.0, 9.0), c + egui::vec2(0.0, 9.0)],
                egui::Stroke::new(1.5, red),
            );
            painter.text(
                c + egui::vec2(10.0, -8.0),
                egui::Align2::LEFT_BOTTOM,
                "Front",
                font.clone(),
                red,
            );
        }
    }
    ui.weak(match out {
        Output::Flat { .. } => "Click to look there, level",
        Output::Equirect { .. } => "Click to turn the 360 output's front there, level",
    });
    if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        let q = level_at(from_thumb(rect, p));
        match out {
            Output::Flat { .. } => s.look_at(q),
            Output::Equirect { .. } => {
                let edits = Orientation::new(q)
                    .map(|o| doc.set_front(o))
                    .unwrap_or_default();
                s.edit("Turn the front", &edits);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use spherecut_sphere::perspective::{Lens, Projection};

    use super::*;

    fn rect() -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(400.0, 200.0))
    }

    #[test]
    fn the_thumbnail_maps_both_ways() {
        let r = rect();
        // Forward is the middle; yaw 90° is three quarters across.
        let mid = to_thumb(r, DVec3::NEG_Z);
        assert!((mid.x - 210.0).abs() < 1e-3 && (mid.y - 120.0).abs() < 1e-3);
        let right = to_thumb(
            r,
            Ypr::from_degrees(90.0, 0.0, 0.0).to_quat() * DVec3::NEG_Z,
        );
        assert!((right.x - 310.0).abs() < 1e-3, "{right:?}");
        let up = to_thumb(
            r,
            Ypr::from_degrees(0.0, 45.0, 0.0).to_quat() * DVec3::NEG_Z,
        );
        assert!((up.y - 70.0).abs() < 1e-3, "{up:?}");
        let p = egui::pos2(123.0, 45.0);
        let back = to_thumb(r, from_thumb(r, p));
        assert!((back - p).length() < 1e-3);
    }

    #[test]
    fn a_click_looks_there_level() {
        let d = Ypr::from_degrees(60.0, 20.0, 0.0).to_quat() * DVec3::NEG_Z;
        let y = Ypr::from_quat(level_at(d));
        assert!((y.yaw.to_degrees() - 60.0).abs() < 1e-9);
        assert!((y.pitch.to_degrees() - 20.0).abs() < 1e-9);
        assert!(y.roll.abs() < 1e-9);
    }

    #[test]
    fn the_footprint_is_the_frame_around_the_centre() {
        let q = Ypr::from_degrees(30.0, 0.0, 0.0).to_quat();
        let view = ViewParams::new(q, Lens::new(Projection::Rectilinear, 90f64.to_radians()));
        let f = footprint(&view, (1920, 1080));
        assert_eq!(f.len(), 4 * EDGE_POINTS + 1);
        // The left and right edges' middles are 45° either side.
        let left = LonLat::from_dir(f[3 * EDGE_POINTS + EDGE_POINTS / 2]);
        let right = LonLat::from_dir(f[EDGE_POINTS + EDGE_POINTS / 2]);
        assert!(
            (left.lon.to_degrees() + 15.0).abs() < 1e-6,
            "{}",
            left.lon.to_degrees()
        );
        assert!(
            (right.lon.to_degrees() - 75.0).abs() < 1e-6,
            "{}",
            right.lon.to_degrees()
        );
    }

    #[test]
    fn a_line_across_the_seam_breaks() {
        let r = rect();
        let pts = [170.0f64, 179.0, -179.0, -170.0]
            .map(|yaw| Ypr::from_degrees(yaw, 0.0, 0.0).to_quat() * DVec3::NEG_Z);
        let lines = polylines(r, pts.into_iter());
        assert_eq!(lines.len(), 2);
    }

    /// The arc from `a` to `z` at `f` of the way.
    fn between(a: DVec3, z: DVec3, f: f64) -> DVec3 {
        DQuat::IDENTITY.slerp(DQuat::from_rotation_arc(a, z), f) * a
    }

    /// `a` turned `angle` further from `z`, on the great circle through
    /// both.
    fn beyond(a: DVec3, z: DVec3, angle: f64) -> DVec3 {
        DQuat::from_axis_angle(z.cross(a).normalize(), angle) * a
    }

    /// Whether every direction in `marks`'s band, along each pair's arc
    /// and between each two pairs in a row, has both of
    /// `Rig::weights(d, [0, 0])` above 0. A pair whose edges meet is no
    /// band there.
    fn inside(rig: &Rig, marks: &RigMarks) -> Result<(), String> {
        let band = &marks.band;
        if band.len() < 3 {
            return Err(format!("the band has {} pairs", band.len()));
        }
        let next = band.iter().cycle().skip(1);
        for (i, (p, n)) in band.iter().zip(next).enumerate() {
            let mid = [between(p[0], n[0], 0.5), between(p[1], n[1], 0.5)];
            for [a, z] in [*p, mid] {
                if a.angle_between(z) < 1e-9 {
                    continue;
                }
                for f in [0.02, 0.25, 0.5, 0.75, 0.98] {
                    let d = between(a, z, f);
                    let w = rig.weights(d, [0.0, 0.0]);
                    if !(w[0] > 0.0 && w[1] > 0.0) {
                        return Err(format!("{d} at {f} of pair {i}'s arc weighs {w:?}"));
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether each direction 0.2° outside each of `marks`'s band's
    /// edges, along its pair's arc, has one of the weights at 0.
    fn outside(rig: &Rig, marks: &RigMarks) -> Result<(), String> {
        for (i, [a, z]) in marks.band.iter().enumerate() {
            for d in [
                beyond(*a, *z, 0.2f64.to_radians()),
                beyond(*z, *a, 0.2f64.to_radians()),
            ] {
                let w = rig.weights(d, [0.0, 0.0]);
                if !(w[0] == 0.0 || w[1] == 0.0) {
                    return Err(format!("{d}, 0.2° outside pair {i}, weighs {w:?}"));
                }
            }
        }
        Ok(())
    }

    /// The overview's band and axes (M3 plan 13.2; the project review's
    /// F025) on a rig of synth's X5-like truth built as rung 3 builds
    /// one, at q = 3.34 m⁻¹ and `Tune::default()`'s 5° feather, where
    /// each band's centre is 93.06° off its axis: every direction inside
    /// the band has both weights above 0, every one 0.2° outside it has
    /// one at 0, and the marks are the lenses' axes. Controls: the band as
    /// 6.2's text had it before F025, each edge 90° + h on its ray, given
    /// to the outside check; a cap about block 0's axis, where it alone
    /// weighs, given to the inside check.
    #[test]
    fn the_overviews_band_and_axes_are_the_rigs() {
        use spherecut_sphere::rig::Tune;
        use spherecut_synth::rung;
        use spherecut_testkit::control::must_fail;

        let truth = rung::camera();
        let tune = Tune {
            q_per_m: 3.34,
            ..Tune::default()
        };
        assert_eq!(tune.feather_deg, 5.0);
        let rig = spherecut_boundary::sphere_rig(
            &truth.cal,
            &truth.planted,
            &tune,
            rung::FRONT_TRACK,
            rung::SIDES,
        )
        .unwrap();
        assert!((rig.band_centre(0).to_degrees() - 93.06).abs() < 0.05);
        let marks = rig_marks(&rig);
        inside(&rig, &marks).unwrap();
        outside(&rig, &marks).unwrap();
        for b in 0..2 {
            let axis = rig.lenses[b].lens_from_rig.inverse() * DVec3::Z;
            assert!(marks.axes[b].angle_between(axis) < 1e-9, "{b}");
        }

        // Controls.
        let pre_f025 = marks_at(&rig, [std::f64::consts::FRAC_PI_2 + rig.feather; 2]);
        must_fail("the band before F025", outside(&rig, &pre_f025));
        let cap = RigMarks {
            band: marks
                .band
                .iter()
                .map(|[_, z]| [marks.axes[0], between(marks.axes[0], *z, 0.8)])
                .collect(),
            axes: marks.axes,
        };
        must_fail("a cap about block 0's axis", inside(&rig, &cap));
    }
}
