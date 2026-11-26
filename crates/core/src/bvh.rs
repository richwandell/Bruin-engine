//! A bounding volume hierarchy over boxes, built with the surface area
//! heuristic and laid out for traversal without a stack: nodes are in depth
//! first order, and each says where to go on when it is missed.

use crate::geometry::Aabb;

const BINS: usize = 12;
/// Beyond this depth items are simply halved, which bounds the recursion even
/// for inputs that the heuristic splits very unevenly.
const MAX_HEURISTIC_DEPTH: u32 = 48;

#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub bounds: Aabb,
    /// The node to visit if this one is missed, or after it if it is a leaf.
    /// Equal to the number of nodes at the end of the traversal.
    pub skip: u32,
    /// For a leaf, its first item in [`Bvh::order`].
    pub first: u32,
    /// How many items a leaf holds. 0 for an inner node, whose first child
    /// follows it.
    pub count: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Bvh {
    pub nodes: Vec<Node>,
    /// Item indices, reordered so that each leaf's items are contiguous.
    pub order: Vec<u32>,
}

fn area(bounds: Aabb) -> f32 {
    let d = bounds.max - bounds.min;
    d.x * d.y + d.y * d.z + d.z * d.x
}

fn merge(a: Option<Aabb>, b: Aabb) -> Option<Aabb> {
    Some(a.map_or(b, |a| a.union(b)))
}

impl Bvh {
    /// Builds a hierarchy whose leaves hold at most `max_leaf` items.
    pub fn build(items: &[Aabb], max_leaf: usize) -> Self {
        let mut bvh = Self {
            nodes: Vec::new(),
            order: (0..items.len() as u32).collect(),
        };
        if !items.is_empty() {
            bvh.split(items, 0, items.len(), max_leaf.max(1), 0);
        }
        bvh
    }

    fn split(&mut self, items: &[Aabb], start: usize, end: usize, max_leaf: usize, depth: u32) {
        let slice = &mut self.order[start..end];
        let bounds = slice
            .iter()
            .fold(None, |all, &i| merge(all, items[i as usize]))
            .expect("a node holds at least one item");
        let index = self.nodes.len();
        self.nodes.push(Node {
            bounds,
            skip: 0,
            first: start as u32,
            count: 0,
        });
        if slice.len() <= max_leaf {
            self.nodes[index].count = slice.len() as u32;
        } else {
            let middle = (depth < MAX_HEURISTIC_DEPTH)
                .then(|| partition_by_area(items, slice))
                .flatten()
                .unwrap_or_else(|| halve(items, slice));
            self.split(items, start, start + middle, max_leaf, depth + 1);
            self.split(items, start + middle, end, max_leaf, depth + 1);
        }
        self.nodes[index].skip = self.nodes.len() as u32;
    }
}

/// Splits where the two halves have the smallest total surface area weighted by
/// their item counts. Returns the size of the first half, or `None` if the
/// items' centers all coincide.
fn partition_by_area(items: &[Aabb], order: &mut [u32]) -> Option<usize> {
    let center = |i: u32| items[i as usize].center();
    let centers = Aabb::from_points(&order.iter().map(|&i| center(i)).collect::<Vec<_>>());
    // (cost, axis, first bin of the second half)
    let mut best: Option<(f32, usize, usize)> = None;
    let bin_of = |i: u32, axis: usize| {
        let span = centers.max[axis] - centers.min[axis];
        let t = (center(i)[axis] - centers.min[axis]) / span;
        ((t * BINS as f32) as usize).min(BINS - 1)
    };
    for axis in 0..3 {
        if centers.max[axis] - centers.min[axis] <= 1e-9 {
            continue;
        }
        let mut bins: [(Option<Aabb>, usize); BINS] = [(None, 0); BINS];
        for &i in order.iter() {
            let bin = &mut bins[bin_of(i, axis)];
            bin.0 = merge(bin.0, items[i as usize]);
            bin.1 += 1;
        }
        // The cost of everything from each bin to the end.
        let mut after = [0.0f32; BINS];
        let (mut bounds, mut count) = (None, 0);
        for split in (1..BINS).rev() {
            if let Some(b) = bins[split].0 {
                bounds = merge(bounds, b);
            }
            count += bins[split].1;
            after[split] = bounds.map_or(0.0, |b| area(b) * count as f32);
        }
        let (mut bounds, mut count) = (None, 0);
        for split in 1..BINS {
            if let Some(b) = bins[split - 1].0 {
                bounds = merge(bounds, b);
            }
            count += bins[split - 1].1;
            if count == 0 || count == order.len() {
                continue;
            }
            let cost = bounds.map_or(0.0, |b| area(b) * count as f32) + after[split];
            if best.is_none_or(|(least, ..)| cost < least) {
                best = Some((cost, axis, split));
            }
        }
    }
    let (_, axis, split) = best?;
    let mut first = 0;
    for i in 0..order.len() {
        if bin_of(order[i], axis) < split {
            order.swap(first, i);
            first += 1;
        }
    }
    Some(first)
}

/// Splits into equal halves along the longest axis.
fn halve(items: &[Aabb], order: &mut [u32]) -> usize {
    let bounds = order
        .iter()
        .fold(None, |all, &i| merge(all, items[i as usize]))
        .expect("a node holds at least one item");
    let size = bounds.max - bounds.min;
    let axis = if size.x >= size.y && size.x >= size.z {
        0
    } else if size.y >= size.z {
        1
    } else {
        2
    };
    let middle = order.len() / 2;
    order.select_nth_unstable_by(middle, |&a, &b| {
        items[a as usize].center()[axis].total_cmp(&items[b as usize].center()[axis])
    });
    middle
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    fn cube(at: Vec3) -> Aabb {
        Aabb {
            min: at - Vec3::splat(0.4),
            max: at + Vec3::splat(0.4),
        }
    }

    /// Every item is in exactly one leaf, inside every node above it, and
    /// skipping always moves forward.
    fn check(items: &[Aabb], bvh: &Bvh, max_leaf: usize) {
        let mut seen = vec![false; items.len()];
        for (index, node) in bvh.nodes.iter().enumerate() {
            assert!(node.skip as usize > index && node.skip as usize <= bvh.nodes.len());
            assert!(node.count as usize <= max_leaf);
            for &i in &bvh.order[node.first as usize..(node.first + node.count) as usize] {
                assert!(!std::mem::replace(&mut seen[i as usize], true));
            }
            // Descendants are the nodes up to the skip target.
            for child in &bvh.nodes[index + 1..node.skip as usize] {
                assert!(node.bounds.min.cmple(child.bounds.min).all());
                assert!(node.bounds.max.cmpge(child.bounds.max).all());
            }
            for &i in &bvh.order[node.first as usize..(node.first + node.count) as usize] {
                assert!(node.bounds.min.cmple(items[i as usize].min).all());
                assert!(node.bounds.max.cmpge(items[i as usize].max).all());
            }
        }
        assert!(seen.iter().all(|&s| s));
    }

    #[test]
    fn every_item_is_in_one_leaf() {
        let items: Vec<Aabb> = (0..500)
            .map(|i| {
                let f = i as f32;
                cube(Vec3::new(
                    (f * 0.73).sin() * 20.0,
                    (f * 1.9).cos() * 3.0,
                    (f * 0.31).sin() * 15.0,
                ))
            })
            .collect();
        for max_leaf in [1, 4] {
            check(&items, &Bvh::build(&items, max_leaf), max_leaf);
        }
    }

    #[test]
    fn coincident_and_degenerate_inputs_still_split() {
        let same = vec![cube(Vec3::ONE); 100];
        check(&same, &Bvh::build(&same, 4), 4);
        // Exponentially spaced centers defeat the binned heuristic.
        let spread: Vec<Aabb> = (0..120).map(|i| cube(Vec3::X * 1.5f32.powi(i))).collect();
        check(&spread, &Bvh::build(&spread, 2), 2);
        assert!(Bvh::build(&[], 4).nodes.is_empty());
    }
}
