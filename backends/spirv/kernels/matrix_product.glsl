// result(row, column) = sum over `terms` of left(row, term) * right(term, column)
//
// One `tile` gives `rows` x `columns` blocks of 16 by 16 numbers, each number
// once. The left rows have to be whole and the right columns come packed: 16
// columns side by side, all their terms, then the next 16.
// Products of 16-bit numbers are added in 32 bits.
#define $Half(use) coopmat<float16_t, gl_ScopeSubgroup, 16, 16, use>
#define $Sum coopmat<float, gl_ScopeSubgroup, 16, 16, gl_MatrixUseAccumulator>

void $tile(uint row, uint column) {
    $Sum sum[$rows][$columns];
    [[unroll]] for (uint r = 0; r < $rows; r++)
        [[unroll]] for (uint c = 0; c < $columns; c++) sum[r][c] = $Sum(0.0);
    for (uint term = 0; term < $terms; term += 16) {
        $Half(gl_MatrixUseA) left[$rows];
        [[unroll]] for (uint r = 0; r < $rows; r++)
            coopMatLoad(left[r], $left_array, $left_at(row + 16 * r, term), $left_row, gl_CooperativeMatrixLayoutRowMajor);
        [[unroll]] for (uint c = 0; c < $columns; c++) {
            $Half(gl_MatrixUseB) right;
            coopMatLoad(right, $right_array, $right_at(term, column + 16 * c), $right_row, gl_CooperativeMatrixLayoutRowMajor);
            [[unroll]] for (uint r = 0; r < $rows; r++) sum[r][c] = coopMatMulAdd(left[r], right, sum[r][c]);
        }
    }
    [[unroll]] for (uint r = 0; r < $rows; r++)
        [[unroll]] for (uint c = 0; c < $columns; c++)
            coopMatStore($Half(gl_MatrixUseAccumulator)(sum[r][c]), $result_array, $result_at(row + 16 * r, column + 16 * c), $result_row, gl_CooperativeMatrixLayoutRowMajor);
}
