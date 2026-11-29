# Dropping a `load_untyped` handle mid-load leaves the typed asset loading forever

A reproduction of a `bevy_asset` bug: an asset loaded with `load_untyped` and then with
`load` never finishes loading once the `Handle<LoadedUntypedAsset>` is dropped, although
the typed handle is kept.

## Running it

```sh
cargo run                    # Bevy 0.20.1: exits with 2, the asset stays loading
KEEP_UNTYPED=1 cargo run     # control: the untyped handle is kept, and the asset loads (exit 0)
```

To run the same source against Bevy's `main` branch:

```sh
cd main && cargo run
```

`main/Cargo.toml` takes Bevy from Git at `5c485c424` (2026-11-26), the commit it was
tested on; change its `rev` to test another commit.

The first run writes the test images to `target/repro-assets`. A run exits after at most
5 seconds.
