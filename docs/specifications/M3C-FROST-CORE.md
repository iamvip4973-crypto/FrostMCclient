# M3C: Frost Core V1 (owner specification)

Saved on 2026-12-12 from the project owner's message. The text below is the
owner's specification, unchanged except for Markdown headings and lists. Do not
edit it to match the implementation: record deviations and results in
`docs/PROGRESS.md`, `docs/DECISIONS.md` and `docs/KNOWN_ISSUES.md`.

- PROJECT: Frost Client
- MILESTONE: M3C — Frost Core V1

Act as a senior Rust engineer, JVM performance engineer and Minecraft client
optimization specialist.

Read AGENTS.md, CLAUDE.md and existing documentation.

Verify M3B implementation and test results before starting. Preserve all existing
functionality.

## OBJECTIVE

Transform the existing Rust JNI demonstration into a functional native performance
subsystem called Frost Core.

Frost Core must complement the original Minecraft Java engine, not replace it.

## 1. NATIVE CORE ARCHITECTURE

Inspect the existing Rust library and JNI bridge.

Establish maintainable components for:
- Native lifecycle management
- Telemetry
- Frame-time analytics
- Native buffers
- Background processing
- Diagnostics
- Benchmarking

Avoid unnecessary abstractions.

## 2. FRAME-TIME COLLECTION

Collect accurate frame-time samples through appropriate Minecraft client integration
points.

Implement:
- Bounded ring buffers
- Monotonic timestamps
- Batched sample transfer
- Minimal render-thread overhead
- Thread-safe sample processing

Avoid unnecessary JNI calls for individual samples.

## 3. PERFORMANCE ANALYTICS

Calculate:
- Average FPS
- Average frame time
- 1% low FPS
- 0.1% low FPS
- Frame-time percentiles
- Frame-time variance
- Stutter frequency
- Frame-time history

Document the calculation methodology.

## 4. SYSTEM TELEMETRY

Implement reliable monitoring for:
- Process CPU usage
- System CPU usage
- Process memory usage
- Available system memory
- Hardware information

GPU telemetry is optional where reliable platform support exists.

Do not fabricate unsupported measurements.

## 5. BACKGROUND PROCESSING

Move suitable performance analytics to bounded background workers.

Ensure:
- Controlled thread counts
- Safe shutdown
- No unbounded queues
- No blocking of the Minecraft render thread
- No unnecessary CPU consumption

## 6. JNI SAFETY

Review and improve:
- Native library lifecycle
- JNI boundary validation
- Thread safety
- Memory ownership
- Error propagation
- Panic containment
- Resource cleanup
- Native version compatibility

Provide graceful Java fallback when the native library is missing, incompatible or fails
safely.

## 7. JAVA VS RUST BENCHMARKING

Implement equivalent Java and Rust analytics paths where appropriate.

Compare:
- Execution time
- JNI overhead
- Memory consumption
- CPU utilization
- Frame-time impact

Use reproducible benchmark conditions.

Do not assume Rust is automatically faster.

If Java performs better for a particular workload, retain the Java implementation and
document why.

## 8. DIAGNOSTIC INTERFACE

Provide an internal API exposing performance statistics to future Frost Pulse modules.

Add a minimal developer diagnostic display or logging mechanism for runtime verification.

Do not build the final Frost Pulse UI yet.

## 9. PERFORMANCE REGRESSION TESTING

Compare:
- Unmodified Minecraft
- Fabric baseline
- Frost with modules disabled
- Frost with Java analytics
- Frost with native analytics

Use equivalent settings, worlds, Java versions and testing conditions.

Investigate the previously reported possible FPS overhead when all Frost modules are
disabled.

Clearly distinguish reliable results from inconclusive measurements.

## 10. SECURITY AND STABILITY

- Avoid unnecessary unsafe Rust.
- Document every required unsafe block.
- Validate all JNI inputs.
- Prevent unbounded memory growth.
- Prevent background worker leaks.
- Handle native errors gracefully where possible.

## 11. OUT OF SCOPE

Do not implement:
- Vulkan rendering
- Custom Minecraft engine
- JVM replacement
- Terrain generation replacement
- Microsoft authentication
- Azure registration
- Modrinth integration
- Launcher redesign
- Final Frost Pulse interface

## 12. TESTING

Run:
- Cargo tests
- Clippy
- Rust formatting checks
- Java tests
- JNI integration tests
- Native fallback tests
- Runtime performance tests
- Existing launcher regression tests

Verify the actual Minecraft game locally.

Do not fabricate test or benchmark results.

## 13. WORKFLOW

Create feature/frost-core from the verified development branch.

Save this specification as: docs/specifications/M3C-FROST-CORE.md

Update project documentation.

Commit and push verified changes. Open a pull request into develop. Do not merge into
main without approval.

## 14. FINAL REPORT

Provide:
- Architecture overview
- Implemented functionality
- Java vs Rust benchmark results
- JNI overhead measurements
- Runtime test results
- Known limitations
- Remaining performance bottlenecks
- Recommendations for future native workloads
- Codex handoff instructions

Implement M3C only.
