//! Face performances: recordings of a face, made by Bruin Studio, played on an
//! entity's morph targets and optionally its head.
//!
//! A capture holds how strongly each ARKit blend shape showed over time, and
//! where the head was. [`Scene::animate_faces`] gives every target of that name
//! on a performing entity and its descendants the matching weight. A part such
//! as a neck can turn with the head, on top of whatever animates it: like IK,
//! that is undone by [`Scene::restore_faces`] before the next step, so it never
//! accumulates.
//!
//! Capture files are untrusted input: every failure must be an `Err`, never a
//! panic.

use crate::geometry::Aabb;
use crate::model::check_uri;
use crate::scene::{Scene, SceneError};
use glam::{Mat3, Quat, Vec3};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::rc::Rc;

pub const FORMAT: &str = "bruin-face-capture";
pub const VERSION: u32 = 1;
/// Upper bounds, so that a corrupt or hostile file cannot exhaust memory. An
/// hour at 60 frames a second fits.
const MAX_BYTES: usize = 128 * 1024 * 1024;
const MAX_FRAMES: usize = 216_000;
const MAX_SHAPES: usize = 256;

/// Shapes the tracker rarely reports at full strength even when the face makes
/// them fully, and what they are multiplied by to make up for it.
const BOOST: [(&str, f32); 2] = [("eyeBlinkLeft", 1.35), ("eyeBlinkRight", 1.35)];

/// A model's blink may need a second shape to curve the lid round the eyeball,
/// named after the first with this ending and worn at `4w(1-w)`.
const CORRECTIVE: &str = "_half";

#[derive(Debug)]
pub struct FaceError(String);

impl fmt::Display for FaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid face capture: {}", self.0)
    }
}

impl std::error::Error for FaceError {}

fn invalid<T>(message: impl Into<String>) -> Result<T, FaceError> {
    Err(FaceError(message.into()))
}

// ----- captures ---------------------------------------------------------------

#[derive(Deserialize)]
struct Header {
    format: Option<serde_json::Value>,
    version: Option<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    #[serde(default)]
    source: String,
    shapes: Vec<String>,
    neutral: Option<Vec<f32>>,
    neutral_head: Option<Vec<f32>>,
    frames: Vec<Frame>,
    audio: Option<FaceAudio>,
}

/// The sound recorded with a face. The host plays it, in time with the face.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct FaceAudio {
    /// A sound file, relative to the capture file, or a `data:` URI.
    pub file: String,
    /// When the sound starts, in seconds from the capture's start. Below 0 if
    /// it was already running.
    pub offset: f32,
}

/// One moment of a face.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Frame {
    /// Seconds from the start.
    #[serde(default)]
    pub t: f32,
    /// Each shape's strength from 0 to 1, in the order of the capture's shapes.
    pub weights: Vec<f32>,
    /// The tracker's 4 by 4 head matrix, column by column, if it gave one.
    #[serde(default)]
    pub head: Option<Vec<f32>>,
}

/// How tracked shapes become a model's weights.
#[derive(Clone, Copy, Debug)]
pub struct FaceSettings {
    /// The model moves like a reflection: its left follows the performer's
    /// right. Without it the model does what the performer did.
    pub mirror: bool,
    /// Strengthens every shape; 1 leaves them as measured.
    pub gain: f32,
}

impl Default for FaceSettings {
    fn default() -> Self {
        Self {
            mirror: false,
            gain: 1.0,
        }
    }
}

/// A recorded face, or one moment of a live one.
#[derive(Debug)]
pub struct FaceCapture {
    shapes: Vec<String>,
    /// Where each shape is in `shapes`.
    index: HashMap<String, usize>,
    /// The relaxed face, which strengths are measured from.
    neutral: Vec<f32>,
    calibrated: bool,
    /// The head's turn while relaxed.
    rest_head: Option<Quat>,
    times: Vec<f32>,
    /// A weight for each shape of each frame.
    weights: Vec<f32>,
    heads: Vec<Option<Quat>>,
    source: String,
    audio: Option<FaceAudio>,
}

/// The rotation in a tracker's head matrix. `None` if it has none to speak of.
fn rotation(matrix: &[f32]) -> Result<Option<Quat>, FaceError> {
    if matrix.len() != 16 || !matrix.iter().all(|v| v.is_finite()) {
        return invalid("a head matrix must be 16 finite numbers");
    }
    let column = |c: usize| Vec3::from_slice(&matrix[c * 4..c * 4 + 3]).try_normalize();
    let (Some(x), Some(y), Some(z)) = (column(0), column(1), column(2)) else {
        return Ok(None);
    };
    let turn = Mat3::from_cols(x, y, z);
    // A flat or mirrored matrix is not a rotation.
    if turn.determinant() < 0.5 {
        return Ok(None);
    }
    Ok(Some(Quat::from_mat3(&turn).normalize()))
}

/// The shape on the other side of the face.
fn other_side(name: &str) -> String {
    if let Some(base) = name.strip_suffix("Left") {
        format!("{base}Right")
    } else if let Some(base) = name.strip_suffix("Right") {
        format!("{base}Left")
    } else {
        name.to_string()
    }
}

/// A strength measured from the relaxed face: 0 there, still 1 at full.
fn calibrate(weight: f32, neutral: f32, gain: f32) -> f32 {
    let span = (1.0 - neutral).max(1e-3);
    ((weight - neutral) / span * gain).clamp(0.0, 1.0)
}

impl FaceCapture {
    /// Builds a capture, checking that its parts fit together. `neutral` and
    /// `neutral_head` are the relaxed face, if it was measured.
    pub fn new(
        shapes: Vec<String>,
        neutral: Option<Vec<f32>>,
        neutral_head: Option<&[f32]>,
        frames: Vec<Frame>,
        source: String,
    ) -> Result<Self, FaceError> {
        let count = shapes.len();
        if count > MAX_SHAPES {
            return invalid(format!("it has more than {MAX_SHAPES} shapes"));
        }
        if frames.is_empty() {
            return invalid("it has no frames");
        }
        if frames.len() > MAX_FRAMES {
            return invalid(format!("it has more than {MAX_FRAMES} frames"));
        }
        let mut index = HashMap::with_capacity(count);
        for (i, name) in shapes.iter().enumerate() {
            if index.insert(name.clone(), i).is_some() {
                return invalid(format!("the shape \"{name}\" is listed twice"));
            }
        }
        let calibrated = neutral.is_some();
        let neutral = neutral.unwrap_or_else(|| vec![0.0; count]);
        if neutral.len() != count || !neutral.iter().all(|v| v.is_finite()) {
            return invalid("neutral must have a finite number for each shape");
        }
        let mut times = Vec::with_capacity(frames.len());
        let mut weights = Vec::with_capacity(frames.len() * count);
        let mut heads = Vec::with_capacity(frames.len());
        for (i, frame) in frames.into_iter().enumerate() {
            let before = times.last().copied().unwrap_or(0.0);
            if !(frame.t.is_finite() && frame.t >= before) {
                return invalid(format!("frames[{i}].t must not go back in time"));
            }
            if frame.weights.len() != count || !frame.weights.iter().all(|v| v.is_finite()) {
                return invalid(format!(
                    "frames[{i}].weights must have a finite number for each shape"
                ));
            }
            times.push(frame.t);
            weights.extend(frame.weights);
            heads.push(match frame.head {
                Some(matrix) => rotation(&matrix)?,
                None => None,
            });
        }
        let rest_head = match neutral_head {
            Some(matrix) => rotation(matrix)?,
            None => heads[0],
        };
        Ok(Self {
            shapes,
            index,
            neutral,
            calibrated,
            rest_head,
            times,
            weights,
            heads,
            source,
            audio: None,
        })
    }

    /// Reads a `face-*.json` capture file.
    pub fn parse(file: &[u8]) -> Result<Self, FaceError> {
        if file.len() > MAX_BYTES {
            return invalid("the file is too large");
        }
        let header: Header = serde_json::from_slice(file)
            .map_err(|e| FaceError(format!("not a capture file ({e})")))?;
        if header.format.as_ref().and_then(|v| v.as_str()) != Some(FORMAT) {
            return invalid(format!("format must be \"{FORMAT}\""));
        }
        if header.version.as_ref().and_then(|v| v.as_u64()) != Some(u64::from(VERSION)) {
            return invalid(format!("only version {VERSION} is supported"));
        }
        let document: Document =
            serde_json::from_slice(file).map_err(|e| FaceError(e.to_string()))?;
        if let Some(audio) = &document.audio {
            if !(audio.offset.is_finite() && audio.offset.abs() <= 3600.0) {
                return invalid("audio.offset must be within an hour of the start");
            }
            if audio.file.is_empty() {
                return invalid("audio.file is empty");
            }
            check_uri(&audio.file).map_err(|e| FaceError(format!("audio.file: {e}")))?;
        }
        let mut capture = Self::new(
            document.shapes,
            document.neutral,
            document.neutral_head.as_deref(),
            document.frames,
            document.source,
        )?;
        capture.audio = document.audio;
        Ok(capture)
    }

    /// The sound that goes with the face, if any was recorded.
    pub fn audio(&self) -> Option<&FaceAudio> {
        self.audio.as_ref()
    }

    /// Seconds from the start to the last frame.
    pub fn duration(&self) -> f32 {
        self.times.last().copied().unwrap_or(0.0)
    }

    pub fn shapes(&self) -> &[String] {
        &self.shapes
    }

    pub fn frames(&self) -> usize {
        self.times.len()
    }

    /// Whether the relaxed face was measured.
    pub fn calibrated(&self) -> bool {
        self.calibrated
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// The frames either side of `time`, and how far it is from one to the other.
    fn around(&self, time: f32) -> (usize, usize, f32) {
        let after = self.times.partition_point(|&t| t <= time);
        if after == 0 {
            return (0, 0, 0.0);
        }
        let before = after - 1;
        match self.times.get(after) {
            Some(&next) if time > self.times[before] => {
                let share = (time - self.times[before]) / (next - self.times[before]);
                (before, after, share.clamp(0.0, 1.0))
            }
            _ => (before, before, 0.0),
        }
    }

    /// The weight a model's target should have at `time`: the shape of that
    /// name, or the corrective of one. `None` if neither was tracked.
    pub fn weight(&self, time: f32, target: &str, settings: FaceSettings) -> Option<f32> {
        let base = target.strip_suffix(CORRECTIVE);
        let wanted = base.unwrap_or(target);
        let mirrored;
        let name = if settings.mirror {
            mirrored = other_side(wanted);
            mirrored.as_str()
        } else {
            wanted
        };
        let shape = *self.index.get(name)?;
        let (before, after, share) = self.around(time);
        let at = |frame: usize| self.weights[frame * self.shapes.len() + shape];
        let tracked = at(before) + (at(after) - at(before)) * share;
        let boost = BOOST.iter().find(|(n, _)| *n == name).map_or(1.0, |b| b.1);
        let weight = calibrate(tracked, self.neutral[shape], settings.gain * boost);
        Some(match base {
            Some(_) => 4.0 * weight * (1.0 - weight),
            None => weight,
        })
    }

    /// How far the head has turned from its relaxed pose at `time`, for a model
    /// facing +Z: x to its left, y up, z out of the face. No turn where the
    /// tracker saw no head.
    pub fn head_turn(&self, time: f32, mirror: bool) -> Quat {
        let (before, after, share) = self.around(time);
        let head = match (self.heads[before], self.heads[after]) {
            (Some(a), Some(b)) => a.slerp(b, share),
            (a, b) => match a.or(b) {
                Some(head) => head,
                None => return Quat::IDENTITY,
            },
        };
        let Some(rest) = self.rest_head else {
            return Quat::IDENTITY;
        };
        let turn = (head * rest.inverse()).normalize();
        // Reflected across the middle of the face, turns about up and ahead
        // reverse.
        if mirror {
            Quat::from_xyzw(turn.x, -turn.y, -turn.z, turn.w)
        } else {
            turn
        }
    }
}

// ----- performing -------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct FaceOptions {
    pub looping: bool,
    /// 1 is as recorded.
    pub speed: f32,
    /// Seconds taken to ease into the performance, and out of it at its end.
    pub fade: f32,
    pub mirror: bool,
    pub gain: f32,
    /// A part that turns as the performer's head did, such as a neck bone or the
    /// whole head model.
    pub turn: Option<u32>,
    /// The point it turns about, in its own space. By default its origin, or if
    /// it is the performing entity itself, where a neck would be.
    pub pivot: Option<Vec3>,
}

impl Default for FaceOptions {
    fn default() -> Self {
        Self {
            looping: true,
            speed: 1.0,
            fade: 0.15,
            mirror: false,
            gain: 1.0,
            turn: None,
            pivot: None,
        }
    }
}

/// A target's weight before a performance touched it.
#[derive(Clone, Copy, Debug)]
struct Slot {
    /// What it was when the performance began, which it eases from.
    from: f32,
    /// What it returns to afterwards.
    rest: f32,
}

#[derive(Debug)]
pub struct Performance {
    /// The entity whose shapes are worn, with its descendants'.
    pub entity: u32,
    capture: Rc<FaceCapture>,
    /// A live face, held until replaced.
    held: bool,
    /// Seconds into the capture.
    pub time: f32,
    pub speed: f32,
    pub looping: bool,
    pub paused: bool,
    pub settings: FaceSettings,
    turn: Option<(u32, Vec3)>,
    fade: f32,
    /// How far it has eased in, 0 to 1.
    entered: f32,
    /// How much of it is left while easing out, 1 to 0.
    remaining: f32,
    /// Seconds to ease out over, once it is ending.
    leaving: Option<f32>,
    finished: bool,
    slots: BTreeMap<(u32, usize), Slot>,
    /// The head's turn as last worn, and as it was when this began.
    turned: Quat,
    turned_from: Quat,
}

impl Performance {
    /// Seconds in the capture being performed.
    pub fn duration(&self) -> f32 {
        self.capture.duration()
    }
}

/// A transform a performance replaced.
pub(crate) struct HeadOverride {
    entity: u32,
    original: (Vec3, Quat),
    worn: (Vec3, Quat),
}

fn lerp(a: f32, b: f32, share: f32) -> f32 {
    a + (b - a) * share
}

fn check(options: &FaceOptions) -> Result<(), SceneError> {
    let finite = options.speed.is_finite()
        && options.fade.is_finite()
        && options.gain.is_finite()
        && options.pivot.is_none_or(Vec3::is_finite);
    if finite && options.fade >= 0.0 && options.gain >= 0.0 {
        Ok(())
    } else {
        Err(SceneError::BadShape(
            "a face's speed must be finite, and its fade and gain 0 or more",
        ))
    }
}

impl Scene {
    pub fn add_face_capture(&mut self, capture: FaceCapture) -> u32 {
        self.captures.insert(Rc::new(capture))
    }

    pub fn face_capture(&self, id: u32) -> Result<&FaceCapture, SceneError> {
        self.captures
            .get(id)
            .map(Rc::as_ref)
            .ok_or(SceneError::NoSuchCapture(id))
    }

    /// Frees a capture. Performances of it carry on to their ends.
    pub fn remove_face_capture(&mut self, id: u32) -> Result<(), SceneError> {
        self.captures
            .remove(id)
            .map(drop)
            .ok_or(SceneError::NoSuchCapture(id))
    }

    /// The performance an entity is giving.
    pub fn face_of(&self, entity: u32) -> Option<u32> {
        self.performances
            .iter()
            .find(|(_, p)| p.entity == entity)
            .map(|(id, _)| id)
    }

    /// Performs a capture on an entity and its descendants, easing from whatever
    /// its face is doing now. It replaces any performance the entity was giving.
    pub fn play_face(
        &mut self,
        entity: u32,
        capture: u32,
        options: FaceOptions,
    ) -> Result<u32, SceneError> {
        let capture = self
            .captures
            .get(capture)
            .cloned()
            .ok_or(SceneError::NoSuchCapture(capture))?;
        self.begin(entity, capture, false, options)
    }

    /// Wears one moment of a live face, until another replaces it. The options'
    /// looping, speed and fade do not apply.
    pub fn pose_face(
        &mut self,
        entity: u32,
        face: FaceCapture,
        options: FaceOptions,
    ) -> Result<u32, SceneError> {
        let options = FaceOptions {
            looping: false,
            speed: 0.0,
            ..options
        };
        let live = self
            .face_of(entity)
            .filter(|&id| self.performances.get(id).is_some_and(|p| p.held));
        let Some(id) = live else {
            return self.begin(entity, Rc::new(face), true, options);
        };
        // The same live face moves on, so that its object stays valid.
        check(&options)?;
        let turn = self.resolve_turn(entity, options.turn, options.pivot)?;
        let performance = self.face_mut(id)?;
        performance.capture = Rc::new(face);
        performance.settings = FaceSettings {
            mirror: options.mirror,
            gain: options.gain,
        };
        performance.turn = turn;
        performance.fade = options.fade;
        performance.entered = 1.0;
        performance.remaining = 1.0;
        performance.leaving = None;
        self.wear(id);
        Ok(id)
    }

    fn begin(
        &mut self,
        entity: u32,
        capture: Rc<FaceCapture>,
        held: bool,
        options: FaceOptions,
    ) -> Result<u32, SceneError> {
        check(&options)?;
        let turn = self.resolve_turn(entity, options.turn, options.pivot)?;
        if turn.is_none() && self.morph_names(entity)?.is_empty() {
            return Err(SceneError::NoShapes(entity));
        }
        let mut slots = BTreeMap::new();
        let mut turned_from = Quat::IDENTITY;
        if let Some(old) = self
            .face_of(entity)
            .and_then(|id| self.performances.remove(id))
        {
            slots = old.slots;
            for (&(at, index), slot) in &mut slots {
                if let Some(&now) = self.entities.get(at).and_then(|e| e.morph.get(index)) {
                    slot.from = now;
                }
            }
            if old.turn.map(|t| t.0) == turn.map(|t| t.0) {
                turned_from = old.turned;
            }
        }
        let backward = options.speed < 0.0;
        let id = self.performances.insert(Performance {
            entity,
            time: if backward { capture.duration() } else { 0.0 },
            capture,
            held,
            speed: options.speed,
            looping: options.looping,
            paused: false,
            settings: FaceSettings {
                mirror: options.mirror,
                gain: options.gain,
            },
            turn,
            fade: options.fade,
            entered: if held || options.fade == 0.0 {
                1.0
            } else {
                0.0
            },
            remaining: 1.0,
            leaving: None,
            finished: false,
            slots,
            turned: turned_from,
            turned_from,
        });
        self.wear(id);
        Ok(id)
    }

    pub fn face(&self, id: u32) -> Result<&Performance, SceneError> {
        self.performances
            .get(id)
            .ok_or(SceneError::NoSuchPerformance(id))
    }

    pub fn face_mut(&mut self, id: u32) -> Result<&mut Performance, SceneError> {
        self.performances
            .get_mut(id)
            .ok_or(SceneError::NoSuchPerformance(id))
    }

    /// 1 is as recorded; below 0 plays backward.
    pub fn set_face_speed(&mut self, id: u32, speed: f32) -> Result<(), SceneError> {
        if !speed.is_finite() {
            return Err(SceneError::BadShape("a speed must be finite"));
        }
        self.face_mut(id)?.speed = speed;
        Ok(())
    }

    /// Strengthens every shape; 1 leaves them as measured.
    pub fn set_face_gain(&mut self, id: u32, gain: f32) -> Result<(), SceneError> {
        if !(gain.is_finite() && gain >= 0.0) {
            return Err(SceneError::BadShape("a gain must be 0 or more"));
        }
        self.face_mut(id)?.settings.gain = gain;
        Ok(())
    }

    /// Moves to a time in the capture.
    pub fn seek_face(&mut self, id: u32, time: f32) -> Result<(), SceneError> {
        if !time.is_finite() {
            return Err(SceneError::BadShape("a time must be finite"));
        }
        let performance = self.face_mut(id)?;
        let duration = performance.capture.duration();
        performance.time = time.clamp(0.0, duration);
        if std::mem::take(&mut performance.finished) {
            // It had begun to leave because it was over, which it no longer is.
            performance.leaving = None;
            performance.remaining = 1.0;
        }
        self.wear(id);
        Ok(())
    }

    /// Chooses the part that turns with the performer's head, if any.
    pub fn set_face_turn(
        &mut self,
        id: u32,
        turn: Option<u32>,
        pivot: Option<Vec3>,
    ) -> Result<(), SceneError> {
        let entity = self.face(id)?.entity;
        let turn = self.resolve_turn(entity, turn, pivot)?;
        self.face_mut(id)?.turn = turn;
        Ok(())
    }

    /// Ends a performance, easing the face back to how it was over `fade`
    /// seconds.
    pub fn stop_face(&mut self, id: u32, fade: f32) -> Result<(), SceneError> {
        let performance = self.face_mut(id)?;
        if fade.is_finite() && fade > 0.0 {
            performance.leaving = Some(fade);
        } else {
            self.dismiss(id);
        }
        Ok(())
    }

    /// Removes a performance, leaving its targets as it found them.
    fn dismiss(&mut self, id: u32) {
        let Some(performance) = self.performances.remove(id) else {
            return;
        };
        for ((at, index), slot) in performance.slots {
            if let Some(weight) = self
                .entities
                .get_mut(at)
                .and_then(|e| e.morph.get_mut(index))
            {
                *weight = slot.rest;
            }
        }
    }

    fn resolve_turn(
        &self,
        performer: u32,
        turn: Option<u32>,
        pivot: Option<Vec3>,
    ) -> Result<Option<(u32, Vec3)>, SceneError> {
        self.entity(performer)?;
        let Some(part) = turn else { return Ok(None) };
        self.entity(part)?;
        let pivot = match pivot {
            Some(pivot) if pivot.is_finite() => pivot,
            Some(_) => return Err(SceneError::BadShape("a pivot must be finite")),
            None if part == performer => self.neck(part)?,
            None => Vec3::ZERO,
        };
        Ok(Some((part, pivot)))
    }

    /// Behind the middle of what an entity draws, in its own space: where the
    /// head of a model would turn on its neck.
    fn neck(&self, id: u32) -> Result<Vec3, SceneError> {
        let world = self.world_matrix(id)?;
        if world.determinant().abs() < 1e-12 {
            return Ok(Vec3::ZERO);
        }
        let inverse = world.inverse();
        let mut bounds: Option<Aabb> = None;
        for at in self.subtree(id)? {
            let Some(mesh) = self.entity(at)?.mesh.and_then(|m| self.meshes.get(m)) else {
                continue;
            };
            let placed = mesh.bounds.transformed(inverse * self.world_matrix(at)?);
            bounds = Some(bounds.map_or(placed, |b| b.union(placed)));
        }
        Ok(bounds.map_or(Vec3::ZERO, |b| {
            let (center, half) = (b.center(), b.half_extents());
            Vec3::new(center.x, center.y - half.y * 0.4, center.z - half.z)
        }))
    }

    /// Gives a performance's targets their weights for where it is now.
    fn wear(&mut self, id: u32) {
        let Some(performance) = self.performances.get(id) else {
            return;
        };
        let Ok(parts) = self.subtree(performance.entity) else {
            return;
        };
        let mut driven = BTreeMap::new();
        for at in parts {
            let Some(entity) = self.entities.get(at) else {
                continue;
            };
            let Some(mesh) = entity.mesh.and_then(|m| self.meshes.get(m)) else {
                continue;
            };
            for (index, target) in mesh.morphs.iter().enumerate() {
                let found = performance.capture.weight(
                    performance.time,
                    &target.name,
                    performance.settings,
                );
                if let (Some(weight), Some(&now)) = (found, entity.morph.get(index)) {
                    driven.insert((at, index), (weight, now));
                }
            }
        }
        let Some(performance) = self.performances.get_mut(id) else {
            return;
        };
        for (&key, &(_, now)) in &driven {
            performance.slots.entry(key).or_insert(Slot {
                from: now,
                rest: now,
            });
        }
        let (entered, remaining) = (performance.entered, performance.remaining);
        for (&(at, index), slot) in &performance.slots {
            // A target an earlier performance drove, but not this one, eases
            // back to rest.
            let wanted = driven.get(&(at, index)).map_or(slot.rest, |d| d.0);
            let weight = lerp(slot.rest, lerp(slot.from, wanted, entered), remaining);
            if let Some(slot) = self
                .entities
                .get_mut(at)
                .and_then(|e| e.morph.get_mut(index))
            {
                *slot = weight;
            }
        }
    }

    /// Turns the part a performance moves, on top of its present pose.
    fn turn_head(&mut self, id: u32) {
        let Some(performance) = self.performances.get(id) else {
            return;
        };
        let Some((part, pivot)) = performance.turn else {
            return;
        };
        let wanted = performance
            .capture
            .head_turn(performance.time, performance.settings.mirror);
        let turn = Quat::IDENTITY.slerp(
            performance.turned_from.slerp(wanted, performance.entered),
            performance.remaining,
        );
        let Some(entity) = self.entities.get(part) else {
            return;
        };
        let transform = entity.transform;
        // The turn is about the model's own axes, whichever way the bone's lie.
        let above = self.world_rotation(entity.parent());
        let own = (above * transform.rotation).normalize();
        let model = match self.model_root_of(part) {
            Some(root) => self.world_rotation(Some(root)),
            None => own,
        };
        let turned = model * turn * model.inverse() * own;
        let rotation = (above.inverse() * turned).normalize();
        let arm = transform.scale * pivot;
        let position = transform.position + transform.rotation * arm - rotation * arm;
        if let Some(entity) = self.entities.get_mut(part) {
            entity.transform.position = position;
            entity.transform.rotation = rotation;
            self.face_overrides.push(HeadOverride {
                entity: part,
                original: (transform.position, transform.rotation),
                worn: (position, rotation),
            });
        }
        if let Some(performance) = self.performances.get_mut(id) {
            performance.turned = turn;
        }
    }

    /// The rotation of an entity in the world, ignoring scale.
    fn world_rotation(&self, mut next: Option<u32>) -> Quat {
        let mut rotation = Quat::IDENTITY;
        while let Some(entity) = next.and_then(|id| self.entities.get(id)) {
            rotation = entity.transform.rotation * rotation;
            next = entity.parent();
        }
        rotation.normalize()
    }

    /// Puts back the transforms performances replaced, except any the game has
    /// changed since.
    pub fn restore_faces(&mut self) {
        for o in std::mem::take(&mut self.face_overrides).into_iter().rev() {
            if let Some(entity) = self.entities.get_mut(o.entity) {
                if entity.transform.position == o.worn.0 {
                    entity.transform.position = o.original.0;
                }
                if entity.transform.rotation == o.worn.1 {
                    entity.transform.rotation = o.original.1;
                }
            }
        }
    }

    /// Advances every performance and wears it. Returns those that reached the
    /// end of a capture that does not loop.
    pub fn animate_faces(&mut self, dt: f32) -> Vec<u32> {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let mut finished = Vec::new();
        for id in self.performances.handles() {
            let Some(p) = self.performances.get_mut(id) else {
                continue;
            };
            // A paused performance can still be stopped.
            if let Some(over) = p.leaving {
                p.remaining = (p.remaining - dt / over).max(0.0);
            }
            let dt = if p.paused { 0.0 } else { dt };
            if p.fade > 0.0 {
                p.entered = (p.entered + dt / p.fade).min(1.0);
            }
            if !p.held {
                let duration = p.capture.duration();
                let time = p.time + dt * p.speed;
                if p.looping && duration > 0.0 {
                    p.time = if (0.0..=duration).contains(&time) {
                        time
                    } else {
                        time.rem_euclid(duration)
                    };
                } else {
                    p.time = time.clamp(0.0, duration);
                    let ended = if p.speed < 0.0 {
                        time <= 0.0
                    } else {
                        time >= duration
                    };
                    if !p.looping && !p.finished && ended && dt > 0.0 {
                        p.finished = true;
                        if p.leaving.is_none() {
                            // The last frame is worn now, and eased out of from
                            // the next step on.
                            p.leaving = Some(p.fade.max(f32::MIN_POSITIVE));
                            finished.push(id);
                        }
                    }
                }
            }
            if p.remaining <= 0.0 {
                self.dismiss(id);
            } else {
                self.wear(id);
                self.turn_head(id);
            }
        }
        finished
    }
}

#[cfg(test)]
mod tests;
