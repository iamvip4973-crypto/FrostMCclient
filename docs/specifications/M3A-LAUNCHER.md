# M3A: Standalone Frost Launcher (owner specification)

Saved on 2026-12-12 from the project owner's message. The text below is the
owner's specification, unchanged except for Markdown headings. Do not edit it to
match the implementation: record deviations and results in `docs/PROGRESS.md`,
`docs/DECISIONS.md` and `docs/KNOWN_ISSUES.md`.

- PROJECT: Frost Client
- MILESTONE: M3A — Standalone Frost Launcher
- BRANCH: feature/frost-launcher

Act as a senior Rust engineer, desktop application developer and professional
UI/UX designer.

Read AGENTS.md, CLAUDE.md, existing project documentation and relevant
engineering skills before implementation.

The owner's message that started the milestone also asked to: synchronize the
local repository with the latest develop branch, verify that the M1 and M2 runtime
verification changes are merged, create feature/frost-launcher from develop, use
the frontend-design skill, keep Azure and Microsoft authentication deferred, and
not merge into main without approval.

## 1. PROJECT VISION

Frost Client is a modern Minecraft Java client intended to compete with Lunar
Client.

The launcher should combine the convenience of Lunar Client, the flexibility of
Prism Launcher and the mod discovery experience of Modrinth, while maintaining its
own distinctive identity.

Frost must feel like a professionally designed gaming product, not a generic
website wrapped in a desktop app.

## 2. TECHNOLOGY STACK

- Tauri 2
- Rust backend
- React
- TypeScript
- Vite
- CSS or Tailwind CSS
- Motion for animations
- SQLite for persistent instance metadata

Verify dependency compatibility before installation.

Keep the launcher separate from the existing Fabric client and Rust JNI core.

Do not unnecessarily modify M1 or M2 functionality.

## 3. VISUAL IDENTITY

Brand: FROST CLIENT

Design direction:

- Premium gaming aesthetic
- Dark charcoal backgrounds
- Ice-blue accent colours
- Crisp typography
- Angular visual elements
- Subtle pixel-art influences
- Carefully designed iconography
- Strong visual hierarchy
- Smooth, purposeful animations

Avoid:

- Generic AI-generated dashboard aesthetics
- Excessive rounded cards
- Excessive gradients
- Excessive glassmorphism
- Unnecessary glowing effects
- Oversized text
- Excessive whitespace
- Emoji-based interface icons
- Repetitive card layouts
- Unnecessary animations

Use an appropriate professional icon library.

If official Frost branding assets are unavailable, request them or use a clearly
temporary wordmark. Do not invent a replacement permanent logo.

## 4. WINDOW DESIGN

Create a desktop-native experience.

Include:

- Custom title bar
- Minimize button
- Maximize and restore button
- Close button
- Draggable title bar
- Resizable window
- Sensible minimum window dimensions
- Persistent window size and position
- Keyboard navigation
- Reduced-motion support

Ensure that custom window controls work correctly on Windows.

## 5. NAVIGATION

Create separate routes for:

- Home
- Instances
- Mods
- Modpacks
- Shaders
- Resource Packs
- Performance
- Downloads
- Settings

Include an account control in the application shell.

Do not combine all sections into one scrolling page.

Navigation must be responsive and preserve relevant page state.

## 6. HOME PAGE

Design the home page as the primary gaming experience.

Include:

- Frost branding
- Large featured artwork area
- Prominent Play button
- Minecraft version selector
- Mod loader selector
- Active instance selector
- Recently played instances
- Launcher version information
- News and update section

The Play button must clearly communicate that actual Minecraft launching is not
implemented in M3A.

Do not simulate a successful game launch.

Do not fabricate news, announcements, player counts or download statistics.

## 7. INSTANCE MANAGEMENT

Implement functional local instance management.

Support:

- Create instance
- Rename instance
- Edit instance
- Duplicate instance
- Delete instance with confirmation
- Select active instance
- Open instance directory
- Search and filter instances

Each instance should store:

- Unique identifier
- Display name
- Minecraft version
- Mod loader
- Creation date
- Last modified date
- Java settings
- Memory allocation
- Instance directory
- Frost integration preference

Design isolated directories for future:

- Mods
- Configurations
- Saves
- Resource packs
- Shader packs
- Logs

Prevent unsafe filesystem operations and accidental deletion outside the instance
directory.

Persist instance metadata using SQLite.

## 8. MINECRAFT VERSION AND LOADER SELECTION

Design support for:

- Vanilla
- Fabric
- Forge
- NeoForge
- Quilt

Clearly distinguish supported, planned and unavailable functionality.

Frost's existing in-game modules target Fabric.

Do not imply that Frost modules already work with Forge, NeoForge or Quilt.

Actual installation and loader provisioning belong to later milestones.

## 9. MOD DISCOVERY

Create dedicated interface foundations for:

- Mods
- Modpacks
- Shaders
- Resource Packs

Prepare the architecture for future Modrinth API integration.

Include UI foundations for:

- Search
- Category filters
- Minecraft version filters
- Loader compatibility filters
- Sorting
- Project details
- Installed content management

Do not implement live Modrinth integration yet. Do not populate the interface with
fake live results.

Use clear, well-designed empty states.

CurseForge integration is deferred.

## 10. PERFORMANCE CENTER

Create the foundation of Frost Performance Center.

Include:

- CPU information
- GPU information, where reliably available
- Total system RAM
- Java runtime configuration
- RAM allocation controls
- Performance preset interface

Retrieve real hardware information where possible.

Do not invent FPS improvements or benchmark results.

Advanced automatic optimization will be implemented in a later milestone.

## 11. SETTINGS

Implement persistent settings for:

- Default RAM allocation
- Java executable path
- Launcher data directory
- Default instance preferences
- Animation preferences
- Reduced-motion preference
- Window preferences

Include:

- Input validation
- Reset to defaults
- Clear error messages
- Safe directory selection
- Persistence across application restarts

## 12. DOWNLOAD MANAGER

Create the interface and architectural foundation for:

- Download queue
- Download progress
- Download speed
- Pause and resume
- Cancel
- Retry
- Error reporting

Actual Minecraft and mod downloads are deferred.

Do not simulate downloads or display fabricated progress.

## 13. AUTHENTICATION

Azure registration and Microsoft authentication are explicitly deferred.

Create only the account interface foundation.

Do not implement:

- Microsoft OAuth
- Xbox authentication
- Minecraft ownership verification
- Fake accounts
- Authentication bypasses
- Unofficial authentication services

Clearly communicate that account integration is not yet available.

## 14. RUST BACKEND

Implement:

- Typed Tauri commands
- Instance management
- Settings management
- Database initialization
- Database schema versioning
- Safe filesystem operations
- Structured error handling
- Logging
- Hardware information retrieval

Validate all frontend inputs in Rust.

Follow least-privilege principles for Tauri permissions.

Avoid exposing arbitrary shell execution or unrestricted filesystem access to the
frontend.

Never store credentials in plaintext.

## 15. PERFORMANCE REQUIREMENTS

- Keep startup time low.
- Avoid blocking the UI thread.
- Avoid unnecessary background processes.
- Minimize unnecessary dependencies.
- Avoid excessive frontend rerendering.
- Load expensive resources asynchronously.
- Keep animations lightweight.
- Do not use Electron.

Measure actual launcher resource consumption where possible and document the
testing conditions.

## 16. TESTING

Verify:

- Windows desktop compilation
- Rust compilation
- TypeScript compilation
- All navigation routes
- Instance creation
- Instance duplication
- Instance deletion
- Instance persistence
- Settings persistence
- Window controls
- Database initialization
- Invalid input handling
- Filesystem safety
- Application restart behaviour
- Existing M1 and M2 build compatibility

Run relevant automated tests.

Launch the actual desktop application locally.

Inspect the interface at multiple window sizes.

Capture screenshots of the implemented launcher.

Do not claim tests passed unless they actually ran.

## 17. OUT OF SCOPE

Do not implement:

- Microsoft authentication
- Azure registration
- Actual Minecraft launching
- Minecraft installation
- Live Modrinth integration
- CurseForge integration
- Automatic mod installation
- Vulkan
- Cloud synchronization
- Replay editing
- Frost in-game menu redesign

Do not begin subsequent milestones.

## 18. DOCUMENTATION AND GIT WORKFLOW

Update:

- README.md
- AGENTS.md, if necessary
- docs/ARCHITECTURE.md
- docs/ROADMAP.md
- docs/PROGRESS.md
- docs/DECISIONS.md
- docs/KNOWN_ISSUES.md

Save this specification permanently as: docs/specifications/M3A-LAUNCHER.md

Work incrementally and create meaningful commits.

Use feature/frost-launcher.

Push changes to GitHub when ready.

Open a pull request into develop if GitHub authentication permits.

Do not merge into main without explicit approval.

## 19. FINAL REPORT

Provide:

- Implementation summary
- Architecture overview
- Screenshots of the launcher
- Files created and modified
- Working functionality
- Deferred functionality
- Build results
- Automated test results
- Manual test results
- Performance measurements
- Known issues
- Instructions for launching Frost locally
- Handoff instructions for OpenAI Codex
- Recommended next milestone
