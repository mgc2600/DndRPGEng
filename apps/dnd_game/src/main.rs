use bevy::prelude::*;

mod camera;
mod layers;
mod menu;
mod session;
mod states;
mod world;

use states::AppState;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "DnDRPGEng".into(),
                ..default()
            }),
            ..default()
        }))
        .init_state::<AppState>()
        .add_plugins((
            menu::MenuPlugin,
            session::SessionPlugin,
            world::WorldPlugin,
            camera::CameraPlugin,
        ))
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Camera2d);
        })
        .run();
}
