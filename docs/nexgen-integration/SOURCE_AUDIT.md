# NexGen integration: source audit

This audit records implementation facts confirmed in the current `feature/nexgen-ai-replacement` source tree. It is deliberately separate from the target architecture: findings below describe the existing code, not completed NexGen integration.

## 1. There is already a single commander driver seam

- `src/sim/commander_bridge.rs` defines `CommanderTickFn` as the function pointer installed on a `Simulation`.
- `src/headless_scenario/mod.rs::sim_drivers` currently installs `vera20k_sim_commander::driver()`.
- `Simulation::run_vera_commanders` dispatches that one driver during the simulation frame.
- `src/sim/vera_commander/mod.rs::run_vera_commanders` selects due houses, plans, and submits `CommandEnvelope` groups through `Simulation::apply_house_order_groups`.

**Consequence:** NexGen should be routed inside this existing commander ownership boundary. Do not add a second independent frame loop that can issue orders concurrently with VERA. The eventual driver can dispatch per house to either the existing VERA implementation or the NexGen implementation.

## 2. Do not confuse the existing `NextGen=` switch with the NexGen project

The current source already has `BrainTuning.next_gen`, parsed from `[VeraAIBrain] NextGen=` in `src/rules/vera_ai.rs`.

That flag is a tuning switch inside the existing VERA Commander. Its current consumers in `src/sim/vera_commander/mod.rs` enable selected VERA heuristics, including strategy assessment, initial scouting/finding behavior, and earlier adaptive tech decisions. It does not load or execute the external `BringMe-The-Horizon/NexGen` project.

- Built-in `vera_ai.ini` sets `Brain=1,0,0` and does not enable `NextGen=` by default.
- `vera_ai_adaptive.ini` enables `NextGen=yes` for the selectable Adaptive VERA profile.
- The existing `Brain=` list controls whether a VERA Commander state is seated at each difficulty. It is not a selector for the external NexGen implementation.

**Consequence:** Keep the external integration's identity and routing separate from `BrainTuning.next_gen`. Renaming or globally enabling this existing boolean would not perform the requested port and could silently change existing VERA behavior.

## 3. The helper-AI creation path is explicit and narrow

The live helper deployment path is `Simulation::trainer_deploy_helper_ai` in `src/sim/cheats.rs`.

Confirmed sequence:

1. It creates a new, independent `HouseState` with the selected helper faction/country.
2. It sets `HouseDifficulty::Hard`.
3. It chooses `AiProfile::Vera`.
4. It calls `house.play_ai_profile(profile, rules, array_index, frame)`.
5. It enables the house's AI deployment/autocreate latches, creates its base plan, deploys its MCV, and registers the new house in `debug_tools.helper_ai_houses`.

The built-in VERA profile's `Brain=1,0,0` means this Hard helper is currently eligible for the existing VERA Commander. The helper is not a pre-existing campaign enemy house.

**Consequence:** The helper path needs an explicit NexGen marker/state on the newly created house. Do not globally replace `AiProfile::Vera`, alter all campaign computer houses, or rewrite map-authored enemy houses. Preserve helper deployment, faction selection, base-plan setup, production latches, MCV deployment, and helper-specific support systems.

## 4. Existing command and team ownership behavior

- A house with `plays_commander()` is excluded from global fixed-AIMD team creation in `src/sim/team_script_vm/ai_team_creation.rs`.
- VERA's orders are emitted as house orders through `apply_house_order_groups`, not as raw native DLL opcodes.
- The simulation's existing command validation and effects pipeline should remain the only command execution path for NexGen.

**Consequence:** A NexGen-controlled house must participate in the same commander ownership rule so the legacy global AI team planner does not fight the imported brain. NexGen `Order` values must be translated into native `CommandEnvelope` groups; raw NexGen opcodes, object pointers, and type-array indices must never be passed through.

## 5. State is the main architectural blocker, not the frame hook

The existing VERA `CommanderState` is stored on `HouseState`, serialized with the world, and included in deterministic state hashing. The NexGen `Brain` is a much larger mutable object and is not currently a ready-made save-state type.

A viable port must decide which NexGen fields are authoritative strategic memory and preserve them per house across save/load and replay. Rebuilding derived indexes (map navigation, current object lookup, transient snapshots) is acceptable; silently resetting tasks, deliveries, enemy memory, production receipts, timers, or other behavior-affecting memory is not.

Do not store arbitrary serialized bytes and call the problem solved unless the snapshot format, versioning, deterministic hash representation, migration behavior, and restore tests are all defined.

## 6. Implementation order

1. Extract the external NexGen decision modules into a reusable library boundary while keeping its original executable/runtime bridge separate.
2. Define a deterministic, serializable per-house NexGen state representation and test round-trip/hash behavior.
3. Build a read-only adapter from the simulation to NexGen's input model; compare plans in shadow mode without issuing commands.
4. Implement typed order conversion and command-result receipts through the simulation's native command pipeline.
5. Route only explicitly selected skirmish computer houses and newly created helper houses to NexGen; leave campaign-authored enemies and all other profiles untouched.
6. Add focused tests for ownership, save/load, deterministic replay, command validation, and mixed VERA/NexGen matches before enabling live control.

## Scope guard

This audit does not claim that NexGen has been integrated, that any gameplay code has changed, or that the branch has compiled. The only code path identified for the helper requirement is the newly created helper house. Existing campaign enemies remain out of scope.


## 7. NexGen state separation confirmed from source

The upstream `bot/rust/src/brain.rs` currently declares `Brain` with `#[derive(Default)]` only. It is not a serde snapshot type. It mixes behavior-affecting state with derived/runtime data, including:

- Potentially persistent decision state: task and operation books, deliveries, production acknowledgements, enemy reading/memory, timers, opening/expansion progress, reaction/dispatch state, cash/power models, and deterministic building-draw state.
- Derived or rebuildable data: route samples/revisions, map-origin caches, active policy/workbook handles, per-frame admission/index caches, and pointers into the current game snapshot.

The same source defines `Snap<'a>` as a borrowed view over `World`, `GameState`, intel, ore, and object references. It is not a state object that can be retained across frames. `World` itself owns extensive map/specification/navigation caches and is built from game/config data.

**Required refactor:** split the upstream runtime into (a) a serializable, versioned per-house `BrainState`, (b) a per-match/per-map derived `World` cache that can be rebuilt, and (c) a per-think borrowed snapshot. The persistent state must be keyed to a stable house identity rather than only NexGen's native seat/pointer pair. Before the full conversion, inventory every `Brain` field and classify it as persistent, rebuildable, or transient; do not assume that all maps or timers can safely be reset.

The existing VERA `CommanderState` demonstrates the engine's required persistence contract: it derives `Serialize`, `Deserialize`, `Hash`, and equality, and is stored on `HouseState`. NexGen needs an equivalent deterministic contract, not merely an in-memory `HashMap<house, Brain>`.


## 8. Upstream crate boundary and runtime dependencies

The upstream `bot/rust` package is currently a binary package named `nexgen-rust`. Its `main.rs` declares the modules directly; there is no existing library target to depend on from IronSandbox.

The entrypoint's live mode calls `live::play`, which connects to the game's WebSocket interface, opens the shared-memory command ring, reads the native catalog/state, and drives the live loop. The decision code is not independent of that runtime yet:

- `brain.rs` imports its game model and command types from `bridge.rs`, generated protocol types from `wire`, rules from `config.rs`, and navigation from `nav.rs`.
- `Brain::plan` consumes borrowed `Snap` values and a `World`; it does not itself perform the whole live cycle.
- The upstream source tree contains a large `brain/` module family and supporting scenario/policy data. This is a substantial subsystem, not a single file that can be copied into the commander crate.

**Required extraction boundary:** preserve the original executable as an upstream-compatible target while introducing a library-facing decision API. Keep WebSocket transport, shared-memory ring operations, native DLL bindings, and upstream-specific process startup outside the engine-facing library. The engine adapter should supply equivalent snapshot data and receive typed plans/receipts without requiring the NexGen process or native extension to be running.

A direct Cargo dependency on the current binary package, or importing only `brain.rs` while leaving its bridge/runtime assumptions intact, is not a valid integration.

## 9. NexGen difficulty is captured from the original lobby handicap, not runtime HouseDifficulty

The upstream `bot/rust/src/brain/difficulty.rs` explicitly binds each controlled computer house to its policy tier using `policy_books::lobby_tier(&self.cfg.spawn, h.array_index)`. That helper reads `[HouseHandicaps] Multi{array_index + 1}` from the original `spawn.ini`, then maps the values through `TIERS = ["Hard", "Normal", "Easy"]`.

The upstream comment is explicit: the game-side AI level is normalized to Normal after NexGen has captured the lobby setting. Therefore, reading the current runtime `HouseDifficulty` as the NexGen policy tier would be incorrect in that runtime.

The engine adapter exposes `NexGenTier::from_lobby_handicap(usize)` with the upstream mapping (0 = Hard, 1 = Normal, 2 = Easy), rejects out-of-range values, and provides an explicit Hard tier for newly created co-op helpers, which have no original lobby slot and are created at Hard difficulty. The mapping tests cover all three tiers and invalid input.

In IronSandbox, the original slot choice is available as `LaunchSlot::difficulty` before `CompEasyBonus` adjusts the runtime difficulty. The launch path now captures `slot.difficulty.table_index()` for houses that actually seat a VERA commander. Newly deployed co-op helpers receive the explicit Hard tier. This avoids needing to reread a transient lobby file after the match has started.

The tier is stored as an optional, serde-defaulted `HouseState` field, so older saves load without it. `world_hash::hash_houses` folds the tier under a versioned tag, ensuring peers and replays distinguish houses that use different NexGen policy books. This records routing metadata only; it does not yet execute NexGen decisions.
