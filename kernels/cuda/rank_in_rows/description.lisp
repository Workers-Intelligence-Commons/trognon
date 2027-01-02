(kernel
  (sizes rows terms)
  (groups (floor (/ (+ terms 255) 256)) rows)
  (threads 256)
  (shared_bytes 1024)
  (take input real_32 rows terms)
  ; How many numbers of the row are larger. The first of two equal numbers counts as the larger one.
  (give result natural
    (for (r rows) (i terms)
      (sum (j terms)
        (if (= i j)
            0
            (if (= (input r i) (input r j)) (< j i) (< (input r i) (input r j))))))))
