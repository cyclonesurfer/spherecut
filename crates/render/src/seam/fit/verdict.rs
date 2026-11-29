//! 8.6's rules as one function (M3 plan 8.6, 22.3): what a camera's
//! table entry becomes after one or two clips' reports. A rule that is
//! decisive settles its convention; one that isn't takes its row's
//! redirect value or stays open, and says so. There is always an entry.
//!
//! The entry starts from the fit's own outcome: the simplest member of
//! the class stage J names that the second scene's best class holds too
//! (a wall's gross class is wider than an open take's fine one), or the
//! class's simplest where the two share none, with the readings the
//! classes were judged under; or the fitted extrinsics where no
//! candidate predicts the rotation. Where the base geometry is itself
//! one of those members, it is the one taken (`pick`): a fit that
//! starts from a member of the class it names keeps it. A rule that
//! settles sets its answer;
//! one that redirects
//! sets its row's redirect value; one that stays open leaves the
//! outcome's value, as "best of N, not decisive".
//!
//! A question the decisiveness rule judges is settled when its own clip
//! holds conditions 1 to 3 ([`super::Question::settled`]) and the second
//! scene holds condition 4: it asks the same question, settles it, and
//! names the same answer. With no second scene nothing is settled.

use serde::{Deserialize, Serialize};
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Binding, CanvasMap, Extrinsics, Generation, Geometry, QuarterTurn, Status, TranslationConv,
    TurnAxis,
};

use super::fine::SIGMA_FLOOR_PX;
use super::judge::{self, FLOOR_PX, GROSS_NCC};
use super::{
    Answer, Class, FitReport, Kind, ParamId, Question, QuestionId, Reading, VERSION, simplicity,
};
use crate::seam::predict::SceneDepth;

/// What the rules are told beside the reports.
#[derive(Debug, Clone, PartialEq)]
pub struct Rules {
    /// Whether the clips are stand-ins for the takes the rules were
    /// written for (clips 8 to 10 before takes 14 and 15): what settles
    /// is then recorded as provisional evidence.
    pub provisional: bool,
    /// What the entry's evidence ends with, citing the run: the docs path
    /// of the note that records it (`rig-fit --note`), which a row of the
    /// table of cameras cites, or, where no note is named, the report
    /// `rig-fit` wrote.
    pub evidence: String,
    /// The tripod's height from Pat's note, in metres, which the usable
    /// take's rule asks for and Q4 checks the fitted height against.
    pub tripod_height_m: Option<f64>,
    /// Whether Pat's note says nothing stood nearer than 10 m (the
    /// usable take's rule); `None` where the note doesn't say.
    pub clear_to_10m: Option<bool>,
    /// Whether Q4 is settled for this camera, so that the scale the wall
    /// is read at is fixed: the tz row comes after Q4, and before it the
    /// translation stays `AsStored`. Neither report of a wall and a turn
    /// asks Q4, and a wall beside the open take has no second scene for
    /// its own question, so the rules are told: `true` once take 14's
    /// verdict has settled Q4 and the entry these reports were fitted
    /// under holds its canvas map.
    pub scale_settled: bool,
}

/// How one rule came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The rule's "settled when" held, and the entry takes its answer.
    Settled,
    /// Its "redirect when" held, and the entry takes the row's redirect
    /// value.
    Redirect,
    /// Neither: the entry keeps the fit's own outcome, the best of its
    /// candidates, and the question stays open with its numbers.
    Open,
}

/// One rule that spoke, in words a note can quote.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fired {
    pub question: QuestionId,
    pub outcome: Outcome,
    /// What it found, with its numbers.
    pub text: String,
}

/// A camera's table entry as the rules leave it.
///
/// Its JSON is in a report's form: every key required, unknown keys
/// refused, and an entry of another [`super::VERSION`] refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// [`super::VERSION`]: the version of the reports it was made from
    /// and of the rules that made it.
    #[serde(deserialize_with = "version")]
    pub version: u32,
    /// The conventions, with their status and evidence.
    pub geometry: Geometry,
    /// Whether the app stitches the camera's files: false only where
    /// the gross rule fails, and the geometry is then the report's base
    /// as given.
    pub stitchable: bool,
    /// Every rule that spoke, in [`QuestionId::ALL`]'s order.
    pub fired: Vec<Fired>,
}

/// Reads an entry's version, and refuses any but [`super::VERSION`].
fn version<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    super::version_of(d, "entry")
}

/// What the rules have said, and whether any of it keeps the entry
/// from `Status::Settled`.
#[derive(Default)]
struct Said {
    fired: Vec<Fired>,
    held_back: bool,
}

impl Said {
    fn say(&mut self, question: QuestionId, outcome: Outcome, text: String) {
        self.fired.push(Fired {
            question,
            outcome,
            text,
        });
    }

    fn settled(&mut self, question: QuestionId, text: String) {
        self.say(question, Outcome::Settled, text);
    }

    /// A redirect that is its row's last word: `Reversed` where the
    /// bindings can't be told apart, V6, and `RadialOnly` where d5 to
    /// d12 can't be measured.
    fn ruled(&mut self, question: QuestionId, text: String) {
        self.say(question, Outcome::Redirect, text);
    }

    /// A redirect that leaves its question to another take or to an own
    /// calibration.
    fn redirected(&mut self, question: QuestionId, text: String) {
        self.say(question, Outcome::Redirect, text);
        self.held_back = true;
    }

    fn open(&mut self, question: QuestionId, text: String) {
        self.say(question, Outcome::Open, text);
        self.held_back = true;
    }
}

/// A question's name in an entry's evidence.
fn label(id: QuestionId) -> &'static str {
    match id {
        QuestionId::Usable => "usable take",
        QuestionId::Gross => "gross",
        QuestionId::Q2a => "Q2a",
        QuestionId::Q2b => "Q2b",
        QuestionId::Q4 => "Q4",
        QuestionId::Q5 => "Q5",
        QuestionId::Q6 => "Q6",
        QuestionId::V3V6 => "V3 or V6",
        QuestionId::Tz => "tz",
        QuestionId::Floor => "floor",
        QuestionId::Upright => "up and down",
    }
}

/// The decisiveness rule's numbers of a question, for a rule's text.
fn numbers(q: &Question) -> String {
    format!(
        "best {:.2} px, runner-up {:.2} px, σ {:.3} px, {} of {} sets",
        q.best_px, q.runner_up_px, q.sigma_px, q.wins, q.sets
    )
}

/// Whether `q` is settled: on its own clip (conditions 1 to 3, or its
/// own rule), on a take that isn't unusable, and on `other`, the second
/// scene, which condition 4 asks to put the same question, settle it
/// and name the same answer, by `same`. The error says what is missing.
fn decisive(
    q: &Question,
    usable: Option<bool>,
    other: Option<&FitReport>,
    same: impl Fn(&FitReport, &Question) -> bool,
) -> Result<(), String> {
    if usable == Some(false) {
        return Err("the take isn't usable".to_owned());
    }
    if !q.settled {
        let failed: Vec<String> = (1..=3)
            .zip(q.conditions)
            .filter(|(_, held)| !held)
            .map(|(n, _)| n.to_string())
            .collect();
        // A question with a rule of its own holds none of conditions 1
        // to 3, which are no part of what it failed.
        let own = judge::rules_itself(q.id);
        return Err(if own || failed.is_empty() || q.best.is_none() {
            "its own rule doesn't hold".to_owned()
        } else {
            format!("it fails condition {}", failed.join(" and "))
        });
    }
    let Some(other) = other else {
        return Err("there is no second scene for condition 4".to_owned());
    };
    let Some(theirs) = other.question(q.id) else {
        return Err("the second scene doesn't ask it, so condition 4 fails".to_owned());
    };
    if !theirs.settled {
        return Err("the second scene doesn't settle it, so condition 4 fails".to_owned());
    }
    if !same(other, theirs) {
        return Err("the second scene names another answer, so condition 4 fails".to_owned());
    }
    Ok(())
}

/// A member's binding, extrinsics and turn axis: what tells one member
/// of a class from another.
fn conventions(geo: &Geometry) -> (Binding, Extrinsics, TurnAxis) {
    (geo.binding, geo.extrinsics, geo.turn)
}

/// The member an entry takes of `members`: `base`'s own where it is one
/// of them, and otherwise the simplest, the first by [`simplicity`]
/// (the fewest minus signs, then the placeholder's axes and order, the
/// least roll offset and turn axis Y, and among equals the first as the
/// report lists them).
///
/// A class's members are what the fit can't tell apart, so nothing it
/// found moves the base off itself, and a fit that starts from the row
/// it wrote steps to that row again. Without this the entry wandered:
/// on clips 8 and 10 (M3.6) the fit started from its own entry named a
/// simpler member of the same two classes, and from that one a third.
fn pick<'g>(members: impl Iterator<Item = &'g Geometry>, base: &Geometry) -> Option<&'g Geometry> {
    members.min_by_key(|member| (conventions(member) != conventions(base), simplicity(member)))
}

/// What an entry takes of a class's member: its binding, extrinsics,
/// turn axis, translation, generation and V6 reading. The canvas map is
/// Q4's and the quarter turn the up-and-down rule's.
fn take(geo: &mut Geometry, from: &Geometry) {
    geo.binding = from.binding;
    geo.extrinsics = from.extrinsics;
    geo.turn = from.turn;
    geo.tz = from.tz;
    geo.generation = from.generation;
    geo.v6 = from.v6;
}

/// The rules at work on one pair of reports.
struct Ruling<'a> {
    /// The clip the rules read, and the second scene.
    first: &'a FitReport,
    other: Option<&'a FitReport>,
    /// The base geometry the entry started from, which [`pick`] keeps
    /// where it is a member.
    base: &'a Geometry,
    rules: &'a Rules,
    /// Whether the take is usable; `None` where the clip isn't asked.
    usable: Option<bool>,
    /// The member the entry takes: of the class stage J names, or of
    /// the best class of the binding Q2b's rule keeps
    /// ([`Ruling::rebound`]).
    member: Option<Geometry>,
    /// The class it was taken from.
    from: Option<&'a Class>,
    /// How many of that class's members the second scene's class holds
    /// too, where the member was taken from among those; `None` where
    /// it was taken from the whole class.
    among: Option<usize>,
    /// The quarter turn of the member the entry's geometry was taken
    /// from, which the fit gave it; `None` where it took none.
    taken: Option<QuarterTurn>,
    geo: Geometry,
    said: Said,
}

impl<'a> Ruling<'a> {
    /// The entry's member under the binding Q2b's rule gave it. A class
    /// is of one binding, and the rule may keep the other one than that
    /// of the class stage J names: `Reversed`, where the seam can't tell
    /// the two apart. The member is then taken again, from the best
    /// class of the binding kept, the one of the least residual: of its
    /// members that the second scene's best class of that binding holds
    /// too, or of its own where they share none, the one [`pick`]
    /// takes, the base's own or the simplest.
    ///
    /// Without this the entry was the named class's member bound the
    /// other way round, a geometry no class chose, and two scenes that
    /// named classes of different bindings could agree on no member:
    /// on clips 8 and 10 (M3.6) clip 8 named its direct class, clip 10
    /// its reversed one, and the entry was the simplest of clip 8's 576,
    /// which clip 10 ranks last. Where no class is of the binding kept,
    /// the member stands, and its quarter turn is [`Ruling::carried`]'s.
    fn rebound(&mut self) {
        let kept = self.geo.binding;
        if self.member.as_ref().is_none_or(|m| m.binding == kept) {
            return;
        }
        let best = |report: &'a FitReport| -> Option<&'a Class> {
            let residual = |class: &Class| judge::or_last(class.residual_px);
            report
                .classes
                .iter()
                .filter(|class| class.members.iter().any(|m| m.binding == kept))
                .min_by(|a, b| residual(a).total_cmp(&residual(b)))
        };
        let Some(class) = best(self.first) else {
            return;
        };
        let theirs = self.other.and_then(best);
        let of = conventions;
        let agreed = |member: &&Geometry| {
            theirs.is_some_and(|class| class.members.iter().any(|m| of(m) == of(member)))
        };
        let bound = || class.members.iter().filter(|m| m.binding == kept);
        let shared = bound().filter(agreed).count();
        let (member, among) = match pick(bound().filter(agreed), self.base) {
            Some(member) => (Some(member), Some(shared)),
            None => (pick(bound(), self.base), None),
        };
        let Some(member) = member.cloned() else {
            return;
        };
        take(&mut self.geo, &member);
        self.taken = Some(member.upright);
        self.member = Some(member);
        self.from = Some(class);
        self.among = among;
    }
}

impl Ruling<'_> {
    /// The usable take's row: the fit's own part of it, the horizon
    /// where it was measured, a second heading that is usable too, and
    /// what Pat's note must say.
    fn usable(&mut self) {
        let Some(q) = self.first.question(QuestionId::Usable) else {
            return;
        };
        let mut missing: Vec<String> = Vec::new();
        if !q.settled {
            missing.push(
                "12 valid bins of 18 at each side with no sector over 0.18° across".to_owned(),
            );
        }
        if let Some(row) = &self.first.upright {
            let tilt = row
                .turns
                .iter()
                .map(|turn| turn.horizon.tilt_deg.abs())
                .fold(f64::NAN, f64::min);
            // NaN, no horizon at all, is not within 5°.
            if tilt.is_nan() || tilt > 5.0 {
                missing.push(format!(
                    "a horizon within 5° of level, where it is {tilt:.1}°"
                ));
            }
        }
        let second_heading = self.other.is_some_and(|other| {
            other
                .question(QuestionId::Usable)
                .is_some_and(|theirs| theirs.settled)
        });
        if !second_heading {
            missing.push("a usable second heading".to_owned());
        }
        if !self.rules.tripod_height_m.is_some_and(|h| h > 0.0) {
            missing.push("the tripod's height in Pat's note".to_owned());
        }
        if self.rules.clear_to_10m != Some(true) {
            missing.push("Pat's word that nothing stood nearer than 10 m".to_owned());
        }
        let usable = missing.is_empty();
        if usable {
            let text = "the take is usable".to_owned();
            self.said.settled(QuestionId::Usable, text);
        } else {
            let text = format!("a re-take is asked for, missing {}", missing.join("; "));
            self.said.redirected(QuestionId::Usable, text);
        }
        self.usable = Some(usable);
    }

    /// Q2a from take 15's lumas: the screen's side is the track covered
    /// early while the other wasn't.
    fn screen_side(&mut self) {
        let cover = self
            .first
            .cover
            .or(self.other.and_then(|other| other.cover));
        let Some(cover) = cover else {
            return;
        };
        let covered = |t: usize| cover.early[t] < 0.3 * cover.late[t];
        let lit = |t: usize| cover.early[t] >= 0.8 * cover.late[t];
        let at = format!(
            "early over late {:.2} on track 0 and {:.2} on track 1",
            cover.early[0] / cover.late[0],
            cover.early[1] / cover.late[1]
        );
        match [0, 1].into_iter().find(|&t| covered(t) && lit(1 - t)) {
            Some(t) => {
                let text = format!("track {t} is the screen's side ({at})");
                self.said.settled(QuestionId::Q2a, text);
            }
            None => {
                let text =
                    format!("neither track or both were covered, so Pat redoes take 15 ({at})");
                self.said.ruled(QuestionId::Q2a, text);
            }
        }
    }

    /// Q2b: the binding the rule settles; `Reversed` where the two can't
    /// be told apart; the fit's own otherwise.
    fn binding(&mut self) {
        let Some(q) = self.first.question(QuestionId::Q2b) else {
            return;
        };
        let Some(Answer::Binding(best)) = q.best else {
            return;
        };
        let at = numbers(q);
        if self.member.is_none() {
            let text = format!(
                "the binding is the fit's own under its fitted extrinsics, {:?} ({at})",
                self.geo.binding
            );
            self.said.open(QuestionId::Q2b, text);
            return;
        }
        match decisive(q, self.usable, self.other, |_, theirs| {
            theirs.best == q.best
        }) {
            Ok(()) => {
                self.geo.binding = best;
                self.said
                    .settled(QuestionId::Q2b, format!("{best:?} ({at})"));
            }
            Err(_) if !q.conditions[1] => {
                self.geo.binding = Binding::Reversed;
                let text = format!("indistinguishable at the seam, so Reversed is kept ({at})");
                self.said.ruled(QuestionId::Q2b, text);
            }
            Err(why) => {
                let text = format!(
                    "best of 2, not decisive, and the fit's own {:?} is kept ({best:?} ranks \
                     first; {why}; {at})",
                    self.geo.binding
                );
                self.said.open(QuestionId::Q2b, text);
            }
        }
    }

    /// Q6: the class the rule settles, whole or as a gross class with
    /// its fine class open; the fitted extrinsics where no candidate
    /// predicts the rotation; the best class otherwise.
    fn class(&mut self) {
        let Some(judged) = &self.first.judge else {
            return;
        };
        let q = self.first.question(QuestionId::Q6);
        let at = q.map_or_else(|| "not asked".to_owned(), numbers);
        let Some(member) = &self.member else {
            // Each direction the clip determines, at its own tolerance.
            let within: Vec<String> = ["X", "Y", "Z"]
                .iter()
                .zip(judged.tolerances_deg)
                .filter(|(_, tolerance)| tolerance.is_finite())
                .map(|(axis, tolerance)| format!("{tolerance:.3}° about {axis}"))
                .collect();
            let within = match within.split_last() {
                Some((last, [])) => last.clone(),
                Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
                None => format!("{:.3}°", judged.tolerance_deg),
            };
            let text = format!(
                "no candidate predicts the fitted rotation within {within}, so the extrinsics \
                 are the fit's own ({at})"
            );
            self.said.redirected(QuestionId::Q6, text);
            return;
        };
        let named = judged.class.and_then(|class| self.first.classes.get(class));
        let members = self.from.map_or(0, |class| class.members.len());
        // Which member it is: the base's own, kept, or the simplest; and
        // of which of the class's members, all or those the second
        // scene's class holds too.
        let which = match conventions(member) == conventions(self.base) {
            true => "the base's own",
            false => "the simplest",
        };
        let of = |whose: &str| match self.among {
            Some(n) if n < members => format!(
                "{which} of the {n} of {whose} {members} members the second scene's class holds \
                 too"
            ),
            _ => format!("{which} of {whose} {members} members"),
        };
        // Taken from another class than the one stage J names.
        let moved = match (named, self.from) {
            (Some(named), Some(from)) => !std::ptr::eq(named, from),
            _ => false,
        };
        let at = match moved {
            true => format!(
                "the member is the best {:?} class's, the binding kept; {at}",
                member.binding
            ),
            false => at,
        };
        let open: &[[f64; 3]] = self
            .first
            .fine
            .as_ref()
            .map_or(&[], |fine| &fine.undetermined);
        // The second scene's best class holds the member taken.
        let same = |theirs: &FitReport, asked: &Question| {
            let class = match asked.best {
                Some(Answer::Class(class)) => theirs.classes.get(class),
                _ => None,
            };
            class.is_some_and(|class| {
                class.members.iter().any(|other| {
                    (other.binding, other.extrinsics, other.turn)
                        == (member.binding, member.extrinsics, member.turn)
                })
            })
        };
        match q.map(|q| decisive(q, self.usable, self.other, same)) {
            Some(Ok(())) if open.is_empty() && !self.rules.provisional => {
                let text = format!("{} ({at})", of("the settled class's"));
                self.said.settled(QuestionId::Q6, text);
            }
            Some(Ok(())) => {
                let until = if self.rules.provisional {
                    " until take 14"
                } else {
                    ""
                };
                let text = format!(
                    "the gross class and the relative roll, with {} and the fine class \
                     open{until} ({at}; open directions {open:?})",
                    of("its")
                );
                self.said.redirected(QuestionId::Q6, text);
            }
            Some(Err(why)) => {
                let text = format!(
                    "best of {} classes, not decisive, with {} ({why}; {at})",
                    self.first.classes.len(),
                    of("its")
                );
                self.said.open(QuestionId::Q6, text);
            }
            None => {
                let text = "the class stage J names, of which no question was asked".to_owned();
                self.said.open(QuestionId::Q6, text);
            }
        }
    }

    /// Q4: the canvas map the fitted scale reads as, where the rule
    /// holds; the fitted scale where it reads as none; the base's map
    /// otherwise, and always on stand-in clips.
    fn scale(&mut self) {
        let Some(q) = self.first.question(QuestionId::Q4) else {
            return;
        };
        let param = |id: ParamId| {
            let fine = self.first.fine.as_ref()?;
            fine.params.iter().find(|param| param.id == id)
        };
        let at = param(ParamId::Scale).map_or_else(
            || "no scale fitted".to_owned(),
            |scale| format!("scale {:.5} with σ {:.5}", scale.value, scale.sigma),
        );
        let stays = self.geo.canvas;
        if self.rules.provisional {
            let text = format!("stays {stays:?}, which clips 8 to 10 can't settle ({at})");
            self.said.open(QuestionId::Q4, text);
            return;
        }
        if self.usable == Some(false) {
            let text = format!("stays {stays:?}, the take not being usable ({at})");
            self.said.open(QuestionId::Q4, text);
            return;
        }
        match q.best {
            Some(Answer::Canvas(CanvasMap::Fitted { scale }))
                if scale.is_finite() && scale > 0.0 =>
            {
                self.geo.canvas = CanvasMap::Fitted { scale };
                let text = format!(
                    "between or beyond the readings, so the canvas map is the fitted scale \
                     {scale:.5} over C ({at})"
                );
                self.said.redirected(QuestionId::Q4, text);
            }
            Some(Answer::Canvas(map)) if !matches!(map, CanvasMap::Fitted { .. }) => {
                let height = param(ParamId::Height).map(|height| height.value);
                let height_held = self
                    .rules
                    .tripod_height_m
                    .zip(height)
                    .is_some_and(|(stated, found)| (found / stated - 1.0).abs() <= 0.1);
                let held = decisive(q, self.usable, self.other, |_, theirs| {
                    theirs.best == q.best
                })
                .and_then(|()| {
                    if height_held {
                        Ok(())
                    } else {
                        Err("the fitted height isn't within 10 % of Pat's".to_owned())
                    }
                });
                match held {
                    Ok(()) => {
                        self.geo.canvas = map;
                        self.said.settled(QuestionId::Q4, format!("{map:?} ({at})"));
                    }
                    Err(why) => {
                        let text = format!(
                            "stays {stays:?}, not decisive, the scale reading as {map:?} \
                             ({why}; {at})"
                        );
                        self.said.open(QuestionId::Q4, text);
                    }
                }
            }
            _ => {
                let text = format!("stays {stays:?}, the report naming no canvas map ({at})");
                self.said.open(QuestionId::Q4, text);
            }
        }
    }

    /// V3 or V6: the one the rule settles on take 14, and V6 otherwise.
    fn generation(&mut self) {
        let Some(q) = self.first.question(QuestionId::V3V6) else {
            return;
        };
        let Some(Answer::Generation(best)) = q.best else {
            return;
        };
        let at = numbers(q);
        let held = if self.rules.provisional {
            Err("the question is take 14's".to_owned())
        } else {
            decisive(q, self.usable, self.other, |_, theirs| {
                theirs.best == q.best
            })
        };
        match held {
            Ok(()) => {
                self.geo.generation = best;
                self.said
                    .settled(QuestionId::V3V6, format!("{best:?} ({at})"));
            }
            Err(why) => {
                self.geo.generation = Generation::V6;
                let text = format!("V6, the one field 136 = 4 marks in use ({why}; {at})");
                self.said.ruled(QuestionId::V3V6, text);
            }
        }
    }

    /// Q5, under V6: the reading the rule settles; the best one where
    /// none fits, with the residual floor's branch where the floor's
    /// rule redirects; `RadialOnly` where
    /// every reading's predicted field lies within σ's floor of the
    /// best's, so that d5 to d12 can't be read at the seam (8.6); the
    /// readings the classes were judged under otherwise. Residuals that
    /// tell no reading from the best, from fields that differ, are the
    /// footage's want, and leave Q5 open.
    fn reading(&mut self) {
        if self.geo.generation != Generation::V6 {
            return;
        }
        let Some(q) = self.first.question(QuestionId::Q5) else {
            return;
        };
        let Some(Answer::Reading(best)) = q.best else {
            return;
        };
        // Q5 reads the along-seam part where the tilts are open.
        let along = matches!(self.first.kind, Kind::Wall | Kind::Turn);
        let rows = self.first.judge.as_ref().map_or(&[][..], |j| &j.readings);
        let rows: Vec<(V6Reading, f64, f64)> = rows
            .iter()
            .filter_map(|row| match row.reading {
                Reading::V6(v6) => {
                    let px = if along { row.along_px } else { row.residual_px };
                    Some((v6, judge::or_last(px), row.apart_px))
                }
                Reading::V3 => None,
            })
            .collect();
        let n = rows.len();
        // How far the farthest reading's field lies from the best's; NaN
        // where any reading's is unknown.
        let apart = rows.iter().map(|row| row.2).fold(0.0, |far: f64, apart| {
            if far.is_nan() || apart.is_nan() {
                f64::NAN
            } else {
                far.max(apart)
            }
        });
        let radial = rows.iter().find(|row| row.0 == V6Reading::RADIAL_ONLY);
        let alike = n > 1 && apart < SIGMA_FLOOR_PX;
        let at = numbers(q);
        if q.best_px > FLOOR_PX {
            self.geo.v6 = best;
            // The residual floor's branch is the floor's rule's, where
            // it is asked and redirects.
            let floor = self
                .first
                .question(QuestionId::Floor)
                .is_some_and(|floor| !floor.settled);
            let follows = match floor {
                true => " and the residual floor's branch follows",
                false => "",
            };
            let text = format!(
                "no listed reading fits, residual {:.2} px, so the best of {n} is \
                 kept{follows} ({best:?}; {at})",
                q.best_px
            );
            self.said.redirected(QuestionId::Q5, text);
        } else if alike {
            self.geo.v6 = V6Reading::RADIAL_ONLY;
            let text = format!(
                "d5 to d12 not measurable at the seam on this unit, so RadialOnly is kept \
                 (the {n} readings' predicted fields lie within {apart:.3} px of the best's, \
                 under σ's floor of {SIGMA_FLOOR_PX} px; {at})"
            );
            self.said.ruled(QuestionId::Q5, text);
        } else {
            let gain = radial.map_or(f64::NAN, |radial| radial.1 - q.best_px);
            let held = decisive(q, self.usable, self.other, |_, theirs| {
                theirs.best == q.best
            })
            .and_then(|()| {
                // A decisive RadialOnly has nothing to lower.
                if best == V6Reading::RADIAL_ONLY || gain >= 0.3 {
                    Ok(())
                } else {
                    Err(format!(
                        "it lowers RadialOnly's residual by {gain:.2} px, not 0.3"
                    ))
                }
            });
            match held {
                Ok(()) => {
                    self.geo.v6 = best;
                    let text = format!("{best:?} ({gain:.2} px under RadialOnly; {at})");
                    self.said.settled(QuestionId::Q5, text);
                }
                Err(why) => {
                    let text = format!(
                        "best of {n}, not decisive, and the reading the classes were judged \
                         under is kept ({best:?} ranks first; {why}; {at})"
                    );
                    self.said.open(QuestionId::Q5, text);
                }
            }
        }
    }

    /// The tz row, restated for the translation's two readings (the
    /// review's F021), on a clip whose sectors hold a q. Before Q4 is
    /// settled ([`Rules::scale_settled`]; stand-in clips never have it)
    /// it is `AsStored`, the physical prior, whatever the ranking. With
    /// the scale fixed, the reading the rule ranks first is settled
    /// where the sectors' median q under it lies in [0.4, 1.0] m⁻¹;
    /// with the q in range and the ranking not decisive it is
    /// `AsStored`; with the q out of range the translation is to be
    /// fitted, and `AsStored` stays until then. The q is that of the
    /// reading ranked first: the other's isn't in the report.
    fn translation(&mut self) {
        if self.member.is_none() || !matches!(self.first.kind, Kind::Wall | Kind::Turn) {
            return;
        }
        let Some(q) = self.first.question(QuestionId::Tz) else {
            return;
        };
        let Some(Answer::Tz(best)) = q.best else {
            return;
        };
        let median = match self.first.fine.as_ref().map(|fine| &fine.depth) {
            Some(SceneDepth::Sectors(q)) => judge::median_q(q),
            _ => f64::NAN,
        };
        let at = format!(
            "{best:?} ranks first with the sectors' median q {median:.2} m⁻¹; {}",
            numbers(q)
        );
        let in_range = (0.4..=1.0).contains(&median);
        if self.rules.provisional || !self.rules.scale_settled {
            self.geo.tz = TranslationConv::AsStored;
            let text = format!("AsStored, the physical prior, before Q4 is settled ({at})");
            self.said.redirected(QuestionId::Tz, text);
            return;
        }
        match decisive(q, self.usable, self.other, |_, theirs| {
            theirs.best == q.best
        }) {
            _ if !in_range => {
                self.geo.tz = TranslationConv::AsStored;
                let text = format!(
                    "the reading ranked first puts the wall outside 0.4 to 1.0 m⁻¹, so the \
                     translation is to be fitted and AsStored stays until then ({at})"
                );
                self.said.redirected(QuestionId::Tz, text);
            }
            Ok(()) => {
                self.geo.tz = best;
                self.said
                    .settled(QuestionId::Tz, format!("{best:?} ({at})"));
            }
            Err(why) => {
                self.geo.tz = TranslationConv::AsStored;
                let text = format!("AsStored, not decisive ({why}; {at})");
                self.said.ruled(QuestionId::Tz, text);
            }
        }
    }

    /// The residual floor: held, or an own calibration, of which
    /// nothing is applied here (8.7).
    fn floor(&mut self) {
        let Some(q) = self.first.question(QuestionId::Floor) else {
            return;
        };
        let fine = self.first.fine.as_ref();
        let px = fine.map_or(f64::NAN, |fine| fine.median_residual_px);
        if q.settled {
            let text = format!("held ({px:.2} px, at most {FLOOR_PX})");
            self.said.settled(QuestionId::Floor, text);
        } else {
            let text = format!(
                "an own calibration that also frees each lens's scale and ξ, of which \
                 nothing is applied here ({px:.2} px, above {FLOOR_PX})"
            );
            self.said.redirected(QuestionId::Floor, text);
        }
    }

    /// The quarter turn the fit gave the geometry the entry holds: its
    /// member's, or, where Q2b's rule bound the entry the other way
    /// round, that of the member of that binding with the same
    /// extrinsics and turn axis, in whichever class it is. A quarter
    /// turn is a rig's, and the two bindings' rigs needn't hold the
    /// camera the same way up (a planted camera's lay a half turn
    /// apart in M3.6's run from a file), so the member's own could show
    /// the picture upside down. Where the report holds no such member
    /// the member's own stands.
    fn carried(&self) -> Option<QuarterTurn> {
        let Some(member) = self.member.as_ref() else {
            return self.taken;
        };
        if member.binding == self.geo.binding {
            return self.taken;
        }
        let of = |geo: &Geometry| (geo.binding, geo.extrinsics, geo.turn);
        let bound = (self.geo.binding, member.extrinsics, member.turn);
        let classes = self.first.classes.iter();
        classes
            .flat_map(|class| &class.members)
            .find(|other| of(other) == bound)
            .map(|other| other.upright)
            .or(self.taken)
    }

    /// Up and down: the quarter turn the fit carried to the geometry
    /// the entry holds ([`Ruling::carried`]), or the base's own where
    /// it took no member. That turn is settled where the horizon rule
    /// passes one quarter turn, and record 2 registers within 1° of
    /// identity under it or wasn't registered at all. It is open where
    /// the two checks disagree, the horizon rule's being kept, and
    /// where none or several quarter turns pass: the fit then carried
    /// the base's nadir ([`super::Upright::Rule`]), so the turn is the
    /// one that keeps the base's up and down.
    ///
    /// The plan's row keeps `upright` at 0 where the rule picks none.
    /// That is no turn taken from the rule, on the base's own rig. A
    /// twin's rig holds the camera a quarter or half turn round (6.2),
    /// and the entry takes a class's simplest member, whichever twin
    /// that is: at 0 clip 8's entry lay on its side (M3.6's run).
    fn upright(&mut self) {
        let Some(row) = &self.first.upright else {
            return;
        };
        let asked = self.first.question(QuestionId::Upright);
        let choice = row.choice.filter(|_| asked.is_none_or(|q| q.settled));
        // The rule's turn is that of the candidate it was read on; the
        // entry's is its own member's, which the fit carried there by
        // the nadir.
        let carried = self.carried();
        let choice = choice.map(|turn| carried.unwrap_or(turn));
        match (choice, row.registration) {
            (Some(turn), Some(seen)) if seen.angle_deg <= 1.0 => {
                self.geo.upright = turn;
                let text = format!(
                    "{turn:?}, by the horizon rule and record 2 ({:.2}° from identity)",
                    seen.angle_deg
                );
                self.said.settled(QuestionId::Upright, text);
            }
            (Some(turn), Some(seen)) => {
                self.geo.upright = turn;
                let text = format!(
                    "open at the horizon rule's {turn:?}, the two checks disagreeing (record 2 \
                     registers {:.2}° from identity under it)",
                    seen.angle_deg
                );
                self.said.redirected(QuestionId::Upright, text);
            }
            (Some(turn), None) => {
                self.geo.upright = turn;
                let text = format!("{turn:?}, by the horizon rule alone (no record 2 registered)");
                self.said.settled(QuestionId::Upright, text);
            }
            (None, _) => {
                let turn = carried.unwrap_or(self.geo.upright);
                self.geo.upright = turn;
                let passing = row
                    .turns
                    .iter()
                    .filter(|turn| {
                        turn.horizon.tilt_deg.abs() <= 5.0 && turn.horizon.upper_over_lower > 1.0
                    })
                    .count();
                let text = format!(
                    "open at {turn:?}, which keeps the base's up and down ({passing} of {} \
                     quarter turns pass the horizon rule)",
                    row.turns.len()
                );
                self.said.redirected(QuestionId::Upright, text);
            }
        }
    }
}

/// 8.6's rules on `primary`'s report, with `second` as the second scene
/// that condition 4 of the decisiveness rule asks for: each question the
/// reports speak to is settled, redirected or left open as its row says,
/// and the entry takes what follows, from `primary`'s base geometry, at
/// this build's [`super::VERSION`].
///
/// The gross rule fails where every clip that ran stage G fails it: the
/// entry is then `primary`'s base as given, not stitchable. Where
/// `primary` alone fails it, the rules read `second` with `primary` as
/// its second scene.
///
/// The entry's status is `Fitted` where it holds a fitted canvas map or
/// fitted extrinsics, `Settled` where the rules aren't provisional, Q6
/// is settled and no rule stays open or redirects to another take, and
/// `Provisional` otherwise; with no stage J it is the base's. Its
/// evidence names each rule that spoke and ends with the rules' own.
///
/// It always returns an entry (8.6's "M3.6 always writes an entry"): it
/// never fails and never panics, whatever the reports hold, NaN
/// included, and whether or not they are of one camera.
pub fn verdict(primary: &FitReport, second: Option<&FitReport>, rules: &Rules) -> Entry {
    let mut said = Said::default();

    // The gross rule, on every clip that ran stage G.
    let passes = |report: &FitReport| {
        let q = report.question(QuestionId::Gross)?;
        let ncc = report.gross.as_ref().map_or(f64::NAN, |g| g.best_ncc);
        Some((q.settled, ncc))
    };
    let spoke: Vec<(bool, f64)> = std::iter::once(primary)
        .chain(second)
        .filter_map(passes)
        .collect();
    let nccs: Vec<String> = spoke.iter().map(|(_, ncc)| format!("{ncc:.2}")).collect();
    let nccs = nccs.join(" and ");
    if !spoke.is_empty() && spoke.iter().all(|(pass, _)| !pass) {
        let text = format!(
            "the base geometry stays as given and isn't stitched, and the design note on \
             the lens frame starts (the best stage-G NCC {nccs}, under {GROSS_NCC})"
        );
        said.redirected(QuestionId::Gross, text);
        return Entry {
            version: VERSION,
            geometry: primary.base.clone(),
            stitchable: false,
            fired: said.fired,
        };
    }
    let swapped = passes(primary).is_some_and(|(pass, _)| !pass);
    let (first, other) = match second {
        Some(second) if swapped => (second, Some(primary)),
        _ => (primary, second),
    };
    if spoke.iter().all(|(pass, _)| *pass) {
        if !spoke.is_empty() {
            let text = format!("held (the best stage-G NCC {nccs}, at least {GROSS_NCC})");
            said.settled(QuestionId::Gross, text);
        }
    } else {
        let text = format!(
            "held on one clip of two, which the rules read (the best stage-G NCC {nccs}, \
             against {GROSS_NCC})"
        );
        said.open(QuestionId::Gross, text);
    }

    // The fit's own outcome: a member of the class stage J names, or
    // the fitted extrinsics under the best class's readings.
    let mut geo = primary.base.clone();
    let named = first
        .judge
        .as_ref()
        .and_then(|judged| judged.class)
        .and_then(|class| first.classes.get(class));
    // Condition 4 on a class: the second scene's best class shares a
    // member with this one's. A wall's class is a gross one, wider than
    // an open take's fine one, so the entry takes its member from those
    // the two scenes agree on, and from the class's own where they
    // agree on none: the base's own, or the simplest (`pick`).
    let theirs =
        other.and_then(
            |other| match other.question(QuestionId::Q6).and_then(|q| q.best) {
                Some(Answer::Class(class)) => other.classes.get(class),
                _ => None,
            },
        );
    let agreed = |member: &&Geometry| {
        theirs.is_some_and(|class| {
            class.members.iter().any(|other| {
                (other.binding, other.extrinsics, other.turn)
                    == (member.binding, member.extrinsics, member.turn)
            })
        })
    };
    let (member, among) = match named {
        Some(class) => {
            let shared = class.members.iter().filter(agreed);
            match pick(shared.clone(), &primary.base) {
                Some(member) => (Some(member.clone()), Some(shared.count())),
                None => (pick(class.members.iter(), &primary.base).cloned(), None),
            }
        }
        None => (None, None),
    };
    let mut taken = None;
    if let Some(member) = &member {
        take(&mut geo, member);
        taken = Some(member.upright);
    } else if let Some(judged) = &first.judge {
        // The rotation was fitted from a group's rig, between that
        // group's blocks, and read under the quarter turn that holds the
        // nadir below the rig the fitted extrinsics build, which keeps
        // none of a member's stored angles: the best class's first
        // member may be of the other binding, and its quarter turn was
        // given it for its own rig.
        if let Some(under) = &judged.fitted_under {
            take(&mut geo, under);
            taken = Some(under.upright);
        }
        geo.extrinsics = judged.extrinsics;
    }

    let mut ruling = Ruling {
        first,
        other,
        base: &primary.base,
        rules,
        usable: None,
        from: member.as_ref().and(named),
        among,
        member,
        taken,
        geo,
        said,
    };
    ruling.usable();
    ruling.screen_side();
    ruling.binding();
    ruling.rebound();
    ruling.scale();
    ruling.generation();
    ruling.reading();
    ruling.class();
    ruling.translation();
    ruling.floor();
    ruling.upright();
    let Ruling {
        mut geo, mut said, ..
    } = ruling;

    let place = |id: QuestionId| QuestionId::ALL.iter().position(|other| *other == id);
    said.fired.sort_by_key(|fired| place(fired.question));
    if said.fired.is_empty() {
        // No rule spoke: the base as given.
        return Entry {
            version: VERSION,
            geometry: geo,
            stitchable: true,
            fired: said.fired,
        };
    }
    let fitted = matches!(geo.canvas, CanvasMap::Fitted { .. })
        || matches!(geo.extrinsics, Extrinsics::Fitted { .. });
    let class_settled = said
        .fired
        .iter()
        .any(|fired| fired.question == QuestionId::Q6 && fired.outcome == Outcome::Settled);
    geo.status = if fitted {
        Status::Fitted
    } else if first.judge.is_none() {
        geo.status
    } else if !rules.provisional && class_settled && !said.held_back {
        Status::Settled
    } else {
        Status::Provisional
    };
    // Each rule's answer, without its numbers.
    let answers: Vec<String> = said
        .fired
        .iter()
        .map(|fired| {
            let answer = fired.text.split(" (").next().unwrap_or_default();
            format!("{} {answer}", label(fired.question))
        })
        .collect();
    let provisional = if rules.provisional {
        ", provisional on stand-in clips"
    } else {
        ""
    };
    geo.evidence = format!(
        "8.6's rules{provisional}: {}. {}",
        answers.join("; "),
        rules.evidence
    );
    Entry {
        version: VERSION,
        geometry: geo,
        stitchable: true,
        fired: said.fired,
    }
}

/// The q, in m⁻¹, above which the farthest sector makes a scale
/// suspect: about 1, so that nothing the seam sees would be as far as a
/// metre off (amendment 7's F017).
pub const SUSPECT_FAR_Q_PER_M: f64 = 1.0;

/// Why the sectors' q make a scale suspect ([`suspect_scale`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Suspect {
    /// The farthest sector's q is above [`SUSPECT_FAR_Q_PER_M`]: the
    /// sector, and its q in m⁻¹.
    NothingFar { sector: usize, q_per_m: f64 },
    /// A sector's q is below 0, which no depth gives: the sector with
    /// the least, and its q in m⁻¹.
    Behind { sector: usize, q_per_m: f64 },
}

/// Whether the sectors' q under one canvas map make its scale suspect
/// (amendment 7's F017): a q below 0, or a farthest sector whose q is
/// above [`SUSPECT_FAR_Q_PER_M`]. `None` where neither holds, which
/// says the q are physical and not that the scale is the camera's.
///
/// `sectors_q` is one row of [`super::Fine::depths_by_canvas`], a q in
/// m⁻¹ for each 15° sector and NaN for a sector with no bin, which is
/// left out. The two canvas maps that differ in scale move every q by
/// about 1.2 m⁻¹ on the X5, so a room with something 3 m off reads as
/// nothing past 0.7 m under one wrong map and as behind infinity under
/// the other. The rows hold the rotation where the entry has it: a
/// tilt the entry is wrong by, which a wall can't show, adds a cos φ to
/// the q, and the rule reads that as depth.
pub fn suspect_scale(sectors_q: &[f64]) -> Option<Suspect> {
    let (sector, q_per_m) = sectors_q
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, q)| !q.is_nan())
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    if q_per_m < 0.0 {
        Some(Suspect::Behind { sector, q_per_m })
    } else if q_per_m > SUSPECT_FAR_Q_PER_M {
        Some(Suspect::NothingFar { sector, q_per_m })
    } else {
        None
    }
}
