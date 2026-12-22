// result(row, column) = sum over `terms` of left(row, term) * right(term, column)
//
// The same calculation as matrix_product, without the matrix instructions of
// the card: it is exact when no sum needs rounding. One `tile` gives `rows`
// rows of 64 numbers, one column for each thread. Same packing of the right side.
void $tile(uint row, uint column) {
    uint mine = column + gl_LocalInvocationIndex;
    float sum[$rows];
    [[unroll]] for (uint r = 0; r < $rows; r++) sum[r] = 0.0;
    for (uint term = 0; term < $terms; term += 4) {
        vec4 right;
        [[unroll]] for (uint e = 0; e < 4; e++) right[e] = float($right_array[$right_at(term + e, mine)][mine % 4]);
        [[unroll]] for (uint r = 0; r < $rows; r++) {
            vec4 left = vec4($left_array[$left_at(row + r, term)]);
            [[unroll]] for (uint e = 0; e < 4; e++) sum[r] = fma(left[e], right[e], sum[r]);
        }
    }
    [[unroll]] for (uint r = 0; r < $rows; r++)
        $result_array[$result_at(row + r, mine)][mine % 4] = float16_t(sum[r]);
}
