use serde::{Deserialize, Serialize};

/// Damage dice (count × sides) plus damage type.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DamageDice {
    pub count: u8,
    pub sides: u8,
    pub damage_type: DamageType,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum DamageType {
    Bludgeoning,
    Piercing,
    Slashing,
    // Future / magic
    Acid,
    Cold,
    Fire,
    Force,
    Lightning,
    Necrotic,
    Poison,
    Psychic,
    Radiant,
    Thunder,
}

/// Weapon properties from the SRD 5.2.1 Weapons table.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum WeaponProperty {
    Finesse,
    Light,
    Heavy,
    TwoHanded,
    Versatile { damage: DamageDice },
    Thrown { normal: u16, long: u16 },
    Reach,
    Loading,
    Ammunition {
        normal: u16,
        long: u16,
        ammo_type: String,
    },
}

/// Weapon Mastery property (stored only; effects are applied elsewhere).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Mastery {
    Cleave,
    Graze,
    Nick,
    Push,
    Sap,
    Slow,
    Topple,
    Vex,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WeaponStats {
    pub damage: DamageDice,
    pub properties: Vec<WeaponProperty>,
    pub mastery: Option<Mastery>,
    /// true = Simple, false = Martial
    pub is_simple: bool,
    /// true = Melee, false = Ranged
    pub is_melee: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ArmorCategory {
    Light,
    Medium,
    Heavy,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArmorStats {
    pub category: ArmorCategory,
    pub base_ac: i32,
    /// Maximum Dexterity modifier that can be applied (None = full Dex for Light).
    pub dex_cap: Option<i32>,
    pub strength_requirement: Option<i32>,
    pub stealth_disadvantage: bool,
}

/// Effect produced when a consumable is used.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum ConsumableEffect {
    /// Potion of Healing: 2d4 + 2
    Heal { dice_count: u8, dice_sides: u8, bonus: i32 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ItemKind {
    Weapon(WeaponStats),
    Armor(ArmorStats),
    Shield { ac_bonus: i32 },
    Gear,
    Tool,
    Consumable(ConsumableEffect),
    Treasure,
}
