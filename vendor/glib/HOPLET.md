# Temporary GLib compatibility patch

The Linux Tauri stack requires GTK 3 and glib 0.18. This directory contains the build sources, manifest, tests, benchmarks and license from the crates.io glib 0.18.5 archive (SHA-256 `233daaf6e83ae6a12a52055f568f9d7cf4671dabb78ff9560ab6da230ce00ee5`).

The only source change backports [gtk-rs-core #1343](https://github.com/gtk-rs/gtk-rs-core/pull/1343) for [RUSTSEC-2024-0429](https://rustsec.org/advisories/RUSTSEC-2024-0429.html). In `src/variant_iter.rs`, the output pointer in `VariantStrIter::impl_get` is mutable and passed by mutable reference. Keep the upstream version visible to audit tools.

Remove this directory and the root Cargo patch when the desktop dependency tree uses glib 0.20 or later. Recheck the resolved tree and run the Linux Desktop iterator regression test.
