//! Every recursion has to end (ADR 0050).
//!
//! Steps that need each other in a circle are fine when an index goes back at each turn and nothing in
//! the circle gives it another value, because it reaches 0. So such an index is looked for in each
//! circle. Its step back is then cut, and what is left is looked at in the same way.

use crate::{Id, Step, end::is_along_runs};

/// A recursion that would not end, when there is one.
pub fn endless(steps: &[Step]) -> Option<Id> {
    let mut cut = vec![false; steps.len()];
    loop {
        let needs = |i: usize| -> Vec<usize> {
            let step = &steps[i];
            let uses = step.uses().into_iter().map(Id::at);
            match step {
                Step::Before { index, start, .. } if cut[i] || is_along_runs(steps, *index) => {
                    vec![index.at(), start.at()]
                }
                _ => uses.collect(),
            }
        };
        let circles = circles(steps.len(), needs);
        if circles.is_empty() {
            return None;
        }
        for circle in circles {
            let holds = |x: Id| circle.binary_search(&x.at()).is_ok();
            let is_changed = |index: Id| {
                circle.iter().any(|&i| match &steps[i] {
                    Step::Last { before } => {
                        holds(*before)
                            && matches!(&steps[before.at()], Step::Before { index: of, .. } if *of == index)
                    }
                    Step::ForAll { value, indices } => holds(*value) && indices.contains(&index),
                    _ => false,
                })
            };
            let backs: Vec<usize> = circle
                .iter()
                .copied()
                .filter(|&i| match &steps[i] {
                    Step::Before {
                        index,
                        next: Some(next),
                        ..
                    } => !cut[i] && holds(*next) && !is_changed(*index),
                    _ => false,
                })
                .collect();
            if backs.is_empty() {
                let shown = circle
                    .iter()
                    .find(|&&i| matches!(steps[i], Step::Before { .. }));
                return Some(Id(*shown.unwrap_or(&circle[0]) as u32));
            }
            backs.into_iter().for_each(|i| cut[i] = true);
        }
    }
}

/// The groups of steps that need each other, each one in order. This is the method of Tarjan, without
/// calling itself, because a program can be deeper than the memory for calls.
fn circles(count: usize, needs: impl Fn(usize) -> Vec<usize>) -> Vec<Vec<usize>> {
    const NEW: usize = usize::MAX;
    let mut order = vec![NEW; count];
    let mut low = vec![0; count];
    let mut waits = vec![false; count];
    let (mut waiting, mut found, mut seen) = (vec![], vec![], 0);
    for first in 0..count {
        if order[first] != NEW {
            continue;
        }
        let mut open = vec![(first, needs(first), 0)];
        while let Some((step, all, done)) = open.last_mut() {
            let step = *step;
            if *done == 0 {
                (order[step], low[step], waits[step]) = (seen, seen, true);
                seen += 1;
                waiting.push(step);
            }
            if let Some(&to) = all.get(*done) {
                *done += 1;
                if order[to] == NEW {
                    open.push((to, needs(to), 0));
                } else if waits[to] {
                    low[step] = low[step].min(order[to]);
                }
                continue;
            }
            let needs_itself = all.contains(&step);
            open.pop();
            if let Some((above, ..)) = open.last() {
                low[*above] = low[*above].min(low[step]);
            }
            if low[step] == order[step] {
                let start = waiting.iter().rposition(|&x| x == step).unwrap();
                let mut circle = waiting.split_off(start);
                circle.iter().for_each(|&x| waits[x] = false);
                if circle.len() > 1 || needs_itself {
                    circle.sort_unstable();
                    found.push(circle);
                }
            }
        }
    }
    found
}
