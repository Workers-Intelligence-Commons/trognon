(kernel
  (sizes tokens rows blocks words)
  ; The last word of the last row is in weights.
  (accept (< (floor (/ (- (* (* rows blocks) 210) 1) 4)) words))
  (groups rows tokens)
  (threads 32)
  (threads_as_one 32)
  (shared_bytes 1920)
  (take left real_32 tokens (* blocks 256))
  ; The blocks Q6_K of ggml, of 210 bytes for 256 numbers.
  (take weights natural words)
  (known powers natural 1 256 65536 16777216)
  (known twos natural 1 4 16 64)
  ; What the digits of a binary16, taken as a whole number, are multiplied by for each exponent e. It is 2 to the power e - 25, and 2
  ; to the power -24 when e is 0.
  (known units real_32 0.000000059604644775390625 0.000000059604644775390625 0.00000011920928955078125 0.0000002384185791015625 0.000000476837158203125 0.00000095367431640625 0.0000019073486328125 0.000003814697265625 0.00000762939453125 0.0000152587890625 0.000030517578125 0.00006103515625 0.0001220703125 0.000244140625 0.00048828125 0.0009765625 0.001953125 0.00390625 0.0078125 0.015625 0.03125 0.0625 0.125 0.25 0.5 1 2 4 8 16 32 64)
  (give result real_32
    (for (t tokens) (r rows)
      (sum (n (* blocks 256))
        (* (left t n)
          (let (start (* (+ (* r blocks) (floor (/ n 256))) 210))
          (let (i (- n (* 256 (floor (/ n 256)))))
          (let (side (floor (/ i 128)))
          (let (inside (- i (* 128 (floor (/ i 128)))))
          ; The unit of the scales, in binary16.
          (let (unit_low_at (+ start 208))
          (let (unit_low_up (floor (/ (weights (floor (/ unit_low_at 4))) (powers (- unit_low_at (* 4 (floor (/ unit_low_at 4))))))))
          (let (unit_low (- unit_low_up (* 256 (floor (/ unit_low_up 256)))))
          (let (unit_high_at (+ unit_low_at 1))
          (let (unit_high_up (floor (/ (weights (floor (/ unit_high_at 4))) (powers (- unit_high_at (* 4 (floor (/ unit_high_at 4))))))))
          (let (unit_high (- unit_high_up (* 256 (floor (/ unit_high_up 256)))))
          (let (unit_power (- (floor (/ unit_high 4)) (* 32 (floor (/ (floor (/ unit_high 4)) 32)))))
          (let (unit_digits (+ (* (- unit_high (* 4 (floor (/ unit_high 4)))) 256) unit_low))
          (let (unit_size (* (if (= unit_power 0) unit_digits (+ unit_digits 1024)) (units unit_power)))
          (let (unit (if (< unit_high 128) unit_size (- 0 unit_size)))
          ; The scale of 16 numbers, with a sign.
          (let (scale_at (+ start (+ 192 (floor (/ i 16)))))
          (let (scale_up (floor (/ (weights (floor (/ scale_at 4))) (powers (- scale_at (* 4 (floor (/ scale_at 4))))))))
          (let (scale (- scale_up (* 256 (floor (/ scale_up 256)))))
          ; The 4 lowest bits of the number.
          (let (two_at (+ start (+ (* side 64) (- inside (* 64 (floor (/ inside 64)))))))
          (let (two_up (floor (/ (weights (floor (/ two_at 4))) (powers (- two_at (* 4 (floor (/ two_at 4))))))))
          (let (two (- two_up (* 256 (floor (/ two_up 256)))))
          (let (low (if (< inside 64) (- two (* 16 (floor (/ two 16)))) (floor (/ two 16))))
          ; Its 2 highest bits.
          (let (four_at (+ start (+ 128 (+ (* side 32) (- i (* 32 (floor (/ i 32))))))))
          (let (four_up (floor (/ (weights (floor (/ four_at 4))) (powers (- four_at (* 4 (floor (/ four_at 4))))))))
          (let (four (- four_up (* 256 (floor (/ four_up 256)))))
          (let (high (- (floor (/ four (twos (floor (/ inside 32))))) (* 4 (floor (/ (floor (/ four (twos (floor (/ inside 32))))) 4)))))
          (* (* unit (if (< scale 128) scale (- scale 256))) (- (+ low (* 16 high)) 32))))))))))))))))))))))))))))))))
