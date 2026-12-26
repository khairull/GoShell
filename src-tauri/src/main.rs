#[cfg(unix)]
mod agent;
mod api;
mod api_client;
mod auth;
mod cli_dict;
mod cloud;
mod config;
mod copies;
mod databases;
mod files;
mod forwarding;
mod google;
mod hello;
mod keystore;
mod local;
#[cfg(target_os = "macos")]
mod macmenu;
#[cfg(target_os = "macos")]
mod macscreen;
#[cfg(target_os = "macos")]
mod macsnap;
mod monitor;
mod password_strength;
mod recordings;
mod screenshots;
mod serial;
mod sessions;
mod state;
mod sudo_guard;
mod team;
mod terminal_reply;
mod transfers;
mod updater;

use tauri::Manager;

fn main() {
    #[cfg(target_os = "linux")]
    {
        let is_wsl = std::env::var_os("WSL_DISTRO_NAME").is_some()
            || std::env::var_os("WSL_INTEROP").is_some()
            || std::path::Path::new("/proc/sys/fs/binfmt_misc/WSLInterop").exists()
            || std::path::Path::new("/mnt/wslg").exists();

        if is_wsl {
            // 1. Nonaktifkan perender DMA-BUF WebKitGTK pada Mesa D3D12 WSLg agar kanvas selalu tampil.
            //    Catatan: Biarkan GDK memakai Wayland bawaan WSLg (X11/Xwayland di WSLg dapat menyembunyikan
            //    jendela di balik taskbar pada sesi RDP/Windows tertentu).
            if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
                unsafe {
                    std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
                }
            }
            if std::env::var_os("NO_AT_BRIDGE").is_none() {
                unsafe {
                    std::env::set_var("NO_AT_BRIDGE", "1");
                }
            }
        }
    }

    // Instans kedua: munculkan jendela yang ada (di macOS bisa sedang tersembunyi)
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_main(app)));
    // macOS: menu bar berbahasa Indonesia (Pengaturan ⌘, Panduan, Kunci Vault) menggantikan menu bawaan Tauri
    #[cfg(target_os = "macos")]
    let builder = builder.menu(macmenu::build).on_menu_event(macmenu::on_event);
    builder
        .setup(|app| {
            let data_dir = if let Some(custom) = std::env::var_os("GOSHELL_DATA_DIR") {
                std::path::PathBuf::from(custom)
            } else {
                app.path().app_data_dir()?
            };
            std::fs::create_dir_all(&data_dir)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&data_dir, std::fs::Permissions::from_mode(0o700));
            }
            // Bersihkan sisa berkas sementara relay SFTP antar server dari sesi sebelumnya
            let _ = std::fs::remove_dir_all(data_dir.join("sftp-relay"));
            app.manage(state::Runtime::new(data_dir));
            // AGEN-AI: cabut entri MCP Antigravity sisa GoShell yang tertutup tidak wajar
            #[cfg(unix)]
            if agent::glue::AgentRuntime::enabled() {
                if let Some(home) = std::env::var_os("HOME") {
                    std::thread::spawn(move || {
                        agent::launcher::cleanup_stale_agy_entry(std::path::Path::new(&home));
                        // macOS: baca PATH login shell sekarang agar halaman Agen AI tidak menunggu nanti
                        let _ = agent::launcher::agent_path_var();
                    });
                }
            }
            // macOS: layar dikunci → antarmuka mengunci vault (preferensi lockOnScreenLock)
            #[cfg(target_os = "macos")]
            macscreen::watch(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            recordings::recording_start,
            recordings::recording_stop,
            recordings::recordings_list,
            recordings::recording_open,
            recordings::recording_next,
            screenshots::shot_capture,
            screenshots::shots_list,
            screenshots::shot_open,
            screenshots::shot_note,
            screenshots::shot_delete,
            screenshots::shot_copy,
            screenshots::shot_export,
            screenshots::shot_save_edit,
            screenshots::shot_settings,
            screenshots::shot_settings_save,
            screenshots::shot_agent_reply,
            screenshots::report_create,
            screenshots::report_open_folder,
            recordings::recording_close,
            recordings::recording_delete,
            recordings::recording_export,
            databases::db_connections,
            databases::db_save,
            databases::db_delete,
            databases::db_pick_sqlite,
            databases::db_connect,
            databases::db_databases,
            databases::db_use_database,
            databases::db_tables_in,
            databases::db_columns,
            databases::db_tables,
            databases::db_run,
            databases::db_cancel,
            databases::db_table_ddl,
            databases::db_run_atomic,
            databases::db_run_literals,
            databases::db_dump_ddl,
            databases::db_foreign_keys,
            databases::db_meta_load,
            databases::db_meta_save,
            databases::db_preview,
            databases::db_disconnect,
            databases::export_csv,
            forwarding::forwards_list,
            forwarding::forward_save,
            forwarding::forward_delete,
            forwarding::forward_start,
            forwarding::forward_stop,
            cloud::cloud_status,
            cloud::cloud_login,
            cloud::cloud_poll,
            cloud::cloud_disconnect,
            cloud::cloud_sync,
            cloud::cloud_adopt,
            team::teams_list,
            team::team_members,
            team::team_proposals,
            team::team_create,
            team::team_invite,
            team::team_join,
            team::team_sync_all,
            team::team_sync_run,
            team::team_set_member_role,
            team::team_set_record_scope,
            team::team_decide_proposal,
            team::team_duplicate_as_personal,
            team::team_remove_member,
            team::team_leave,
            team::team_dissolve,
            cli_dict::cli_dict_list,
            cli_dict::cli_dict_toggle_fav,
            cli_dict::cli_dict_add_custom,
            cli_dict::cli_dict_remove_custom,
            cli_dict::cli_dict_parse_keys,
            api_client::api_store_load,
            api_client::api_store_save,
            api_client::api_send_request,
            api_client::api_import_postman,
            api::host_duplicate,
            api::logs_list,
            api::server_check_updates,
            files::local_choose,
            files::local_list,
            api::sftp_rename,
            api::sftp_chmod,
            api::sftp_remove,
            api::sftp_read_text,
            api::sftp_write_text,
            monitor::monitor_open,
            monitor::monitor_sample,
            monitor::monitor_close,
            hello::hello_status,
            hello::hello_enable,
            hello::hello_disable,
            hello::hello_unlock,
            auth::auth_requests,
            auth::auth_respond,
            transfers::transfer_jobs,
            transfers::transfer_enqueue,
            transfers::transfer_run,
            transfers::transfer_pause,
            transfers::transfer_discard,
            updater::update_settings,
            updater::update_configure,
            updater::update_check,
            updater::update_status,
            updater::update_download,
            updater::update_cancel,
            updater::update_install,
            updater::update_use_builtin,
            updater::update_restart,
            updater::release_config_export,
            google::google_settings,
            google::google_configure,
            google::google_import,
            google::google_disconnect,
            google::google_login,
            google::google_login_status,
            google::google_login_cancel,
            google::google_prune,
            config::x11_settings,
            config::x11_save,
            config::connections_list,
            config::connection_save,
            config::connection_delete,
            serial::serial_ports,
            sessions::terminal_break,
            sessions::terminal_sudo_respond,
            api::app_status,
            api::vault_open,
            api::vault_lock,
            api::hosts_list,
            api::host_save,
            api::host_delete,
            api::keys_list,
            api::key_generate,
            api::key_import,
            api::key_delete,
            api::known_hosts_list,
            api::known_host_delete,
            api::trust_host,
            api::snippets_list,
            api::snippet_save,
            api::snippet_delete,
            api::audit_list,
            api::vault_backup,
            api::vault_import,
            api::vault_change_password,
            password_strength::password_strength,
            api::open_external,
            api::vault_reveal_host_password,
            api::vault_reveal_db_password,
            api::ssh_import_config,
            api::vpn_status,
            api::clipboard_write,
            api::clipboard_read,
            sessions::terminal_open,
            sessions::terminal_input,
            sessions::terminal_resize,
            sessions::terminal_ack,
            sessions::terminal_close,
            #[cfg(unix)]
            agent::glue::agent_status,
            #[cfg(unix)]
            agent::glue::agent_approval_answer,
            #[cfg(unix)]
            agent::glue::agent_stop,
            #[cfg(unix)]
            agent::glue::agent_give_back,
            #[cfg(unix)]
            agent::glue::agent_interrupt,
            #[cfg(unix)]
            agent::glue::agent_catalog,
            api::sftp_open,
            api::sftp_list,
            api::sftp_mkdir,
            api::sftp_upload,
            api::sftp_download,
            api::sftp_relay_transfer,
            api::sftp_close,
            api::transfer_cancel,
            api::database_open,
            api::database_query,
            api::database_close,
        ])
        .on_window_event(|window, event| {
            // macOS: tombol tutup menyembunyikan jendela seperti aplikasi Mac lain; sesi SSH, transfer, dan agen
            // tetap berjalan sampai Keluar (⌘Q). Klik ikon Dock membuka jendela lagi (RunEvent::Reopen).
            #[cfg(target_os = "macos")]
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                return;
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                let state = window.state::<state::Runtime>();
                state.close();
            }
        })
        .build(tauri::generate_context!())
        .expect("GoShell gagal dijalankan")
        .run(|_app, _event| {
            #[cfg(target_os = "macos")]
            match _event {
                tauri::RunEvent::Reopen {
                    has_visible_windows: false,
                    ..
                } => show_main(_app),
                // Keluar lewat ⌘Q/Dock: jendela tersembunyi tidak selalu menerima Destroyed, jadi sesi ditutup di sini
                tauri::RunEvent::Exit => {
                    if let Some(state) = _app.try_state::<state::Runtime>() {
                        state.close();
                    }
                }
                _ => {}
            }
        });
}

/// Tampilkan jendela utama yang disembunyikan/diminimalkan dan beri fokus.
fn show_main<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
