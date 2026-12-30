# Benchmarks

Measured in the real app, with the repository of the [Rust language](https://github.com/rust-lang/rust) open: 65,717 files, on an Apple M1 with 8 cores and 16 GB, in version 26.7 of macOS.

| What | Median | Worst |
| --- | --- | --- |
| Open the app, with no project | 0.21 s | 0.22 s |
| Open the app with the repository, and list its changes | 0.63 s | 0.64 s |
| First results of a search in all the files | 35 ms | 35 ms |
| Search all the files to the end | 1.8 s | 1.8 s |
| Memory with no project | 61 MB | 61 MB |
| Memory with the repository open, after two searches | 135 MB | 136 MB |

Five runs of version 0.10.0, on December 28, 2026, with other apps open and the files already in the disk cache of the system. The first time after the computer starts is slower. There is no index: each search reads the files again. With no project, 6 MB of the memory come from measuring: the app alone uses 55 MB. Windows and Linux were not measured.

To repeat it, on macOS, `packaging/bench.py` says how.
