//! Dropping the handle from `AssetServer::load_untyped` while the asset loads
//! cancels the load, and a typed handle to the same asset then stays in
//! `LoadState::Loading` forever.
//!
//! `load_untyped` spawns a task that runs the asset's loader itself. When the
//! typed `load` comes after that task started, it doesn't start a load of its
//! own, so the typed asset depends on the untyped load's task. Dropping the
//! `Handle<LoadedUntypedAsset>` cancels that task, and nothing completes or
//! fails the typed asset.
//!
//! `bevy_asset_loader`'s `App::init_collection` does exactly this: it calls
//! `load_untyped` for each asset, drops the handles, then calls `load`.
//!
//! `cargo run` exits with 0 when the asset loaded, or prints its load state and
//! exits with 2 when it is still loading after `TIMEOUT`. With `KEEP_UNTYPED`
//! set, the untyped handle is kept, and the asset loads.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext, LoadedUntypedAsset};
use bevy::image::{CompressedImageFormats, ImageLoader};
use bevy::prelude::*;

/// How many images the `.pages` asset loads, so that it is still loading when
/// the untyped handle's drop is processed.
const PAGES: usize = 200;
/// How long the asset may take to load before the process reports a hang.
const TIMEOUT: Duration = Duration::from_secs(5);

fn assets_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("repro-assets")
}

/// The images a `.pages` file lists, loaded with `load_value`.
#[derive(Asset, TypePath)]
struct Pages(#[expect(dead_code, reason = "only loaded")] Vec<Image>);

#[derive(TypePath)]
struct PagesLoader;

impl AssetLoader for PagesLoader {
    type Asset = Pages;
    type Settings = ();
    type Error = std::io::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        load_context: &mut LoadContext<'_>,
    ) -> Result<Pages, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let listing = String::from_utf8(bytes).map_err(std::io::Error::other)?;

        let mut images = Vec::new();
        for path in listing.lines() {
            let image = load_context
                .load_builder()
                .load_value::<Image>(path.to_owned())
                .await
                .map_err(std::io::Error::other)?
                .take();
            images.push(image);
        }
        Ok(Pages(images))
    }

    fn extensions(&self) -> &[&str] {
        &["pages"]
    }
}

/// Writes `asset.pages`, listing `PAGES` 256×256 images of noise.
fn generate_assets() {
    let dir = assets_dir();
    if dir.join("asset.pages").exists() {
        return;
    }
    std::fs::create_dir_all(&dir).unwrap();
    let mut seed = 0x2545_f491_u32;
    let mut listing = String::new();
    for page in 0..PAGES {
        let image = image::RgbaImage::from_fn(256, 256, |_, _| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            image::Rgba(seed.to_le_bytes())
        });
        let file = format!("page_{page:03}.png");
        image.save(dir.join(&file)).unwrap();
        listing.push_str(&file);
        listing.push('\n');
    }
    std::fs::write(dir.join("asset.pages"), listing).unwrap();
}

#[derive(Resource)]
struct Loading {
    typed: Handle<Pages>,
    started: Instant,
}

fn start_loading(mut commands: Commands, asset_server: Res<AssetServer>) {
    let untyped: Handle<LoadedUntypedAsset> =
        asset_server.load_builder().load_untyped("asset.pages");
    // Let the untyped load's task start the loader before the typed load is
    // requested. Without this, the two race, and the hang happens when the IO
    // task pool wins.
    std::thread::sleep(Duration::from_millis(100));
    let typed = asset_server.load::<Pages>("asset.pages");
    if std::env::var_os("KEEP_UNTYPED").is_some() {
        commands.insert_resource(KeptUntyped(untyped));
    } else {
        drop(untyped);
    }

    commands.insert_resource(Loading {
        typed,
        started: Instant::now(),
    });
}

/// With `KEEP_UNTYPED` set, keeps the untyped handle alive, and the asset
/// loads.
#[derive(Resource)]
struct KeptUntyped(#[expect(dead_code, reason = "only kept alive")] Handle<LoadedUntypedAsset>);

fn check_loading(
    loading: Res<Loading>,
    asset_server: Res<AssetServer>,
    mut exit: MessageWriter<AppExit>,
) {
    let states = asset_server.get_load_states(&loading.typed);
    if asset_server.is_loaded(&loading.typed) {
        println!("loaded in {:?}", loading.started.elapsed());
        exit.write(AppExit::Success);
    } else if loading.started.elapsed() > TIMEOUT {
        println!(
            "still not loaded after {TIMEOUT:?}, with a strong typed handle held. Load states \
             (asset, dependencies, recursive dependencies): {states:?}"
        );
        exit.write(AppExit::from_code(2));
    }
}

fn main() -> AppExit {
    generate_assets();

    App::new()
        .add_plugins((
            MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_secs_f64(
                1.0 / 60.0,
            ))),
            AssetPlugin {
                file_path: assets_dir().to_string_lossy().into_owned(),
                ..default()
            },
            ImagePlugin::default(),
        ))
        .register_asset_loader(ImageLoader::new(CompressedImageFormats::empty()))
        .init_asset::<Pages>()
        .register_asset_loader(PagesLoader)
        .add_systems(Startup, start_loading)
        .add_systems(Update, check_loading)
        .run()
}
