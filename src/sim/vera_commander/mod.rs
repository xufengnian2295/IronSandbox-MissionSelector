//! VERA AI's commander: the Brutal VERA AI player's own mind
//! (docs/en/vera-ai.md).
//!
//! VERA improvement, only for a computer house whose VERA AI `Brain=` is
//! nonzero at its difficulty ([`HouseState::plays_commander`]); Original AI,
//! humans, campaigns and the other VERA AI difficulties never run it. Such a
//! house skips the match's global AI teams: every `ThinkFrames=` frames the
//! commander reads the match as the house sees it ([`view`]), weighs its
//! army against the enemy's ([`model`]), plans what its factories build
//! ([`production`]) and leads its army ([`army`]). Its base builds as VERA
//! AI's base planner has it, but where no land path leads to the enemy the
//! commander moves a naval yard, then a radar and a battle lab, ahead in the
//! plan, each once its player could build it.
//!
//! Its orders are player commands from the house itself
//! (`CommandSender::HouseOrder`), given after the frame's player and module
//! commands ([`Simulation::apply_house_order_groups`]), so they pass the
//! checks a player's would. Its state is saved with the house and hashed,
//! so every machine of a match and every loaded game thinks alike. It uses
//! the existing computer economy and production speed. Its reasoning goes to
//! the `vera_ai` log target.
//!
//! Where two choices are about equally good (the target, the way there,
//! when to set out, where to gather, which unit to build) it rolls between
//! them ([`Dice`]), so no two matches play the same; a clearly better
//! choice always wins.
//!
//! [`HouseState::plays_commander`]: crate::sim::house_state::HouseState::plays_commander

mod army;
mod groups;
pub(crate) mod model;
pub mod nexgen_adapter;
pub mod nexgen_domain;
mod production;
mod route;
mod view;

use crate::rules::ruleset::RuleSet;
use crate::rules::vera_ai::BrainTuning;
use crate::sim::command::CommandEnvelope;
use crate::sim::commander_state::Approach;
use crate::sim::ext_modules::module_claims;
use crate::sim::intern::{InternedId, StringInterner};
use crate::sim::world::{FrameEffects, Simulation};

pub use crate::sim::commander_state::{CommanderState, FAILED_SITES, Plan};

const SITE_RETRY_FRAMES: u32 = 3000;
/// How near the straight way from its base to the enemy's a broken
/// bridge's hut stands for an engineer to mend it (`MendWays=`), in cells.
const MEND_WAY_CELLS: i32 = 12;
/// The engineers it may have before it builds none for its repair carriers
/// (`FillCarriers=`).
const REPAIR_ENGINEERS_MOST: usize = 3;
