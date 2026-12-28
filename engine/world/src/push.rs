//! What a piston moves. Client and server have to agree on it, because the server does not say it.

use std::collections::BTreeSet;

use crate::{BlockTable, ChunkMap, flags};

type Pos = [i32; 3];

/// Most blocks that a piston moves.
const LIMIT: usize = 12;

fn plus(a: Pos, b: Pos) -> Pos {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Whether a moving block may take this one's place. What is not air breaks.
pub fn gives_way(table: &BlockTable, state: u16) -> bool {
    table.state(state).is(flags::AIR) || table.state(state).is(flags::POPS)
}

/// The blocks that move `toward` when the one at `first` has to, or `None` when they cannot.
/// `piston` stays where it is.
pub fn train(map: &ChunkMap, table: &BlockTable, first: Pos, toward: Pos, piston: Pos) -> Option<BTreeSet<Pos>> {
    let sticks = |a: u16, b: u16| match (table.block(a).name.as_str(), table.block(b).name.as_str()) {
        ("slime_block", other) => other != "honey_block",
        ("honey_block", other) => other != "slime_block",
        _ => false,
    };
    let mut found = BTreeSet::new();
    let mut open = vec![first];
    while let Some(pos) = open.pop() {
        if found.contains(&pos) {
            continue;
        }
        let state = map.block(pos)?;
        if pos == piston || !movable(table, state) {
            return None;
        }
        found.insert(pos);
        if found.len() > LIMIT {
            return None;
        }
        let ahead = plus(pos, toward);
        if !gives_way(table, map.block(ahead)?) {
            open.push(ahead);
        }
        let sides = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
        for side in sides.into_iter().filter(|side| *side != toward) {
            let beside = plus(pos, side);
            let Some(other) = map.block(beside).filter(|&other| sticks(state, other) && !gives_way(table, other)) else {
                continue;
            };
            if beside != piston && movable(table, other) && !table.state(other).is(flags::PUSH_ONLY) {
                open.push(beside);
            }
        }
    }
    Some(found)
}

fn movable(table: &BlockTable, state: u16) -> bool {
    let facts = table.state(state);
    // A piston moves as long as it is not extended itself.
    let piston = table.property(state, "extended") == Some("false");
    piston || !facts.is(flags::IMMOVABLE) && !facts.is(flags::BLOCK_ENTITY) && facts.hardness >= 0.0
}

#[cfg(test)]
mod tests {
    use crate::Chunk;

    use super::*;

    /// A row of blocks to the east of (0, 0, 0), with a second row above it.
    fn moved(rows: [&[u8]; 2]) -> Option<usize> {
        // Air, stone, slime, honey, obsidian, glazed terracotta, dandelion.
        let names = ["air", "stone", "slime_block", "honey_block", "obsidian", "white_glazed_terracotta", "dandelion"];
        let flags = [1, 0, 0, 0, 4096, 2048, 1024];
        let blocks: Vec<_> = names.iter().map(|n| format!(r#"["{n}",0.6,1,1,0,false,""]"#)).collect();
        let states = flags.iter().enumerate();
        let states: Vec<_> = states.map(|(i, f)| format!(r#"[{i},"",{f},0,0,0,0,0,0,1,1,"MODEL","",0,[]]"#)).collect();
        let json = format!(r#"{{"blocks":[{}],"states":[{}],"shapes":[[]]}}"#, blocks.join(","), states.join(","));
        let table = BlockTable::parse(&json).unwrap();
        let mut map = ChunkMap::new(0, 1);
        map.insert([0, 0], Chunk { sections: vec![Default::default()], ..Chunk::default() });
        map.insert([1, 0], Chunk { sections: vec![Default::default()], ..Chunk::default() });
        for (y, row) in rows.iter().enumerate() {
            for (x, block) in row.iter().enumerate() {
                map.set_block([x as i32 + 1, y as i32 + 5, 5], (*block).into());
            }
        }
        train(&map, &table, [1, 5, 5], [1, 0, 0], [0, 5, 5]).map(|t| t.len())
    }

    #[test]
    fn trains_follow_the_published_rules() {
        assert_eq!(moved([&[1; 12], &[]]), Some(12));
        assert_eq!(moved([&[1; 13], &[]]), None);
        assert_eq!(moved([&[1, 4], &[]]), None);
        assert_eq!(moved([&[1, 6, 1], &[]]), Some(1));
        assert_eq!(moved([&[2], &[1]]), Some(2), "slime takes its neighbours along");
        assert_eq!(moved([&[2], &[3]]), Some(1), "but not honey");
        assert_eq!(moved([&[2], &[4]]), Some(1), "nor what cannot move");
        assert_eq!(moved([&[2, 5], &[5]]), Some(2), "glazed terracotta is only pushed");
        assert_eq!(moved([&[2], &[2, 4]]), None, "the neighbour has to have room, too");
    }
}
