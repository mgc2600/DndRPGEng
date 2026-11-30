//! The inventory panel: [I] opens it, number keys equip, unequip or use.

use bevy::prelude::*;
use dnd_net::{GameCommand, GameEvent, InventoryLine, InventoryView, Role};

use crate::client::{driving, Roster, Selected};
use crate::menu::SessionConfig;
use crate::session::{clear_events, CommandQueue, EventQueue, GameSet};
use crate::states::{AppState, SessionEntity};

const NUMBER_KEYS: [KeyCode; 9] = [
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

/// While open, the number keys belong to the panel instead of obstacles.
#[derive(Resource, Default)]
pub struct InventoryPanel {
    pub open: bool,
}

/// The last pack the server sent this player.
#[derive(Resource, Default)]
pub struct MyInventory(pub Option<InventoryView>);

#[derive(Component)]
struct PanelText;

pub struct InventoryUiPlugin;

impl Plugin for InventoryUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<InventoryPanel>()
            .init_resource::<MyInventory>()
            .add_systems(OnEnter(AppState::MainMenu), reset_panel)
            .add_systems(
                OnTransition {
                    exited: AppState::MainMenu,
                    entered: AppState::InGame,
                },
                spawn_panel,
            )
            .add_systems(OnEnter(AppState::Paused), hide_panel)
            .add_systems(OnExit(AppState::Paused), show_panel)
            .add_systems(Update, (toggle_panel, panel_keys).chain().in_set(GameSet::Input))
            .add_systems(
                Update,
                apply_inventory.in_set(GameSet::Apply).before(clear_events),
            )
            .add_systems(Update, update_panel.in_set(GameSet::Hud));
    }
}

fn reset_panel(mut commands: Commands) {
    commands.insert_resource(InventoryPanel::default());
    commands.insert_resource(MyInventory::default());
}

fn spawn_panel(mut commands: Commands) {
    commands.spawn((
        SessionEntity,
        PanelText,
        Text::new(""),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(12.0),
            top: Val::Px(12.0),
            padding: UiRect::all(Val::Px(8.0)),
            max_width: Val::Px(440.0),
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.7)),
    ));
}

fn hide_panel(mut q: Query<&mut Visibility, With<PanelText>>) {
    for mut v in &mut q {
        *v = Visibility::Hidden;
    }
}

fn show_panel(mut q: Query<&mut Visibility, With<PanelText>>) {
    for mut v in &mut q {
        *v = Visibility::Inherited;
    }
}

/// The rows a number key can act on, in the order they are numbered.
fn actionable(view: &InventoryView) -> Vec<&InventoryLine> {
    view.lines.iter().filter(|l| l.action.is_some()).take(9).collect()
}

fn toggle_panel(
    keys: Res<ButtonInput<KeyCode>>,
    cfg: Res<SessionConfig>,
    mut panel: ResMut<InventoryPanel>,
) {
    if matches!(cfg.role, Role::Player(_)) && keys.just_pressed(KeyCode::KeyI) {
        panel.open = !panel.open;
    }
}

fn panel_keys(
    keys: Res<ButtonInput<KeyCode>>,
    cfg: Res<SessionConfig>,
    selected: Res<Selected>,
    roster: Res<Roster>,
    panel: Res<InventoryPanel>,
    mine: Res<MyInventory>,
    mut queue: ResMut<CommandQueue>,
) {
    if !panel.open {
        return;
    }
    let (Some(me), Some(view)) = (driving(cfg.role, &selected, &roster), mine.0.as_ref()) else {
        return;
    };
    let rows = actionable(view);
    for (i, key) in NUMBER_KEYS.iter().enumerate() {
        if !keys.just_pressed(*key) {
            continue;
        }
        if let Some(line) = rows.get(i) {
            queue.0.push((
                cfg.role,
                GameCommand::UseItem { entity: me, item: line.id.clone() },
            ));
        }
    }
}

fn apply_inventory(events: Res<EventQueue>, cfg: Res<SessionConfig>, mut mine: ResMut<MyInventory>) {
    if !matches!(cfg.role, Role::Player(_)) {
        return;
    }
    for ev in &events.0 {
        if let GameEvent::InventoryChanged { audience, view } = ev {
            if audience.includes(cfg.role) {
                mine.0 = Some(view.clone());
            }
        }
    }
}

fn update_panel(
    panel: Res<InventoryPanel>,
    mine: Res<MyInventory>,
    mut q: Query<(&mut Text, &mut Node), With<PanelText>>,
) {
    let Ok((mut text, mut node)) = q.single_mut() else { return };
    let show = panel.open && mine.0.is_some();
    node.display = if show { Display::Flex } else { Display::None };
    let Some(view) = mine.0.as_ref().filter(|_| show) else { return };

    let mut s = format!(
        "INVENTORY    AC {}    [I] close\nWeight {:.1} / {:.0} lb    {}\n",
        view.armor_class, view.weight_lb, view.capacity_lb, view.coins
    );
    let mut n = 0;
    for line in &view.lines {
        let qty = if line.qty > 1 { format!(" x{}", line.qty) } else { String::new() };
        let tag = if line.equipped { " (equipped)" } else { "" };
        match &line.action {
            Some(verb) if n < 9 => {
                n += 1;
                s += &format!("\n[{n}] {}{qty}{tag} - {verb}", line.name);
            }
            _ => s += &format!("\n     {}{qty}{tag}", line.name),
        }
    }
    s += "\n\nPress a number to equip, unequip or use.";

    if text.0 != s {
        text.0 = s;
    }
}
