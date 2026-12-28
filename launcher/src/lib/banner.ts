// Which pixel-art banner an instance wears. The picture itself is drawn in art/scene.ts.
import type { Instance } from '../api';

export const SCENES = [
	{ id: 'peaks', label: 'Moonlit peaks' },
	{ id: 'aurora', label: 'Aurora' },
	{ id: 'dawn', label: 'First light' },
	{ id: 'spires', label: 'Ice spires' },
	{ id: 'cabin', label: 'Cabin valley' },
	{ id: 'icebergs', label: 'Iceberg sea' },
	{ id: 'eclipse', label: 'Eclipse' },
	{ id: 'cavern', label: 'Ice cave' },
	{ id: 'citadel', label: 'Citadel' },
	{ id: 'blizzard', label: 'Blizzard' },
] as const;

export type SceneId = (typeof SCENES)[number]['id'];

/** A scene and the number its landscape grows from. The same pair is always the same picture. */
export interface Banner {
	scene: SceneId;
	seed: number;
}

const SEEDS = 1000;

/** The original home picture, used while there is no instance. */
export const HOME_BANNER: Banner = { scene: 'peaks', seed: 0 };

/** Stored as "aurora:412". The backend checks the same shape in instances.rs. */
export const bannerText = ({ scene, seed }: Banner) => `${scene}:${seed}`;

export function parseBanner(text: string | null): Banner | null {
	const match = /^([a-z]+):(\d{1,3})$/.exec(text ?? '');
	const scene = SCENES.find((entry) => entry.id === match?.[1]);
	return match && scene ? { scene: scene.id, seed: Number(match[2]) } : null;
}

/** FNV-1a, which spreads similar ids well. */
function hash(text: string): number {
	let value = 0x811c9dc5;
	for (let index = 0; index < text.length; index++) {
		value = Math.imul(value ^ text.charCodeAt(index), 0x01000193);
	}
	return value >>> 0;
}

type Wearer = Pick<Instance, 'id' | 'banner'>;

/** The chosen banner, or one derived from the id for instances that never had one chosen. */
export function bannerOf(instance: Wearer): Banner {
	const value = hash(instance.id);
	return (
		parseBanner(instance.banner) ?? {
			scene: SCENES[value % SCENES.length].id,
			seed: Math.floor(value / SCENES.length) % SEEDS,
		}
	);
}

export const newSeed = (random = Math.random) => Math.floor(random() * SEEDS);

/** A banner for a new instance, from the scenes that the other instances use least. */
export function suggestBanner(instances: Wearer[], random = Math.random): Banner {
	const uses = new Map<SceneId, number>(SCENES.map((scene) => [scene.id, 0]));
	for (const instance of instances) {
		const { scene } = bannerOf(instance);
		uses.set(scene, (uses.get(scene) ?? 0) + 1);
	}
	const fewest = Math.min(...uses.values());
	const free = SCENES.filter((scene) => uses.get(scene.id) === fewest);
	return { scene: free[Math.floor(random() * free.length)].id, seed: newSeed(random) };
}
