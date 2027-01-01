// SPDX-License-Identifier: GPL-3.0-only
//
// NexGen integration boundary. The upstream project remains the source of
// truth for tier names and handicap values; see the vendored-source plan in
// docs/nexgen-integration/SOURCE_AUDIT.md.

/// NexGen's workbook tier. Keep this distinct from VERA's `NextGen=` tuning
/// flag: this enum selects the external NexGen policy set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NexGenTier {
    Hard,
    Normal,
    Easy,
}

impl NexGenTier {
    /// The order used by NexGen's policy workbook loader.
    pub const ALL: [Self; 3] = [Self::Hard, Self::Normal, Self::Easy];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hard => "Hard",
            Self::Normal => "Normal",
            Self::Easy => "Easy",
        }
    }

    /// Map the original lobby `HouseHandicaps/MultiN` value. NexGen captures
    /// this slot setting before the native game normalizes its in-game AI
    /// difficulty, so `HouseDifficulty` is not a reliable source of policy
    /// tier once the match is running.
    pub const fn from_lobby_handicap(value: usize) -> Option<Self> {
        match value {
            0 => Some(Self::Hard),
            1 => Some(Self::Normal),
            2 => Some(Self::Easy),
            _ => None,
        }
    }

    /// Dynamically added co-op helpers have no original lobby slot. Preserve
    /// the helper's existing hard-difficulty setup and use NexGen's Hard book.
    pub const fn for_helper_ai() -> Self {
        Self::Hard
    }

    /// Resolve one of NexGen's seven tier-specific policy workbooks.
    pub fn workbook_filename(self, book: NexGenPolicyBook) -> String {
        format!("{}_{}.xlsx", book.stem(), self.as_str())
    }
}

/// The seven independent policy books consumed by NexGen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NexGenPolicyBook {
    ModeSelect,
    DevMode,
    UnitScore,
    CounterProduction,
    Maneuver,
    SpecialTasks,
    Defense,
}

impl NexGenPolicyBook {
    pub const ALL: [Self; 7] = [
        Self::ModeSelect,
        Self::DevMode,
        Self::UnitScore,
        Self::CounterProduction,
        Self::Maneuver,
        Self::SpecialTasks,
        Self::Defense,
    ];

    pub const fn stem(self) -> &'static str {
        match self {
            Self::ModeSelect => "ModeSelect",
            Self::DevMode => "DevMode",
            Self::UnitScore => "UnitScore",
            Self::CounterProduction => "CounterProduction",
            Self::Maneuver => "Maneuver",
            Self::SpecialTasks => "SpecialTasks",
            Self::Defense => "Defense",
        }
    }
}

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
