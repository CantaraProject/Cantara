//! What both formats say about time, in the words they have in common.
//!
//! PowerPoint's `p:timing` and OpenDocument's `anim:` elements are both SMIL
//! underneath: containers whose children run together or one after the other,
//! and at the leaves something that is done to a shape for a while. Reading
//! either gives a [`Timed`] tree for each click; [`steps`] lays the tree out on
//! one line of time.

use std::collections::BTreeMap;

use super::timeline::{Action, Area, Effect, Layer, usable_repeat};

/// What an effect is done to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Target {
    /// Which of the page's own shapes, counted from the back.
    pub shape: usize,
    pub part: Part,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Whole,
    /// The shape without its text.
    Background,
    /// From the first to the last of these paragraphs, counted from nought.
    Paragraphs(usize, usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Timed {
    /// Seconds after what it is in begins.
    pub begin: f64,
    /// `None` for as long as what is in it takes.
    pub duration: Option<f64>,
    pub repeat: f64,
    pub and_back: bool,
    pub accelerate: f64,
    pub decelerate: f64,
    pub hold: bool,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Together(Vec<Timed>),
    InTurn(Vec<Timed>),
    Act(Target, Action),
}

impl Timed {
    #[cfg(test)]
    pub fn of(what: What) -> Timed {
        Timed {
            begin: 0.0,
            duration: None,
            repeat: 1.0,
            and_back: false,
            accelerate: 0.0,
            decelerate: 0.0,
            hold: false,
            what,
        }
    }

    fn length(&self) -> f64 {
        self.duration.unwrap_or_else(|| match &self.what {
            What::Together(children) => children
                .iter()
                .map(|child| child.begin + child.whole_length())
                .fold(0.0, f64::max),
            What::InTurn(children) => children
                .iter()
                .map(|child| child.begin + child.whole_length())
                .sum(),
            What::Act(..) => 0.0,
        })
    }

    fn whole_length(&self) -> f64 {
        let length = self.length();
        length * usable_repeat(self.repeat, length) * if self.and_back { 2.0 } else { 1.0 }
    }

    /// Everything in here that acts, with the time it does so at.
    fn lay_out(&self, start: f64, into: &mut Vec<(Target, Effect)>) {
        if into.len() > MOST_EFFECTS {
            return;
        }
        let start = start + self.begin;
        match &self.what {
            What::Act(target, action) => {
                let duration = self.duration.unwrap_or(0.0);
                into.push((
                    target.clone(),
                    Effect {
                        layer: 0,
                        start,
                        duration,
                        repeat: usable_repeat(self.repeat, duration),
                        and_back: self.and_back,
                        accelerate: self.accelerate,
                        decelerate: self.decelerate,
                        hold: self.hold,
                        action: action.clone(),
                    },
                ));
            }
            What::Together(children) | What::InTurn(children) => {
                let length = self.length();
                let repeat = usable_repeat(self.repeat, length);
                // Something that is done over the whole of it can be told to
                // repeat itself, to come back and to ease, which is what
                // nearly every such container has in it. Anything else is
                // written out as often as it happens.
                let spans = |child: &Timed| {
                    matches!(child.what, What::Act(..))
                        && child.begin == 0.0
                        && child.repeat == 1.0
                        && (child.length() - length).abs() < 0.002
                };
                let handed_down = matches!(self.what, What::Together(_))
                    && children
                        .iter()
                        .all(|child| spans(child) || child.length() < 0.002);
                let rounds = if handed_down {
                    1
                } else {
                    repeat.ceil().max(1.0) as usize
                };
                for round in 0..rounds {
                    let mut at = start + round as f64 * length;
                    for child in children {
                        if handed_down && spans(child) && length > 0.0 {
                            let mut child = child.clone();
                            child.repeat = repeat;
                            child.and_back |= self.and_back;
                            if child.accelerate == 0.0 && child.decelerate == 0.0 {
                                child.accelerate = self.accelerate;
                                child.decelerate = self.decelerate;
                            }
                            child.lay_out(at, into);
                        } else {
                            child.lay_out(at, into);
                        }
                        if matches!(self.what, What::InTurn(_)) {
                            at += child.begin + child.whole_length();
                        }
                    }
                }
            }
        }
    }
}

/// How many effects a single step may have, whatever a file asks for.
const MOST_EFFECTS: usize = 2_000;
/// How many layers a page is taken apart into. Each is a picture as large as
/// the screen, held in memory by everything that shows it; past this the
/// shapes that are still to come are drawn where they end up standing.
const MOST_LAYERS: usize = 48;

/// What a page is drawn in: shapes, or parts of them, from the back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub shape: usize,
    pub kind: PieceKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PieceKind {
    Whole,
    /// The shape with these paragraphs left out, their room kept.
    Without(Vec<(usize, usize)>),
    /// Only these paragraphs, at the place they have in the shape.
    Only(usize, usize),
}

/// A shape as far as taking a page apart is concerned.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub area: Area,
    /// How many paragraphs it has that can be drawn by themselves; nought for
    /// something that is not a shape with text.
    pub paragraphs: usize,
}

/// A page taken apart.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Apart {
    /// What to draw on each layer. The first also has the background, and may
    /// have nothing else.
    pub drawings: Vec<Vec<Piece>>,
    /// The layers themselves. Their `index` is that of the drawing.
    pub layers: Vec<Layer>,
    pub steps: Vec<Vec<Effect>>,
}

/// Takes a page apart for what happens on it: `automatic` by itself, and each
/// of `clicks` when the operator goes on.
pub fn steps(shapes: &[Shape], automatic: &[Timed], clicks: &[Timed]) -> Apart {
    let lay_out = |trees: &[Timed]| {
        let mut effects = Vec::new();
        for tree in trees {
            tree.lay_out(0.0, &mut effects);
        }
        effects.retain(|(target, _)| target.shape < shapes.len());
        for (target, _) in &mut effects {
            // Paragraphs of something that has none are the thing itself.
            let paragraphs = shapes[target.shape].paragraphs;
            if let Part::Paragraphs(first, last) = target.part {
                let last = last.min(paragraphs.saturating_sub(1));
                target.part = if paragraphs == 0 || first > last {
                    Part::Whole
                } else {
                    Part::Paragraphs(first, last)
                };
            }
        }
        effects
    };
    let mut steps = vec![lay_out(automatic)];
    // A click after which there would be nothing to see is no step.
    steps.extend(
        clicks
            .iter()
            .map(|click| lay_out(std::slice::from_ref(click)))
            .filter(|effects| !effects.is_empty()),
    );

    // Which paragraphs of which shape move by themselves. Ranges that overlap
    // cannot be drawn apart, so they are drawn, and move, together.
    let mut ranges: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
    let mut animated: BTreeMap<usize, bool> = BTreeMap::new();
    for (target, _) in steps.iter().flatten() {
        match target.part {
            Part::Paragraphs(first, last) => {
                animated.entry(target.shape).or_insert(false);
                ranges.entry(target.shape).or_default().push((first, last));
            }
            Part::Whole | Part::Background => {
                animated.insert(target.shape, true);
            }
        }
    }
    for ranges in ranges.values_mut() {
        ranges.sort_unstable();
        let mut apart: Vec<(usize, usize)> = Vec::new();
        for (first, last) in ranges.drain(..) {
            match apart.last_mut() {
                Some(before) if first <= before.1 => before.1 = before.1.max(last),
                _ => apart.push((first, last)),
            }
        }
        *ranges = apart;
    }

    let mut drawings: Vec<Vec<Piece>> = vec![Vec::new()];
    let mut layers = vec![Layer {
        index: 0,
        area: Area::WHOLE,
        shown: true,
    }];
    // Whether what comes next can still be drawn onto the last layer.
    let mut open = true;
    let mut place_of: BTreeMap<Target, Vec<usize>> = BTreeMap::new();
    for (index, shape) in shapes.iter().enumerate() {
        let whole_moves = animated.get(&index).copied();
        let ranges = ranges.get(&index).cloned().unwrap_or_default();
        let too_many = layers.len() + ranges.len() + 1 > MOST_LAYERS;
        let body = Piece {
            shape: index,
            kind: if ranges.is_empty() || too_many {
                PieceKind::Whole
            } else {
                PieceKind::Without(ranges.clone())
            },
        };
        let mut layer_of = |piece: Piece, moves: bool, drawings: &mut Vec<Vec<Piece>>| {
            if !moves {
                if !open {
                    drawings.push(Vec::new());
                    layers.push(Layer {
                        index: layers.len(),
                        area: Area::WHOLE,
                        shown: true,
                    });
                    open = true;
                }
            } else {
                drawings.push(Vec::new());
                layers.push(Layer {
                    index: layers.len(),
                    area: shape.area,
                    shown: true,
                });
                open = false;
            }
            if let Some(drawing) = drawings.last_mut() {
                drawing.push(piece);
            }
            drawings.len() - 1
        };
        let moves = whole_moves == Some(true) && !too_many;
        let body_layer = layer_of(body, moves, &mut drawings);
        if too_many {
            continue;
        }
        let mut all = if moves { vec![body_layer] } else { Vec::new() };
        if moves {
            place_of.insert(
                Target {
                    shape: index,
                    part: Part::Background,
                },
                // A shape whose text is not drawn apart takes it along.
                vec![body_layer],
            );
        }
        for (first, last) in ranges {
            let piece = Piece {
                shape: index,
                kind: PieceKind::Only(first, last),
            };
            let layer = layer_of(piece, true, &mut drawings);
            all.push(layer);
            for start in first..=last {
                for end in start..=last {
                    place_of.insert(
                        Target {
                            shape: index,
                            part: Part::Paragraphs(start, end),
                        },
                        vec![layer],
                    );
                }
            }
        }
        place_of.insert(
            Target {
                shape: index,
                part: Part::Whole,
            },
            all,
        );
    }

    // A paragraph that is brought in by itself is not there before, whatever
    // brings in the shape it stands in: LibreOffice writes the shape without
    // its text and the shape with it the same way.
    let mut brought_in: BTreeMap<usize, (usize, f64)> = BTreeMap::new();
    for (step, effects) in steps.iter().enumerate() {
        for (target, effect) in effects {
            if effect.action == Action::Show(true) && matches!(target.part, Part::Paragraphs(..)) {
                for layer in place_of.get(target).into_iter().flatten() {
                    brought_in.entry(*layer).or_insert((step, effect.start));
                }
            }
        }
    }

    let steps: Vec<Vec<Effect>> = steps
        .into_iter()
        .enumerate()
        .map(|(step, effects)| {
            let mut on_layers = Vec::new();
            for (target, effect) in effects {
                for layer in place_of.get(&target).into_iter().flatten() {
                    let too_early = target.part == Part::Whole
                        && brought_in
                            .get(layer)
                            .is_some_and(|when| (step, effect.start) < *when);
                    if !too_early {
                        on_layers.push(Effect {
                            layer: *layer,
                            ..effect.clone()
                        });
                    }
                }
            }
            on_layers
        })
        .collect();

    // What an effect brings in is not there before; everything else is.
    for (index, layer) in layers.iter_mut().enumerate() {
        let first = steps.iter().find_map(|effects: &Vec<Effect>| {
            effects
                .iter()
                .filter(|effect| effect.layer == index)
                .filter_map(|effect| match effect.action {
                    Action::Show(shown) => Some((effect.start, shown)),
                    _ => None,
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
        });
        layer.shown = first.is_none_or(|(_, shown)| !shown);
    }

    Apart {
        drawings,
        layers,
        steps,
    }
}

/// The points of a path as both formats write one: the letters of an SVG
/// path, in shares of the slide. Curves become short lines.
pub fn path_points(path: &str) -> Vec<(f64, f64)> {
    const MOST_POINTS: usize = 400;
    const PER_CURVE: usize = 12;
    let mut points: Vec<(f64, f64)> = Vec::new();
    let mut here = (0.0, 0.0);
    let mut start = here;
    let mut command = ' ';
    let mut numbers: Vec<f64> = Vec::new();
    let characters: Vec<char> = path.chars().collect();
    let mut spaced = String::with_capacity(path.len() * 2);
    for (index, character) in characters.iter().enumerate() {
        // PowerPoint ends a path with an `E`, and writes `2.5E-6` in it too.
        let exponent = matches!(character, 'e' | 'E')
            && index > 0
            && matches!(characters[index - 1], '0'..='9' | '.')
            && matches!(characters.get(index + 1), Some('0'..='9' | '+' | '-'));
        if character.is_ascii_alphabetic() && !exponent {
            spaced.extend([' ', *character, ' ']);
        } else {
            spaced.push(if *character == ',' { ' ' } else { *character });
        }
    }
    for word in spaced.split_whitespace() {
        if points.len() > MOST_POINTS {
            break;
        }
        if let Some(letter) = word.chars().next().filter(char::is_ascii_alphabetic) {
            command = letter;
            numbers.clear();
            if matches!(letter, 'Z' | 'z') {
                points.push(start);
                here = start;
            }
            continue;
        }
        let Ok(number) = word.parse::<f64>() else {
            break;
        };
        if !number.is_finite() {
            break;
        }
        numbers.push(number);
        let needed = match command.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'S' | 'Q' => 4,
            'C' => 6,
            'A' => 7,
            _ => break,
        };
        if numbers.len() < needed {
            continue;
        }
        let base = if command.is_ascii_lowercase() {
            here
        } else {
            (0.0, 0.0)
        };
        let at = |index: usize| (base.0 + numbers[index], base.1 + numbers[index + 1]);
        let end = match command.to_ascii_uppercase() {
            'H' => (base.0 + numbers[0], here.1),
            'V' => (here.0, base.1 + numbers[0]),
            _ => at(needed - 2),
        };
        match command.to_ascii_uppercase() {
            'M' => {
                start = end;
                points.push(end);
                // More pairs after an `M` are lines.
                command = if command == 'm' { 'l' } else { 'L' };
            }
            'C' | 'Q' => {
                let (one, two) = if needed == 6 {
                    (at(0), at(2))
                } else {
                    let middle = at(0);
                    let third = |from: f64, to: f64| from + (to - from) * 2.0 / 3.0;
                    (
                        (third(here.0, middle.0), third(here.1, middle.1)),
                        (third(end.0, middle.0), third(end.1, middle.1)),
                    )
                };
                points.extend((1..=PER_CURVE).map(|part| {
                    let along = part as f64 / PER_CURVE as f64;
                    let left = 1.0 - along;
                    let mix = |a: f64, b: f64, c: f64, d: f64| {
                        left.powi(3) * a
                            + 3.0 * left * left * along * b
                            + 3.0 * left * along * along * c
                            + along.powi(3) * d
                    };
                    (
                        mix(here.0, one.0, two.0, end.0),
                        mix(here.1, one.1, two.1, end.1),
                    )
                }));
            }
            _ => points.push(end),
        }
        here = end;
        numbers.clear();
    }
    points
}

#[cfg(test)]
mod tests {
    use super::super::timeline::Reveal;
    use super::*;

    fn shape(paragraphs: usize) -> Shape {
        Shape {
            area: Area {
                x: 0.1,
                y: 0.1,
                width: 0.2,
                height: 0.2,
            },
            paragraphs,
        }
    }

    fn act(shape: usize, part: Part, action: Action) -> Timed {
        Timed::of(What::Act(Target { shape, part }, action))
    }

    #[test]
    fn a_page_on_which_nothing_moves_is_one_layer() {
        let apart = steps(&[shape(1), shape(0)], &[], &[]);
        assert_eq!(apart.drawings.len(), 1);
        assert_eq!(apart.drawings[0].len(), 2);
        assert_eq!(apart.steps, vec![vec![]]);
    }

    #[test]
    fn what_moves_is_a_layer_and_the_order_stays() {
        let apart = steps(
            &[shape(0), shape(0), shape(0)],
            &[],
            &[act(1, Part::Whole, Action::Show(true))],
        );
        let shapes: Vec<Vec<usize>> = apart
            .drawings
            .iter()
            .map(|drawing| drawing.iter().map(|piece| piece.shape).collect())
            .collect();
        assert_eq!(shapes, vec![vec![0], vec![1], vec![2]]);
        assert!(apart.layers[0].shown && !apart.layers[1].shown && apart.layers[2].shown);
        assert_eq!(apart.steps[1][0].layer, 1);
    }

    #[test]
    fn paragraphs_leave_their_shape_behind() {
        let apart = steps(
            &[shape(3), shape(0)],
            &[],
            &[
                act(0, Part::Paragraphs(1, 1), Action::Show(true)),
                act(0, Part::Paragraphs(2, 2), Action::Show(true)),
            ],
        );
        assert_eq!(
            apart.drawings[0],
            vec![Piece {
                shape: 0,
                kind: PieceKind::Without(vec![(1, 1), (2, 2)]),
            }]
        );
        assert_eq!(apart.drawings[1][0].kind, PieceKind::Only(1, 1));
        assert_eq!(apart.drawings[2][0].kind, PieceKind::Only(2, 2));
        assert_eq!(apart.drawings[3][0].shape, 1);
        assert_eq!(apart.steps[2][0].layer, 2);
    }

    /// An effect on the whole shape takes the paragraphs along that have
    /// effects of their own.
    #[test]
    fn the_whole_shape_is_all_of_its_layers() {
        let apart = steps(
            &[shape(2)],
            &[],
            &[
                act(0, Part::Paragraphs(0, 0), Action::Show(true)),
                act(0, Part::Whole, Action::Show(false)),
            ],
        );
        let of_step: Vec<usize> = apart.steps[2].iter().map(|effect| effect.layer).collect();
        assert_eq!(of_step, vec![1, 2]);
        assert!(apart.layers[1].shown);
        assert!(!apart.layers[2].shown);
    }

    #[test]
    fn a_paragraph_waits_for_its_own_effect() {
        let apart = steps(
            &[shape(2)],
            &[],
            &[
                act(0, Part::Whole, Action::Show(true)),
                act(0, Part::Paragraphs(0, 0), Action::Show(true)),
            ],
        );
        let of_step = |step: usize| -> Vec<usize> {
            apart.steps[step]
                .iter()
                .map(|effect| effect.layer)
                .collect()
        };
        assert_eq!(of_step(1), vec![1]);
        assert_eq!(of_step(2), vec![2]);
    }

    #[test]
    fn a_click_with_nothing_to_see_is_no_step() {
        let apart = steps(
            &[shape(0)],
            &[],
            &[
                Timed::of(What::Together(vec![])),
                act(9, Part::Whole, Action::Show(true)),
            ],
        );
        assert_eq!(apart.steps.len(), 1);
    }

    #[test]
    fn a_page_is_not_taken_apart_without_end() {
        let shapes = vec![shape(0); 200];
        let clicks: Vec<Timed> = (0..200)
            .map(|shape| act(shape, Part::Whole, Action::Show(true)))
            .collect();
        let apart = steps(&shapes, &[], &clicks);
        assert!(
            apart.layers.len() <= MOST_LAYERS + 1,
            "{}",
            apart.layers.len()
        );
        assert_eq!(apart.drawings.iter().map(Vec::len).sum::<usize>(), 200);
    }

    #[test]
    fn a_container_hands_its_repetition_down() {
        let mut turn = act(0, Part::Whole, Action::Turn(90.0));
        turn.duration = Some(1.0);
        turn.hold = true;
        let mut container = Timed::of(What::Together(vec![turn]));
        container.repeat = 3.0;
        container.accelerate = 0.5;
        container.begin = 0.25;
        let apart = steps(&[shape(0)], &[], &[container]);
        let effect = &apart.steps[1][0];
        assert_eq!(
            (effect.start, effect.repeat, effect.accelerate),
            (0.25, 3.0, 0.5)
        );
    }

    #[test]
    fn one_after_the_other() {
        let mut fade = act(
            0,
            Part::Whole,
            Action::Reveal {
                reveal: Reveal::Fade,
                out: false,
            },
        );
        fade.duration = Some(0.5);
        let mut later = fade.clone();
        later.begin = 0.1;
        let apart = steps(
            &[shape(0)],
            &[],
            &[Timed::of(What::InTurn(vec![fade, later]))],
        );
        assert_eq!(apart.steps[1][1].start, 0.6);
    }

    #[test]
    fn a_path_is_a_list_of_points() {
        assert_eq!(
            path_points("M 0 0 L 0.25 0 E"),
            vec![(0.0, 0.0), (0.25, 0.0)]
        );
        assert_eq!(
            path_points("m0,0 l.1,.1 h.2 v-.1z"),
            path_points("M 0 0 L 0.1 0.1 H 0.30000000000000004 V 0 Z")
        );
        let curve = path_points("M 0 0 C 0 0.1 0.2 0.1 0.2 0");
        assert_eq!(curve.len(), 13);
        assert_eq!(curve.last(), Some(&(0.2, 0.0)));
        assert_eq!(path_points("M 0 0 L nonsense"), vec![(0.0, 0.0)]);
        assert_eq!(
            path_points("M 0 0 L 2.5E-6 -0.5 E"),
            vec![(0.0, 0.0), (0.0000025, -0.5)]
        );
    }
}
