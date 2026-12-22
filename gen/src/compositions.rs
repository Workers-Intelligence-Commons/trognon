//! Compositions the generator can write so far: a matrix product that gives the
//! queries, keys and values of linear attention, and linear attention itself,
//! one after the other or joined in one kernel.

/// Values of a head, which is also the number of threads that share its state.
pub const VALUES: u32 = 64;

/// The sizes of one layer. `tokens` and `terms` are multiples of 16, `key` too.
#[derive(Debug, Clone, Copy)]
pub struct Layer {
    pub tokens: u32,
    pub terms: u32,
    pub heads: u32,
    pub key: u32,
    pub corrections: u32,
}

/// A way to calculate the product, tile by tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tile {
    /// With the matrix instructions, by blocks of 16 tokens and 16 results.
    Matrix { rows: u32, columns: u32 },
    /// Without them: this number of tokens, and 64 results.
    Plain { rows: u32 },
}

impl Tile {
    /// Tokens and results of one tile.
    fn size(self) -> (u32, u32) {
        match self {
            Tile::Matrix { rows, columns } => (16 * rows, 16 * columns),
            Tile::Plain { rows } => (rows, 64),
        }
    }
}

impl Layer {
    /// Numbers one head takes from the product: a query, then keys, then values.
    pub fn per_head(&self) -> u32 {
        self.key + self.corrections * (self.key + VALUES)
    }

    pub fn results(&self) -> u32 {
        self.heads * self.per_head()
    }

    pub fn fits(&self, tile: Tile) -> bool {
        self.tokens % tile.size().0 == 0 && self.per_head() % tile.size().1 == 0
    }

    fn product(&self, tile: Tile) -> String {
        let Layer { terms, .. } = self;
        let brick = match tile {
            Tile::Matrix { rows, columns } => {
                format!("matrix_product terms={terms} rows={rows} columns={columns}")
            }
            Tile::Plain { rows } => format!("matrix_product_plain terms={terms} rows={rows}"),
        };
        format!(
            "brick product {brick}
memory input half4 {terms}
memory weights half4 16
product.left(row, term) = input[row, term]
product.right(term, column) = weights[column / 16 * {terms} + term, column % 16]
"
        )
    }

    /// `token` and `start` say where the numbers of a head begin in `mixed`.
    fn attention(&self, token: &str, start: &str) -> String {
        let Layer {
            heads,
            key,
            corrections,
            ..
        } = self;
        let (keys, values) = (key, key + corrections * key);
        let strengths = heads * corrections;
        format!(
            "brick attention linear_attention key={key} corrections={corrections}
memory keep single {heads}
memory strength single {strengths}
memory state single {key}
memory result half {results}
attention.queries(token, i) = mixed[{token}, {start} + i]
attention.keys(token, c, i) = mixed[{token}, {start} + {keys} + c * {key} + i]
attention.values(token, c, i) = mixed[{token}, {start} + {values} + c * {VALUES} + i]
attention.keep(token) = keep[token, head]
attention.strength(token, c) = strength[token, head * {corrections} + c]
attention.memory(value, i) = state[head * {VALUES} + value, i]
attention.result(token, value) = result[token, head * {VALUES} + value]
groups head {heads}
",
            results = heads * VALUES,
        )
    }

    /// Buffers: input, weights, mixed.
    pub fn product_alone(&self, tile: Tile) -> String {
        let (rows, columns) = tile.size();
        format!(
            "{product}memory mixed half4 {results}
product.result(row, column) = mixed[row, column]
groups across {across} down {down}
product.tile down * {rows}, across * {columns}
",
            product = self.product(tile),
            results = self.results(),
            across = self.results() / columns,
            down = self.tokens / rows,
        )
    }

    /// Buffers: mixed, keep, strength, state, result.
    pub fn attention_alone(&self) -> String {
        format!(
            "memory mixed half4 {results}
{attention}attention.begin
each token 0 {tokens} 1
    attention.token token
end
attention.finish
",
            results = self.results(),
            attention = self.attention("token", &format!("head * {}", self.per_head())),
            tokens = self.tokens,
        )
    }

    /// Buffers: input, weights, keep, strength, state, result.
    pub fn joined(&self, tile: Tile) -> String {
        let (rows, columns) = tile.size();
        let per_head = self.per_head();
        format!(
            "{product}here mixed half4 {per_head} x {rows}
product.result(row, column) = mixed[row - first, column - head * {per_head}]
{attention}attention.begin
each first 0 {tokens} {rows}
    each column 0 {per_head} {columns}
        product.tile first, head * {per_head} + column
    end
    wait
    each row 0 {rows} 1
        attention.token first + row
    end
    wait
end
attention.finish
",
            product = self.product(tile),
            attention = self.attention("token - first", "0"),
            tokens = self.tokens,
        )
    }
}
