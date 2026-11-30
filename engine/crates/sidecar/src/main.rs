//! The engine as a program of its own (the editor also runs its own binary as the engine, with
//! `--engine`). See the library for the protocol.

fn main() {
    sidecar::run();
}
