//! Herramientas locales integradas (terminal PTY, orquestador de procesos, Miller Columns, navegador CDP, REST, Git, Docker, BD) para Forja ADE.

pub mod cdp;
pub mod database;
pub mod docker;
pub mod files;
pub mod git;
pub mod media;
pub mod mobile;
pub mod mongodb;
pub mod process;
pub mod pty;
pub mod rest;

pub use cdp::{
    CdpConsoleEntry, CdpController, CdpNetworkEntry, CdpSessionSnapshot, CdpTarget,
};
pub use database::{
    AlterTableColumnSpec, ColumnDefaultSpec, CreateTableColumnSpec, CreateTableSpec,
    DbPoolManager, DbQueryResult, DbTable, ExistingTableColumn, TableDestructiveAction,
    TableColumnFilterCategory, TableFilterColumn, TableFilterOperator, TableFilterSpec,
    TableSortDirection,
    apply_sql_pagination, build_alter_table_sql, build_create_table_sql, build_delete_row_sql,
    build_filtered_table_select_sql, build_insert_row_sql, build_sql_count_query,
    build_table_action_sql, build_table_select_sql, build_table_query_sql, build_update_row_sql,
    is_default_table_select_sql, is_read_only_sql, parse_table_select_filters,
    list_connection_tables, list_postgres_databases, list_postgres_schemas, list_postgres_tables,
    list_postgres_tables_in_db, list_tables, postgres_uri_database_name, postgres_uri_has_database,
    run_connection_query, run_connection_query_in_db, run_postgres_query,
    run_postgres_query_in_db, run_query,
};
pub use docker::{
    DockerContainer, DockerImage, DockerSnapshot, container_action, container_logs,
    forja_container_name, inspect_docker, list_docker_networks, list_docker_volumes,
    parse_containers_ndjson, parse_images_ndjson, run_configured_service,
    stop_and_remove_container, stop_containers_sync, start_docker_daemon,
};
pub use files::{
    FileEntry, FileTreeRow, MillerColumn, build_miller_columns, build_miller_columns_with_options,
    build_multi_root_file_tree, build_multi_root_miller_columns,
    build_multi_root_miller_columns_with_options, collect_workspace_files, create_directory_in,
    create_file_in, delete_file, filter_ranked_matches, quote_shell_path, resolve_multi_root_path,
    to_virtual_miller_path,
};
pub use git::{
    GitBranchEntry, GitCommitEntry, GitFileChange, GitRepoSnapshot, checkout_branch, clone_repo,
    commit_file_diff, commit_files, commit_staged, create_branch, derive_repo_name_from_url,
    file_diff, init_repo, inspect_repo, open_existing_repo, pull_repo, push_repo,
    squash_and_merge, stage_all, stage_file, unstage_file,
};
pub use media::{
    MediaKind, MediaMetadata, classify_media_path, estimate_pdf_pages, format_byte_size,
    inspect_media_file, open_in_system_viewer, render_pdf_page_to_png,
};
pub use mobile::{
    MobileDevice, MobilePlatform, MobileSnapshot, boot_device, capture_device_logs,
    capture_screenshot, inspect_mobile_devices, parse_android_avds_and_devices,
    parse_ios_simctl_json, shutdown_device,
};
pub use mongodb::{
    MongoDocumentItem, MongoEditFieldSpec, MongoFieldType, MongoFilterCondition,
    MongoFilterOperator, MongoFindSpec, MongoLogicalCombinator, MongoQueryResult,
    MongoSortDirection, MongoSortSpec, MongoValue, build_extjson_from_field_tree,
    build_extjson_from_fields, build_mongo_filter_doc, build_mongo_projection_doc,
    build_mongo_sort_doc, format_mongo_datetime, format_mongo_id_display,
    mongo_uri_database_name, mongo_value_to_extjson, parse_extjson_bson, parse_extjson_document,
    parse_mongo_scalar_value,
};
pub use process::{ProcessOrchestrator, ProcessSnapshot, ProcessStatus};
pub use pty::{
    AnsiStyle, PtyManager, PtySession, StyledLine, StyledSpan, StyledTerminalView,
    TerminalGitInfo, detect_git_info, parse_ansi_lines,
};
pub use rest::{
    COMMON_HTTP_HEADERS, HttpMethod, OpenApiImportResult, RestBodyKind, RestFormField, RestGroup,
    RestHeader, RestOpenApiSource, RestRequestSpec, RestResponse, execute_rest_request,
    format_headers_text, format_json_body, format_xml_body, import_openapi_from_url,
    interpolate_vars, parse_headers_text, parse_openapi_json,
};
