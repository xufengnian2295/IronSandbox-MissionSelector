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
