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

/// Who decides what a creature does. Wired into the server in Phase 05b.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Controller {
    Ai,
    Player(PlayerId),
    Dm,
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
    /// DM only: change how long players wait between skill checks.
    SetCheckCooldown { seconds: f32 },
}

impl GameCommand {
    /// The entity a command acts on. None for DM-only commands.
    pub fn actor(&self) -> Option<EntityId> {
        match self {
            GameCommand::Move { entity, .. }
            | GameCommand::MoveTo { entity, .. }
            | GameCommand::Perceive { entity, .. }
            | GameCommand::Stealth { entity }
            | GameCommand::Attempt { entity, .. } => Some(*entity),
            GameCommand::SetCheckCooldown { .. } => None,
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
            (Audience::Everyone, _) => true,
            (Audience::Dm, Role::Dm) => true,
            (Audience::Dm, _) => false,
            (Audience::Player(p), Role::Player(q)) => p == q,
            (Audience::Player(_), Role::Dm) => true,
        }
    }
}

/// A fact. Only the server produces these.
#[derive(Clone, Debug)]
pub enum GameEvent {
    Moved { entity: EntityId, pos: (f32, f32) },
    /// A line for the message log.
    Log { audience: Audience, text: String },
    /// Passive Perception noticed that *something* is on a tile (not what).
    Sensed { audience: Audience, obstacle: ObstacleId, tile: (i32, i32) },
    /// The audience now knows what this obstacle is (or where it moved to).
    /// `approaches` holds display labels only; DCs stay secret.
    Revealed {
        audience: Audience,
        obstacle: ObstacleId,
        kind: ObstacleKind,
        tile: (i32, i32),
        name: String,
        approaches: Vec<String>,
    },
    /// Disarmed, cleared or sprung. Everyone sees it go.
    Resolved { obstacle: ObstacleId },
    /// A skill check was just rolled: this long until the next one.
    CheckCooldownStarted { audience: Audience, seconds: f32 },
    /// The session's skill check cooldown length (set by the DM).
    CheckCooldownSetting { seconds: f32 },
}

pub fn may_issue(
    role: Role,
    cmd: &GameCommand,
    owner_of: impl Fn(EntityId) -> Option<PlayerId>,
) -> bool {
    match role {
        Role::Dm => true,
        Role::Player(p) => cmd.actor().is_some_and(|e| owner_of(e) == Some(p)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_players_and_monsters_are_hostile() {
        assert!(Team::Players.hostile_to(Team::Monsters));
        assert!(Team::Monsters.hostile_to(Team::Players));
        assert!(!Team::Players.hostile_to(Team::Players));
        assert!(!Team::Monsters.hostile_to(Team::Monsters));
        assert!(!Team::Neutral.hostile_to(Team::Players));
        assert!(!Team::Players.hostile_to(Team::Neutral));
    }
	
    fn all_commands(e: u32) -> Vec<GameCommand> {
        let entity = EntityId(e);
        vec![
            GameCommand::Move { entity, dir: (1.0, 0.0) },
            GameCommand::MoveTo { entity, target: (0.0, 0.0) },
            GameCommand::Perceive { entity, at: None },
            GameCommand::Stealth { entity },
            GameCommand::Attempt { entity, obstacle: ObstacleId(1), approach: 0 },
        ]
    }

    fn owner(e: EntityId) -> Option<PlayerId> {
        if e == EntityId(1) { Some(PlayerId(0)) } else { None }
    }

    #[test]
    fn dm_can_command_anything() {
        for e in [1, 100] {
            for cmd in all_commands(e) {
                assert!(may_issue(Role::Dm, &cmd, owner));
            }
        }
    }

    #[test]
    fn player_commands_only_own_entity() {
        let me = Role::Player(PlayerId(0));
        for cmd in all_commands(1) {
            assert!(may_issue(me, &cmd, owner), "{cmd:?}");
            assert!(!may_issue(Role::Player(PlayerId(7)), &cmd, owner), "{cmd:?}");
        }
        for cmd in all_commands(100) {
            assert!(!may_issue(me, &cmd, owner), "{cmd:?}");
        }
    }

    #[test]
    fn only_the_dm_changes_rules() {
        let cmd = GameCommand::SetCheckCooldown { seconds: 5.0 };
        assert!(may_issue(Role::Dm, &cmd, owner));
        assert!(!may_issue(Role::Player(PlayerId(0)), &cmd, owner));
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
    }
}
