//! Items on the server: the item database, each character's pack, chest
//! loot, and the rules for equipping and using things.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use dnd_items::{Coins, Inventory, ItemDb, ItemDef, ItemEffect, ItemId, ItemKind, Slot};
use dnd_net::{
    Audience, EntityId, GameCommand, GameEvent, InventoryLine, InventoryView, PlayerId, Role,
};
use dnd_rules::dice::Rng;
use dnd_rules::skills::Abilities;
use dnd_world::obstacles::ObstacleId;

use crate::session::{CommandQueue, EventQueue};
use crate::states::AppState;

/// The loaded item data, shared by everyone.
#[derive(Resource)]
pub struct ItemData(pub ItemDb);

struct Bag {
    owner: Option<PlayerId>,
    abilities: Abilities,
    inventory: Inventory,
}

/// Every character's pack, by creature.
#[derive(Resource, Default)]
pub struct Bags(HashMap<EntityId, Bag>);

/// What is inside a chest. Items are named; names are looked up in the item data.
#[derive(Clone, Default)]
pub struct Contents {
    pub items: Vec<(String, u32)>,
    pub coins_cp: u32,
}

/// The contents of every chest that hasn't been opened yet.
#[derive(Resource, Default)]
pub struct Loot(pub HashMap<ObstacleId, Contents>);

/// What happened when a chest was emptied into a pack.
pub struct Looted {
    pub summary: String,
    pub view: Option<InventoryView>,
}

#[derive(Resource)]
pub struct ItemRng(Rng);

impl Default for ItemRng {
    fn default() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(7);
        Self(Rng::new(seed))
    }
}

const SLOTS: [Slot; 4] = [Slot::Armor, Slot::Shield, Slot::MainHand, Slot::OffHand];

pub struct ItemsPlugin;

impl Plugin for ItemsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ItemData(load_db()))
            .init_resource::<Bags>()
            .init_resource::<Loot>()
            .init_resource::<ItemRng>()
            .add_systems(OnEnter(AppState::MainMenu), reset_bags);
    }
}

fn reset_bags(mut commands: Commands) {
    commands.insert_resource(Bags::default());
    commands.insert_resource(Loot::default());
}

/// The data lives at the workspace root. Try the project folder first, then
/// the folder the game was started from.
fn load_db() -> ItemDb {
    let candidates = [
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/items"),
        PathBuf::from("data/items"),
    ];
    for dir in candidates {
        match ItemDb::from_dir(&dir) {
            Ok(db) => return db,
            Err(err) => warn!("couldn't load item data from {}: {err}", dir.display()),
        }
    }
    error!("no item data found: inventories will be empty");
    ItemDb::new()
}

/// Lowercase, with apostrophes (straight or curly) removed, so
/// "Thieves' Tools" and "thieves’ tools" compare equal.
fn norm(s: &str) -> String {
    s.to_lowercase().replace(['\'', '’'], "")
}

/// Find an item by name: exact matches first (in the order given), then
/// partial matches.
fn find_item(db: &ItemDb, names: &[&str]) -> Option<ItemId> {
    for want in names {
        let want = norm(want);
        if let Some(def) = db.iter().find(|d| norm(&d.name) == want) {
            return Some(def.id.clone());
        }
    }
    for want in names {
        let want = norm(want);
        if let Some(def) = db.iter().find(|d| norm(&d.name).contains(&want)) {
            return Some(def.id.clone());
        }
    }
    None
}

fn kit_item(db: &ItemDb, inv: &mut Inventory, names: &[&str], qty: u32, equip: bool) {
    let Some(id) = find_item(db, names) else {
        warn!("starting item not found in the item data: {names:?}");
        return;
    };
    if let Err(err) = inv.add(db, &id, qty) {
        warn!("couldn't add {names:?} to the starting kit: {err}");
        return;
    }
    if equip {
        if let Err(err) = inv.equip(db, &id) {
            warn!("couldn't equip {names:?}: {err}");
        }
    }
}

/// Placeholder starting gear. Real characters get theirs from character creation.
fn give_starting_kit(db: &ItemDb, inv: &mut Inventory) {
    kit_item(db, inv, &["leather armor", "leather"], 1, true);
    kit_item(db, inv, &["shield"], 1, true);
    kit_item(db, inv, &["shortsword", "short sword", "longsword", "dagger"], 1, true);
    kit_item(db, inv, &["backpack"], 1, false);
    kit_item(db, inv, &["rations", "ration"], 5, false);
    kit_item(db, inv, &["torch"], 3, false);
    kit_item(db, inv, &["rope"], 1, false);
    kit_item(db, inv, &["thieves' tools", "thieves"], 1, false);
    kit_item(db, inv, &["potion of healing", "healing potion", "healing"], 2, false);
    inv.coins.add(&Coins::from_cp(1500)); // 15 gp
}

impl Bags {
    /// Give a player character a pack with the starting kit. Returns the
    /// event that shows it to them.
    pub fn add_character(
        &mut self,
        db: &ItemDb,
        entity: EntityId,
        owner: PlayerId,
        abilities: Abilities,
    ) -> GameEvent {
        let mut inventory = Inventory::new();
        give_starting_kit(db, &mut inventory);
        let bag = Bag { owner: Some(owner), abilities, inventory };
        let event = GameEvent::InventoryChanged {
            audience: Audience::Player(owner),
            view: build_view(db, &bag),
        };
        self.0.insert(entity, bag);
        event
    }

    pub fn has_bag(&self, entity: EntityId) -> bool {
        self.0.contains_key(&entity)
    }

    /// Is the creature carrying something with this name? (For tool checks.)
    pub fn has_named(&self, db: &ItemDb, entity: EntityId, name: &str) -> bool {
        let Some(bag) = self.0.get(&entity) else { return false };
        let want = norm(name);
        db.iter()
            .any(|d| norm(&d.name).contains(&want) && bag.inventory.count(&d.id) > 0)
    }

    /// Empty a chest's contents into this creature's pack.
    pub fn take_loot(&mut self, db: &ItemDb, entity: EntityId, contents: Contents) -> Looted {
        let Some(bag) = self.0.get_mut(&entity) else {
            return Looted { summary: "You have no pack to carry it.".to_string(), view: None };
        };
        let mut found: Vec<String> = Vec::new();
        for (name, qty) in &contents.items {
            let Some(id) = find_item(db, &[name.as_str()]) else {
                warn!("chest item not found in the item data: {name}");
                continue;
            };
            match bag.inventory.add(db, &id, *qty) {
                Ok(()) => {
                    let shown = db.get(&id).map_or(name.clone(), |d| d.name.clone());
                    found.push(if *qty > 1 { format!("{qty} x {shown}") } else { shown });
                }
                Err(err) => warn!("couldn't add {name} from the chest: {err}"),
            }
        }
        if contents.coins_cp > 0 {
            let coins = Coins::from_cp(contents.coins_cp);
            found.push(coins_text(&coins));
            bag.inventory.coins.add(&coins);
        }
        let summary = if found.is_empty() {
            "It's empty.".to_string()
        } else {
            format!("Inside: {}.", found.join(", "))
        };
        Looted { summary, view: Some(build_view(db, bag)) }
    }
}

fn slot_of(inv: &Inventory, id: &ItemId) -> Option<Slot> {
    for slot in SLOTS {
        if inv.equipped(slot).is_some_and(|e| e == id) {
            return Some(slot);
        }
    }
    None
}

fn coins_text(coins: &Coins) -> String {
    let parts: Vec<String> = [
        (coins.pp, "pp"),
        (coins.gp, "gp"),
        (coins.ep, "ep"),
        (coins.sp, "sp"),
        (coins.cp, "cp"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, label)| format!("{n} {label}"))
    .collect();
    if parts.is_empty() {
        "no coins".to_string()
    } else {
        parts.join(", ")
    }
}

fn is_equippable(def: &ItemDef) -> bool {
    matches!(
        def.kind,
        ItemKind::Weapon(_) | ItemKind::Armor(_) | ItemKind::Shield { .. }
    )
}

fn is_consumable(def: &ItemDef) -> bool {
    matches!(def.kind, ItemKind::Consumable(_))
}

/// Everything the owner's screen needs to draw their pack. Worn and wielded
/// items are listed separately from what is in the pack, because equipping
/// moves an item out of the pack.
fn build_view(db: &ItemDb, bag: &Bag) -> InventoryView {
    let inv = &bag.inventory;
    let mut lines: Vec<InventoryLine> = Vec::new();

    for def in db.iter() {
        let mut worn = false;
        for slot in SLOTS {
            if inv.equipped(slot).is_some_and(|e| e == &def.id) {
                worn = true;
            }
        }
        if worn {
            lines.push(InventoryLine {
                id: def.id.as_str().to_string(),
                name: def.name.clone(),
                qty: 1,
                equipped: true,
                action: Some("Unequip".to_string()),
            });
        }

        let carried = inv.count(&def.id);
        if carried > 0 {
            let action = if is_equippable(def) {
                Some("Equip".to_string())
            } else if is_consumable(def) {
                Some("Use".to_string())
            } else {
                None
            };
            lines.push(InventoryLine {
                id: def.id.as_str().to_string(),
                name: def.name.clone(),
                qty: carried,
                equipped: false,
                action,
            });
        }
    }
    // Worn things first, then the pack, each in name order.
    lines.sort_by(|a, b| b.equipped.cmp(&a.equipped).then_with(|| a.name.cmp(&b.name)));

    InventoryView {
        lines,
        coins: coins_text(&inv.coins),
        weight_lb: inv.total_weight(db),
        capacity_lb: Inventory::carrying_capacity(bag.abilities.strength),
        armor_class: inv.armor_class(db, &bag.abilities),
    }
}

fn say(events: &mut EventQueue, audience: Audience, text: impl Into<String>) {
    events.0.push(GameEvent::Log { audience, text: text.into() });
}

fn describe(effect: &ItemEffect, name: &str) -> String {
    match effect {
        ItemEffect::Heal(amount) => format!(
            "You use the {name} and regain {amount} hit points. (Hit points arrive with the character rules.)"
        ),
        #[allow(unreachable_patterns)]
        _ => format!("You use the {name}."),
    }
}

/// Handles item commands before the rest of the server sees the queue.
pub fn serve_item_commands(
    mut queue: ResMut<CommandQueue>,
    data: Res<ItemData>,
    mut bags: ResMut<Bags>,
    mut rng: ResMut<ItemRng>,
    mut events: ResMut<EventQueue>,
) {
    let mut rest = Vec::with_capacity(queue.0.len());
    for (role, cmd) in queue.0.drain(..) {
        match cmd {
            GameCommand::UseItem { entity, item } => {
                use_item_command(role, entity, ItemId(item), &data.0, &mut bags, &mut rng.0, &mut events);
            }
            other => rest.push((role, other)),
        }
    }
    queue.0 = rest;
}

fn use_item_command(
    role: Role,
    entity: EntityId,
    id: ItemId,
    db: &ItemDb,
    bags: &mut Bags,
    rng: &mut Rng,
    events: &mut EventQueue,
) {
    let allowed = match role {
        Role::Dm => true,
        Role::Player(p) => bags.0.get(&entity).is_some_and(|b| b.owner == Some(p)),
        Role::Ai => false,
    };
    if !allowed {
        return;
    }
    let Some(bag) = bags.0.get_mut(&entity) else { return };
    let audience = bag.owner.map_or(Audience::Dm, Audience::Player);
    let Some(def) = db.get(&id) else { return };
    let name = def.name.clone();
    let equippable = is_equippable(def);
    let consumable = is_consumable(def);

    let worn = slot_of(&bag.inventory, &id);
    if bag.inventory.count(&id) == 0 && worn.is_none() {
        say(events, audience, format!("You don't have a {name}."));
        return;
    }

    if equippable {
        if let Some(slot) = worn {
            bag.inventory.unequip(db, slot);
            say(events, audience, format!("You put away the {name}."));
        } else {
            match bag.inventory.equip(db, &id) {
                Ok(displaced) => {
                    let mut line = format!("You equip the {name}.");
                    let names: Vec<String> = displaced
                        .iter()
                        .filter_map(|d| db.get(d))
                        .map(|d| d.name.clone())
                        .collect();
                    if !names.is_empty() {
                        line += &format!(" ({} put away.)", names.join(", "));
                    }
                    say(events, audience, line);
                }
                Err(err) => say(events, audience, format!("You can't equip the {name}: {err}")),
            }
        }
    } else if consumable {
        match bag.inventory.use_item(db, &id, rng) {
            Ok(effect) => say(events, audience, describe(&effect, &name)),
            Err(err) => say(events, audience, format!("You can't use the {name}: {err}")),
        }
    } else {
        say(events, audience, format!("The {name} isn't something you can use."));
    }

    events.0.push(GameEvent::InventoryChanged { audience, view: build_view(db, bag) });
}
