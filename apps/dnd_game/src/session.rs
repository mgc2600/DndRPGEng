use std::collections::HashMap;

use bevy::prelude::*;
use dnd_net::{may_issue, EntityId, GameCommand, GameEvent, PlayerId, Role};

use crate::menu::SessionConfig;
use crate::states::AppState;
use crate::camera::CameraTarget;
use crate::layers;

const PLAYER_ENTITY: EntityId = EntityId(1);
const ENEMY_ENTITY: EntityId = EntityId(100);
const SPEED: f32 = 120.0;

#[derive(Component)]
struct Actor(EntityId);

#[derive(Resource, Default)]
struct CommandQueue(Vec<(Role, GameCommand)>);

#[derive(Resource, Default)]
struct EventQueue(Vec<GameEvent>);

#[derive(Resource, Default)]
struct Owners(HashMap<EntityId, PlayerId>);

pub struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CommandQueue>()
            .init_resource::<EventQueue>()
            .init_resource::<Owners>()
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
                (gather_input, apply_commands, apply_events)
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
    let mesh = meshes.add(Rectangle::new(24.0, 24.0));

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

/// "Client" side: turn key presses into requests.
fn gather_input(
    keys: Res<ButtonInput<KeyCode>>,
    cfg: Res<SessionConfig>,
    mut queue: ResMut<CommandQueue>,
) {
    let entity = match cfg.role {
        Role::Player(_) => PLAYER_ENTITY,
        Role::Dm => ENEMY_ENTITY,
    };
    let mut dir = Vec2::ZERO;
    if keys.pressed(KeyCode::KeyW) { dir.y += 1.0; }
    if keys.pressed(KeyCode::KeyS) { dir.y -= 1.0; }
    if keys.pressed(KeyCode::KeyA) { dir.x -= 1.0; }
    if keys.pressed(KeyCode::KeyD) { dir.x += 1.0; }
    if dir != Vec2::ZERO {
        let d = dir.normalize();
        queue.0.push((cfg.role, GameCommand::Move { entity, dir: (d.x, d.y) }));
    }
}

/// "Server" side: validate each request, turn valid ones into events.
fn apply_commands(
    mut queue: ResMut<CommandQueue>,
    mut events: ResMut<EventQueue>,
    owners: Res<Owners>,
    time: Res<Time>,
    actors: Query<(&Actor, &Transform)>,
) {
    for (role, cmd) in queue.0.drain(..) {
        if !may_issue(role, &cmd, |e| owners.0.get(&e).copied()) {
            continue;
        }
        let GameCommand::Move { entity, dir } = cmd;
        if let Some((_, tf)) = actors.iter().find(|(a, _)| a.0 == entity) {
            let step = Vec2::from(dir) * SPEED * time.delta_secs();
            events.0.push(GameEvent::Moved {
                entity,
                pos: (tf.translation.x + step.x, tf.translation.y + step.y),
            });
        }
    }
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
