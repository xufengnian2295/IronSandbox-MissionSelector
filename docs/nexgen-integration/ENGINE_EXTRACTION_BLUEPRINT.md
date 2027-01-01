# NexGen engine extraction blueprint

Status: source-level design, not an implemented engine. This document supersedes any assumption that moving only `brain.rs` into a library is sufficient.

## 1. Upstream call graph observed

The current upstream package is one binary package (`nexgen-rust`) whose `main.rs` declares:

- `brain`
- `bridge`
- `config`
- `live`
- `nav`
- `special`
- `archive`, `panel`, `funds_store`
- generated `wire::{ra2yr, commands}` protobuf modules from `build.rs`

The decision core is not one source file. `brain.rs` declares a large module tree: battle/forecast, armor, draws, economy, difficulty, defenses, counters, formula, mining, production/fighters, cash, ground, topology, land, task_draw, task_book, point_order, power, geometry, road, sites, travel, fields, opening, clearance, missions, placement, chain, sea, specs, fronts, directions, profiles, reload, fire, delivery, teams, strategy, situation, cannons, tactics, and units, among others. The `brain/` directory also contains extensive test fixtures and scenario data.

The current package's dependencies include protobuf generation/runtime, workbook parsing, rayon, WebSocket transport, dynamic library loading, hashing/compression, and Windows APIs. A library target must not accidentally pull all runtime-only dependencies into the simulation-facing target.

## 2. Actual decision and execution API

The upstream core currently exposes these relevant types:

- `World`: match/map/rules-scoped catalog, object type resolution, diplomacy, map geometry, route/navigation, terrain, battle evaluation and caches.
- `Snap<'a>`: a borrowed frame snapshot over `World`, `GameState`, ore, intel and tactical markers. It builds object indexes, occupied/blocked cells, transport crews and other derived observation state.
- `Brain`: persistent per-house strategic/tactical memory.
- `Plan`: one house's proposed orders plus private intermediate tactical/building state.

Per-house API:

- `Brain::for_match(id, ptr, session)`
- `Brain::plan(&mut self, snap, combat_snap, registered) -> Plan`
- `Brain::sent(order, frame)`
- `Brain::ack(frame, receipt, world)`

Joint API:

- `Brain::plan_teams(&mut brains, combat_snap, &mut plans)`
- `Brain::finish_tactics(...)`
- `Brain::maneuvers(...)`

The joint functions are not optional decoration: `plan_teams` elects team leaders and shares air goals, expansion escort jobs, reservations, exits and route legs. `finish_tactics` performs priority-yield coordination around tactical maneuvers. A per-house-only port would materially change NexGen behavior.

The live loop then continues with per-house reaction, placement/building orders, expansion execution, command publication, and receipt feedback. The engine-facing implementation must expose those stages behind host traits rather than importing the upstream transport objects.

## 3. Native runtime dependencies confirmed

Three separate dynamic-kernel dependencies have been identified:

1. `nav.rs::Nav::new` loads `path_kernel.dll` and `terrain_kernel.dll`.
2. `brain/battle.rs::Battle::open` loads `combat_kernel.dll`.
3. `live.rs` owns the WebSocket connection, shared-memory ring, native queries, polling and wall-clock loop.

There are also filesystem-bound policy/catalog components:

- `Config::base(game)` reads the upstream game directory.
- `reload::Listener::open(game, ...)` manages workbook/policy loading and hot reload.
- `World::new(game, state, map)` constructs the above components and calls `refresh_specs`.

Therefore, removing only `Link` and `Ring` does not make `World` reusable. The engine extraction must inject the host's navigation, battle evaluator, rules/catalog source, and policy provider. No DLL loading, game-directory assumptions, WebSocket, shared memory, or wall-clock scheduling may occur inside the simulation-facing engine.

## 4. Recommended crate split

Do not add a library target by merely copying the current `main.rs` module declarations into `lib.rs`. That would compile the same modules twice for the binary and library and would still expose transport/runtime coupling.

Use a workspace split with explicit ownership:

### `nexgen-domain` (portable decision model)

Owns:
- stable, engine-neutral IDs and coordinates;
- observation DTOs or traits;
- typed intents/plans and receipt types;
- policy parsing/evaluation that does not require game process access;
- the persistent per-house state DTO and schema version.

Must not depend on:
- WebSocket, shared memory, Windows APIs, dynamic library loading;
- upstream pointer identities;
- game executable paths or wall-clock time.

### `nexgen-engine` (decision algorithms)

Owns:
- Brain and its strategic/tactical modules;
- match-scoped world caches;
- coordinated multi-house planning;
- policy selection by NexGen tier;
- explicit serialization conversion for persistent state.

Depends on `nexgen-domain` plus pure Rust dependencies. Host services are injected as traits: navigation, battle scoring, terrain/placement queries, and policy/catalog access.

### `nexgen-runtime` (upstream executable adapter)

Retains:
- `main.rs`, `live.rs`, WebSocket Link, shared-memory Ring;
- native DLL loading and the existing upstream protocol;
- upstream protobuf conversion;
- original CLI, logging, and process scheduling.

It implements the engine traits using the existing native runtime. The original NexGen executable must continue to work after the extraction.

### SteelSandbox adapter (in IronSandbox)

Implements the same host traits from SteelSandbox's read-only simulation state, deterministic pathfinding/terrain and combat model. Converts typed NexGen intents to SteelSandbox `CommandEnvelope` values only after stable-ID validation.

This split is preferable to a fork-only one-off copy because the upstream executable remains a working reference implementation and the decision core is testable without a running RA2 process.

## 5. Important type boundary: the current bridge is not engine-neutral

The current `bridge.rs` mixes two different concerns:

- Domain-like game records: `GameState`, `House`, `Object`, `Factory`, `ObjectTypeClass`, `Order`, `Receipt`, map/terrain/tactical query data.
- Runtime transport: `Link`, `Ring`, WebSocket, shared memory, Windows APIs, native command encoding and polling.

These must be separated before the engine crate can be portable. Do not simply re-export `bridge::Order`: it carries raw upstream operation numbers, house array indices, object addresses and type pointers. SteelSandbox must receive typed intents whose references have already been translated to stable host IDs.

The same applies to `Snap`: it currently borrows upstream `GameState` and stores upstream `Object` references. A host-neutral observation interface is required; direct conversion to a giant copied DTO is possible but likely expensive, so start with a read-only trait/view and materialize only the derived indexes the algorithms need.

## 6. Extraction milestones and acceptance gates

### E1 — Split transport from records
- Move pure bridge records and protocol enums into a domain-facing module.
- Keep `Link`, `Ring`, shared-memory and WebSocket code in runtime.
- Acceptance: upstream executable builds and its existing bridge/protocol tests pass.

### E2 — Inject host services
- Introduce navigation, terrain/placement, battle scoring, policy/catalog and time/seed interfaces.
- Remove `Nav::new(game)` and `Battle::open(game)` from engine construction.
- Acceptance: engine tests can instantiate a small synthetic world without DLLs or game files.

### E3 — Expose coordinated tick
- Public API accepts all selected houses in deterministic order.
- Runs per-house plans, `plan_teams`, and tactical finishing through injected host services.
- Emits typed intents and stable identities; it does not execute commands.
- Acceptance: identical input/state produces identical ordered output across repeated runs.

### E4 — Versioned Brain state
- Define explicit `NexGenHouseState` with schema version.
- Convert every persistent Brain subsystem explicitly; remap upstream identity keys to stable host IDs.
- Sort maps/sets before serialization and hashing.
- Acceptance: state round-trip, old-version migration, stable hash, and deterministic continuation tests.

### E5 — SteelSandbox shadow adapter
- Build observations from SteelSandbox and run coordinated NexGen decisions without applying them.
- Log unmappable entity/type references and unsupported intent kinds.
- Acceptance: no panic, no nondeterministic output, no command side effects; all planned references resolve.

### E6 — Command and receipt adapter
- Translate typed intents to native SteelSandbox commands.
- Feed accepted/rejected results back to the matching Brain.
- Enable first for the already-selected skirmish houses and explicitly tagged helper houses only.
- Acceptance: existing map-authored campaign AI is untouched; each helper house has independent state; save/load and replay remain deterministic.

## 7. Immediate implementation order

The first code change should be E1's bridge split, not a new SteelSandbox driver. It has the cleanest boundary and can preserve upstream behavior. Then extract host-service traits and adapt the two DLL-backed kernels. The Brain state DTO should be introduced only after identity types are finalized; otherwise we would encode unstable pointer/index assumptions into the save format.
