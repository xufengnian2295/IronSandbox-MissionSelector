// SPDX-License-Identifier: GPL-3.0-only
//
// Host-neutral NexGen data boundary.
//
// These records deliberately contain no upstream process pointers, array
// indices, protobuf messages, DLL handles, or SteelSandbox command values.
// A host assigns stable IDs while building an observation and resolves them
// again immediately before applying an intent.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

macro_rules! stable_id {
    ($name:ident) => {
        #[derive(
            Clone,
            Copy,
            Debug,
            Default,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            Serialize,
            Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub u64);

        impl $name {
            pub const fn is_valid(self) -> bool {
                self.0 != 0
            }
        }
    };
}

stable_id!(NexGenHouseId);
stable_id!(NexGenObjectId);
stable_id!(NexGenTypeId);
stable_id!(NexGenFactoryId);
stable_id!(NexGenIntentId);

/// A map cell, independent of either host's coordinate encoding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NexGenCell {
    pub x: u16,
    pub y: u16,
}

impl NexGenCell {
    pub const fn new(x: u16, y: u16) -> Self {
        Self { x, y }
    }

    pub fn is_inside(self, width: u16, height: u16) -> bool {
        self.x < width && self.y < height
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NexGenObjectCategory {
    Building,
    Vehicle,
    Infantry,
    Aircraft,
    Naval,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NexGenFactoryCategory {
    Vehicle,
    Infantry,
    Aircraft,
    Naval,
    Building,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NexGenHouseObservation {
    pub id: NexGenHouseId,
    pub tier: Option<super::nexgen_adapter::NexGenTier>,
    pub credits: i64,
    pub defeated: bool,
    pub human: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NexGenObjectObservation {
    pub id: NexGenObjectId,
    pub owner: Option<NexGenHouseId>,
    pub type_id: NexGenTypeId,
    pub category: NexGenObjectCategory,
    pub cell: Option<NexGenCell>,
    pub health: i32,
    pub max_health: i32,
    pub on_map: bool,
    pub in_limbo: bool,
    pub deployed: bool,
    pub mind_controlled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NexGenFactoryObservation {
    pub id: NexGenFactoryId,
    pub owner: NexGenHouseId,
    pub category: NexGenFactoryCategory,
    pub product: Option<NexGenTypeId>,
    pub progress: u16,
    pub suspended: bool,
}

/// One immutable, match-scoped read of the host simulation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NexGenWorldObservation {
    pub match_epoch: u64,
    pub frame: u32,
    pub map_width: u16,
    pub map_height: u16,
    pub houses: Vec<NexGenHouseObservation>,
    pub objects: Vec<NexGenObjectObservation>,
    pub factories: Vec<NexGenFactoryObservation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NexGenObservationError {
    ZeroMatchEpoch,
    ZeroMapSize,
    DuplicateHouse(NexGenHouseId),
    DuplicateObject(NexGenObjectId),
    DuplicateFactory(NexGenFactoryId),
    InvalidHouse(NexGenHouseId),
    InvalidObject(NexGenObjectId),
    InvalidFactory(NexGenFactoryId),
    UnknownObjectOwner(NexGenObjectId, NexGenHouseId),
    UnknownFactoryOwner(NexGenFactoryId, NexGenHouseId),
    ObjectOutsideMap(NexGenObjectId, NexGenCell),
}

impl NexGenWorldObservation {
    /// Reject malformed identity graphs before any policy code sees them.
    pub fn validate(&self) -> Result<(), NexGenObservationError> {
        if self.match_epoch == 0 {
            return Err(NexGenObservationError::ZeroMatchEpoch);
        }
        if self.map_width == 0 || self.map_height == 0 {
            return Err(NexGenObservationError::ZeroMapSize);
        }

        let mut houses = HashSet::with_capacity(self.houses.len());
        for house in &self.houses {
            if !house.id.is_valid() {
                return Err(NexGenObservationError::InvalidHouse(house.id));
            }
            if !houses.insert(house.id) {
                return Err(NexGenObservationError::DuplicateHouse(house.id));
            }
        }

        let mut objects = HashSet::with_capacity(self.objects.len());
        for object in &self.objects {
            if !object.id.is_valid() || !object.type_id.is_valid() {
                return Err(NexGenObservationError::InvalidObject(object.id));
            }
            if !objects.insert(object.id) {
                return Err(NexGenObservationError::DuplicateObject(object.id));
            }
            if let Some(owner) = object.owner
                && !houses.contains(&owner)
            {
                return Err(NexGenObservationError::UnknownObjectOwner(object.id, owner));
            }
            if let Some(cell) = object.cell
                && !cell.is_inside(self.map_width, self.map_height)
            {
                return Err(NexGenObservationError::ObjectOutsideMap(object.id, cell));
            }
        }

        let mut factories = HashSet::with_capacity(self.factories.len());
        for factory in &self.factories {
            if !factory.id.is_valid() || factory.product.is_some_and(|product| !product.is_valid())
            {
                return Err(NexGenObservationError::InvalidFactory(factory.id));
            }
            if !factories.insert(factory.id) {
                return Err(NexGenObservationError::DuplicateFactory(factory.id));
            }
            if !houses.contains(&factory.owner) {
                return Err(NexGenObservationError::UnknownFactoryOwner(
                    factory.id,
                    factory.owner,
                ));
            }
        }
        Ok(())
    }

    pub fn house(&self, id: NexGenHouseId) -> Option<&NexGenHouseObservation> {
        self.houses.iter().find(|house| house.id == id)
    }

    pub fn object(&self, id: NexGenObjectId) -> Option<&NexGenObjectObservation> {
        self.objects.iter().find(|object| object.id == id)
    }
}

/// Typed mission semantics. Host-specific mission numbers are translated
/// before entering this enum and are never exposed to the decision engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NexGenMission {
    Attack(NexGenObjectId),
    Move(NexGenCell),
    AttackMove(NexGenCell),
    Guard(NexGenObjectId),
    Harvest,
    ReturnToBase,
    Hold,
    Sentry {
        cell: Option<NexGenCell>,
        hold_fire: bool,
    },
}

/// A decision emitted by NexGen. It is a request, not an executable host
/// command; the host must revalidate every referenced identity on application.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NexGenIntent {
    Produce {
        house: NexGenHouseId,
        factory: NexGenFactoryId,
        product: NexGenTypeId,
    },
    PlaceBuilding {
        house: NexGenHouseId,
        building: NexGenTypeId,
        cell: NexGenCell,
    },
    SetMission {
        house: NexGenHouseId,
        actor: NexGenObjectId,
        mission: NexGenMission,
    },
    SetRepair {
        house: NexGenHouseId,
        building: NexGenObjectId,
        enabled: bool,
    },
    SellBuilding {
        house: NexGenHouseId,
        building: NexGenObjectId,
    },
    SetDeployed {
        house: NexGenHouseId,
        actor: NexGenObjectId,
        deployed: bool,
    },
    CancelProduction {
        house: NexGenHouseId,
        factory: NexGenFactoryId,
        product: NexGenTypeId,
        production_id: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NexGenReceiptStatus {
    Accepted,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NexGenReceipt {
    pub intent_id: NexGenIntentId,
    pub status: NexGenReceiptStatus,
    pub code: i32,
    pub frame: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observation() -> NexGenWorldObservation {
        NexGenWorldObservation {
            match_epoch: 1,
            frame: 120,
            map_width: 64,
            map_height: 64,
            houses: vec![NexGenHouseObservation {
                id: NexGenHouseId(1),
                tier: Some(super::super::nexgen_adapter::NexGenTier::Hard),
                credits: 5000,
                defeated: false,
                human: false,
            }],
            objects: vec![NexGenObjectObservation {
                id: NexGenObjectId(10),
                owner: Some(NexGenHouseId(1)),
                type_id: NexGenTypeId(100),
                category: NexGenObjectCategory::Vehicle,
                cell: Some(NexGenCell::new(8, 9)),
                health: 100,
                max_health: 100,
                on_map: true,
                in_limbo: false,
                deployed: false,
                mind_controlled: false,
            }],
            factories: vec![NexGenFactoryObservation {
                id: NexGenFactoryId(20),
                owner: NexGenHouseId(1),
                category: NexGenFactoryCategory::Vehicle,
                product: Some(NexGenTypeId(100)),
                progress: 50,
                suspended: false,
            }],
        }
    }

    #[test]
    fn host_neutral_observation_accepts_stable_identity_graph() {
        let world = observation();
        assert_eq!(world.validate(), Ok(()));
        assert_eq!(world.house(NexGenHouseId(1)).unwrap().credits, 5000);
        assert_eq!(
            world.object(NexGenObjectId(10)).unwrap().cell,
            Some(NexGenCell::new(8, 9))
        );
    }

    #[test]
    fn observation_rejects_duplicate_and_dangling_identities() {
        let mut world = observation();
        world.houses.push(world.houses[0].clone());
        assert_eq!(
            world.validate(),
            Err(NexGenObservationError::DuplicateHouse(NexGenHouseId(1)))
        );

        let mut world = observation();
        world.objects[0].owner = Some(NexGenHouseId(2));
        assert_eq!(
            world.validate(),
            Err(NexGenObservationError::UnknownObjectOwner(
                NexGenObjectId(10),
                NexGenHouseId(2)
            ))
        );
    }

    #[test]
    fn observation_rejects_out_of_map_entities_and_zero_ids() {
        let mut world = observation();
        world.objects[0].cell = Some(NexGenCell::new(64, 9));
        assert_eq!(
            world.validate(),
            Err(NexGenObservationError::ObjectOutsideMap(
                NexGenObjectId(10),
                NexGenCell::new(64, 9)
            ))
        );

        let mut world = observation();
        world.factories[0].id = NexGenFactoryId(0);
        assert_eq!(
            world.validate(),
            Err(NexGenObservationError::InvalidFactory(NexGenFactoryId(0)))
        );
    }
}
