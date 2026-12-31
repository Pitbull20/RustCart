//! The order of what has been found: what the person has most likely meant goes first.

use super::understand::Understood;
use rc_domain::words::words;
use std::collections::HashMap;

/// What a found product says about itself.
pub(crate) struct Seen<'a> {
    pub name: &'a str,
    pub locale: &'a str,
    /// Of every word of the query: how important the best place is where it stands, from the database. 0 if it is nowhere.
    pub weights: &'a [f32],
}

impl Understood {
    /// How well a product answers the query. The more the better.
    pub(crate) fn score(&self, seen: &Seen<'_>) -> f32 {
        let query = &self.all;
        let name = words(seen.name, seen.locale);
        let places: HashMap<&str, usize> = name.iter().enumerate().rev().map(|(n, w)| (w.stem.as_str(), n)).collect();
        let (mut sum, mut in_name, mut exactly) = (0.0f32, 0usize, 0usize);
        let mut order = Vec::new();
        for (m, weight) in query.iter().zip(seen.weights) {
            let best = m.stems.iter().filter_map(|(s, sure)| Some((places.get(s.as_str())?, *sure))).max_by(|a, b| a.1.total_cmp(&b.1));
            match best {
                Some((at, sure)) => {
                    in_name += 1;
                    order.push(*at);
                    exactly += usize::from(name[*at].text == m.typed.text);
                    sum += 1.0 * sure;
                }
                None => sum += weight * 0.6,
            }
        }
        let all = query.len().max(1) as f32;
        // A short name says that it is the thing itself: `Чайник` before `Щітка для чайника`.
        let filled = in_name as f32 / name.len().max(1) as f32;
        let first = if order.contains(&0) { 1.0 } else { 0.0 };
        let in_order = if order.len() > 1 && order.is_sorted() { 1.0 } else { 0.0 };
        sum / all + 0.25 * filled + 0.12 * first + 0.05 * in_order + 0.08 * exactly as f32 / all
    }
}
