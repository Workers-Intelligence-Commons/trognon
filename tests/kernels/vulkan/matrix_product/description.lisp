(kernel
  (setting height 1 4 16 32)
  (setting width 16 64 256)
  (sizes rows right_rows columns terms together)
  (accept (= (floor (/ rows height)) (/ rows height)))
  (accept (= (floor (/ together height)) (/ together height)))
  ; The last row that it reads is in right.
  (accept (< (+ (* (floor (/ (- rows 1) together)) columns) (- columns 1)) right_rows))
  (groups (floor (/ (+ columns (- width 1)) width)) (/ rows height))
  (threads 64)
  (threads_as_one 64)
  (take left real_32 rows terms)
  (take right real_32 right_rows terms)
  (give result real_32
    (for (r rows) (c columns)
      (sum (k terms)
        (* (left r k)
           (right (+ (* (floor (/ r together)) columns) c) k))))))
