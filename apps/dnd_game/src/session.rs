use std::collections::{HashMap, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use dnd_net::{may_issue, Audience, EntityId, GameCommand, GameEvent, PlayerId, Role};
use dnd_rules::checks::{roll_skill, skill_check, RollMode};
use dnd_rules::cooldown::Cooldowns;
use dnd_rules::dice::Rng;
use dnd_rules::skills::{Abilities, CheckProfile, Proficiency, Skill};
use dnd_world::obstacles::{
    dist_tiles, Approach, Effect, Knowledge, Obstacle, ObstacleId, ObstacleKind, ObstacleSet,
};
use dnd_world::TileMap;

use crate::camera::CameraTarget;
use crate::layers;
use crate::menu::SessionConfig;
use crate::states::{AppState, SessionEntity};
use crate::world::WorldMap;

pub const PLAYER_ENTITY: EntityId = EntityId(1);
pub const ENEMY_ENTITY: EntityId = EntityId(100);
const SPEED: f32 = 120.0;
const ACTOR_HALF: f32 = 12.0;

/// 30 ft: radius of a Perception scan.
const SCAN_RADIUS_TILES: f32 = 6.0;
/// 60 ft: how far away a clicked spot can be. (My addition; tune freely.)
const LOOK_RANGE_TILES: f32 = 12.0;
/// 15 ft: how close something must be for passive Perception to flag it.
const PASSIVE_RANGE_TILES: f32 = 3.0;
/// How close you must stand to attempt an obstacle (adjacent, diagonals included).
pub const ATTEMPT_RANGE_TILES: f32 = 1.5;
/// Longest cooldown a DM can set, in seconds.
const MAX_CHECK_COOLDOWN_SECS: f32 = 600.0;

/// Order of everything that runs each frame while playing.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum GameSet {
    Input,
    Server,
    Apply,
    Hud,
}

#[derive(Component)]
pub struct Actor(pub EntityId);

#[derive(Resource, Default)]
pub struct CommandQueue(pub Vec<(Role, GameCommand)>);

#[derive(Resource, Default)]
pub struct EventQueue(pub Vec<GameEvent>);

#[derive(Resource, Default)]
struct Owners(HashMap<EntityId, PlayerId>);

/// Waypoints each entity is walking along (click-to-move).
#[derive(Resource, Default)]
struct Paths(HashMap<EntityId, VecDeque<(f32, f32)>>);

/// The truth about every obstacle. Only the server reads this.
#[derive(Resource, Default)]
struct Obstacles(ObstacleSet);

#[derive(Resource, Default)]
struct PlayerKnowledge(HashMap<PlayerId, Knowledge>);

/// Rules profile for each entity that can make checks.
#[derive(Resource, Default)]
struct Characters(HashMap<EntityId, CheckProfile>);

/// One shared cooldown per player for every skill check. The DM sets its length.
#[derive(Resource, Default)]
struct CheckCooldowns(Cooldowns<PlayerId>);

#[derive(Resource)]
struct GameRng(Rng);

impl Default for GameRng {
    fn default() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        Self(Rng::new(seed))
    }
}

/// The entity this screen's role controls.
pub fn controlled_entity(role: Role) -> EntityId {
    match role {
        Role::Player(_) => PLAYER_ENTITY,
        Role::Dm => ENEMY_ENTITY,
    }
}

pub fn position_of(actors: &Query<(&Actor, &Transform)>, id: EntityId) -> Option<(f32, f32)> {
    actors
        .iter()
        .find(|(a, _)| a.0 == id)
        .map(|(_, tf)| (tf.translation.x, tf.translation.y))
}

pub fn clear_events(mut events: ResMut<EventQueue>) {
    events.0.clear();
}

pub struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CommandQueue>()
            .init_resource::<EventQueue>()
            .init_resource::<Owners>()
            .init_resource::<Paths>()
            .init_resource::<Obstacles>()
            .init_resource::<PlayerKnowledge>()
            .init_resource::<Characters>()
            .init_resource::<CheckCooldowns>()
            .init_resource::<GameRng>()
            .configure_sets(
                Update,
                (GameSet::Input, GameSet::Server, GameSet::Apply, GameSet::Hud)
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            )
            .add_systems(OnEnter(AppState::MainMenu), reset_session)
            // Only when leaving the menu, NOT when resuming from pause
            .add_systems(
                OnTransition {
                    exited: AppState::MainMenu,
                    entered: AppState::InGame,
                },
                spawn_world,
            )
            .add_systems(
                Update,
                (
                    tick_cooldowns,
                    apply_commands,
                    follow_paths,
                    trigger_traps,
                    passive_perception,
                )
                    .chain()
                    .in_set(GameSet::Server),
            );
    }
}

fn reset_session(mut commands: Commands) {
    commands.insert_resource(CommandQueue::default());
    commands.insert_resource(EventQueue::default());
    commands.insert_resource(Owners::default());
    commands.insert_resource(Paths::default());
    commands.insert_resource(Obstacles::default());
    commands.insert_resource(PlayerKnowledge::default());
    commands.insert_resource(Characters::default());
    commands.insert_resource(CheckCooldowns::default());
}

/// Only counts while playing, so pausing freezes cooldowns.
fn tick_cooldowns(time: Res<Time>, mut cooldowns: ResMut<CheckCooldowns>) {
    cooldowns.0.tick(time.delta_secs());
}

/// Placeholder hero. Phase 07 replaces this with real character sheets.
fn demo_profile() -> CheckProfile {
    CheckProfile {
        abilities: Abilities {
            strength: 14,
            dexterity: 14,
            constitution: 12,
            intelligence: 10,
            wisdom: 14,
            charisma: 10,
        },
        level: 1,
        proficiencies: vec![
            (Skill::Perception, Proficiency::Proficient),
            (Skill::Athletics, Proficiency::Proficient),
            (Skill::SleightOfHand, Proficiency::Proficient),
            (Skill::Stealth, Proficiency::Proficient),
            (Skill::Acrobatics, Proficiency::Proficient),
        ],
    }
}

/// Placeholder obstacles. Real ones will come from campaign files.
fn demo_obstacles() -> ObstacleSet {
    let obstacle = |id: u32,
                    kind: ObstacleKind,
                    name: &str,
                    tile: (i32, i32),
                    detect_dc: Option<i32>,
                    springs_on_fail: bool,
                    approaches: Vec<Approach>| Obstacle {
        id: ObstacleId(id),
        kind,
        name: name.to_string(),
        tile,
        detect_dc,
        springs_on_fail,
        approaches,
        active: true,
    };
    ObstacleSet {
        obstacles: vec![
            obstacle(
                1,
                ObstacleKind::Trap,
                "Dart trap",
                (28, 15),
                Some(12),
                true,
                vec![Approach::new("Disarm", Skill::SleightOfHand, 13, Effect::Clear)],
            ),
            // The only way into the gap in the wall: a chokepoint trap.
            obstacle(
                2,
                ObstacleKind::Trap,
                "Pit trap",
                (31, 15),
                Some(17),
                true,
                vec![Approach::new("Disarm", Skill::SleightOfHand, 15, Effect::Clear)],
            ),
            obstacle(
                3,
                ObstacleKind::Barrier,
                "Fallen boulder",
                (32, 15),
                None,
                false,
                vec![
                    Approach::new("Push", Skill::Athletics, 13, Effect::Push),
                    Approach::new("Pull", Skill::Athletics, 13, Effect::Pull),
                    Approach::new("Leap over", Skill::Acrobatics, 15, Effect::Leap),
                ],
            ),
        ],
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_world(
    mut commands: Commands,
    cfg: Res<SessionConfig>,
    mut owners: ResMut<Owners>,
    mut map: ResMut<WorldMap>,
    mut obstacles: ResMut<Obstacles>,
    mut chars: ResMut<Characters>,
    mut events: ResMut<EventQueue>,
    cooldowns: Res<CheckCooldowns>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    owners.0.clear();
    chars.0.clear();
    let mesh = meshes.add(Rectangle::new(ACTOR_HALF * 2.0, ACTOR_HALF * 2.0));

    if let Role::Player(p) = cfg.role {
        owners.0.insert(PLAYER_ENTITY, p);
        chars.0.insert(PLAYER_ENTITY, demo_profile());
        commands.spawn((
            SessionEntity,
            Actor(PLAYER_ENTITY),
            CameraTarget,
            Mesh2d(mesh.clone()),
            MeshMaterial2d(materials.add(Color::srgb(0.95, 0.80, 0.20))),
            Transform::from_xyz(-60.0, 0.0, layers::ACTORS),
        ));
    }

    // The enemy has no owner: only the DM (or, later, the AI) can move it.
    let mut enemy = commands.spawn((
        SessionEntity,
        Actor(ENEMY_ENTITY),
        Mesh2d(mesh),
        MeshMaterial2d(materials.add(Color::srgb(0.85, 0.20, 0.20))),
        Transform::from_xyz(60.0, 0.0, layers::ACTORS),
    ));
    // In DM mode there's no player character, so the camera follows the enemy you control.
    if matches!(cfg.role, Role::Dm) {
        enemy.insert(CameraTarget);
    }

    events.0.push(GameEvent::CheckCooldownSetting { seconds: cooldowns.0.duration() });

    obstacles.0 = demo_obstacles();
    for o in &obstacles.0.obstacles {
        if o.kind == ObstacleKind::Barrier {
            map.0.extra_blocked.insert(o.tile);
        }
        // Plain-sight obstacles are known to everyone. The DM also sees the hidden ones.
        let audience = if o.detect_dc.is_none() {
            Audience::Everyone
        } else {
            Audience::Dm
        };
        events.0.push(revealed(audience, o));
    }
}

fn revealed(audience: Audience, o: &Obstacle) -> GameEvent {
    GameEvent::Revealed {
        audience,
        obstacle: o.id,
        kind: o.kind,
        tile: o.tile,
        name: o.name.clone(),
        approaches: o
            .approaches
            .iter()
            .map(|a| format!("{} ({})", a.label, a.skill.name()))
            .collect(),
    }
}

fn audience_for(owners: &Owners, entity: EntityId) -> Audience {
    owners.0.get(&entity).map_or(Audience::Dm, |p| Audience::Player(*p))
}

fn say(events: &mut EventQueue, audience: Audience, text: impl Into<String>) {
    events.0.push(GameEvent::Log { audience, text: text.into() });
}

/// True if this player may roll a check right now. Otherwise says why.
fn check_ready(
    player: PlayerId,
    audience: Audience,
    cooldowns: &Cooldowns<PlayerId>,
    events: &mut EventQueue,
) -> bool {
    let left = cooldowns.remaining(player);
    if left > 0.0 {
        say(
            events,
            audience,
            format!("Skill checks are on cooldown ({:.0}s left).", left.ceil()),
        );
        return false;
    }
    true
}

/// Called right as a check is rolled.
fn start_cooldown(
    player: PlayerId,
    audience: Audience,
    cooldowns: &mut Cooldowns<PlayerId>,
    events: &mut EventQueue,
) {
    let seconds = cooldowns.start(player);
    if seconds > 0.0 {
        events.0.push(GameEvent::CheckCooldownStarted { audience, seconds });
    }
}

/// Set a trap off: it goes inert and everyone sees it spring.
fn spring_trap(obstacles: &mut ObstacleSet, id: ObstacleId, events: &mut EventQueue) {
    let name = obstacles.get(id).map(|o| o.name.clone()).unwrap_or_default();
    obstacles.resolve(id);
    say(
        events,
        Audience::Everyone,
        format!("The {name} springs! (Damage and saving throws arrive with the character rules.)"),
    );
    events.0.push(GameEvent::Resolved { obstacle: id });
}

/// "Server" side: validate each request and act on it.
#[allow(clippy::too_many_arguments)]
fn apply_commands(
    mut queue: ResMut<CommandQueue>,
    mut events: ResMut<EventQueue>,
    mut paths: ResMut<Paths>,
    mut map: ResMut<WorldMap>,
    mut obstacles: ResMut<Obstacles>,
    mut knowledge: ResMut<PlayerKnowledge>,
    mut cooldowns: ResMut<CheckCooldowns>,
    mut rng: ResMut<GameRng>,
    owners: Res<Owners>,
    chars: Res<Characters>,
    time: Res<Time>,
    actors: Query<(&Actor, &Transform)>,
) {
    for (role, cmd) in queue.0.drain(..) {
        if !may_issue(role, &cmd, |e| owners.0.get(&e).copied()) {
            continue;
        }

        // DM only: change the skill check cooldown.
        if let GameCommand::SetCheckCooldown { seconds } = &cmd {
            let seconds = seconds.clamp(0.0, MAX_CHECK_COOLDOWN_SECS);
            cooldowns.0.set_duration(seconds);
            events.0.push(GameEvent::CheckCooldownSetting { seconds });
            say(&mut events, Audience::Dm, format!("Skill check cooldown set to {seconds:.0}s."));
            continue;
        }

        let Some(entity) = cmd.actor() else { continue };
        let Some(from) = position_of(&actors, entity) else { continue };

        match cmd {
            GameCommand::Move { dir, .. } => {
                paths.0.remove(&entity); // a movement key cancels click-to-move
                let step = Vec2::from(dir) * SPEED * time.delta_secs();
                let to = map.0.move_with_collision(from, (step.x, step.y), ACTOR_HALF);
                if to != from {
                    events.0.push(GameEvent::Moved { entity, pos: to });
                }
            }
            GameCommand::MoveTo { target, .. } => {
                // Route around the traps this player knows about.
                let avoid = owners
                    .0
                    .get(&entity)
                    .and_then(|p| knowledge.0.get(p))
                    .map(|k| obstacles.0.avoided_tiles(k))
                    .unwrap_or_default();
                // An unreachable click leaves any walk in progress alone.
                if let Some(path) = map.0.find_path(from, target, |c, r| avoid.contains(&(c, r))) {
                    paths.0.insert(entity, path.into());
                }
            }
            GameCommand::Perceive { at, .. } => perceive(
                entity,
                at,
                from,
                &owners,
                &chars,
                &map.0,
                &obstacles.0,
                &mut knowledge,
                &mut cooldowns.0,
                &mut rng.0,
                &mut events,
            ),
            GameCommand::Stealth { .. } => stealth(
                entity,
                &owners,
                &chars,
                &mut cooldowns.0,
                &mut rng.0,
                &mut events,
            ),
            GameCommand::Attempt { obstacle, approach, .. } => {
                paths.0.remove(&entity); // attempting something means standing still
                let occupied: Vec<(i32, i32)> = actors
                    .iter()
                    .map(|(_, tf)| map.0.world_to_tile(tf.translation.x, tf.translation.y))
                    .collect();
                attempt(
                    entity,
                    obstacle,
                    approach,
                    from,
                    &occupied,
                    &owners,
                    &chars,
                    &mut map.0,
                    &mut obstacles.0,
                    &knowledge,
                    &mut cooldowns.0,
                    &mut rng.0,
                    &mut events,
                );
            }
            GameCommand::SetCheckCooldown { .. } => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn perceive(
    entity: EntityId,
    at: Option<(f32, f32)>,
    from: (f32, f32),
    owners: &Owners,
    chars: &Characters,
    map: &TileMap,
    obstacles: &ObstacleSet,
    knowledge: &mut PlayerKnowledge,
    cooldowns: &mut Cooldowns<PlayerId>,
    rng: &mut Rng,
    events: &mut EventQueue,
) {
    let audience = audience_for(owners, entity);
    let (Some(&player), Some(profile)) = (owners.0.get(&entity), chars.0.get(&entity)) else {
        say(events, audience, "This creature can't make Perception checks yet.");
        return;
    };
    if !check_ready(player, audience, cooldowns, events) {
        return;
    }

    // A clicked spot must be close enough and in line of sight.
    let origin = match at {
        None => from,
        Some(spot) => {
            if dist_tiles(from, spot) > LOOK_RANGE_TILES || !map.line_of_sight(from, spot) {
                say(events, audience, "You can't see that spot well enough to search it.");
                return;
            }
            spot
        }
    };

    start_cooldown(player, audience, cooldowns, events);
    let roll = roll_skill(profile, Skill::Perception, RollMode::Normal, rng);
    let k = knowledge.0.entry(player).or_default();
    let found = obstacles.perception_scan(map, from, origin, SCAN_RADIUS_TILES, roll.total, k);

    let rolled = format!("Perception {} (d20 {} {:+})", roll.total, roll.natural, roll.modifier);
    if found.is_empty() {
        // Same message whether nothing is there or the roll just missed.
        say(events, audience, format!("{rolled}: you notice nothing unusual."));
    }
    for id in found {
        let Some(o) = obstacles.get(id) else { continue };
        say(events, audience, format!("{rolled}: you find a {}!", o.name));
        events.0.push(revealed(audience, o));
    }
}

fn stealth(
    entity: EntityId,
    owners: &Owners,
    chars: &Characters,
    cooldowns: &mut Cooldowns<PlayerId>,
    rng: &mut Rng,
    events: &mut EventQueue,
) {
    let audience = audience_for(owners, entity);
    let (Some(&player), Some(profile)) = (owners.0.get(&entity), chars.0.get(&entity)) else {
        say(events, audience, "This creature can't make Stealth checks yet.");
        return;
    };
    if !check_ready(player, audience, cooldowns, events) {
        return;
    }
    start_cooldown(player, audience, cooldowns, events);
    let roll = roll_skill(profile, Skill::Stealth, RollMode::Normal, rng);
    say(
        events,
        audience,
        format!(
            "Stealth {} (d20 {} {:+}). Hiding takes effect once the vision rules arrive.",
            roll.total, roll.natural, roll.modifier
        ),
    );
}

#[allow(clippy::too_many_arguments)]
fn attempt(
    entity: EntityId,
    id: ObstacleId,
    approach: usize,
    from: (f32, f32),
    occupied: &[(i32, i32)],
    owners: &Owners,
    chars: &Characters,
    map: &mut TileMap,
    obstacles: &mut ObstacleSet,
    knowledge: &PlayerKnowledge,
    cooldowns: &mut Cooldowns<PlayerId>,
    rng: &mut Rng,
    events: &mut EventQueue,
) {
    let audience = audience_for(owners, entity);
    let (Some(&player), Some(profile)) = (owners.0.get(&entity), chars.0.get(&entity)) else {
        return;
    };
    let Some(o) = obstacles.get(id) else { return };
    let none = Knowledge::default();
    let k = knowledge.0.get(&player).unwrap_or(&none);
    if !o.active || !o.known_to(k) {
        return;
    }
    if dist_tiles(from, map.tile_center(o.tile.0, o.tile.1)) > ATTEMPT_RANGE_TILES {
        say(events, audience, format!("You need to be right next to the {}.", o.name));
        return;
    }
    let Some(ap) = o.approaches.get(approach) else { return };
    if !check_ready(player, audience, cooldowns, events) {
        return;
    }

    // Is there room for it to work? Checked before rolling so a doomed
    // attempt doesn't use up the cooldown.
    let actor_tile = map.world_to_tile(from.0, from.1);
    let plan = match obstacles.plan_effect(map, occupied, actor_tile, o, ap.effect) {
        Ok(plan) => plan,
        Err(why) => {
            say(events, audience, why);
            return;
        }
    };

    let (name, kind, tile, springs, skill, dc, effect) =
        (o.name.clone(), o.kind, o.tile, o.springs_on_fail, ap.skill, ap.dc, ap.effect);

    start_cooldown(player, audience, cooldowns, events);
    let result = skill_check(profile, skill, dc, RollMode::Normal, rng);
    let rolled = format!(
        "{} {} (d20 {} {:+})",
        skill.name(),
        result.roll.total,
        result.roll.natural,
        result.roll.modifier
    );

    if !result.success {
        if kind == ObstacleKind::Trap && springs {
            say(events, audience, format!("{rolled}: you fail to disarm the {name}!"));
            spring_trap(obstacles, id, events);
        } else {
            say(events, audience, format!("{rolled}: you fail. You can try again."));
        }
        return;
    }

    match effect {
        Effect::Clear => {
            obstacles.resolve(id);
            if kind == ObstacleKind::Barrier {
                map.extra_blocked.remove(&tile);
            }
            let verb = if kind == ObstacleKind::Trap { "disarm" } else { "clear" };
            say(events, audience, format!("{rolled}: you {verb} the {name}."));
            events.0.push(GameEvent::Resolved { obstacle: id });
        }
        Effect::Push | Effect::Pull => {
            if let Some(to) = plan.obstacle_to {
                if kind == ObstacleKind::Barrier {
                    map.extra_blocked.remove(&tile);
                    map.extra_blocked.insert(to);
                }
                obstacles.move_to(id, to);
                if let Some(back) = plan.actor_to {
                    let pos = map.tile_center(back.0, back.1);
                    events.0.push(GameEvent::Moved { entity, pos });
                }
                let verb = if effect == Effect::Push { "push" } else { "pull" };
                say(events, audience, format!("{rolled}: you {verb} the {name} 5 feet."));
                // Redraw it on its new tile.
                if let Some(o) = obstacles.get(id) {
                    events.0.push(revealed(Audience::Everyone, o));
                }
            }
        }
        Effect::Leap => {
            if let Some(land) = plan.actor_to {
                let pos = map.tile_center(land.0, land.1);
                events.0.push(GameEvent::Moved { entity, pos });
            }
            say(events, audience, format!("{rolled}: you leap over the {name}."));
        }
    }
}

/// "Server" side: walk entities along their paths, one frame's worth at a time.
fn follow_paths(
    time: Res<Time>,
    map: Res<WorldMap>,
    mut paths: ResMut<Paths>,
    mut events: ResMut<EventQueue>,
    actors: Query<(&Actor, &Transform)>,
) {
    let travel = SPEED * time.delta_secs();
    paths.0.retain(|id, waypoints| {
        let Some(start) = position_of(&actors, *id) else {
            return false;
        };
        let start = Vec2::new(start.0, start.1);
        let mut pos = start;
        let mut budget = travel;

        while budget > 0.0 {
            let Some(&next) = waypoints.front() else { break };
            let to_next = Vec2::from(next) - pos;
            let dist = to_next.length();
            let reached = dist <= budget;
            let step = if reached { to_next } else { to_next / dist * budget };
            let moved = map.0.move_with_collision((pos.x, pos.y), (step.x, step.y), ACTOR_HALF);
            pos = Vec2::new(moved.0, moved.1);
            if reached {
                budget -= dist;
                waypoints.pop_front();
            } else {
                budget = 0.0;
            }
        }

        let moved_any = pos != start;
        if moved_any {
            events.0.push(GameEvent::Moved { entity: *id, pos: (pos.x, pos.y) });
        }
        // Keep walking only if there is more path and we aren't stuck.
        moved_any && !waypoints.is_empty()
    });
}

/// Characters standing on an active trap spring it, hidden or not.
fn trigger_traps(
    owners: Res<Owners>,
    map: Res<WorldMap>,
    mut obstacles: ResMut<Obstacles>,
    mut events: ResMut<EventQueue>,
    actors: Query<(&Actor, &Transform)>,
) {
    for entity in owners.0.keys() {
        let Some(pos) = position_of(&actors, *entity) else { continue };
        let tile = map.0.world_to_tile(pos.0, pos.1);
        let Some(id) = obstacles.0.active_trap_at(tile) else { continue };
        spring_trap(&mut obstacles.0, id, &mut events);
    }
}

/// Passive Perception: flag hidden things nearby as "something is here".
fn passive_perception(
    owners: Res<Owners>,
    chars: Res<Characters>,
    map: Res<WorldMap>,
    obstacles: Res<Obstacles>,
    mut knowledge: ResMut<PlayerKnowledge>,
    mut events: ResMut<EventQueue>,
    actors: Query<(&Actor, &Transform)>,
) {
    for (entity, player) in owners.0.iter() {
        let (Some(profile), Some(pos)) = (chars.0.get(entity), position_of(&actors, *entity))
        else {
            continue;
        };
        let k = knowledge.0.entry(*player).or_default();
        let flagged = obstacles.0.passive_scan(
            &map.0,
            pos,
            PASSIVE_RANGE_TILES,
            profile.passive(Skill::Perception),
            k,
        );
        for id in flagged {
            let Some(o) = obstacles.0.get(id) else { continue };
            let audience = Audience::Player(*player);
            events.0.push(GameEvent::Sensed { audience, obstacle: id, tile: o.tile });
            say(&mut events, audience, "Something nearby seems off (marked with an X).");
        }
    }
}
