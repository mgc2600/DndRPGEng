//! Shared protocol: who can ask for what, and what the server tells people.
//! No Bevy dependency.

use dnd_world::obstacles::{ObstacleId, ObstacleKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlayerId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntityId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Player(PlayerId),
    Dm,
    /// The server acting for creatures the AI controls. Never a person.
    Ai,
}

/// Which side a creature is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Team {
    Players,
    Monsters,
    Neutral,
}

impl Team {
    /// Would these two sides fight each other on sight?
    pub fn hostile_to(self, other: Team) -> bool {
        matches!(
            (self, other),
            (Team::Players, Team::Monsters) | (Team::Monsters, Team::Players)
        )
    }
}

/// Who decides what a creature does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Controller {
    Ai,
    Player(PlayerId),
    Dm,
}

impl Controller {
    /// Is a request from `role` coming from whoever drives this creature?
    pub fn is_driven_by(self, role: Role) -> bool {
        match (self, role) {
            (Controller::Ai, Role::Ai) => true,
            (Controller::Dm, Role::Dm) => true,
            (Controller::Player(a), Role::Player(b)) => a == b,
            _ => false,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Controller::Ai => "AI-controlled",
            Controller::Dm => "under DM control",
            Controller::Player(_) => "player-controlled",
        }
    }
}

/// A request. Anyone can send one; the server decides whether it happens.
#[derive(Clone, Debug)]
pub enum GameCommand {
    /// Held-key movement (WASD). Cancels any click-to-move in progress.
    Move { entity: EntityId, dir: (f32, f32) },
    /// Click-to-move. The server finds the path.
    MoveTo { entity: EntityId, target: (f32, f32) },
    /// Perception check. `at: None` scans around the actor; `Some(point)`
    /// scans around a spot the actor can see.
    Perceive { entity: EntityId, at: Option<(f32, f32)> },
    Stealth { entity: EntityId },
    /// Try one of a known obstacle's approaches (an index into the list the
    /// player was shown).
    Attempt { entity: EntityId, obstacle: ObstacleId, approach: usize },
    /// Use something next to you without a skill check: open or close a door.
    Interact { entity: EntityId, obstacle: ObstacleId },
    /// Equip, unequip or use an item from the actor's pack, by item id.
    UseItem { entity: EntityId, item: String },
    /// DM only: change how long players wait between skill checks.
    SetCheckCooldown { seconds: f32 },
    /// DM only: take over a creature, or hand it back to the AI.
    SetController { entity: EntityId, controller: Controller },
}

impl GameCommand {
    /// The entity a command acts on. None for DM-only commands.
    pub fn actor(&self) -> Option<EntityId> {
        match self {
            GameCommand::Move { entity, .. }
            | GameCommand::MoveTo { entity, .. }
            | GameCommand::Perceive { entity, .. }
            | GameCommand::Stealth { entity }
            | GameCommand::Attempt { entity, .. }
            | GameCommand::Interact { entity, .. }
            | GameCommand::UseItem { entity, .. } => Some(*entity),
            GameCommand::SetCheckCooldown { .. } | GameCommand::SetController { .. } => None,
        }
    }
}

/// Who gets to see an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    Everyone,
    /// One player. The DM sees what players see.
    Player(PlayerId),
    /// DM only.
    Dm,
}

impl Audience {
    pub fn includes(self, role: Role) -> bool {
        match (self, role) {
            (_, Role::Ai) => false, // the AI never watches a screen
            (Audience::Everyone, _) => true,
            (Audience::Dm, Role::Dm) => true,
            (Audience::Dm, _) => false,
            (Audience::Player(p), Role::Player(q)) => p == q,
            (Audience::Player(_), Role::Dm) => true,
        }
    }
}

/// One row of a player's pack, ready to show.
#[derive(Clone, Debug)]
pub struct InventoryLine {
    pub id: String,
    pub name: String,
    pub qty: u32,
    pub equipped: bool,
    /// What a number key would do with it: "Equip", "Unequip", "Use", or None.
    pub action: Option<String>,
}

/// A player's whole pack as the server wants them to see it.
#[derive(Clone, Debug, Default)]
pub struct InventoryView {
    pub lines: Vec<InventoryLine>,
    pub coins: String,
    pub weight_lb: f32,
    pub capacity_lb: f32,
    pub armor_class: i32,
}

/// A fact. Only the server produces these.
#[derive(Clone, Debug)]
pub enum GameEvent {
    Moved { entity: EntityId, pos: (f32, f32) },
    /// A creature entered the world.
    Spawned { entity: EntityId, name: String, team: Team, controller: Controller },
    /// A creature changed hands (DM took over, or released it to the AI).
    ControllerChanged { entity: EntityId, controller: Controller },
    /// A line for the message log.
    Log { audience: Audience, text: String },
    /// Passive Perception noticed that *something* is on a tile (not what).
    Sensed { audience: Audience, obstacle: ObstacleId, tile: (i32, i32) },
    /// The audience now knows what this obstacle is, or its state changed
    /// (it moved, a door opened or was unlocked). `approaches` holds display
    /// labels only; DCs stay secret. `open` and `locked` matter for doors.
    Revealed {
        audience: Audience,
        obstacle: ObstacleId,
        kind: ObstacleKind,
        tile: (i32, i32),
        name: String,
        approaches: Vec<String>,
        open: bool,
        locked: bool,
    },
    /// Disarmed, cleared or sprung. Everyone sees it go.
    Resolved { obstacle: ObstacleId },
    /// A player's pack changed (or was first handed out).
    InventoryChanged { audience: Audience, view: InventoryView },
    /// A skill check was just rolled: this long until the next one.
    CheckCooldownStarted { audience: Audience, seconds: f32 },
    /// The session's skill check cooldown length (set by the DM).
    CheckCooldownSetting { seconds: f32 },
}

/// May `role` send this command? `controller_of` says who drives each creature.
pub fn may_issue(
    role: Role,
    cmd: &GameCommand,
    controller_of: impl Fn(EntityId) -> Option<Controller>,
) -> bool {
    match role {
        Role::Dm => true,
        _ => cmd
            .actor()
            .and_then(|e| controller_of(e))
            .is_some_and(|c| c.is_driven_by(role)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_commands(e: u32) -> Vec<GameCommand> {
        let entity = EntityId(e);
        vec![
            GameCommand::Move { entity, dir: (1.0, 0.0) },
            GameCommand::MoveTo { entity, target: (0.0, 0.0) },
            GameCommand::Perceive { entity, at: None },
            GameCommand::Stealth { entity },
            GameCommand::Attempt { entity, obstacle: ObstacleId(1), approach: 0 },
            GameCommand::Interact { entity, obstacle: ObstacleId(4) },
            GameCommand::UseItem { entity, item: "dagger".to_string() },
        ]
    }

    /// 1 = a player's hero, 100 = an AI creature, 101 = a DM-driven creature.
    fn controller(e: EntityId) -> Option<Controller> {
        match e.0 {
            1 => Some(Controller::Player(PlayerId(0))),
            100 => Some(Controller::Ai),
            101 => Some(Controller::Dm),
            _ => None,
        }
    }

    #[test]
    fn dm_can_command_anything() {
        for e in [1, 100, 101] {
            for cmd in all_commands(e) {
                assert!(may_issue(Role::Dm, &cmd, controller));
            }
        }
    }

    #[test]
    fn player_commands_only_own_entity() {
        let me = Role::Player(PlayerId(0));
        for cmd in all_commands(1) {
            assert!(may_issue(me, &cmd, controller), "{cmd:?}");
            assert!(!may_issue(Role::Player(PlayerId(7)), &cmd, controller), "{cmd:?}");
        }
        for e in [100, 101] {
            for cmd in all_commands(e) {
                assert!(!may_issue(me, &cmd, controller), "{cmd:?}");
            }
        }
    }

    #[test]
    fn ai_commands_only_ai_controlled_creatures() {
        for cmd in all_commands(100) {
            assert!(may_issue(Role::Ai, &cmd, controller), "{cmd:?}");
        }
        // A player's hero, a DM-driven creature, and an unknown entity are off limits.
        for e in [1, 101, 999] {
            for cmd in all_commands(e) {
                assert!(!may_issue(Role::Ai, &cmd, controller), "{cmd:?}");
            }
        }
    }

    #[test]
    fn only_the_dm_changes_rules_and_control() {
        let rules = [
            GameCommand::SetCheckCooldown { seconds: 5.0 },
            GameCommand::SetController { entity: EntityId(100), controller: Controller::Dm },
        ];
        for cmd in &rules {
            assert!(may_issue(Role::Dm, cmd, controller));
            assert!(!may_issue(Role::Player(PlayerId(0)), cmd, controller));
            assert!(!may_issue(Role::Ai, cmd, controller));
        }
    }

    #[test]
    fn controllers_match_their_roles() {
        let p0 = Role::Player(PlayerId(0));
        assert!(Controller::Ai.is_driven_by(Role::Ai));
        assert!(Controller::Dm.is_driven_by(Role::Dm));
        assert!(Controller::Player(PlayerId(0)).is_driven_by(p0));
        assert!(!Controller::Player(PlayerId(1)).is_driven_by(p0));
        assert!(!Controller::Ai.is_driven_by(Role::Dm));
        assert!(!Controller::Dm.is_driven_by(Role::Ai));
    }

    #[test]
    fn audiences_route_correctly() {
        let me = Role::Player(PlayerId(0));
        let other = Role::Player(PlayerId(1));
        for role in [me, other, Role::Dm] {
            assert!(Audience::Everyone.includes(role));
        }
        assert!(Audience::Player(PlayerId(0)).includes(me));
        assert!(!Audience::Player(PlayerId(0)).includes(other));
        assert!(Audience::Player(PlayerId(0)).includes(Role::Dm));
        assert!(Audience::Dm.includes(Role::Dm));
        assert!(!Audience::Dm.includes(me));
        assert!(!Audience::Everyone.includes(Role::Ai));
    }

    #[test]
    fn only_players_and_monsters_are_hostile() {
        assert!(Team::Players.hostile_to(Team::Monsters));
        assert!(Team::Monsters.hostile_to(Team::Players));
        assert!(!Team::Players.hostile_to(Team::Players));
        assert!(!Team::Monsters.hostile_to(Team::Monsters));
        assert!(!Team::Neutral.hostile_to(Team::Players));
        assert!(!Team::Players.hostile_to(Team::Neutral));
    }
}
