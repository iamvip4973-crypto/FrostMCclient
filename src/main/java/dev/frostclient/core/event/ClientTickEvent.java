package dev.frostclient.core.event;

/** Posted once at the end of every client tick (20 per second), on the client thread. */
public final class ClientTickEvent {
	public static final ClientTickEvent INSTANCE = new ClientTickEvent();

	private ClientTickEvent() {
	}
}
