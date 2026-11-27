use std::collections::HashMap;

use bevy::prelude::*;

use crate::layers;
use crate::states::AppState;

/// One tile = 5 feet, matching D&D's grid.
pub const TILE_SIZE: f32 = 32.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TileKind {
    Grass,
    Path,
    Water,
    Wall,
}

impl TileKind {
    pub const ALL: [TileKind; 4] = [
        TileKind::Grass,
        TileKind::Path,
        TileKind::Water,
        TileKind::Wall,
    ];

    pub fn color(self) -> Color {
        match self {
            TileKind::Grass => Color::srgb(0.30, 0.55, 0.28),
            TileKind::Path => Color::srgb(0.65, 0.55, 0.38),
            TileKind::Water => Color::srgb(0.20, 0.40, 0.70),
            TileKind::Wall => Color::srgb(0.35, 0.35, 0.38),
        }
    }

    // Used from Phase 04 (movement) and the vision sub-phase.
    #[allow(dead_code)]
    pub fn blocks_movement(self) -> bool {
        matches!(self, TileKind::Water | TileKind::Wall)
    }

    #[allow(dead_code)]
    pub fn blocks_sight(self) -> bool {
        matches!(self, TileKind::Wall)
    }
}

#[derive(Resource)]
pub struct TileMap {
    pub width: usize,
    pub height: usize,
    pub tiles: Vec<TileKind>,
}

impl TileMap {
    /// Placeholder map; real maps will load from RON files in campaigns/.
    pub fn demo() -> Self {
        let (width, height) = (48usize, 32usize);
        let mut tiles = vec![TileKind::Grass; width * height];
        for y in 0..height {
            for x in 0..width {
                tiles[y * width + x] = if x == 0 || y == 0 || x == width - 1 || y == height - 1 {
                    TileKind::Wall
                } else if (14..20).contains(&x) && (18..23).contains(&y) {
                    TileKind::Water
                } else if y == 15 {
                    TileKind::Path
                } else {
                    TileKind::Grass
                };
            }
        }
        Self { width, height, tiles }
    }

    /// World position of a tile's center. The map is centered on the origin.
    pub fn tile_to_world(&self, x: usize, y: usize) -> Vec2 {
        Vec2::new(
            (x as f32 - self.width as f32 / 2.0 + 0.5) * TILE_SIZE,
            (y as f32 - self.height as f32 / 2.0 + 0.5) * TILE_SIZE,
        )
    }
}

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(TileMap::demo()).add_systems(
            OnTransition {
                exited: AppState::MainMenu,
                entered: AppState::InGame,
            },
            spawn_map,
        );
    }
}

fn spawn_map(
    mut commands: Commands,
    map: Res<TileMap>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    // Slightly oversized so neighboring tiles never leave hairline gaps.
    let mesh = meshes.add(Rectangle::new(TILE_SIZE + 0.5, TILE_SIZE + 0.5));
    let handles: HashMap<TileKind, Handle<ColorMaterial>> = TileKind::ALL
        .iter()
        .map(|k| (*k, materials.add(k.color())))
        .collect();

    for y in 0..map.height {
        for x in 0..map.width {
            let kind = map.tiles[y * map.width + x];
            let pos = map.tile_to_world(x, y);
            commands.spawn((
                Mesh2d(mesh.clone()),
                MeshMaterial2d(handles[&kind].clone()),
                Transform::from_xyz(pos.x, pos.y, layers::GROUND),
            ));
        }
    }
}
