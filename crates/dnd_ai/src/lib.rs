use dnd_net::{EntityId, GameCommand, Team};
use dnd_rules::dice::Rng;
use dnd_world::obstacles::dist_tiles;
use dnd_world::TileMap;

const ALERT_DURATION_SECS: f32 = 1.0;
const WANDER_MAX_DURATION_SECS: f32 = 10.0;
const WANDER_MIN_IDLE_SECS: f32 = 2.0;
const WANDER_MAX_IDLE_SECS: f32 = 6.0;
const IDLE_STEP_SECS: f32 = 0.01;
const ARRIVAL_RADIUS_TILES: f32 = 0.5;
const WANDER_SAMPLE_ATTEMPTS: usize = 32;

/// Configuration parameters controlling exploration AI behavior and perception thresholds.
#[derive(Clone, Debug, PartialEq)]
pub struct AiConfig {
    pub think_interval_secs: f32,
    pub wander_radius_tiles: f32,
    pub sight_range_tiles: f32,
    pub leash_tiles: f32,
    pub give_up_secs: f32,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            think_interval_secs: 0.25,
            wander_radius_tiles: 6.0,
            sight_range_tiles: 12.0,
            leash_tiles: 20.0,
            give_up_secs: 8.0,
        }
    }
}

/// Snapshot of the AI creature's own identity, position, home anchor, and passive perception.
#[derive(Clone, Debug, PartialEq)]
pub struct AiSelf {
    pub id: EntityId,
    pub team: Team,
    pub pos: (f32, f32),
    pub home: (f32, f32),
    pub passive_perception: i32,
}

/// Snapshot of another entity in the world as observed by the perception layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Other {
    pub id: EntityId,
    pub team: Team,
    pub pos: (f32, f32),
    pub alive: bool,
    pub hidden_stealth: Option<i32>,
}

/// Read-only world view passed into `think` for a single decision tick.
pub struct WorldView<'a> {
    pub map: &'a TileMap,
    pub others: &'a [Other],
    pub now: f32,
}

#[derive(Clone, Debug, PartialEq)]
enum AiState {
    Idle {
        idle_until: Option<f32>,
    },
    Wander {
        goal: (f32, f32),
        deadline: f32,
    },
    Alert {
        target_id: EntityId,
        target_pos: (f32, f32),
        target_tile: (i32, i32),
        alert_until: f32,
    },
    Chase {
        target_id: EntityId,
        last_known_pos: (f32, f32),
        last_known_tile: (i32, i32),
        last_issued_goal_tile: Option<(i32, i32)>,
        lost_since: Option<f32>,
    },
    Return {
        goal: (f32, f32),
        issued: bool,
    },
}

impl Default for AiState {
    fn default() -> Self {
        Self::Idle { idle_until: None }
    }
}

/// Persistent per-creature AI state across ticks.
// RULE-CHECK: Stealth vs. Passive Perception uses `me.passive_perception >= stealth_total` per task spec;
// verify SRD 5.2.1 tie-breaking (meeting vs. exceeding DC/Stealth) during rules review.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct AiMemory {
    state: AiState,
}

/// Determines whether `me` notices `other` during exploration.
///
/// This is the single perception gate so vision and lighting rules can be swapped in later.
pub fn can_notice(cfg: &AiConfig, me: &AiSelf, other: &Other, map: &TileMap) -> bool {
    if other.id == me.id || !other.alive {
        return false;
    }
    if !me.team.hostile_to(other.team) {
        return false;
    }
    let distance = dist_tiles(me.pos, other.pos);
    if distance > cfg.sight_range_tiles {
        return false;
    }
    if !map.line_of_sight(me.pos, other.pos) {
        return false;
    }
    if let Some(stealth_total) = other.hidden_stealth {
        if me.passive_perception < stealth_total {
            return false;
        }
    }
    true
}

/// Selects a combat target for the creature.
// PHASE-08: Replace stub with combat target selection once turn-based combat AI is implemented.
pub fn choose_attack_target(
    _cfg: &AiConfig,
    _me: &AiSelf,
    _memory: &AiMemory,
    _view: &WorldView<'_>,
) -> Option<EntityId> {
    None
}

/// Checks whether the creature is in range to attack the given target entity.
// PHASE-08: Replace stub with weapon/reach/spell range check once turn-based combat AI is implemented.
pub fn in_attack_range(
    _cfg: &AiConfig,
    _me: &AiSelf,
    _target: &Other,
    _map: &TileMap,
) -> bool {
    false
}

/// Decides what exploration actions `me` should take at `view.now` and updates `memory`.
pub fn think(
    cfg: &AiConfig,
    me: &AiSelf,
    memory: &mut AiMemory,
    view: &WorldView<'_>,
    rng: &mut Rng,
) -> Vec<GameCommand> {
    let mut commands: Vec<GameCommand> = Vec::new();

    match &memory.state {
        AiState::Alert { .. } | AiState::Chase { .. } | AiState::Return { .. } => {}
        AiState::Idle { .. } | AiState::Wander { .. } => {
            if let Some(target) = find_best_noticed_target(cfg, me, view) {
                if !exceeds_leash(cfg, me, target.pos) {
                    let t_tile = view.map.world_to_tile(target.pos.0, target.pos.1);
                    memory.state = AiState::Alert {
                        target_id: target.id,
                        target_pos: target.pos,
                        target_tile: t_tile,
                        alert_until: view.now + ALERT_DURATION_SECS,
                    };
                    return commands;
                }
            }
        }
    }

    let current_state = memory.state.clone();
    match current_state {
        AiState::Idle { idle_until } => {
            let deadline = match idle_until {
                Some(t) => t,
                None => {
                    let dur = roll_idle_duration(rng);
                    let d = view.now + dur;
                    memory.state = AiState::Idle { idle_until: Some(d) };
                    d
                }
            };

            if view.now >= deadline {
                if let Some(goal) = pick_wander_goal(cfg, me, view.map, rng) {
                    commands.push(GameCommand::MoveTo {
                        entity: me.id,
                        target: goal,
                    });
                    memory.state = AiState::Wander {
                        goal,
                        deadline: view.now + WANDER_MAX_DURATION_SECS,
                    };
                } else {
                    let next_dur = roll_idle_duration(rng);
                    memory.state = AiState::Idle {
                        idle_until: Some(view.now + next_dur),
                    };
                }
            }
        }

        AiState::Wander { goal, deadline } => {
            let arrived = dist_tiles(me.pos, goal) <= ARRIVAL_RADIUS_TILES;
            let timed_out = view.now >= deadline;
            if arrived || timed_out {
                memory.state = AiState::Idle { idle_until: None };
            }
        }

        AiState::Alert {
            target_id,
            target_pos,
            target_tile,
            alert_until,
        } => {
            if exceeds_leash(cfg, me, target_pos) || exceeds_leash(cfg, me, me.pos) {
                start_return(me, memory, &mut commands);
                return commands;
            }

            if view.now >= alert_until {
                let mut chase_state = AiState::Chase {
                    target_id,
                    last_known_pos: target_pos,
                    last_known_tile: target_tile,
                    last_issued_goal_tile: None,
                    lost_since: None,
                };
                step_chase(cfg, me, &mut chase_state, view, &mut commands);
                memory.state = chase_state;
            }
        }

        AiState::Chase { .. } => {
            let mut next_state = current_state;
            step_chase(cfg, me, &mut next_state, view, &mut commands);
            memory.state = next_state;
        }

        AiState::Return { goal, issued } => {
            if dist_tiles(me.pos, goal) <= ARRIVAL_RADIUS_TILES {
                memory.state = AiState::Idle { idle_until: None };
            } else if !issued {
                commands.push(GameCommand::MoveTo {
                    entity: me.id,
                    target: goal,
                });
                memory.state = AiState::Return { goal, issued: true };
            }
        }
    }

    commands
}

fn step_chase(
    cfg: &AiConfig,
    me: &AiSelf,
    state: &mut AiState,
    view: &WorldView<'_>,
    commands: &mut Vec<GameCommand>,
) {
    let AiState::Chase {
        target_id,
        last_known_pos,
        last_known_tile,
        last_issued_goal_tile,
        lost_since,
    } = state.clone()
    else {
        return;
    };

    if exceeds_leash(cfg, me, me.pos) {
        start_return(me, &mut AiMemory { state: state.clone() }, commands);
        *state = AiState::Return {
            goal: me.home,
            issued: true,
        };
        return;
    }

    let visible_target = view
        .others
        .iter()
        .find(|o| o.id == target_id && can_notice(cfg, me, o, view.map));

    if let Some(target) = visible_target {
        if exceeds_leash(cfg, me, target.pos) {
            start_return(me, &mut AiMemory { state: state.clone() }, commands);
            *state = AiState::Return {
                goal: me.home,
                issued: true,
            };
            return;
        }

        let t_tile = view.map.world_to_tile(target.pos.0, target.pos.1);
        let tile_changed = t_tile != last_known_tile;

        let mut next_goal_tile = last_issued_goal_tile;
        if tile_changed || last_issued_goal_tile.is_none() {
            if let Some((adj_tile, adj_world)) =
                pick_adjacent_chase_goal(me.pos, target.pos, view.map)
            {
                if Some(adj_tile) != last_issued_goal_tile {
                    commands.push(GameCommand::MoveTo {
                        entity: me.id,
                        target: adj_world,
                    });
                    next_goal_tile = Some(adj_tile);
                }
            }
        }

        *state = AiState::Chase {
            target_id,
            last_known_pos: target.pos,
            last_known_tile: t_tile,
            last_issued_goal_tile: next_goal_tile,
            lost_since: None,
        };
    } else {
        let search_start = match lost_since {
            Some(t) => {
                if last_issued_goal_tile.is_none() {
                    commands.push(GameCommand::MoveTo {
                        entity: me.id,
                        target: last_known_pos,
                    });
                }
                t
            }
            None => {
                commands.push(GameCommand::MoveTo {
                    entity: me.id,
                    target: last_known_pos,
                });
                view.now
            }
        };

        if view.now - search_start >= cfg.give_up_secs {
            commands.push(GameCommand::MoveTo {
                entity: me.id,
                target: me.home,
            });
            *state = AiState::Return {
                goal: me.home,
                issued: true,
            };
        } else {
            *state = AiState::Chase {
                target_id,
                last_known_pos,
                last_known_tile,
                last_issued_goal_tile: Some(last_known_tile),
                lost_since: Some(search_start),
            };
        }
    }
}

fn start_return(me: &AiSelf, memory: &mut AiMemory, commands: &mut Vec<GameCommand>) {
    commands.push(GameCommand::MoveTo {
        entity: me.id,
        target: me.home,
    });
    memory.state = AiState::Return {
        goal: me.home,
        issued: true,
    };
}

fn exceeds_leash(cfg: &AiConfig, me: &AiSelf, point: (f32, f32)) -> bool {
    dist_tiles(me.home, point) > cfg.leash_tiles
}

fn find_best_noticed_target<'a>(
    cfg: &AiConfig,
    me: &AiSelf,
    view: &'a WorldView<'a>,
) -> Option<&'a Other> {
    let mut best: Option<&'a Other> = None;
    let mut best_dist: f32 = f32::INFINITY;

    for other in view.others {
        if can_notice(cfg, me, other, view.map) {
            let d = dist_tiles(me.pos, other.pos);
            if d < best_dist {
                best_dist = d;
                best = Some(other);
            }
        }
    }
    best
}

fn pick_adjacent_chase_goal(
    my_pos: (f32, f32),
    target_pos: (f32, f32),
    map: &TileMap,
) -> Option<((i32, i32), (f32, f32))> {
    let (t_col, t_row) = map.world_to_tile(target_pos.0, target_pos.1);
    let offsets: [(i32, i32); 8] = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ];

    let mut best_tile: Option<((i32, i32), (f32, f32))> = None;
    let mut best_dist: f32 = f32::INFINITY;

    for (dc, dr) in offsets {
        let c = t_col + dc;
        let r = t_row + dr;
        if (c, r) == (t_col, t_row) || map.blocked_at(c, r) {
            continue;
        }
        let center = map.tile_center(c, r);
        if map.find_path(my_pos, center, |_, _| false).is_some() {
            let d = dist_tiles(my_pos, center);
            if d < best_dist {
                best_dist = d;
                best_tile = Some(((c, r), center));
            }
        }
    }

    best_tile
}

fn pick_wander_goal(
    cfg: &AiConfig,
    me: &AiSelf,
    map: &TileMap,
    rng: &mut Rng,
) -> Option<(f32, f32)> {
    let (h_col, h_row) = map.world_to_tile(me.home.0, me.home.1);
    let radius_tiles_i32: i32 = cfg.wander_radius_tiles.floor() as i32;
    if radius_tiles_i32 < 1 {
        return None;
    }

    let span: u32 = (radius_tiles_i32 * 2 + 1) as u32;

    for _ in 0..WANDER_SAMPLE_ATTEMPTS {
        let dc: i32 = (rng.roll(span) as i32 - 1) - radius_tiles_i32;
        let dr: i32 = (rng.roll(span) as i32 - 1) - radius_tiles_i32;
        let col: i32 = h_col + dc;
        let row: i32 = h_row + dr;

        if map.blocked_at(col, row) {
            continue;
        }

        let center = map.tile_center(col, row);
        if dist_tiles(me.home, center) > cfg.wander_radius_tiles {
            continue;
        }

        if map.find_path(me.pos, center, |_, _| false).is_some() {
            return Some(center);
        }
    }

    None
}

fn roll_idle_duration(rng: &mut Rng) -> f32 {
    let total_steps: u32 =
        (((WANDER_MAX_IDLE_SECS - WANDER_MIN_IDLE_SECS) / IDLE_STEP_SECS).round() as u32) + 1;
    let step_idx: u32 = rng.roll(total_steps) - 1;
    let rolled: f32 = WANDER_MIN_IDLE_SECS + (step_idx as f32) * IDLE_STEP_SECS;
    rolled.min(WANDER_MAX_IDLE_SECS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dnd_net::Team;
    use dnd_rules::dice::Rng;
    use dnd_world::obstacles::dist_tiles;
    use dnd_world::TileMap;

    fn make_other(
        id: u32,
        team: Team,
        pos: (f32, f32),
        alive: bool,
        hidden_stealth: Option<i32>,
    ) -> Other {
        Other {
            id: EntityId(id),
            team,
            pos,
            alive,
            hidden_stealth,
        }
    }

    #[test]
    fn defaults_and_stubs_work() {
        let cfg: AiConfig = AiConfig::default();
        assert!(cfg.think_interval_secs > 0.1 && cfg.think_interval_secs < 0.5);
        assert!(cfg.wander_radius_tiles > 4.0 && cfg.wander_radius_tiles < 8.0);
        assert!(cfg.sight_range_tiles > 10.0 && cfg.sight_range_tiles < 15.0);
        assert!(cfg.leash_tiles > 15.0 && cfg.leash_tiles < 25.0);
        assert!(cfg.give_up_secs > 5.0 && cfg.give_up_secs < 12.0);
        assert!(WANDER_MAX_IDLE_SECS > WANDER_MIN_IDLE_SECS);

        let mem: AiMemory = AiMemory::default();
        assert_eq!(mem.state, AiState::Idle { idle_until: None });

        let map: TileMap = TileMap::demo();
        let me: AiSelf = AiSelf {
            id: EntityId(1),
            team: Team::Monsters,
            pos: map.tile_center(10, 10),
            home: map.tile_center(10, 10),
            passive_perception: 12,
        };
        let others: Vec<Other> = vec![make_other(2, Team::Players, map.tile_center(12, 10), true, None)];
        let view: WorldView<'_> = WorldView {
            map: &map,
            others: &others,
            now: 1.0,
        };

        let attack_target: Option<EntityId> = choose_attack_target(&cfg, &me, &mem, &view);
        assert_eq!(attack_target, None);

        let in_range: bool = in_attack_range(&cfg, &me, &others[0], &map);
        assert!(!in_range);
    }

    #[test]
    fn wander_targets_stay_within_radius_and_unblocked_across_200_seeds() {
        let map: TileMap = TileMap::demo();
        let cfg: AiConfig = AiConfig {
            wander_radius_tiles: 5.0,
            ..AiConfig::default()
        };
        let home: (f32, f32) = map.tile_center(20, 10);

        for seed in 1_u64..=220_u64 {
            let mut rng: Rng = Rng::new(seed);
            let mut mem: AiMemory = AiMemory::default();
            let me: AiSelf = AiSelf {
                id: EntityId(10),
                team: Team::Monsters,
                pos: home,
                home,
                passive_perception: 10,
            };

            let view_start: WorldView<'_> = WorldView {
                map: &map,
                others: &[],
                now: 0.0,
            };
            let _ = think(&cfg, &me, &mut mem, &view_start, &mut rng);

            let view_wander: WorldView<'_> = WorldView {
                map: &map,
                others: &[],
                now: 10.0,
            };
            let cmds: Vec<GameCommand> = think(&cfg, &me, &mut mem, &view_wander, &mut rng);
            assert_eq!(cmds.len(), 1);

            match cmds[0] {
                GameCommand::MoveTo { entity, target } => {
                    assert_eq!(entity, me.id);
                    let d_tiles: f32 = dist_tiles(home, target);
                    assert!(
                        d_tiles <= cfg.wander_radius_tiles + 0.01,
                        "seed {seed}: wander target dist {d_tiles} exceeded radius"
                    );
                    let (t_col, t_row) = map.world_to_tile(target.0, target.1);
                    assert!(
                        !map.blocked_at(t_col, t_row),
                        "seed {seed}: wander target landed on blocked tile ({t_col}, {t_row})"
                    );
                }
                _ => panic!("expected MoveTo during Wander"),
            }
        }
    }

    #[test]
    fn notices_in_range_with_los_blocks_wall_and_far_distance() {
        let map: TileMap = TileMap::demo();
        let cfg: AiConfig = AiConfig {
            sight_range_tiles: 10.0,
            ..AiConfig::default()
        };
        let me: AiSelf = AiSelf {
            id: EntityId(1),
            team: Team::Monsters,
            pos: map.tile_center(28, 10),
            home: map.tile_center(28, 10),
            passive_perception: 12,
        };

        // Wall is at column 32; (28, 10) to (35, 10) is blocked by wall and ~7 tiles apart.
        let behind_wall: Other = make_other(2, Team::Players, map.tile_center(35, 10), true, None);
        assert!(!can_notice(&cfg, &me, &behind_wall, &map));

        // Clear line of sight within 10 tiles: (28, 10) to (31, 10) is ~3 tiles apart.
        let visible_near: Other = make_other(3, Team::Players, map.tile_center(31, 10), true, None);
        assert!(can_notice(&cfg, &me, &visible_near, &map));

        // Beyond sight range (10 tiles): (28, 10) to (10, 10) is 18 tiles apart.
        let too_far: Other = make_other(4, Team::Players, map.tile_center(10, 10), true, None);
        assert!(!can_notice(&cfg, &me, &too_far, &map));
    }

    #[test]
    fn hidden_stealth_beats_low_passive_but_not_high_passive() {
        let map: TileMap = TileMap::demo();
        let cfg: AiConfig = AiConfig::default();
        let target: Other = make_other(
            2,
            Team::Players,
            map.tile_center(12, 10),
            true,
            Some(15),
        );

        let low_perc: AiSelf = AiSelf {
            id: EntityId(1),
            team: Team::Monsters,
            pos: map.tile_center(10, 10),
            home: map.tile_center(10, 10),
            passive_perception: 11,
        };
        assert!(!can_notice(&cfg, &low_perc, &target, &map));

        let high_perc: AiSelf = AiSelf {
            id: EntityId(1),
            team: Team::Monsters,
            pos: map.tile_center(10, 10),
            home: map.tile_center(10, 10),
            passive_perception: 18,
        };
        assert!(can_notice(&cfg, &high_perc, &target, &map));
    }

    #[test]
    fn ignores_same_team_neutral_and_dead_creatures() {
        let map: TileMap = TileMap::demo();
        let cfg: AiConfig = AiConfig::default();
        let me: AiSelf = AiSelf {
            id: EntityId(1),
            team: Team::Monsters,
            pos: map.tile_center(10, 10),
            home: map.tile_center(10, 10),
            passive_perception: 15,
        };

        let same_team: Other = make_other(2, Team::Monsters, map.tile_center(11, 10), true, None);
        let neutral: Other = make_other(3, Team::Neutral, map.tile_center(11, 10), true, None);
        let dead_foe: Other = make_other(4, Team::Players, map.tile_center(11, 10), false, None);

        assert!(!can_notice(&cfg, &me, &same_team, &map));
        assert!(!can_notice(&cfg, &me, &neutral, &map));
        assert!(!can_notice(&cfg, &me, &dead_foe, &map));
    }

    #[test]
    fn full_cycle_chase_lose_search_return_idle() {
        let map: TileMap = TileMap::demo();
        let cfg: AiConfig = AiConfig {
            sight_range_tiles: 12.0,
            leash_tiles: 25.0,
            give_up_secs: 6.0,
            ..AiConfig::default()
        };
        let home: (f32, f32) = map.tile_center(10, 10);
        let mut me: AiSelf = AiSelf {
            id: EntityId(1),
            team: Team::Monsters,
            pos: home,
            home,
            passive_perception: 14,
        };
        let mut mem: AiMemory = AiMemory::default();
        let mut rng: Rng = Rng::new(42);

        // 1. Spot hostile -> Alert (no commands yet)
        let others_seen: Vec<Other> =
            vec![make_other(2, Team::Players, map.tile_center(13, 10), true, None)];
        let v1: WorldView<'_> = WorldView {
            map: &map,
            others: &others_seen,
            now: 1.0,
        };
        let c1: Vec<GameCommand> = think(&cfg, &me, &mut mem, &v1, &mut rng);
        assert!(c1.is_empty());

        // 2. After alert (~1s) -> Chase and emit MoveTo adjacent tile
        let v2: WorldView<'_> = WorldView {
            map: &map,
            others: &others_seen,
            now: 2.2,
        };
        let c2: Vec<GameCommand> = think(&cfg, &me, &mut mem, &v2, &mut rng);
        assert_eq!(c2.len(), 1);
        assert!(matches!(c2[0], GameCommand::MoveTo { entity, .. } if entity == me.id));

        // 3. Target moves behind wall (loses line of sight) -> moves to last known pos & searches
        let others_hidden: Vec<Other> =
            vec![make_other(2, Team::Players, map.tile_center(35, 10), true, None)];
        let v3: WorldView<'_> = WorldView {
            map: &map,
            others: &others_hidden,
            now: 3.0,
        };
        let c3: Vec<GameCommand> = think(&cfg, &me, &mut mem, &v3, &mut rng);
        assert_eq!(c3.len(), 1);

        // 4. Advance past give_up_secs (6.0s from 3.0 -> >= 9.0) -> Return to home
        let v4: WorldView<'_> = WorldView {
            map: &map,
            others: &others_hidden,
            now: 9.5,
        };
        let c4: Vec<GameCommand> = think(&cfg, &me, &mut mem, &v4, &mut rng);
        assert_eq!(c4.len(), 1);
        match c4[0] {
            GameCommand::MoveTo { target, .. } => {
                assert!(dist_tiles(target, home) < 0.25);
            }
            _ => panic!("expected MoveTo home on Return"),
        }

        // 5. Arrive home -> transitions back to Idle
        me.pos = home;
        let v5: WorldView<'_> = WorldView {
            map: &map,
            others: &others_hidden,
            now: 10.5,
        };
        let c5: Vec<GameCommand> = think(&cfg, &me, &mut mem, &v5, &mut rng);
        assert!(c5.is_empty());
        assert!(matches!(mem.state, AiState::Idle { .. }));
    }

    #[test]
    fn leash_forces_return() {
        let map: TileMap = TileMap::demo();
        let cfg: AiConfig = AiConfig {
            sight_range_tiles: 15.0,
            leash_tiles: 6.0,
            ..AiConfig::default()
        };
        let home: (f32, f32) = map.tile_center(10, 10);
        let me: AiSelf = AiSelf {
            id: EntityId(1),
            team: Team::Monsters,
            pos: map.tile_center(14, 10),
            home,
            passive_perception: 14,
        };
        let mut mem: AiMemory = AiMemory {
            state: AiState::Chase {
                target_id: EntityId(2),
                last_known_pos: map.tile_center(18, 10),
                last_known_tile: (18, 10),
                last_issued_goal_tile: Some((17, 10)),
                lost_since: None,
            },
        };
        let mut rng: Rng = Rng::new(7);
        // Target is 9 tiles from home, exceeding leash_tiles (6.0).
        let others: Vec<Other> =
            vec![make_other(2, Team::Players, map.tile_center(19, 10), true, None)];
        let view: WorldView<'_> = WorldView {
            map: &map,
            others: &others,
            now: 4.0,
        };

        let cmds: Vec<GameCommand> = think(&cfg, &me, &mut mem, &view, &mut rng);
        assert_eq!(cmds.len(), 1);
        match cmds[0] {
            GameCommand::MoveTo { target, .. } => {
                assert!(dist_tiles(target, home) < 0.25);
            }
            _ => panic!("expected MoveTo home when leash exceeded"),
        }
        assert!(matches!(mem.state, AiState::Return { .. }));
    }

    #[test]
    fn no_command_spam_when_target_stands_still() {
        let map: TileMap = TileMap::demo();
        let cfg: AiConfig = AiConfig::default();
        let me: AiSelf = AiSelf {
            id: EntityId(1),
            team: Team::Monsters,
            pos: map.tile_center(10, 10),
            home: map.tile_center(10, 10),
            passive_perception: 14,
        };
        let mut mem: AiMemory = AiMemory::default();
        let mut rng: Rng = Rng::new(99);
        let others: Vec<Other> =
            vec![make_other(2, Team::Players, map.tile_center(14, 10), true, None)];

        let v_alert: WorldView<'_> = WorldView {
            map: &map,
            others: &others,
            now: 0.0,
        };
        let _ = think(&cfg, &me, &mut mem, &v_alert, &mut rng);

        let v_chase_1: WorldView<'_> = WorldView {
            map: &map,
            others: &others,
            now: 1.2,
        };
        let c1: Vec<GameCommand> = think(&cfg, &me, &mut mem, &v_chase_1, &mut rng);
        assert_eq!(c1.len(), 1);

        let v_chase_2: WorldView<'_> = WorldView {
            map: &map,
            others: &others,
            now: 1.5,
        };
        let c2: Vec<GameCommand> = think(&cfg, &me, &mut mem, &v_chase_2, &mut rng);
        assert!(c2.is_empty());

        let v_chase_3: WorldView<'_> = WorldView {
            map: &map,
            others: &others,
            now: 1.8,
        };
        let c3: Vec<GameCommand> = think(&cfg, &me, &mut mem, &v_chase_3, &mut rng);
        assert!(c3.is_empty());
    }

    #[test]
    fn deterministic_same_seed_and_inputs() {
        let map: TileMap = TileMap::demo();
        let cfg: AiConfig = AiConfig::default();
        let me: AiSelf = AiSelf {
            id: EntityId(1),
            team: Team::Monsters,
            pos: map.tile_center(20, 10),
            home: map.tile_center(20, 10),
            passive_perception: 12,
        };

        let run_once = |seed: u64| -> Vec<Vec<GameCommand>> {
            let mut rng: Rng = Rng::new(seed);
            let mut mem: AiMemory = AiMemory::default();
            let mut out: Vec<Vec<GameCommand>> = Vec::new();
            for step in 0..8 {
                let t: f32 = (step as f32) * 1.5;
                let view: WorldView<'_> = WorldView {
                    map: &map,
                    others: &[],
                    now: t,
                };
                out.push(think(&cfg, &me, &mut mem, &view, &mut rng));
            }
            out
        };

        let run_a: Vec<Vec<GameCommand>> = run_once(12345);
        let run_b: Vec<Vec<GameCommand>> = run_once(12345);
        assert_eq!(run_a.len(), run_b.len());
        assert_eq!(format!("{run_a:?}"), format!("{run_b:?}"));
    }
}
