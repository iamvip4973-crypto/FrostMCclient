package dev.frostclient.core.modules;

/**
 * Read-only view of the game state the built-in modules need. Implemented in the client
 * source set on top of Minecraft; tests use a fake. Called on the client thread only.
 */
public interface GameView {
	/** Vanilla movement/interaction controls, read through the player's own key mappings. */
	enum Control {
		FORWARD,
		LEFT,
		BACK,
		RIGHT,
		JUMP,
		ATTACK,
		USE
	}

	/** Frames rendered in the last second, as Minecraft counts them. */
	int fps();

	/** Whether a world is loaded and a local player exists. */
	boolean inWorld();

	double playerX();

	double playerY();

	double playerZ();

	/** Player yaw in degrees, Minecraft convention (0 = south, 90 = west). */
	float playerYaw();

	/**
	 * Whether the server or the player asked to hide debug information (the
	 * {@code reducedDebugInfo} game rule or the accessibility option). Frost respects it.
	 */
	boolean reducedDebugInfo();

	boolean isDown(Control control);

	/** Short label of the key currently bound to {@code control}, for example "W". */
	String label(Control control);
}
