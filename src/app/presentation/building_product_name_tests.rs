//! The AI type a building's status line names: a construction yard's
//! `building_choice`, and a naval yard's slot where the house either splits
//! the vehicle choice or shares it.

use super::*;
use crate::rules::{ini_parser::IniFile, ruleset::RuleSet};
use crate::sim::ai_unit_choice::{HouseAiUnitChoices, UnitChoiceKind};

fn choice_rules() -> RuleSet {
    RuleSet::from_ini(&IniFile::from_str(
        "[BuildingTypes]\n0=GACNST\n1=GAPILE\n2=GAWEAP\n3=GAYARD\n\
         [VehicleTypes]\n0=MTNK\n1=SHIP\n\
         [GACNST]\nStrength=1000\nConstructionYard=yes\nFactory=BuildingType\n\
         [GAPILE]\nStrength=1000\nFactory=InfantryType\n\
         [GAWEAP]\nStrength=1000\nFactory=UnitType\n\
         [GAYARD]\nStrength=1000\nFactory=UnitType\nNaval=yes\n\
         [MTNK]\nStrength=400\n\
         [SHIP]\nStrength=600\n",
    ))
    .expect("minimal AI choice rules")
}

fn id_of<'r>(chosen: Option<&'r crate::rules::object_type::ObjectType>) -> Option<&'r str> {
    chosen.map(|object| object.id.as_str())
}

#[test]
fn a_construction_yard_names_its_building_choice() {
    let rules = choice_rules();
    let choices = HouseAiUnitChoices::default();
    let yard = rules.object("GACNST").unwrap();
    assert_eq!(
        id_of(ai_chosen_product(&rules, yard, &choices, 1, false)),
        Some("GAPILE"),
        "the AI building queue's head is the next structure, not a unit slot"
    );
    assert_eq!(
        id_of(ai_chosen_product(&rules, yard, &choices, -1, false)),
        None,
        "an empty building queue names nothing"
    );
}

#[test]
fn a_shared_vehicle_slot_answers_for_a_naval_yard() {
    let rules = choice_rules();
    let yard = rules.object("GAYARD").unwrap();
    let shared = HouseAiUnitChoices::default()
        .with_choice(UnitChoiceKind::Unit, 0)
        .with_choice(UnitChoiceKind::NavalUnit, 1);
    assert_eq!(
        id_of(ai_chosen_product(&rules, yard, &shared, -1, false)),
        Some("MTNK"),
        "without a split choice the shipyard reads the one vehicle slot"
    );
    let naval_only = HouseAiUnitChoices::default().with_choice(UnitChoiceKind::NavalUnit, 1);
    assert_eq!(
        id_of(ai_chosen_product(&rules, yard, &naval_only, -1, false)),
        None,
        "the naval slot is not read while the house shares the vehicle choice"
    );
}

#[test]
fn a_split_house_reads_the_naval_slot() {
    let rules = choice_rules();
    let yard = rules.object("GAYARD").unwrap();
    let choices = HouseAiUnitChoices::default()
        .with_choice(UnitChoiceKind::Unit, 0)
        .with_choice(UnitChoiceKind::NavalUnit, 1);
    assert_eq!(
        id_of(ai_chosen_product(&rules, yard, &choices, -1, true)),
        Some("SHIP"),
        "a dynamically spawned AI's shipyard keeps its own naval choice"
    );
    assert_eq!(
        id_of(ai_chosen_product(
            &rules,
            rules.object("GAWEAP").unwrap(),
            &choices,
            -1,
            true
        )),
        Some("MTNK"),
        "a war factory keeps the land vehicle slot under the split choice"
    );
}
