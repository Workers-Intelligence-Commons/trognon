(kernel
  (sizes rows streams width)
  (groups rows (floor (/ (+ width 255) 256)))
  (threads 64)
  (take stream real_32 (* rows streams) width)
  (take weight real_32 rows streams)
  (give result real_32
    (for (r rows) (c width)
      (sum (k streams)
        (* (weight r k) (stream (+ (* r streams) k) c))))))
