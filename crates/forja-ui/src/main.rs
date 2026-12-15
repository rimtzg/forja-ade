mod grid;

use forja_storage::{Storage, default_db_path};
use gpui_kit::*;
use grid::TilingGridView;
use std::sync::Arc;

fn main() -> anyhow::Result<()> {
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    let db_path = default_db_path()?;

    let (storage, workspace_id, workspace_name, layout) = runtime.block_on(async {
        let storage = Storage::open(&db_path).await?;
        let workspace_id = "default".to_string();
        let workspace_name = "Forja ADE Workspace".to_string();

        let layout = match storage.get_workspace(&workspace_id).await? {
            Some(record) => record.layout,
            None => {
                let default_layout = TilingGridView::default_demo_layout(&workspace_name);
                storage
                    .upsert_workspace(
                        &workspace_id,
                        &workspace_name,
                        ".forja/workspace.json",
                        &default_layout,
                    )
                    .await?;
                default_layout
            }
        };

        anyhow::Ok((storage, workspace_id, workspace_name, layout))
    })?;

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);

            let storage = storage.clone();
            let runtime = runtime.clone();
            let db_path = db_path.clone();
            let workspace_id = workspace_id.clone();
            let workspace_name = workspace_name.clone();
            let layout = layout.clone();

            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(1280.0), px(800.0)),
                        cx,
                    ))),
                    ..WindowOptions::default()
                },
                cx,
                move |_, cx| {
                    cx.new(|_| {
                        TilingGridView::new(
                            workspace_id,
                            workspace_name,
                            db_path,
                            layout,
                            storage,
                            runtime,
                        )
                    })
                },
            )
            .detach_and_log_err(cx);
        });

    Ok(())
}
