// The state of one head replaces its earlier tokens. Each token fades the
// state, corrects it `corrections` times, then reads it with its query.
//
// Every thread keeps one row of the state, the one of its value, so a head
// takes 64 values. `key` is the width of keys and queries, a multiple of 4.
// `begin` takes the state from memory and `finish` puts it back. In between,
// `token` has to be called for each token in order.
vec4 $state[$key / 4];

void $begin() {
    [[unroll]] for (uint i = 0; i < $key / 4; i++)
        [[unroll]] for (uint e = 0; e < 4; e++)
            $state[i][e] = $memory_array[$memory_at(gl_LocalInvocationIndex, 4 * i + e)];
}

void $token(uint token) {
    float keep = $keep_array[$keep_at(token)];
    [[unroll]] for (uint c = 0; c < $corrections; c++) {
        vec4 key[$key / 4];
        float known = 0.0;
        [[unroll]] for (uint i = 0; i < $key / 4; i++) {
            key[i] = vec4($keys_array[$keys_at(token, c, 4 * i)]);
            if (c == 0) $state[i] *= keep;
            known += dot($state[i], key[i]);
        }
        float value = float($values_array[$values_at(token, c, gl_LocalInvocationIndex)][gl_LocalInvocationIndex % 4]);
        float missing = $strength_array[$strength_at(token, c)] * (value - known);
        [[unroll]] for (uint i = 0; i < $key / 4; i++) $state[i] += missing * key[i];
    }
    float result = 0.0;
    [[unroll]] for (uint i = 0; i < $key / 4; i++)
        result += dot($state[i], vec4($queries_array[$queries_at(token, 4 * i)]));
    $result_array[$result_at(token, gl_LocalInvocationIndex)] = float16_t(result);
}

void $finish() {
    [[unroll]] for (uint i = 0; i < $key / 4; i++)
        [[unroll]] for (uint e = 0; e < 4; e++)
            $memory_array[$memory_at(gl_LocalInvocationIndex, 4 * i + e)] = $state[i][e];
}
