use forja_storage::{Storage, default_db_path};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let db_path = default_db_path()?;
    let storage = Storage::open(&db_path).await?;
    let workspaces = storage.list_workspaces().await?;

    println!("Forja ADE — Parte 1.1 inicializada");
    println!("Base de datos SQLite: {}", db_path.display());
    println!("Workspaces registrados: {}", workspaces.len());
    Ok(())
}
