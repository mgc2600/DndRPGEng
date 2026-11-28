use std::path::PathBuf;

use dnd_rules::dice::Rng;
use dnd_rules::skills::Abilities;

use crate::*;

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/items")
}

fn load_db() -> ItemDb {
    ItemDb::from_dir(&data_dir()).expect("failed to load item data")
}

#[test]
fn data_files_load_without_duplicates() {
    let db = load_db();
    // Sanity: at least the listed gear and some weapons/armor exist.
    assert!(db.get(&ItemId::from("longsword")).is_some());
    assert!(db.get(&ItemId::from("studded-leather-armor")).is_some());
    assert!(db.get(&ItemId::from("shield")).is_some());
    assert!(db.get(&ItemId::from("thieves-tools")).is_some());
    assert!(db.get(&ItemId::from("potion-of-healing")).is_some());
}

#[test]
fn every_weapon_has_damage_dice() {
    let db = load_db();
    for def in db.iter() {
        if let ItemKind::Weapon(stats) = &def.kind {
            assert!(
                stats.damage.count >= 1 && stats.damage.sides >= 1,
                "weapon {} missing valid damage dice",
                def.id.0
            );
        }
    }
}

#[test]
fn every_armor_has_base_ac() {
    let db = load_db();
    for def in db.iter() {
        if let ItemKind::Armor(stats) = &def.kind {
            assert!(
                stats.base_ac >= 10,
                "armor {} has invalid base_ac {}",
                def.id.0,
                stats.base_ac
            );
        }
    }
}

fn abilities_with_dex(dex: i32) -> Abilities {
    Abilities {
        strength: 10,
        dexterity: dex,
        constitution: 10,
        intelligence: 10,
        wisdom: 10,
        charisma: 10,
    }
}

#[test]
fn armor_class_calculations() {
    let db = load_db();
    let mut inv = Inventory::new();

    // Unarmored, Dex 10 → 10
    let ab = abilities_with_dex(10);
    assert_eq!(inv.armor_class(&db, &ab), 10);

    // Unarmored, Dex 20 (mod +5) → 15
    let ab_high = abilities_with_dex(20);
    assert_eq!(inv.armor_class(&db, &ab_high), 15);

    // Leather (11 + Dex), Dex 20 → 16
    inv.add(&db, &ItemId::from("leather-armor"), 1).unwrap();
    inv.equip(&db, &ItemId::from("leather-armor")).unwrap();
    assert_eq!(inv.armor_class(&db, &ab_high), 16);

    // Studded leather (12 + Dex), Dex 20 → 17
    inv.unequip(&db, Slot::Armor);
    inv.add(&db, &ItemId::from("studded-leather-armor"), 1)
        .unwrap();
    inv.equip(&db, &ItemId::from("studded-leather-armor"))
        .unwrap();
    assert_eq!(inv.armor_class(&db, &ab_high), 17);

    // Chain shirt (13 + Dex max 2), Dex 20 → 15
    inv.unequip(&db, Slot::Armor);
    inv.add(&db, &ItemId::from("chain-shirt"), 1).unwrap();
    inv.equip(&db, &ItemId::from("chain-shirt")).unwrap();
    assert_eq!(inv.armor_class(&db, &ab_high), 15);

    // Breastplate (14 + Dex max 2), Dex 20 → 16
    inv.unequip(&db, Slot::Armor);
    inv.add(&db, &ItemId::from("breastplate"), 1).unwrap();
    inv.equip(&db, &ItemId::from("breastplate")).unwrap();
    assert_eq!(inv.armor_class(&db, &ab_high), 16);

    // Half plate (15 + Dex max 2), Dex 20 → 17
    inv.unequip(&db, Slot::Armor);
    inv.add(&db, &ItemId::from("half-plate-armor"), 1).unwrap();
    inv.equip(&db, &ItemId::from("half-plate-armor")).unwrap();
    assert_eq!(inv.armor_class(&db, &ab_high), 17);

    // Chain mail (16, no Dex), Dex 20 → 16
    inv.unequip(&db, Slot::Armor);
    inv.add(&db, &ItemId::from("chain-mail"), 1).unwrap();
    inv.equip(&db, &ItemId::from("chain-mail")).unwrap();
    assert_eq!(inv.armor_class(&db, &ab_high), 16);

    // Plate (18, no Dex) → 18
    inv.unequip(&db, Slot::Armor);
    inv.add(&db, &ItemId::from("plate-armor"), 1).unwrap();
    inv.equip(&db, &ItemId::from("plate-armor")).unwrap();
    assert_eq!(inv.armor_class(&db, &ab_high), 18);

    // Plate + shield → 20
    inv.add(&db, &ItemId::from("shield"), 1).unwrap();
    inv.equip(&db, &ItemId::from("shield")).unwrap();
    assert_eq!(inv.armor_class(&db, &ab_high), 20);

    // Dex 8 (mod -1) with leather → 10
    inv.unequip(&db, Slot::Shield);
    inv.unequip(&db, Slot::Armor);
    inv.add(&db, &ItemId::from("leather-armor"), 1).unwrap();
    inv.equip(&db, &ItemId::from("leather-armor")).unwrap();
    let ab_low = abilities_with_dex(8);
    assert_eq!(inv.armor_class(&db, &ab_low), 10);
}

#[test]
fn equip_unequip_and_two_handed_conflict() {
    let db = load_db();
    let mut inv = Inventory::new();

    inv.add(&db, &ItemId::from("longsword"), 1).unwrap();
    inv.add(&db, &ItemId::from("shield"), 1).unwrap();
    inv.add(&db, &ItemId::from("greatsword"), 1).unwrap();

    // Equip longsword
    let displaced = inv.equip(&db, &ItemId::from("longsword")).unwrap();
    assert!(displaced.is_empty());
    assert_eq!(
        inv.equipped(Slot::MainHand),
        Some(&ItemId::from("longsword"))
    );

    // Equip shield (ok with one-handed)
    let displaced = inv.equip(&db, &ItemId::from("shield")).unwrap();
    assert!(displaced.is_empty());
    assert_eq!(inv.equipped(Slot::Shield), Some(&ItemId::from("shield")));

    // Equip greatsword → displaces both longsword and shield
    let displaced = inv.equip(&db, &ItemId::from("greatsword")).unwrap();
    assert!(displaced.contains(&ItemId::from("longsword")));
    assert!(displaced.contains(&ItemId::from("shield")));
    assert_eq!(
        inv.equipped(Slot::MainHand),
        Some(&ItemId::from("greatsword"))
    );
    assert!(inv.equipped(Slot::Shield).is_none());

    // Cannot equip shield while holding greatsword
    inv.add(&db, &ItemId::from("shield"), 1).unwrap();
    let err = inv.equip(&db, &ItemId::from("shield"));
    assert!(matches!(err, Err(InvError::CannotEquip(_))));
}

#[test]
fn weight_and_capacity() {
    let db = load_db();
    let mut inv = Inventory::new();

    inv.add(&db, &ItemId::from("longsword"), 1).unwrap(); // 3 lb
    inv.add(&db, &ItemId::from("backpack"), 1).unwrap(); // 5 lb
    inv.coins.gp = 50; // 50 coins = 1 lb

    let w = inv.total_weight(&db);
    assert!((w - 9.0).abs() < 0.01);

    assert!(Inventory::carrying_capacity(10) == 150.0);
    assert!(inv.can_carry(&db, 10));
    assert!(!inv.can_carry(&db, 0));
}

#[test]
fn coin_roundtrip_and_spend() {
    let mut c = Coins::from_cp(1234);
    assert_eq!(c.total_cp(), 1234);
    // 1 pp = 1000, 2 gp = 200, 3 sp = 30, 4 cp = 4
    assert_eq!(c.pp, 1);
    assert_eq!(c.gp, 2);
    assert_eq!(c.sp, 3);
    assert_eq!(c.cp, 4);

    c.spend(200).unwrap();
    assert_eq!(c.total_cp(), 1034);

    let err = c.spend(2000);
    assert!(matches!(err, Err(InvError::InsufficientFunds)));
}

#[test]
fn attunement_limit() {
    let db = load_db();
    // We only have non-attunement items in the SRD data we ship.
    // Create a temporary definition that requires attunement for the test.
    // (In real use magic items would be in data.)
    // For now we test the limit logic with a synthetic approach by
    // checking the error path for items that do not require attunement.
    let mut inv = Inventory::new();
    inv.add(&db, &ItemId::from("longsword"), 1).unwrap();
    let err = inv.attune(&db, &ItemId::from("longsword"));
    assert!(matches!(err, Err(InvError::DoesNotRequireAttunement(_))));
}

#[test]
fn potion_of_healing_range() {
    let db = load_db();
    let mut inv = Inventory::new();
    inv.add(&db, &ItemId::from("potion-of-healing"), 1)
        .unwrap();

    let mut rng = Rng::new(42);
    let effect = inv.use_item(&db, &ItemId::from("potion-of-healing"), &mut rng)
        .unwrap();
    match effect {
        ItemEffect::Heal(amount) => {
            // 2d4+2 → range 4..=10
            assert!(amount >= 4 && amount <= 10, "heal amount {} out of range", amount);
        }
    }
    assert_eq!(inv.count(&ItemId::from("potion-of-healing")), 0);
}

#[test]
fn serde_roundtrip_inventory() {
    let db = load_db();
    let mut inv = Inventory::new();
    inv.add(&db, &ItemId::from("longsword"), 1).unwrap();
    inv.add(&db, &ItemId::from("potion-of-healing"), 3)
        .unwrap();
    inv.equip(&db, &ItemId::from("longsword")).unwrap();
    inv.coins.gp = 25;

    let ron = ron::to_string(&inv).expect("serialize");
    let back: Inventory = ron::from_str(&ron).expect("deserialize");
    assert_eq!(back.count(&ItemId::from("potion-of-healing")), 3);
    assert_eq!(
        back.equipped(Slot::MainHand),
        Some(&ItemId::from("longsword"))
    );
    assert_eq!(back.coins.gp, 25);
}

#[test]
fn attunement_limit_with_fixture() {
    let ron = r#"
    ItemList(
        items: [
            (id: "a1", name: "A1", kind: Treasure, weight_lb: 1.0, cost_cp: None, stackable: false, requires_attunement: true, description: ""),
            (id: "a2", name: "A2", kind: Treasure, weight_lb: 1.0, cost_cp: None, stackable: false, requires_attunement: true, description: ""),
            (id: "a3", name: "A3", kind: Treasure, weight_lb: 1.0, cost_cp: None, stackable: false, requires_attunement: true, description: ""),
            (id: "a4", name: "A4", kind: Treasure, weight_lb: 1.0, cost_cp: None, stackable: false, requires_attunement: true, description: ""),
        ]
    )
    "#;
    let db = ItemDb::from_ron_str(ron).unwrap();
    let mut inv = Inventory::new();
    for id in ["a1", "a2", "a3", "a4"] {
        inv.add(&db, &ItemId::from(id), 1).unwrap();
    }

    inv.attune(&db, &ItemId::from("a1")).unwrap();
    inv.attune(&db, &ItemId::from("a2")).unwrap();
    inv.attune(&db, &ItemId::from("a3")).unwrap();
    let err = inv.attune(&db, &ItemId::from("a4"));
    assert!(matches!(err, Err(InvError::AttunementLimit)));

    inv.unattune(&ItemId::from("a2")).unwrap();
    inv.attune(&db, &ItemId::from("a4")).unwrap();
    assert_eq!(inv.attuned().len(), 3);
}
