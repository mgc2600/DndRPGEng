use std::collections::{HashMap, VecDeque};
use std::f32::consts::FRAC_PI_4;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use dnd_net::{Controller, EntityId, GameCommand, GameEvent, Role, Team};
use dnd_rules::cooldown::DEFAULT_CHECK_COOLDOWN_SECS;
use dnd_world::obstacles::{dist_tiles, ObstacleId, ObstacleKind};
use dnd_world::TileMap;

use crate::camera::CameraTarget;
use crate::inventory_ui::InventoryPanel;
use crate::layers;
use crate::menu::SessionConfig;
use crate::session::{
    clear_events, position_of, Actor, CommandQueue, EventQueue, GameSet, ATTEMPT_RANGE_TILES,
};
use crate::states::{AppState, SessionEntity};
use crate::world::WorldMap;

/// After the first F, how long the game waits for the second F or a click.
const TARGETING_SECS: f32 = 5.0;
const MAX_LOG_LINES: usize = 8;
/// How much the DM's cooldown keys change it per press.
const COOLDOWN_STEP_SECS: f32 = 5.0;

const APPROACH_KEYS: [KeyCode; 9] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// Where the player is in a two-step action.
#[derive(Resource, Default, Clone, Copy)]
pub enum Targeting {
    #[default]
    Idle,
    /// F was pressed once: F again scans around you, a click scans around that spot.
    Perception { started: f32 },
}

#[derive(Resource, Default)]
pub struct MessageLog(pub VecDeque<String>);

pub fn push_log(log: &mut MessageLog, text: impl Into<String>) {
    log.0.push_back(text.into());
    while log.0.len() > MAX_LOG_LINES {
        log.0.pop_front();
    }
}

/// What this screen knows about skill check timing.
#[derive(Resource)]
pub struct CheckStatus {
    /// Seconds until this player's next skill check. Display only; the server decides.
    pub remaining: f32,
    /// The cooldown length the DM has set.
    pub cooldown_setting: f32,
}

impl Default for CheckStatus {
    fn default() -> Self {
        Self { remaining: 0.0, cooldown_setting: DEFAULT_CHECK_COOLDOWN_SECS }
    }
}

/// A creature this screen knows about.
pub struct RosterEntry {
    pub name: String,
    #[allow(dead_code)]
    pub team: Team,
    pub controller: Controller,
}

#[derive(Resource, Default)]
pub struct Roster(pub HashMap<EntityId, RosterEntry>);

/// The creature this screen is focused on: a player's hero, or whichever
/// creature the DM has selected. The camera follows it.
#[derive(Resource, Default)]
pub struct Selected(pub Option<EntityId>);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MarkLevel {
    /// Something is here (an X).
    Sensed,
    /// We know what it is.
    Revealed,
}

/// What this player's screen shows for one obstacle.
pub struct MarkView {
    pub level: MarkLevel,
    pub kind: Option<ObstacleKind>,
    pub name: String,
    pub tile: (i32, i32),
    pub approaches: Vec<String>,
    /// Doors only.
    pub open: bool,
    /// Doors only.
    pub locked: bool,
    pub entities: Vec<Entity>,
}

#[derive(Resource, Default)]
pub struct Marks(pub HashMap<ObstacleId, MarkView>);

pub struct ClientPlugin;

impl Plugin for ClientPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Targeting>()
            .init_resource::<MessageLog>()
            .init_resource::<Marks>()
            .init_resource::<CheckStatus>()
            .init_resource::<Roster>()
            .init_resource::<Selected>()
            .add_systems(OnEnter(AppState::MainMenu), reset_client)
            .add_systems(
                Update,
                (gather_input, gather_actions).chain().in_set(GameSet::Input),
            )
            .add_systems(
                Update,
                (
                    apply_moved,
                    apply_log,
                    apply_marks,
                    apply_cooldowns,
                    apply_roster,
                    retarget_camera,
                    tick_status,
                    clear_events,
                )
                    .chain()
                    .in_set(GameSet::Apply),
            );
    }
}

fn reset_client(mut commands: Commands) {
    commands.insert_resource(Targeting::default());
    commands.insert_resource(MessageLog::default());
    commands.insert_resource(Marks::default());
    commands.insert_resource(CheckStatus::default());
    commands.insert_resource(Roster::default());
    commands.insert_resource(Selected::default());
}

/// The creature this screen may currently move around: the selected one, but
/// only if this screen's role is the one driving it.
pub fn driving(role: Role, selected: &Selected, roster: &Roster) -> Option<EntityId> {
    let id = selected.0?;
    let entry = roster.0.get(&id)?;
    entry.controller.is_driven_by(role).then_some(id)
}

/// The next creature in id order after `current`, wrapping around.
fn next_selection(roster: &Roster, current: Option<EntityId>) -> Option<EntityId> {
    let mut ids: Vec<EntityId> = roster.0.keys().copied().collect();
    ids.sort_by_key(|e| e.0);
    if ids.is_empty() {
        return None;
    }
    match current.and_then(|c| ids.iter().position(|e| *e == c)) {
        Some(i) => Some(ids[(i + 1) % ids.len()]),
        None => Some(ids[0]),
    }
}

/// The (obstacle, approach index, label) options the player can pick with the
/// number keys: every known obstacle within reach.
pub fn nearby_options(
    marks: &Marks,
    map: &TileMap,
    pos: (f32, f32),
) -> Vec<(ObstacleId, usize, String)> {
    let mut near: Vec<(&ObstacleId, &MarkView)> = marks
        .0
        .iter()
        .filter(|(_, m)| {
            m.level == MarkLevel::Revealed
                && dist_tiles(pos, map.tile_center(m.tile.0, m.tile.1)) <= ATTEMPT_RANGE_TILES
        })
        .collect();
    near.sort_by_key(|(id, _)| **id);
    near.into_iter()
        .flat_map(|(id, m)| {
            m.approaches
                .iter()
                .enumerate()
                .map(move |(i, label)| (*id, i, format!("{}: {}", m.name, label)))
        })
        .take(9)
        .collect()
}

/// The closest door within reach, for the [E] key.
pub fn nearest_door<'a>(
    marks: &'a Marks,
    map: &TileMap,
    pos: (f32, f32),
) -> Option<(ObstacleId, &'a MarkView)> {
    let dist = |m: &MarkView| dist_tiles(pos, map.tile_center(m.tile.0, m.tile.1));
    marks
        .0
        .iter()
        .filter(|(_, m)| {
            matches!(m.kind, Some(ObstacleKind::Door | ObstacleKind::Container))
                && dist(m) <= ATTEMPT_RANGE_TILES
        })
        .min_by(|(_, a), (_, b)| dist(a).total_cmp(&dist(b)))
        .map(|(id, m)| (*id, m))
}

/// WASD becomes a Move request. Moving cancels a pending Perception target.
/// Movement is never limited by the skill check cooldown.
fn gather_input(
    keys: Res<ButtonInput<KeyCode>>,
    cfg: Res<SessionConfig>,
    selected: Res<Selected>,
    roster: Res<Roster>,
    mut targeting: ResMut<Targeting>,
    mut queue: ResMut<CommandQueue>,
) {
    let Some(entity) = driving(cfg.role, &selected, &roster) else { return };
    let mut dir = Vec2::ZERO;
    if keys.pressed(KeyCode::KeyW) { dir.y += 1.0; }
    if keys.pressed(KeyCode::KeyS) { dir.y -= 1.0; }
    if keys.pressed(KeyCode::KeyA) { dir.x -= 1.0; }
    if keys.pressed(KeyCode::KeyD) { dir.x += 1.0; }
    if dir != Vec2::ZERO {
        let d = dir.normalize();
        queue.0.push((cfg.role, GameCommand::Move { entity, dir: (d.x, d.y) }));
        *targeting = Targeting::Idle;
    }
}

fn on_cooldown(log: &mut MessageLog, remaining: f32) {
    push_log(log, format!("Skill checks are on cooldown ({:.0}s left).", remaining.ceil()));
}

/// F, C, E, the number keys, the DM's keys, and mouse clicks.
#[allow(clippy::too_many_arguments)]
fn gather_actions(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    actors: Query<(&Actor, &Transform)>,
    map: Res<WorldMap>,
    marks: Res<Marks>,
    roster: Res<Roster>,
    cfg: Res<SessionConfig>,
    status: Res<CheckStatus>,
    panel: Res<InventoryPanel>,
    mut selected: ResMut<Selected>,
    mut targeting: ResMut<Targeting>,
    mut queue: ResMut<CommandQueue>,
    mut log: ResMut<MessageLog>,
) {
    let driven = driving(cfg.role, &selected, &roster);
    let is_player = matches!(cfg.role, Role::Player(_));
    let now = time.elapsed_secs();
    let can_check = status.remaining <= 0.0;

    if let Targeting::Perception { started } = *targeting {
        if now - started > TARGETING_SECS {
            *targeting = Targeting::Idle;
        }
    }

    // Anyone who is driving a creature can open and close doors with E.
    if let Some(me) = driven {
        if keys.just_pressed(KeyCode::KeyE) {
            if let Some(pos) = position_of(&actors, me) {
                if let Some((door, _)) = nearest_door(&marks, &map.0, pos) {
                    queue.0.push((cfg.role, GameCommand::Interact { entity: me, obstacle: door }));
                }
            }
        }
    }

    if let Some(me) = driven.filter(|_| is_player) {
        if keys.just_pressed(KeyCode::KeyF) {
            if !can_check {
                on_cooldown(&mut log, status.remaining);
            } else if matches!(*targeting, Targeting::Perception { .. }) {
                // Second F: scan around yourself.
                queue.0.push((cfg.role, GameCommand::Perceive { entity: me, at: None }));
                *targeting = Targeting::Idle;
            } else {
                *targeting = Targeting::Perception { started: now };
            }
        }
        if keys.just_pressed(KeyCode::KeyC) {
            if can_check {
                queue.0.push((cfg.role, GameCommand::Stealth { entity: me }));
                *targeting = Targeting::Idle;
            } else {
                on_cooldown(&mut log, status.remaining);
            }
        }
        if let Some(pos) = position_of(&actors, me) {
            let options = nearby_options(&marks, &map.0, pos);
            for (i, key) in APPROACH_KEYS.iter().enumerate() {
                // While the inventory is open the number keys belong to it.
                if panel.open || !keys.just_pressed(*key) {
                    continue;
                }
                let Some((obstacle, approach, _)) = options.get(i) else { continue };
                if can_check {
                    queue.0.push((
                        cfg.role,
                        GameCommand::Attempt { entity: me, obstacle: *obstacle, approach: *approach },
                    ));
                } else {
                    on_cooldown(&mut log, status.remaining);
                }
            }
        }
    }

    if matches!(cfg.role, Role::Dm) {
        // Choose a creature; the camera follows it.
        if keys.just_pressed(KeyCode::Tab) {
            selected.0 = next_selection(&roster, selected.0);
        }
        // Take it over, or hand it back to the AI.
        if keys.just_pressed(KeyCode::KeyT) {
            if let Some(id) = selected.0 {
                let next = roster.0.get(&id).and_then(|e| match e.controller {
                    Controller::Dm => Some(Controller::Ai),
                    Controller::Ai => Some(Controller::Dm),
                    Controller::Player(_) => None,
                });
                if let Some(controller) = next {
                    queue.0.push((cfg.role, GameCommand::SetController { entity: id, controller }));
                }
            }
        }
        // Change how long players wait between skill checks.
        if keys.just_pressed(KeyCode::Minus) {
            let seconds = (status.cooldown_setting - COOLDOWN_STEP_SECS).max(0.0);
            queue.0.push((cfg.role, GameCommand::SetCheckCooldown { seconds }));
        }
        if keys.just_pressed(KeyCode::Equal) {
            let seconds = status.cooldown_setting + COOLDOWN_STEP_SECS;
            queue.0.push((cfg.role, GameCommand::SetCheckCooldown { seconds }));
        }
    }

    if mouse.just_pressed(MouseButton::Left) {
        let Some(me) = driven else { return };
        let (Ok(window), Ok((camera, cam_tf))) = (window.single(), camera.single()) else {
            return;
        };
        let Some(cursor) = window.cursor_position() else { return };
        let Ok(world) = camera.viewport_to_world_2d(cam_tf, cursor) else { return };
        let point = (world.x, world.y);

        if is_player && matches!(*targeting, Targeting::Perception { .. }) {
            queue.0.push((cfg.role, GameCommand::Perceive { entity: me, at: Some(point) }));
            *targeting = Targeting::Idle;
        } else {
            queue.0.push((cfg.role, GameCommand::MoveTo { entity: me, target: point }));
        }
    }
}

fn apply_moved(events: Res<EventQueue>, mut actors: Query<(&Actor, &mut Transform)>) {
    for ev in &events.0 {
        if let GameEvent::Moved { entity, pos } = ev {
            if let Some((_, mut tf)) = actors.iter_mut().find(|(a, _)| a.0 == *entity) {
                tf.translation.x = pos.0;
                tf.translation.y = pos.1;
            }
        }
    }
}

fn apply_log(events: Res<EventQueue>, cfg: Res<SessionConfig>, mut log: ResMut<MessageLog>) {
    for ev in &events.0 {
        if let GameEvent::Log { audience, text } = ev {
            if audience.includes(cfg.role) {
                push_log(&mut log, text.clone());
            }
        }
    }
}

fn apply_cooldowns(
    events: Res<EventQueue>,
    cfg: Res<SessionConfig>,
    mut status: ResMut<CheckStatus>,
) {
    for ev in &events.0 {
        match ev {
            GameEvent::CheckCooldownStarted { audience, seconds } if audience.includes(cfg.role) => {
                status.remaining = *seconds;
            }
            GameEvent::CheckCooldownSetting { seconds } => {
                status.cooldown_setting = *seconds;
            }
            _ => {}
        }
    }
}

/// Learn who exists and who controls them. A player focuses on their own
/// hero; the DM starts on the first creature.
fn apply_roster(
    events: Res<EventQueue>,
    cfg: Res<SessionConfig>,
    mut roster: ResMut<Roster>,
    mut selected: ResMut<Selected>,
) {
    for ev in &events.0 {
        match ev {
            GameEvent::Spawned { entity, name, team, controller } => {
                roster.0.insert(
                    *entity,
                    RosterEntry { name: name.clone(), team: *team, controller: *controller },
                );
                let mine = matches!(
                    (cfg.role, controller),
                    (Role::Player(p), Controller::Player(q)) if p == *q
                );
                let dm_start = matches!(cfg.role, Role::Dm) && selected.0.is_none();
                if mine || dm_start {
                    selected.0 = Some(*entity);
                }
            }
            GameEvent::ControllerChanged { entity, controller } => {
                if let Some(entry) = roster.0.get_mut(entity) {
                    entry.controller = *controller;
                }
            }
            _ => {}
        }
    }
}

/// The camera follows whichever creature is selected.
fn retarget_camera(
    selected: Res<Selected>,
    actors: Query<(Entity, &Actor, Has<CameraTarget>)>,
    mut commands: Commands,
) {
    for (entity, actor, has_target) in &actors {
        let wanted = selected.0 == Some(actor.0);
        if wanted && !has_target {
            commands.entity(entity).insert(CameraTarget);
        } else if !wanted && has_target {
            commands.entity(entity).remove::<CameraTarget>();
        }
    }
}

/// Counts down while playing (not while paused), like the server's clock.
fn tick_status(time: Res<Time>, mut status: ResMut<CheckStatus>) {
    if status.remaining > 0.0 {
        status.remaining = (status.remaining - time.delta_secs()).max(0.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_shape(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<ColorMaterial>,
    center: (f32, f32),
    size: (f32, f32),
    angle: f32,
    color: Color,
    z: f32,
) -> Entity {
    commands
        .spawn((
            SessionEntity,
            Mesh2d(meshes.add(Rectangle::new(size.0, size.1))),
            MeshMaterial2d(materials.add(color)),
            Transform::from_xyz(center.0, center.1, z)
                .with_rotation(Quat::from_rotation_z(angle)),
        ))
        .id()
}

fn despawn_mark(commands: &mut Commands, mark: MarkView) {
    for e in mark.entities {
        commands.entity(e).despawn();
    }
}

fn apply_marks(
    events: Res<EventQueue>,
    cfg: Res<SessionConfig>,
    world: Res<WorldMap>,
    mut marks: ResMut<Marks>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let base = layers::DECOR;
    let top = layers::DECOR + 0.1;
    for ev in &events.0 {
        match ev {
            GameEvent::Sensed { audience, obstacle, tile } if audience.includes(cfg.role) => {
                if marks.0.contains_key(obstacle) {
                    continue; // never downgrade what we already know
                }
                let c = world.0.tile_center(tile.0, tile.1);
                let yellow = Color::srgb(0.95, 0.85, 0.20);
                let entities = vec![
                    spawn_shape(&mut commands, &mut meshes, &mut materials, c, (22.0, 4.0), FRAC_PI_4, yellow, base),
                    spawn_shape(&mut commands, &mut meshes, &mut materials, c, (22.0, 4.0), -FRAC_PI_4, yellow, base),
                ];
                marks.0.insert(
                    *obstacle,
                    MarkView {
                        level: MarkLevel::Sensed,
                        kind: None,
                        name: String::new(),
                        tile: *tile,
                        approaches: Vec::new(),
                        open: false,
                        locked: false,
                        entities,
                    },
                );
            }
            GameEvent::Revealed { audience, obstacle, kind, tile, name, approaches, open, locked }
                if audience.includes(cfg.role) =>
            {
                // Also used to redraw an obstacle that moved or changed state.
                if let Some(old) = marks.0.remove(obstacle) {
                    despawn_mark(&mut commands, old);
                }
                let c = world.0.tile_center(tile.0, tile.1);
                let wood = Color::srgb(0.40, 0.25, 0.12);
                let entities = match kind {
                    // Orange diamond
                    ObstacleKind::Trap => vec![spawn_shape(
                        &mut commands, &mut meshes, &mut materials, c, (18.0, 18.0), FRAC_PI_4,
                        Color::srgb(0.90, 0.35, 0.10), base,
                    )],
                    // Brown block
                    ObstacleKind::Barrier => vec![spawn_shape(
                        &mut commands, &mut meshes, &mut materials, c, (28.0, 28.0), 0.0,
                        Color::srgb(0.50, 0.33, 0.18), base,
                    )],
                    // A chest: a wooden box with a red lock if locked, a gold clasp if
                    // shut, or a dark open lid once it has been emptied.
                    ObstacleKind::Container => {
                        let mut parts = vec![spawn_shape(
                            &mut commands, &mut meshes, &mut materials, c, (26.0, 20.0), 0.0,
                            Color::srgb(0.50, 0.32, 0.14), base,
                        )];
                        if *open {
                            parts.push(spawn_shape(
                                &mut commands, &mut meshes, &mut materials, (c.0, c.1 + 4.0), (26.0, 8.0), 0.0,
                                Color::srgb(0.20, 0.12, 0.05), top,
                            ));
                        } else if *locked {
                            parts.push(spawn_shape(
                                &mut commands, &mut meshes, &mut materials, c, (8.0, 8.0), 0.0,
                                Color::srgb(0.85, 0.15, 0.15), top,
                            ));
                        } else {
                            parts.push(spawn_shape(
                                &mut commands, &mut meshes, &mut materials, c, (6.0, 6.0), 0.0,
                                Color::srgb(0.95, 0.80, 0.20), top,
                            ));
                        }
                        parts
                    }
                    // An open door: a thin slab swung against the edge of its tile.
                    ObstacleKind::Door if *open => vec![spawn_shape(
                        &mut commands, &mut meshes, &mut materials, (c.0 - 12.0, c.1), (6.0, 30.0), 0.0,
                        wood, base,
                    )],
                    // A closed door: dark wood, with a gold knob, or a red lock if locked.
                    ObstacleKind::Door => {
                        let mut parts = vec![spawn_shape(
                            &mut commands, &mut meshes, &mut materials, c, (30.0, 30.0), 0.0, wood, base,
                        )];
                        if *locked {
                            parts.push(spawn_shape(
                                &mut commands, &mut meshes, &mut materials, c, (10.0, 10.0), 0.0,
                                Color::srgb(0.85, 0.15, 0.15), top,
                            ));
                        } else {
                            parts.push(spawn_shape(
                                &mut commands, &mut meshes, &mut materials, (c.0 + 9.0, c.1), (6.0, 6.0), 0.0,
                                Color::srgb(0.95, 0.80, 0.20), top,
                            ));
                        }
                        parts
                    }
                };
                marks.0.insert(
                    *obstacle,
                    MarkView {
                        level: MarkLevel::Revealed,
                        kind: Some(*kind),
                        name: name.clone(),
                        tile: *tile,
                        approaches: approaches.clone(),
                        open: *open,
                        locked: *locked,
                        entities,
                    },
                );
            }
            GameEvent::Resolved { obstacle } => {
                if let Some(old) = marks.0.remove(obstacle) {
                    despawn_mark(&mut commands, old);
                }
            }
            _ => {}
        }
    }
}
