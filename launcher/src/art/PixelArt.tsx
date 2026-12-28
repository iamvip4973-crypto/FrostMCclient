// Pixel pictures for empty pages. '#' ice, '+' lighter ice, '.' shade, space empty.
const SPRITES = {
	mod: [
		'      ++      ',
		'    ++++++    ',
		'  ++++++++++  ',
		'++++++++++++++',
		'##++++++++++..',
		'####++++++....',
		'######++......',
		'#######.......',
		'#######.......',
		'#######.......',
		'#######.......',
		'  #####.....  ',
		'    ###...    ',
		'      #.      ',
	],
	modpack: [
		'  ##########  ',
		' #..........# ',
		'##############',
		'#++++####++++#',
		'#++++#..#++++#',
		'#++++####++++#',
		'#++++++++++++#',
		'#++++++++++++#',
		'#............#',
		'##############',
	],
	shader: [
		'      ##      ',
		' ##   ##   ## ',
		' ##        ## ',
		'     ####     ',
		'    #++++#    ',
		'    #+++.#    ',
		'##  #+++.#  ##',
		'    #++..#    ',
		'     ####     ',
		' ##        ## ',
		' ##   ##   ## ',
		'      ##      ',
	],
	resourcepack: [
		'##############',
		'#............#',
		'#..++........#',
		'#..++....#...#',
		'#.......###..#',
		'#..#...#####.#',
		'#.###########',
		'##############',
		'##############',
	],
	download: [
		'      ##      ',
		'      ##      ',
		'      ##      ',
		'  ##  ##  ##  ',
		'   ########   ',
		'    ######    ',
		'     ####     ',
		'##    ##    ##',
		'##          ##',
		'##############',
		'##############',
	],
	instance: [
		'      ##      ',
		'  #   ##   #  ',
		'   #  ##  #   ',
		'    #.##.#    ',
		'     ####     ',
		'#####++++#####',
		'#####++++#####',
		'     ####     ',
		'    #.##.#    ',
		'   #  ##  #   ',
		'  #   ##   #  ',
		'      ##      ',
	],
} as const;

export type SpriteName = keyof typeof SPRITES;

const SPRITE_COLOURS: Record<string, string> = { '#': '#5f9db6', '+': '#b4e4f5', '.': '#34596a' };

/** A pixel picture for an empty page. */
export function Sprite({ name }: { name: SpriteName }) {
	const rows = SPRITES[name];
	return (
		<svg
			width={14 * 5}
			height={rows.length * 5}
			viewBox={`0 0 14 ${rows.length}`}
			shapeRendering="crispEdges"
			aria-hidden="true"
		>
			{rows.flatMap((row, y) =>
				[...row].map((pixel, x) =>
					pixel === ' ' ? null : (
						<rect key={`${x},${y}`} x={x} y={y} width="1" height="1" fill={SPRITE_COLOURS[pixel]} />
					),
				),
			)}
		</svg>
	);
}
