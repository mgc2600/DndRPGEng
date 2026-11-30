use bevy::prelude::*;
use dnd_net::Role;
use dnd_world::obstacles::ObstacleKind;

use crate::client::{
    nearby_options, nearest_door, CheckStatus, Marks, MessageLog, Roster, Selected, Targeting,
};
use crate::menu::SessionConfig;
use crate::session::{position_of, Actor, GameSet};
use crate::states::{AppState, SessionEntity};
use crate::world::WorldMap;

#[derive(Component)]
struct CommandsText;

#[derive(Component)]
struct LogText;

type HudParts = Or<(With<CommandsText>, With<LogText>)>;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnTransition {
                exited: AppState::MainMenu,
                entered: AppState::InGame,
            },
            spawn_hud,
        )
        // The pause menu has the screen to itself.
        .add_systems(OnEnter(AppState::Paused), hide_hud)
        .add_systems(OnExit(AppState::Paused), show_hud)
        .add_systems(
            Update,
            (update_commands_text, update_log_text).in_set(GameSet::Hud),
        );
    }
}

fn panel(left: Val, top: Val, bottom: Val) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left,
        top,
        bottom,
        padding: UiRect::all(Val::Px(8.0)),
        max_width: Val::Px(560.0),
        ..default()
    }
}

fn spawn_hud(mut commands: Commands) {
    let backing = BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55));
    commands.spawn((
        SessionEntity,
        CommandsText,
        Text::new(""),
        panel(Val::Px(12.0), Val::Px(12.0), Val::Auto),
        backing,
    ));
    commands.spawn((
        SessionEntity,
        LogText,
        Text::new(""),
        panel(Val::Px(12.0), Val::Auto, Val::Px(12.0)),
        backing,
    ));
}

fn hide_hud(mut q: Query<&mut Visibility, HudParts>) {
    for mut v in &mut q {
        *v = Visibility::Hidden;
    }
}

fn show_hud(mut q: Query<&mut Visibility, HudParts>) {
    for mut v in &mut q {
        *v = Visibility::Inherited;
    }
}

#[allow(clippy::too_many_arguments)]
fn update_commands_text(
    cfg: Res<SessionConfig>,
    targeting: Res<Targeting>,
    status: Res<CheckStatus>,
    marks: Res<Marks>,
    map: Res<WorldMap>,
    roster: Res<Roster>,
    selected: Res<Selected>,
    actors: Query<(&Actor, &Transform)>,
    mut q: Query<&mut Text, With<CommandsText>>,
) {
    let Ok(mut text) = q.single_mut() else { return };
    let mut s = String::new();
    let pos = selected.0.and_then(|id| position_of(&actors, id));

    match cfg.role {
        Role::Player(_) => {
            s += "[WASD] Move\n[Click] Move to\n[E] Open / close a door\n[F] Perception Check\n[C] Stealth Check\n[I] Inventory\n[Esc] Pause\n[X] Exit to main menu";

            if status.remaining > 0.0 {
                s += &format!("\n\nSkill checks ready in {:.0}s", status.remaining.ceil());
            } else {
                s += "\n\nSkill checks: ready";
            }

            if matches!(*targeting, Targeting::Perception { .. }) {
                s += "\n\nPERCEPTION (30 ft radius)\n[F] again: around you\n[Click]: around a spot you can see";
            }
        }
        Role::Dm | Role::Ai => {
            s += "[Tab] Select creature\n[T] Take control / release to AI\n[WASD] Move  [Click] Move to\n[E] Open / close a door\n   (creatures you control)\n[Esc] Pause\n[X] Exit to main menu";
            if let Some(entry) = selected.0.and_then(|id| roster.0.get(&id)) {
                s += &format!("\n\nSelected: {} ({})", entry.name, entry.controller.label());
            }
            s += &format!(
                "\n\n[-] [=] Skill check cooldown: {:.0}s",
                status.cooldown_setting
            );
        }
    }

    // What the selected creature can do with what's next to it.
    if let Some(pos) = pos {
        if let Some((_, thing)) = nearest_door(&marks, &map.0, pos) {
            let chest = thing.kind == Some(ObstacleKind::Container);
            let line = if thing.locked {
                format!("[E] Try the locked {}", thing.name)
            } else if chest && thing.open {
                format!("The {} is empty", thing.name)
            } else if thing.open {
                format!("[E] Close {}", thing.name)
            } else {
                format!("[E] Open {}", thing.name)
            };
            s += &format!("\n\n{line}");
        }
        if matches!(cfg.role, Role::Player(_)) {
            let options = nearby_options(&marks, &map.0, pos);
            if !options.is_empty() {
                s += "\n";
                for (i, (_, _, label)) in options.iter().enumerate() {
                    s += &format!("\n[{}] {}", i + 1, label);
                }
            }
        }
    }

    if text.0 != s {
        text.0 = s;
    }
}

fn update_log_text(log: Res<MessageLog>, mut q: Query<(&mut Text, &mut Node), With<LogText>>) {
    let Ok((mut text, mut node)) = q.single_mut() else { return };
    node.display = if log.0.is_empty() { Display::None } else { Display::Flex };
    let s = log.0.iter().cloned().collect::<Vec<_>>().join("\n");
    if text.0 != s {
        text.0 = s;
    }
}
