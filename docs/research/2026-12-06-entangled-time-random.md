# Entangled time and randomness — design note

**Date:** 2026-12-06
**Submodules:** `vendor/lodolite-livive-net` (virtual-cycle NPU),
`vendor/wasm-fb-livive-net` (host-injected time).
**Related:** `2026-12-06-wasm-fb-time-model.md`, backlog B05.

## How lodolite handles time

`lodolite` is the closest thing to “time is just ticks” in the current corpus:

- `CLOCK_HZ = 500_000_000`, `CYCLE_NS = 2.0`.
- `VirtualNpu::step(ctrl, BoundaryIn)` is a strict two-phase clock edge: the
  whole 16×16 grid is snapshotted, then every register is committed from the
  snapshot. One `step()` = one virtual cycle.
- `Counters { total_cycles, load_cycles, compute_cycles, stall_cycles, ... }`
  and `virtual_time_ns() = total_cycles * 2`.
- There is **no wall-clock read inside the library**. Wall-clock appears only
  in `std` benchmark harnesses (`std::time::Instant`) to compute the
  host/virtual speed ratio.
- The host/caller drives time by calling `step()`/schedulers. There is no
  explicit `start` event or tick service in the API; the cycle count *is* the
  time state.
- The `LodoliteMesh` coordinator advances all tiles on every global tick. The
  17-tick stagger is a property of that tick schedule.

So lodolite is **virtual-cycle time**, not “external service time” yet: time is
a counter in machine state, advanced by an external driver.

## How lodolite handles randomness

It does **not** have a runtime entropy service or an entanglement model.
Randomness is deterministic **test/fixture data**:

- `tests/bit_exact.rs`, `tests/mesh.rs`: fixed-seed xorshift / deterministic
  byte generators.
- `web/wasm/src/lib.rs`: `random_bytes(len, seed)`, with seeds derived from
  dimensions, e.g. `0x9E3779B97F4A7C15 ^ (m << 32) ^ (n << 16) ^ k` and a
  domain-separated XOR for the second matrix.
- `docs/DECISIONS.md`: “Deterministic seeds only; no dependencies.”
- `mines-sm` (sibling project) uses SplitMix64 with a seed and documents
  byte-for-byte identical placement across native/Wasm.

This gives reproducibility for tests, but it is not a policy for two live
appliances that must either agree or intentionally diverge.

## The model we want: Start + Tick + Random services

Treat both time and randomness as **external inputs to a pure state machine**.
A run has an explicit start record and then advances by ticks; randomness is a
service keyed by the same run/coordinate system.

### Start record

```text
RunStart {
  run_id,
  epoch,                 // wall-clock anchor, for display only
  tick_hz,
  start_tick,
  seed_commitment,       // hash of the root seed / entropy transcript root
  entropy_policy,        // manifest: entangled/diverging/correlated streams
  input_digest,          // hash of all initial inputs
}
```

The machine state holds `{ run_id, tick, time_ns }` and never reads wall time.
A real-time mode is a separate **pacing adapter** that decides how fast to feed
ticks; it must not change the tick sequence seen by the machine.

### Random draw

Do not expose `next_random()`. Expose a coordinate-based draw:

```text
draw(stream, domain, purpose, round, index) -> bytes
value = PRF(stream_key, domain || purpose || round || index)
```

Why coordinates, not “next”: two entangled machines may advance at different
speeds or issue draws in different orders. A coordinate-addressed PRF makes
the result independent of call order. For requirements that genuinely depend
on time, use `tick` explicitly as a coordinate; do not use it implicitly.

### Stream keys

The broker allocates a `stream_key` per **entropy stream**, not per call:

- **Entangled:** all members share the same `stream_key` (same group, same
  domain). Same inputs + same coordinates ⇒ identical draws.
- **Diverging:** each member gets a distinct `stream_key` derived from
  `run_secret || instance_id || stream_id || domain`. Outputs are independent.
- **Correlated/mixed:** declare per purpose. E.g. “same board seed, private
  AI tie-breaks” = one entangled stream + one diverging stream.

A requirement manifest owns this, not the guest:

```yaml
randomness:
  - name: board
    mode: entangled
    group: match-42
    domain: mines/board
    draws: [{round: 0, index: 0}]
  - name: ai_tiebreak
    mode: diverging
    domain: ai/tiebreak
    per_instance: true
  - name: shared_shuffle
    mode: entangled
    group: match-42
    domain: cards/shuffle
```

## Entangled vs diverging: what the system must know

“Random” alone is not a requirement. The requirement is a **relation**:

| Mode | Guarantee | Verifier check |
|---|---|---|
| Entangled | same value at same coordinate for all members | equal draw values / equal stream root |
| Diverging | distinct stream keys, no shared draws | distinct commitments/stream ids; no seed reuse |
| Correlated | declared statistical relation | check the declared relation, not global equality |

The system needs three pieces of awareness:

1. **Manifest:** `mode`, `group`/`instance`, `domain`, `purpose`, coordinates,
   and the expected relation. Default should be **diverging** unless
   entanglement is explicit.
2. **Broker:** allocates stream keys and records the seed/commitment. It must
   never reuse a key across divergent streams, and must share a key only within
   an entangled group.
3. **Verifier/trace:** records per-draw `(stream_id, mode, group, coordinate,
   value_hash)` and checks:
   - entangled: all members equal at the same coordinate;
   - diverging: stream ids/commitments distinct, no shared draw coordinates;
   - if a diverging pair *does* match on a non-trivial draw, flag a policy
     violation (seed reuse or domain collision), not “nice randomness.”

For “two systems expected not to intentionally converge,” the enforceable
statement is **stream separation**, not “outputs always differ.” With a small
domain, independent streams can collide by chance. So:

- require distinct `stream_key` commitments,
- require domain separation,
- assert non-equality only on a domain large enough for it to be meaningful, or
  verify the seed derivation/transcript instead.

## How lodolite would adopt this

- Add `run_id`/`start_tick` to `VirtualNpu` (or a wrapper) and expose
  `step()`/`advance(n)`; `total_cycles` remains the time state.
- Replace fixed-seed `random_bytes(seed)` in benchmarks with an `Entropy`
  fixture:
  - two NPUs proving bit-exactness use the **same** stream key (entangled);
  - independent trials use **distinct** stream keys (diverging).
- Keep wall-clock benchmarking separate; never feed host wall time into the
  virtual cycle count or entropy PRF.
- Trace `(run_id, tick, stream_id, coordinate, checksum)` so two runs can be
  compared without replaying wall time.

## How arm-js / B05 would use it

- Virtual clock: `now_cycles` advanced by the execution budget; SP804
  `Load/Control` → `deadline_cycles`; deliver the timer IRQ at the exact
  deadline. This is the same “Start + Tick” shape as lodolite.
- Guest randomness (e.g. Linux `getrandom`/`/dev/urandom`) becomes an
  `Entropy` service call in the trace:
  - boot-time reproducibility: entangled/fixed transcript;
  - two guest instances that must share a scenario: same stream key;
  - independent guests: distinct stream keys.
- Do not seed guest entropy from host `Date.now()` or `Math.random()`.
- For evals, record the entropy transcript and replay it; same start + ticks +
  transcript ⇒ same output hash.

## What to avoid

- Ambient `rand()`, `Math.random()`, or `Date.now()` seeding inside a guest.
- `next_random()` / global RNG state as the public API; use coordinates.
- Using `tick` as an implicit entropy key (machines that advance differently
  diverge even with “the same” inputs).
- Reusing a seed across entangled and diverging purposes.
- Deriving divergent streams from one low-entropy seed without domain
  separation.
- Treating “no_std and zero dependencies” as a determinism guarantee; the host
  inputs (time, seed) still decide the trace.
- Confusing a display clock (wasm-fb fields) or a test fixture seed (lodolite)
  with a runtime time/entropy service.
- Relying on wall-clock `setTimeout` for guest-visible time or timer IRQs.
- Assuming “diverging” means “must never collide”; enforce distinct streams and
  commitments, and only make probabilistic equality assertions where the
  domain supports it.
- Publishing raw seeds without a commitment/reveal if auditability matters.

## Minimal API sketch

```text
RunStart { run_id, tick_hz, start_tick, seed_commitment, policy }
EntropyBroker::draw(stream_id, domain, purpose, round, index) -> [u8; 32]
Machine::step(tick, input, entropy_view) -> new_state
Trace { start, draws[], checksums[], end }
```

Entangled appliances share `RunStart` + stream keys. Diverging appliances share
only the requirement (same inputs/shape) but get distinct stream keys. The
verifier compares traces according to the declared relation.
