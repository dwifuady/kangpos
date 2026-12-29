#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod command_palette;
mod completion;
mod history_page;
mod image_viewer;
mod modals;
mod pdf_viewer;
mod request_pane;
mod response_pane;
mod script_completion;
mod settings_page;
mod studio;
mod templates_pane;
mod theme;
mod update_banner;
mod var_highlight;
mod workspaces_page;

use std::sync::Arc;

use gpui_kit::AppContext as _;
use gpui_kit::assets::AllAssets;
use kangpos_core::storage::DatabaseManager;
use kangpos_core::sync::SyncManager;
use studio_shell::window::mica_window_options;

use crate::studio::{KangPosView, bind_kangpos_keys};

fn main() {
    let db = Arc::new(
        DatabaseManager::open_default().expect("failed to initialize KangPos SQLite store"),
    );
    let saved_placement = db.load_window_placement();
    let sync_manager = Arc::new(SyncManager::new(Arc::clone(&db)));
    let tokio_rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to start Tokio runtime"),
    );

    gpui_kit::application()
        .with_assets(AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            bind_kangpos_keys(cx);

            let options = mica_window_options(saved_placement.as_ref(), cx);

            gpui_kit::open_window(options, cx, |window, cx| {
                window.set_window_title("KangPos");
                cx.new(|cx| {
                    KangPosView::new(
                        Arc::clone(&db),
                        Arc::clone(&sync_manager),
                        Arc::clone(&tokio_rt),
                        window,
                        cx,
                    )
                })
            })
            .expect("failed to open KangPos window");

            cx.activate(true);
        });
}
