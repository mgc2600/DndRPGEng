use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::error::InvError;
use crate::types::{ItemDef, ItemId};

/// Database of item definitions loaded from RON files.
#[derive(Debug, Default)]
pub struct ItemDb {
    items: HashMap<ItemId, ItemDef>,
}

#[derive(Deserialize)]
struct ItemList {
    items: Vec<ItemDef>,
}

impl ItemDb {
    pub fn new() -> Self {
        Self {
            items: HashMap::new(),
        }
    }

    /// Parse a single RON string that contains an `ItemList`.
    pub fn from_ron_str(s: &str) -> Result<Self, InvError> {
        let list: ItemList = ron::from_str(s).map_err(|e| InvError::Parse(e.to_string()))?;
        let mut db = Self::new();
        for def in list.items {
            if db.items.contains_key(&def.id) {
                return Err(InvError::DuplicateId(def.id.clone()));
            }
            db.items.insert(def.id.clone(), def);
        }
        Ok(db)
    }

    /// Load every `*.ron` file in the given directory and merge them.
    pub fn from_dir(dir: &Path) -> Result<Self, InvError> {
        let mut db = Self::new();
        let entries = fs::read_dir(dir).map_err(|e| InvError::Io(e.to_string()))?;
        for entry in entries {
            let entry = entry.map_err(|e| InvError::Io(e.to_string()))?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("ron") {
                continue;
            }
            let content = fs::read_to_string(&path).map_err(|e| InvError::Io(e.to_string()))?;
            let list: ItemList =
                ron::from_str(&content).map_err(|e| InvError::Parse(e.to_string()))?;
            for def in list.items {
                if db.items.contains_key(&def.id) {
                    return Err(InvError::DuplicateId(def.id.clone()));
                }
                db.items.insert(def.id.clone(), def);
            }
        }
        Ok(db)
    }

    pub fn get(&self, id: &ItemId) -> Option<&ItemDef> {
        self.items.get(id)
    }

    pub fn contains(&self, id: &ItemId) -> bool {
        self.items.contains_key(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &ItemDef> {
        self.items.values()
    }
}
