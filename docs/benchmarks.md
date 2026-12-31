# Benchmarks

Measured in the real app, with the repository of the [Rust language](https://github.com/rust-lang/rust) open: 65,717 files, on an Apple M1 with 8 cores and 16 GB, in version 26.7.4 of macOS.

| What | Median | Worst |
| --- | --- | --- |
| Open the app, with no project | 0.22 s | 0.23 s |
| Open the app with the repository, and list its changes | 0.72 s | 0.81 s |
| First results of a search in all the files | 36 ms | 39 ms |
| Search all the files to the end | 1.2 s | 2.3 s |
| First results of a search only in the files with `.rs` in the path | 37 ms | 39 ms |
| Search those files to the end | 0.7 s | 1.3 s |
| Memory with no project | 61 MB | 61 MB |
| Memory with the repository open, after two searches | 134 MB | 135 MB |

Measured on December 31, 2026, before version 0.15.0, with other apps open and the files already in the disk cache of the system. There were three rounds of five runs: the median is the one of the middle round, and the worst is of all of them. The two rows with no project are of one round. The words `.rs` leave 40,395 files.

What else the computer does changes the time to search all the files: some rounds took 1.2 s and others 2.1 s, with the same app. Version 0.14.0, measured in turns with this one, had the same times. The first time after the computer starts is slower. There is no index: each search reads the files again. With no project, 6 MB of the memory come from measuring: the app alone uses 55 MB. Windows and Linux were not measured.

To repeat it, on macOS, `packaging/bench.py` says how.
