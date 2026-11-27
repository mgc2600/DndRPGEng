use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use dnd_net::{may_issue, EntityId, GameCommand, GameEvent, PlayerId, Role};

use crate::camera::CameraTarget;
use crate::layers;
use crate::menu::SessionConfig;
use crate::states::AppState;
use crate::world::WorldMap;

const PLAYER_ENTITY: EntityId = EntityId(1);
const ENEMY_ENTITY: EntityId = EntityId(100);
const SPEED: f32 = 120.0;
const ACTOR_HALF: f32 = 12.0;

#[derive(Component)]
struct Actor(EntityId);

#[derive(Resource, Default)]
struct CommandQueue(Vec<(Role, GameCommand)>);

#[derive(Resource, Default)]
struct EventQueue(Vec<GameEvent>);

#[derive(Resource, Default)]
struct Owners(HashMap<EntityId, PlayerId>);

/// Server side: waypoints each entity is walking along (click-to-move).
#[derive(Resource, Default)]
struct Paths(HashMap<EntityId, VecDeque<(f32, f32)>>);

/// The entity this screen's role controls.
fn controlled_entity(role: Role) -> EntityId {
    match role {
        Role::Player(_) => PLAYER_ENTITY,
        Role::Dm => ENEMY_ENTITY,
    }
}

pub struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CommandQueue>()
            .init_resource::<EventQueue>()
            .init_resource::<Owners>()
            .init_resource::<Paths>()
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
                    gather_input,
                    gather_click,
                    apply_commands,
                    follow_paths,
                    apply_events,
                )
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

fn spawn_world(
    mut commands: Commands,
    cfg: Res<SessionConfig>,
    mut owners: ResMut<Owners>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    owners.0.clear();
    let mesh = meshes.add(Rectangle::new(ACTOR_HALF * 2.0, ACTOR_HALF * 2.0));

    if let Role::Player(p) = cfg.role {
        owners.0.insert(PLAYER_ENTITY, p);
        commands.spawn((
            Actor(PLAYER_ENTITY),
            CameraTarget,
            Mesh2d(mesh.clone()),
            MeshMaterial2d(materials.add(Color::srgb(0.95, 0.80, 0.20))),
            Transform::from_xyz(-60.0, 0.0, layers::ACTORS),
        ));
    }

    // The enemy has no owner: only the DM (or, later, the AI) can move it.
    let mut enemy = commands.spawn((
        Actor(ENEMY_ENTITY),
        Mesh2d(mesh),
        MeshMaterial2d(materials.add(Color::srgb(0.85, 0.20, 0.20))),
        Transform::from_xyz(60.0, 0.0, layers::ACTORS),
    ));
    // In DM mode there's no player character, so the camera follows the enemy you control.
    if matches!(cfg.role, Role::Dm) {
        enemy.insert(CameraTarget);
    }
}

/// "Client" side: WASD becomes a Move request.
fn gather_input(
    keys: Res<ButtonInput<KeyCode>>,
    cfg: Res<SessionConfig>,
    mut queue: ResMut<CommandQueue>,
) {
    let mut dir = Vec2::ZERO;
    if keys.pressed(KeyCode::KeyW) { dir.y += 1.0; }
    if keys.pressed(KeyCode::KeyS) { dir.y -= 1.0; }
    if keys.pressed(KeyCode::KeyA) { dir.x -= 1.0; }
    if keys.pressed(KeyCode::KeyD) { dir.x += 1.0; }
    if dir != Vec2::ZERO {
        let d = dir.normalize();
        queue.0.push((
            cfg.role,
            GameCommand::Move { entity: controlled_entity(cfg.role), dir: (d.x, d.y) },
        ));
    }
}

/// "Client" side: a left click becomes a MoveTo request.
fn gather_click(
    mouse: Res<ButtonInput<MouseButton>>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    cfg: Res<SessionConfig>,
    mut queue: ResMut<CommandQueue>,
) {
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let (Ok(window), Ok((camera, cam_tf))) = (window.single(), camera.single()) else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok(world) = camera.viewport_to_world_2d(cam_tf, cursor) else {
        return;
    };
    queue.0.push((
        cfg.role,
        GameCommand::MoveTo {
            entity: controlled_entity(cfg.role),
            target: (world.x, world.y),
        },
    ));
}

fn position_of(actors: &Query<(&Actor, &Transform)>, id: EntityId) -> Option<(f32, f32)> {
    actors
        .iter()
        .find(|(a, _)| a.0 == id)
        .map(|(_, tf)| (tf.translation.x, tf.translation.y))
}

/// "Server" side: validate each request and act on it.
fn apply_commands(
    mut queue: ResMut<CommandQueue>,
    mut events: ResMut<EventQueue>,
    mut paths: ResMut<Paths>,
    owners: Res<Owners>,
    map: Res<WorldMap>,
    time: Res<Time>,
    actors: Query<(&Actor, &Transform)>,
) {
    for (role, cmd) in queue.0.drain(..) {
        if !may_issue(role, &cmd, |e| owners.0.get(&e).copied()) {
            continue;
        }
        match cmd {
            GameCommand::Move { entity, dir } => {
                paths.0.remove(&entity); // a movement key cancels click-to-move
                let Some(from) = position_of(&actors, entity) else { continue };
                let step = Vec2::from(dir) * SPEED * time.delta_secs();
                let to = map.0.move_with_collision(from, (step.x, step.y), ACTOR_HALF);
                if to != from {
                    events.0.push(GameEvent::Moved { entity, pos: to });
                }
            }
            GameCommand::MoveTo { entity, target } => {
                let Some(from) = position_of(&actors, entity) else { continue };
                // An unreachable click leaves any walk in progress alone.
                if let Some(path) = map.0.find_path(from, target, |_, _| false) {
                    paths.0.insert(entity, path.into());
                }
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

/// Anyone applies events to what's on screen. Remote clients will do the same.
fn apply_events(mut events: ResMut<EventQueue>, mut actors: Query<(&Actor, &mut Transform)>) {
    for ev in events.0.drain(..) {
        let GameEvent::Moved { entity, pos } = ev;
        if let Some((_, mut tf)) = actors.iter_mut().find(|(a, _)| a.0 == entity) {
            tf.translation.x = pos.0;
            tf.translation.y = pos.1;
        }
    }
}
