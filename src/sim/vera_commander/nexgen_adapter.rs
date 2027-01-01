// SPDX-License-Identifier: GPL-3.0-only
//
// NexGen integration boundary. The upstream project remains the source of
// truth for tier names and handicap values; see the vendored-source plan in
// docs/nexgen-integration/SOURCE_AUDIT.md.


use std::collections::{HashMap, HashSet};

use crate::sim::intern::InternedId;

pub use crate::sim::commander_state::{NexGenPolicyBook, NexGenTier};

/// The upstream NexGen.ini [Difficulty] values, represented separately from
/// the policy tier. These values are descriptive until the engine-side
/// economy, production, and combat hooks are implemented; do not apply them
/// by changing the ordinary HouseDifficulty fields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NexGenDifficultyRules {
    pub initial_money: f64,
    pub income: f64,
    pub build_speed: f64,
    pub discount: f64,
    pub gods_toy: bool,
    pub ignore_tech_tree: bool,
    pub body_strength: f64,
}

impl NexGenDifficultyRules {
    pub const fn for_tier(tier: NexGenTier) -> Self {
        match tier {
            NexGenTier::Easy => Self {
                initial_money: 0.8,
                income: 1.0,
                build_speed: 1.0,
                discount: 1.0,
                gods_toy: false,
                ignore_tech_tree: false,
                body_strength: 0.75,
            },
            NexGenTier::Normal => Self {
                initial_money: 1.0,
                income: 1.0,
                build_speed: 1.0,
                discount: 1.0,
                gods_toy: false,
                ignore_tech_tree: false,
                body_strength: 1.0,
            },
            NexGenTier::Hard => Self {
                initial_money: 1.0,
                income: 1.0,
                build_speed: 1.0,
                discount: 0.0,
                gods_toy: true,
                ignore_tech_tree: true,
                body_strength: 1.0,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn identity_map_requires_the_exact_object_pointer_and_unique_id_pair() {
        let mut map = NexGenIdentityMap::default();
        map.register_entity(0x1000, 41, 9001).unwrap();

        assert_eq!(map.resolve_entity(0x1000, 41), Some(9001));
        assert_eq!(map.resolve_entity(0x1000, 42), None);
        assert_eq!(map.resolve_entity(0x2000, 41), None);
        assert_eq!(
            map.register_entity(0x1000, 42, 9002),
            Err(NexGenIdentityMapError::DuplicatePointer)
        );
        assert_eq!(
            map.register_entity(0x2000, 41, 9002),
            Err(NexGenIdentityMapError::DuplicateObjectUniqueId)
        );
        assert_eq!(
            map.register_entity(0x2000, 42, 9001),
            Err(NexGenIdentityMapError::DuplicateStableEntityId)
        );
    }

    #[test]
    fn identity_map_requires_matching_house_and_type_secondary_keys() {
        let mut map = NexGenIdentityMap::default();
        let house = InternedId::from_index(7);
        let kind = InternedId::from_index(19);

        map.register_house(0x3000, 2, house).unwrap();
        map.register_type(0x4000, 11, kind).unwrap();

        assert_eq!(map.resolve_house(0x3000, 2), Some(house));
        assert_eq!(map.resolve_house(0x3000, 3), None);
        assert_eq!(map.resolve_house(0x5000, 2), None);
        assert_eq!(map.resolve_type(0x4000, 11), Some(kind));
        assert_eq!(map.resolve_type(0x4000, 12), None);
        assert_eq!(map.resolve_type(0x6000, 11), None);
    }

    #[test]
    fn identity_map_rejects_null_and_duplicate_identities() {
        let mut map = NexGenIdentityMap::default();
        assert_eq!(
            map.register_entity(0, 1, 1),
            Err(NexGenIdentityMapError::ZeroPointer)
        );
        assert_eq!(
            map.register_entity(1, 0, 1),
            Err(NexGenIdentityMapError::ZeroObjectUniqueId)
        );

        let house = InternedId::from_index(3);
        map.register_house(10, 0, house).unwrap();
        assert_eq!(
            map.register_house(11, 1, house),
            Err(NexGenIdentityMapError::DuplicateStableHouseId)
        );

        let kind = InternedId::from_index(4);
        map.register_type(20, 0, kind).unwrap();
        assert_eq!(
            map.register_type(21, 1, kind),
            Err(NexGenIdentityMapError::DuplicateStableTypeId)
        );
    }

    #[test]
    fn lobby_handicap_maps_to_the_matching_nexgen_tier() {
        assert_eq!(NexGenTier::from_lobby_handicap(0), Some(NexGenTier::Hard));
        assert_eq!(NexGenTier::from_lobby_handicap(1), Some(NexGenTier::Normal));
        assert_eq!(NexGenTier::from_lobby_handicap(2), Some(NexGenTier::Easy));
        assert_eq!(NexGenTier::from_lobby_handicap(3), None);
        assert_eq!(NexGenTier::for_helper_ai(), NexGenTier::Hard);
        assert_eq!(
            NexGenTier::ALL.map(NexGenTier::as_str),
            ["Hard", "Normal", "Easy"]
        );
    }

    #[test]
    fn all_seven_policy_books_resolve_to_the_upstream_filename_convention() {
        assert_eq!(NexGenPolicyBook::ALL.len(), 7);
        let filenames: Vec<_> = NexGenPolicyBook::ALL
            .map(|book| NexGenTier::Hard.workbook_filename(book))
            .into_iter()
            .collect();
        assert_eq!(
            filenames,
            vec![
                "ModeSelect_Hard.xlsx",
                "DevMode_Hard.xlsx",
                "UnitScore_Hard.xlsx",
                "CounterProduction_Hard.xlsx",
                "Maneuver_Hard.xlsx",
                "SpecialTasks_Hard.xlsx",
                "Defense_Hard.xlsx",
            ]
        );
        assert_eq!(
            NexGenTier::Easy.workbook_filename(NexGenPolicyBook::Maneuver),
            "Maneuver_Easy.xlsx"
        );
    }

    #[test]
    fn tier_handicaps_match_the_upstream_nexgen_ini() {
        let easy = NexGenDifficultyRules::for_tier(NexGenTier::Easy);
        assert_eq!(easy.initial_money, 0.8);
        assert_eq!(easy.body_strength, 0.75);
        assert!(!easy.gods_toy && !easy.ignore_tech_tree);

        let normal = NexGenDifficultyRules::for_tier(NexGenTier::Normal);
        assert_eq!(normal.initial_money, 1.0);
        assert_eq!(normal.discount, 1.0);
        assert_eq!(normal.body_strength, 1.0);
        assert!(!normal.gods_toy && !normal.ignore_tech_tree);

        let hard = NexGenDifficultyRules::for_tier(NexGenTier::Hard);
        assert_eq!(hard.discount, 0.0);
        assert!(hard.gods_toy && hard.ignore_tech_tree);
        assert_eq!(hard.body_strength, 1.0);
    }
}
