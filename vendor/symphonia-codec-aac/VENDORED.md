# symphonia-codec-aac 0.5.5, vendored with one fix

This is the `symphonia-codec-aac` crate 0.5.5 from crates.io (MPL-2.0, https://github.com/pdeljanov/Symphonia), used through
`[patch.crates-io]` in the workspace's Cargo.toml. Its files stay under the MPL-2.0.

The change is in `src/adts.rs` (`approximate_frame_count`). The bytes left after the start of the AAC data had that start taken
off a second time. With the data about halfway into a file the step between the sample points became 0, and `step_by(0)`
panics, which ends the program. The step is now a quarter of what is left, at least 1, and the points lie in the rest of the
file. `rf-convert`'s test `aac_data_halfway_into_a_tiny_file_is_an_error_not_a_panic` holds it.

Symphonia 0.6 does not have the fault. Drop this folder and its line in Cargo.toml when rf-convert and filmcraft-codecs are on it.
