//! Finding the way for things that walk: a grid of where there is room to
//! stand, sampled from the physics world, and shortest paths across it.
//!
//! The grid is a snapshot of colliders and static bodies at the time it is
//! built. Characters, sensors and moving bodies are left out, so rebuild it if
//! the level itself changes.

use crate::scene::{Scene, SceneError};
use glam::{Vec2, Vec3};
use rapier3d::prelude as rapier;
use rapier3d::prelude::{Pose, SharedShape};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};

/// Enough for a square kilometer at one meter a cell.
const MAX_CELLS: usize = 1 << 20;
const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug)]
pub struct NavOptions {
    /// The volume to cover. Ground is looked for downward from `max.y`, so keep
    /// it below any roof that should not count.
    pub min: Vec3,
    pub max: Vec3,
    /// Spacing of the grid.
    pub cell_size: f32,
    /// How far a walker's middle stays from walls.
    pub radius: f32,
    /// The room a walker needs above the ground.
    pub height: f32,
    /// The tallest step between neighboring cells.
    pub step_height: f32,
    /// Steepest walkable slope, in radians.
    pub max_slope: f32,
    /// If given, only ground that can be walked to from here is kept.
    pub reachable_from: Option<Vec3>,
}

impl Default for NavOptions {
    fn default() -> Self {
        Self {
            min: Vec3::new(-50.0, -10.0, -50.0),
            max: Vec3::new(50.0, 20.0, 50.0),
            cell_size: 0.5,
            radius: 0.5,
            height: 1.8,
            step_height: 0.4,
            max_slope: 50f32.to_radians(),
            reachable_from: None,
        }
    }
}

/// A solid thing that the grid is sampled from.
struct Obstacle {
    shape: SharedShape,
    pose: Pose,
    min: Vec3,
    max: Vec3,
}

#[derive(Clone, Copy, PartialEq)]
struct Open {
    estimate: f32,
    cell: u32,
}

impl Eq for Open {}

impl Ord for Open {
    /// Reversed, so that the heap gives the smallest estimate first.
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .estimate
            .total_cmp(&self.estimate)
            .then_with(|| other.cell.cmp(&self.cell))
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub struct NavGrid {
    origin: Vec2,
    cell: f32,
    step_height: f32,
    width: usize,
    depth: usize,
    /// Ground height of each cell, or `NaN` where nothing can stand.
    heights: Vec<f32>,
    // Scratch space for searches, valid where `visit` matches `search`.
    cost: Vec<f32>,
    came_from: Vec<u32>,
    visit: Vec<u32>,
    search: u32,
}

impl NavGrid {
    /// Samples the scene's colliders and static bodies.
    pub fn build(scene: &Scene, options: NavOptions) -> Result<Self, SceneError> {
        let bad = |why| Err(SceneError::BadShape(why));
        let o = options;
        let finite = o.min.is_finite() && o.max.is_finite();
        if !finite || !o.min.cmplt(o.max).all() {
            return bad("a navigation volume needs min below max");
        }
        let sizes = [o.cell_size, o.radius, o.height];
        if !sizes.iter().all(|v| v.is_finite() && *v > 0.0) {
            return bad("navigation cell size, radius and height must be positive");
        }
        if !(o.step_height.is_finite() && o.step_height >= 0.0 && o.step_height < o.height) {
            return bad("the navigation step height must be between 0 and the height");
        }
        let span = (o.max - o.min) / o.cell_size;
        let (width, depth) = (span.x.ceil() as usize, span.z.ceil() as usize);
        if width.saturating_mul(depth) > MAX_CELLS {
            return bad("the navigation grid is too fine for so large a volume");
        }
        let obstacles = obstacles(scene);
        let count = width * depth;
        let mut grid = Self {
            origin: Vec2::new(o.min.x, o.min.z),
            cell: o.cell_size,
            step_height: o.step_height,
            width,
            depth,
            heights: vec![f32::NAN; count],
            cost: vec![0.0; count],
            came_from: vec![NONE; count],
            visit: vec![0; count],
            search: 0,
        };

        // The highest surface in each cell, and whether it is flat enough.
        let mut tops = vec![(f32::NEG_INFINITY, false); count];
        let flat = o.max_slope.cos() - 1e-3;
        for obstacle in &obstacles {
            for index in grid.cells_over(obstacle.min, obstacle.max, 0.0) {
                let at = grid.center(index);
                let ray = rapier::Ray::new(Vec3::new(at.x, o.max.y, at.y), Vec3::NEG_Y);
                let hit = rapier::RayCast::cast_ray_and_get_normal(
                    &*obstacle.shape,
                    &obstacle.pose,
                    &ray,
                    o.max.y - o.min.y,
                    true,
                );
                if let Some(hit) = hit {
                    let height = o.max.y - hit.time_of_impact;
                    if height > tops[index].0 {
                        tops[index] = (height, hit.normal.y.abs() >= flat);
                    }
                }
            }
        }
        for (height, (top, level)) in grid.heights.iter_mut().zip(&tops) {
            if *level {
                *height = *top;
            }
        }

        // Take away the cells without room to stand. What is lower than a step
        // is walked onto rather than into.
        let body = SharedShape::cylinder((o.height - o.step_height) * 0.5, o.radius);
        let middle = o.step_height + (o.height - o.step_height) * 0.5;
        for obstacle in &obstacles {
            for index in grid.cells_over(obstacle.min, obstacle.max, o.radius) {
                let ground = grid.heights[index];
                if ground.is_nan() {
                    continue;
                }
                let at = grid.center(index);
                let center = Vec3::new(at.x, ground + middle, at.y);
                let reach = Vec3::new(o.radius, (o.height - o.step_height) * 0.5, o.radius);
                let apart = (center - reach).cmpgt(obstacle.max).any()
                    || (center + reach).cmplt(obstacle.min).any();
                if apart {
                    continue;
                }
                let touching = rapier3d::parry::query::intersection_test(
                    &Pose::from_translation(center),
                    &*body,
                    &obstacle.pose,
                    &*obstacle.shape,
                );
                if touching.is_ok_and(|hit| hit.intersecting) {
                    grid.heights[index] = f32::NAN;
                }
            }
        }

        if let Some(seed) = o.reachable_from {
            grid.keep_reachable(seed);
        }
        Ok(grid)
    }

    /// Cells whose middles lie within `margin` of a box, seen from above.
    fn cells_over(&self, min: Vec3, max: Vec3, margin: f32) -> impl Iterator<Item = usize> {
        let along = |low: f32, high: f32, origin: f32, count: usize| {
            let first = ((low - margin - origin) / self.cell - 0.5).ceil().max(0.0) as usize;
            let end = ((high + margin - origin) / self.cell - 0.5).floor() + 1.0;
            first..(end.max(0.0) as usize).min(count)
        };
        let columns = along(min.x, max.x, self.origin.x, self.width);
        let rows = along(min.z, max.z, self.origin.y, self.depth);
        let width = self.width;
        rows.flat_map(move |row| columns.clone().map(move |column| row * width + column))
    }

    fn center(&self, index: usize) -> Vec2 {
        let cell = Vec2::new((index % self.width) as f32, (index / self.width) as f32);
        self.origin + (cell + 0.5) * self.cell
    }

    fn position(&self, index: usize) -> Vec3 {
        let at = self.center(index);
        Vec3::new(at.x, self.heights[index], at.y)
    }

    fn cell_at(&self, x: f32, z: f32) -> Option<usize> {
        let column = ((x - self.origin.x) / self.cell).floor();
        let row = ((z - self.origin.y) / self.cell).floor();
        let inside =
            column >= 0.0 && row >= 0.0 && column < self.width as f32 && row < self.depth as f32;
        inside.then(|| row as usize * self.width + column as usize)
    }

    fn open(&self, index: usize) -> bool {
        !self.heights[index].is_nan()
    }

    /// Whether a walker can go straight between two neighboring cells.
    fn joined(&self, a: usize, b: usize) -> bool {
        if !self.open(b) || (self.heights[a] - self.heights[b]).abs() > self.step_height + 1e-4 {
            return false;
        }
        let (ax, az) = (a % self.width, a / self.width);
        let (bx, bz) = (b % self.width, b / self.width);
        // A diagonal must not cut a corner.
        ax == bx || az == bz || (self.open(az * self.width + bx) && self.open(bz * self.width + ax))
    }

    fn neighbors(&self, index: usize) -> impl Iterator<Item = (usize, f32)> + '_ {
        let (x, z) = ((index % self.width) as isize, (index / self.width) as isize);
        const STEPS: [(isize, isize); 8] = [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ];
        STEPS.iter().filter_map(move |&(dx, dz)| {
            let (nx, nz) = (x + dx, z + dz);
            if nx < 0 || nz < 0 || nx >= self.width as isize || nz >= self.depth as isize {
                return None;
            }
            let next = nz as usize * self.width + nx as usize;
            let length = if dx != 0 && dz != 0 {
                std::f32::consts::SQRT_2
            } else {
                1.0
            };
            self.joined(index, next).then_some((next, length))
        })
    }

    /// The walkable cell nearest to a point, no further than `reach` across the
    /// ground.
    fn nearest_cell(&self, point: Vec3, reach: f32) -> Option<usize> {
        if !point.is_finite() || !reach.is_finite() || reach < 0.0 {
            return None;
        }
        if let Some(here) = self.cell_at(point.x, point.z).filter(|&i| self.open(i)) {
            return Some(here);
        }
        let margin = Vec3::new(reach, 0.0, reach);
        let flat = Vec2::new(point.x, point.z);
        self.cells_over(point - margin, point + margin, 0.0)
            .filter(|&i| self.open(i))
            .map(|i| {
                let across = self.center(i).distance(flat);
                // Between levels, the one at about the right height wins.
                (i, across, across + (self.heights[i] - point.y).abs())
            })
            .filter(|&(_, across, _)| across <= reach)
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(i, ..)| i)
    }

    fn keep_reachable(&mut self, seed: Vec3) {
        let mut reached = vec![false; self.heights.len()];
        if let Some(start) = self.nearest_cell(seed, self.cell * 8.0) {
            reached[start] = true;
            let mut queue = VecDeque::from([start]);
            while let Some(index) = queue.pop_front() {
                for (next, _) in self.neighbors(index) {
                    if !reached[next] {
                        reached[next] = true;
                        queue.push_back(next);
                    }
                }
            }
        }
        for (height, reached) in self.heights.iter_mut().zip(reached) {
            if !reached {
                *height = f32::NAN;
            }
        }
    }

    /// Where a walker would stand at, or within `reach` of, a point.
    pub fn nearest(&self, point: Vec3, reach: f32) -> Option<Vec3> {
        let index = self.nearest_cell(point, reach)?;
        let here = self.cell_at(point.x, point.z) == Some(index);
        Some(if here {
            Vec3::new(point.x, self.heights[index], point.z)
        } else {
            self.position(index)
        })
    }

    /// Whether the straight line between two points stays on walkable ground.
    pub fn is_clear(&self, from: Vec3, to: Vec3) -> bool {
        let (Some(mut at), Some(end)) = (self.cell_at(from.x, from.z), self.cell_at(to.x, to.z))
        else {
            return false;
        };
        if !self.open(at) {
            return false;
        }
        let start = Vec2::new(from.x, from.z);
        let along = Vec2::new(to.x, to.z) - start;
        let samples = (along.length() / (self.cell * 0.2)).ceil().max(1.0) as usize;
        for i in 1..=samples {
            let point = start + along * (i as f32 / samples as f32);
            let Some(next) = self.cell_at(point.x, point.y) else {
                return false;
            };
            if next != at {
                if !self.joined(at, next) {
                    return false;
                }
                at = next;
            }
        }
        at == end
    }

    /// Cells from `start` to `goal`, by A*.
    fn search(&mut self, start: usize, goal: usize) -> Option<Vec<usize>> {
        self.search = self.search.wrapping_add(1);
        if self.search == 0 {
            self.visit.fill(0);
            self.search = 1;
        }
        let target = self.center(goal);
        let cell = self.cell;
        // The length of an eight way route with nothing in it.
        let estimate = |at: Vec2| {
            let d = (at - target).abs() / cell;
            d.max_element() + (std::f32::consts::SQRT_2 - 1.0) * d.min_element()
        };
        self.visit[start] = self.search;
        self.cost[start] = 0.0;
        self.came_from[start] = NONE;
        let mut open = BinaryHeap::from([Open {
            estimate: estimate(self.center(start)),
            cell: start as u32,
        }]);
        while let Some(Open {
            estimate: queued,
            cell: index,
        }) = open.pop()
        {
            let index = index as usize;
            if index == goal {
                let mut route = vec![goal];
                let mut at = goal;
                while self.came_from[at] != NONE {
                    at = self.came_from[at] as usize;
                    route.push(at);
                }
                route.reverse();
                return Some(route);
            }
            // Passed over if a shorter way here was found after it was queued.
            if queued > self.cost[index] + estimate(self.center(index)) + 1e-3 {
                continue;
            }
            let mut found = [(0usize, 0.0f32); 8];
            let mut count = 0;
            for next in self.neighbors(index) {
                found[count] = next;
                count += 1;
            }
            for &(next, length) in &found[..count] {
                let cost = self.cost[index] + length;
                if self.visit[next] != self.search || cost < self.cost[next] {
                    self.visit[next] = self.search;
                    self.cost[next] = cost;
                    self.came_from[next] = index as u32;
                    open.push(Open {
                        estimate: cost + estimate(self.center(next)),
                        cell: next as u32,
                    });
                }
            }
        }
        None
    }

    /// The corners of a short way from `from` to `to`, not including the start.
    /// Either end may be up to `reach` off walkable ground. `None` if there is
    /// no way.
    pub fn find_path(&mut self, from: Vec3, to: Vec3, reach: f32) -> Option<Vec<Vec3>> {
        let start = self.nearest_cell(from, reach)?;
        let goal = self.nearest_cell(to, reach)?;
        let route = self.search(start, goal)?;
        let mut points: Vec<Vec3> = route.iter().map(|&i| self.position(i)).collect();
        // The exact ends, where they are on the cells found for them.
        if self.cell_at(from.x, from.z) == Some(start) {
            points[0] = Vec3::new(from.x, self.heights[start], from.z);
        }
        if self.cell_at(to.x, to.z) == Some(goal) {
            let end = Vec3::new(to.x, self.heights[goal], to.z);
            if points.len() == 1 {
                points.push(end);
            } else {
                *points.last_mut()? = end;
            }
        }

        // Cut every corner that can be walked straight past.
        let mut path = Vec::new();
        let mut anchor = 0;
        while anchor + 1 < points.len() {
            let mut furthest = anchor + 1;
            while furthest + 1 < points.len() && self.is_clear(points[anchor], points[furthest + 1])
            {
                furthest += 1;
            }
            path.push(points[furthest]);
            anchor = furthest;
        }
        // Starting off the grid, the way back onto it comes first.
        if self.cell_at(from.x, from.z) != Some(start) {
            path.insert(0, points[0]);
        }
        Some(path)
    }
}

/// Everything that stands still and is solid.
fn obstacles(scene: &Scene) -> Vec<Obstacle> {
    let physics = &scene.physics;
    let solids = physics.solids.iter().map(|(&id, s)| (id, s.collider));
    let fixed = physics.bodies.iter().filter_map(|(&id, body)| {
        let rigid = physics.world.bodies.get(body.handle)?;
        rigid.is_fixed().then_some((id, body.collider))
    });
    solids
        .chain(fixed)
        .filter_map(|(id, handle)| {
            let collider = physics.world.colliders.get(handle)?;
            if collider.is_sensor() {
                return None;
            }
            let (pose, _) = crate::physics::split(scene.world_matrix(id).ok()?)?;
            let shape = collider.shared_shape().clone();
            let bounds = shape.compute_aabb(&pose);
            Some(Obstacle {
                shape,
                pose,
                min: bounds.mins,
                max: bounds.maxs,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Geometry;
    use crate::physics::{BodyKind, BodyOptions, Shape};

    fn block(scene: &mut Scene, center: Vec3, half: Vec3) -> u32 {
        let id = scene.spawn();
        scene.entity_mut(id).unwrap().transform.position = center;
        let shape = Shape::Box { half_extents: half };
        scene
            .set_body(id, BodyOptions::new(BodyKind::Static, shape))
            .unwrap();
        id
    }

    /// A 20 by 20 floor with its top at 0.
    fn floor() -> Scene {
        let mut scene = Scene::new();
        block(
            &mut scene,
            Vec3::new(0.0, -0.5, 0.0),
            Vec3::new(10.0, 0.5, 10.0),
        );
        scene
    }

    fn options() -> NavOptions {
        NavOptions {
            min: Vec3::new(-12.0, -2.0, -12.0),
            max: Vec3::new(12.0, 10.0, 12.0),
            cell_size: 0.5,
            radius: 0.4,
            height: 1.6,
            step_height: 0.3,
            ..NavOptions::default()
        }
    }

    fn at(x: f32, z: f32) -> Vec3 {
        Vec3::new(x, 0.0, z)
    }

    fn length(from: Vec3, path: &[Vec3]) -> f32 {
        let mut last = from;
        path.iter().fold(0.0, |sum, &p| {
            let step = last.distance(p);
            last = p;
            sum + step
        })
    }

    #[test]
    fn open_ground_is_crossed_in_a_straight_line() {
        let scene = floor();
        let mut grid = NavGrid::build(&scene, options()).unwrap();
        let path = grid.find_path(at(-7.0, -3.0), at(6.0, 5.0), 1.0).unwrap();
        assert_eq!(path.len(), 1, "{path:?}");
        assert!(path[0].abs_diff_eq(at(6.0, 5.0), 1e-3));
    }

    #[test]
    fn a_wall_is_walked_around_at_a_distance() {
        let mut scene = floor();
        // Across the middle, open at the +Z end.
        block(
            &mut scene,
            Vec3::new(0.0, 1.0, -2.0),
            Vec3::new(0.2, 1.0, 8.0),
        );
        let mut grid = NavGrid::build(&scene, options()).unwrap();
        let (from, to) = (at(-5.0, -4.0), at(5.0, -4.0));
        assert!(!grid.is_clear(from, to));
        let path = grid.find_path(from, to, 1.0).unwrap();
        assert!(path.iter().any(|p| p.z > 6.0), "{path:?}");
        assert!(length(from, &path) < 30.0);
        let mut last = from;
        for &p in &path {
            assert!(grid.is_clear(last, p), "{last} to {p}");
            last = p;
        }
        // No cell within the walker's radius of the wall is used.
        assert!(grid.nearest(at(0.4, 0.0), 0.0).is_none());
    }

    #[test]
    fn a_mesh_collider_blocks_the_way() {
        let mut scene = floor();
        let outline = [
            Vec2::new(-2.0, -2.0),
            Vec2::new(2.0, -2.0),
            Vec2::new(2.0, 2.0),
            Vec2::new(-2.0, 2.0),
        ];
        let mesh = scene
            .meshes
            .insert(Geometry::prism(&outline, 3.0, true, false).unwrap());
        let id = scene.spawn();
        scene.set_collider(id, Some(mesh)).unwrap();
        let mut options = options();
        options.reachable_from = Some(at(-8.0, 0.0));
        let mut grid = NavGrid::build(&scene, options).unwrap();
        let path = grid.find_path(at(-6.0, 0.0), at(6.0, 0.0), 1.0).unwrap();
        assert!(path.iter().any(|p| p.z.abs() > 2.0), "{path:?}");
        // The inside of the hollow shape cannot be walked to, so is not kept.
        assert!(grid.nearest(at(0.0, 0.0), 0.5).is_none());
    }

    #[test]
    fn unreachable_places_have_no_path() {
        let mut scene = floor();
        block(
            &mut scene,
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.3, 1.0, 11.0),
        );
        let mut grid = NavGrid::build(&scene, options()).unwrap();
        assert!(grid.find_path(at(-5.0, 0.0), at(5.0, 0.0), 1.0).is_none());
        // Off the floor altogether.
        assert!(grid.find_path(at(-5.0, 0.0), at(-30.0, 0.0), 1.0).is_none());
    }

    #[test]
    fn low_steps_are_climbed_and_high_ledges_are_not() {
        let mut scene = floor();
        block(
            &mut scene,
            Vec3::new(4.0, 0.1, 0.0),
            Vec3::new(2.0, 0.1, 2.0),
        );
        block(
            &mut scene,
            Vec3::new(-4.0, 0.75, 0.0),
            Vec3::new(2.0, 0.75, 2.0),
        );
        let mut options = options();
        options.reachable_from = Some(at(0.0, 5.0));
        let mut grid = NavGrid::build(&scene, options).unwrap();
        let up = grid.find_path(at(0.0, 0.0), at(4.0, 0.0), 0.5).unwrap();
        assert!((up.last().unwrap().y - 0.2).abs() < 1e-3);
        assert!(grid.nearest(at(-4.0, 0.0), 0.5).is_none());
    }

    #[test]
    fn ends_off_the_ground_are_brought_onto_it() {
        let mut scene = floor();
        block(
            &mut scene,
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, 1.0, 1.0),
        );
        // Without a seed, the top of the block would count as ground too.
        let mut options = options();
        options.reachable_from = Some(at(-8.0, 0.0));
        let mut grid = NavGrid::build(&scene, options).unwrap();
        let near = grid.nearest(at(0.9, 0.0), 2.0).unwrap();
        assert!(near.x > 1.3 && near.y.abs() < 1e-3, "{near}");
        let path = grid.find_path(at(-5.0, 0.0), at(0.9, 0.0), 2.0).unwrap();
        assert!(path.last().unwrap().abs_diff_eq(near, 1.5));
        assert!(grid.nearest(at(0.0, 0.0), 0.5).is_none());
    }

    #[test]
    fn characters_and_sensors_are_not_obstacles() {
        let mut scene = floor();
        let sensor = block(&mut scene, Vec3::new(3.0, 1.0, 0.0), Vec3::ONE);
        let mut options_ = BodyOptions::new(BodyKind::Static, Shape::Sphere { radius: 1.0 });
        options_.sensor = true;
        scene.set_body(sensor, options_).unwrap();
        let walker = scene.spawn();
        scene
            .add_character(walker, crate::character::Character::new(0.5, 1.6))
            .unwrap();
        let grid = NavGrid::build(&scene, options()).unwrap();
        assert!(grid.nearest(at(3.0, 0.0), 0.0).is_some());
        assert!(grid.nearest(at(0.0, 0.0), 0.0).is_some());
    }

    #[test]
    fn nonsense_options_are_refused() {
        let scene = Scene::new();
        for change in [
            |o: &mut NavOptions| o.cell_size = 0.0,
            |o: &mut NavOptions| o.cell_size = 1e-4,
            |o: &mut NavOptions| o.max = o.min,
            |o: &mut NavOptions| o.radius = f32::NAN,
            |o: &mut NavOptions| o.step_height = 9.0,
        ] {
            let mut bad = options();
            change(&mut bad);
            assert!(NavGrid::build(&scene, bad).is_err());
        }
    }
}
