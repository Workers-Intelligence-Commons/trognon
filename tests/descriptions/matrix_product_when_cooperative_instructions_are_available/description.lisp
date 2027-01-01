(kernel
  (setting tile_rows 1 2 4 8)
  (setting tile_columns 1 2 4)
  (sizes rows right_rows columns terms together)
  (accept (= (floor (/ rows (* 16 tile_rows))) (/ rows (* 16 tile_rows))))
  (accept (= (floor (/ together (* 16 tile_rows))) (/ together (* 16 tile_rows))))
  (accept (= (floor (/ columns (* 16 tile_columns))) (/ columns (* 16 tile_columns))))
  (accept (= (floor (/ terms 16)) (/ terms 16)))
  ; The last row that it reads is in right.
  (accept (< (+ (* (floor (/ (- rows 1) together)) columns) (- columns 1)) right_rows))
  (groups (/ columns (* 16 tile_columns)) (/ rows (* 16 tile_rows)))
  (threads 64)
  (take left real_16 rows terms)
  (take right real_16 right_rows terms)
  (give result real_16
    (for (r rows) (c columns)
      (sum (k terms)
        (* (left r k)
           (right (+ (* (floor (/ r together)) columns) c) k))))))
