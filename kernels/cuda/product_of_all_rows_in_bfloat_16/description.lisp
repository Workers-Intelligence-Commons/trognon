(kernel
  (sizes tokens rows pairs)
  (groups rows tokens)
  (threads 256)
  (threads_as_one 32)
  (shared_bytes 32)
  (take left real_32 tokens (* pairs 2))
  (take right bfloat_16 rows (* pairs 2))
  (give result real_32
    (for (t tokens) (r rows)
      (sum (n (* pairs 2)) (* (left t n) (right r n))))))
