# NexGen Brain extraction and state inventory

This note records the concrete boundaries found in the upstream NexGen source. It is an implementation aid for the port, not a claim that the Brain has been integrated.

## 1. The real execution unit is a coordinated match batch

The upstream live loop does not simply call one independent Brain and immediately publish its orders:

1. It creates one shared `World` for the match/map.
2. It creates one `Brain` for every playable house.
3. It builds a per-observation `Snap` and a separate combat snapshot.
4. It calls `Brain::plan` for all brains (currently in parallel).
5. It calls `Brain::plan_teams` across the complete Brain/Plan collections.
6. It calls `Brain::finish_tactics` and the maneuver engine across those collections.
7. It performs additional placement/building work, publishes orders, then records sent/receipt feedback.

Consequences for IronSandbox:

- Keep one match-scoped NexGen world/cache and one persistent Brain state per NexGen-controlled House.
- At each commander tick, gather all NexGen-owned houses into one deterministic batch. Do not submit each house's orders immediately after its individual plan; preserve the cross-house coordination phase.
- The batch may include skirmish NexGen houses and newly added helper houses, but must not include campaign-authored enemy houses.
- Keep command publication behind IronSandbox's existing command validation path. The NexGen runtime must never mutate simulation entities directly.

## 2. Upstream Brain field inventory

The upstream `Brain` currently derives only `Default`; it is not a save-state type. The following is a conservative first-pass classification. Any field whose semantics are not yet fully established must remain in the persistence candidate set until source-level tests prove it is safely reconstructible.

| Field | Initial classification | Port requirement |
|---|---|---|
| `id`, `ptr` | Host binding | Rebind from stable IronSandbox House identity on restore; do not persist raw upstream pointers as identity. |
| `timers` | Persistent | Preserve decision cooldowns and expiry frames. |
| `unavailable` | Persistent candidate | Preserve retry/availability memory; remap object keys to stable entity IDs. |
| `producing` | Persistent candidate | Preserve pending production receipts and frame association; remap type/object identifiers. |
| `accepted_queue` | Persistent | Preserve per-queue acceptance frame to avoid duplicate queue admission. |
| `sale_pending` | Persistent candidate | Preserve pending sale acknowledgements with stable entity identity. |
| `reading` | Persistent | Enemy/situation memory affects future decisions. |
| `cannons` | Persistent | Aimed/pending artillery state affects future targeting. |
| `layout` | Persistent | Base layout attempts, reservations, and placement progress affect future decisions. |
| `active_books` | Rebuildable cache | Rebuild from the selected policy workbooks and current rules revision. |
| `deliveries` | Persistent | Preserve offered/emerging/accepted production identity and receipt state. |
| `last` | Persistent candidate | Previous orders affect duplicate suppression and tactical continuation; replace pointer keys with stable IDs. |
| `route`, `route_revision`, `origin` | Rebuildable derived cache | Recompute from the current map/navigation service after load. |
| `opened` | Persistent candidate | Verify whether it represents one-time strategic progress before treating it as derived. |
| `building_policy` | Persistent candidate | Determine whether it is an active strategic choice or a pure workbook-derived value. |
| `mining` | Persistent candidate | Preserve observation/session state if it influences future mining targets; rebuild map-only indices. |
| `cash` | Persistent candidate | Preserve smoothing/history only where it changes future economic decisions; raw current money comes from the simulation snapshot. |
| `power` | Persistent | Pending supplemental-power request and acknowledgement state must survive load. |
| `defenses` | Persistent candidate | Preserve defense reservations, cooldowns, and pending idle/placement receipts. |
| `rng` | Persistent | Preserve exact deterministic PRNG state, not merely its initial seed. |
| `jumpjet` | Transient or persistent candidate | Inspect admission lifetime; if it crosses ticks, persist it. |
| `production` | Persistent candidate | Preserve selection/admission cooldowns that affect future factory choices. |
| `fighters` | Persistent candidate | Preserve tactical group/target memory if it crosses ticks. |
| `waiting_miner` | Persistent candidate | Preserve if it represents a pending strategic wait condition. |
| `counter_targets` | Rebuildable candidate | Recompute from current enemy inventory unless hysteresis/history is shown to affect selection. |
| `sale` | Persistent | Preserve pending sale identity and frame. |
| `recover_by_grinding` | Persistent candidate | Preserve recovery mode if it spans observations. |
| `rescue` | Persistent | Preserve rescue task ownership and cooldowns. |
| `opening` | Persistent | Preserve MCV/opening search progress and failed-site history. |
| `expansion` | Persistent | Preserve expansion jobs, reservations, retries, and deploy progress. |
| `director` | Persistent | Preserve tactical direction/assignment state. |
| `drain` | Persistent | Preserve multi-step drain command/receipt state. |
| `reaction` | Persistent | Preserve reaction scheduling and pending actions. |
| `dispatch` | Persistent | Preserve dispatch/posture acknowledgements and cooldowns. |
| `exits` | Persistent | Preserve construction-yard exit/reply state. |
| `external` | Persistent candidate | Preserve external task/command correlation if it survives a tick; remap identity keys. |
| `initial_cash` | Persistent | This is match-start context, not derivable from current cash. |
| `settled` | Persistent | Preserve completion of initial economic settlement. |
| `tasks` | Persistent | Task stages, requests, assignments, and progress are core strategic memory. |
| `operations` | Persistent | Preserve unit assignments, captives, mutants, and other long-running operations using stable IDs. |

This classification is intentionally conservative. The first implementation must not derive `BrainState` by serializing the whole `Brain` blindly: many nested types contain pointer-based identities, transient caches, floats, and unordered maps. Instead, introduce an explicit, versioned state DTO and field-by-field conversions. Sort all map/set entries by stable keys before hashing or emitting a snapshot.

## 3. Runtime coupling that must stay outside the engine adapter

The following upstream components are not directly reusable inside the deterministic IronSandbox simulation:

- `live::play`: owns the WebSocket polling loop, shared-memory command ring, native receipt polling, external worker threads, and wall-clock scheduling.
- `bridge::Link` / `Ring`: upstream transport and native command protocol.
- `nav::Nav::new`: loads `path_kernel.dll` and `terrain_kernel.dll` from the upstream game directory. Replacing only WebSocket and Ring is therefore insufficient.
- Generated `wire::ra2yr` protobuf types: the Brain currently reasons over upstream native game-state structures and pointer/index conventions.
- `Brain::plan` and `Brain::ack`: consume NexGen `Snap`, `World`, and upstream `Receipt` types; they are not yet engine-neutral interfaces.

The port needs an IronSandbox-backed read-only world/snapshot adapter and a navigation interface backed by IronSandbox's deterministic map/pathfinding services. Keep the upstream transport implementation available to its original executable, but do not link or invoke it from the game simulation.

## 4. Required public decision boundary

The reusable API should be shaped around a match-scoped context and a coordinated tick, rather than exposing raw upstream transport:

- `NexGenMatchContext`: shared rules/policy/catalog/map-derived caches, rebuilt when map or rules identity changes.
- `NexGenHouseState`: versioned, serializable, deterministic per-house strategic memory; keyed by IronSandbox's stable House identity.
- `NexGenObservation`: borrowed/read-only current frame, houses, entities, factories, visibility, economy, and map/navigation facts.
- `NexGenTickInput`: all NexGen-controlled houses for this tick plus the common observation.
- `NexGenTickOutput`: per-house typed intents/plans, with no raw pointers or upstream opcodes.
- `NexGenReceipt`: accepted/rejected command outcome and stable entity/type identities, fed back into the matching house state.

The first usable milestone should be a shadow-mode batch: construct the observation, run all NexGen brains and team coordination, normalize the proposed intents into stable IDs, and record/compare them without issuing commands. Only after the output is deterministic and the identity mapping is proven should the command adapter be enabled.

## 5. Determinism constraints

- Never use the upstream `SystemTime` fallback in `live::play` for an IronSandbox match. Seed each house from the simulation's deterministic match seed plus stable House identity.
- Persist the evolving random-generator state, or prove the generator is a pure function of stable frame/house inputs.
- Convert upstream pointer/array-index identities to stable IronSandbox entity/type/house IDs at the adapter boundary.
- Keep per-house decisions and cross-house coordination in a fixed, documented order. Parallel planning is acceptable only if each plan is isolated and all reductions/coordination are deterministic.
- Rebuild map navigation and current-object indices from the simulation; do not persist raw DLL handles or borrowed snapshot references.
- Feed command acceptance/rejection back to NexGen explicitly. A command merely being proposed is not equivalent to it being accepted by IronSandbox.

## 6. Next implementation sequence

1. Extract the upstream decision modules into a reusable library API while preserving the original executable and its runtime.
2. Replace upstream navigation/DLL calls behind a deterministic navigation trait.
3. Define and test `NexGenHouseState` round-trip, migration, and stable-hash behavior.
4. Build the IronSandbox observation adapter and run coordinated shadow-mode decisions.
5. Implement typed intent-to-`CommandEnvelope` conversion and receipts.
6. Enable the same batch driver for selected skirmish houses and explicitly tagged helper houses only.
