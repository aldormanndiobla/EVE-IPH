use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A character's trained skill levels, keyed by skill type ID.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Skills(BTreeMap<i64, u8>);

impl Skills {
    pub fn level(&self, skill_id: i64) -> i64 {
        self.0.get(&skill_id).copied().unwrap_or(0).into()
    }

    pub fn set(&mut self, skill_id: i64, level: u8) {
        self.0.insert(skill_id, level.min(5));
    }

    /// True when every required skill is trained to its required level.
    pub fn meets(&self, required: &RequiredSkills) -> bool {
        required.iter().all(|r| self.level(r.type_id) >= r.level.max(1))
    }
}

impl FromIterator<(i64, u8)> for Skills {
    fn from_iter<T: IntoIterator<Item = (i64, u8)>>(iter: T) -> Self {
        let mut skills = Skills::default();
        for (id, level) in iter {
            skills.set(id, level);
        }
        skills
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RequiredSkill {
    pub type_id: i64,
    pub name: String,
    pub level: i64,
}

/// Skills needed for a job, keeping only the highest level of each.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RequiredSkills(Vec<RequiredSkill>);

impl RequiredSkills {
    pub fn insert(&mut self, skill: RequiredSkill) {
        match self.0.iter_mut().find(|s| s.type_id == skill.type_id) {
            Some(existing) => existing.level = existing.level.max(skill.level),
            None => self.0.push(skill),
        }
    }

    pub fn extend(&mut self, other: &RequiredSkills) {
        for skill in &other.0 {
            self.insert(skill.clone());
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &RequiredSkill> {
        self.0.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
