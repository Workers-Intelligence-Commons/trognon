(kernel
  (sizes tokens rows terms)
  (groups rows tokens)
  (threads 256)
  (threads_as_one 32)
  (shared_bytes 32)
  (take left real_32 tokens terms)
  (take right real_32 rows terms)
  (give result real_32
    (for (t tokens) (r rows)
      (sum (n terms) (* (left t n) (right r n))))))
