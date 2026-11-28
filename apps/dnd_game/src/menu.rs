use bevy::prelude::*;
use dnd_net::{PlayerId, Role};

use crate::states::{AppState, SessionEntity};

#[derive(Resource, Clone, Copy)]
pub struct SessionConfig {
    pub role: Role,
}

#[derive(Component)]
struct Overlay;

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::MainMenu), (spawn_menu, despawn_session))
            .add_systems(OnExit(AppState::MainMenu), despawn_overlay)
            .add_systems(OnEnter(AppState::Paused), spawn_pause)
            .add_systems(OnExit(AppState::Paused), despawn_overlay)
            .add_systems(Update, menu_input.run_if(in_state(AppState::MainMenu)))
            .add_systems(Update, (toggle_pause, exit_to_menu));
    }
}

fn label(text: &str) -> impl Bundle {
    (
        Overlay,
        Text::new(text),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(40.0),
            top: Val::Px(40.0),
            ..default()
        },
    )
}

fn spawn_menu(mut commands: Commands) {
    commands.spawn(label(
        "DnDRPGEng\n\n[1] Single player\n[2] Host - play a character\n[3] Host - Dungeon Master",
    ));
}

fn spawn_pause(mut commands: Commands) {
    commands.spawn(label("PAUSED\n\n[Esc] Resume\n[X] Exit to main menu"));
}

fn despawn_overlay(mut commands: Commands, q: Query<Entity, With<Overlay>>) {
    for e in &q {
        commands.entity(e).despawn();
    }
}

/// Remove everything the last session spawned.
fn despawn_session(mut commands: Commands, q: Query<Entity, With<SessionEntity>>) {
    for e in &q {
        commands.entity(e).despawn();
    }
}

fn menu_input(
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    mut next: ResMut<NextState<AppState>>,
) {
    let role = if keys.just_pressed(KeyCode::Digit1) || keys.just_pressed(KeyCode::Digit2) {
        Some(Role::Player(PlayerId(0)))
    } else if keys.just_pressed(KeyCode::Digit3) {
        Some(Role::Dm)
    } else {
        None
    };
    if let Some(role) = role {
        commands.insert_resource(SessionConfig { role });
        next.set(AppState::InGame);
    }
}

fn toggle_pause(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        match state.get() {
            AppState::InGame => next.set(AppState::Paused),
            AppState::Paused => next.set(AppState::InGame),
            AppState::MainMenu => {}
        }
    }
}

fn exit_to_menu(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::KeyX)
        && matches!(state.get(), AppState::InGame | AppState::Paused)
    {
        next.set(AppState::MainMenu);
    }
}
