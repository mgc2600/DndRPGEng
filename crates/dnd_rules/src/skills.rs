#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Ability {
    Strength,
    Dexterity,
    Constitution,
    Intelligence,
    Wisdom,
    Charisma,
}

/// Ability modifier: (score - 10) / 2, rounded down.
pub fn ability_modifier(score: i32) -> i32 {
    (score - 10).div_euclid(2)
}

/// Proficiency bonus by character level: +2 at level 1, +1 every four levels.
pub fn proficiency_bonus(level: u32) -> i32 {
    2 + (level.max(1) as i32 - 1) / 4
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Skill {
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

impl Skill {
    pub const ALL: [Skill; 18] = [
        Skill::Acrobatics,
        Skill::AnimalHandling,
        Skill::Arcana,
        Skill::Athletics,
        Skill::Deception,
        Skill::History,
        Skill::Insight,
        Skill::Intimidation,
        Skill::Investigation,
        Skill::Medicine,
        Skill::Nature,
        Skill::Perception,
        Skill::Performance,
        Skill::Persuasion,
        Skill::Religion,
        Skill::SleightOfHand,
        Skill::Stealth,
        Skill::Survival,
    ];

    pub fn ability(self) -> Ability {
        use Ability::*;
        match self {
            Skill::Acrobatics | Skill::SleightOfHand | Skill::Stealth => Dexterity,
            Skill::Athletics => Strength,
            Skill::AnimalHandling
            | Skill::Insight
            | Skill::Medicine
            | Skill::Perception
            | Skill::Survival => Wisdom,
            Skill::Arcana
            | Skill::History
            | Skill::Investigation
            | Skill::Nature
            | Skill::Religion => Intelligence,
            Skill::Deception | Skill::Intimidation | Skill::Performance | Skill::Persuasion => {
                Charisma
            }
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Skill::Acrobatics => "Acrobatics",
            Skill::AnimalHandling => "Animal Handling",
            Skill::Arcana => "Arcana",
            Skill::Athletics => "Athletics",
            Skill::Deception => "Deception",
            Skill::History => "History",
            Skill::Insight => "Insight",
            Skill::Intimidation => "Intimidation",
            Skill::Investigation => "Investigation",
            Skill::Medicine => "Medicine",
            Skill::Nature => "Nature",
            Skill::Perception => "Perception",
            Skill::Performance => "Performance",
            Skill::Persuasion => "Persuasion",
            Skill::Religion => "Religion",
            Skill::SleightOfHand => "Sleight of Hand",
            Skill::Stealth => "Stealth",
            Skill::Survival => "Survival",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Proficiency {
    #[default]
    Untrained,
    Proficient,
    Expertise,
}

#[derive(Clone, Copy, Debug)]
pub struct Abilities {
    pub strength: i32,
    pub dexterity: i32,
    pub constitution: i32,
    pub intelligence: i32,
    pub wisdom: i32,
    pub charisma: i32,
}

impl Abilities {
    pub fn score(&self, ability: Ability) -> i32 {
        match ability {
            Ability::Strength => self.strength,
            Ability::Dexterity => self.dexterity,
            Ability::Constitution => self.constitution,
            Ability::Intelligence => self.intelligence,
            Ability::Wisdom => self.wisdom,
            Ability::Charisma => self.charisma,
        }
    }

    pub fn modifier(&self, ability: Ability) -> i32 {
        ability_modifier(self.score(ability))
    }
}

/// Everything needed to resolve an ability or skill check.
/// Phase 07 grows this into the full character sheet.
#[derive(Clone, Debug)]
pub struct CheckProfile {
    pub abilities: Abilities,
    pub level: u32,
    pub proficiencies: Vec<(Skill, Proficiency)>,
}

impl CheckProfile {
    pub fn proficiency(&self, skill: Skill) -> Proficiency {
        self.proficiencies
            .iter()
            .find(|(s, _)| *s == skill)
            .map(|(_, p)| *p)
            .unwrap_or_default()
    }

    /// Ability modifier plus proficiency (doubled for Expertise).
    pub fn skill_modifier(&self, skill: Skill) -> i32 {
        let base = self.abilities.modifier(skill.ability());
        let pb = proficiency_bonus(self.level);
        base + match self.proficiency(skill) {
            Proficiency::Untrained => 0,
            Proficiency::Proficient => pb,
            Proficiency::Expertise => pb * 2,
        }
    }

    /// Passive score: 10 + the skill modifier.
    pub fn passive(&self, skill: Skill) -> i32 {
        10 + self.skill_modifier(skill)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hero(extra: Vec<(Skill, Proficiency)>) -> CheckProfile {
        CheckProfile {
            abilities: Abilities {
                strength: 12,
                dexterity: 14,
                constitution: 12,
                intelligence: 10,
                wisdom: 14,
                charisma: 10,
            },
            level: 1,
            proficiencies: extra,
        }
    }

    #[test]
    fn modifier_table() {
        for (score, expected) in [(1, -5), (8, -1), (9, -1), (10, 0), (11, 0), (12, 1), (15, 2), (20, 5)] {
            assert_eq!(ability_modifier(score), expected, "score {score}");
        }
    }

    #[test]
    fn proficiency_by_level() {
        for (level, expected) in [(1, 2), (4, 2), (5, 3), (8, 3), (9, 4), (13, 5), (17, 6), (20, 6)] {
            assert_eq!(proficiency_bonus(level), expected, "level {level}");
        }
    }

    #[test]
    fn skills_use_the_right_ability() {
        assert_eq!(Skill::Perception.ability(), Ability::Wisdom);
        assert_eq!(Skill::SleightOfHand.ability(), Ability::Dexterity);
        assert_eq!(Skill::Athletics.ability(), Ability::Strength);
        assert_eq!(Skill::Investigation.ability(), Ability::Intelligence);
        assert_eq!(Skill::ALL.len(), 18);
    }

    #[test]
    fn skill_modifiers() {
        let h = hero(vec![
            (Skill::Perception, Proficiency::Proficient),
            (Skill::Stealth, Proficiency::Expertise),
        ]);
        assert_eq!(h.skill_modifier(Skill::Perception), 4); // Wis +2, prof +2
        assert_eq!(h.skill_modifier(Skill::Stealth), 6); // Dex +2, expertise +4
        assert_eq!(h.skill_modifier(Skill::Athletics), 1); // Str +1, untrained
        assert_eq!(h.skill_modifier(Skill::Acrobatics), 2); // Dex +2, untrained
    }

    #[test]
    fn passive_perception() {
        let h = hero(vec![(Skill::Perception, Proficiency::Proficient)]);
        assert_eq!(h.passive(Skill::Perception), 14);
    }
}
