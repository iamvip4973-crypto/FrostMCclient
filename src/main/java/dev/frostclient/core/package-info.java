/**
 * Frost's platform layer: module system, events, settings, configuration, profiles,
 * keybinds and the logic of the built-in modules.
 *
 * <p>Nothing in this package tree may import {@code net.minecraft.*} or Fabric API, so it
 * stays unit testable without booting the game. Minecraft-facing glue lives in
 * {@code src/client} ({@code dev.frostclient.client}). See {@code docs/ARCHITECTURE.md}.
 *
 * <p><b>Threading:</b> everything here is owned by Minecraft's client (render) thread unless
 * a class says otherwise. Lifecycle methods check this; hot paths such as
 * {@link dev.frostclient.core.event.EventBus#post} do not, for speed.
 */
package dev.frostclient.core;
