/**
 * Bridge between the Java client and the Rust native core ({@code native/}).
 *
 * <p>This package must not reference Minecraft classes, so it can be unit tested
 * without starting the game. The entry point is {@link dev.frostclient.nativebridge.NativeBridge}:
 * callers ask it for a {@link dev.frostclient.nativebridge.NativeCore} and never
 * care whether Rust or the Java fallback answers.
 *
 * <p>See docs/ARCHITECTURE.md, section "Native bridge".
 */
package dev.frostclient.nativebridge;
