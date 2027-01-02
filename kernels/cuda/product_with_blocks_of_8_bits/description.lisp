(kernel
  (sizes tokens rows pairs words)
  (groups rows tokens)
  (threads 32)
  (threads_as_one 32)
  (shared_bytes 2304)
  (take left real_32 tokens (* (* pairs 2) 32))
  ; The row of the weights for each number of the result.
  (take row natural tokens rows)
  ; The blocks Q8_0 of ggml, of 34 bytes for 32 numbers.
  (take weights natural words)
  (known powers natural 1 256 65536 16777216)
  ; What the digits of a binary16, taken as a whole number, are multiplied by for each exponent e. It is 2 to the power e - 25, and 2
  ; to the power -24 when e is 0.
  (known units real_32 0.000000059604644775390625 0.000000059604644775390625 0.00000011920928955078125 0.0000002384185791015625 0.000000476837158203125 0.00000095367431640625 0.0000019073486328125 0.000003814697265625 0.00000762939453125 0.0000152587890625 0.000030517578125 0.00006103515625 0.0001220703125 0.000244140625 0.00048828125 0.0009765625 0.001953125 0.00390625 0.0078125 0.015625 0.03125 0.0625 0.125 0.25 0.5 1 2 4 8 16 32 64)
  (give result real_32
    (for (t tokens) (r rows)
      (sum (n (* (* pairs 2) 32))
        (* (left t n)
          (let (start (* (+ (* (row t r) (* pairs 2)) (floor (/ n 32))) 34))
          (let (i (- n (* 32 (floor (/ n 32)))))
          ; The unit of the block, in binary16.
          (let (unit_low_at start)
          (let (unit_low_up (floor (/ (weights (floor (/ unit_low_at 4))) (powers (- unit_low_at (* 4 (floor (/ unit_low_at 4))))))))
          (let (unit_low (- unit_low_up (* 256 (floor (/ unit_low_up 256)))))
          (let (unit_high_at (+ unit_low_at 1))
          (let (unit_high_up (floor (/ (weights (floor (/ unit_high_at 4))) (powers (- unit_high_at (* 4 (floor (/ unit_high_at 4))))))))
          (let (unit_high (- unit_high_up (* 256 (floor (/ unit_high_up 256)))))
          (let (unit_power (- (floor (/ unit_high 4)) (* 32 (floor (/ (floor (/ unit_high 4)) 32)))))
          (let (unit_digits (+ (* (- unit_high (* 4 (floor (/ unit_high 4)))) 256) unit_low))
          (let (unit_size (* (if (= unit_power 0) unit_digits (+ unit_digits 1024)) (units unit_power)))
          (let (unit (if (< unit_high 128) unit_size (- 0 unit_size)))
          ; The number, with a sign.
          (let (digit_at (+ start (+ 2 i)))
          (let (digit_up (floor (/ (weights (floor (/ digit_at 4))) (powers (- digit_at (* 4 (floor (/ digit_at 4))))))))
          (let (digit (- digit_up (* 256 (floor (/ digit_up 256)))))
          (* unit (if (< digit 128) digit (- digit 256)))))))))))))))))))))))
