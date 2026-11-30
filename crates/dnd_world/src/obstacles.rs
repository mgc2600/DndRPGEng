//! Traps, barriers and doors: pure data and rules, no graphics.
//!
//! The server holds the truth (`ObstacleSet`). Each player has their own
//! `Knowledge` of it, which decides what they see, what pathfinding avoids,
//! and what they are allowed to attempt.

use std::collections::HashSet;

use dnd_rules::skills::Skill;

use crate::{TileMap, TILE_SIZE};

/// Distance in tiles (1 tile = 5 ft) between two world points.
pub fn dist_tiles(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() / TILE_SIZE
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct ObstacleId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ObstacleKind {
    /// Springs when stepped on. Usually hidden.
    Trap,
    /// Blocks the way until dealt with. Usually in plain sight.
    Barrier,
    /// Blocks movement and sight while closed. Opens, closes and can be locked.
    Door,
    /// A chest or similar. Always blocks movement. Can be locked. Opening it
    /// hands over its contents (the game keeps those, not this crate).
    Container,
}

/// What a successful approach does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    /// Removes the obstacle: a trap is disarmed, a barrier is cleared.
    Clear,
    /// Shoves the obstacle one tile (5 ft) away from the actor.
    Push,
    /// Drags the obstacle one tile toward the actor, who steps back.
    Pull,
    /// The actor hops over the obstacle and lands on the far side. It stays.
    Leap,
    /// Unlocks a locked door. It stays closed.
    Unlock,
}

/// One way to deal with an obstacle: a skill check against a DC.
#[derive(Clone, Debug)]
pub struct Approach {
    /// What the player sees, for example "Push".
    pub label: String,
    pub skill: Skill,
    pub dc: i32,
    pub effect: Effect,
    /// A tool you must be carrying to try this, by name (for example "thieves' tools").
    pub tool: Option<String>,
}

impl Approach {
    pub fn new(label: &str, skill: Skill, dc: i32, effect: Effect) -> Self {
        Self { label: label.to_string(), skill, dc, effect, tool: None }
    }

    /// Require a tool for this approach.
    pub fn with_tool(mut self, tool: &str) -> Self {
        self.tool = Some(tool.to_string());
        self
    }
}

#[derive(Clone, Debug)]
pub struct Obstacle {
    pub id: ObstacleId,
    pub kind: ObstacleKind,
    pub name: String,
    pub tile: (i32, i32),
    /// Perception DC to notice it. None means it is in plain sight.
    pub detect_dc: Option<i32>,
    /// A trap that goes off when someone fails to disarm it.
    pub springs_on_fail: bool,
    pub approaches: Vec<Approach>,
    /// False once disarmed, cleared or sprung.
    pub active: bool,
    /// Doors only: is it standing open?
    pub open: bool,
    /// Doors only: is it locked? (A locked door is always closed.)
    pub locked: bool,
}

impl Obstacle {
    /// Does this player know what it is?
    pub fn known_to(&self, k: &Knowledge) -> bool {
        self.detect_dc.is_none() || k.known.contains(&self.id)
    }
}

/// What one player knows about hidden obstacles.
#[derive(Default, Clone, Debug)]
pub struct Knowledge {
    /// Hidden obstacles this player has identified.
    pub known: HashSet<ObstacleId>,
    /// Hidden obstacles passive Perception flagged as "something is here".
    pub sensed: HashSet<ObstacleId>,
}

/// Where things end up after a successful approach.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Shift {
    pub obstacle_to: Option<(i32, i32)>,
    pub actor_to: Option<(i32, i32)>,
}

/// The cardinal direction from the actor toward the obstacle: whichever axis
/// has the bigger gap, with ties going horizontal. (0, 0) if on the same tile.
pub fn facing(actor: (i32, i32), obstacle: (i32, i32)) -> (i32, i32) {
    let (dx, dy) = (obstacle.0 - actor.0, obstacle.1 - actor.1);
    if dx.abs() >= dy.abs() {
        (dx.signum(), 0)
    } else {
        (0, dy.signum())
    }
}

#[derive(Default, Clone, Debug)]
pub struct ObstacleSet {
    pub obstacles: Vec<Obstacle>,
}

impl ObstacleSet {
    pub fn get(&self, id: ObstacleId) -> Option<&Obstacle> {
        self.obstacles.iter().find(|o| o.id == id)
    }

    /// Mark an obstacle as disarmed, cleared or sprung.
    pub fn resolve(&mut self, id: ObstacleId) {
        if let Some(o) = self.obstacles.iter_mut().find(|o| o.id == id) {
            o.active = false;
        }
    }

    /// Relocate an obstacle (a pushed or pulled boulder).
    pub fn move_to(&mut self, id: ObstacleId, tile: (i32, i32)) {
        if let Some(o) = self.obstacles.iter_mut().find(|o| o.id == id) {
            o.tile = tile;
        }
    }

    /// Unlock a door. It stays closed.
    pub fn unlock(&mut self, id: ObstacleId) {
        if let Some(o) = self.obstacles.iter_mut().find(|o| o.id == id) {
            o.locked = false;
        }
    }

    /// Open or close a door. Returns whether it is open afterwards.
    /// A locked door won't budge, and a door can't close on someone standing in it.
    pub fn toggle_door(
        &mut self,
        id: ObstacleId,
        occupied: &[(i32, i32)],
    ) -> Result<bool, &'static str> {
        let Some(o) = self
            .obstacles
            .iter_mut()
            .find(|o| o.id == id && o.kind == ObstacleKind::Door)
        else {
            return Err("That isn't a door.");
        };
        if o.locked {
            return Err("It's locked.");
        }
        if o.open {
            if occupied.contains(&o.tile) {
                return Err("Something is in the way.");
            }
            o.open = false;
        } else {
            o.open = true;
        }
        Ok(o.open)
    }

    /// Open a container. Fails if it is locked, or already opened (and emptied).
    pub fn open_container(&mut self, id: ObstacleId) -> Result<(), &'static str> {
        let Some(o) = self
            .obstacles
            .iter_mut()
            .find(|o| o.id == id && o.kind == ObstacleKind::Container)
        else {
            return Err("That isn't a container.");
        };
        if o.locked {
            return Err("It's locked.");
        }
        if o.open {
            return Err("It's empty.");
        }
        o.open = true;
        Ok(())
    }

    /// Rebuild which map tiles are blocked or opaque because of obstacles.
    /// Call it after anything changes (cleared, pushed, door opened or closed).
    pub fn apply_to_map(&self, map: &mut TileMap) {
        map.extra_blocked.clear();
        map.extra_opaque.clear();
        for o in self.obstacles.iter().filter(|o| o.active) {
            match o.kind {
                ObstacleKind::Barrier => {
                    map.extra_blocked.insert(o.tile);
                }
                ObstacleKind::Door => {
                    if !o.open {
                        map.extra_blocked.insert(o.tile);
                        map.extra_opaque.insert(o.tile);
                    }
                }
                ObstacleKind::Container => {
                    map.extra_blocked.insert(o.tile);
                }
                ObstacleKind::Trap => {}
            }
        }
    }

    /// An active trap on this tile, known or not.
    pub fn active_trap_at(&self, tile: (i32, i32)) -> Option<ObstacleId> {
        self.obstacles
            .iter()
            .find(|o| o.active && o.kind == ObstacleKind::Trap && o.tile == tile)
            .map(|o| o.id)
    }

    /// Tiles this player should route around: traps they know about.
    pub fn avoided_tiles(&self, k: &Knowledge) -> HashSet<(i32, i32)> {
        self.obstacles
            .iter()
            .filter(|o| o.active && o.kind == ObstacleKind::Trap && o.known_to(k))
            .map(|o| o.tile)
            .collect()
    }

    /// An active Perception check. One roll (`total`) is compared against every
    /// hidden obstacle within `radius_tiles` of `origin` that `viewer` can see.
    /// Returns the ones newly identified.
    pub fn perception_scan(
        &self,
        map: &TileMap,
        viewer: (f32, f32),
        origin: (f32, f32),
        radius_tiles: f32,
        total: i32,
        knowledge: &mut Knowledge,
    ) -> Vec<ObstacleId> {
        let mut found = Vec::new();
        for o in self.obstacles.iter().filter(|o| o.active) {
            let Some(dc) = o.detect_dc else { continue };
            if knowledge.known.contains(&o.id) {
                continue;
            }
            let center = map.tile_center(o.tile.0, o.tile.1);
            if dist_tiles(origin, center) > radius_tiles || !map.line_of_sight(viewer, center) {
                continue;
            }
            if total >= dc {
                knowledge.known.insert(o.id);
                knowledge.sensed.remove(&o.id);
                found.push(o.id);
            }
        }
        found
    }

    /// Passive Perception. Flags hidden obstacles as "something is here"
    /// without identifying them. Returns the ones newly flagged.
    pub fn passive_scan(
        &self,
        map: &TileMap,
        viewer: (f32, f32),
        range_tiles: f32,
        passive_score: i32,
        knowledge: &mut Knowledge,
    ) -> Vec<ObstacleId> {
        let mut flagged = Vec::new();
        for o in self.obstacles.iter().filter(|o| o.active) {
            let Some(dc) = o.detect_dc else { continue };
            if knowledge.known.contains(&o.id) || knowledge.sensed.contains(&o.id) {
                continue;
            }
            let center = map.tile_center(o.tile.0, o.tile.1);
            if dist_tiles(viewer, center) > range_tiles || !map.line_of_sight(viewer, center) {
                continue;
            }
            if passive_score >= dc {
                knowledge.sensed.insert(o.id);
                flagged.push(o.id);
            }
        }
        flagged
    }

    /// Can a tile hold something new: no terrain block, no creature, no other
    /// active obstacle?
    fn tile_free(
        &self,
        map: &TileMap,
        occupied: &[(i32, i32)],
        tile: (i32, i32),
        ignore: ObstacleId,
    ) -> bool {
        !map.blocked_at(tile.0, tile.1)
            && !occupied.contains(&tile)
            && !self
                .obstacles
                .iter()
                .any(|o| o.active && o.id != ignore && o.tile == tile)
    }

    /// Work out what a successful approach would do, and whether there is room
    /// for it. Checked before rolling, so an impossible attempt costs nothing.
    pub fn plan_effect(
        &self,
        map: &TileMap,
        occupied: &[(i32, i32)],
        actor_tile: (i32, i32),
        o: &Obstacle,
        effect: Effect,
    ) -> Result<Shift, &'static str> {
        if matches!(effect, Effect::Clear | Effect::Unlock) {
            return Ok(Shift::default());
        }
        let d = facing(actor_tile, o.tile);
        if d == (0, 0) {
            return Err("You can't do that from the same tile.");
        }
        let beyond = (o.tile.0 + d.0, o.tile.1 + d.1);
        let behind_actor = (actor_tile.0 - d.0, actor_tile.1 - d.1);
        match effect {
            Effect::Clear | Effect::Unlock => Ok(Shift::default()),
            Effect::Push => {
                if self.tile_free(map, occupied, beyond, o.id) {
                    Ok(Shift { obstacle_to: Some(beyond), actor_to: None })
                } else {
                    Err("There's no room to push it that way.")
                }
            }
            Effect::Pull => {
                if self.tile_free(map, occupied, behind_actor, o.id) {
                    Ok(Shift { obstacle_to: Some(actor_tile), actor_to: Some(behind_actor) })
                } else {
                    Err("There's no room to pull it that way.")
                }
            }
            Effect::Leap => {
                if self.tile_free(map, occupied, beyond, o.id) {
                    Ok(Shift { obstacle_to: None, actor_to: Some(beyond) })
                } else {
                    Err("There's nowhere to land on the far side.")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chest(id: u32, tile: (i32, i32), locked: bool) -> Obstacle {
        Obstacle {
            id: ObstacleId(id),
            kind: ObstacleKind::Container,
            name: "Chest".to_string(),
            tile,
            detect_dc: None,
            springs_on_fail: false,
            approaches: vec![
                Approach::new("Pick the lock", Skill::SleightOfHand, 13, Effect::Unlock)
                    .with_tool("thieves' tools"),
            ],
            active: true,
            open: false,
            locked,
        }
    }

    #[test]
    fn containers_always_block_movement() {
        let mut map = TileMap::demo();
        let mut s = set(vec![chest(6, (20, 10), false)]);
        s.apply_to_map(&mut map);
        assert!(map.blocked_at(20, 10));
        s.open_container(ObstacleId(6)).unwrap();
        s.apply_to_map(&mut map);
        assert!(map.blocked_at(20, 10));
        assert!(!map.extra_opaque.contains(&(20, 10)));
    }

    #[test]
    fn locked_containers_stay_shut_and_opened_ones_are_empty() {
        let mut s = set(vec![chest(6, (20, 10), true)]);
        assert!(s.open_container(ObstacleId(6)).is_err());
        s.unlock(ObstacleId(6));
        assert_eq!(s.open_container(ObstacleId(6)), Ok(()));
        assert!(s.open_container(ObstacleId(6)).is_err());
    }

    #[test]
    fn approaches_can_require_a_tool() {
        let plain = Approach::new("Force it", Skill::Athletics, 15, Effect::Unlock);
        assert!(plain.tool.is_none());
        let picked = Approach::new("Pick", Skill::SleightOfHand, 13, Effect::Unlock)
            .with_tool("thieves' tools");
        assert_eq!(picked.tool.as_deref(), Some("thieves' tools"));
    }

    fn trap(id: u32, tile: (i32, i32), dc: i32) -> Obstacle {
        Obstacle {
            id: ObstacleId(id),
            kind: ObstacleKind::Trap,
            name: format!("Trap {id}"),
            tile,
            detect_dc: Some(dc),
            springs_on_fail: true,
            approaches: vec![Approach::new("Disarm", Skill::SleightOfHand, 13, Effect::Clear)],
            active: true,
            open: false,
            locked: false,
        }
    }

    fn boulder(id: u32, tile: (i32, i32)) -> Obstacle {
        Obstacle {
            id: ObstacleId(id),
            kind: ObstacleKind::Barrier,
            name: "Boulder".to_string(),
            tile,
            detect_dc: None,
            springs_on_fail: false,
            approaches: vec![Approach::new("Push", Skill::Athletics, 13, Effect::Push)],
            active: true,
            open: false,
            locked: false,
        }
    }

    fn door(id: u32, tile: (i32, i32), locked: bool) -> Obstacle {
        Obstacle {
            id: ObstacleId(id),
            kind: ObstacleKind::Door,
            name: "Door".to_string(),
            tile,
            detect_dc: None,
            springs_on_fail: false,
            approaches: vec![Approach::new("Pick the lock", Skill::SleightOfHand, 14, Effect::Unlock)],
            active: true,
            open: false,
            locked,
        }
    }

    fn set(list: Vec<Obstacle>) -> ObstacleSet {
        ObstacleSet { obstacles: list }
    }

    fn plan(
        s: &ObstacleSet,
        map: &TileMap,
        occupied: &[(i32, i32)],
        actor: (i32, i32),
        id: u32,
        effect: Effect,
    ) -> Result<Shift, &'static str> {
        let o = s.get(ObstacleId(id)).unwrap();
        s.plan_effect(map, occupied, actor, o, effect)
    }

    #[test]
    fn scan_finds_trap_in_range_and_sight() {
        let map = TileMap::demo();
        let s = set(vec![trap(1, (28, 15), 12)]);
        let mut k = Knowledge::default();
        let me = map.tile_center(30, 15);
        let found = s.perception_scan(&map, me, me, 6.0, 15, &mut k);
        assert_eq!(found, vec![ObstacleId(1)]);
        assert!(k.known.contains(&ObstacleId(1)));
    }

    #[test]
    fn scan_needs_a_high_enough_roll() {
        let map = TileMap::demo();
        let s = set(vec![trap(1, (28, 15), 12)]);
        let mut k = Knowledge::default();
        let me = map.tile_center(30, 15);
        assert!(s.perception_scan(&map, me, me, 6.0, 11, &mut k).is_empty());
        assert!(k.known.is_empty());
    }

    #[test]
    fn scan_respects_the_radius() {
        let map = TileMap::demo();
        let s = set(vec![trap(1, (22, 15), 5)]); // 8 tiles away
        let mut k = Knowledge::default();
        let me = map.tile_center(30, 15);
        assert!(s.perception_scan(&map, me, me, 6.0, 30, &mut k).is_empty());
    }

    #[test]
    fn scan_cannot_see_through_walls() {
        let map = TileMap::demo();
        let s = set(vec![trap(1, (34, 10), 5)]); // 4 tiles away, behind the long wall
        let mut k = Knowledge::default();
        let me = map.tile_center(30, 10);
        assert!(s.perception_scan(&map, me, me, 6.0, 30, &mut k).is_empty());
    }

    #[test]
    fn scan_around_a_clicked_point() {
        let map = TileMap::demo();
        let s = set(vec![trap(1, (37, 15), 12)]);
        let mut k = Knowledge::default();
        let viewer = map.tile_center(30, 15);
        let origin = map.tile_center(34, 15); // clicked spot, seen through the gap
        // From the viewer alone the trap is 7 tiles away: outside the 6 tile radius.
        assert!(s.perception_scan(&map, viewer, viewer, 6.0, 15, &mut k).is_empty());
        // Around the clicked spot it is only 3 tiles away, and visible through the gap.
        let found = s.perception_scan(&map, viewer, origin, 6.0, 15, &mut k);
        assert_eq!(found, vec![ObstacleId(1)]);
    }

    #[test]
    fn passive_flags_but_does_not_identify() {
        let map = TileMap::demo();
        let s = set(vec![trap(1, (28, 15), 12)]);
        let mut k = Knowledge::default();
        let me = map.tile_center(30, 15);
        assert_eq!(s.passive_scan(&map, me, 3.0, 14, &mut k), vec![ObstacleId(1)]);
        assert!(k.sensed.contains(&ObstacleId(1)));
        assert!(!k.known.contains(&ObstacleId(1)));
        // Already flagged, so not reported twice.
        assert!(s.passive_scan(&map, me, 3.0, 14, &mut k).is_empty());
    }

    #[test]
    fn passive_needs_score_and_range() {
        let map = TileMap::demo();
        let near = set(vec![trap(1, (28, 15), 12)]);
        let far = set(vec![trap(2, (24, 15), 5)]); // 6 tiles away
        let me = map.tile_center(30, 15);
        assert!(near.passive_scan(&map, me, 3.0, 11, &mut Knowledge::default()).is_empty());
        assert!(far.passive_scan(&map, me, 3.0, 30, &mut Knowledge::default()).is_empty());
    }

    #[test]
    fn avoided_tiles_are_known_active_traps_only() {
        let mut s = set(vec![trap(1, (28, 15), 12), trap(2, (29, 15), 12), trap(3, (30, 15), 12)]);
        s.obstacles[2].active = false;
        let mut k = Knowledge::default();
        k.known.insert(ObstacleId(1));
        k.known.insert(ObstacleId(3));
        k.sensed.insert(ObstacleId(2)); // flagged but not identified
        assert_eq!(s.avoided_tiles(&k), HashSet::from([(28, 15)]));
    }

    #[test]
    fn trap_springs_only_while_active() {
        let mut s = set(vec![trap(1, (28, 15), 12)]);
        assert_eq!(s.active_trap_at((28, 15)), Some(ObstacleId(1)));
        assert_eq!(s.active_trap_at((29, 15)), None);
        s.resolve(ObstacleId(1));
        assert_eq!(s.active_trap_at((28, 15)), None);
    }

    #[test]
    fn facing_picks_the_dominant_axis() {
        assert_eq!(facing((31, 14), (32, 15)), (1, 0)); // tie goes horizontal
        assert_eq!(facing((10, 10), (10, 13)), (0, 1));
        assert_eq!(facing((10, 10), (7, 9)), (-1, 0));
        assert_eq!(facing((5, 5), (5, 5)), (0, 0));
    }

    #[test]
    fn push_moves_it_one_tile_away() {
        let map = TileMap::demo();
        let s = set(vec![boulder(3, (32, 15))]);
        let shift = plan(&s, &map, &[(31, 14)], (31, 14), 3, Effect::Push).unwrap();
        assert_eq!(shift.obstacle_to, Some((33, 15)));
        assert_eq!(shift.actor_to, None);
    }

    #[test]
    fn push_is_stopped_by_walls_creatures_and_obstacles() {
        let map = TileMap::demo();
        // Against the edge wall
        let s = set(vec![boulder(3, (1, 5))]);
        assert!(plan(&s, &map, &[(2, 5)], (2, 5), 3, Effect::Push).is_err());
        // Another creature behind it
        let s = set(vec![boulder(3, (32, 15))]);
        assert!(plan(&s, &map, &[(31, 14), (33, 15)], (31, 14), 3, Effect::Push).is_err());
        // Another obstacle behind it
        let s = set(vec![boulder(3, (32, 15)), trap(1, (33, 15), 12)]);
        assert!(plan(&s, &map, &[(31, 14)], (31, 14), 3, Effect::Push).is_err());
    }

    #[test]
    fn pull_drags_it_toward_you_and_you_step_back() {
        let map = TileMap::demo();
        let s = set(vec![boulder(3, (32, 15))]);
        let shift = plan(&s, &map, &[(31, 14)], (31, 14), 3, Effect::Pull).unwrap();
        assert_eq!(shift.obstacle_to, Some((31, 14)));
        assert_eq!(shift.actor_to, Some((30, 14)));
    }

    #[test]
    fn pull_needs_room_behind_you() {
        let map = TileMap::demo();
        let s = set(vec![boulder(3, (2, 5))]);
        // Standing against the edge wall: nowhere to step back to.
        assert!(plan(&s, &map, &[(1, 5)], (1, 5), 3, Effect::Pull).is_err());
    }

    #[test]
    fn leap_lands_on_the_far_side_and_the_obstacle_stays() {
        let map = TileMap::demo();
        let s = set(vec![boulder(3, (32, 15))]);
        let shift = plan(&s, &map, &[(31, 14)], (31, 14), 3, Effect::Leap).unwrap();
        assert_eq!(shift.actor_to, Some((33, 15)));
        assert_eq!(shift.obstacle_to, None);
    }

    #[test]
    fn leap_needs_somewhere_to_land() {
        let map = TileMap::demo();
        let s = set(vec![boulder(3, (31, 5))]);
        // The far side is the long wall.
        assert!(plan(&s, &map, &[(30, 5)], (30, 5), 3, Effect::Leap).is_err());
    }

    #[test]
    fn moving_updates_the_obstacle() {
        let mut s = set(vec![boulder(3, (32, 15))]);
        s.move_to(ObstacleId(3), (33, 15));
        assert_eq!(s.get(ObstacleId(3)).unwrap().tile, (33, 15));
    }

    #[test]
    fn cannot_act_from_the_same_tile() {
        let map = TileMap::demo();
        let s = set(vec![boulder(3, (32, 15))]);
        assert!(plan(&s, &map, &[(32, 15)], (32, 15), 3, Effect::Push).is_err());
    }

    #[test]
    fn doors_open_and_close_unless_locked() {
        let mut s = set(vec![door(5, (10, 10), false)]);
        assert_eq!(s.toggle_door(ObstacleId(5), &[]), Ok(true));
        assert_eq!(s.toggle_door(ObstacleId(5), &[]), Ok(false));
        s.obstacles[0].locked = true;
        assert!(s.toggle_door(ObstacleId(5), &[]).is_err());
        s.unlock(ObstacleId(5));
        assert_eq!(s.toggle_door(ObstacleId(5), &[]), Ok(true));
    }

    #[test]
    fn a_door_cannot_close_on_someone() {
        let mut s = set(vec![door(5, (10, 10), false)]);
        assert_eq!(s.toggle_door(ObstacleId(5), &[]), Ok(true));
        assert!(s.toggle_door(ObstacleId(5), &[(10, 10)]).is_err());
        assert!(s.get(ObstacleId(5)).unwrap().open);
    }

    #[test]
    fn closed_doors_block_movement_and_sight_open_ones_do_not() {
        let mut map = TileMap::demo();
        let mut s = set(vec![door(5, (32, 15), false)]);
        s.apply_to_map(&mut map);
        assert!(map.blocked_at(32, 15));
        assert!(map.extra_opaque.contains(&(32, 15)));
        s.toggle_door(ObstacleId(5), &[]).unwrap();
        s.apply_to_map(&mut map);
        assert!(!map.blocked_at(32, 15));
        assert!(map.extra_opaque.is_empty());
    }

    #[test]
    fn apply_to_map_tracks_barriers() {
        let mut map = TileMap::demo();
        let mut s = set(vec![boulder(3, (32, 15))]);
        s.apply_to_map(&mut map);
        assert!(map.blocked_at(32, 15));
        s.resolve(ObstacleId(3));
        s.apply_to_map(&mut map);
        assert!(!map.blocked_at(32, 15));
    }

    #[test]
    fn unlocking_needs_no_room() {
        let map = TileMap::demo();
        let s = set(vec![door(5, (32, 15), true)]);
        let shift = plan(&s, &map, &[], (31, 14), 5, Effect::Unlock).unwrap();
        assert_eq!(shift, Shift::default());
    }
}
