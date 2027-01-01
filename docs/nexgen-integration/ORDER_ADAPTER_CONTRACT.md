# NexGen order adapter contract

This is a source-grounded adapter contract for the SteelSandbox port. It deliberately does not claim that the mappings are implemented. The upstream order is a native-protocol carrier, not a portable command.

## 1. Identity fields are not interchangeable

Upstream `bridge::Order` contains:

- `seat: i32`: upstream house array index.
- `actor: u32`: upstream object address/pointer.
- `heap: u32`: often a unique ID, but its meaning is opcode-specific.
- `target: u32`: often a type-class pointer or target object pointer, depending on opcode.
- `flag: u32`: overloaded metadata; for aimed unit orders it can carry target unique ID.
- `kind`, `x`, `y`, `z`: overloaded operation-specific fields.
- `drain`, `capture`: local upstream receipt metadata, not native payload.

SteelSandbox must resolve each reference through the current observation and an explicit identity table:

- upstream house array index + house pointer -> stable `InternedId`/House identity;
- upstream object pointer + unique ID -> stable SteelSandbox entity ID, after verifying current ownership and liveness;
- upstream type-class pointer/array index -> normalized registration ID -> SteelSandbox `InternedId`/rules type;
- upstream cell coordinates -> validated SteelSandbox playfield coordinate.

Never cast a pointer, array index or unique ID directly into a SteelSandbox ID. Pointer reuse is possible; where upstream carries both pointer and unique ID, validate both before mapping. A missing or ambiguous mapping must reject the intent, not guess.

## 2. Confirmed upstream operation families

The following operation families are directly evidenced by NexGen's `Brain::sent`, `Brain::ack`, and `live.rs` dispatch code. The `kind` and field semantics still need to be decoded per constructor before any conversion is enabled.

| Upstream `op` | Confirmed role in current source | SteelSandbox direction | Conversion status |
|---|---|---|---|
| `1` | Production start/queue; tracks `producing`, task submission, queue admission and production receipts. `kind` is the production category/type discriminator. | `QueueProduction` using a resolved registration/InternedId. | Plausible, but queue/category and factory semantics must be checked. |
| `2` | Completed-building placement; tracked by layout and requires fresh placement confirmation. | `PlaceReadyBuilding` or the correct mobile placement command. | Requires distinguishing building placement from mobile placement and validating the completed item. |
| `3` | Posture/deploy operation; receipt handling has explicit posture retry logic for nonzero `kind`. | `DeployMcv` or `ToggleInfantryDeploy`, only after resolving unit class and desired state. | Requires exact kind decoding; never implement as blind toggle. |
| `4` | Delivery/dispatch handshake; `Deliveries` tracks sent/receipt by target. | Likely a movement/unload/transport intent, depending on the producer. | Unresolved; inspect all constructors before mapping. |
| `5` | Sale/idle/defense utility family. Kinds 0, 1 and 2 have distinct receipt paths; layout sale, raid sale, pending sale and pending idle are tracked separately. | `SellBuilding`, `ToggleRepair` or another explicit building intent depending on subtype. | Must decode subtype; never map the whole family to Sell. |
| `7` | Unit mission/movement family; the dominant tactical order. Tracks last order, retries, opening, expansion, dispatch, exits, and multiple special mission subtypes. | `Move`, `MoveToObject`, `Attack`, `AttackMove`, `Guard`, `MegaMission`, `CaptureBuilding`, `PlantC4`, `UnloadPassengers`, etc. | Requires a complete mission/kind table and target UID validation. |
| `8` | Cancellation family; includes a fresh factory/session check before publication and cancellation receipt tracking. | `CancelProductionByType` (and potentially entity-specific cancellation if a distinct subtype exists). | Must decode target and all-vs-one semantics. |
| `9` | Special utility family. The live code has dedicated subtype handling and capability-gated special records; it is not safe to assume this means a generic superweapon launch. | Typed special/superweapon intents only after identifying each subtype. | Unresolved; do not emit commands from this family yet. |

This table is intentionally conservative. It records confirmed families, not a complete opcode specification.

## 3. SteelSandbox command targets already available

The target command model has typed commands for many common RTS actions, including:

- movement and targeting: `Move`, `MoveToObject`, `Stop`, `Attack`, `AttackMove`, `Guard`, `MegaMission`;
- deployment and transport: `DeployMcv`, `UndeployBuilding`, `ToggleInfantryDeploy`, `UnloadPassengers`;
- production: `QueueProduction`, `SuspendProduction`, `CycleProducerFocus`, `PlaceReadyBuilding`, `PlaceProducedMobile`, `CancelProductionByType`;
- structures and economy: `SellBuilding`, `ToggleRepair`, `SetRally`, `SetBuildingOnLine`;
- specialist actions: `CaptureBuilding`, `PlantC4`, `LaunchSuperWeapon`, `ForceAttackCell`, `ArchiveObject`.

The adapter must use `CommandEnvelope::new(owner, execute_tick, command)` and then the existing `Simulation::apply_house_order_groups` admission path. It must not write native `CommandRecord` bytes or bypass the engine's normal ownership, visibility, range, prerequisites, and legality checks.

## 4. Typed intermediate intent is mandatory

Do not make the SteelSandbox adapter accept upstream `Order` directly. Define a domain intent with explicit variants and stable IDs, for example:

- `Move { actor: EntityId, destination: Cell }`
- `Attack { actor: EntityId, target: EntityId }`
- `AttackMove { actor: EntityId, destination: Target }`
- `QueueProduction { house: HouseId, type: TypeId, category: ProductionCategory }`
- `PlaceBuilding { house: HouseId, type: TypeId, cell: Cell }`
- `SellBuilding { actor: EntityId }`
- `ToggleRepair { actor: EntityId }`
- `LaunchSuperWeapon { house: HouseId, weapon: TypeId, target: Cell }`

The actual variant set should grow from the audited upstream constructors, not be guessed from SteelSandbox's enum. Include an explicit unsupported result for any upstream order that has no faithful mapping.

Each intent should carry the source Brain/House identity separately from the target identity. The adapter validates that the source House is still the same live AI-controlled House and that every actor/target/type still resolves in the current simulation state.

## 5. Receipt semantics

NexGen's `Brain::sent(order, frame)` and `Brain::ack(frame, receipt, world)` are semantically important:

- `sent` is called only after the upstream command ring actually accepts publication.
- `ack` later processes accepted, rejected and retryable outcomes.
- Production queue state, pending sale state, building placement, deliveries, opening/expansion jobs and tactical retries depend on these callbacks.

SteelSandbox must therefore return a publication result for each intent and later feed a structured receipt back to the originating Brain. Do not call `sent` merely because an intent was generated. A rejected command must preserve enough information to distinguish a permanent legality failure from a transient/unavailable condition, matching the existing engine's admission outcomes.

A first shadow-mode milestone must not call `sent` or `ack` with fabricated success. It should record proposed intents separately until the real command and receipt adapter exists.

## 6. First implementation gate

Before enabling any order conversion:

1. Enumerate every upstream `Order` constructor used by production modules, excluding tests.
2. For each constructor, record the exact `op`, `kind`, `heap`, `flag`, `x/y/z`, `actor`, `target` meanings.
3. Add table-driven tests for identity resolution, pointer reuse, dead entities, wrong owner, stale target UID, unknown type, invalid cell and unsupported subtype.
4. Add one converter test per supported intent variant.
5. Keep unsupported variants visible in shadow diagnostics and never silently drop them.

Until this gate passes, NexGen may generate plans in shadow mode, but no upstream order may be executed in SteelSandbox.
