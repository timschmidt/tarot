//! Gesture typing: turn a finger's path over the letter keys into words.
//!
//! The path is compared with the ideal line through each candidate word's keys,
//! in key-sized units so panel size and key shape do not matter. Words whose
//! first and last keys are far from the path's ends are never considered, and
//! how common a word is settles near ties. Nothing here keeps state or text.
mod lexicon;

use std::collections::HashSet;

pub use lexicon::{Lexicon, english};

/// Points compared per word.
const SAMPLES: usize = 24;
/// How far, in keys, a swipe may start or end from its word's key.
const REACH: f32 = 1.35;
/// Longer input is thinned to this many points before matching.
const MAX_POINTS: usize = 512;

// Weights of the squared differences, in keys, between a swipe and a word:
// the mean gap between the two lines, how closely the keys are visited, the
// logarithm of the length ratio, and the gaps at both ends. Chosen on simulated
// swipes of 875 words, other than the ones the accuracy test uses.
const APART: f32 = 24.0;
const VISITS: f32 = 16.0;
const STRETCH: f32 = 6.0;
const ENDS: f32 = 5.0;
/// Per frequency class, a factor of 1.15 in use. Half of its logarithm keeps a
/// clearly drawn word ahead of a more common neighbour.
const RARITY: f32 = 0.07;

type Point = (f32, f32);

/// Where the letter keys are drawn, in any consistent unit.
#[derive(Clone, Debug)]
pub struct Keys {
    centers: [Option<Point>; 26],
    pitch: Point,
}

impl Keys {
    /// `pitch` is the distance between neighbouring key centres, across and down.
    pub fn new(pitch: (f32, f32), centers: impl IntoIterator<Item = (char, (f32, f32))>) -> Self {
        let mut keys = Self {
            centers: [None; 26],
            pitch: (pitch.0.max(1.0), pitch.1.max(1.0)),
        };
        for (character, center) in centers {
            if let Some(index) = u8::try_from(character).ok().and_then(lexicon::letter) {
                keys.centers[index] = Some(keys.scaled(center));
            }
        }
        keys
    }

    fn scaled(&self, (x, y): Point) -> Point {
        (x / self.pitch.0, y / self.pitch.1)
    }

    fn near(&self, point: Point) -> Vec<usize> {
        (0..self.centers.len())
            .filter(|index| {
                self.centers[*index].is_some_and(|center| distance(center, point) <= REACH)
            })
            .collect()
    }

    /// The word's keys in order, with a repeated letter visited once. Nothing if
    /// a letter has no key.
    fn route(&self, word: &str, route: &mut Vec<Point>) -> bool {
        route.clear();
        let mut previous = None;
        for index in word.bytes().filter_map(lexicon::letter) {
            let Some(center) = self.centers[index] else {
                return false;
            };
            if previous != Some(index) {
                route.push(center);
            }
            previous = Some(index);
        }
        !route.is_empty()
    }
}

fn distance(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn length(path: &[Point]) -> f32 {
    path.windows(2).map(|pair| distance(pair[0], pair[1])).sum()
}

/// Evenly spaced points along a path with at least one point.
fn resample(path: &[Point]) -> [Point; SAMPLES] {
    let step = length(path) / (SAMPLES - 1) as f32;
    let mut samples = [path[path.len() - 1]; SAMPLES];
    samples[0] = path[0];
    if step <= f32::EPSILON {
        return samples;
    }
    let (mut next, mut travelled) = (1, 0.0);
    for pair in path.windows(2) {
        let segment = distance(pair[0], pair[1]);
        while next < SAMPLES - 1 && travelled + segment >= step * next as f32 {
            let along = (step * next as f32 - travelled) / segment.max(f32::EPSILON);
            samples[next] = (
                pair[0].0 + (pair[1].0 - pair[0].0) * along,
                pair[0].1 + (pair[1].1 - pair[0].1) * along,
            );
            next += 1;
        }
        travelled += segment;
    }
    samples
}

/// How closely the path visits every key in order: the mean, over the keys, of
/// the distance to the points assigned to them by the best ordered assignment.
fn visits(route: &[Point], path: &[Point; SAMPLES]) -> f32 {
    let mut costs = [0.0_f32; SAMPLES];
    for key in route {
        let mut best = f32::INFINITY;
        for (cost, point) in costs.iter_mut().zip(path) {
            best = best.min(*cost);
            *cost = best + distance(*key, *point);
        }
    }
    costs.iter().copied().fold(f32::INFINITY, f32::min) / route.len() as f32
}

/// The most likely words for a path, best first. A path that is too short, or
/// matches nothing well, gives none.
pub fn recognize<'a>(
    lexicon: &Lexicon<'a>,
    keys: &Keys,
    path: &[(f32, f32)],
    limit: usize,
) -> Vec<&'a str> {
    let stride = path.len().div_ceil(MAX_POINTS).max(1);
    let mut points: Vec<Point> = path
        .iter()
        .step_by(stride)
        .chain(path.last())
        .filter(|point| point.0.is_finite() && point.1.is_finite())
        .map(|point| keys.scaled(*point))
        // Far outside any keyboard; also keeps the arithmetic finite.
        .filter(|point| point.0.abs() < 1e4 && point.1.abs() < 1e4)
        .collect();
    points.dedup();
    let travelled = length(&points);
    if points.len() < 2 || travelled < 0.7 {
        return Vec::new();
    }
    let samples = resample(&points);
    let mut ranked: Vec<(f32, &str)> = Vec::new();
    let mut route = Vec::new();
    for first in keys.near(points[0]) {
        for last in keys.near(points[points.len() - 1]) {
            for entry in lexicon.group(first, last) {
                if !keys.route(entry.word, &mut route) {
                    continue;
                }
                let ideal = length(&route);
                // Corners are cut and overshot, but not by this much.
                if ideal > travelled * 1.5 + 1.0 || travelled > ideal * 1.6 + 1.2 {
                    continue;
                }
                let line = resample(&route);
                let apart = samples
                    .iter()
                    .zip(&line)
                    .map(|(a, b)| distance(*a, *b))
                    .sum::<f32>()
                    / SAMPLES as f32;
                let visits = visits(&route, &samples);
                let stretch = ((travelled + 1.0) / (ideal + 1.0)).ln();
                let ends = [(0, 0), (SAMPLES - 1, route.len() - 1)]
                    .map(|(sample, key)| distance(samples[sample], route[key]).powi(2));
                let shape = apart * apart * APART
                    + visits * visits * VISITS
                    + stretch * stretch * STRETCH
                    + (ends[0] + ends[1]) * ENDS;
                if apart > 1.4 || visits > 1.0 {
                    continue;
                }
                let rarity = f32::from(255 - entry.frequency) * RARITY;
                ranked.push((shape + rarity, entry.word));
            }
        }
    }
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    // A word list may name a word twice, as common and as rare; the better one counts.
    let mut seen = HashSet::new();
    ranked.retain(|(_, word)| seen.insert(*word));
    ranked.truncate(limit);
    ranked.into_iter().map(|(_, word)| word).collect()
}

#[cfg(test)]
mod tests;
