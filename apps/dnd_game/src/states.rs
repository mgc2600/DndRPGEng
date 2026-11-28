use bevy::prelude::*;

#[derive(States, Default, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AppState {
    #[default]
    MainMenu,
    InGame,
    Paused,
}

/// Everything spawned for one play session carries this, so leaving to the
/// main menu can clean it all up.
#[derive(Component)]
pub struct SessionEntity;
