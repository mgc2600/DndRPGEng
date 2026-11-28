use crate::dice::Rng;
use crate::skills::{CheckProfile, Skill};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RollMode {
    #[default]
    Normal,
    Advantage,
    Disadvantage,
}

/// What a roll looked like, safe to show to players (it doesn't include the DC).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RollSummary {
    pub natural: u32,
    pub modifier: i32,
    pub total: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CheckResult {
    pub roll: RollSummary,
    pub dc: i32,
    pub success: bool,
}

/// Resolve a skill check from d20 results that were already rolled.
/// `rolls` holds two d20s; the second is only used with advantage or disadvantage.
/// An ability check succeeds when the total meets or beats the DC. A natural
/// 20 or 1 has no special effect on ability checks.
pub fn resolve_skill_check(
    profile: &CheckProfile,
    skill: Skill,
    dc: i32,
    mode: RollMode,
    rolls: (u32, u32),
) -> CheckResult {
    let natural = match mode {
        RollMode::Normal => rolls.0,
        RollMode::Advantage => rolls.0.max(rolls.1),
        RollMode::Disadvantage => rolls.0.min(rolls.1),
    };
    let modifier = profile.skill_modifier(skill);
    let total = natural as i32 + modifier;
    CheckResult {
        roll: RollSummary { natural, modifier, total },
        dc,
        success: total >= dc,
    }
}

/// Roll and resolve a skill check.
pub fn skill_check(
    profile: &CheckProfile,
    skill: Skill,
    dc: i32,
    mode: RollMode,
    rng: &mut Rng,
) -> CheckResult {
    let rolls = (rng.roll(20), rng.roll(20));
    resolve_skill_check(profile, skill, dc, mode, rolls)
}

/// Roll a skill check without comparing it to anything. Used when one roll is
/// compared against several DCs (a Perception scan).
pub fn roll_skill(
    profile: &CheckProfile,
    skill: Skill,
    mode: RollMode,
    rng: &mut Rng,
) -> RollSummary {
    let rolls = (rng.roll(20), rng.roll(20));
    resolve_skill_check(profile, skill, 0, mode, rolls).roll
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::{Abilities, Proficiency};

    #[test]
    fn roll_skill_adds_the_modifier() {
        let h = hero(); // Perception +4
        let mut rng = Rng::new(5);
        for _ in 0..100 {
            let r = roll_skill(&h, Skill::Perception, RollMode::Normal, &mut rng);
            assert_eq!(r.modifier, 4);
            assert_eq!(r.total, r.natural as i32 + 4);
        }
    }
	
	fn hero() -> CheckProfile {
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
            proficiencies: vec![(Skill::Perception, Proficiency::Proficient)],
        }
    }

    #[test]
    fn advantage_and_disadvantage_pick_the_right_die() {
        let h = hero();
        let r = |mode| resolve_skill_check(&h, Skill::Perception, 10, mode, (5, 18)).roll.natural;
        assert_eq!(r(RollMode::Normal), 5);
        assert_eq!(r(RollMode::Advantage), 18);
        assert_eq!(r(RollMode::Disadvantage), 5);
    }

    #[test]
    fn meeting_the_dc_succeeds() {
        let h = hero(); // Perception +4
        let hit = resolve_skill_check(&h, Skill::Perception, 15, RollMode::Normal, (11, 1));
        assert_eq!(hit.roll.total, 15);
        assert!(hit.success);
        let miss = resolve_skill_check(&h, Skill::Perception, 15, RollMode::Normal, (10, 1));
        assert_eq!(miss.roll.total, 14);
        assert!(!miss.success);
    }

    #[test]
    fn natural_20_is_not_an_automatic_success() {
        let h = hero();
        let r = resolve_skill_check(&h, Skill::Perception, 30, RollMode::Normal, (20, 1));
        assert_eq!(r.roll.total, 24);
        assert!(!r.success);
    }

    #[test]
    fn rolling_uses_the_rng() {
        let h = hero();
        let mut rng = Rng::new(9);
        for _ in 0..200 {
            let r = skill_check(&h, Skill::Perception, 12, RollMode::Normal, &mut rng);
            assert!((1..=20).contains(&r.roll.natural));
            assert_eq!(r.success, r.roll.total >= 12);
        }
    }
}
