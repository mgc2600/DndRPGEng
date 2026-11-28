use std::fmt;

use crate::types::ItemId;

#[derive(Debug, Clone, PartialEq)]
pub enum InvError {
    UnknownItem(ItemId),
    NotEnough(ItemId, u32),
    NotInPack(ItemId),
    CannotEquip(String),
    AlreadyAttuned(ItemId),
    AttunementLimit,
    DoesNotRequireAttunement(ItemId),
    NotAttuned(ItemId),
    InsufficientFunds,
    NotConsumable(ItemId),
    DuplicateId(ItemId),
    Io(String),
    Parse(String),
}

impl fmt::Display for InvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InvError::UnknownItem(id) => write!(f, "unknown item: {}", id.0),
            InvError::NotEnough(id, n) => write!(f, "not enough of {}: need {}", id.0, n),
            InvError::NotInPack(id) => write!(f, "item {} is not in the pack", id.0),
            InvError::CannotEquip(msg) => write!(f, "cannot equip: {}", msg),
            InvError::AlreadyAttuned(id) => write!(f, "already attuned to {}", id.0),
            InvError::AttunementLimit => write!(f, "attunement limit of 3 reached"),
            InvError::DoesNotRequireAttunement(id) => {
                write!(f, "{} does not require attunement", id.0)
            }
            InvError::NotAttuned(id) => write!(f, "not attuned to {}", id.0),
            InvError::InsufficientFunds => write!(f, "insufficient funds"),
            InvError::NotConsumable(id) => write!(f, "{} is not a consumable", id.0),
            InvError::DuplicateId(id) => write!(f, "duplicate item id: {}", id.0),
            InvError::Io(msg) => write!(f, "I/O error: {}", msg),
            InvError::Parse(msg) => write!(f, "parse error: {}", msg),
        }
    }
}

impl std::error::Error for InvError {}
