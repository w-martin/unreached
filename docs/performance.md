# Performance

unreached is written in Rust. It parses files in parallel with ruff's parser, then builds and walks one
graph for the whole project.

Measured on an Apple M5 Pro (18 cores) on copies of installed packages, with the release build. For
unreached, the median of five runs; for the others, one run each, at the versions in the benchmark.
Wall-clock time, and peak memory (maximum resident set size):

| Package | Files | Lines | unreached | vulture 2.16 | skylos 5.8.0 |
|---|---|---|---|---|---|
| pandas | 1,440 | 710,322 | 0.37 s, 416 MB | 4.9 s, 108 MB | 182 s, 6,240 MB |
| scipy | 973 | 557,605 | 0.29 s, 294 MB | 3.8 s, 115 MB | 138 s, 3,599 MB |
| scikit-learn | 626 | 364,516 | 0.16 s, 174 MB | 1.9 s, 65 MB | 64 s, 2,073 MB |

Files and lines count `.py` files. unreached holds an index of every file at once, which is why it uses
more memory than vulture. These packages have no entry points, so they are checked as libraries; checked
as an application (`mode = "app"`), where everything must be reached from roots, pandas takes the same
0.36 s and 417 MB.
