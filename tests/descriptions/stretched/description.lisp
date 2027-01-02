(kernel
  (sizes count steps)
  ; The last step that it reads is in input.
  (accept (if (< 5 count) (< (floor (/ (- count 1) 4)) steps) 1))
  (groups (floor (/ (+ count 3) 4)))
  (threads 4)
  (take input real_32 steps)
  (give result real_32
    (for (n count)
      (if (< n 5) 0 (input (floor (/ n 4)))))))
