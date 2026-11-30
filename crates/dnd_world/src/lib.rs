//! World data, collision, line of sight and pathfinding. No Bevy dependency,
//! so the server can use it directly and it can be unit tested.

pub mod obstacles;

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

/// One tile = 5 feet, matching D&D's grid.
pub const TILE_SIZE: f32 = 32.0;

/// Longest distance moved in one collision step. Prevents tunneling through
/// thin walls on a slow frame.
const MAX_SUBSTEP: f32 = 8.0;
/// Gap left between an actor and a wall after snapping.
const SKIN: f32 = 0.01;
/// Edge-touching is not overlapping.
const EPS: f32 = 0.001;

const NEIGHBORS: [(i32, i32); 8] = [
    (1, 0), (-1, 0), (0, 1), (0, -1),
    (1, 1), (1, -1), (-1, 1), (-1, -1),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TileKind {
    Grass,
    Path,
    Water,
    Wall,
}

impl TileKind {
    pub const ALL: [TileKind; 4] = [
        TileKind::Grass,
        TileKind::Path,
        TileKind::Water,
        TileKind::Wall,
    ];

    pub fn blocks_movement(self) -> bool {
        matches!(self, TileKind::Water | TileKind::Wall)
    }

    pub fn blocks_sight(self) -> bool {
        matches!(self, TileKind::Wall)
    }
}

pub struct TileMap {
    pub width: usize,
    pub height: usize,
    pub tiles: Vec<TileKind>,
    /// Tiles blocked by obstacles (an uncleared barrier, a closed door), on top of the terrain.
    pub extra_blocked: HashSet<(i32, i32)>,
    /// Tiles that block sight because of obstacles (a closed door).
    pub extra_opaque: HashSet<(i32, i32)>,
}

impl TileMap {
    /// Placeholder map; real maps will load from RON files in campaigns/.
    pub fn demo() -> Self {
        let (width, height) = (48usize, 32usize);
        let mut tiles = vec![TileKind::Grass; width * height];
        for y in 0..height {
            for x in 0..width {
                tiles[y * width + x] = if x == 0 || y == 0 || x == width - 1 || y == height - 1 {
                    TileKind::Wall
                } else if (14..20).contains(&x) && (18..23).contains(&y) {
                    TileKind::Water
                } else if x == 32 && y != 15 {
                    TileKind::Wall // a long wall with a single gap on the path row
                } else if (5..=10).contains(&x)
                    && (22..=27).contains(&y)
                    && (x == 5 || x == 10 || y == 22 || y == 27)
                    && !(x == 7 && y == 22)
                {
                    TileKind::Wall // a small hut; its door goes in the gap at (7, 22)
                } else if y == 15 {
                    TileKind::Path
                } else {
                    TileKind::Grass
                };
            }
        }
        Self {
            width,
            height,
            tiles,
            extra_blocked: HashSet::new(),
            extra_opaque: HashSet::new(),
        }
    }

    // ---- coordinates -------------------------------------------------

    /// World position of a tile's center. The map is centered on the origin.
    pub fn tile_center(&self, col: i32, row: i32) -> (f32, f32) {
        (
            (col as f32 - self.width as f32 / 2.0 + 0.5) * TILE_SIZE,
            (row as f32 - self.height as f32 / 2.0 + 0.5) * TILE_SIZE,
        )
    }

    pub fn tile_to_world(&self, x: usize, y: usize) -> (f32, f32) {
        self.tile_center(x as i32, y as i32)
    }

    /// The (col, row) containing a world position. May be off-map.
    pub fn world_to_tile(&self, wx: f32, wy: f32) -> (i32, i32) {
        (self.col(wx), self.row(wy))
    }

    fn col(&self, wx: f32) -> i32 {
        (wx / TILE_SIZE + self.width as f32 / 2.0).floor() as i32
    }

    fn row(&self, wy: f32) -> i32 {
        (wy / TILE_SIZE + self.height as f32 / 2.0).floor() as i32
    }

    /// World x of a column's left edge.
    fn col_edge(&self, col: i32) -> f32 {
        (col as f32 - self.width as f32 / 2.0) * TILE_SIZE
    }

    /// World y of a row's bottom edge.
    fn row_edge(&self, row: i32) -> f32 {
        (row as f32 - self.height as f32 / 2.0) * TILE_SIZE
    }

    // ---- queries -----------------------------------------------------

    pub fn tile_at(&self, col: i32, row: i32) -> Option<TileKind> {
        if col < 0 || row < 0 || col >= self.width as i32 || row >= self.height as i32 {
            return None;
        }
        Some(self.tiles[row as usize * self.width + col as usize])
    }

    /// Off-map counts as blocked.
    pub fn blocked_at(&self, col: i32, row: i32) -> bool {
        self.extra_blocked.contains(&(col, row))
            || self.tile_at(col, row).map_or(true, |k| k.blocks_movement())
    }

    /// Off-map counts as opaque.
    pub fn blocks_sight_at(&self, col: i32, row: i32) -> bool {
        self.extra_opaque.contains(&(col, row))
            || self.tile_at(col, row).map_or(true, |k| k.blocks_sight())
    }

    /// Does a square of half-size `half` centered at (cx, cy) overlap a blocking tile?
    pub fn box_blocked(&self, cx: f32, cy: f32, half: f32) -> bool {
        let (c0, c1) = (self.col(cx - half + EPS), self.col(cx + half - EPS));
        let (r0, r1) = (self.row(cy - half + EPS), self.row(cy + half - EPS));
        (r0..=r1).any(|r| (c0..=c1).any(|c| self.blocked_at(c, r)))
    }

    /// Can `a` see `b`? Walks the straight line between them; opaque tiles in
    /// between block it. The tiles at either end never block, so you can look
    /// at a wall you are standing next to.
    pub fn line_of_sight(&self, a: (f32, f32), b: (f32, f32)) -> bool {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let dist = (dx * dx + dy * dy).sqrt();
        let (start, end) = (self.world_to_tile(a.0, a.1), self.world_to_tile(b.0, b.1));
        let steps = (dist / (TILE_SIZE / 4.0)).ceil().max(1.0) as i32;
        for i in 1..steps {
            let t = i as f32 / steps as f32;
            let tile = self.world_to_tile(a.0 + dx * t, a.1 + dy * t);
            if tile == start || tile == end {
                continue;
            }
            if self.blocks_sight_at(tile.0, tile.1) {
                return false;
            }
        }
        true
    }

    // ---- collision ---------------------------------------------------

    /// Move a square actor by `delta`, stopping flush against blocking tiles
    /// and sliding along them. Returns the new position.
    pub fn move_with_collision(
        &self,
        pos: (f32, f32),
        delta: (f32, f32),
        half: f32,
    ) -> (f32, f32) {
        let longest = delta.0.abs().max(delta.1.abs());
        let steps = (longest / MAX_SUBSTEP).ceil().max(1.0) as u32;
        let (sx, sy) = (delta.0 / steps as f32, delta.1 / steps as f32);
        let (mut x, mut y) = pos;
        for _ in 0..steps {
            x = self.slide_x(x, y, sx, half);
            y = self.slide_y(x, y, sy, half);
        }
        (x, y)
    }

    fn slide_x(&self, x: f32, y: f32, dx: f32, half: f32) -> f32 {
        if dx == 0.0 {
            return x;
        }
        let nx = x + dx;
        if !self.box_blocked(nx, y, half) {
            return nx;
        }
        if dx > 0.0 {
            let col = self.col(nx + half);
            (self.col_edge(col) - half - SKIN).max(x)
        } else {
            let col = self.col(nx - half);
            (self.col_edge(col + 1) + half + SKIN).min(x)
        }
    }

    fn slide_y(&self, x: f32, y: f32, dy: f32, half: f32) -> f32 {
        if dy == 0.0 {
            return y;
        }
        let ny = y + dy;
        if !self.box_blocked(x, ny, half) {
            return ny;
        }
        if dy > 0.0 {
            let row = self.row(ny + half);
            (self.row_edge(row) - half - SKIN).max(y)
        } else {
            let row = self.row(ny - half);
            (self.row_edge(row + 1) + half + SKIN).min(y)
        }
    }

    // ---- pathfinding -------------------------------------------------

    /// A* over tiles, 8 directions, no cutting corners.
    ///
    /// `avoid(col, row)` marks extra tiles to route around. The server passes
    /// what each player knows about (for example, detected traps).
    ///
    /// Returns tile-center waypoints. The first is the center of the start
    /// tile (the actor snaps to it), the last is the center of the goal tile.
    /// None if the goal is blocked or unreachable.
    pub fn find_path(
        &self,
        start: (f32, f32),
        goal: (f32, f32),
        avoid: impl Fn(i32, i32) -> bool,
    ) -> Option<Vec<(f32, f32)>> {
        let start_t = self.world_to_tile(start.0, start.1);
        let goal_t = self.world_to_tile(goal.0, goal.1);
        let passable = |c: i32, r: i32| !self.blocked_at(c, r) && !avoid(c, r);
        if !passable(goal_t.0, goal_t.1) {
            return None;
        }

        // Octile distance: 10 per straight step, 14 per diagonal step.
        let heuristic = |c: i32, r: i32| -> i32 {
            let dx = (c - goal_t.0).abs();
            let dy = (r - goal_t.1).abs();
            10 * (dx + dy) - 6 * dx.min(dy)
        };

        let mut open = BinaryHeap::new();
        let mut best: HashMap<(i32, i32), i32> = HashMap::new();
        let mut came: HashMap<(i32, i32), (i32, i32)> = HashMap::new();
        best.insert(start_t, 0);
        open.push(Reverse((heuristic(start_t.0, start_t.1), 0, start_t)));

        while let Some(Reverse((_, g, cur))) = open.pop() {
            if cur == goal_t {
                let mut cells = vec![cur];
                let mut at = cur;
                while let Some(&prev) = came.get(&at) {
                    cells.push(prev);
                    at = prev;
                }
                cells.reverse();
                return Some(cells.into_iter().map(|(c, r)| self.tile_center(c, r)).collect());
            }
            if g > *best.get(&cur).unwrap_or(&i32::MAX) {
                continue; // stale queue entry
            }
            for (dc, dr) in NEIGHBORS {
                let next = (cur.0 + dc, cur.1 + dr);
                if !passable(next.0, next.1) {
                    continue;
                }
                let diagonal = dc != 0 && dr != 0;
                if diagonal && (!passable(cur.0 + dc, cur.1) || !passable(cur.0, cur.1 + dr)) {
                    continue; // would cut a corner
                }
                let ng = g + if diagonal { 14 } else { 10 };
                if ng < *best.get(&next).unwrap_or(&i32::MAX) {
                    best.insert(next, ng);
                    came.insert(next, cur);
                    open.push(Reverse((ng + heuristic(next.0, next.1), ng, next)));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF: f32 = 12.0;

    #[test]
    fn spawn_points_are_free() {
        let map = TileMap::demo();
        assert!(!map.box_blocked(-60.0, 0.0, HALF));
        assert!(!map.box_blocked(60.0, 0.0, HALF));
    }

    #[test]
    fn stops_flush_against_wall() {
        let map = TileMap::demo();
        // Left wall's inner face is at x = -736
        let (x, y) = map.move_with_collision((-700.0, 100.0), (-100.0, 0.0), HALF);
        assert!((x - (-724.0)).abs() < 0.05, "x = {x}");
        assert_eq!(y, 100.0);
    }

    #[test]
    fn slides_along_wall() {
        let map = TileMap::demo();
        let (x, y) = map.move_with_collision((-700.0, 100.0), (-100.0, 20.0), HALF);
        assert!((x - (-724.0)).abs() < 0.05, "x = {x}");
        assert!((y - 120.0).abs() < 0.05, "y = {y}");
    }

    #[test]
    fn huge_step_cannot_tunnel() {
        let map = TileMap::demo();
        let (x, _) = map.move_with_collision((-700.0, 100.0), (-2000.0, 0.0), HALF);
        assert!(x > -736.0, "x = {x}");
    }

    #[test]
    fn water_blocks() {
        let map = TileMap::demo();
        // Pond spans x -320..-128, y 64..224 (cols 14..20, rows 18..23)
        let (_, y) = map.move_with_collision((-200.0, 0.0), (0.0, 200.0), HALF);
        assert!(y < 64.0, "y = {y}");
    }

    #[test]
    fn path_starts_and_ends_on_tile_centers() {
        let map = TileMap::demo();
        let path = map.find_path((-60.0, 0.0), (200.0, 0.0), |_, _| false).unwrap();
        assert_eq!(path.first(), Some(&(-48.0, 16.0)));
        assert_eq!(path.last(), Some(&(208.0, 16.0)));
    }

    #[test]
    fn no_path_into_water() {
        let map = TileMap::demo();
        assert!(map.find_path((-60.0, 0.0), (-200.0, 144.0), |_, _| false).is_none());
    }

    #[test]
    fn path_goes_around_pond() {
        let map = TileMap::demo();
        let path = map.find_path((-400.0, 144.0), (-48.0, 144.0), |_, _| false).unwrap();
        for (x, y) in path {
            let (c, r) = map.world_to_tile(x, y);
            assert!(!map.blocked_at(c, r), "waypoint on blocked tile ({c}, {r})");
        }
    }

    #[test]
    fn avoid_closure_is_respected() {
        let map = TileMap::demo();
        // A full-height avoided column makes the goal unreachable.
        assert!(map.find_path((-60.0, 0.0), (200.0, 0.0), |c, _| c == 24).is_none());
        // A single avoided tile is routed around.
        let path = map
            .find_path((-60.0, 0.0), (200.0, 0.0), |c, r| c == 24 && r == 16)
            .unwrap();
        for (x, y) in path {
            assert_ne!(map.world_to_tile(x, y), (24, 16));
        }
    }

    #[test]
    fn walls_block_sight_but_the_gap_does_not() {
        let map = TileMap::demo();
        assert!(!map.line_of_sight(map.tile_center(30, 10), map.tile_center(34, 10)));
        assert!(map.line_of_sight(map.tile_center(30, 15), map.tile_center(34, 15)));
    }

    #[test]
    fn water_does_not_block_sight() {
        let map = TileMap::demo();
        assert!(map.line_of_sight(map.tile_center(12, 20), map.tile_center(22, 20)));
    }

    #[test]
    fn barrier_blocks_movement() {
        let mut map = TileMap::demo();
        let start = map.tile_center(30, 15);
        let (x, _) = map.move_with_collision(start, (100.0, 0.0), HALF);
        assert!(x > 256.0, "walks through the gap: x = {x}");
        map.extra_blocked.insert((32, 15));
        let (x, _) = map.move_with_collision(start, (100.0, 0.0), HALF);
        assert!(x < 256.0, "stopped by the barrier: x = {x}");
    }

    #[test]
    fn barrier_blocks_the_only_gap() {
        let mut map = TileMap::demo();
        let (from, to) = (map.tile_center(30, 15), map.tile_center(34, 15));
        assert!(map.find_path(from, to, |_, _| false).is_some());
        map.extra_blocked.insert((32, 15));
        assert!(map.find_path(from, to, |_, _| false).is_none());
    }
	#[test]
    fn closed_doors_block_sight() {
        let mut map = TileMap::demo();
        let (a, b) = (map.tile_center(30, 15), map.tile_center(34, 15));
        assert!(map.line_of_sight(a, b));
        map.extra_opaque.insert((32, 15));
        assert!(!map.line_of_sight(a, b));
    }
}
