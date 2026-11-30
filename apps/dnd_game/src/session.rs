use std::collections::{HashMap, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use dnd_ai::{think, AiConfig, AiMemory, AiSelf, Other, WorldView};
use dnd_items::ItemDb;
use dnd_net::{
    may_issue, Audience, Controller, EntityId, GameCommand, GameEvent, PlayerId, Role, Team,
};
use dnd_rules::checks::{roll_skill, skill_check, RollMode};
use dnd_rules::cooldown::Cooldowns;
use dnd_rules::dice::Rng;
use dnd_rules::skills::{Abilities, CheckProfile, Proficiency, Skill};
use dnd_world::obstacles::{
    dist_tiles, Approach, Effect, Knowledge, Obstacle, ObstacleId, ObstacleKind, ObstacleSet,
};
use dnd_world::TileMap;

use crate::layers;
use crate::items::{serve_item_commands, Bags, Contents, ItemData, Loot};
use crate::menu::SessionConfig;
use crate::states::{AppState, SessionEntity};
use crate::world::WorldMap;

const PLAYER_ENTITY: EntityId = EntityId(1);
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

/// Everything the server knows about one creature.
struct Creature {
    name: String,
    team: Team,
    controller: Controller,
    profile: CheckProfile,
    /// Where an AI creature wanders around and returns to.
    home: (f32, f32),
}

#[derive(Resource, Default)]
struct Creatures(HashMap<EntityId, Creature>);

/// Waypoints each entity is walking along (click-to-move).
#[derive(Resource, Default)]
struct Paths(HashMap<EntityId, VecDeque<(f32, f32)>>);

/// The truth about every obstacle. Only the server reads this.
#[derive(Resource, Default)]
struct Obstacles(ObstacleSet);

#[derive(Resource, Default)]
struct PlayerKnowledge(HashMap<PlayerId, Knowledge>);

/// One shared cooldown per player for every skill check. The DM sets its length.
#[derive(Resource, Default)]
struct CheckCooldowns(Cooldowns<PlayerId>);

/// Seconds of play on the server. Frozen while paused.
#[derive(Resource, Default)]
struct ServerClock(f32);

#[derive(Resource, Default)]
struct AiSettings(AiConfig);

#[derive(Resource, Default)]
struct AiMemories(HashMap<EntityId, AiMemory>);

/// When the AI next gets to think (server seconds).
#[derive(Resource, Default)]
struct AiTimer(f32);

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

/// The player who drives this creature, if any.
fn owner_of(creatures: &Creatures, entity: EntityId) -> Option<PlayerId> {
    match creatures.0.get(&entity)?.controller {
        Controller::Player(p) => Some(p),
        _ => None,
    }
}

fn audience_for(creatures: &Creatures, entity: EntityId) -> Audience {
    owner_of(creatures, entity).map_or(Audience::Dm, Audience::Player)
}

pub fn position_of(actors: &Query<(&Actor, &Transform)>, id: EntityId) -> Option<(f32, f32)> {
    actors
        .iter()
        .find(|(a, _)| a.0 == id)
        .map(|(_, tf)| (tf.translation.x, tf.translation.y))
}

/// The tile every creature is standing on.
fn occupied_tiles(map: &TileMap, actors: &Query<(&Actor, &Transform)>) -> Vec<(i32, i32)> {
    actors
        .iter()
        .map(|(_, tf)| map.world_to_tile(tf.translation.x, tf.translation.y))
        .collect()
}

pub fn clear_events(mut events: ResMut<EventQueue>) {
    events.0.clear();
}

pub struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CommandQueue>()
            .init_resource::<EventQueue>()
            .init_resource::<Creatures>()
            .init_resource::<Paths>()
            .init_resource::<Obstacles>()
            .init_resource::<PlayerKnowledge>()
            .init_resource::<CheckCooldowns>()
            .init_resource::<ServerClock>()
            .init_resource::<AiSettings>()
            .init_resource::<AiMemories>()
            .init_resource::<AiTimer>()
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
                    tick_clock,
                    run_ai,
                    serve_item_commands,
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
    commands.insert_resource(Creatures::default());
    commands.insert_resource(Paths::default());
    commands.insert_resource(Obstacles::default());
    commands.insert_resource(PlayerKnowledge::default());
    commands.insert_resource(CheckCooldowns::default());
    commands.insert_resource(ServerClock::default());
    commands.insert_resource(AiMemories::default());
    commands.insert_resource(AiTimer::default());
}

/// Only counts while playing, so pausing freezes cooldowns and the AI.
fn tick_clock(
    time: Res<Time>,
    mut clock: ResMut<ServerClock>,
    mut cooldowns: ResMut<CheckCooldowns>,
) {
    clock.0 += time.delta_secs();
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

/// Placeholder goblin. Real monsters will come from data files.
fn monster_profile() -> CheckProfile {
    CheckProfile {
        abilities: Abilities {
            strength: 8,
            dexterity: 14,
            constitution: 10,
            intelligence: 10,
            wisdom: 8,
            charisma: 8,
        },
        level: 1,
        proficiencies: vec![(Skill::Stealth, Proficiency::Proficient)],
    }
}

fn team_color(team: Team) -> Color {
    match team {
        Team::Players => Color::srgb(0.95, 0.80, 0.20),
        Team::Monsters => Color::srgb(0.85, 0.20, 0.20),
        Team::Neutral => Color::srgb(0.60, 0.60, 0.70),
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
        open: false,
        locked: false,
    };

    // A locked door into the little hut in the northwest.
    let mut hut_door = obstacle(
        4,
        ObstacleKind::Door,
        "Hut door",
        (7, 22),
        None,
        false,
        vec![
            Approach::new("Pick the lock", Skill::SleightOfHand, 14, Effect::Unlock)
                .with_tool("thieves' tools"),
            Approach::new("Force it open", Skill::Athletics, 15, Effect::Unlock),
        ],
    );
    hut_door.locked = true;

    // A locked chest inside the hut.
    let mut chest = obstacle(
        5,
        ObstacleKind::Container,
        "Old chest",
        (8, 25),
        None,
        false,
        vec![
            Approach::new("Pick the lock", Skill::SleightOfHand, 13, Effect::Unlock)
                .with_tool("thieves' tools"),
            Approach::new("Force it open", Skill::Athletics, 15, Effect::Unlock),
        ],
    );
    chest.locked = true;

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
            hut_door,
            chest,
        ],
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_world(
    mut commands: Commands,
    cfg: Res<SessionConfig>,
    mut creatures: ResMut<Creatures>,
    mut map: ResMut<WorldMap>,
    mut obstacles: ResMut<Obstacles>,
    mut events: ResMut<EventQueue>,
    cooldowns: Res<CheckCooldowns>,
    items: Res<ItemData>,
    mut bags: ResMut<Bags>,
    mut loot: ResMut<Loot>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    creatures.0.clear();
    let mesh = meshes.add(Rectangle::new(ACTOR_HALF * 2.0, ACTOR_HALF * 2.0));

    // In id order, so every screen sees the same list.
    let mut roster: Vec<(EntityId, Creature)> = Vec::new();
    if let Role::Player(p) = cfg.role {
        roster.push((
            PLAYER_ENTITY,
            Creature {
                name: "Hero".to_string(),
                team: Team::Players,
                controller: Controller::Player(p),
                profile: demo_profile(),
                home: (-60.0, 0.0),
            },
        ));
    }
    // Monsters start on AI. In DM mode the DM can take any of them over.
    for (id, name, tile) in [(100, "Goblin A", (20, 4)), (101, "Goblin B", (38, 16))] {
        roster.push((
            EntityId(id),
            Creature {
                name: name.to_string(),
                team: Team::Monsters,
                controller: Controller::Ai,
                profile: monster_profile(),
                home: map.0.tile_center(tile.0, tile.1),
            },
        ));
    }
    for (id, c) in roster {
        events.0.push(GameEvent::Spawned {
            entity: id,
            name: c.name.clone(),
            team: c.team,
            controller: c.controller,
        });
        commands.spawn((
            SessionEntity,
            Actor(id),
            Mesh2d(mesh.clone()),
            MeshMaterial2d(materials.add(team_color(c.team))),
            Transform::from_xyz(c.home.0, c.home.1, layers::ACTORS),
        ));
        // Player characters get a pack with the starting kit.
        if let Controller::Player(p) = c.controller {
            events.0.push(bags.add_character(&items.0, id, p, c.profile.abilities));
        }
        creatures.0.insert(id, c);
    }

    events.0.push(GameEvent::CheckCooldownSetting { seconds: cooldowns.0.duration() });

    obstacles.0 = demo_obstacles();
    loot.0.clear();
    loot.0.insert(
        ObstacleId(5),
        Contents {
            items: vec![
                ("Longsword".to_string(), 1),
                ("Potion of Healing".to_string(), 1),
                ("Torch".to_string(), 2),
            ],
            coins_cp: 5000, // 50 gp
        },
    );
    // Barriers and closed doors block the map.
    obstacles.0.apply_to_map(&mut map.0);
    for o in &obstacles.0.obstacles {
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
    // An unlocked door or chest has nothing left to attempt; [E] handles it.
    let attemptable =
        !(matches!(o.kind, ObstacleKind::Door | ObstacleKind::Container) && !o.locked);
    GameEvent::Revealed {
        audience,
        obstacle: o.id,
        kind: o.kind,
        tile: o.tile,
        name: o.name.clone(),
        approaches: if attemptable {
            o.approaches
                .iter()
                .map(|a| match &a.tool {
                    Some(tool) => format!("{} ({}, needs {})", a.label, a.skill.name(), tool),
                    None => format!("{} ({})", a.label, a.skill.name()),
                })
                .collect()
        } else {
            Vec::new()
        },
        open: o.open,
        locked: o.locked,
    }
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

/// The AI thinks a few times a second. Its commands go through the same
/// permission check as anyone else's, so it can't cheat.
#[allow(clippy::too_many_arguments)]
fn run_ai(
    clock: Res<ServerClock>,
    settings: Res<AiSettings>,
    map: Res<WorldMap>,
    creatures: Res<Creatures>,
    mut timer: ResMut<AiTimer>,
    mut memories: ResMut<AiMemories>,
    mut rng: ResMut<GameRng>,
    mut queue: ResMut<CommandQueue>,
    actors: Query<(&Actor, &Transform)>,
) {
    if clock.0 < timer.0 {
        return;
    }
    timer.0 = clock.0 + settings.0.think_interval_secs;

    // Fixed order, so the same seed plays out the same way.
    let mut ids: Vec<EntityId> = creatures.0.keys().copied().collect();
    ids.sort_by_key(|id| id.0);

    // What each AI creature can look at: everyone's position.
    let others: Vec<Other> = ids
        .iter()
        .filter_map(|id| {
            let c = creatures.0.get(id)?;
            let pos = position_of(&actors, *id)?;
            Some(Other {
                id: *id,
                team: c.team,
                pos,
                alive: true,
                // Hide arrives with the vision rules.
                hidden_stealth: None,
            })
        })
        .collect();
    let view = WorldView { map: &map.0, others: &others, now: clock.0 };

    for id in ids {
        let Some(c) = creatures.0.get(&id) else { continue };
        if c.controller != Controller::Ai {
            continue;
        }
        let Some(pos) = position_of(&actors, id) else { continue };
        let me = AiSelf {
            id,
            team: c.team,
            pos,
            home: c.home,
            passive_perception: c.profile.passive(Skill::Perception),
        };
        let memory = memories.0.entry(id).or_default();
        for cmd in think(&settings.0, &me, memory, &view, &mut rng.0) {
            queue.0.push((Role::Ai, cmd));
        }
    }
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
    mut creatures: ResMut<Creatures>,
    mut ai_memories: ResMut<AiMemories>,
    mut rng: ResMut<GameRng>,
    mut bags: ResMut<Bags>,
    mut loot: ResMut<Loot>,
    items: Res<ItemData>,
    time: Res<Time>,
    actors: Query<(&Actor, &Transform)>,
) {
    for (role, cmd) in queue.0.drain(..) {
        if !may_issue(role, &cmd, |e| creatures.0.get(&e).map(|c| c.controller)) {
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

        // DM only: take over a creature, or hand it back to the AI.
        if let GameCommand::SetController { entity, controller } = &cmd {
            let (entity, controller) = (*entity, *controller);
            let here = position_of(&actors, entity);
            if let Some(c) = creatures.0.get_mut(&entity) {
                c.controller = controller;
                paths.0.remove(&entity);
                ai_memories.0.remove(&entity);
                // A released creature settles where it stands.
                if controller == Controller::Ai {
                    if let Some(pos) = here {
                        c.home = pos;
                    }
                }
                events.0.push(GameEvent::ControllerChanged { entity, controller });
                let line = format!("{} is now {}.", c.name, controller.label());
                say(&mut events, Audience::Dm, line);
            }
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
                let avoid = owner_of(&creatures, entity)
                    .and_then(|p| knowledge.0.get(&p))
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
                &creatures,
                &map.0,
                &obstacles.0,
                &mut knowledge,
                &mut cooldowns.0,
                &mut rng.0,
                &mut events,
            ),
            GameCommand::Stealth { .. } => {
                stealth(entity, &creatures, &mut cooldowns.0, &mut rng.0, &mut events)
            }
            GameCommand::Attempt { obstacle, approach, .. } => {
                paths.0.remove(&entity); // attempting something means standing still
                let occupied = occupied_tiles(&map.0, &actors);
                let has_tool = |name: &str| bags.has_named(&items.0, entity, name);
                attempt(
                    entity,
                    obstacle,
                    approach,
                    from,
                    &occupied,
                    &creatures,
                    &mut map.0,
                    &mut obstacles.0,
                    &knowledge,
                    &has_tool,
                    &mut cooldowns.0,
                    &mut rng.0,
                    &mut events,
                );
            }
            GameCommand::Interact { obstacle, .. } => {
                paths.0.remove(&entity); // using something means standing still
                let occupied = occupied_tiles(&map.0, &actors);
                interact_with(
                    entity,
                    obstacle,
                    from,
                    &occupied,
                    &creatures,
                    &items.0,
                    &mut bags,
                    &mut loot,
                    &mut map.0,
                    &mut obstacles.0,
                    &mut events,
                );
            }
            GameCommand::UseItem { .. }
            | GameCommand::SetCheckCooldown { .. }
            | GameCommand::SetController { .. } => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn perceive(
    entity: EntityId,
    at: Option<(f32, f32)>,
    from: (f32, f32),
    creatures: &Creatures,
    map: &TileMap,
    obstacles: &ObstacleSet,
    knowledge: &mut PlayerKnowledge,
    cooldowns: &mut Cooldowns<PlayerId>,
    rng: &mut Rng,
    events: &mut EventQueue,
) {
    let audience = audience_for(creatures, entity);
    let (Some(player), Some(creature)) = (owner_of(creatures, entity), creatures.0.get(&entity))
    else {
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
    let roll = roll_skill(&creature.profile, Skill::Perception, RollMode::Normal, rng);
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
    creatures: &Creatures,
    cooldowns: &mut Cooldowns<PlayerId>,
    rng: &mut Rng,
    events: &mut EventQueue,
) {
    let audience = audience_for(creatures, entity);
    let (Some(player), Some(creature)) = (owner_of(creatures, entity), creatures.0.get(&entity))
    else {
        say(events, audience, "This creature can't make Stealth checks yet.");
        return;
    };
    if !check_ready(player, audience, cooldowns, events) {
        return;
    }
    start_cooldown(player, audience, cooldowns, events);
    let roll = roll_skill(&creature.profile, Skill::Stealth, RollMode::Normal, rng);
    say(
        events,
        audience,
        format!(
            "Stealth {} (d20 {} {:+}). Hiding takes effect once the vision rules arrive.",
            roll.total, roll.natural, roll.modifier
        ),
    );
}

/// Use what's next to you without a skill check: open or close a door, or
/// open a chest and take what's inside. No skill check, so no cooldown.
#[allow(clippy::too_many_arguments)]
fn interact_with(
    entity: EntityId,
    id: ObstacleId,
    from: (f32, f32),
    occupied: &[(i32, i32)],
    creatures: &Creatures,
    db: &ItemDb,
    bags: &mut Bags,
    loot: &mut Loot,
    map: &mut TileMap,
    obstacles: &mut ObstacleSet,
    events: &mut EventQueue,
) {
    let audience = audience_for(creatures, entity);
    let Some(o) = obstacles.get(id) else { return };
    if !o.active || !matches!(o.kind, ObstacleKind::Door | ObstacleKind::Container) {
        return;
    }
    let (name, kind, locked, tile) = (o.name.clone(), o.kind, o.locked, o.tile);
    if dist_tiles(from, map.tile_center(tile.0, tile.1)) > ATTEMPT_RANGE_TILES {
        say(events, audience, format!("You need to be right next to the {name}."));
        return;
    }
    if locked {
        say(events, audience, format!("The {name} is locked."));
        return;
    }

    if kind == ObstacleKind::Container {
        if !bags.has_bag(entity) {
            say(events, audience, "You have nothing to carry it in.");
            return;
        }
        match obstacles.open_container(id) {
            Ok(()) => {
                let contents = loot.0.remove(&id).unwrap_or_default();
                let found = bags.take_loot(db, entity, contents);
                say(events, audience, format!("You open the {name}. {}", found.summary));
                if let Some(view) = found.view {
                    events.0.push(GameEvent::InventoryChanged { audience, view });
                }
                if let Some(o) = obstacles.get(id) {
                    events.0.push(revealed(Audience::Everyone, o));
                }
            }
            Err(_) => say(events, audience, format!("The {name} is empty.")),
        }
        return;
    }

    match obstacles.toggle_door(id, occupied) {
        Ok(open) => {
            obstacles.apply_to_map(map);
            let verb = if open { "open" } else { "close" };
            say(events, audience, format!("You {verb} the {name}."));
            if let Some(o) = obstacles.get(id) {
                events.0.push(revealed(Audience::Everyone, o));
            }
        }
        Err(why) => say(events, audience, why),
    }
}

#[allow(clippy::too_many_arguments)]
fn attempt(
    entity: EntityId,
    id: ObstacleId,
    approach: usize,
    from: (f32, f32),
    occupied: &[(i32, i32)],
    creatures: &Creatures,
    map: &mut TileMap,
    obstacles: &mut ObstacleSet,
    knowledge: &PlayerKnowledge,
    has_tool: &dyn Fn(&str) -> bool,
    cooldowns: &mut Cooldowns<PlayerId>,
    rng: &mut Rng,
    events: &mut EventQueue,
) {
    let audience = audience_for(creatures, entity);
    let (Some(player), Some(creature)) = (owner_of(creatures, entity), creatures.0.get(&entity))
    else {
        return;
    };
    let Some(o) = obstacles.get(id) else { return };
    let none = Knowledge::default();
    let k = knowledge.0.get(&player).unwrap_or(&none);
    if !o.active || !o.known_to(k) {
        return;
    }
    // An unlocked door or chest has nothing to attempt; [E] opens it.
    if matches!(o.kind, ObstacleKind::Door | ObstacleKind::Container) && !o.locked {
        return;
    }
    if dist_tiles(from, map.tile_center(o.tile.0, o.tile.1)) > ATTEMPT_RANGE_TILES {
        say(events, audience, format!("You need to be right next to the {}.", o.name));
        return;
    }
    let Some(ap) = o.approaches.get(approach) else { return };
    // A missing tool is caught before rolling, so it doesn't use up the cooldown.
    if let Some(tool) = &ap.tool {
        if !has_tool(tool) {
            say(events, audience, format!("You need {tool} for that."));
            return;
        }
    }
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

    let (name, kind, springs, skill, dc, effect) =
        (o.name.clone(), o.kind, o.springs_on_fail, ap.skill, ap.dc, ap.effect);

    start_cooldown(player, audience, cooldowns, events);
    let result = skill_check(&creature.profile, skill, dc, RollMode::Normal, rng);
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
            obstacles.apply_to_map(map);
            let verb = if kind == ObstacleKind::Trap { "disarm" } else { "clear" };
            say(events, audience, format!("{rolled}: you {verb} the {name}."));
            events.0.push(GameEvent::Resolved { obstacle: id });
        }
        Effect::Push | Effect::Pull => {
            if let Some(to) = plan.obstacle_to {
                obstacles.move_to(id, to);
                obstacles.apply_to_map(map);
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
        Effect::Unlock => {
            obstacles.unlock(id);
            say(events, audience, format!("{rolled}: you unlock the {name}."));
            if let Some(o) = obstacles.get(id) {
                events.0.push(revealed(Audience::Everyone, o));
            }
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

/// Player characters standing on an active trap spring it, hidden or not.
/// (Monsters ignore traps for now.)
fn trigger_traps(
    creatures: Res<Creatures>,
    map: Res<WorldMap>,
    mut obstacles: ResMut<Obstacles>,
    mut events: ResMut<EventQueue>,
    actors: Query<(&Actor, &Transform)>,
) {
    for (entity, _) in creatures
        .0
        .iter()
        .filter(|(_, c)| matches!(c.controller, Controller::Player(_)))
    {
        let Some(pos) = position_of(&actors, *entity) else { continue };
        let tile = map.0.world_to_tile(pos.0, pos.1);
        let Some(id) = obstacles.0.active_trap_at(tile) else { continue };
        spring_trap(&mut obstacles.0, id, &mut events);
    }
}

/// Passive Perception: flag hidden things nearby as "something is here".
fn passive_perception(
    creatures: Res<Creatures>,
    map: Res<WorldMap>,
    obstacles: Res<Obstacles>,
    mut knowledge: ResMut<PlayerKnowledge>,
    mut events: ResMut<EventQueue>,
    actors: Query<(&Actor, &Transform)>,
) {
    for (entity, c) in creatures.0.iter() {
        let Controller::Player(player) = c.controller else { continue };
        let Some(pos) = position_of(&actors, *entity) else { continue };
        let k = knowledge.0.entry(player).or_default();
        let flagged = obstacles.0.passive_scan(
            &map.0,
            pos,
            PASSIVE_RANGE_TILES,
            c.profile.passive(Skill::Perception),
            k,
        );
        for id in flagged {
            let Some(o) = obstacles.0.get(id) else { continue };
            let audience = Audience::Player(player);
            events.0.push(GameEvent::Sensed { audience, obstacle: id, tile: o.tile });
            say(&mut events, audience, "Something nearby seems off (marked with an X).");
        }
    }
}
