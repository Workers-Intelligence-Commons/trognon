(kernel
  (sizes wanted width lines)
  (groups wanted)
  (threads 64)
  (take line natural wanted)
  (take input real_32 lines width)
  (give result real_32
    (for (i wanted) (j width) (input (line i) j))))
