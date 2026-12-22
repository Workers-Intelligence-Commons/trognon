// result(row, column) = sum over `streams` of weight(row, stream) * stream(row, stream, column)
//
// One `piece` gives 256 numbers of a row, four for each thread.
void $piece(uint row, uint column) {
    vec4 sum = vec4(0.0);
    [[unroll]] for (uint s = 0; s < $streams; s++)
        sum += $weight_array[$weight_at(row, s)] * vec4($stream_array[$stream_after(row, s, column, gl_LocalInvocationIndex)]);
    $result_array[$result_after(row, column, gl_LocalInvocationIndex)] = f16vec4(sum);
}
