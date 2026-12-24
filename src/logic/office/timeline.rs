//! What happens on a page: which layers there are, what each step does to
//! them, and that as CSS.
//!
//! A page is a stack of layers, each as large as the slide. What moves is a
//! layer of its own; everything that never moves is drawn into as few as the
//! order from back to front allows. A layer therefore never has to be drawn
//! again: an effect only shows, hides, moves, turns, scales or cuts it, all of
//! which CSS does by itself — in the window, and in any browser that is given
//! the markup.
//!
//! The effects are not translated by their names ("Fly In"), of which there
//! are hundreds, but by what the file says they do. Several of them may be at
//! work on a layer at once, on the same property, one after the other. So the
//! state of a layer is worked out for the moments at which something changes,
//! and becomes *one* `@keyframes` rule. What a step leaves behind is the state
//! the next one starts from.

use super::expression::{Variables, evaluate};

/// A place on the slide, as shares of its width and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    pub const WHOLE: Area = Area {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };

    fn centre(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// The smallest area around both.
    pub fn around(&self, other: &Area) -> Area {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Area {
            x,
            y,
            width: (self.x + self.width).max(other.x + other.width) - x,
            height: (self.y + self.height).max(other.y + other.height) - y,
        }
    }
}

/// One picture in the stack.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// Which slide of the layered package draws it — see
    /// [`Deck::layered`](super::Deck::layered).
    pub index: usize,
    /// Where on the slide the thing in it is.
    pub area: Area,
    /// Whether it is there before anything has happened.
    pub shown: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    X,
    Y,
    Width,
    Height,
    Rotation,
    Opacity,
}

/// A value at a moment of an effect, from 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub at: f64,
    pub value: String,
    /// Applied to the value on the way to the next key.
    pub formula: Option<String>,
}

/// From which side something is uncovered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// How something appears or disappears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reveal {
    Fade,
    Wipe(Side),
    /// From the middle outwards, in both directions.
    Box,
    /// From the middle to the left and the right.
    SplitVertical,
    /// From the middle up and down.
    SplitHorizontal,
    Circle,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Show(bool),
    Reveal {
        reveal: Reveal,
        /// Taking it away rather than bringing it in.
        out: bool,
    },
    Property {
        property: Property,
        keys: Vec<Key>,
    },
    /// Along a path, in shares of the slide from where the shape stands.
    Move(Vec<(f64, f64)>),
    Scale {
        from: (f64, f64),
        to: (f64, f64),
    },
    /// By so many degrees.
    Turn(f64),
}

/// One thing that is done to one layer. Times in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub layer: usize,
    pub start: f64,
    pub duration: f64,
    pub repeat: f64,
    pub and_back: bool,
    /// The share of the duration spent speeding up, and slowing down.
    pub accelerate: f64,
    pub decelerate: f64,
    /// Whether it stays as it is at the end.
    pub hold: bool,
    pub action: Action,
}

impl Effect {
    fn total(&self) -> f64 {
        self.duration * self.repeat * if self.and_back { 2.0 } else { 1.0 }
    }

    fn end(&self) -> f64 {
        self.start + self.total()
    }

    /// How far it is at `time`, from 0 to 1; `None` when it has not begun, or
    /// is over and has left nothing behind.
    fn progress(&self, time: f64) -> Option<f64> {
        if time < self.start {
            return None;
        }
        let total = self.total();
        let elapsed = time - self.start;
        if total <= 0.0 || elapsed >= total {
            // Showing and hiding is a switch, not something that wears off.
            let stays = self.hold || matches!(self.action, Action::Show(_));
            return stays.then_some(if self.and_back { 0.0 } else { 1.0 });
        }
        let cycles = elapsed / self.duration;
        let along = cycles.fract();
        let along = if self.and_back && (cycles.floor() as u64) % 2 == 1 {
            1.0 - along
        } else {
            along
        };
        Some(self.eased(along))
    }

    /// SMIL's `accelerate` and `decelerate`.
    fn eased(&self, along: f64) -> f64 {
        let (up, down) = (self.accelerate, self.decelerate);
        if up <= 0.0 && down <= 0.0 || up + down > 1.0 + 1e-9 {
            return along;
        }
        let rate = 1.0 / (1.0 - up / 2.0 - down / 2.0);
        if along < up {
            rate * along * along / (2.0 * up)
        } else if along > 1.0 - down {
            let left = 1.0 - along;
            1.0 - rate * left * left / (2.0 * down)
        } else {
            rate * (along - up / 2.0)
        }
    }

    /// Whether what it does between two moments is more than a straight line.
    fn is_curved(&self) -> bool {
        self.accelerate > 0.0
            || self.decelerate > 0.0
            || match &self.action {
                Action::Move(points) => points.len() > 2,
                Action::Property { keys, .. } => keys.iter().any(|key| key.formula.is_some()),
                _ => false,
            }
    }
}

/// How much of a layer can be seen.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cut {
    /// Distances from the four edges of the slide: top, right, bottom, left.
    Inset(f64, f64, f64, f64),
    /// A circle around the middle of the shape; its radius as a share of what
    /// `circle()` measures percentages against.
    Circle(f64),
}

/// What a layer looks like at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    shown: bool,
    opacity: f64,
    /// Moved by an animated position, and along a path. Apart, because either
    /// replaces what it said before and not what the other says.
    offset: (f64, f64),
    path: (f64, f64),
    size: (f64, f64),
    scale: (f64, f64),
    rotation: f64,
    cut: Option<Cut>,
}

impl Look {
    fn of(layer: &Layer) -> Look {
        Look {
            shown: layer.shown,
            opacity: 1.0,
            offset: (0.0, 0.0),
            path: (0.0, 0.0),
            size: (1.0, 1.0),
            scale: (1.0, 1.0),
            rotation: 0.0,
            cut: None,
        }
    }

    /// This look at `time` into a step that does `effects`.
    fn at<'a>(self, time: f64, area: &Area, effects: impl Iterator<Item = &'a Effect>) -> Look {
        let mut look = self;
        look.cut = None;
        for effect in effects {
            let Some(progress) = effect.progress(time) else {
                continue;
            };
            look.apply(&effect.action, progress, area);
        }
        look
    }

    fn apply(&mut self, action: &Action, progress: f64, area: &Area) {
        match action {
            Action::Show(shown) => self.shown = *shown,
            Action::Reveal { reveal, out } => {
                let seen = if *out { 1.0 - progress } else { progress };
                if *reveal == Reveal::Fade {
                    self.opacity *= seen;
                } else if seen < 1.0 {
                    self.cut = Some(cut(*reveal, progress, *out, area));
                }
            }
            Action::Property { property, keys } => {
                let (x, y) = area.centre();
                let variables = Variables {
                    x,
                    y,
                    width: area.width,
                    height: area.height,
                    value: 0.0,
                };
                let Some(value) = value_of(keys, progress, variables) else {
                    return;
                };
                let share = |value: f64, whole: f64| {
                    if whole > 1e-6 { value / whole } else { 1.0 }
                };
                match property {
                    Property::X => self.offset.0 = value - x,
                    Property::Y => self.offset.1 = value - y,
                    Property::Width => self.size.0 = share(value, area.width),
                    Property::Height => self.size.1 = share(value, area.height),
                    Property::Rotation => self.rotation = value,
                    Property::Opacity => self.opacity = value.clamp(0.0, 1.0),
                }
            }
            Action::Move(points) => self.path = point_on(points, progress),
            Action::Scale { from, to } => {
                self.scale.0 *= from.0 + (to.0 - from.0) * progress;
                self.scale.1 *= from.1 + (to.1 - from.1) * progress;
            }
            Action::Turn(degrees) => self.rotation += degrees * progress,
        }
    }

    /// The declarations this look needs. `cuts` says whether the look is one
    /// of several of which at least one is cut, and how: a browser only moves
    /// smoothly between two shapes of the same kind.
    fn css(&self, cuts: Option<Cut>) -> String {
        let mut css = String::new();
        if !self.shown {
            css.push_str("visibility: hidden; ");
        } else if cuts.is_some() {
            css.push_str("visibility: visible; ");
        }
        if self.opacity < 1.0 || cuts.is_some() {
            css.push_str(&format!("opacity: {}; ", number(self.opacity)));
        }
        let moved = (self.offset.0 + self.path.0, self.offset.1 + self.path.1);
        if moved != (0.0, 0.0) {
            css.push_str(&format!(
                "translate: {}% {}%; ",
                number(moved.0 * 100.0),
                number(moved.1 * 100.0)
            ));
        }
        if self.rotation != 0.0 {
            css.push_str(&format!("rotate: {}deg; ", number(self.rotation)));
        }
        let scale = (self.size.0 * self.scale.0, self.size.1 * self.scale.1);
        if scale != (1.0, 1.0) {
            css.push_str(&format!("scale: {} {}; ", number(scale.0), number(scale.1)));
        }
        match self.cut.or(match cuts {
            Some(Cut::Inset(..)) => Some(Cut::Inset(0.0, 0.0, 0.0, 0.0)),
            Some(Cut::Circle(_)) => Some(Cut::Circle(2.0)),
            None => None,
        }) {
            Some(Cut::Inset(top, right, bottom, left)) => css.push_str(&format!(
                "clip-path: inset({}% {}% {}% {}%); ",
                number(top * 100.0),
                number(right * 100.0),
                number(bottom * 100.0),
                number(left * 100.0)
            )),
            Some(Cut::Circle(radius)) => {
                css.push_str(&format!("clip-path: circle({}%", number(radius * 100.0)));
                css.push_str(" at var(--office-centre)); ");
            }
            None => {}
        }
        css
    }

    /// The same with every property written out, for a keyframe: one that is
    /// only in some of them would be taken from the element in the others.
    fn keyframe(&self, cuts: Option<Cut>) -> String {
        let moved = (self.offset.0 + self.path.0, self.offset.1 + self.path.1);
        let mut css = format!(
            "visibility: {}; opacity: {}; translate: {}% {}%; rotate: {}deg; scale: {} {};",
            if self.shown { "visible" } else { "hidden" },
            number(self.opacity),
            number(moved.0 * 100.0),
            number(moved.1 * 100.0),
            number(self.rotation),
            number(self.size.0 * self.scale.0),
            number(self.size.1 * self.scale.1),
        );
        if cuts.is_some() {
            let whole = self.css(cuts);
            if let Some(at) = whole.find("clip-path:") {
                css.push(' ');
                css.push_str(whole[at..].trim_end());
            }
        }
        css
    }
}

/// A number as CSS wants it, without a tail nobody can see.
fn number(value: f64) -> String {
    let rounded = (value * 10_000.0).round() / 10_000.0;
    // Not "-0".
    format!("{}", if rounded == 0.0 { 0.0 } else { rounded })
}

fn value_of(keys: &[Key], progress: f64, variables: Variables) -> Option<f64> {
    let first = keys.first()?;
    let index = keys
        .iter()
        .rposition(|key| key.at <= progress)
        .unwrap_or_default();
    let here = keys.get(index).unwrap_or(first);
    let mut value = evaluate(&here.value, &variables)?;
    if let Some(next) = keys.get(index + 1)
        && next.at > here.at
        && progress > here.at
    {
        let then = evaluate(&next.value, &variables)?;
        value += (then - value) * (progress - here.at) / (next.at - here.at);
    }
    match &here.formula {
        Some(formula) => evaluate(formula, &Variables { value, ..variables }),
        None => Some(value),
    }
}

/// The point a share of the way along a line, by its length.
fn point_on(points: &[(f64, f64)], progress: f64) -> (f64, f64) {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return (0.0, 0.0);
    };
    let length_of = |pair: &[(f64, f64)]| (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
    let whole: f64 = points.windows(2).map(length_of).sum();
    let mut left = whole * progress;
    if left <= 0.0 {
        return *first;
    }
    for pair in points.windows(2) {
        let length = length_of(pair);
        if length > 0.0 && left <= length {
            let share = left / length;
            return (
                pair[0].0 + (pair[1].0 - pair[0].0) * share,
                pair[0].1 + (pair[1].1 - pair[0].1) * share,
            );
        }
        left -= length;
    }
    *last
}

/// What can be seen of a layer while it is uncovered, or covered.
///
/// A little more than the shape's own area counts as the shape: a shadow, or
/// a line of text longer than its box.
fn cut(reveal: Reveal, progress: f64, out: bool, area: &Area) -> Cut {
    const MARGIN: f64 = 0.02;
    let left = area.x - MARGIN;
    let top = area.y - MARGIN;
    let width = area.width + 2.0 * MARGIN;
    let height = area.height + 2.0 * MARGIN;
    let right = 1.0 - left - width;
    let bottom = 1.0 - top - height;
    let seen = if out { 1.0 - progress } else { progress };
    let hidden = 1.0 - seen;
    match reveal {
        // Away in the direction it would have come in: from the left, both
        // times the left side goes first.
        Reveal::Wipe(side) => {
            let side = match (side, out) {
                (side, false) => side,
                (Side::Left, true) => Side::Right,
                (Side::Right, true) => Side::Left,
                (Side::Top, true) => Side::Bottom,
                (Side::Bottom, true) => Side::Top,
            };
            match side {
                Side::Left => Cut::Inset(top, right + width * hidden, bottom, left),
                Side::Right => Cut::Inset(top, right, bottom, left + width * hidden),
                Side::Top => Cut::Inset(top, right, bottom + height * hidden, left),
                Side::Bottom => Cut::Inset(top + height * hidden, right, bottom, left),
            }
        }
        Reveal::Box | Reveal::SplitVertical | Reveal::SplitHorizontal => {
            let sideways = if reveal == Reveal::SplitHorizontal {
                0.0
            } else {
                width * hidden / 2.0
            };
            let upwards = if reveal == Reveal::SplitVertical {
                0.0
            } else {
                height * hidden / 2.0
            };
            Cut::Inset(
                top + upwards,
                right + sideways,
                bottom + upwards,
                left + sideways,
            )
        }
        Reveal::Circle | Reveal::Fade => Cut::Circle(width.hypot(height) * seen),
    }
}

/// How a page takes the place of the one before it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub kind: TurnKind,
    pub duration: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnKind {
    /// At once, and said so in the file.
    Cut,
    Reveal(Reveal),
    /// The new page comes in from a side and pushes the old one out.
    Push(Side),
    /// The new page comes in from a side, over the old one.
    Cover(Side),
    Zoom,
}

/// A layer as a step leaves it, for putting a page together into one picture.
/// Places and sizes are shares of the slide.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Standing {
    pub index: usize,
    /// Whether it is the one with the background on it.
    pub bottom: bool,
    /// What it is turned and scaled around.
    pub origin: (f64, f64),
    pub offset: (f64, f64),
    /// In degrees.
    pub rotation: f64,
    pub scale: (f64, f64),
    pub opacity: f64,
}

impl Standing {
    /// A layer that nothing has been done to.
    #[cfg(any(test, feature = "network"))]
    pub fn untouched(index: usize, bottom: bool) -> Standing {
        Standing {
            index,
            bottom,
            origin: (0.0, 0.0),
            offset: (0.0, 0.0),
            rotation: 0.0,
            scale: (1.0, 1.0),
            opacity: 1.0,
        }
    }
}

/// The style of a layer, and what it does on the way there.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Drawn {
    pub style: String,
    /// The `@keyframes` rule the style refers to; empty for a layer that just
    /// stands there.
    pub keyframes: String,
}

/// A page of a presentation.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Page {
    pub layers: Vec<Layer>,
    /// What happens on each step. The first is what is up when the page is
    /// turned to, with whatever starts by itself; each one after that waits
    /// for the operator.
    pub steps: Vec<Vec<Effect>>,
    pub turn: Option<Turn>,
    /// The words on it, one paragraph to a line.
    pub text: String,
    /// The number the slide has in the file, counting the hidden ones.
    pub number: usize,
}

/// An effect that never ends is repeated for this long. A keyframe rule has to
/// have an end, and so has a service.
const LONGEST_REPEAT: f64 = 120.0;
/// How many moments of a curve are worked out.
const CURVE_STEPS: usize = 12;
/// And how many moments one rule may have altogether, whatever a file asks for.
const MOST_MOMENTS: usize = 400;

impl Page {
    /// The last step there is.
    pub fn last_step(&self) -> usize {
        self.steps.len().saturating_sub(1)
    }

    /// Every layer as it looks on `step`: with the effects of that step, if
    /// `animated`, and otherwise as they leave it. `name` makes the names of
    /// the keyframe rules this page's own.
    pub fn drawn(&self, step: usize, animated: bool, name: &str) -> Vec<Drawn> {
        let step = step.min(self.last_step());
        self.layers
            .iter()
            .enumerate()
            .map(|(number, layer)| {
                draw(
                    layer,
                    self.look_before(number, layer, step),
                    &self.effects_on(number, step),
                    animated,
                    &format!("{name}-{step}-{number}"),
                )
            })
            .collect()
    }

    /// The layers that can be seen once `step` is over, from the back.
    pub fn standing(&self, step: usize) -> Vec<Standing> {
        let step = step.min(self.last_step());
        self.layers
            .iter()
            .enumerate()
            .filter_map(|(number, layer)| {
                let look = self.look_before(number, layer, step + 1);
                (look.shown && look.opacity > 0.0).then(|| Standing {
                    index: layer.index,
                    bottom: number == 0,
                    origin: layer.area.centre(),
                    offset: (look.offset.0 + look.path.0, look.offset.1 + look.path.1),
                    rotation: look.rotation,
                    scale: (look.size.0 * look.scale.0, look.size.1 * look.scale.1),
                    opacity: look.opacity,
                })
            })
            .collect()
    }

    fn effects_on(&self, number: usize, step: usize) -> Vec<Effect> {
        let mut effects: Vec<Effect> = self
            .steps
            .get(step)
            .into_iter()
            .flatten()
            .filter(|effect| effect.layer == number)
            .cloned()
            .collect();
        effects.sort_by(|a, b| a.start.total_cmp(&b.start));
        effects
    }

    /// What the steps before `step` leave of a layer.
    fn look_before(&self, number: usize, layer: &Layer, step: usize) -> Look {
        (0..step).fold(Look::of(layer), |look, step| {
            look.at(
                f64::INFINITY,
                &layer.area,
                self.effects_on(number, step).iter(),
            )
        })
    }
}

fn draw(layer: &Layer, before: Look, effects: &[Effect], animated: bool, name: &str) -> Drawn {
    let end = effects.iter().map(Effect::end).fold(0.0, f64::max);
    let after = before.at(f64::INFINITY, &layer.area, effects.iter());
    let (x, y) = layer.area.centre();
    let (x, y) = (number(x * 100.0), number(y * 100.0));
    let mut style = after.css(None);
    if !animated || end <= 0.0 {
        if !style.is_empty() {
            style.push_str(&format!("transform-origin: {x}% {y}%;"));
        }
        return Drawn {
            style: style.trim_end().to_string(),
            keyframes: String::new(),
        };
    }

    let moments = moments_of(effects, end);
    let looks: Vec<(f64, Look)> = moments
        .into_iter()
        .map(|time| (time, before.at(time, &layer.area, effects.iter())))
        .collect();
    let cuts = looks.iter().find_map(|(_, look)| look.cut);
    let mut keyframes = format!("@keyframes {name} {{ ");
    for (time, look) in &looks {
        keyframes.push_str(&format!(
            "{}% {{ {} }} ",
            number(time / end * 100.0),
            look.keyframe(cuts)
        ));
    }
    keyframes.push('}');
    style.push_str(&format!(
        "transform-origin: {x}% {y}%; --office-centre: {x}% {y}%; \
         animation: {name} {}s linear both;",
        number(end)
    ));
    Drawn { style, keyframes }
}

/// The moments at which the state has to be worked out so that straight lines
/// between them are what the effects do.
fn moments_of(effects: &[Effect], end: f64) -> Vec<f64> {
    /// Just before something changes at once.
    const BEFORE: f64 = 0.0005;
    let mut moments = vec![0.0, end];
    for effect in effects {
        moments.extend([effect.start - BEFORE, effect.start]);
        moments.extend([effect.end() - BEFORE, effect.end()]);
        if effect.duration <= 0.0 {
            continue;
        }
        let cycles = (effect.total() / effect.duration).ceil() as usize;
        for cycle in 0..cycles {
            let from = effect.start + cycle as f64 * effect.duration;
            if cycle > 0 {
                moments.extend([from - BEFORE, from]);
            }
            if let Action::Property { keys, .. } = &effect.action {
                moments.extend(keys.iter().map(|key| from + key.at * effect.duration));
            }
            if effect.is_curved() {
                moments.extend(
                    (1..CURVE_STEPS)
                        .map(|part| from + effect.duration * part as f64 / CURVE_STEPS as f64),
                );
            }
            if moments.len() > MOST_MOMENTS {
                break;
            }
        }
    }
    moments.retain(|time| (0.0..=end).contains(time));
    moments.sort_by(f64::total_cmp);
    moments.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    moments
}

/// How often something is repeated, kept to what can be written down.
pub fn usable_repeat(repeat: f64, duration: f64) -> f64 {
    if duration <= 0.0 || repeat.is_nan() {
        return 1.0;
    }
    repeat.clamp(0.0, (LONGEST_REPEAT / duration).clamp(1.0, 40.0))
}

impl Turn {
    /// The rules for the page that arrives and the one that leaves, and how
    /// long both take. `None` where nothing is to be seen of it.
    pub fn keyframes(&self, name: &str) -> Option<(String, Option<String>)> {
        let away = |side: Side| match side {
            Side::Left => "-100% 0%",
            Side::Right => "100% 0%",
            Side::Top => "0% -100%",
            Side::Bottom => "0% 100%",
        };
        let opposite = |side: Side| match side {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        };
        let arriving = |from: String, to: &str| {
            Some((
                format!("@keyframes {name}-in {{ from {{ {from} }} to {{ {to} }} }}"),
                None,
            ))
        };
        match self.kind {
            TurnKind::Cut => None,
            TurnKind::Reveal(Reveal::Fade) => arriving("opacity: 0;".into(), "opacity: 1;"),
            TurnKind::Reveal(Reveal::Wipe(side)) => {
                let hidden = match side {
                    Side::Left => "0% 100% 0% 0%",
                    Side::Right => "0% 0% 0% 100%",
                    Side::Top => "0% 0% 100% 0%",
                    Side::Bottom => "100% 0% 0% 0%",
                };
                arriving(
                    format!("clip-path: inset({hidden});"),
                    "clip-path: inset(0% 0% 0% 0%);",
                )
            }
            TurnKind::Reveal(
                reveal @ (Reveal::Box | Reveal::SplitVertical | Reveal::SplitHorizontal),
            ) => {
                let hidden = match reveal {
                    Reveal::SplitVertical => "0% 50%",
                    Reveal::SplitHorizontal => "50% 0%",
                    _ => "50% 50%",
                };
                arriving(
                    format!("clip-path: inset({hidden});"),
                    "clip-path: inset(0% 0%);",
                )
            }
            TurnKind::Reveal(Reveal::Circle) => arriving(
                "clip-path: circle(0% at 50% 50%);".into(),
                "clip-path: circle(75% at 50% 50%);",
            ),
            TurnKind::Zoom => arriving("opacity: 0; scale: 0.3;".into(), "opacity: 1; scale: 1;"),
            TurnKind::Cover(side) => {
                arriving(format!("translate: {};", away(side)), "translate: 0% 0%;")
            }
            TurnKind::Push(side) => Some((
                format!(
                    "@keyframes {name}-in {{ from {{ translate: {}; }} to {{ translate: 0% 0%; }} }}",
                    away(side)
                ),
                Some(format!(
                    "@keyframes {name}-out {{ from {{ translate: 0% 0%; }} to {{ translate: {}; }} }}",
                    away(opposite(side))
                )),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(shown: bool) -> Layer {
        Layer {
            index: 0,
            area: Area {
                x: 0.4,
                y: 0.4,
                width: 0.2,
                height: 0.2,
            },
            shown,
        }
    }

    fn effect(start: f64, duration: f64, action: Action) -> Effect {
        Effect {
            layer: 0,
            start,
            duration,
            repeat: 1.0,
            and_back: false,
            accelerate: 0.0,
            decelerate: 0.0,
            hold: true,
            action,
        }
    }

    fn keys(from: &str, to: &str) -> Vec<Key> {
        vec![
            Key {
                at: 0.0,
                value: from.into(),
                formula: None,
            },
            Key {
                at: 1.0,
                value: to.into(),
                formula: None,
            },
        ]
    }

    fn page(shown: bool, steps: Vec<Vec<Effect>>) -> Page {
        Page {
            layers: vec![layer(shown)],
            steps,
            ..Default::default()
        }
    }

    #[test]
    fn something_that_comes_in_is_hidden_before_and_stays_afterwards() {
        let page = page(
            false,
            vec![
                vec![],
                vec![
                    effect(0.0, 0.001, Action::Show(true)),
                    effect(
                        0.0,
                        0.5,
                        Action::Reveal {
                            reveal: Reveal::Fade,
                            out: false,
                        },
                    ),
                ],
                vec![],
            ],
        );

        assert!(
            page.drawn(0, true, "p")[0]
                .style
                .contains("visibility: hidden")
        );
        let arriving = &page.drawn(1, true, "p")[0];
        assert!(arriving.style.contains("animation: p-1-0 0.5s"));
        assert!(!arriving.style.contains("hidden"), "{}", arriving.style);
        assert!(
            arriving
                .keyframes
                .contains("0% { visibility: visible; opacity: 0;")
        );
        assert!(
            arriving
                .keyframes
                .contains("100% { visibility: visible; opacity: 1;")
        );
        assert_eq!(page.drawn(2, true, "p")[0], Drawn::default());
        // Without the effects, what they leave behind.
        assert_eq!(page.drawn(1, false, "p")[0], Drawn::default());
        // A step there is not is the last one.
        assert_eq!(page.drawn(9, true, "p"), page.drawn(2, true, "p"));
    }

    #[test]
    fn flying_in_starts_below_the_slide() {
        let page = page(
            false,
            vec![vec![
                effect(0.0, 0.001, Action::Show(true)),
                effect(
                    0.0,
                    0.5,
                    Action::Property {
                        property: Property::Y,
                        keys: keys("1+#ppt_h/2", "#ppt_y"),
                    },
                ),
            ]],
        );
        let drawn = &page.drawn(0, true, "p")[0];
        // The centre goes from 1.1 to 0.5.
        assert!(drawn.keyframes.contains("translate: 0% 60%;"), "{drawn:?}");
        assert!(
            drawn
                .keyframes
                .contains("100% { visibility: visible; opacity: 1; translate: 0% 0%;")
        );
    }

    /// Two turns and a move, one step after the other: each starts from where
    /// the last has ended.
    #[test]
    fn what_a_step_leaves_behind_is_what_the_next_one_starts_from() {
        let page = page(
            true,
            vec![
                vec![effect(0.0, 1.0, Action::Turn(90.0))],
                vec![
                    effect(0.0, 1.0, Action::Turn(90.0)),
                    effect(0.0, 1.0, Action::Move(vec![(0.0, 0.0), (0.25, 0.0)])),
                ],
            ],
        );
        assert!(
            page.drawn(0, false, "p")[0]
                .style
                .starts_with("rotate: 90deg;")
        );
        let second = &page.drawn(1, true, "p")[0];
        assert!(
            second
                .keyframes
                .contains("0% { visibility: visible; opacity: 1; translate: 0% 0%; rotate: 90deg;")
        );
        assert!(second.style.contains("translate: 25% 0%; rotate: 180deg;"));
        assert!(second.style.contains("transform-origin: 50% 50%;"));
    }

    /// Without `hold` an effect is gone when it is over.
    #[test]
    fn an_effect_that_does_not_hold_leaves_nothing_behind() {
        let mut turn = effect(0.0, 1.0, Action::Turn(90.0));
        turn.hold = false;
        assert_eq!(
            page(true, vec![vec![turn]]).drawn(0, false, "p")[0].style,
            ""
        );
    }

    #[test]
    fn there_and_back_ends_where_it_began() {
        let mut grow = effect(
            0.0,
            1.0,
            Action::Scale {
                from: (1.0, 1.0),
                to: (1.5, 1.5),
            },
        );
        grow.and_back = true;
        let drawn = &page(true, vec![vec![grow]]).drawn(0, true, "p")[0];
        assert!(drawn.style.contains("animation: p-0-0 2s"));
        assert!(drawn.keyframes.contains(
            "50% { visibility: visible; opacity: 1; translate: 0% 0%; rotate: 0deg; scale: 1.5 1.5;"
        ));
        assert!(!drawn.style.contains("scale: 1.5"));
    }

    #[test]
    fn a_wipe_uncovers_from_the_side_it_names_and_ends_uncut() {
        let wipe = |out| {
            effect(
                0.0,
                1.0,
                Action::Reveal {
                    reveal: Reveal::Wipe(Side::Left),
                    out,
                },
            )
        };
        let coming = &page(true, vec![vec![wipe(false)]]).drawn(0, true, "p")[0];
        assert!(
            coming.keyframes.contains("inset(38% 62% 38% 38%)"),
            "{coming:?}"
        );
        assert!(coming.keyframes.contains("inset(0% 0% 0% 0%)"));
        assert!(!coming.style.contains("clip-path"));
        // Going, the left side is the first to go.
        let going = &page(true, vec![vec![wipe(true)]]).drawn(0, true, "p")[0];
        assert!(
            going.keyframes.contains("0.05% 38% 62%")
                || going.keyframes.contains("inset(38% 38% 38% 6"),
            "{going:?}"
        );
    }

    #[test]
    fn easing_starts_and_ends_where_it_should() {
        let mut eased = effect(0.0, 1.0, Action::Turn(1.0));
        eased.accelerate = 0.5;
        eased.decelerate = 0.5;
        assert!((eased.eased(0.0)).abs() < 1e-9);
        assert!((eased.eased(0.5) - 0.5).abs() < 1e-9);
        assert!((eased.eased(1.0) - 1.0).abs() < 1e-9);
        assert!(eased.eased(0.25) < 0.25);
    }

    /// A file may ask for anything. What it gets is a rule of bounded length.
    #[test]
    fn nothing_a_file_asks_for_makes_an_endless_rule() {
        let mut endless = effect(0.0, 0.01, Action::Turn(360.0));
        endless.repeat = usable_repeat(f64::INFINITY, endless.duration);
        endless.accelerate = 0.5;
        let drawn = &page(true, vec![vec![endless]]).drawn(0, true, "p")[0];
        assert!(drawn.keyframes.len() < 100_000, "{}", drawn.keyframes.len());
        assert_eq!(usable_repeat(f64::NAN, 1.0), 1.0);
    }

    #[test]
    fn a_push_moves_both_pages() {
        let (arriving, leaving) = Turn {
            kind: TurnKind::Push(Side::Right),
            duration: 0.5,
        }
        .keyframes("t")
        .expect("a push is seen");
        assert!(arriving.contains("from { translate: 100% 0%; }"));
        assert!(leaving.is_some_and(|rule| rule.contains("to { translate: -100% 0%; }")));
    }
}
