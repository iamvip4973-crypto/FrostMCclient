# M3B: Minecraft Installation Engine (owner specification)

Saved on 2026-12-12 from the project owner's message. The text below is the
owner's specification, unchanged except for Markdown headings. Do not edit it to
match the implementation: record deviations and results in `docs/PROGRESS.md`,
`docs/DECISIONS.md` and `docs/KNOWN_ISSUES.md`.

- PROJECT: Frost Client
- MILESTONE: M3B — Minecraft Installation Engine

Read AGENTS.md and all relevant project documentation.

Verify M3A build and test results before proceeding.
Preserve the existing launcher design and functionality.

## OBJECTIVE

Implement a real Minecraft installation engine using
Rust inside the existing Tauri launcher backend.

## 1. VERSION MANAGEMENT

- Retrieve the official Minecraft version manifest.
- Display real Minecraft release versions.
- Support optional snapshot filtering.
- Cache version metadata.
- Handle unavailable network connections.
- Remove hardcoded version lists where appropriate.

## 2. DOWNLOAD ENGINE

Implement:
- Asynchronous downloads
- Bounded concurrent downloads
- Real-time progress
- Download speed
- Estimated completion time
- Cancellation
- Retry with backoff
- Interrupted download recovery where supported
- Download caching
- Atomic file replacement
- File integrity verification

Verify Minecraft files using the hashes provided
by official manifests.

Use SHA-256 for Frost-controlled distribution
artifacts where applicable.

## 3. MINECRAFT INSTALLATION

Implement downloading and installation of:
- Minecraft client JAR
- Version metadata
- Required libraries
- Asset indexes
- Game assets
- Platform-specific native libraries
- Required logging configuration

Respect official version metadata, operating system
rules and architecture requirements.

Do not redistribute Minecraft proprietary files
through the Frost repository or servers.

## 4. JAVA RUNTIME MANAGEMENT

Implement:
- Installed Java detection
- Java version detection
- Architecture detection
- Compatibility validation
- Manual Java executable selection
- Automatic runtime provisioning from trusted sources
  where licensing and distribution terms permit

Determine the required Java version from the
Minecraft version metadata.

## 5. FABRIC INTEGRATION

Implement:
- Official Fabric metadata integration
- Compatible loader version selection
- Fabric installation
- Required dependency installation
- Frost mod deployment
- Frost native library deployment where required

Only enable Frost modules on verified compatible
Minecraft and Fabric versions.

Forge, NeoForge and Quilt installation are deferred.

## 6. INSTANCE INTEGRATION

Connect the installation engine to the existing
instance management system.

Implement instance states:
- Not installed
- Installing
- Installed
- Repair required
- Installation failed

Keep instance files isolated while safely sharing
immutable downloaded resources where appropriate.

## 7. DOWNLOAD MANAGER

Connect the existing Downloads page to the real
Rust download engine.

Display actual:
- Progress
- Download speed
- Remaining files
- Errors
- Retry actions
- Cancellation controls

Do not simulate download progress.

## 8. INSTALLATION REPAIR

Implement:
- Missing file detection
- Corrupted file detection
- Selective redownloading
- Installation integrity checks

Do not unnecessarily redownload valid files.

## 9. SECURITY

- Prevent directory traversal.
- Validate downloaded file paths.
- Verify file integrity.
- Restrict filesystem permissions.
- Safely extract native libraries.
- Avoid arbitrary command execution.
- Never commit credentials or proprietary game files.

## 10. AUTHENTICATION

Azure and Microsoft authentication remain deferred.

Do not implement authentication bypasses,
fake accounts or unofficial authentication services.

Actual authenticated Minecraft launching belongs
to a later milestone.

## 11. TESTING

Test:
- Version manifest retrieval
- Java detection
- Download integrity
- Download cancellation
- Failed download recovery
- Vanilla installation
- Fabric installation
- Frost deployment
- Installation repair
- Instance isolation
- Launcher regression tests

Perform a real local installation of Minecraft
1.21.11 with Fabric where permitted and supported.

Do not claim successful game launching.

## 12. WORKFLOW

Use a dedicated feature branch based on the
verified M3A implementation.

Save this specification as:
docs/specifications/M3B-INSTALLATION.md

Update all relevant project documentation.

Avoid unnecessary repository-wide refactoring.
Keep the implementation focused on this milestone.

Commit and push changes.
Open a pull request into develop if possible.
Do not merge into main without approval.

Provide actual test results, screenshots,
known issues and Codex handoff instructions.

Implement M3B only.
