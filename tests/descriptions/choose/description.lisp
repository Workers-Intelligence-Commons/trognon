(kernel
  (sizes rows width count_wanted)
  (groups rows)
  (threads 64)
  (shared_bytes 1024)
  (take input real_32 rows width)
  ; How many numbers of each row count.
  (take among natural rows)
  ; The places of the largest ones, in the order of the row. The first of two equal numbers counts as the larger one.
  (give places natural
    (for (r rows) (j count_wanted)
      (let (many (if (< (among r) width) (among r) width))
        (sum (p many)
          (if (< (sum (w many)
                   (if (= (input r p) (input r w)) (< w p) (< (input r p) (input r w))))
                 count_wanted)
              (if (= (sum (q many)
                       (if (< q p)
                           (< (sum (w many)
                                (if (= (input r q) (input r w)) (< w q) (< (input r q) (input r w))))
                              count_wanted)
                           0))
                     j)
                  p
                  0)
              0))))))
