use std::collections::HashMap;

use dnd_rules::dice::Rng;
use dnd_rules::skills::Abilities;
use serde::{Deserialize, Serialize};

use crate::coins::Coins;
use crate::db::ItemDb;
use crate::error::InvError;
use crate::kinds::{ArmorCategory, ConsumableEffect, ItemKind, WeaponProperty};
use crate::types::{ItemDef, ItemId};

/// Equipment slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Slot {
    Armor,
    Shield,
    MainHand,
    OffHand,
}

/// Notes returned by armor_notes (stealth disadvantage + speed penalty).
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorNotes {
    pub stealth_disadvantage: bool,
    /// Speed reduction in feet (0 or 10).
    pub speed_penalty_ft: i32,
}

/// Result of using a consumable.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemEffect {
    Heal(i32),
}

/// A character's inventory: pack contents, equipped items, attuned items, and coins.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Inventory {
    /// Stackable items: id → quantity
    stackables: HashMap<ItemId, u32>,
    /// Non-stackable items: each entry is one physical instance
    uniques: Vec<ItemId>,
    equipped: HashMap<Slot, ItemId>,
    attuned: Vec<ItemId>,
    pub coins: Coins,
}

impl Inventory {
    pub fn new() -> Self {
        Self::default()
    }

    // ------------------------------------------------------------------
    // Pack management
    // ------------------------------------------------------------------

    pub fn count(&self, id: &ItemId) -> u32 {
        if let Some(&q) = self.stackables.get(id) {
            q
        } else {
            self.uniques.iter().filter(|x| *x == id).count() as u32
        }
    }

    pub fn add(&mut self, db: &ItemDb, id: &ItemId, qty: u32) -> Result<(), InvError> {
        if qty == 0 {
            return Ok(());
        }
        let def = db.get(id).ok_or_else(|| InvError::UnknownItem(id.clone()))?;
        if def.stackable {
            *self.stackables.entry(id.clone()).or_insert(0) += qty;
        } else {
            for _ in 0..qty {
                self.uniques.push(id.clone());
            }
        }
        Ok(())
    }

    pub fn remove(&mut self, db: &ItemDb, id: &ItemId, qty: u32) -> Result<(), InvError> {
        if qty == 0 {
            return Ok(());
        }
        let current = self.count(id);
        if current < qty {
            return Err(InvError::NotEnough(id.clone(), qty));
        }
        let def = db.get(id).ok_or_else(|| InvError::UnknownItem(id.clone()))?;
        if def.stackable {
            let new_count = current - qty;
            if new_count == 0 {
                self.stackables.remove(id);
            } else {
                self.stackables.insert(id.clone(), new_count);
            }
        } else {
            let mut removed = 0u32;
            self.uniques.retain(|x| {
                if *x == *id && removed < qty {
                    removed += 1;
                    false
                } else {
                    true
                }
            });
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Equipment
    // ------------------------------------------------------------------

    /// Equip an item that is currently in the pack.
    /// Returns the list of items that were displaced back into the pack.
    pub fn equip(&mut self, db: &ItemDb, id: &ItemId) -> Result<Vec<ItemId>, InvError> {
        let def = db.get(id).ok_or_else(|| InvError::UnknownItem(id.clone()))?;
        if self.count(id) == 0 {
            return Err(InvError::NotInPack(id.clone()));
        }

        let mut displaced = Vec::new();

        match &def.kind {
            ItemKind::Armor(_) => {
                if let Some(old) = self.equipped.remove(&Slot::Armor) {
                    displaced.push(old);
                }
                self.remove(db, id, 1)?;
                self.equipped.insert(Slot::Armor, id.clone());
            }
            ItemKind::Shield { .. } => {
                // Shield needs a free hand (MainHand not TwoHanded).
                if let Some(main) = self.equipped.get(&Slot::MainHand) {
                    if let Some(main_def) = db.get(main) {
                        if is_two_handed(main_def) {
                            return Err(InvError::CannotEquip(
                                "cannot equip shield while wielding a two-handed weapon".into(),
                            ));
                        }
                    }
                }
                if let Some(old) = self.equipped.remove(&Slot::Shield) {
                    displaced.push(old);
                }
                // Shield also occupies the off-hand.
                if let Some(old) = self.equipped.remove(&Slot::OffHand) {
                    displaced.push(old);
                }
                self.remove(db, id, 1)?;
                self.equipped.insert(Slot::Shield, id.clone());
            }
            ItemKind::Weapon(stats) => {
                let two_handed = stats
                    .properties
                    .iter()
                    .any(|p| matches!(p, WeaponProperty::TwoHanded));

                if two_handed {
                    // Clears both hands and any shield.
                    if let Some(old) = self.equipped.remove(&Slot::MainHand) {
                        displaced.push(old);
                    }
                    if let Some(old) = self.equipped.remove(&Slot::OffHand) {
                        displaced.push(old);
                    }
                    if let Some(old) = self.equipped.remove(&Slot::Shield) {
                        displaced.push(old);
                    }
                    self.remove(db, id, 1)?;
                    self.equipped.insert(Slot::MainHand, id.clone());
                } else {
                    // One-handed: prefer MainHand, else OffHand.
                    // If both occupied, displace MainHand.
                    if self.equipped.get(&Slot::MainHand).is_none() {
                        self.remove(db, id, 1)?;
                        self.equipped.insert(Slot::MainHand, id.clone());
                    } else if self.equipped.get(&Slot::OffHand).is_none()
                        && self.equipped.get(&Slot::Shield).is_none()
                    {
                        self.remove(db, id, 1)?;
                        self.equipped.insert(Slot::OffHand, id.clone());
                    } else {
                        if let Some(old) = self.equipped.remove(&Slot::MainHand) {
                            displaced.push(old);
                        }
                        self.remove(db, id, 1)?;
                        self.equipped.insert(Slot::MainHand, id.clone());
                    }
                }
            }
            _ => {
                return Err(InvError::CannotEquip(format!(
                    "{} is not equippable in a weapon/armor/shield slot",
                    def.name
                )));
            }
        }

        // Put displaced items back into the pack.
        for d in &displaced {
            let _ = self.add(db, d, 1);
        }

        Ok(displaced)
    }

    pub fn unequip(&mut self, db: &ItemDb, slot: Slot) -> Option<ItemId> {
        if let Some(id) = self.equipped.remove(&slot) {
            let _ = self.add(db, &id, 1);
            Some(id)
        } else {
            None
        }
    }

    pub fn equipped(&self, slot: Slot) -> Option<&ItemId> {
        self.equipped.get(&slot)
    }

    // ------------------------------------------------------------------
    // Armor Class
    // ------------------------------------------------------------------

    pub fn armor_class(&self, db: &ItemDb, abilities: &Abilities) -> i32 {
        let dex_mod = abilities.modifier(dnd_rules::skills::Ability::Dexterity);

        let mut ac = 10 + dex_mod; // unarmored baseline

        if let Some(armor_id) = self.equipped.get(&Slot::Armor) {
            if let Some(def) = db.get(armor_id) {
                if let ItemKind::Armor(stats) = &def.kind {
                    match stats.category {
                        ArmorCategory::Light => {
                            ac = stats.base_ac + dex_mod;
                        }
                        ArmorCategory::Medium => {
                            // dex_cap is always present in data for medium armor
                            let applied = match stats.dex_cap {
                                Some(cap) => dex_mod.min(cap),
                                None => dex_mod, // should not happen with correct data
                            };
                            ac = stats.base_ac + applied;
                        }
                        ArmorCategory::Heavy => {
                            ac = stats.base_ac;
                        }
                    }
                }
            }
        }

        if let Some(shield_id) = self.equipped.get(&Slot::Shield) {
            if let Some(def) = db.get(shield_id) {
                if let ItemKind::Shield { ac_bonus } = &def.kind {
                    ac += *ac_bonus;
                }
            }
        }

        ac
    }

    pub fn armor_notes(&self, db: &ItemDb, abilities: &Abilities) -> ArmorNotes {
        let mut stealth_disadvantage = false;
        let mut speed_penalty_ft = 0;

        if let Some(armor_id) = self.equipped.get(&Slot::Armor) {
            if let Some(def) = db.get(armor_id) {
                if let ItemKind::Armor(stats) = &def.kind {
                    if stats.stealth_disadvantage {
                        stealth_disadvantage = true;
                    }
                    if let Some(req) = stats.strength_requirement {
                        let str_score = abilities.score(dnd_rules::skills::Ability::Strength);
                        if str_score < req {
                            speed_penalty_ft = 10;
                        }
                    }
                }
            }
        }

        ArmorNotes {
            stealth_disadvantage,
            speed_penalty_ft,
        }
    }

    // ------------------------------------------------------------------
    // Weight & carrying capacity
    // ------------------------------------------------------------------

    pub fn total_weight(&self, db: &ItemDb) -> f32 {
        let mut weight = 0.0_f32;

        // Stackables
        for (id, qty) in &self.stackables {
            if let Some(def) = db.get(id) {
                weight += def.weight_lb * (*qty as f32);
            }
        }

        // Uniques in pack
        for id in &self.uniques {
            if let Some(def) = db.get(id) {
                weight += def.weight_lb;
            }
        }

        // Equipped
        for id in self.equipped.values() {
            if let Some(def) = db.get(id) {
                weight += def.weight_lb;
            }
        }

        // Coins: 50 coins = 1 lb
        let coin_count = self.coins.cp
            + self.coins.sp
            + self.coins.ep
            + self.coins.gp
            + self.coins.pp;
        weight += coin_count as f32 / 50.0;

        weight
    }

    /// Carrying capacity = Strength score × 15 lb (SRD).
    pub fn carrying_capacity(strength_score: i32) -> f32 {
        (strength_score.max(0) as f32) * 15.0
    }

    pub fn can_carry(&self, db: &ItemDb, strength_score: i32) -> bool {
        self.total_weight(db) <= Self::carrying_capacity(strength_score)
    }

    // ------------------------------------------------------------------
    // Attunement
    // ------------------------------------------------------------------

    pub fn attune(&mut self, db: &ItemDb, id: &ItemId) -> Result<(), InvError> {
        let def = db.get(id).ok_or_else(|| InvError::UnknownItem(id.clone()))?;
        if !def.requires_attunement {
            return Err(InvError::DoesNotRequireAttunement(id.clone()));
        }
        if self.attuned.iter().any(|a| a == id) {
            return Err(InvError::AlreadyAttuned(id.clone()));
        }
        if self.attuned.len() >= 3 {
            return Err(InvError::AttunementLimit);
        }
        // Must own the item (pack or equipped).
        let owned = self.count(id) > 0 || self.equipped.values().any(|e| e == id);
        if !owned {
            return Err(InvError::NotInPack(id.clone()));
        }
        self.attuned.push(id.clone());
        Ok(())
    }

    pub fn unattune(&mut self, id: &ItemId) -> Result<(), InvError> {
        if let Some(pos) = self.attuned.iter().position(|a| a == id) {
            self.attuned.remove(pos);
            Ok(())
        } else {
            Err(InvError::NotAttuned(id.clone()))
        }
    }

    pub fn attuned(&self) -> &[ItemId] {
        &self.attuned
    }

    // ------------------------------------------------------------------
    // Use consumable
    // ------------------------------------------------------------------

    pub fn use_item(
        &mut self,
        db: &ItemDb,
        id: &ItemId,
        rng: &mut Rng,
    ) -> Result<ItemEffect, InvError> {
        let def = db.get(id).ok_or_else(|| InvError::UnknownItem(id.clone()))?;
        match &def.kind {
            ItemKind::Consumable(ConsumableEffect::Heal {
                dice_count,
                dice_sides,
                bonus,
            }) => {
                self.remove(db, id, 1)?;
                let rolled = rng.roll_many(*dice_count as u32, *dice_sides as u32) as i32;
                let amount = rolled + *bonus;
                Ok(ItemEffect::Heal(amount))
            }
            _ => Err(InvError::NotConsumable(id.clone())),
        }
    }
}

fn is_two_handed(def: &ItemDef) -> bool {
    match &def.kind {
        ItemKind::Weapon(stats) => stats
            .properties
            .iter()
            .any(|p| matches!(p, WeaponProperty::TwoHanded)),
        _ => false,
    }
}
