use bevy::prelude::*;

use crate::states::AppState;

/// Put this on whichever entity the local screen should follow.
#[derive(Component)]
pub struct CameraTarget;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, follow_target.run_if(in_state(AppState::InGame)))
            .add_systems(OnEnter(AppState::MainMenu), reset_camera);
    }
}

fn reset_camera(mut camera: Query<&mut Transform, With<Camera2d>>) {
    if let Ok(mut tf) = camera.single_mut() {
        tf.translation.x = 0.0;
        tf.translation.y = 0.0;
    }
}

fn follow_target(
    time: Res<Time>,
    target: Query<&Transform, (With<CameraTarget>, Without<Camera2d>)>,
    mut camera: Query<&mut Transform, With<Camera2d>>,
) {
    let (Ok(target), Ok(mut cam)) = (target.single(), camera.single_mut()) else {
        return;
    };
    let goal = target.translation.truncate();
    let current = cam.translation.truncate();
    // Smooth follow that behaves the same at any frame rate
    let t = 1.0 - (-8.0 * time.delta_secs()).exp();
    let next = current.lerp(goal, t);
    cam.translation.x = next.x;
    cam.translation.y = next.y;
}
