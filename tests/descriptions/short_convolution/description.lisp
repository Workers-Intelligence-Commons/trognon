(kernel
  (sizes rows width taps)
  (groups (floor (/ (+ width 255) 256)))
  (threads 64)
  (take input real_32 rows width)
  (take weight real_32 taps width)
  ; The rows of the runs before.
  (change before real_32
    (for (j (- taps 1)) (c width)
      (if (< (+ rows j) (- taps 1))
          (before (+ rows j) c)
          (input (- (+ rows j) (- taps 1)) c))))
  (give result real_32
    (for (r rows) (c width)
      (sum (k taps)
        (* (weight k c)
           (if (< (+ r k) (- taps 1))
               (before (+ r k) c)
               (input (- (+ r k) (- taps 1)) c)))))))
