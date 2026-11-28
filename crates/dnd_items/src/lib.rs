//! Items, inventory, equipment and armor class for the D&D 2024 SRD 5.2.1 rules.
//! Pure rules crate — no Bevy, no networking, no I/O except loading RON data.

mod coins;
mod db;
mod error;
mod inventory;
mod kinds;
mod types;

pub use coins::Coins;
pub use db::ItemDb;
pub use error::InvError;
pub use inventory::{ArmorNotes, Inventory, ItemEffect, Slot};
pub use kinds::{
    ArmorCategory, ArmorStats, ConsumableEffect, DamageDice, DamageType, ItemKind, Mastery,
    WeaponProperty, WeaponStats,
};
pub use types::{ItemDef, ItemId};

#[cfg(test)]
mod tests;
