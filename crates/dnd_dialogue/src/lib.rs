use std::collections::{HashMap, HashSet, VecDeque};
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::Path;

use dnd_rules::checks::{roll_skill, RollMode, RollSummary};
use dnd_rules::dice::Rng;
use dnd_rules::skills::{CheckProfile, Skill};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Identifier for a dialogue node within a `Tree`.
#[derive(Clone, Eq, PartialEq, Hash, Debug, Serialize, Deserialize)]
pub struct NodeId(pub String);

/// Identifier for a dialogue tree.
#[derive(Clone, Eq, PartialEq, Hash, Debug, Serialize, Deserialize)]
pub struct TreeId(pub String);

/// A complete branching conversation graph.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tree {
    pub id: TreeId,
    pub start: NodeId,
    pub nodes: Vec<Node>,
}

/// A single speaker beat in a conversation tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub speaker: String,
    pub text: String,
    pub choices: Vec<Choice>,
    pub on_enter: Vec<Effect>,
}

/// A player-selectable response or action inside a `Node`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub text: String,
    pub requires: Vec<Condition>,
    pub check: Option<SkillCheckSpec>,
    pub next: Next,
    pub once: bool,
    pub effects: Vec<Effect>,
}

/// Skill check rule attached to a `Choice`.
///
/// When `Some`, `on_success` and `on_failure` determine the next step and `next` is ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillCheckSpec {
    pub skill: Skill,
    pub dc: i32,
    pub on_success: Next,
    pub on_failure: Next,
    pub retry: bool,
}

#[derive(Serialize, Deserialize)]
enum SkillVariant {
    Acrobatics,
    AnimalHandling,
    Arcana,
    Athletics,
    Deception,
    History,
    Insight,
    Intimidation,
    Investigation,
    Medicine,
    Nature,
    Perception,
    Performance,
    Persuasion,
    Religion,
    SleightOfHand,
    Stealth,
    Survival,
}

impl From<Skill> for SkillVariant {
    fn from(s: Skill) -> Self {
        match s {
            Skill::Acrobatics => SkillVariant::Acrobatics,
            Skill::AnimalHandling => SkillVariant::AnimalHandling,
            Skill::Arcana => SkillVariant::Arcana,
            Skill::Athletics => SkillVariant::Athletics,
            Skill::Deception => SkillVariant::Deception,
            Skill::History => SkillVariant::History,
            Skill::Insight => SkillVariant::Insight,
            Skill::Intimidation => SkillVariant::Intimidation,
            Skill::Investigation => SkillVariant::Investigation,
            Skill::Medicine => SkillVariant::Medicine,
            Skill::Nature => SkillVariant::Nature,
            Skill::Perception => SkillVariant::Perception,
            Skill::Performance => SkillVariant::Performance,
            Skill::Persuasion => SkillVariant::Persuasion,
            Skill::Religion => SkillVariant::Religion,
            Skill::SleightOfHand => SkillVariant::SleightOfHand,
            Skill::Stealth => SkillVariant::Stealth,
            Skill::Survival => SkillVariant::Survival,
        }
    }
}

impl From<SkillVariant> for Skill {
    fn from(v: SkillVariant) -> Self {
        match v {
            SkillVariant::Acrobatics => Skill::Acrobatics,
            SkillVariant::AnimalHandling => Skill::AnimalHandling,
            SkillVariant::Arcana => Skill::Arcana,
            SkillVariant::Athletics => Skill::Athletics,
            SkillVariant::Deception => Skill::Deception,
            SkillVariant::History => Skill::History,
            SkillVariant::Insight => Skill::Insight,
            SkillVariant::Intimidation => Skill::Intimidation,
            SkillVariant::Investigation => Skill::Investigation,
            SkillVariant::Medicine => Skill::Medicine,
            SkillVariant::Nature => Skill::Nature,
            SkillVariant::Perception => Skill::Perception,
            SkillVariant::Performance => Skill::Performance,
            SkillVariant::Persuasion => Skill::Persuasion,
            SkillVariant::Religion => Skill::Religion,
            SkillVariant::SleightOfHand => Skill::SleightOfHand,
            SkillVariant::Stealth => Skill::Stealth,
            SkillVariant::Survival => Skill::Survival,
        }
    }
}

impl Serialize for SkillCheckSpec {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_struct("SkillCheckSpec", 5)?;
        state.serialize_field("skill", &SkillVariant::from(self.skill))?;
        state.serialize_field("dc", &self.dc)?;
        state.serialize_field("on_success", &self.on_success)?;
        state.serialize_field("on_failure", &self.on_failure)?;
        state.serialize_field("retry", &self.retry)?;
        state.end()
    }
}

impl<'de> Deserialize<'de> for SkillCheckSpec {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        enum Field {
            Skill,
            Dc,
            OnSuccess,
            OnFailure,
            Retry,
        }

        impl<'de> Deserialize<'de> for Field {
            fn deserialize<D2>(deserializer2: D2) -> Result<Field, D2::Error>
            where
                D2: Deserializer<'de>,
            {
                struct FieldVisitor;
                impl<'de> Visitor<'de> for FieldVisitor {
                    type Value = Field;
                    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                        formatter.write_str("`skill`, `dc`, `on_success`, `on_failure`, or `retry`")
                    }
                    fn visit_str<E: de::Error>(self, value: &str) -> Result<Field, E> {
                        match value {
                            "skill" => Ok(Field::Skill),
                            "dc" => Ok(Field::Dc),
                            "on_success" => Ok(Field::OnSuccess),
                            "on_failure" => Ok(Field::OnFailure),
                            "retry" => Ok(Field::Retry),
                            _ => Err(de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer2.deserialize_identifier(FieldVisitor)
            }
        }

        const FIELDS: &[&str] = &["skill", "dc", "on_success", "on_failure", "retry"];

        struct SpecVisitor;
        impl<'de> Visitor<'de> for SpecVisitor {
            type Value = SkillCheckSpec;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("struct SkillCheckSpec")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<SkillCheckSpec, A::Error> {
                let raw_skill: SkillVariant = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(0, &self))?;
                let dc: i32 = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(1, &self))?;
                let on_success: Next = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(2, &self))?;
                let on_failure: Next = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(3, &self))?;
                let retry: bool = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(4, &self))?;
                Ok(SkillCheckSpec {
                    skill: raw_skill.into(),
                    dc,
                    on_success,
                    on_failure,
                    retry,
                })
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<SkillCheckSpec, A::Error> {
                let mut skill: Option<Skill> = None;
                let mut dc: Option<i32> = None;
                let mut on_success: Option<Next> = None;
                let mut on_failure: Option<Next> = None;
                let mut retry: Option<bool> = None;

                while let Some(key) = map.next_key::<Field>()? {
                    match key {
                        Field::Skill => {
                            if skill.is_some() {
                                return Err(de::Error::duplicate_field("skill"));
                            }
                            let variant: SkillVariant = map.next_value()?;
                            skill = Some(variant.into());
                        }
                        Field::Dc => {
                            if dc.is_some() {
                                return Err(de::Error::duplicate_field("dc"));
                            }
                            dc = Some(map.next_value()?);
                        }
                        Field::OnSuccess => {
                            if on_success.is_some() {
                                return Err(de::Error::duplicate_field("on_success"));
                            }
                            on_success = Some(map.next_value()?);
                        }
                        Field::OnFailure => {
                            if on_failure.is_some() {
                                return Err(de::Error::duplicate_field("on_failure"));
                            }
                            on_failure = Some(map.next_value()?);
                        }
                        Field::Retry => {
                            if retry.is_some() {
                                return Err(de::Error::duplicate_field("retry"));
                            }
                            retry = Some(map.next_value()?);
                        }
                    }
                }

                let skill = skill.ok_or_else(|| de::Error::missing_field("skill"))?;
                let dc = dc.ok_or_else(|| de::Error::missing_field("dc"))?;
                let on_success = on_success.ok_or_else(|| de::Error::missing_field("on_success"))?;
                let on_failure = on_failure.ok_or_else(|| de::Error::missing_field("on_failure"))?;
                let retry = retry.ok_or_else(|| de::Error::missing_field("retry"))?;

                Ok(SkillCheckSpec {
                    skill,
                    dc,
                    on_success,
                    on_failure,
                    retry,
                })
            }
        }

        deserializer.deserialize_struct("SkillCheckSpec", FIELDS, SpecVisitor)
    }
}

/// Target destination after selecting a choice or completing a skill check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Next {
    Node(NodeId),
    End,
}

/// Requirement that must hold for a `Choice` to be shown to the player.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Condition {
    Flag(String),
    NotFlag(String),
    // Hook placeholders for future inventory / quest integration:
    // HasItem { id: String, qty: u32 },
    // QuestState { quest: String, state: String },
}

/// Side effect produced by entering a node or selecting a choice.
///
/// `SetFlag` and `ClearFlag` are applied directly to `Flags`; all other variants are returned
/// in `Outcome.effects` for the game layer to apply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    SetFlag(String),
    ClearFlag(String),
    GiveItem { id: String, qty: u32 },
    TakeItem { id: String, qty: u32 },
    StartQuest(String),
    AdvanceQuest(String),
}

/// Per-player set of active dialogue flags.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flags(pub HashSet<String>);

impl Flags {
    pub fn has(&self, flag: &str) -> bool {
        self.0.contains(flag)
    }

    pub fn set(&mut self, flag: impl Into<String>) {
        self.0.insert(flag.into());
    }

    pub fn clear(&mut self, flag: &str) {
        self.0.remove(flag);
    }
}

/// Persistent dialogue progress across sessions: used `once` choices and locked-out non-retry checks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub used_once: HashMap<TreeId, HashSet<(NodeId, usize)>>,
    pub locked_checks: HashMap<TreeId, HashSet<(NodeId, usize)>>,
}

impl Progress {
    pub fn is_once_used(&self, tree_id: &TreeId, node_id: &NodeId, raw_choice_idx: usize) -> bool {
        self.used_once
            .get(tree_id)
            .map(|set| set.contains(&(node_id.clone(), raw_choice_idx)))
            .unwrap_or(false)
    }

    pub fn mark_once_used(&mut self, tree_id: &TreeId, node_id: &NodeId, raw_choice_idx: usize) {
        self.used_once
            .entry(tree_id.clone())
            .or_default()
            .insert((node_id.clone(), raw_choice_idx));
    }

    pub fn is_check_locked(&self, tree_id: &TreeId, node_id: &NodeId, raw_choice_idx: usize) -> bool {
        self.locked_checks
            .get(tree_id)
            .map(|set| set.contains(&(node_id.clone(), raw_choice_idx)))
            .unwrap_or(false)
    }

    pub fn lock_check(&mut self, tree_id: &TreeId, node_id: &NodeId, raw_choice_idx: usize) {
        self.locked_checks
            .entry(tree_id.clone())
            .or_default()
            .insert((node_id.clone(), raw_choice_idx));
    }
}

/// Active runtime state of a single ongoing conversation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    pub tree_id: TreeId,
    pub current_node: NodeId,
    pub ended: bool,
    pub progress: Progress,
}

/// Filtered presentation of the current dialogue node for the player.
///
/// Intentionally omits DC values and locked/unsatisfied options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub speaker: String,
    pub text: String,
    pub options: Vec<OptionView>,
}

/// A single visible player choice in a `View`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionView {
    pub index: usize,
    pub text: String,
    pub needs_roll: Option<Skill>,
}

/// Detailed roll result returned when a choice required a skill check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckReport {
    pub skill: Skill,
    pub summary: RollSummary,
    pub success: bool,
}

/// Result of applying a player choice in `Conversation::choose`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub roll: Option<CheckReport>,
    pub effects: Vec<Effect>,
    pub ended: bool,
}

/// Static validation issues detected in a `Tree`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Problem {
    MissingStartNode(NodeId),
    DanglingTarget { from: NodeId, target: NodeId },
    UnreachableNode(NodeId),
    DeadEndNode(NodeId),
    DuplicateNodeId(NodeId),
    InvalidDc { node: NodeId, choice_index: usize, dc: i32 },
}

/// Errors returned when loading trees or advancing a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogueError {
    InvalidOptionIndex { index: usize, available: usize },
    ConversationEnded,
    NodeNotFound(NodeId),
    DuplicateTreeId(TreeId),
    ParseError(String),
    IoError(String),
}

impl fmt::Display for DialogueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DialogueError::InvalidOptionIndex { index, available } => {
                write!(f, "invalid choice index {index} (available options: {available})")
            }
            DialogueError::ConversationEnded => write!(f, "conversation has already ended"),
            DialogueError::NodeNotFound(id) => write!(f, "node '{}' not found in tree", id.0),
            DialogueError::DuplicateTreeId(id) => write!(f, "duplicate dialogue tree id '{}'", id.0),
            DialogueError::ParseError(msg) => write!(f, "RON parse error: {msg}"),
            DialogueError::IoError(msg) => write!(f, "I/O error: {msg}"),
        }
    }
}

impl Error for DialogueError {}

impl Tree {
    /// Parses a dialogue `Tree` from a RON string.
    pub fn from_ron_str(src: &str) -> Result<Tree, DialogueError> {
        ron::from_str::<Tree>(src).map_err(|e| DialogueError::ParseError(e.to_string()))
    }

    /// Loads all `.ron` dialogue trees in a directory and rejects duplicate `TreeId` values.
    pub fn from_dir(dir: &Path) -> Result<Vec<Tree>, DialogueError> {
        let entries = fs::read_dir(dir).map_err(|e| DialogueError::IoError(e.to_string()))?;
        let mut ron_paths = Vec::new();

        for entry_res in entries {
            let entry = entry_res.map_err(|e| DialogueError::IoError(e.to_string()))?;
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("ron") {
                ron_paths.push(path);
            }
        }

        ron_paths.sort();

        let mut seen_ids: HashSet<TreeId> = HashSet::new();
        let mut trees: Vec<Tree> = Vec::new();

        for path in ron_paths {
            let content = fs::read_to_string(&path).map_err(|e| DialogueError::IoError(e.to_string()))?;
            let tree = Tree::from_ron_str(&content)?;
            if !seen_ids.insert(tree.id.clone()) {
                return Err(DialogueError::DuplicateTreeId(tree.id));
            }
            trees.push(tree);
        }

        Ok(trees)
    }
}

fn evaluate_condition(cond: &Condition, flags: &Flags) -> bool {
    match cond {
        Condition::Flag(name) => flags.has(name),
        Condition::NotFlag(name) => !flags.has(name),
    }
}

fn apply_flag_effects(effects: &[Effect], flags: &mut Flags, reported: &mut Vec<Effect>) {
    for eff in effects {
        match eff {
            Effect::SetFlag(flag) => {
                flags.set(flag.clone());
            }
            Effect::ClearFlag(flag) => {
                flags.clear(flag);
            }
            other => {
                reported.push(other.clone());
            }
        }
    }
}

fn collect_next_targets(next: &Next) -> Vec<NodeId> {
    match next {
        Next::Node(id) => vec![id.clone()],
        Next::End => Vec::new(),
    }
}

/// Validates a dialogue `Tree` for structural, reachability, and DC correctness.
pub fn validate(tree: &Tree) -> Vec<Problem> {
    let mut problems: Vec<Problem> = Vec::new();
    let mut node_map: HashMap<NodeId, &Node> = HashMap::new();

    for node in &tree.nodes {
        if node_map.contains_key(&node.id) {
            problems.push(Problem::DuplicateNodeId(node.id.clone()));
        } else {
            node_map.insert(node.id.clone(), node);
        }
    }

    let has_start = node_map.contains_key(&tree.start);
    if !has_start {
        problems.push(Problem::MissingStartNode(tree.start.clone()));
    }

    for node in &tree.nodes {
        if node.choices.is_empty() {
            problems.push(Problem::DeadEndNode(node.id.clone()));
        }

        for (c_idx, choice) in node.choices.iter().enumerate() {
            if let Some(ref check) = choice.check {
                if check.dc < 1 || check.dc > 30 {
                    problems.push(Problem::InvalidDc {
                        node: node.id.clone(),
                        choice_index: c_idx,
                        dc: check.dc,
                    });
                }
                for target in collect_next_targets(&check.on_success) {
                    if !node_map.contains_key(&target) {
                        problems.push(Problem::DanglingTarget {
                            from: node.id.clone(),
                            target,
                        });
                    }
                }
                for target in collect_next_targets(&check.on_failure) {
                    if !node_map.contains_key(&target) {
                        problems.push(Problem::DanglingTarget {
                            from: node.id.clone(),
                            target,
                        });
                    }
                }
            } else {
                for target in collect_next_targets(&choice.next) {
                    if !node_map.contains_key(&target) {
                        problems.push(Problem::DanglingTarget {
                            from: node.id.clone(),
                            target,
                        });
                    }
                }
            }
        }
    }

    if has_start {
        let mut reachable: HashSet<NodeId> = HashSet::new();
        let mut queue: VecDeque<NodeId> = VecDeque::new();
        reachable.insert(tree.start.clone());
        queue.push_back(tree.start.clone());

        while let Some(curr_id) = queue.pop_front() {
            if let Some(curr_node) = node_map.get(&curr_id) {
                for choice in &curr_node.choices {
                    let targets = if let Some(ref check) = choice.check {
                        let mut t = collect_next_targets(&check.on_success);
                        t.extend(collect_next_targets(&check.on_failure));
                        t
                    } else {
                        collect_next_targets(&choice.next)
                    };

                    for target in targets {
                        if node_map.contains_key(&target) && reachable.insert(target.clone()) {
                            queue.push_back(target);
                        }
                    }
                }
            }
        }

        for node in &tree.nodes {
            if !reachable.contains(&node.id) {
                problems.push(Problem::UnreachableNode(node.id.clone()));
            }
        }
    }

    problems
}

impl Conversation {
    /// Starts a new conversation at `tree.start` and applies the start node's `on_enter` flag effects.
    pub fn start(tree: &Tree, flags: &mut Flags) -> Conversation {
        let mut reported: Vec<Effect> = Vec::new();
        if let Some(start_node) = tree.nodes.iter().find(|n| n.id == tree.start) {
            apply_flag_effects(&start_node.on_enter, flags, &mut reported);
        }

        Conversation {
            tree_id: tree.id.clone(),
            current_node: tree.start.clone(),
            ended: false,
            progress: Progress::default(),
        }
    }

    /// Starts a conversation while preserving prior persistent `Progress`.
    pub fn start_with_progress(tree: &Tree, flags: &mut Flags, progress: Progress) -> Conversation {
        let mut reported: Vec<Effect> = Vec::new();
        if let Some(start_node) = tree.nodes.iter().find(|n| n.id == tree.start) {
            apply_flag_effects(&start_node.on_enter, flags, &mut reported);
        }

        Conversation {
            tree_id: tree.id.clone(),
            current_node: tree.start.clone(),
            ended: false,
            progress,
        }
    }

    fn visible_choice_raw_indices<'a>(
        &self,
        node: &'a Node,
        flags: &Flags,
    ) -> Vec<(usize, &'a Choice)> {
        if self.ended {
            return Vec::new();
        }

        node.choices
            .iter()
            .enumerate()
            .filter(|(raw_idx, choice)| {
                let conds_ok = choice.requires.iter().all(|c| evaluate_condition(c, flags));
                let once_ok = !(choice.once && self.progress.is_once_used(&self.tree_id, &node.id, *raw_idx));
                let retry_ok = !self.progress.is_check_locked(&self.tree_id, &node.id, *raw_idx);
                conds_ok && once_ok && retry_ok
            })
            .collect()
    }

    /// Builds a player-facing `View` of the current node without exposing DCs or hidden options.
    pub fn view(&self, tree: &Tree, flags: &Flags) -> View {
        let Some(node) = tree.nodes.iter().find(|n| n.id == self.current_node) else {
            return View {
                speaker: String::new(),
                text: String::new(),
                options: Vec::new(),
            };
        };

        let visible = self.visible_choice_raw_indices(node, flags);
        let options = visible
            .into_iter()
            .enumerate()
            .map(|(view_idx, (_raw_idx, choice))| OptionView {
                index: view_idx,
                text: choice.text.clone(),
                needs_roll: choice.check.as_ref().map(|c| c.skill),
            })
            .collect();

        View {
            speaker: node.speaker.clone(),
            text: node.text.clone(),
            options,
        }
    }

    /// Resolves a player choice by its `View` index, rolling skill checks when required and applying flag effects.
    pub fn choose(
        &mut self,
        tree: &Tree,
        flags: &mut Flags,
        index: usize,
        profile: &CheckProfile,
        mode: RollMode,
        rng: &mut Rng,
    ) -> Result<Outcome, DialogueError> {
        if self.ended {
            return Err(DialogueError::ConversationEnded);
        }

        let Some(node) = tree.nodes.iter().find(|n| n.id == self.current_node).cloned() else {
            return Err(DialogueError::NodeNotFound(self.current_node.clone()));
        };

        let visible = self.visible_choice_raw_indices(&node, flags);
        if index >= visible.len() {
            return Err(DialogueError::InvalidOptionIndex {
                index,
                available: visible.len(),
            });
        }

        let (raw_choice_idx, chosen) = visible[index];
        let mut reported_effects: Vec<Effect> = Vec::new();

        if chosen.once {
            self.progress
                .mark_once_used(&self.tree_id, &node.id, raw_choice_idx);
        }

        apply_flag_effects(&chosen.effects, flags, &mut reported_effects);

        let mut roll_report: Option<CheckReport> = None;
        let next_step: Next = if let Some(ref check_spec) = chosen.check {
            let summary: RollSummary = roll_skill(profile, check_spec.skill, mode, rng);
            // RULE-CHECK: SRD 5.2.1 ability/skill checks succeed when total >= DC; natural 20 is not an automatic success.
            let success: bool = summary.total >= check_spec.dc;
            roll_report = Some(CheckReport {
                skill: check_spec.skill,
                summary: summary.clone(),
                success,
            });

            if success {
                check_spec.on_success.clone()
            } else {
                if !check_spec.retry {
                    self.progress
                        .lock_check(&self.tree_id, &node.id, raw_choice_idx);
                }
                check_spec.on_failure.clone()
            }
        } else {
            chosen.next.clone()
        };

        match next_step {
            Next::End => {
                self.ended = true;
            }
            Next::Node(next_id) => {
                let Some(next_node) = tree.nodes.iter().find(|n| n.id == next_id).cloned() else {
                    return Err(DialogueError::NodeNotFound(next_id));
                };
                self.current_node = next_node.id.clone();
                apply_flag_effects(&next_node.on_enter, flags, &mut reported_effects);
            }
        }

        Ok(Outcome {
            roll: roll_report,
            effects: reported_effects,
            ended: self.ended,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dnd_rules::skills::{Abilities, Skill};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn sample_profile(mod_val: i32) -> CheckProfile {
        let score = 10 + mod_val * 2;
        CheckProfile {
            abilities: Abilities {
                strength: score,
                dexterity: score,
                constitution: score,
                intelligence: score,
                wisdom: score,
                charisma: score,
            },
            level: 1,
            proficiencies: Vec::new(),
        }
    }

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path: PathBuf = std::env::temp_dir().join(format!("dnd_dialogue_{label}_{nanos}"));
        fs::create_dir_all(&path).expect("failed to create temp dir");
        path
    }

    fn workspace_root() -> PathBuf {
        let manifest_dir: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        manifest_dir
            .parent()
            .and_then(|p| p.parent())
            .expect("expected crates/dnd_dialogue inside workspace root")
            .to_path_buf()
    }

    #[test]
    fn traversal_start_to_end() {
        let tree: Tree = Tree {
            id: TreeId("simple_chat".to_string()),
            start: NodeId("intro".to_string()),
            nodes: vec![
                Node {
                    id: NodeId("intro".to_string()),
                    speaker: "Guard".to_string(),
                    text: "Halt.".to_string(),
                    on_enter: Vec::new(),
                    choices: vec![Choice {
                        text: "Move along.".to_string(),
                        requires: Vec::new(),
                        check: None,
                        next: Next::Node(NodeId("farewell".to_string())),
                        once: false,
                        effects: Vec::new(),
                    }],
                },
                Node {
                    id: NodeId("farewell".to_string()),
                    speaker: "Guard".to_string(),
                    text: "Safe travels.".to_string(),
                    on_enter: Vec::new(),
                    choices: vec![Choice {
                        text: "Goodbye.".to_string(),
                        requires: Vec::new(),
                        check: None,
                        next: Next::End,
                        once: false,
                        effects: Vec::new(),
                    }],
                },
            ],
        };

        assert!(validate(&tree).is_empty());

        let mut flags: Flags = Flags::default();
        let mut convo: Conversation = Conversation::start(&tree, &mut flags);
        let profile: CheckProfile = sample_profile(1);
        let mut rng: Rng = Rng::new(101);

        let v1: View = convo.view(&tree, &flags);
        assert_eq!(v1.options.len(), 1);
        let out1: Outcome = convo
            .choose(&tree, &mut flags, 0, &profile, RollMode::Normal, &mut rng)
            .expect("choose first step");
        assert!(!out1.ended);
        assert_eq!(convo.current_node, NodeId("farewell".to_string()));

        let out2: Outcome = convo
            .choose(&tree, &mut flags, 0, &profile, RollMode::Normal, &mut rng)
            .expect("choose second step");
        assert!(out2.ended);
    }

    #[test]
    fn conditions_hide_choices() {
        let tree: Tree = Tree {
            id: TreeId("cond_tree".to_string()),
            start: NodeId("start".to_string()),
            nodes: vec![Node {
                id: NodeId("start".to_string()),
                speaker: "Merchant".to_string(),
                text: "Looking for something?".to_string(),
                on_enter: Vec::new(),
                choices: vec![
                    Choice {
                        text: "Secret pass option".to_string(),
                        requires: vec![Condition::Flag("has_pass".to_string())],
                        check: None,
                        next: Next::End,
                        once: false,
                        effects: Vec::new(),
                    },
                    Choice {
                        text: "Unmarked option".to_string(),
                        requires: vec![Condition::NotFlag("has_pass".to_string())],
                        check: None,
                        next: Next::End,
                        once: false,
                        effects: Vec::new(),
                    },
                ],
            }],
        };

        let mut flags: Flags = Flags::default();
        let convo: Conversation = Conversation::start(&tree, &mut flags);
        let v_before: View = convo.view(&tree, &flags);
        assert_eq!(v_before.options.len(), 1);
        assert_eq!(v_before.options[0].text, "Unmarked option");

        flags.set("has_pass");
        let v_after: View = convo.view(&tree, &flags);
        assert_eq!(v_after.options.len(), 1);
        assert_eq!(v_after.options[0].text, "Secret pass option");
    }

    #[test]
    fn once_only_choices_vanish_after_use() {
        let tree: Tree = Tree {
            id: TreeId("once_tree".to_string()),
            start: NodeId("hub".to_string()),
            nodes: vec![Node {
                id: NodeId("hub".to_string()),
                speaker: "Scholar".to_string(),
                text: "Ask me.".to_string(),
                on_enter: Vec::new(),
                choices: vec![
                    Choice {
                        text: "Ask about the ruins".to_string(),
                        requires: Vec::new(),
                        check: None,
                        next: Next::Node(NodeId("hub".to_string())),
                        once: true,
                        effects: Vec::new(),
                    },
                    Choice {
                        text: "Leave".to_string(),
                        requires: Vec::new(),
                        check: None,
                        next: Next::End,
                        once: false,
                        effects: Vec::new(),
                    },
                ],
            }],
        };

        let mut flags: Flags = Flags::default();
        let mut convo: Conversation = Conversation::start(&tree, &mut flags);
        let profile: CheckProfile = sample_profile(0);
        let mut rng: Rng = Rng::new(77);

        let v1: View = convo.view(&tree, &flags);
        assert_eq!(v1.options.len(), 2);

        let _ = convo
            .choose(&tree, &mut flags, 0, &profile, RollMode::Normal, &mut rng)
            .expect("use once option");

        let v2: View = convo.view(&tree, &flags);
        assert_eq!(v2.options.len(), 1);
        assert_eq!(v2.options[0].text, "Leave");
    }

    #[test]
    fn success_and_failure_paths_using_searched_seeds() {
        let tree: Tree = Tree {
            id: TreeId("check_tree".to_string()),
            start: NodeId("gate".to_string()),
            nodes: vec![
                Node {
                    id: NodeId("gate".to_string()),
                    speaker: "Scribe".to_string(),
                    text: "Prove your wit.".to_string(),
                    on_enter: Vec::new(),
                    choices: vec![Choice {
                        text: "Read the cipher".to_string(),
                        requires: Vec::new(),
                        check: Some(SkillCheckSpec {
                            skill: Skill::Arcana,
                            dc: 12,
                            on_success: Next::Node(NodeId("win".to_string())),
                            on_failure: Next::Node(NodeId("fail".to_string())),
                            retry: true,
                        }),
                        next: Next::End,
                        once: false,
                        effects: Vec::new(),
                    }],
                },
                Node {
                    id: NodeId("win".to_string()),
                    speaker: "Scribe".to_string(),
                    text: "Correct.".to_string(),
                    on_enter: Vec::new(),
                    choices: vec![Choice {
                        text: "Done".to_string(),
                        requires: Vec::new(),
                        check: None,
                        next: Next::End,
                        once: false,
                        effects: Vec::new(),
                    }],
                },
                Node {
                    id: NodeId("fail".to_string()),
                    speaker: "Scribe".to_string(),
                    text: "Not quite.".to_string(),
                    on_enter: Vec::new(),
                    choices: vec![Choice {
                        text: "Done".to_string(),
                        requires: Vec::new(),
                        check: None,
                        next: Next::End,
                        once: false,
                        effects: Vec::new(),
                    }],
                },
            ],
        };

        let profile: CheckProfile = sample_profile(1);

        let mut success_seed: Option<u64> = None;
        let mut failure_seed: Option<u64> = None;
        for s in 1_u64..=200_u64 {
            let mut r: Rng = Rng::new(s);
            let sum: RollSummary = roll_skill(&profile, Skill::Arcana, RollMode::Normal, &mut r);
            if sum.total >= 14 && success_seed.is_none() {
                success_seed = Some(s);
            }
            if sum.total <= 8 && failure_seed.is_none() {
                failure_seed = Some(s);
            }
            if success_seed.is_some() && failure_seed.is_some() {
                break;
            }
        }

        let s_win: u64 = success_seed.expect("find passing seed");
        let s_fail: u64 = failure_seed.expect("find failing seed");

        let mut flags_w: Flags = Flags::default();
        let mut c_w: Conversation = Conversation::start(&tree, &mut flags_w);
        let mut rng_w: Rng = Rng::new(s_win);
        let out_w: Outcome = c_w
            .choose(&tree, &mut flags_w, 0, &profile, RollMode::Normal, &mut rng_w)
            .expect("win choice");
        assert!(out_w.roll.as_ref().expect("has roll").success);
        assert_eq!(c_w.current_node, NodeId("win".to_string()));

        let mut flags_f: Flags = Flags::default();
        let mut c_f: Conversation = Conversation::start(&tree, &mut flags_f);
        let mut rng_f: Rng = Rng::new(s_fail);
        let out_f: Outcome = c_f
            .choose(&tree, &mut flags_f, 0, &profile, RollMode::Normal, &mut rng_f)
            .expect("fail choice");
        assert!(!out_f.roll.as_ref().expect("has roll").success);
        assert_eq!(c_f.current_node, NodeId("fail".to_string()));
    }

    #[test]
    fn retry_on_and_off_and_dc_never_in_view() {
        let tree: Tree = Tree {
            id: TreeId("retry_tree".to_string()),
            start: NodeId("start".to_string()),
            nodes: vec![
                Node {
                    id: NodeId("start".to_string()),
                    speaker: "Broker".to_string(),
                    text: "Make your pitch.".to_string(),
                    on_enter: Vec::new(),
                    choices: vec![
                        Choice {
                            text: "One-shot bluff".to_string(),
                            requires: Vec::new(),
                            check: Some(SkillCheckSpec {
                                skill: Skill::Deception,
                                dc: 29,
                                on_success: Next::End,
                                on_failure: Next::Node(NodeId("start".to_string())),
                                retry: false,
                            }),
                            next: Next::End,
                            once: false,
                            effects: Vec::new(),
                        },
                        Choice {
                            text: "Repeatable persuasion".to_string(),
                            requires: Vec::new(),
                            check: Some(SkillCheckSpec {
                                skill: Skill::Persuasion,
                                dc: 27,
                                on_success: Next::End,
                                on_failure: Next::Node(NodeId("start".to_string())),
                                retry: true,
                            }),
                            next: Next::End,
                            once: false,
                            effects: Vec::new(),
                        },
                    ],
                },
            ],
        };

        let mut flags: Flags = Flags::default();
        let mut convo: Conversation = Conversation::start(&tree, &mut flags);
        let profile: CheckProfile = sample_profile(-2);
        let mut rng: Rng = Rng::new(19);

        let v0: View = convo.view(&tree, &flags);
        let debug_str: String = format!("{v0:?}");
        assert!(!debug_str.contains("29"));
        assert!(!debug_str.contains("27"));
        assert_eq!(v0.options.len(), 2);

        // Fail choice 0 (retry: false) -> locked out afterward
        let _ = convo
            .choose(&tree, &mut flags, 0, &profile, RollMode::Normal, &mut rng)
            .expect("choose option 0");
        let v1: View = convo.view(&tree, &flags);
        assert_eq!(v1.options.len(), 1);
        assert_eq!(v1.options[0].text, "Repeatable persuasion");

        // Fail choice 1 (retry: true) -> remains available
        let _ = convo
            .choose(&tree, &mut flags, 0, &profile, RollMode::Normal, &mut rng)
            .expect("choose option 1");
        let v2: View = convo.view(&tree, &flags);
        assert_eq!(v2.options.len(), 1);
        assert_eq!(v2.options[0].text, "Repeatable persuasion");
    }

    #[test]
    fn effects_are_reported_and_flag_effects_applied() {
        let tree: Tree = Tree {
            id: TreeId("effects_tree".to_string()),
            start: NodeId("start".to_string()),
            nodes: vec![
                Node {
                    id: NodeId("start".to_string()),
                    speaker: "Quartermaster".to_string(),
                    text: "Take this.".to_string(),
                    on_enter: vec![Effect::SetFlag("met_qm".to_string())],
                    choices: vec![Choice {
                        text: "Accept rations and quest".to_string(),
                        requires: Vec::new(),
                        check: None,
                        next: Next::Node(NodeId("next_node".to_string())),
                        once: false,
                        effects: vec![
                            Effect::SetFlag("got_pack".to_string()),
                            Effect::GiveItem {
                                id: "rations".to_string(),
                                qty: 3,
                            },
                            Effect::StartQuest("supply_run".to_string()),
                        ],
                    }],
                },
                Node {
                    id: NodeId("next_node".to_string()),
                    speaker: "Quartermaster".to_string(),
                    text: "Good luck.".to_string(),
                    on_enter: vec![Effect::ClearFlag("met_qm".to_string())],
                    choices: vec![Choice {
                        text: "Finish".to_string(),
                        requires: Vec::new(),
                        check: None,
                        next: Next::End,
                        once: false,
                        effects: vec![Effect::AdvanceQuest("supply_run".to_string())],
                    }],
                },
            ],
        };

        let mut flags: Flags = Flags::default();
        let mut convo: Conversation = Conversation::start(&tree, &mut flags);
        assert!(flags.has("met_qm"));

        let profile: CheckProfile = sample_profile(0);
        let mut rng: Rng = Rng::new(31);
        let out: Outcome = convo
            .choose(&tree, &mut flags, 0, &profile, RollMode::Normal, &mut rng)
            .expect("apply effects");

        assert!(flags.has("got_pack"));
        assert!(!flags.has("met_qm"));
        assert_eq!(out.effects.len(), 2);
        assert!(out.effects.contains(&Effect::GiveItem {
            id: "rations".to_string(),
            qty: 3
        }));
        assert!(out.effects.contains(&Effect::StartQuest("supply_run".to_string())));
    }

    #[test]
    fn validate_reports_each_problem_kind() {
        let missing_start: Tree = Tree {
            id: TreeId("p1".to_string()),
            start: NodeId("nope".to_string()),
            nodes: vec![Node {
                id: NodeId("a".to_string()),
                speaker: "S".to_string(),
                text: "T".to_string(),
                on_enter: Vec::new(),
                choices: vec![Choice {
                    text: "End".to_string(),
                    requires: Vec::new(),
                    check: None,
                    next: Next::End,
                    once: false,
                    effects: Vec::new(),
                }],
            }],
        };
        assert!(validate(&missing_start)
            .contains(&Problem::MissingStartNode(NodeId("nope".to_string()))));

        let dup_and_dangling: Tree = Tree {
            id: TreeId("p2".to_string()),
            start: NodeId("n1".to_string()),
            nodes: vec![
                Node {
                    id: NodeId("n1".to_string()),
                    speaker: "S".to_string(),
                    text: "T".to_string(),
                    on_enter: Vec::new(),
                    choices: vec![Choice {
                        text: "Go missing".to_string(),
                        requires: Vec::new(),
                        check: None,
                        next: Next::Node(NodeId("ghost".to_string())),
                        once: false,
                        effects: Vec::new(),
                    }],
                },
                Node {
                    id: NodeId("n1".to_string()),
                    speaker: "S2".to_string(),
                    text: "T2".to_string(),
                    on_enter: Vec::new(),
                    choices: Vec::new(),
                },
                Node {
                    id: NodeId("island".to_string()),
                    speaker: "S3".to_string(),
                    text: "Dead end".to_string(),
                    on_enter: Vec::new(),
                    choices: Vec::new(),
                },
            ],
        };
        let p2_probs: Vec<Problem> = validate(&dup_and_dangling);
        assert!(p2_probs.contains(&Problem::DuplicateNodeId(NodeId("n1".to_string()))));
        assert!(p2_probs.contains(&Problem::DanglingTarget {
            from: NodeId("n1".to_string()),
            target: NodeId("ghost".to_string()),
        }));
        assert!(p2_probs.contains(&Problem::UnreachableNode(NodeId("island".to_string()))));
        assert!(p2_probs.contains(&Problem::DeadEndNode(NodeId("island".to_string()))));

        let bad_dc: Tree = Tree {
            id: TreeId("p3".to_string()),
            start: NodeId("s".to_string()),
            nodes: vec![Node {
                id: NodeId("s".to_string()),
                speaker: "S".to_string(),
                text: "T".to_string(),
                on_enter: Vec::new(),
                choices: vec![Choice {
                    text: "Impossible DC".to_string(),
                    requires: Vec::new(),
                    check: Some(SkillCheckSpec {
                        skill: Skill::Insight,
                        dc: 35,
                        on_success: Next::End,
                        on_failure: Next::End,
                        retry: false,
                    }),
                    next: Next::End,
                    once: false,
                    effects: Vec::new(),
                }],
            }],
        };
        assert!(validate(&bad_dc).contains(&Problem::InvalidDc {
            node: NodeId("s".to_string()),
            choice_index: 0,
            dc: 35,
        }));
    }

    #[test]
    fn sample_innkeeper_file_loads_and_validates_clean() {
        let dir: PathBuf = workspace_root().join("data").join("dialogue");
        let trees: Vec<Tree> = Tree::from_dir(&dir).expect("load data/dialogue");
        let innkeeper: &Tree = trees
            .iter()
            .find(|t| t.id == TreeId("innkeeper".to_string()))
            .expect("innkeeper tree present");
        let probs: Vec<Problem> = validate(innkeeper);
        assert!(probs.is_empty(), "expected no validation problems, got: {probs:?}");
    }

    #[test]
    fn progress_serde_round_trip() {
        let mut progress: Progress = Progress::default();
        progress.mark_once_used(&TreeId("innkeeper".to_string()), &NodeId("greeting".to_string()), 1);
        progress.lock_check(&TreeId("innkeeper".to_string()), &NodeId("greeting".to_string()), 0);

        let serialized: String = ron::to_string(&progress).expect("serialize Progress");
        let deserialized: Progress = ron::from_str(&serialized).expect("deserialize Progress");
        assert_eq!(progress, deserialized);
    }

    #[test]
    fn invalid_index_returns_error_and_changes_nothing() {
        let tree: Tree = Tree {
            id: TreeId("err_tree".to_string()),
            start: NodeId("start".to_string()),
            nodes: vec![Node {
                id: NodeId("start".to_string()),
                speaker: "Host".to_string(),
                text: "Welcome.".to_string(),
                on_enter: Vec::new(),
                choices: vec![Choice {
                    text: "Exit".to_string(),
                    requires: Vec::new(),
                    check: None,
                    next: Next::End,
                    once: false,
                    effects: Vec::new(),
                }],
            }],
        };

        let mut flags: Flags = Flags::default();
        let mut convo: Conversation = Conversation::start(&tree, &mut flags);
        let before_convo: Conversation = convo.clone();
        let before_flags: Flags = flags.clone();
        let profile: CheckProfile = sample_profile(0);
        let mut rng: Rng = Rng::new(55);

        let res = convo.choose(&tree, &mut flags, 99, &profile, RollMode::Normal, &mut rng);
        assert!(matches!(
            res,
            Err(DialogueError::InvalidOptionIndex {
                index: 99,
                available: 1
            })
        ));
        assert_eq!(convo, before_convo);
        assert_eq!(flags, before_flags);
    }

    #[test]
    fn duplicate_tree_id_in_dir_rejected() {
        let dir: PathBuf = temp_dir("dup_tree");
        let sample_ron: &str = r#"(
            id: TreeId("dup_id"),
            start: NodeId("a"),
            nodes: [
                Node(
                    id: NodeId("a"),
                    speaker: "NPC",
                    text: "Hi",
                    choices: [
                        Choice(
                            text: "Bye",
                            requires: [],
                            check: None,
                            next: End,
                            once: false,
                            effects: [],
                        ),
                    ],
                    on_enter: [],
                ),
            ],
        )"#;

        fs::write(dir.join("one.ron"), sample_ron).expect("write one.ron");
        fs::write(dir.join("two.ron"), sample_ron).expect("write two.ron");

        let err = Tree::from_dir(&dir).expect_err("reject duplicate TreeId");
        assert_eq!(err, DialogueError::DuplicateTreeId(TreeId("dup_id".to_string())));

        let _ = fs::remove_dir_all(&dir);
    }
}
