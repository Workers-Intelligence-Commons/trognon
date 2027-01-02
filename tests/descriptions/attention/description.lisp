(kernel
  (setting sharing 1 4 16)
  (setting heads_of_group 1 4)
  (setting at_once 1 8)
  (sizes tokens heads key value rows cache_rows readers)
  ; The last row that it reads is in keys and in values.
  (accept (< (+ (* (floor (/ (- tokens 1) readers)) rows) (- rows 1)) cache_rows))
  (groups (floor (/ (+ heads (- heads_of_group 1)) heads_of_group)) tokens)
  (threads 64)
  (shared_bytes 256)
  (take queries real_32 tokens (* heads key))
  (take keys real_32 cache_rows key)
  (take values real_32 cache_rows value)
  ; How many rows each token looks at.
  (take among natural tokens)
  (give result real_32
    (for (t tokens) ((h heads) (j value))
      (let (many (if (< (among t) rows) (among t) rows))
        (let (first (* (floor (/ t readers)) rows))
          (let (largest
                 (recursion (m many) (top (/ -1 0))
                   (let (score (sum (i key) (* (queries t (+ (* h key) i)) (keys (+ first m) i))))
                     (if (< top score) score top))))
            (/ (sum (k many)
                 (* (exp (- (sum (i key) (* (queries t (+ (* h key) i)) (keys (+ first k) i))) largest))
                    (values (+ first k) j)))
               (sum (k many)
                 (exp (- (sum (i key) (* (queries t (+ (* h key) i)) (keys (+ first k) i))) largest))))))))))
