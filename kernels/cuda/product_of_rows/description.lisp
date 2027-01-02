(kernel
  (sizes tokens rows terms right_rows)
  (groups rows tokens)
  (threads 256)
  (threads_as_one 32)
  (shared_bytes 32)
  (take left real_32 tokens terms)
  ; The row of right for each number of the result.
  (take row natural tokens rows)
  (take right real_32 right_rows terms)
  (give result real_32
    (for (t tokens) (r rows)
      (sum (n terms) (* (left t n) (right (row t r) n))))))
