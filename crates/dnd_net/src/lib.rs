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
    Move { entity: EntityId, dir: (f32, f32) },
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
    match (role, cmd) {
        (Role::Dm, _) => true,
        (Role::Player(p), GameCommand::Move { entity, .. }) => owner_of(*entity) == Some(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mv(e: u32) -> GameCommand {
        GameCommand::Move { entity: EntityId(e), dir: (1.0, 0.0) }
    }
    fn owner(e: EntityId) -> Option<PlayerId> {
        if e == EntityId(1) { Some(PlayerId(0)) } else { None }
    }

    #[test]
    fn dm_can_move_anything() {
        assert!(may_issue(Role::Dm, &mv(1), owner));
        assert!(may_issue(Role::Dm, &mv(100), owner));
    }
    #[test]
    fn player_moves_only_own_entity() {
        assert!(may_issue(Role::Player(PlayerId(0)), &mv(1), owner));
        assert!(!may_issue(Role::Player(PlayerId(0)), &mv(100), owner));
        assert!(!may_issue(Role::Player(PlayerId(7)), &mv(1), owner));
    }
}
