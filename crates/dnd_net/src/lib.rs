//! Shared protocol: who can ask for what. No Bevy dependency.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlayerId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntityId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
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
}

impl GameCommand {
    /// The entity a command acts on. DM-only commands added later return None.
    pub fn actor(&self) -> Option<EntityId> {
        match self {
            GameCommand::Move { entity, .. } | GameCommand::MoveTo { entity, .. } => Some(*entity),
        }
    }
}

/// A fact. Only the server produces these.
#[derive(Clone, Debug)]
pub enum GameEvent {
    Moved { entity: EntityId, pos: (f32, f32) },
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

    fn mv(e: u32) -> GameCommand {
        GameCommand::Move { entity: EntityId(e), dir: (1.0, 0.0) }
    }
    fn goto(e: u32) -> GameCommand {
        GameCommand::MoveTo { entity: EntityId(e), target: (0.0, 0.0) }
    }
    fn owner(e: EntityId) -> Option<PlayerId> {
        if e == EntityId(1) { Some(PlayerId(0)) } else { None }
    }

    #[test]
    fn dm_can_command_anything() {
        for cmd in [mv(1), mv(100), goto(1), goto(100)] {
            assert!(may_issue(Role::Dm, &cmd, owner));
        }
    }

    #[test]
    fn player_commands_only_own_entity() {
        let me = Role::Player(PlayerId(0));
        assert!(may_issue(me, &mv(1), owner));
        assert!(may_issue(me, &goto(1), owner));
        assert!(!may_issue(me, &mv(100), owner));
        assert!(!may_issue(me, &goto(100), owner));
        assert!(!may_issue(Role::Player(PlayerId(7)), &goto(1), owner));
    }
}
