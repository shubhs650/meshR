//! Edges and triangles in rows by their lowest node, to find those that tetrahedra have in one pass over all of them. A look around each node
//! took half of the time on a model of a million tetrahedra.

/// What each row has is the rest of the nodes and the number of an edge or a triangle.
pub(crate) struct Rows<K> {
    /// Where the row of each node starts, and where the last one ends
    starts: Vec<u32>,
    entries: Vec<(K, u32)>,
}

impl<K: Copy + Default + PartialEq> Rows<K> {
    /// Rows for `count` things among so many nodes. `key` gives the lowest node of one and the others.
    pub(crate) fn new(nodes: usize, count: usize, key: impl Fn(u32) -> (u32, K)) -> Rows<K> {
        let mut starts = vec![0; nodes + 1];
        for number in 0..count as u32 {
            starts[key(number).0 as usize + 1] += 1;
        }
        for node in 0..nodes {
            starts[node + 1] += starts[node];
        }
        let mut ends = starts.clone();
        let mut entries = vec![(K::default(), 0); count];
        for number in 0..count as u32 {
            let (lowest, others) = key(number);
            let end = &mut ends[lowest as usize];
            entries[*end as usize] = (others, number);
            *end += 1;
        }
        Rows { starts, entries }
    }

    /// The numbers of all that have these nodes
    #[inline]
    pub(crate) fn of(&self, lowest: u32, others: K) -> impl Iterator<Item = u32> + '_ {
        let row = &self.entries[self.starts[lowest as usize] as usize..self.starts[lowest as usize + 1] as usize];
        row.iter().filter(move |entry| entry.0 == others).map(|entry| entry.1)
    }
}

/// The lowest node of a triangle, and the two others in turn
#[inline]
pub(crate) fn sorted([a, b, c]: [u32; 3]) -> (u32, [u32; 2]) {
    let (a, b) = if a < b { (a, b) } else { (b, a) };
    let (b, c) = if b < c { (b, c) } else { (c, b) };
    if a < b { (a, [b, c]) } else { (b, [a, c]) }
}
