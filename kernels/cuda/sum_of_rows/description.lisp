(kernel
  (sizes rows terms)
  (groups rows)
  (threads 256)
  (threads_as_one 32)
  (shared_bytes 32)
  (take input real_32 rows terms)
  (give result real_32
    (for (r rows) (sum (n terms) (input r n)))))
