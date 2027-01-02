(kernel
  (sizes rows pairs words)
  (groups rows)
  (threads 32)
  ; The last word that it reads is in packed.
  (accept (< (- (* (* rows pairs) 17) 1) words))
  (take packed natural words)
  ; Each block has 34 bytes, which are 2 for the whole block, then one for each of its 32 numbers.
  (give result natural
    (for (r rows) (n (* pairs 64))
      (let (block (+ (* r (* pairs 2)) (floor (/ n 32))))
        (let (byte (+ (* block 34) (+ 2 (- n (* 32 (floor (/ n 32)))))))
          (packed (floor (/ byte 4))))))))
