// result(row, column) = input(row, column) * scale(column) / root mean square of the row
//
// `begin`, then `add` for each piece of 256 numbers of the row, then `finish`,
// then `piece` for each piece. `width` is the length of the row and `floor` the
// small number added to the mean of its squares.
float $sum;

void $begin() { $sum = 0.0; }

void $add(uint row, uint column) {
    vec4 x = vec4($input_array[$input_after(row, column, gl_LocalInvocationIndex)]);
    $sum += dot(x, x);
}

void $finish() { $sum = inversesqrt(subgroupAdd($sum) / float($width) + $floor); }

void $piece(uint row, uint column) {
    vec4 x = vec4($input_array[$input_after(row, column, gl_LocalInvocationIndex)]) * $sum;
    $result_array[$result_after(row, column, gl_LocalInvocationIndex)] = f16vec4(x * vec4($scale_array[$scale_after(column, gl_LocalInvocationIndex)]));
}
