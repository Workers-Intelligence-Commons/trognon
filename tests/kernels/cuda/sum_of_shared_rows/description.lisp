(kernel
  (sizes heads rows kept width readers)
  ; The last row that it reads is in right.
  (accept (< (floor (/ (- heads 1) readers)) kept))
  (groups (floor (/ (+ width 63) 64)) heads)
  (threads 64)
  (take left real_32 heads width)
  (take right real_32 rows kept width)
  (give result real_32
    (for (h heads) (i width)
      (sum (r rows)
        (* (left h i) (right r (floor (/ h readers)) i))))))
