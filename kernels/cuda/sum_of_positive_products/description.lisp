(kernel
  (setting held 4 16)
  (sizes tokens heads rows width)
  ; 32 threads share the numbers of a row, and each thread has room for held of them.
  (accept (< (floor (/ (+ width 31) 32)) (+ held 1)))
  (groups rows tokens)
  (threads 128)
  (threads_as_one 32)
  (shared_bytes 16)
  (take heads_of real_32 tokens heads width)
  (take rows_of real_32 rows width)
  (give result real_32
    (for (t tokens) (r rows)
      (sum (h heads)
        (let (product (sum (j width) (* (heads_of t h j) (rows_of r j))))
          (if (< 0 product) product 0))))))
