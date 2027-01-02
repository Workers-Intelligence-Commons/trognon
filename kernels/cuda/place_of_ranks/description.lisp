(kernel
  (sizes rows wanted terms)
  (groups wanted rows)
  (threads 256)
  (threads_as_one 32)
  (shared_bytes 32)
  (take ranks natural rows terms)
  (give result natural
    (for (r rows) (k wanted)
      (sum (n terms) (if (= (ranks r n) k) n 0)))))
