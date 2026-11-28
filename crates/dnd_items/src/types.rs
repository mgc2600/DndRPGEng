use serde::{Deserialize, Serialize};
use crate::kinds::ItemKind;

#[derive(Clone, Eq, PartialEq, Hash, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(pub String);

impl ItemId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ItemId {
    fn from(s: &str) -> Self {
        ItemId(s.to_string())
    }
}

impl From<String> for ItemId {
    fn from(s: String) -> Self {
        ItemId(s)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItemDef {
    pub id: ItemId,
    pub name: String,
    pub kind: ItemKind,
    pub weight_lb: f32,
    /// None when the SRD does not list a cost (e.g. some magic items).
    pub cost_cp: Option<u32>,
    pub stackable: bool,
    pub requires_attunement: bool,
    pub description: String,
}
