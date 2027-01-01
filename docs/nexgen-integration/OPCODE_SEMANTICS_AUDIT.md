# NexGen Opcode Semantics Audit

This document records semantics verified against the upstream Rust planner and bridge source. It is an adapter contract aid, not a claim that NexGen opcodes are SteelSandbox engine commands.

## Core rule

`Order.op` identifies a NexGen bridge operation. It is not a native RA2/SteelSandbox command ID. Decode the full operation-specific tuple before constructing any host command. Preserve receipt identity separately. Never forward the raw opcode or pointer payload to the simulation command layer.

## Verified operations

| op | Verified meaning | Identity / payload observations | Adapter status |
|---:|---|---|---|
| 1 | Factory production request | `target` is an ObjectTypeClass pointer; `kind` is the type RTTI/category; `heap` is the type array index; `flag` carries the naval discriminator. `Order::factory` constructs this tuple. | Semantics known; must resolve type by pointer + array index + category/naval before native queue command. |
| 2 | Building placement request | `target` is the building type pointer; `x/y` are world coordinates in 1/256-cell units. Layout receipt tracking is keyed by target and offered position. | Semantics known; placement must revalidate type, owner and cell. |
| 3 | Deploy/posture request | `actor` is object pointer, `heap` is object UniqueId. `kind=0` is used for vehicle/MCV posture; infantry uses `kind=1` deployed and `kind=2` undeployed. | Semantics known; map to explicit desired state, never a blind toggle. |
| 4 | Factory product delivery | `target` is the product type pointer. The Brain tracks offered/accepted product identity separately and matches the receipt by type and frame. | Semantics known; do not interpret target as an object pointer. |
| 5 | Building sale | `kind=0`: ordinary sale request; `kind=1`: sale guarded by the redundant-building pair check; `kind=2`: sale guarded by the idle-building eligibility check. All identify the building by actor pointer + UniqueId in x. `kind=2` is still a sale, not a repair/idle toggle. | Semantics known; all variants map to a sale intent only after their subtype-specific eligibility rules are validated. |
| 6 | Building repair | Building pointer in `actor`; `kind`/RTTI field is repair control: `1` enable, `0` disable, `-1` toggle. The upstream native handler applies `SetRepairState` after validating that the building belongs to the house. | Protocol semantics known; Rust Brain order generation still needs to be traced before deciding whether the planner currently emits this operation. |
| 7 | Unit mission / tactical order | `actor` + `heap` identify unit pointer + UniqueId. Mission kind and optional target pointer/UniqueId or fixed-point coordinates define the action. | See mission-kind table below; each subtype needs its own validation. |
| 8 | Cancel a specific production item | Built from factory/type metadata, then `actor` is the produced object pointer and `x` is that product's UniqueId. Used by the rescue/spending recovery path. | Semantics known; only cancel the exact live product identity and matching house/session. |
| 9 | Special ability family | `kind=1` is a charge-backed superweapon utility; `kind=2` is Chronosphere teleport, with source in x/y and packed destination in z. Kinds 3/4 participate in a separate Chrono carrier protocol guarded by a capability bit. | Partial. Kinds 1/2 understood; 3/4 are protocol-specific and must not be treated as ordinary special attacks. |

## Native command mapping against SteelSandbox

The NexGen native handler confirms the command IDs are 1–9 (`NX_PRODUCE`, `NX_PLACE`, `NX_DEPLOY`, `NX_DELIVER`, `NX_SELL`, `NX_REPAIR`, `NX_MISSION`, `NX_CANCEL`, `NX_SPECIAL`). These are NexGen IPC operations, not `sim::Command` discriminants.

| NexGen operation | Closest existing SteelSandbox command | Gap / restriction |
|---|---|---|
| Produce (1) | `QueueProduction { type_id }` | Must preserve production category/naval classification and confirm the selected house can build it.
| Place (2) | `PlaceReadyBuilding { type_id, rx, ry }` | Only safe when the type is a completed building currently waiting for placement; convert fixed-point world coordinate to cell using verified floor semantics.
| Deploy (3) | `DeployMcv` / `ToggleInfantryDeploy` | Both are toggles in current command API. NexGen expresses desired posture (deploy vs undeploy); adapter needs current state and must emit only when a transition is needed. Construction-yard redeploy is a separate guarded sale/pack path and is not equivalent to `UndeployBuilding`.
| Deliver (4) | `PlaceProducedMobile { category }` | Existing command resolves current completed head by category; NexGen delivery tracks a type. Must verify the head factory/product still matches the requested type before emitting.
| Sell (5) | `SellBuilding { entity_id }` | Must retain subtype eligibility checks and prevent sale of last required vehicle factory / construction yard special handling.
| Repair (6) | `ToggleRepair { entity_id }` | Not equivalent to NexGen's idempotent control values 1/0/-1. A state-aware command or safe precheck is required; do not blindly toggle.
| Mission (7) | `MegaMission` / typed movement commands | Needs per-mission mapping, target-kind validation, and coordinate conversion; internal markers must never reach engine command dispatch.
| Cancel (8) | `CancelProductionByType { type_id, all: false }` | Not equivalent: NexGen cancels one exact in-production object instance identified by pointer + UniqueId + type + house. Existing command cancels by type. Reject until an exact-instance cancellation command exists.
| Special (9) | `LaunchSuperWeapon` (partial) | Only matching targeted superweapon intents may map. Chronosphere teleport, reconnaissance/paradrop and Iron-task readiness require separate semantics.

The closest-command column is a candidate mapping, not authorization to emit it. A mapping is valid only after the gap column is satisfied by an explicit adapter-side validation or a native command with equivalent semantics.

## op=7 mission kinds verified in dispatch

| kind | Meaning / construction |
|---:|---|
| 1 | Attack a validated target. |
| 2 | Move to a validated coordinate. |
| 7 | Fighter return, using target identity metadata. |
| 10 | Harvest. |
| 13 | Hold / idle. |
| 29 | Attack-move. |
| 0x74 | Controlled overload attack; specialized control protocol, target identity required. |
| 0x75 | Controlled parasite attack; specialized control protocol, target identity required. |
| 0x76 | Controlled stationary attack; specialized control protocol, target identity required. |
| 0x77 | Controlled coordinate move; specialized control protocol, may carry the guarded yard-exit extension. |
| 0x78 | Controlled attack; specialized control protocol, target identity required. |
| 0x79 | Pressure / advance mission; specialized infantry sentry controller with a required coordinate. |
| 0x7A | Sentry; may include an aimed target. |
| 0x7B | Focused building attack. |
| 0x7D | Radiation attack at a validated cycle coordinate. |
| 0x7E | Internal/receipt-special mission; not a normal engine order. |
| 0x7F | `ORE_ESCAPE_END`, a conditional handoff marker, explicitly not an engine mission. |

Kinds `0x74` through `0x78` are not ordinary MegaMission orders: `handle_mission` routes them through `nx_control_command`. Their exact subtype is encoded by the opcode itself (overload, parasite, stationary attack, move, attack); the host adapter must preserve that subtype and validate the actor class, target identity, ownership, weapon/range constraints and any friendly-order semantics before translation. In particular, `0x76` is also specialized, not a generic stationary attack.

For `kind=0x77`, `z=YARD_EXIT` is accepted only with a nonzero source-yard UniqueID in `is_naval`; the same flag word can carry an opaque ore-escape token on ordinary controlled moves. A protected-position hold uses `z=0x484F4C44` and resolves to the actor's current cell. These are guarded extensions, not general-purpose move flags. Kinds `0x79` and `0x7A` route through the infantry sentry controller; `0x79` requires a coordinate, while `0x7A` may be targetless. With no target pointer, `is_naval=0x5146` encodes hold-fire; with a target pointer, `is_naval` is the target UniqueID. The `ORE_ESCAPE_END` marker likewise must be consumed as adapter/runtime control flow and never emitted as a game mission.

## Evidence locations in upstream source

- `bot/rust/src/bridge.rs`: `Order`, `Order::factory`, `Order::posture`, `Order::unit`, payload layout, yard-exit and escape constants.
- `bot/rust/src/brain/dispatch.rs`: tactical mission construction and per-kind order emission.
- `bot/rust/src/brain/production.rs`: production requests resolved through `order.target` as a type pointer.
- `bot/rust/src/brain/expansion.rs`: MCV deploy operation and deploy receipt tracking.
- `bot/rust/src/brain/layout.rs`: placement request and receipt tracking.
- `bot/rust/src/brain/delivery.rs`: product delivery tracking by type pointer.
- `bot/rust/src/brain/strategy.rs`: cancellation of a specific product by pointer + UniqueId.
- `bot/rust/src/brain/defenses.rs`: `op=5, kind=2` defense utility request.
- `bot/rust/src/brain/chrono.rs` and `bot/rust/src/special.rs`: Chronosphere and superweapon operations.

## Safety requirements for the SteelSandbox adapter

1. Rebuild pointer-to-stable-ID maps from each observation; never persist upstream pointers.
2. Resolve entity, house and type identities exactly, including all secondary keys.
3. Validate ownership, liveness, object category, target category, and current command legality immediately before emitting a native command.
4. Convert fixed-point coordinates explicitly; do not confuse world coordinates with cell coordinates.
5. Translate desired posture into an explicit state command.
6. Treat opcodes with incomplete semantics as unsupported and reject them safely.
7. Keep NexGen receipt bookkeeping separate from native command acceptance; a locally queued command is not proof that the engine applied it.
