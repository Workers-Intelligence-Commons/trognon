(kernel
  (sizes blocks)
  (groups blocks)
  (threads 8)
  (take packed natural (* blocks 2))
  (known powers natural 1 16 256 4096 65536 1048576 16777216 268435456)
  (give result natural
    (for (n (* blocks 8))
      (let (block (floor (/ n 8)))
        (let (shifted (floor (/ (packed (* 2 block)) (powers (- n (* 8 block))))))
          (let (more (packed (+ (* 2 block) 1)))
            (+ (- shifted (* 16 (floor (/ shifted 16))))
               (- more (* 256 (floor (/ more 256)))))))))))
