use std::collections::HashMap;

use bevy::prelude::*;
use dnd_world::{TileKind, TileMap, TILE_SIZE};

use crate::layers;
use crate::states::{AppState, SessionEntity};

/// Bevy wrapper so the map can be a resource.
#[derive(Resource)]
pub struct WorldMap(pub TileMap);

fn tile_color(kind: TileKind) -> Color {
    match kind {
        TileKind::Grass => Color::srgb(0.30, 0.55, 0.28),
        TileKind::Path => Color::srgb(0.65, 0.55, 0.38),
        TileKind::Water => Color::srgb(0.20, 0.40, 0.70),
        TileKind::Wall => Color::srgb(0.35, 0.35, 0.38),
    }
}

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(WorldMap(TileMap::demo()))
            // A fresh map for every session (barriers modify it).
            .add_systems(OnEnter(AppState::MainMenu), reset_world)
            .add_systems(
                OnTransition {
                    exited: AppState::MainMenu,
                    entered: AppState::InGame,
                },
                spawn_map,
            );
    }
}

fn reset_world(mut world: ResMut<WorldMap>) {
    world.0 = TileMap::demo();
}

fn spawn_map(
    mut commands: Commands,
    world: Res<WorldMap>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let map = &world.0;
    // Slightly oversized so neighboring tiles never leave hairline gaps.
    let mesh = meshes.add(Rectangle::new(TILE_SIZE + 0.5, TILE_SIZE + 0.5));
    let handles: HashMap<TileKind, Handle<ColorMaterial>> = TileKind::ALL
        .iter()
        .map(|k| (*k, materials.add(tile_color(*k))))
        .collect();

    for y in 0..map.height {
        for x in 0..map.width {
            let kind = map.tiles[y * map.width + x];
            let (px, py) = map.tile_to_world(x, y);
            commands.spawn((
                SessionEntity,
                Mesh2d(mesh.clone()),
                MeshMaterial2d(handles[&kind].clone()),
                Transform::from_xyz(px, py, layers::GROUND),
            ));
        }
    }
}
