// SPDX-License-Identifier: GPL-3.0-only
//
// NexGen integration boundary. The upstream project remains the source of
// truth for tier names and handicap values; see the vendored-source plan in
// docs/nexgen-integration/SOURCE_AUDIT.md.

use std::collections::{HashMap, HashSet};

use crate::sim::intern::InternedId;

pub use crate::sim::commander_state::{NexGenPolicyBook, NexGenTier};

/// NexGen's native IPC command namespace. These values must never be cast to
/// SteelSandbox's `Command` enum or replay discriminants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum NexGenOpcode {
    Produce = 1,
    Place = 2,
    Deploy = 3,
    Deliver = 4,
    Sell = 5,
    Repair = 6,
    Mission = 7,
    Cancel = 8,
    Special = 9,
}

impl TryFrom<u8> for NexGenOpcode {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::Produce),
            2 => Ok(Self::Place),
            3 => Ok(Self::Deploy),
            4 => Ok(Self::Deliver),
            5 => Ok(Self::Sell),
            6 => Ok(Self::Repair),
            7 => Ok(Self::Mission),
            8 => Ok(Self::Cancel),
            9 => Ok(Self::Special),
            other => Err(other),
        }
    }
}

/// NexGen repair requests are desired-state controls, not a generic toggle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NexGenRepairControl {
    Toggle,
    Disable,
    Enable,
}

impl TryFrom<i32> for NexGenRepairControl {
    type Error = i32;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            -1 => Ok(Self::Toggle),
            0 => Ok(Self::Disable),
            1 => Ok(Self::Enable),
            other => Err(other),
        }
    }
}

/// Convert NexGen's 1/256-cell world coordinate to a map cell. Negative and
/// out-of-range values are rejected instead of being truncated into a cell.
pub fn nexgen_world_coord_to_cell(value: i32) -> Option<u16> {
    if value < 0 {
        return None;
    }
    u16::try_from(value / 256).ok()
}

/// NexGen op=5 sale eligibility modes. All three modes still request a sale;
/// the mode only changes the guard that must pass before the sale is issued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NexGenSaleGuard {
    Ordinary,
    RedundantPair,
    IdleBuilding,
}

impl TryFrom<u8> for NexGenSaleGuard {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Ordinary),
            1 => Ok(Self::RedundantPair),
            2 => Ok(Self::IdleBuilding),
            other => Err(other),
        }
    }
}

/// Known NexGen op=7 mission kinds. The final two values are protocol/control
/// markers, not ordinary game missions; adapters must consume them internally.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NexGenMissionKind {
    AttackTarget,
    MoveToCell,
    FighterReturn,
    Harvest,
    Hold,
    AttackMove,
    OverloadAttack,
    ParasiteAttack,
    StationaryAttack,
    ControlledMove,
    ControlledAttack,
    PressureAdvance,
    Sentry,
    FocusBuilding,
    RadiationAttack,
    InternalReceipt,
    OreEscapeEnd,
}

impl NexGenMissionKind {
    /// True only for mission kinds whose complete semantics fit the ordinary
    /// actor/target/cell payload. Extended and specialized protocols must be
    /// decoded by their own adapters before any native command is emitted.
    pub const fn is_engine_order(self) -> bool {
        matches!(
            self,
            Self::AttackTarget
                | Self::MoveToCell
                | Self::FighterReturn
                | Self::Harvest
                | Self::Hold
                | Self::AttackMove
                | Self::FocusBuilding
        )
    }

    /// These mission kinds are handled by dedicated upstream control paths,
    /// not by the generic engine mission dispatcher.
    pub const fn uses_special_protocol(self) -> bool {
        matches!(
            self,
            Self::OverloadAttack
                | Self::ParasiteAttack
                | Self::StationaryAttack
                | Self::ControlledMove
                | Self::ControlledAttack
                | Self::PressureAdvance
                | Self::Sentry
                | Self::RadiationAttack
        )
    }

    /// ControlledMove (0x77) can carry yard-exit and protected-hold metadata
    /// in z/flag. The basic mission payload does not preserve those fields.
    pub const fn requires_extended_metadata(self) -> bool {
        matches!(self, Self::ControlledMove)
    }

    /// Controlled combat handlers require a live, identity-checked target.
    pub const fn requires_target_identity(self) -> bool {
        matches!(
            self,
            Self::OverloadAttack
                | Self::ParasiteAttack
                | Self::StationaryAttack
                | Self::ControlledAttack
        )
    }
}

impl TryFrom<u8> for NexGenMissionKind {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::AttackTarget),
            2 => Ok(Self::MoveToCell),
            7 => Ok(Self::FighterReturn),
            10 => Ok(Self::Harvest),
            13 => Ok(Self::Hold),
            29 => Ok(Self::AttackMove),
            0x74 => Ok(Self::OverloadAttack),
            0x75 => Ok(Self::ParasiteAttack),
            0x76 => Ok(Self::StationaryAttack),
            0x77 => Ok(Self::ControlledMove),
            0x78 => Ok(Self::ControlledAttack),
            0x79 => Ok(Self::PressureAdvance),
            0x7a => Ok(Self::Sentry),
            0x7b => Ok(Self::FocusBuilding),
            0x7d => Ok(Self::RadiationAttack),
            0x7e => Ok(Self::InternalReceipt),
            0x7f => Ok(Self::OreEscapeEnd),
            other => Err(other),
        }
    }
}

/// Metadata markers carried by NexGen's controlled-move (0x77) mission.
/// These values occupy coord_z in the upstream command slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NexGenControlledMoveMarker {
    Ordinary,
    YardExit,
    ProtectedHold,
}

impl TryFrom<i32> for NexGenControlledMoveMarker {
    type Error = i32;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Ordinary),
            0x4558_4954 => Ok(Self::YardExit),
            0x484F_4C44 => Ok(Self::ProtectedHold),
            other => Err(other),
        }
    }
}

/// Actor classes accepted by specialized NexGen mission handlers. The
/// host adapter must validate these against its current observation before
/// translating the request into a native command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NexGenActorConstraint {
    Any,
    ControlledCombatUnit,
    Infantry,
    DeployerInfantry,
}

/// Lossless, identity-checked envelope for mission families that the basic
/// actor/target/cell payload cannot safely represent. The raw flag is retained
/// when no target pointer is present because its meaning depends on the protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NexGenExtendedMissionPayload {
    pub actor_id: u64,
    pub kind: NexGenMissionKind,
    pub target_id: Option<u64>,
    pub cell: Option<(u16, u16)>,
    pub marker: Option<NexGenControlledMoveMarker>,
    pub actor_constraint: NexGenActorConstraint,
    /// Raw op=7 flag when no target pointer is present (yard identity / escape token).
    pub auxiliary_value: u32,
    /// Some(false) means sentry auto-acquisition; Some(true) means hold fire.
    /// None is used by mission families outside the sentry protocol.
    pub sentry_hold_fire: Option<bool>,
}

impl NexGenExtendedMissionPayload {
    pub fn resolve(
        actor_pointer: u32,
        actor_unique_id: u32,
        kind: u8,
        target_pointer: u32,
        target_unique_id: u32,
        world_x: i32,
        world_y: i32,
        coord_z: i32,
        identities: &NexGenIdentityMap,
    ) -> Option<Self> {
        let kind = NexGenMissionKind::try_from(kind).ok()?;
        // For controlled moves, the wire flag is an opaque extension value:
        // source-yard UniqueID for YARD_EXIT, or a maneuver token for other moves.
        let auxiliary_value = if kind == NexGenMissionKind::ControlledMove && target_pointer == 0 {
            target_unique_id
        } else {
            0
        };
        if !kind.requires_extended_metadata() && !kind.uses_special_protocol() {
            return None;
        }

        let actor_id = identities.resolve_entity(actor_pointer, actor_unique_id)?;
        let actor_constraint = match kind {
            NexGenMissionKind::OverloadAttack
            | NexGenMissionKind::ParasiteAttack
            | NexGenMissionKind::StationaryAttack
            | NexGenMissionKind::ControlledMove
            | NexGenMissionKind::ControlledAttack => NexGenActorConstraint::ControlledCombatUnit,
            NexGenMissionKind::PressureAdvance | NexGenMissionKind::Sentry => {
                NexGenActorConstraint::Infantry
            }
            NexGenMissionKind::RadiationAttack => NexGenActorConstraint::DeployerInfantry,
            _ => NexGenActorConstraint::Any,
        };
        let sentry_protocol = matches!(
            kind,
            NexGenMissionKind::PressureAdvance | NexGenMissionKind::Sentry
        );
        let sentry_hold_fire = if sentry_protocol {
            if target_pointer == 0 {
                match target_unique_id {
                    0 => Some(false),
                    0x5146 => Some(true),
                    _ => return None,
                }
            } else {
                if target_unique_id == 0 {
                    return None;
                }
                Some(false)
            }
        } else {
            if target_pointer == 0
                && target_unique_id != 0
                && kind != NexGenMissionKind::ControlledMove
            {
                return None;
            }
            None
        };
        let target_id = if target_pointer == 0 {
            None
        } else {
            Some(identities.resolve_entity(target_pointer, target_unique_id)?)
        };

        let needs_cell = matches!(
            kind,
            NexGenMissionKind::ControlledMove
                | NexGenMissionKind::PressureAdvance
                | NexGenMissionKind::RadiationAttack
        );
        let cell = if needs_cell {
            Some((
                nexgen_world_coord_to_cell(world_x)?,
                nexgen_world_coord_to_cell(world_y)?,
            ))
        } else {
            None
        };

        let marker = if kind.requires_extended_metadata() {
            Some(NexGenControlledMoveMarker::try_from(coord_z).ok()?)
        } else {
            None
        };

        // Yard exit carries the source facility UniqueID in the auxiliary
        // field, not a target pointer. Require it to be present.
        if marker == Some(NexGenControlledMoveMarker::YardExit)
            && (target_pointer != 0 || auxiliary_value == 0)
        {
            return None;
        }

        // These protocols have different target contracts. Controlled attack
        // requires a live identity; sentry may be targetless; pressure and
        // radiation are coordinate-driven.
        if kind.requires_target_identity() && target_id.is_none() {
            return None;
        }
        if matches!(
            kind,
            NexGenMissionKind::PressureAdvance | NexGenMissionKind::RadiationAttack
        ) && target_id.is_some()
        {
            return None;
        }

        Some(Self {
            actor_id,
            kind,
            target_id,
            cell,
            marker,
            actor_constraint,
            sentry_hold_fire,
            auxiliary_value,
        })
    }
}

/// NexGen op=9 subprotocols. The native handler assigns different meanings to
/// the same slot fields according to kind; keep each payload strongly typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NexGenSpecialPayload {
    /// kind=0: stage 0 disables the task; stages 1 and 2 publish its target.
    IronTask { stage: u8, goal: Option<(u16, u16)> },
    /// kind=1: fire a ready reconnaissance or paradrop superweapon.
    TargetedSuperweapon {
        super_index: u32,
        target_cell: (u16, u16),
    },
    /// kind=2: paired Chronosphere source and destination.
    ChronosphereShift {
        super_index: u32,
        source_cell: (u16, u16),
        destination_cell: (u16, u16),
    },
    /// kind=3: register a specific vehicle/passenger pair after a launch.
    RegisterChronoCarrier {
        carrier_id: u64,
        passenger_id: u64,
        request_frame: u32,
        destination_cell: (u16, u16),
    },
    /// kind=4: remove the matching carrier record; no game order is issued.
    EndChronoCarrier {
        carrier_id: u64,
        passenger_id: u64,
        request_frame: u32,
        destination_cell: (u16, u16),
    },
}

impl NexGenSpecialPayload {
    /// Decode the exact op=9 slot layout. Coordinate fields are interpreted
    /// per subprotocol rather than treated as generic coordinates.
    pub fn resolve(
        kind: u8,
        heap: u32,
        actor_pointer: u32,
        target_pointer: u32,
        coord_x: i32,
        coord_y: i32,
        coord_z: i32,
        identities: &NexGenIdentityMap,
    ) -> Option<Self> {
        let packed_cell = |value: i32| {
            let packed = u32::try_from(value).ok()?;
            Some((packed as u16, (packed >> 16) as u16))
        };

        match kind {
            0 => {
                if actor_pointer != 0 || target_pointer != 0 || heap > 2 || coord_z != 0 {
                    return None;
                }
                let stage = heap as u8;
                let goal = if stage == 0 {
                    None
                } else {
                    Some((
                        nexgen_world_coord_to_cell(coord_x)?,
                        nexgen_world_coord_to_cell(coord_y)?,
                    ))
                };
                Some(Self::IronTask { stage, goal })
            }
            1 => {
                if actor_pointer != 0 || target_pointer != 0 || coord_z != 0 {
                    return None;
                }
                Some(Self::TargetedSuperweapon {
                    super_index: heap,
                    target_cell: (
                        nexgen_world_coord_to_cell(coord_x)?,
                        nexgen_world_coord_to_cell(coord_y)?,
                    ),
                })
            }
            2 => {
                if actor_pointer != 0 || target_pointer != 0 {
                    return None;
                }
                Some(Self::ChronosphereShift {
                    super_index: heap,
                    source_cell: (
                        nexgen_world_coord_to_cell(coord_x)?,
                        nexgen_world_coord_to_cell(coord_y)?,
                    ),
                    destination_cell: packed_cell(coord_z)?,
                })
            }
            3 => {
                let request_frame = u32::try_from(coord_x).ok()?;
                let passenger_uid = u32::try_from(coord_z).ok()?;
                Some(Self::RegisterChronoCarrier {
                    carrier_id: identities.resolve_entity(actor_pointer, heap)?,
                    passenger_id: identities.resolve_entity(target_pointer, passenger_uid)?,
                    request_frame,
                    destination_cell: packed_cell(coord_y)?,
                })
            }
            4 => {
                let request_frame = u32::try_from(coord_x).ok()?;
                let passenger_uid = u32::try_from(coord_z).ok()?;
                Some(Self::EndChronoCarrier {
                    carrier_id: identities.resolve_entity(actor_pointer, heap)?,
                    passenger_id: identities.resolve_entity(target_pointer, passenger_uid)?,
                    request_frame,
                    destination_cell: packed_cell(coord_y)?,
                })
            }
            _ => None,
        }
    }
}

/// A type identity supplied by the upstream process. The pointer and array
/// index are valid only for the current observation and must be resolved
/// before an intent is retained or scheduled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NexGenTypeRef {
    pub pointer: u32,
    pub array_index: u32,
}

/// Resolved production request. `kind` is deliberately retained as an opaque
/// upstream discriminator until every RTTI/category variant is audited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NexGenProductionPayload {
    pub type_id: InternedId,
    pub heap_type_index: u32,
    pub kind: u8,
    pub naval: bool,
}

impl NexGenProductionPayload {
    pub fn resolve(
        type_ref: NexGenTypeRef,
        kind: u8,
        naval: bool,
        identities: &NexGenIdentityMap,
    ) -> Option<Self> {
        Some(Self {
            type_id: identities.resolve_type(type_ref.pointer, type_ref.array_index)?,
            heap_type_index: type_ref.array_index,
            kind,
            naval,
        })
    }
}

/// Resolved building-placement request. Coordinates are converted from
/// NexGen's fixed-point world units only after type identity is validated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NexGenPlacementPayload {
    pub type_id: InternedId,
    pub cell_x: u16,
    pub cell_y: u16,
}

impl NexGenPlacementPayload {
    pub fn resolve(
        type_pointer: u32,
        world_x: i32,
        world_y: i32,
        identities: &NexGenIdentityMap,
    ) -> Option<Self> {
        Some(Self {
            type_id: identities.resolve_type_pointer(type_pointer)?,
            cell_x: nexgen_world_coord_to_cell(world_x)?,
            cell_y: nexgen_world_coord_to_cell(world_y)?,
        })
    }
}

/// Delivery identifies the exact completed product type; it must not be
/// reduced to a category-only `PlaceProducedMobile` command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NexGenDeliveryPayload {
    pub type_id: InternedId,
}

impl NexGenDeliveryPayload {
    pub fn resolve(type_pointer: u32, identities: &NexGenIdentityMap) -> Option<Self> {
        Some(Self {
            type_id: identities.resolve_type_pointer(type_pointer)?,
        })
    }
}

/// NexGen op=3 deploy semantics. Kind 0 addresses vehicle/MCV posture;
/// kinds 1 and 2 request infantry deploy and undeploy respectively.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NexGenDeployKind {
    VehicleOrMcv,
    InfantryDeploy,
    InfantryUndeploy,
}

impl TryFrom<u8> for NexGenDeployKind {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::VehicleOrMcv),
            1 => Ok(Self::InfantryDeploy),
            2 => Ok(Self::InfantryUndeploy),
            other => Err(other),
        }
    }
}

/// Deployment request resolved to a stable entity identity. The vehicle/MCV
/// variant remains a posture toggle at the NexGen protocol layer; callers
/// must inspect current state before emitting a native command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NexGenDeployPayload {
    pub entity_id: u64,
    pub kind: NexGenDeployKind,
}

impl NexGenDeployPayload {
    pub fn resolve(
        entity_pointer: u32,
        entity_unique_id: u32,
        kind: u8,
        identities: &NexGenIdentityMap,
    ) -> Option<Self> {
        Some(Self {
            entity_id: identities.resolve_entity(entity_pointer, entity_unique_id)?,
            kind: NexGenDeployKind::try_from(kind).ok()?,
        })
    }
}

/// Exact NexGen op=8 production cancellation identity. A factory, its owner,
/// its unique production slot, and its product type must all match the same
/// current observation before cancellation can be translated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NexGenCancelPayload {
    pub house_id: InternedId,
    pub factory_id: u64,
    pub production_unique_id: u32,
    pub product_type_id: InternedId,
}

impl NexGenCancelPayload {
    pub fn resolve(
        house_pointer: u32,
        house_array_index: i32,
        factory_pointer: u32,
        factory_unique_id: u32,
        product_type: NexGenTypeRef,
        identities: &NexGenIdentityMap,
    ) -> Option<Self> {
        Some(Self {
            house_id: identities.resolve_house(house_pointer, house_array_index)?,
            factory_id: identities.resolve_entity(factory_pointer, factory_unique_id)?,
            production_unique_id: factory_unique_id,
            product_type_id: identities
                .resolve_type(product_type.pointer, product_type.array_index)?,
        })
    }
}

/// Resolved mission request. Raw pointers never leave this adapter; optional
/// target and cell fields are populated only for mission families that use them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NexGenMissionPayload {
    pub actor_id: u64,
    pub kind: NexGenMissionKind,
    pub target_id: Option<u64>,
    pub cell: Option<(u16, u16)>,
}

impl NexGenMissionPayload {
    pub fn resolve(
        actor_pointer: u32,
        actor_unique_id: u32,
        kind: u8,
        target_pointer: u32,
        target_unique_id: u32,
        world_x: i32,
        world_y: i32,
        identities: &NexGenIdentityMap,
    ) -> Option<Self> {
        let kind = NexGenMissionKind::try_from(kind).ok()?;
        if !kind.is_engine_order() {
            return None;
        }
        let actor_id = identities.resolve_entity(actor_pointer, actor_unique_id)?;
        let needs_target = matches!(
            kind,
            NexGenMissionKind::AttackTarget
                | NexGenMissionKind::FighterReturn
                | NexGenMissionKind::OverloadAttack
                | NexGenMissionKind::ParasiteAttack
                | NexGenMissionKind::StationaryAttack
                | NexGenMissionKind::ControlledAttack
                | NexGenMissionKind::FocusBuilding
        );
        let optional_target = matches!(kind, NexGenMissionKind::Sentry);
        let target_id = if needs_target || (optional_target && target_pointer != 0) {
            Some(identities.resolve_entity(target_pointer, target_unique_id)?)
        } else {
            None
        };
        let needs_cell = matches!(
            kind,
            NexGenMissionKind::MoveToCell
                | NexGenMissionKind::AttackMove
                | NexGenMissionKind::ControlledMove
                | NexGenMissionKind::PressureAdvance
                | NexGenMissionKind::RadiationAttack
        );
        let cell = if needs_cell {
            Some((
                nexgen_world_coord_to_cell(world_x)?,
                nexgen_world_coord_to_cell(world_y)?,
            ))
        } else {
            None
        };
        Some(Self {
            actor_id,
            kind,
            target_id,
            cell,
        })
    }
}

/// Errors while building the identity table for one NexGen observation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NexGenIdentityMapError {
    ZeroPointer,
    ZeroObjectUniqueId,
    ZeroStableEntityId,
    DuplicatePointer,
    DuplicateObjectUniqueId,
    DuplicateStableEntityId,
    DuplicateHousePointer,
    DuplicateHouseArrayIndex,
    DuplicateStableHouseId,
    DuplicateTypePointer,
    DuplicateTypeArrayIndex,
    DuplicateStableTypeId,
}

/// Per-observation translation from NexGen's process-local identities to
/// SteelSandbox stable IDs. Rebuild this table from each fresh observation;
/// never retain raw pointers across ticks, saves, replays, or match changes.
#[derive(Default)]
pub struct NexGenIdentityMap {
    entity_by_pointer: HashMap<u32, (u32, u64)>,
    entity_pointer_by_uid: HashMap<u32, u32>,
    stable_entity_ids: HashSet<u64>,
    house_by_pointer: HashMap<u32, (i32, InternedId)>,
    house_pointer_by_index: HashMap<i32, u32>,
    stable_house_ids: HashSet<InternedId>,
    type_by_pointer: HashMap<u32, (u32, InternedId)>,
    type_pointer_by_index: HashMap<u32, u32>,
    stable_type_ids: HashSet<InternedId>,
}

impl NexGenIdentityMap {
    /// Both upstream object pointer and unique ID must match this snapshot.
    pub fn register_entity(
        &mut self,
        upstream_pointer: u32,
        upstream_unique_id: u32,
        stable_entity_id: u64,
    ) -> Result<(), NexGenIdentityMapError> {
        if upstream_pointer == 0 {
            return Err(NexGenIdentityMapError::ZeroPointer);
        }
        if upstream_unique_id == 0 {
            return Err(NexGenIdentityMapError::ZeroObjectUniqueId);
        }
        if stable_entity_id == 0 {
            return Err(NexGenIdentityMapError::ZeroStableEntityId);
        }
        if self.entity_by_pointer.contains_key(&upstream_pointer) {
            return Err(NexGenIdentityMapError::DuplicatePointer);
        }
        if self.entity_pointer_by_uid.contains_key(&upstream_unique_id) {
            return Err(NexGenIdentityMapError::DuplicateObjectUniqueId);
        }
        if !self.stable_entity_ids.insert(stable_entity_id) {
            return Err(NexGenIdentityMapError::DuplicateStableEntityId);
        }
        self.entity_by_pointer
            .insert(upstream_pointer, (upstream_unique_id, stable_entity_id));
        self.entity_pointer_by_uid
            .insert(upstream_unique_id, upstream_pointer);
        Ok(())
    }

    pub fn resolve_entity(&self, upstream_pointer: u32, upstream_unique_id: u32) -> Option<u64> {
        let (registered_uid, stable_id) = self.entity_by_pointer.get(&upstream_pointer)?;
        (upstream_unique_id == *registered_uid
            && self.entity_pointer_by_uid.get(&upstream_unique_id) == Some(&upstream_pointer))
        .then_some(*stable_id)
    }

    /// Resolve an entity by its current-observation unique ID when the
    /// native subprotocol itself carries no pointer (Chronosphere cleanup).
    pub fn resolve_entity_unique_id(&self, upstream_unique_id: u32) -> Option<u64> {
        let pointer = *self.entity_pointer_by_uid.get(&upstream_unique_id)?;
        self.resolve_entity(pointer, upstream_unique_id)
    }

    /// Both upstream house pointer and array index must match this snapshot.
    pub fn register_house(
        &mut self,
        upstream_pointer: u32,
        upstream_array_index: i32,
        stable_house_id: InternedId,
    ) -> Result<(), NexGenIdentityMapError> {
        if upstream_pointer == 0 {
            return Err(NexGenIdentityMapError::ZeroPointer);
        }
        if self.house_by_pointer.contains_key(&upstream_pointer) {
            return Err(NexGenIdentityMapError::DuplicateHousePointer);
        }
        if self
            .house_pointer_by_index
            .contains_key(&upstream_array_index)
        {
            return Err(NexGenIdentityMapError::DuplicateHouseArrayIndex);
        }
        if !self.stable_house_ids.insert(stable_house_id) {
            return Err(NexGenIdentityMapError::DuplicateStableHouseId);
        }
        self.house_by_pointer
            .insert(upstream_pointer, (upstream_array_index, stable_house_id));
        self.house_pointer_by_index
            .insert(upstream_array_index, upstream_pointer);
        Ok(())
    }

    pub fn resolve_house(
        &self,
        upstream_pointer: u32,
        upstream_array_index: i32,
    ) -> Option<InternedId> {
        let (registered_index, stable_id) = self.house_by_pointer.get(&upstream_pointer)?;
        (upstream_array_index == *registered_index
            && self.house_pointer_by_index.get(&upstream_array_index) == Some(&upstream_pointer))
        .then_some(*stable_id)
    }

    /// Both upstream type pointer and array index must match this snapshot.
    pub fn register_type(
        &mut self,
        upstream_pointer: u32,
        upstream_array_index: u32,
        stable_type_id: InternedId,
    ) -> Result<(), NexGenIdentityMapError> {
        if upstream_pointer == 0 {
            return Err(NexGenIdentityMapError::ZeroPointer);
        }
        if self.type_by_pointer.contains_key(&upstream_pointer) {
            return Err(NexGenIdentityMapError::DuplicateTypePointer);
        }
        if self
            .type_pointer_by_index
            .contains_key(&upstream_array_index)
        {
            return Err(NexGenIdentityMapError::DuplicateTypeArrayIndex);
        }
        if !self.stable_type_ids.insert(stable_type_id) {
            return Err(NexGenIdentityMapError::DuplicateStableTypeId);
        }
        self.type_by_pointer
            .insert(upstream_pointer, (upstream_array_index, stable_type_id));
        self.type_pointer_by_index
            .insert(upstream_array_index, upstream_pointer);
        Ok(())
    }

    /// Resolve a type pointer against this observation's identity table.
    /// Use the pointer+index form whenever the payload carries both fields.
    pub fn resolve_type_pointer(&self, upstream_pointer: u32) -> Option<InternedId> {
        self.type_by_pointer
            .get(&upstream_pointer)
            .map(|(_, stable_id)| *stable_id)
    }

    pub fn resolve_type(
        &self,
        upstream_pointer: u32,
        upstream_array_index: u32,
    ) -> Option<InternedId> {
        let (registered_index, stable_id) = self.type_by_pointer.get(&upstream_pointer)?;
        (upstream_array_index == *registered_index
            && self.type_pointer_by_index.get(&upstream_array_index) == Some(&upstream_pointer))
        .then_some(*stable_id)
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
    fn native_opcode_decoder_rejects_unknown_values() {
        assert_eq!(NexGenOpcode::try_from(1), Ok(NexGenOpcode::Produce));
        assert_eq!(NexGenOpcode::try_from(6), Ok(NexGenOpcode::Repair));
        assert_eq!(NexGenOpcode::try_from(9), Ok(NexGenOpcode::Special));
        assert_eq!(NexGenOpcode::try_from(0), Err(0));
        assert_eq!(NexGenOpcode::try_from(10), Err(10));
    }

    #[test]
    fn repair_control_is_an_explicit_desired_state() {
        assert_eq!(
            NexGenRepairControl::try_from(-1),
            Ok(NexGenRepairControl::Toggle)
        );
        assert_eq!(
            NexGenRepairControl::try_from(0),
            Ok(NexGenRepairControl::Disable)
        );
        assert_eq!(
            NexGenRepairControl::try_from(1),
            Ok(NexGenRepairControl::Enable)
        );
        assert_eq!(NexGenRepairControl::try_from(2), Err(2));
    }

    #[test]
    fn fixed_point_world_coordinates_are_checked_before_cell_conversion() {
        assert_eq!(nexgen_world_coord_to_cell(0), Some(0));
        assert_eq!(nexgen_world_coord_to_cell(255), Some(0));
        assert_eq!(nexgen_world_coord_to_cell(256), Some(1));
        assert_eq!(nexgen_world_coord_to_cell(65_535 * 256), Some(u16::MAX));
        assert_eq!(nexgen_world_coord_to_cell(-1), None);
        assert_eq!(nexgen_world_coord_to_cell(65_536 * 256), None);
    }

    #[test]
    fn sale_guard_decoder_preserves_all_verified_sale_variants() {
        assert_eq!(NexGenSaleGuard::try_from(0), Ok(NexGenSaleGuard::Ordinary));
        assert_eq!(
            NexGenSaleGuard::try_from(1),
            Ok(NexGenSaleGuard::RedundantPair)
        );
        assert_eq!(
            NexGenSaleGuard::try_from(2),
            Ok(NexGenSaleGuard::IdleBuilding)
        );
        assert_eq!(NexGenSaleGuard::try_from(3), Err(3));
    }

    #[test]
    fn mission_decoder_distinguishes_engine_orders_from_control_markers() {
        assert_eq!(
            NexGenMissionKind::try_from(1),
            Ok(NexGenMissionKind::AttackTarget)
        );
        assert_eq!(
            NexGenMissionKind::try_from(0x77),
            Ok(NexGenMissionKind::ControlledMove)
        );
        assert_eq!(
            NexGenMissionKind::try_from(0x7d),
            Ok(NexGenMissionKind::RadiationAttack)
        );
        assert_eq!(
            NexGenMissionKind::try_from(0x7e),
            Ok(NexGenMissionKind::InternalReceipt)
        );
        assert_eq!(
            NexGenMissionKind::try_from(0x7f),
            Ok(NexGenMissionKind::OreEscapeEnd)
        );
        assert!(NexGenMissionKind::Hold.is_engine_order());
        assert!(!NexGenMissionKind::InternalReceipt.is_engine_order());
        assert!(!NexGenMissionKind::OreEscapeEnd.is_engine_order());
        assert_eq!(NexGenMissionKind::try_from(0x7c), Err(0x7c));
    }

    #[test]
    fn production_payload_requires_matching_type_pointer_and_array_index() {
        let mut identities = NexGenIdentityMap::default();
        let type_id = InternedId::from_index(19);
        identities.register_type(0x4000, 11, type_id).unwrap();

        assert_eq!(
            NexGenProductionPayload::resolve(
                NexGenTypeRef {
                    pointer: 0x4000,
                    array_index: 11
                },
                3,
                true,
                &identities,
            ),
            Some(NexGenProductionPayload {
                type_id,
                heap_type_index: 11,
                kind: 3,
                naval: true,
            })
        );
        assert_eq!(
            NexGenProductionPayload::resolve(
                NexGenTypeRef {
                    pointer: 0x4000,
                    array_index: 12
                },
                3,
                true,
                &identities,
            ),
            None
        );
    }

    #[test]
    fn placement_and_delivery_resolve_exact_type_identity() {
        let mut identities = NexGenIdentityMap::default();
        let type_id = InternedId::from_index(23);
        identities.register_type(0x5000, 7, type_id).unwrap();

        assert_eq!(
            NexGenPlacementPayload::resolve(0x5000, 512, 768, &identities),
            Some(NexGenPlacementPayload {
                type_id,
                cell_x: 2,
                cell_y: 3
            })
        );
        assert_eq!(
            NexGenPlacementPayload::resolve(0x5000, -1, 768, &identities),
            None
        );
        assert_eq!(
            NexGenPlacementPayload::resolve(0x6000, 512, 768, &identities),
            None
        );
        assert_eq!(
            NexGenDeliveryPayload::resolve(0x5000, &identities),
            Some(NexGenDeliveryPayload { type_id })
        );
        assert_eq!(NexGenDeliveryPayload::resolve(0x6000, &identities), None);
    }

    #[test]
    fn deploy_payload_requires_exact_entity_identity_and_known_kind() {
        let mut identities = NexGenIdentityMap::default();
        identities.register_entity(0x7000, 91, 9001).unwrap();

        assert_eq!(
            NexGenDeployPayload::resolve(0x7000, 91, 0, &identities),
            Some(NexGenDeployPayload {
                entity_id: 9001,
                kind: NexGenDeployKind::VehicleOrMcv,
            })
        );
        assert_eq!(
            NexGenDeployPayload::resolve(0x7000, 92, 1, &identities),
            None
        );
        assert_eq!(
            NexGenDeployPayload::resolve(0x7000, 91, 3, &identities),
            None
        );
    }

    #[test]
    fn cancel_payload_requires_matching_factory_house_and_product() {
        let mut identities = NexGenIdentityMap::default();
        let house_id = InternedId::from_index(2);
        let product_type_id = InternedId::from_index(8);
        identities.register_house(0x8000, 2, house_id).unwrap();
        identities.register_entity(0x9000, 44, 9044).unwrap();
        identities
            .register_type(0xa000, 17, product_type_id)
            .unwrap();

        assert_eq!(
            NexGenCancelPayload::resolve(
                0x8000,
                2,
                0x9000,
                44,
                NexGenTypeRef {
                    pointer: 0xa000,
                    array_index: 17
                },
                &identities,
            ),
            Some(NexGenCancelPayload {
                house_id,
                factory_id: 9044,
                production_unique_id: 44,
                product_type_id,
            })
        );
        assert_eq!(
            NexGenCancelPayload::resolve(
                0x8000,
                3,
                0x9000,
                44,
                NexGenTypeRef {
                    pointer: 0xa000,
                    array_index: 17
                },
                &identities,
            ),
            None
        );
        assert_eq!(
            NexGenCancelPayload::resolve(
                0x8000,
                2,
                0x9000,
                44,
                NexGenTypeRef {
                    pointer: 0xa000,
                    array_index: 18
                },
                &identities,
            ),
            None
        );
    }

    #[test]
    fn special_payload_decodes_iron_utility_and_chronosphere_orders() {
        let identities = NexGenIdentityMap::default();

        assert_eq!(
            NexGenSpecialPayload::resolve(0, 0, 0, 0, 0, 0, 0, &identities),
            Some(NexGenSpecialPayload::IronTask {
                stage: 0,
                goal: None,
            })
        );
        assert_eq!(
            NexGenSpecialPayload::resolve(0, 2, 0, 0, 512, 768, 0, &identities),
            Some(NexGenSpecialPayload::IronTask {
                stage: 2,
                goal: Some((2, 3)),
            })
        );
        assert!(NexGenSpecialPayload::resolve(0, 3, 0, 0, 512, 768, 0, &identities).is_none());

        assert_eq!(
            NexGenSpecialPayload::resolve(1, 6, 0, 0, 512, 768, 0, &identities),
            Some(NexGenSpecialPayload::TargetedSuperweapon {
                super_index: 6,
                target_cell: (2, 3),
            })
        );
        assert!(NexGenSpecialPayload::resolve(1, 6, 0, 0, -1, 768, 0, &identities).is_none());
        assert!(NexGenSpecialPayload::resolve(1, 6, 0, 0, 512, 768, 1, &identities).is_none());

        assert_eq!(
            NexGenSpecialPayload::resolve(2, 7, 0, 0, 512, 768, 3 | (4 << 16), &identities,),
            Some(NexGenSpecialPayload::ChronosphereShift {
                super_index: 7,
                source_cell: (2, 3),
                destination_cell: (3, 4),
            })
        );
        assert!(NexGenSpecialPayload::resolve(2, 7, 0, 0, 512, 768, -1, &identities).is_none());
    }

    #[test]
    fn chrono_carrier_payloads_require_live_stable_identity_pairs() {
        let mut identities = NexGenIdentityMap::default();
        identities.register_entity(0x1000, 11, 101).unwrap();
        identities.register_entity(0x2000, 22, 202).unwrap();

        assert_eq!(
            NexGenSpecialPayload::resolve(
                3,
                11,
                0x1000,
                0x2000,
                120,
                3 | (4 << 16),
                22,
                &identities,
            ),
            Some(NexGenSpecialPayload::RegisterChronoCarrier {
                carrier_id: 101,
                passenger_id: 202,
                request_frame: 120,
                destination_cell: (3, 4),
            })
        );
        assert_eq!(
            NexGenSpecialPayload::resolve(
                4,
                11,
                0x1000,
                0x2000,
                120,
                3 | (4 << 16),
                22,
                &identities,
            ),
            Some(NexGenSpecialPayload::EndChronoCarrier {
                carrier_id: 101,
                passenger_id: 202,
                request_frame: 120,
                destination_cell: (3, 4),
            })
        );
        assert!(
            NexGenSpecialPayload::resolve(3, 11, 0x1000, 0, 120, 3 | (4 << 16), 22, &identities)
                .is_none()
        );
        assert!(
            NexGenSpecialPayload::resolve(
                3,
                12,
                0x1000,
                0x2000,
                120,
                3 | (4 << 16),
                22,
                &identities
            )
            .is_none()
        );
        assert!(
            NexGenSpecialPayload::resolve(
                4,
                11,
                0x1000,
                0,
                120,
                3 | (4 << 16),
                22,
                &identities
            )
            .is_none()
        );
        assert!(
            NexGenSpecialPayload::resolve(
                4,
                12,
                0x1000,
                0x2000,
                120,
                3 | (4 << 16),
                22,
                &identities
            )
            .is_none()
        );
    }

    #[test]
    fn controlled_move_extension_preserves_marker_and_auxiliary_identity() {
        let mut identities = NexGenIdentityMap::default();
        identities.register_entity(0x1000, 11, 101).unwrap();
        identities.register_entity(0x3000, 33, 303).unwrap();

        let yard_exit = NexGenExtendedMissionPayload::resolve(
            0x1000,
            11,
            0x77,
            0,
            33,
            512,
            768,
            0x4558_4954,
            &identities,
        )
        .unwrap();
        assert_eq!(yard_exit.actor_id, 101);
        assert_eq!(
            yard_exit.actor_constraint,
            NexGenActorConstraint::ControlledCombatUnit
        );
        assert_eq!(yard_exit.cell, Some((2, 3)));
        assert_eq!(yard_exit.marker, Some(NexGenControlledMoveMarker::YardExit));
        assert_eq!(yard_exit.auxiliary_value, 33);

        let ore_escape = NexGenExtendedMissionPayload::resolve(
            0x1000,
            11,
            0x77,
            0,
            0x4000_0021,
            512,
            768,
            0,
            &identities,
        )
        .unwrap();
        assert_eq!(
            ore_escape.marker,
            Some(NexGenControlledMoveMarker::Ordinary)
        );
        assert_eq!(ore_escape.auxiliary_value, 0x4000_0021);

        let protected_hold = NexGenExtendedMissionPayload::resolve(
            0x1000,
            11,
            0x77,
            0,
            0,
            512,
            768,
            0x484F_4C44,
            &identities,
        )
        .unwrap();
        assert_eq!(
            protected_hold.marker,
            Some(NexGenControlledMoveMarker::ProtectedHold)
        );

        assert!(
            NexGenExtendedMissionPayload::resolve(
                0x1000,
                11,
                0x77,
                0,
                0,
                512,
                768,
                0x4558_4954,
                &identities
            )
            .is_none()
        );
    }

    #[test]
    fn every_controlled_combat_opcode_requires_a_matching_target_identity() {
        let mut identities = NexGenIdentityMap::default();
        identities.register_entity(0x1000, 11, 101).unwrap();
        identities.register_entity(0x2000, 22, 202).unwrap();

        for opcode in [0x74, 0x75, 0x76, 0x78] {
            let valid = NexGenExtendedMissionPayload::resolve(
                0x1000,
                11,
                opcode,
                0x2000,
                22,
                0,
                0,
                0,
                &identities,
            )
            .unwrap();
            assert_eq!(valid.target_id, Some(202));
            assert!(
                NexGenExtendedMissionPayload::resolve(
                    0x1000,
                    11,
                    opcode,
                    0,
                    0,
                    0,
                    0,
                    0,
                    &identities
                )
                .is_none()
            );
            assert!(
                NexGenExtendedMissionPayload::resolve(
                    0x1000,
                    11,
                    opcode,
                    0x2000,
                    23,
                    0,
                    0,
                    0,
                    &identities
                )
                .is_none()
            );
        }
    }

    #[test]
    fn controlled_attack_requires_a_matching_target_identity() {
        let mut identities = NexGenIdentityMap::default();
        identities.register_entity(0x1000, 11, 101).unwrap();
        identities.register_entity(0x2000, 22, 202).unwrap();

        let attack = NexGenExtendedMissionPayload::resolve(
            0x1000,
            11,
            0x78,
            0x2000,
            22,
            0,
            0,
            0,
            &identities,
        )
        .unwrap();
        assert_eq!(attack.actor_id, 101);
        assert_eq!(attack.target_id, Some(202));
        assert_eq!(
            attack.actor_constraint,
            NexGenActorConstraint::ControlledCombatUnit
        );

        assert!(
            NexGenExtendedMissionPayload::resolve(0x1000, 11, 0x78, 0, 0, 0, 0, 0, &identities)
                .is_none()
        );
        assert!(
            NexGenExtendedMissionPayload::resolve(
                0x1000,
                11,
                0x78,
                0x2000,
                23,
                0,
                0,
                0,
                &identities
            )
            .is_none()
        );
    }

    #[test]
    fn sentry_protocol_preserves_hold_fire_marker_and_target_identity() {
        let mut identities = NexGenIdentityMap::default();
        identities.register_entity(0x1000, 11, 101).unwrap();
        identities.register_entity(0x2000, 22, 202).unwrap();

        let pressure_hold = NexGenExtendedMissionPayload::resolve(
            0x1000,
            11,
            0x79,
            0,
            0x5146,
            512,
            768,
            0,
            &identities,
        )
        .unwrap();
        assert_eq!(pressure_hold.cell, Some((2, 3)));
        assert_eq!(
            pressure_hold.actor_constraint,
            NexGenActorConstraint::Infantry
        );
        assert_eq!(pressure_hold.sentry_hold_fire, Some(true));

        let pressure_auto =
            NexGenExtendedMissionPayload::resolve(0x1000, 11, 0x79, 0, 0, 512, 768, 0, &identities)
                .unwrap();
        assert_eq!(pressure_auto.sentry_hold_fire, Some(false));

        let sentry_hold = NexGenExtendedMissionPayload::resolve(
            0x1000,
            11,
            0x7a,
            0,
            0x5146,
            0,
            0,
            0,
            &identities,
        )
        .unwrap();
        assert_eq!(sentry_hold.target_id, None);
        assert_eq!(sentry_hold.sentry_hold_fire, Some(true));

        let sentry_auto =
            NexGenExtendedMissionPayload::resolve(0x1000, 11, 0x7a, 0, 0, 0, 0, 0, &identities)
                .unwrap();
        assert_eq!(sentry_auto.sentry_hold_fire, Some(false));

        let sentry_target = NexGenExtendedMissionPayload::resolve(
            0x1000,
            11,
            0x7a,
            0x2000,
            22,
            0,
            0,
            0,
            &identities,
        )
        .unwrap();
        assert_eq!(sentry_target.target_id, Some(202));
        assert_eq!(sentry_target.sentry_hold_fire, Some(false));

        assert!(
            NexGenExtendedMissionPayload::resolve(0x1000, 11, 0x7a, 0, 123, 0, 0, 0, &identities)
                .is_none()
        );
        assert!(
            NexGenExtendedMissionPayload::resolve(
                0x1000,
                11,
                0x7a,
                0x2000,
                0x5146,
                0,
                0,
                0,
                &identities
            )
            .is_none()
        );

        let radiation = NexGenExtendedMissionPayload::resolve(
            0x1000,
            11,
            0x7d,
            0,
            0,
            1024,
            1280,
            0,
            &identities,
        )
        .unwrap();
        assert_eq!(
            radiation.actor_constraint,
            NexGenActorConstraint::DeployerInfantry
        );
        assert_eq!(radiation.cell, Some((4, 5)));
    }

    #[test]
    fn controlled_combat_mission_family_is_classified_as_special_protocol() {
        for (opcode, expected) in [
            (0x74, NexGenMissionKind::OverloadAttack),
            (0x75, NexGenMissionKind::ParasiteAttack),
            (0x76, NexGenMissionKind::StationaryAttack),
            (0x77, NexGenMissionKind::ControlledMove),
            (0x78, NexGenMissionKind::ControlledAttack),
        ] {
            let kind = NexGenMissionKind::try_from(opcode).unwrap();
            assert_eq!(kind, expected);
            assert!(!kind.is_engine_order());
            assert!(kind.uses_special_protocol());
        }
    }

    #[test]
    fn specialized_and_extended_missions_are_not_generic_engine_orders() {
        for kind in [
            NexGenMissionKind::ControlledAttack,
            NexGenMissionKind::PressureAdvance,
            NexGenMissionKind::Sentry,
            NexGenMissionKind::RadiationAttack,
        ] {
            assert!(kind.uses_special_protocol());
            assert!(!kind.is_engine_order());
        }

        assert!(NexGenMissionKind::ControlledMove.requires_extended_metadata());
        assert!(!NexGenMissionKind::ControlledMove.is_engine_order());

        for kind in [
            NexGenMissionKind::InternalReceipt,
            NexGenMissionKind::OreEscapeEnd,
        ] {
            assert!(!kind.is_engine_order());
            assert!(!kind.uses_special_protocol());
            assert!(!kind.requires_extended_metadata());
        }

        assert!(NexGenMissionKind::AttackTarget.is_engine_order());
        assert!(!NexGenMissionKind::StationaryAttack.is_engine_order());
    }

    #[test]
    fn mission_payload_resolves_actor_target_and_cell_by_kind() {
        let mut identities = NexGenIdentityMap::default();
        identities.register_entity(0x1100, 11, 101).unwrap();
        identities.register_entity(0x2200, 22, 202).unwrap();

        assert_eq!(
            NexGenMissionPayload::resolve(0x1100, 11, 1, 0x2200, 22, 0, 0, &identities,),
            Some(NexGenMissionPayload {
                actor_id: 101,
                kind: NexGenMissionKind::AttackTarget,
                target_id: Some(202),
                cell: None,
            })
        );
        assert_eq!(
            NexGenMissionPayload::resolve(0x1100, 11, 2, 0, 0, 512, 768, &identities,),
            Some(NexGenMissionPayload {
                actor_id: 101,
                kind: NexGenMissionKind::MoveToCell,
                target_id: None,
                cell: Some((2, 3)),
            })
        );
        assert_eq!(
            NexGenMissionPayload::resolve(0x1100, 11, 1, 0x2200, 23, 0, 0, &identities,),
            None
        );
        assert_eq!(
            NexGenMissionPayload::resolve(0x1100, 11, 0x76, 0x2200, 22, 0, 0, &identities,),
            None
        );
        assert_eq!(
            NexGenMissionPayload::resolve(0x1100, 11, 0x76, 0x2200, 23, 0, 0, &identities),
            None
        );
        assert_eq!(
            NexGenMissionPayload::resolve(0x1100, 11, 0x76, 0, 0, 0, 0, &identities),
            None
        );
        assert_eq!(
            NexGenMissionPayload::resolve(0x1100, 11, 0x7f, 0, 0, 0, 0, &identities),
            None
        );
    }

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
        assert_eq!(
            map.register_entity(1, 1, 0),
            Err(NexGenIdentityMapError::ZeroStableEntityId)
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
